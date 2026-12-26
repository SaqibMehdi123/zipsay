//! One running driver, and the way to stop it.

use std::io::{self, PipeWriter};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{
    HANDLE, HANDLE_FLAG_INHERIT, SetHandleInformation, WAIT_OBJECT_0,
};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JobObjectExtendedLimitInformation, SetInformationJobObject,
};
use windows::Win32::System::Pipes::{PIPE_NOWAIT, SetNamedPipeHandleState};
use windows::Win32::System::Threading::WaitForSingleObject;
use zipsay_driver::batch::{Batch, Pressed};
use zipsay_driver::input;
use zipsay_driver::protocol::{Control, Outcome, Permit, Reply, Request, Task};
use zipsay_guard::Rule;

use crate::lock;

/// Windows may check a program it hasn't seen before, which can take a while.
const READY_WITHIN: Duration = Duration::from_secs(15);
/// How long the driver gets to answer a stop before it is killed.
const ANSWER_WITHIN: Duration = Duration::from_millis(40);
/// A killed process is usually gone within a few milliseconds.
const USUALLY_GONE_WITHIN: Duration = Duration::from_millis(20);
/// A busy computer has been seen to need almost a second.
const GONE_WITHIN: Duration = Duration::from_secs(2);
/// A batch takes well under a millisecond, so this means something is stuck.
const STUCK_AFTER: Duration = Duration::from_secs(2);
/// Looking and checking take longer, above all when an app is slow to answer.
const LOST_AFTER: Duration = Duration::from_secs(15);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunError {
    /// The driver was stopped, so nothing more will happen.
    Stopped,
    /// The driver isn't answering and should be stopped.
    Stuck,
}

/// What happened during a stop.
#[derive(Debug, Clone, Copy)]
pub struct StopReport {
    /// The driver confirmed that it had finished. Otherwise it was killed.
    pub answered: bool,
    /// The process is really gone. If not, tell the user.
    pub gone: bool,
    pub took: Duration,
}

/// Why Zipsay stopped acting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// The person pressed the stop key.
    StopKey,
    /// The person used the mouse or keyboard.
    Person(Rule),
    /// We could no longer see what the person does.
    Blind,
    /// The driver stopped working.
    DriverGone,
    /// Zipsay is closing.
    Closing,
}

#[derive(Debug, Clone, Copy)]
pub struct Ended {
    pub why: Why,
    pub report: StopReport,
}

/// What the driver says while it works on a task.
pub(crate) enum Step<'a> {
    /// It wants to send this. The answer decides.
    MaySend(&'a Batch),
    /// How sending it went. The answer doesn't matter.
    Went(Outcome),
}

/// Used for one task at a time.
struct Lane {
    requests: ChildStdin,
    replies: Receiver<Reply>,
    next_id: u32,
}

pub struct Session {
    child: Mutex<Child>,
    control: Mutex<PipeWriter>,
    lane: Mutex<Lane>,
    stopped: Mutex<Receiver<()>>,
    /// What the batch being sent presses, written down *before* it is sent.
    in_flight: Mutex<Pressed>,
    stopping: AtomicBool,
    tag: usize,
    /// Ends the driver if Zipsay itself dies.
    _job: OwnedHandle,
}

impl Session {
    /// Starts the driver at `program`, which should be a full path, and waits
    /// until it is ready. It can't do anything until [`Session::renew`] is called.
    pub fn start(program: &Path, tag: usize) -> io::Result<Self> {
        // Only one driver may start at a time, so that none of them picks up a
        // pipe meant for another.
        static STARTING: Mutex<()> = Mutex::new(());
        let starting = lock(&STARTING);

        let job = new_job()?;
        let (theirs, control) = io::pipe()?;
        // Never wait for a driver that has stopped reading. Otherwise a hung
        // driver would also hang the thread that listens for the stop key.
        // SAFETY: the handle is open for as long as `control` exists.
        unsafe {
            SetNamedPipeHandleState(
                HANDLE(control.as_raw_handle()),
                Some(&PIPE_NOWAIT),
                None,
                None,
            )
        }?;
        // SAFETY: the handle is open for as long as `theirs` exists.
        unsafe {
            SetHandleInformation(
                HANDLE(theirs.as_raw_handle()),
                HANDLE_FLAG_INHERIT.0,
                HANDLE_FLAG_INHERIT,
            )
        }?;
        let mut child = Command::new(program)
            .arg((theirs.as_raw_handle() as usize).to_string())
            .arg(tag.to_string())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        drop(theirs);
        drop(starting);

        // SAFETY: both handles are open, and the child was started just above.
        let assigned = unsafe {
            AssignProcessToJobObject(HANDLE(job.as_raw_handle()), HANDLE(child.as_raw_handle()))
        };
        if let Err(error) = assigned {
            let _ = child.kill();
            return Err(error.into());
        }

        let (Some(requests), Some(mut replies)) = (child.stdin.take(), child.stdout.take()) else {
            unreachable!("both were asked for above");
        };
        let (replies_in, answers) = mpsc::channel();
        let (stopped_in, stopped) = mpsc::channel();
        let (ready_in, ready) = mpsc::channel();
        thread::spawn(move || {
            // Ends when the driver does, which also tells anyone waiting.
            while let Ok(reply) = Reply::read_from(&mut replies) {
                let _ = match reply {
                    Reply::Stopped => stopped_in.send(()).is_ok(),
                    Reply::Ready => ready_in.send(()).is_ok(),
                    other => replies_in.send(other).is_ok(),
                };
            }
        });
        // Otherwise its slow start would use up its first permission.
        if ready.recv_timeout(READY_WITHIN).is_err() {
            let _ = child.kill();
            return Err(io::ErrorKind::TimedOut.into());
        }
        Ok(Self {
            child: Mutex::new(child),
            control: Mutex::new(control),
            lane: Mutex::new(Lane {
                requests,
                replies: answers,
                next_id: 0,
            }),
            stopped: Mutex::new(stopped),
            in_flight: Mutex::default(),
            stopping: AtomicBool::new(false),
            tag,
            _job: job,
        })
    }

    /// Lets the driver act for another quarter of a second. Only the thread
    /// that handles the stop key should call this, so that if it hangs, the
    /// driver runs out of permission. Fails if the driver is stopped, gone or
    /// no longer reading.
    pub fn renew(&self) -> io::Result<()> {
        if self.stopping.load(Ordering::SeqCst) {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        Control::Renew.write_to(&mut *lock(&self.control))
    }

    /// Sends a batch and waits until the driver has dealt with it.
    pub fn run(&self, batch: Batch) -> Result<Outcome, RunError> {
        let mut lane = lock(&self.lane);
        *lock(&self.in_flight) = batch.pressed();
        let id = self.request(&mut lane, Task::Send(batch))?;
        match answer(&lane, STUCK_AFTER)? {
            Reply::Finished { id: of, outcome } if of == id => {
                *lock(&self.in_flight) = Pressed::default();
                Ok(outcome)
            }
            _ => Err(RunError::Stuck),
        }
    }

    fn request(&self, lane: &mut Lane, task: Task) -> Result<u32, RunError> {
        if self.stopping.load(Ordering::SeqCst) {
            return Err(RunError::Stopped);
        }
        let id = lane.next_id;
        lane.next_id = id.wrapping_add(1);
        let sent = Request { id, task }.write_to(&mut lane.requests);
        sent.map(|()| id).map_err(|_| RunError::Stopped)
    }

    /// Gives the driver a task that it works on by itself, and returns its last
    /// answer with the number of the task. `on_step` hears about everything it
    /// wants to send in the meantime.
    pub(crate) fn ask(
        &self,
        task: Task,
        mut on_step: impl FnMut(Step) -> bool,
    ) -> Result<(u32, Reply), RunError> {
        let mut lane = lock(&self.lane);
        let id = self.request(&mut lane, task)?;
        loop {
            match answer(&lane, LOST_AFTER)? {
                Reply::MaySend { id: of, batch } if of == id => {
                    let yes = on_step(Step::MaySend(&batch));
                    if yes {
                        *lock(&self.in_flight) = batch.pressed();
                    }
                    let permit = Permit { id, yes };
                    if permit.write_to(&mut lane.requests).is_err() {
                        return Err(RunError::Stopped);
                    }
                }
                Reply::Finished { id: of, outcome } if of == id => {
                    *lock(&self.in_flight) = Pressed::default();
                    on_step(Step::Went(outcome));
                }
                last @ (Reply::Looked { id: of, .. } | Reply::Acted { id: of, .. }) if of == id => {
                    return Ok((id, last));
                }
                _ => return Err(RunError::Stuck),
            }
        }
    }

    /// Stops the driver for good. Safe to call from any thread, at any moment.
    /// Returns `None` if it was already being stopped.
    pub fn stop(&self) -> Option<StopReport> {
        let started = Instant::now();
        if self.stopping.swap(true, Ordering::SeqCst) {
            return None;
        }
        let asked = Control::Stop.write_to(&mut *lock(&self.control)).is_ok();
        let answered = asked && lock(&self.stopped).recv_timeout(ANSWER_WITHIN).is_ok();

        let mut child = lock(&self.child);
        if !answered {
            // It may have ended by itself already, which is just as good.
            let _ = child.kill();
        }
        let process = HANDLE(child.as_raw_handle());
        let gone_within = |time: Duration| {
            // SAFETY: the handle is open for as long as `child` exists.
            let waited = unsafe { WaitForSingleObject(process, time.as_millis() as u32) };
            waited == WAIT_OBJECT_0
        };
        // Killing a program doesn't release its keys, so we do it.
        let release_keys = || {
            if !answered {
                let _ = input::release(&lock(&self.in_flight), self.tag);
            }
        };
        let mut gone = gone_within(USUALLY_GONE_WITHIN);
        release_keys();
        if !gone {
            // It said that it stopped, but it has to be gone as well.
            let _ = child.kill();
            gone = gone_within(GONE_WITHIN);
            // Its last key press may have come after our first release.
            release_keys();
        }
        Some(StopReport {
            answered,
            gone,
            took: started.elapsed(),
        })
    }

    /// Stops the driver and passes on why, unless something else was first.
    pub(crate) fn end(&self, why: Why, tell: &Sender<Ended>) {
        if let Some(report) = self.stop() {
            let _ = tell.send(Ended { why, report });
        }
    }

    /// The driver's process ID.
    pub fn process_id(&self) -> u32 {
        lock(&self.child).id()
    }
}

fn answer(lane: &Lane, within: Duration) -> Result<Reply, RunError> {
    lane.replies
        .recv_timeout(within)
        .map_err(|error| match error {
            mpsc::RecvTimeoutError::Timeout => RunError::Stuck,
            mpsc::RecvTimeoutError::Disconnected => RunError::Stopped,
        })
}

impl Drop for Session {
    fn drop(&mut self) {
        self.stop();
    }
}

/// A job that ends the driver when Zipsay goes away. Apps the driver opens stay
/// out of it, or closing Zipsay would close them too.
fn new_job() -> io::Result<OwnedHandle> {
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags =
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK;
    // SAFETY: the new handle has no other owner, and `limits` is the right type
    // and size for the kind of information being set.
    unsafe {
        let job = CreateJobObjectW(None, None)?;
        let owned = OwnedHandle::from_raw_handle(job.0);
        SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            (&raw const limits).cast(),
            size_of_val(&limits) as u32,
        )?;
        Ok(owned)
    }
}
