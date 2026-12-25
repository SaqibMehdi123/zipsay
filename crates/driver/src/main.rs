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
    use std::fs::File;
    use std::io;
    use std::os::windows::io::{FromRawHandle, RawHandle};
    use std::process::{ExitCode, exit};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
    use std::thread;
    use std::time::Instant;

    use zipsay_driver::input;
    use zipsay_driver::protocol::{Control, LEASE, Outcome, Reply, Request};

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

        if reply(Reply::Ready).is_err() {
            return ExitCode::FAILURE;
        }
        let mut requests = io::stdin().lock();
        // Any error means Zipsay is gone or something is badly wrong, so leave.
        while let Ok(Request { id, batch }) = Request::read_from(&mut requests) {
            let outcome = {
                let _sending = lock(&permission.sending);
                if !permission.is_valid() {
                    Outcome::NotAllowed
                } else if input::send(&batch, tag).is_ok() {
                    Outcome::Sent
                } else {
                    Outcome::Refused
                }
            };
            if reply(Reply::Finished { id, outcome }).is_err() {
                break;
            }
        }
        ExitCode::SUCCESS
    }

    fn reply(reply: Reply) -> io::Result<()> {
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
                    let _ = reply(Reply::Stopped);
                    exit(0);
                }
                Err(_) => exit(1),
            }
        }
    }
}
