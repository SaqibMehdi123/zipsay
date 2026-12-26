//! One turn at the controls. It ends when the person takes over, when the stop
//! key is pressed or when anything goes wrong, and it can't be continued. To go
//! on, start a new turn.

use std::io;
use std::path::Path;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::HWND;
use zipsay_driver::answer::{CannotAct, CannotLook, Proof};
use zipsay_driver::batch::Batch;
use zipsay_driver::protocol::{Acted, Action, LEASE, Outcome, Reply, Scene, Task};
use zipsay_guard::{Held, State};

use crate::lock;
use crate::session::{Ended, Session, Step, Why};
use crate::supervisor::{StopKey, Supervisor};
use crate::watcher::{Announced, CannotWatch, Watcher, is_ours};

/// How long a task waits for someone to let go of a key such as Ctrl.
const LET_GO_WITHIN: Duration = Duration::from_millis(500);

#[derive(Debug)]
pub enum StartError {
    Driver(io::Error),
    CannotWatch,
}

impl From<io::Error> for StartError {
    fn from(error: io::Error) -> Self {
        Self::Driver(error)
    }
}

impl From<CannotWatch> for StartError {
    fn from(_: CannotWatch) -> Self {
        Self::CannotWatch
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Blocked {
    /// Nothing was sent, because a key such as Ctrl is down or one of Zipsay's
    /// own windows is in front. Try again soon.
    Wait,
    /// Windows didn't take all of it. Check what happened before going on.
    Refused,
    /// The turn is over.
    Ended,
}

/// A window as it was at one moment. It belongs to the turn that saw it.
#[derive(Debug)]
pub struct Sight {
    look: u32,
    pub scene: Scene,
}

/// How an action went.
#[derive(Debug)]
pub struct Done {
    pub proof: Proof,
    /// The window as it is now, if we had to look at all of it to find out. The
    /// next action can begin with this one.
    pub now: Option<Sight>,
}

pub struct Turn {
    session: Arc<Session>,
    /// Both are only missing while the turn is being dropped.
    watcher: Option<Watcher>,
    stopper: Option<JoinHandle<()>>,
    ended_in: Sender<Ended>,
    one_at_a_time: Mutex<()>,
}

impl Turn {
    /// `starting` lists the keys and buttons whose press began the task. The
    /// receiver is told once, when the turn ends by itself.
    pub fn start(
        driver: &Path,
        tag: usize,
        supervisor: &Supervisor,
        stop_key: StopKey,
        starting: Vec<Held>,
    ) -> Result<(Self, Receiver<Ended>), StartError> {
        let session = Arc::new(Session::start(driver, tag)?);
        let (ended_in, ended) = mpsc::channel();
        let (takeover_in, takeover) = mpsc::channel();
        let watcher = Watcher::start(tag, stop_key, starting, takeover_in)?;

        // Stopping takes a moment, and the watcher must never wait.
        let stopping = Arc::clone(&session);
        let tell = ended_in.clone();
        let stopper = thread::spawn(move || {
            if let Ok(why) = takeover.recv() {
                stopping.end(why, &tell);
            }
        });
        // Permission comes last, when everything is being watched.
        supervisor.guard(Arc::clone(&session), ended_in.clone());
        let turn = Self {
            session,
            watcher: Some(watcher),
            stopper: Some(stopper),
            ended_in,
            one_at_a_time: Mutex::new(()),
        };
        Ok((turn, ended))
    }

    /// Reads what is in a window. A thorough look can take a second. We never look
    /// at our own windows, so nobody can use us to press Yes or Stop.
    pub fn look(&self, window: HWND, thorough: bool) -> Result<Result<Sight, CannotLook>, Blocked> {
        if is_ours(window) {
            return Ok(Err(CannotLook::Refused));
        }
        let window = window.0 as usize as u64;
        match self.ask(Task::Look { window, thorough })? {
            (look, Reply::Looked { result, .. }) => Ok(result.map(|scene| Sight { look, scene })),
            _ => Err(self.lost()),
        }
    }

    /// Does something with a thing that was seen, and checks the result.
    pub fn act(
        &self,
        seen: &Sight,
        which: usize,
        action: Action,
    ) -> Result<Result<Done, CannotAct>, Blocked> {
        self.acted(Task::Act {
            look: seen.look,
            which: which as u32,
            action,
        })
    }

    /// Chooses a cell in Excel by its address, near or far. With a text, it also
    /// types that into it.
    pub fn use_cell(
        &self,
        window: HWND,
        address: &str,
        text: Option<&str>,
    ) -> Result<Result<Done, CannotAct>, Blocked> {
        if is_ours(window) {
            return Ok(Err(CannotAct::Refused));
        }
        self.acted(Task::Cell {
            window: window.0 as usize as u64,
            address: address.to_owned(),
            text: text.map(str::to_owned),
        })
    }

    fn acted(&self, task: Task) -> Result<Result<Done, CannotAct>, Blocked> {
        match self.ask(task)? {
            (look, Reply::Acted { result, .. }) => Ok(result.map(|Acted { proof, now }| Done {
                proof,
                now: now.map(|scene| Sight { look, scene }),
            })),
            _ => Err(self.lost()),
        }
    }

    /// Gives the driver a task. Everything it wants to send for it is announced
    /// first, and has to come past the watcher afterwards.
    fn ask(&self, task: Task) -> Result<(u32, Reply), Blocked> {
        let Some(watcher) = &self.watcher else {
            return Err(Blocked::Ended);
        };
        let _one = lock(&self.one_at_a_time);
        let mut announced = None;
        let mut blocked = None;
        let answer = self.session.ask(task, |step| match step {
            Step::MaySend(batch) => match announce_soon(watcher, batch) {
                Ok(coming) => {
                    announced = Some(coming);
                    true
                }
                Err(why) => {
                    blocked = Some(why);
                    false
                }
            },
            Step::Went(Outcome::Sent) => {
                let seen = announced.take().is_some_and(|coming| watcher.saw(&coming));
                if !seen {
                    self.session.end(Why::Blind, &self.ended_in);
                    blocked = Some(Blocked::Ended);
                }
                seen
            }
            Step::Went(Outcome::NotAllowed | Outcome::Refused) => {
                watcher.cancel();
                false
            }
        });
        match (answer, blocked) {
            (_, Some(Blocked::Ended)) => Err(Blocked::Ended),
            (Err(_), _) => Err(self.lost()),
            // Nothing was sent at all, so it can simply be tried again.
            (
                Ok((
                    _,
                    Reply::Acted {
                        result: Err(CannotAct::Refused),
                        ..
                    },
                )),
                Some(why),
            ) => Err(why),
            (Ok(answer), _) => Ok(answer),
        }
    }

    /// Something is wrong with the driver, unless it was stopped already.
    fn lost(&self) -> Blocked {
        self.session.end(Why::DriverGone, &self.ended_in);
        Blocked::Ended
    }

    /// Sends a batch if nothing stands in the way.
    pub fn run(&self, batch: &Batch) -> Result<(), Blocked> {
        let Some(watcher) = &self.watcher else {
            return Err(Blocked::Ended);
        };
        let _one = lock(&self.one_at_a_time);
        let asked = Instant::now();
        loop {
            let announced = watcher.announce(batch).map_err(|state| match state {
                State::TakenOver(_) => Blocked::Ended,
                _ => Blocked::Wait,
            })?;
            match self.session.run(batch.clone()) {
                Ok(Outcome::Sent) if watcher.saw(&announced) => return Ok(()),
                Ok(Outcome::Sent) => {
                    self.session.end(Why::Blind, &self.ended_in);
                    return Err(Blocked::Ended);
                }
                Ok(Outcome::Refused) => {
                    watcher.cancel();
                    return Err(Blocked::Refused);
                }
                // Permission is on its way when a turn has only just started.
                Ok(Outcome::NotAllowed) if asked.elapsed() < LEASE => {
                    watcher.cancel();
                    thread::sleep(Duration::from_millis(1));
                }
                Ok(Outcome::NotAllowed) | Err(_) => {
                    self.session.end(Why::DriverGone, &self.ended_in);
                    return Err(Blocked::Ended);
                }
            }
        }
    }
}

fn announce_soon(watcher: &Watcher, batch: &Batch) -> Result<Announced, Blocked> {
    let asked = Instant::now();
    loop {
        match watcher.announce(batch) {
            Ok(announced) => return Ok(announced),
            Err(State::TakenOver(_)) => return Err(Blocked::Ended),
            Err(_) if asked.elapsed() > LET_GO_WITHIN => return Err(Blocked::Wait),
            Err(_) => thread::sleep(Duration::from_millis(5)),
        }
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        // If a person has just taken over, that goes first. Otherwise nobody
        // would hear why the turn ended.
        self.watcher = None;
        if let Some(stopper) = self.stopper.take() {
            let _ = stopper.join();
        }
        self.session.stop();
    }
}

#[cfg(test)]
mod tests {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP, keybd_event,
    };
    use zipsay_driver::batch::Input;

    use super::*;

    /// Almost nothing uses this key.
    const F22: u16 = 0x85;
    const LEFT_SHIFT: u8 = 0xA0;

    /// A shortcut and a tiny scroll, to check that Windows reports each kind of
    /// input the way we announced it.
    fn a_bit_of_everything() -> Batch {
        let keys = [0x10, 0x11, 0x12, F22];
        let down = keys.iter().map(|key| Input::KeyDown(*key));
        let up = keys.iter().rev().map(|key| Input::KeyUp(*key));
        let scroll = [Input::Wheel(1), Input::Wheel(-1), Input::SideWheel(-1)];
        Batch::new(down.chain(up).chain(scroll).collect()).expect("it is balanced")
    }

    /// Starts a turn and lets it act once.
    fn start(supervisor: &Supervisor, key: StopKey) -> (Turn, Receiver<Ended>) {
        let this = std::env::current_exe().expect("this program has a path");
        let driver = this
            .ancestors()
            .skip(1)
            .map(|folder| folder.join("zipsay-driver.exe"))
            .find(|path| path.is_file())
            .expect("run `cargo build --workspace` first");
        loop {
            let turn = Turn::start(&driver, 0x5A, supervisor, key, vec![]);
            let (turn, ended) = turn.expect("it starts");
            let first = turn.run(&a_bit_of_everything());
            if first == Ok(()) {
                return (turn, ended);
            }
            if first == Err(Blocked::Wait) {
                continue;
            }
            // Someone using this computer rightly ends the turn, so try again.
            let why = ended.recv_timeout(Duration::from_secs(1));
            let why = why.map(|ended| ended.why);
            assert!(matches!(why, Ok(Why::Person(_))), "{first:?}, {why:?}");
        }
    }

    /// One test, because two turns at once would get in each other's way.
    #[test]
    fn a_turn_waits_for_a_held_key_and_ends_when_it_cannot_see() {
        let key = StopKey::from_code(0x7C);
        let supervisor = Supervisor::start(key).expect("the key is free");
        let (mut turn, ended) = start(&supervisor, key);
        let batch = Batch::new(vec![Input::KeyDown(F22), Input::KeyUp(F22)]);
        let batch = batch.expect("it is balanced");

        let shift = |flags| {
            // SAFETY: only sends a key, without our tag, as a person would.
            unsafe { keybd_event(LEFT_SHIFT, 0, flags, 0) };
        };
        shift(KEYBD_EVENT_FLAGS(0));
        let while_held = turn.run(&batch);
        shift(KEYEVENTF_KEYUP);
        assert_eq!(while_held, Err(Blocked::Wait));
        assert_eq!(turn.run(&batch), Ok(()));

        let watcher = turn.watcher.as_mut().expect("it is watching");
        watcher.go_blind();
        assert_eq!(turn.run(&batch), Err(Blocked::Ended));
        let ended = ended.recv_timeout(Duration::from_secs(1));
        assert_eq!(ended.map(|ended| ended.why), Ok(Why::Blind));
        assert_eq!(turn.run(&batch), Err(Blocked::Ended));
    }
}
