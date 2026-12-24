//! Does Zipsay stop when a person takes over, and only then?
//!
//! `cargo build && cargo run -p zipsay --example takeover_trial -- 20` lets a
//! driver press F24 over and over, then plays a person who scrolls, types, moves
//! the mouse, taps Shift or presses the stop key. If you use the computer
//! meanwhile, it rightly stops for you, so that round is played again. Add a
//! word such as `stop` to play only the cases that mention it.

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    trial::run()
}

#[cfg(not(windows))]
fn main() {
    println!("This trial only runs on Windows.");
}

#[cfg(windows)]
mod trial {
    use std::path::PathBuf;
    use std::process::ExitCode;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc::{Receiver, channel};
    use std::thread::{self, JoinHandle, sleep};
    use std::time::{Duration, Instant};

    use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, GetMessageW, KBDLLHOOKSTRUCT, LLKHF_INJECTED, LLMHF_INJECTED, MSG,
        MSLLHOOKSTRUCT, SetWindowsHookExW, WH_KEYBOARD_LL, WH_MOUSE_LL,
    };
    use zipsay::session::{Ended, Why};
    use zipsay::supervisor::{StopKey, Supervisor};
    use zipsay::turn::{Blocked, Turn};
    use zipsay_driver::batch::{Batch, Input};
    use zipsay_driver::input;
    use zipsay_guard::Rule;

    const TAG: usize = 0x5A49_5053;
    /// A person's input doesn't carry our tag.
    const NO_TAG: usize = 0;
    const F24: u16 = 0x87;
    const SHIFT: u16 = 0xA0;
    /// A key code that no keyboard has, so no app reacts to it.
    const NO_SUCH_KEY: u16 = 0xE8;
    const UNDISTURBED: Duration = Duration::from_secs(5);

    /// What the person does, and what Zipsay should make of it.
    const CASES: [(&str, fn(), Why); 5] = [
        ("scrolls", scroll, Why::Person(Rule::Wheel)),
        ("types", press_key, Why::Person(Rule::Key)),
        ("moves the mouse", move_mouse, Why::Person(Rule::Movement)),
        ("taps Shift, then types", tap_shift, Why::Person(Rule::Key)),
        ("presses the stop key", press_stop_key, Why::StopKey),
    ];

    /// Input from a real mouse, touchpad or keyboard.
    static REAL_INPUT: AtomicUsize = AtomicUsize::new(0);

    unsafe extern "system" fn on_key(code: i32, message: WPARAM, data: LPARAM) -> LRESULT {
        if code >= 0 {
            // SAFETY: for this hook, Windows passes a valid KBDLLHOOKSTRUCT when code >= 0.
            let info = unsafe { &*(data.0 as *const KBDLLHOOKSTRUCT) };
            let real = !info.flags.contains(LLKHF_INJECTED);
            REAL_INPUT.fetch_add(usize::from(real), Ordering::SeqCst);
        }
        // SAFETY: passes on exactly what Windows gave us.
        unsafe { CallNextHookEx(None, code, message, data) }
    }

    unsafe extern "system" fn on_mouse(code: i32, message: WPARAM, data: LPARAM) -> LRESULT {
        if code >= 0 {
            // SAFETY: for this hook, Windows passes a valid MSLLHOOKSTRUCT when code >= 0.
            let info = unsafe { &*(data.0 as *const MSLLHOOKSTRUCT) };
            let real = info.flags & LLMHF_INJECTED == 0;
            REAL_INPUT.fetch_add(usize::from(real), Ordering::SeqCst);
        }
        // SAFETY: passes on exactly what Windows gave us.
        unsafe { CallNextHookEx(None, code, message, data) }
    }

    fn notice_real_input() {
        thread::spawn(|| {
            // SAFETY: the callbacks match their hooks and live as long as the program.
            unsafe {
                let keys = SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), None, 0);
                let mouse = SetWindowsHookExW(WH_MOUSE_LL, Some(on_mouse), None, 0);
                keys.and(mouse).expect("Windows refused a hook");
                let mut message = MSG::default();
                // The hooks are called in here.
                while GetMessageW(&mut message, None, 0, 0).0 > 0 {}
            }
        });
        sleep(Duration::from_millis(200));
    }

    /// Plays a round until nobody interferes. Gives up after many attempts.
    fn alone<T>(mut round: impl FnMut() -> T) -> T {
        for _ in 0..50 {
            let before = REAL_INPUT.load(Ordering::SeqCst);
            let result = round();
            if REAL_INPUT.load(Ordering::SeqCst) == before {
                return result;
            }
            sleep(Duration::from_millis(500));
        }
        panic!("someone keeps using this computer, so try again later");
    }

    fn batch(inputs: Vec<Input>) -> Batch {
        Batch::new(inputs).expect("it is balanced")
    }

    fn send(inputs: Vec<Input>) {
        input::send(&batch(inputs), NO_TAG).expect("Windows refused the input");
    }

    fn tap(key: u16) -> Vec<Input> {
        vec![Input::KeyDown(key), Input::KeyUp(key)]
    }

    fn scroll() {
        // Far less than a notch, so nothing really scrolls.
        send(vec![Input::Wheel(1)]);
    }

    fn press_key() {
        send(tap(NO_SUCH_KEY));
    }

    fn move_mouse() {
        // There and back, so a corner of the screen can't hide the movement.
        for (dx, dy) in [(20, 20), (-20, -20)] {
            for _ in 0..4 {
                send(vec![Input::MoveBy { dx, dy }]);
                sleep(Duration::from_millis(5));
            }
        }
    }

    /// Shift alone must not end anything, but the key after it must.
    fn tap_shift() {
        send(tap(SHIFT));
        sleep(Duration::from_millis(30));
        press_key();
    }

    fn press_stop_key() {
        let keys = [0x11, 0x10, 0x08];
        let down = keys.iter().map(|key| Input::KeyDown(*key));
        let up = keys.iter().rev().map(|key| Input::KeyUp(*key));
        send(down.chain(up).collect());
    }

    fn driver_path() -> PathBuf {
        let mut path = std::env::current_exe().expect("this program has a path");
        path.pop();
        path.pop();
        path.join("zipsay-driver.exe")
    }

    /// A turn that keeps pressing F24 until it ends.
    struct Busy {
        ended: Receiver<Ended>,
        started: Receiver<()>,
        /// Returns when each press was done.
        worker: JoinHandle<Vec<Instant>>,
    }

    impl Busy {
        fn start(supervisor: &Supervisor) -> Self {
            let turn = Turn::start(&driver_path(), TAG, supervisor, StopKey::default(), vec![]);
            let (turn, ended) = turn.expect("the turn didn't start");
            let (started_in, started) = channel();
            let worker = thread::spawn(move || {
                let batch = batch(tap(F24));
                let mut pressed = Vec::new();
                loop {
                    match turn.run(&batch) {
                        Ok(()) => {
                            pressed.push(Instant::now());
                            let _ = started_in.send(());
                        }
                        Err(Blocked::Wait) => sleep(Duration::from_millis(1)),
                        Err(_) => return pressed,
                    }
                }
            });
            Self {
                ended,
                started,
                worker,
            }
        }

        fn ended_within(&self, time: Duration) -> Option<Why> {
            self.ended.recv_timeout(time).ok().map(|ended| ended.why)
        }

        fn presses(self) -> Vec<Instant> {
            self.worker.join().expect("the worker stopped early")
        }
    }

    /// With nobody there, it must keep going.
    fn undisturbed(supervisor: &Supervisor) -> bool {
        let busy = Busy::start(supervisor);
        let why = busy.ended_within(UNDISTURBED);
        if why.is_none() {
            press_key();
        }
        let count = busy.presses().len();
        match why {
            None => println!("Nobody there: {count} presses in {UNDISTURBED:?}, never stopped"),
            Some(why) => println!("Nobody there: stopped after {count} presses: {why:?}"),
        }
        why.is_none() && count > 0
    }

    pub fn run() -> ExitCode {
        let runs = std::env::args().nth(1).and_then(|a| a.parse().ok());
        let runs: u64 = runs.unwrap_or(20);
        let only = std::env::args().nth(2).unwrap_or_default();
        let supervisor =
            Supervisor::start(StopKey::default()).expect("another app uses the stop key");
        notice_real_input();
        let mut passed = alone(|| undisturbed(&supervisor));

        for (name, act, expected) in CASES {
            if !name.contains(&only) {
                continue;
            }
            let (mut right, mut slowest) = (0, Duration::ZERO);
            for number in 0..runs {
                let (why, presses, acted) = alone(|| {
                    let busy = Busy::start(&supervisor);
                    // Fails only if the turn is already over, which shows below.
                    let _ = busy.started.recv_timeout(Duration::from_secs(1));
                    sleep(Duration::from_millis(number * 7 % 30));
                    act();
                    let acted = Instant::now();
                    let why = busy.ended_within(Duration::from_secs(1));
                    if why.is_none() {
                        // Ends the turn, so that the worker can finish.
                        press_key();
                    }
                    (why, busy.presses(), acted)
                });
                if why == Some(expected) && !presses.is_empty() {
                    right += 1;
                } else {
                    let count = presses.len();
                    println!("  expected {expected:?}, got {why:?} after {count} presses");
                }
                if let Some(last) = presses.last() {
                    slowest = slowest.max(last.saturating_duration_since(acted));
                }
            }
            println!("A person {name}: {right} of {runs} right, last press {slowest:.1?} later");
            passed &= right == runs;
        }
        println!("{}", if passed { "PASSED" } else { "FAILED" });
        if passed {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        }
    }
}
