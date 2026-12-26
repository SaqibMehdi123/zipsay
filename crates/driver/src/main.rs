//! The driver program. Zipsay starts it, gives it permission to act for a
//! quarter of a second at a time, and can kill it at any moment.
#![cfg_attr(windows, windows_subsystem = "windows")]

use std::process::ExitCode;

#[cfg(windows)]
fn main() -> ExitCode {
    host::run()
}

#[cfg(not(windows))]
fn main() -> ExitCode {
    eprintln!("The driver only runs on Windows for now.");
    ExitCode::FAILURE
}

#[cfg(windows)]
mod host {
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::fs::File;
    use std::io::{self, Read};
    use std::os::windows::io::{FromRawHandle, RawHandle};
    use std::process::{ExitCode, abort};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
    use std::thread;
    use std::time::{Duration, Instant};

    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};
    use zipsay_driver::act::{CannotAct, Done};
    use zipsay_driver::batch::Batch;
    use zipsay_driver::input;
    use zipsay_driver::protocol::{
        Acted, Action, Control, LEASE, Outcome, Permit, Reply, Request, Task,
    };
    use zipsay_driver::see::{self, Eyes, Limits, View};

    /// How many looks to remember. Zipsay only acts on the latest ones.
    const REMEMBERED: usize = 4;

    #[derive(Default)]
    struct Permission {
        stopped: AtomicBool,
        until: Mutex<Option<Instant>>,
        /// Held while input is being sent.
        sending: Mutex<()>,
    }

    impl Permission {
        fn is_valid(&self) -> bool {
            !self.stopped.load(Ordering::SeqCst)
                && lock(&self.until).is_some_and(|until| Instant::now() < until)
        }

        fn is_stopped(&self) -> bool {
            self.stopped.load(Ordering::SeqCst)
        }

        /// A driver that has only just started may get its first permission a
        /// moment after its first task.
        fn is_coming(&self) -> bool {
            let asked = Instant::now();
            while !self.is_valid() {
                if self.is_stopped() || asked.elapsed() > LEASE {
                    return false;
                }
                thread::sleep(Duration::from_millis(1));
            }
            true
        }
    }

    fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
        mutex.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn run() -> ExitCode {
        zipsay_driver::use_real_pixels();
        let arguments: Vec<usize> = std::env::args()
            .skip(1)
            .filter_map(|argument| argument.parse().ok())
            .collect();
        let [control, tag] = arguments[..] else {
            return ExitCode::FAILURE;
        };
        // SAFETY: Zipsay passes a pipe handle made for this process, and nothing
        // else here uses it.
        let control = unsafe { File::from_raw_handle(control as RawHandle) };

        let permission = Arc::new(Permission::default());
        let watched = Arc::clone(&permission);
        thread::spawn(move || watch_control(control, &watched));

        let Ok(eyes) = Eyes::open() else {
            return ExitCode::FAILURE;
        };
        if reply(&Reply::Ready).is_err() {
            return ExitCode::FAILURE;
        }
        let mut worker = Worker {
            eyes,
            permission,
            tag,
            seen: VecDeque::new(),
        };
        let requests = RefCell::new(io::stdin().lock());
        // Any error means Zipsay is gone or something is badly wrong, so leave.
        loop {
            let request = Request::read_from(&mut *requests.borrow_mut());
            let Ok(Request { id, task }) = request else {
                break;
            };
            if reply(&worker.answer(id, task, &requests)).is_err() {
                break;
            }
        }
        ExitCode::SUCCESS
    }

    struct Worker {
        eyes: Eyes,
        permission: Arc<Permission>,
        tag: usize,
        /// The last few looks, with the numbers of the requests that took them.
        seen: VecDeque<(u32, View)>,
    }

    impl Worker {
        fn answer(&mut self, id: u32, task: Task, requests: &RefCell<impl Read>) -> Reply {
            match task {
                Task::Send(batch) => Reply::Finished {
                    id,
                    outcome: self.send(&batch),
                },
                // Looking changes nothing, so it only has to end after a stop.
                Task::Look { window, thorough } => {
                    let limits = if thorough {
                        Limits::thorough()
                    } else {
                        Limits::default()
                    };
                    let stopped = || self.permission.is_stopped();
                    let look = self
                        .eyes
                        .look(handle(window), see::From::Top, &limits, stopped);
                    let result = look.map(|view| {
                        let scene = view.scene();
                        self.remember(id, view);
                        scene
                    });
                    Reply::Looked { id, result }
                }
                Task::Act {
                    look,
                    which,
                    action,
                } => {
                    let result = self.act(id, look, which as usize, &action, requests);
                    let result = result.map(|Done { proof, now }| {
                        let scene = now.as_ref().map(View::scene);
                        if let Some(now) = now {
                            self.remember(id, now);
                        }
                        Acted { proof, now: scene }
                    });
                    Reply::Acted { id, result }
                }
                Task::Cell {
                    window,
                    address,
                    text,
                } => {
                    let result = self.use_cell(id, window, &address, text.as_deref(), requests);
                    let result = result.map(|Done { proof, .. }| Acted { proof, now: None });
                    Reply::Acted { id, result }
                }
            }
        }

        fn remember(&mut self, id: u32, view: View) {
            self.seen.truncate(REMEMBERED - 1);
            self.seen.push_front((id, view));
        }

        fn act(
            &self,
            id: u32,
            look: u32,
            which: usize,
            action: &Action,
            requests: &RefCell<impl Read>,
        ) -> Result<Done, CannotAct> {
            let mut seen = self.seen.iter();
            let Some((_, view)) = seen.find(|(number, _)| *number == look) else {
                // It was too long ago, so Zipsay has to look again.
                return Err(CannotAct::Changed);
            };
            if !self.permission.is_coming() {
                return Err(CannotAct::Stopped);
            }
            let stopped = || !self.permission.is_valid();
            let send = |batch: &Batch| self.send_if_zipsay_agrees(id, batch, requests);
            let eyes = &self.eyes;
            match action {
                Action::Press => eyes.press(view, which, stopped),
                Action::Click(button) => eyes.click(view, which, *button, stopped, send),
                Action::Wheel(towards) => eyes.wheel(view, which, *towards, stopped, send),
                Action::Fill(text) => eyes.set_text(view, which, text, stopped).map(Done::from),
                Action::Type(text) => eyes
                    .type_text(view, which, text, stopped, send)
                    .map(Done::from),
                Action::Scroll(towards) => {
                    let result = eyes.scroll(view, which, *towards, stopped);
                    result.map(Done::from)
                }
            }
        }

        fn use_cell(
            &self,
            id: u32,
            window: u64,
            address: &str,
            text: Option<&str>,
            requests: &RefCell<impl Read>,
        ) -> Result<Done, CannotAct> {
            if !self.permission.is_coming() {
                return Err(CannotAct::Stopped);
            }
            let stopped = || !self.permission.is_valid();
            let send = |batch: &Batch| self.send_if_zipsay_agrees(id, batch, requests);
            let window = handle(window);
            let result = match text {
                Some(text) => self.eyes.type_in_cell(window, address, text, stopped, send),
                None => self.eyes.choose_cell(window, address),
            };
            result.map(Done::from)
        }

        fn send(&self, batch: &Batch) -> Outcome {
            let _sending = lock(&self.permission.sending);
            if !self.permission.is_valid() {
                Outcome::NotAllowed
            } else if input::send(batch, self.tag).is_ok() {
                Outcome::Sent
            } else {
                Outcome::Refused
            }
        }

        /// Zipsay has to know what comes before it comes. Otherwise it would
        /// think that a person pressed those keys. It can also say no.
        fn send_if_zipsay_agrees(
            &self,
            id: u32,
            batch: &Batch,
            requests: &RefCell<impl Read>,
        ) -> bool {
            let batch = batch.clone();
            let ask = Reply::MaySend { id, batch };
            let answer = reply(&ask).and_then(|()| Permit::read_from(&mut *requests.borrow_mut()));
            let Reply::MaySend { batch, .. } = ask else {
                return false;
            };
            // Without a proper answer nothing makes sense any more, so leave.
            let Ok(permit) = answer else { leave() };
            if permit != (Permit { id, yes: true }) {
                return false;
            }
            let outcome = self.send(&batch);
            if reply(&Reply::Finished { id, outcome }).is_err() {
                leave();
            }
            outcome == Outcome::Sent
        }
    }

    /// Ends this program at once. The usual way first tidies up, and that has been
    /// seen to hang for seconds while another thread was reading a window.
    fn leave() -> ! {
        // SAFETY: ends only this process. Nothing here needs tidying up.
        let _ = unsafe { TerminateProcess(GetCurrentProcess(), 0) };
        abort()
    }

    fn handle(window: u64) -> HWND {
        HWND(window as usize as *mut _)
    }

    fn reply(reply: &Reply) -> io::Result<()> {
        reply.write_to(&mut io::stdout().lock())
    }

    /// Kept apart from the thread that does the work, so that being stuck there
    /// can't delay a stop.
    fn watch_control(mut control: File, permission: &Permission) {
        loop {
            match Control::read_from(&mut control) {
                Ok(Control::Renew) => {
                    *lock(&permission.until) = Some(Instant::now() + LEASE);
                }
                Ok(Control::Stop) => {
                    permission.stopped.store(true, Ordering::SeqCst);
                    // Waits for a batch that is already going out. Nothing can
                    // start after this, because the flag is checked first.
                    drop(lock(&permission.sending));
                    let _ = reply(&Reply::Stopped);
                    leave();
                }
                Err(_) => leave(),
            }
        }
    }
}
