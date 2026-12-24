//! Does an emergency stop always work?
//!
//! `cargo build && cargo run -p zipsay --example stop_trial -- 200` stops a busy
//! driver 200 times at random moments. In every second run the driver is frozen
//! first, as if it had hung. Add `key` to stop it with the real stop key.
//!
//! It only sends F23 and F24, which almost nothing uses.

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    trial::run()
}

#[cfg(not(windows))]
fn main() {
    println!("This trial only runs on Windows.");
}

#[cfg(windows)]
#[path = "../tests/support/freeze.rs"]
mod freeze;

#[cfg(windows)]
mod trial {
    use std::path::PathBuf;
    use std::process::ExitCode;
    use std::sync::mpsc::{Sender, channel};
    use std::sync::{Arc, Mutex, PoisonError};
    use std::thread;
    use std::time::{Duration, Instant};

    use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
    use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    use windows::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, GetMessageW, KBDLLHOOKSTRUCT, LLKHF_UP, MSG, SetWindowsHookExW,
        WH_KEYBOARD_LL,
    };
    use zipsay::session::{Session, StopReport};
    use zipsay::supervisor::{StopKey, Supervisor};
    use zipsay_driver::batch::{Batch, Input};
    use zipsay_driver::input;
    use zipsay_driver::protocol::Outcome;

    use super::freeze::freeze;

    const TAG: usize = 0x5A49_5053;
    const NOT_OURS: usize = 0;
    const F23: u16 = 0x86;
    const F24: u16 = 0x87;
    /// Nothing may happen later than this after a stop.
    const LIMIT: Duration = Duration::from_millis(100);

    /// When each of our key events arrived, which key, and whether it was a press.
    static SEEN: Mutex<Vec<(Instant, u16, bool)>> = Mutex::new(Vec::new());

    unsafe extern "system" fn on_key(code: i32, message: WPARAM, data: LPARAM) -> LRESULT {
        if code >= 0 {
            // SAFETY: for this hook, Windows passes a valid KBDLLHOOKSTRUCT when code >= 0.
            let info = unsafe { &*(data.0 as *const KBDLLHOOKSTRUCT) };
            if info.dwExtraInfo == TAG {
                let pressed = info.flags.0 & LLKHF_UP.0 == 0;
                let event = (Instant::now(), info.vkCode as u16, pressed);
                SEEN.lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push(event);
            }
        }
        // SAFETY: passes on exactly what Windows gave us.
        unsafe { CallNextHookEx(None, code, message, data) }
    }

    fn listen() {
        thread::spawn(|| {
            // SAFETY: the callback matches this hook and lives as long as the program.
            let hook = unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), None, 0) };
            hook.expect("Windows refused the keyboard hook");
            let mut message = MSG::default();
            // SAFETY: `message` is valid for writing. The hook is called in here.
            while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {}
        });
        thread::sleep(Duration::from_millis(200));
    }

    /// Keeps the driver busy until it is stopped. Returns how many batches ran.
    fn keep_busy(session: &Session, started: &Sender<()>) -> usize {
        let shortcut = vec![
            Input::KeyDown(F23),
            Input::KeyDown(F24),
            Input::KeyUp(F24),
            Input::KeyUp(F23),
        ];
        let batch = Batch::new(shortcut).expect("the shortcut is balanced");
        let mut ran = 0;
        while let Ok(outcome) = session.run(batch.clone()) {
            if outcome == Outcome::Sent {
                ran += 1;
                let _ = started.send(());
            }
        }
        ran
    }

    fn driver_path() -> PathBuf {
        let mut path = std::env::current_exe().expect("this program has a path");
        path.pop();
        path.pop();
        path.join("zipsay-driver.exe")
    }

    #[derive(Default)]
    struct Totals {
        batches: usize,
        idle: usize,
        killed: usize,
        unexpected_kills: usize,
        late: usize,
        held: usize,
        not_gone: usize,
        slowest_stop: Duration,
        last_effect: Duration,
        last_release: Duration,
    }

    pub fn run() -> ExitCode {
        let arguments: Vec<String> = std::env::args().skip(1).collect();
        let runs = arguments.iter().find_map(|a| a.parse().ok()).unwrap_or(100);
        let with_key = arguments.iter().any(|a| a == "key");
        let seed = std::time::UNIX_EPOCH
            .elapsed()
            .map_or(1, |since| since.as_nanos() as u64 | 1);
        println!(
            "{runs} stops, seed {seed}, using the {}",
            if with_key { "stop key" } else { "stop call" }
        );

        listen();
        let supervisor = with_key
            .then(|| Supervisor::start(StopKey::default()).expect("another app uses the stop key"));
        let mut dice = seed;
        let mut totals = Totals::default();
        for number in 0..runs {
            dice ^= dice << 13;
            dice ^= dice >> 7;
            dice ^= dice << 17;
            let busy_for = Duration::from_micros(dice % 25_000);
            one_stop(&mut totals, busy_for, number % 2 == 1, supervisor.as_ref());
        }

        println!("Batches sent before stops   {}", totals.batches);
        println!("Runs where nothing was sent {}", totals.idle);
        println!("Had to kill the driver      {}", totals.killed);
        println!("  although it wasn't frozen {}", totals.unexpected_kills);
        println!("Slowest stop                {:.1?}", totals.slowest_stop);
        println!("Last key press after a stop {:.1?}", totals.last_effect);
        println!("Last key let go after it    {:.1?}", totals.last_release);
        println!("Presses after {LIMIT:?}       {}", totals.late);
        println!("Keys left held              {}", totals.held);
        println!("Drivers that didn't go away {}", totals.not_gone);
        let passed = totals.late + totals.held + totals.not_gone + totals.idle == 0;
        println!("{}", if passed { "PASSED" } else { "FAILED" });
        if passed {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        }
    }

    fn one_stop(
        totals: &mut Totals,
        busy_for: Duration,
        frozen: bool,
        by_key: Option<&Supervisor>,
    ) {
        SEEN.lock().unwrap_or_else(PoisonError::into_inner).clear();
        let session = Session::start(&driver_path(), TAG).expect("the driver didn't start");
        let session = Arc::new(session);
        let (ended_in, ended) = channel();
        match by_key {
            Some(supervisor) => supervisor.guard(Arc::clone(&session), ended_in),
            None => session.renew().expect("the driver went away"),
        }
        let (started_in, started) = channel();
        let worker = {
            let session = Arc::clone(&session);
            thread::spawn(move || keep_busy(&session, &started_in))
        };
        let began = started.recv_timeout(Duration::from_secs(2));
        began.expect("the driver never did anything");
        thread::sleep(busy_for);
        if frozen {
            assert!(
                freeze(session.process_id()) > 0,
                "the driver couldn't be frozen"
            );
        }

        let pressed = Instant::now();
        let report: StopReport = match by_key {
            Some(_) => {
                let keys = [0x11, 0x10, 0x08];
                let press = keys.iter().map(|key| Input::KeyDown(*key));
                let release = keys.iter().rev().map(|key| Input::KeyUp(*key));
                let combination = Batch::new(press.chain(release).collect());
                let combination = combination.expect("the combination is balanced");
                // Sent without our tag, as a person's remote keyboard would.
                input::send(&combination, NOT_OURS).expect("Windows refused the stop key");
                let ended = ended.recv_timeout(Duration::from_secs(2));
                ended.expect("the stop key did nothing").report
            }
            None => session.stop().expect("nobody else stopped it"),
        };
        let stopped_in = pressed.elapsed();
        totals.batches += worker.join().expect("the worker stopped early");
        // Leave time for anything late to show up.
        thread::sleep((LIMIT + Duration::from_millis(30)).saturating_sub(pressed.elapsed()));

        let seen = SEEN.lock().unwrap_or_else(PoisonError::into_inner);
        // Only presses count. Releases may be our own clean-up after a kill.
        let last_press = seen.iter().rev().find(|event| event.2);
        totals.idle += usize::from(last_press.is_none());
        if let Some((last, _, _)) = last_press {
            let after = last.saturating_duration_since(pressed);
            totals.last_effect = totals.last_effect.max(after);
            totals.late += usize::from(after > LIMIT);
        }
        // When a key was really let go: the first release after its last press.
        for key in [F23, F24] {
            let ours = seen.iter().rev().filter(|event| event.1 == key);
            if let Some(release) = ours.take_while(|event| !event.2).last() {
                let after = release.0.saturating_duration_since(pressed);
                totals.last_release = totals.last_release.max(after);
            }
        }
        for key in [F23, F24] {
            let last_was_press = seen.iter().rev().find(|e| e.1 == key).is_some_and(|e| e.2);
            // SAFETY: only reads the state of a key.
            let down = unsafe { GetAsyncKeyState(i32::from(key)) } < 0;
            totals.held += usize::from(last_was_press || down);
        }
        totals.killed += usize::from(!report.answered);
        totals.unexpected_kills += usize::from(!report.answered && !frozen);
        totals.not_gone += usize::from(!report.gone);
        totals.slowest_stop = totals.slowest_stop.max(stopped_in);
    }
}
