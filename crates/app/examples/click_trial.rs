//! Do our clicks land on the right pixel, and never on our own windows? And do
//! typed letters arrive, without being taken for a person's?
//!
//! `cargo build && cargo run -p zipsay --example click_trial` opens a small
//! target in another program, clicks on it 40 times and types in it. Please keep
//! your hands off the mouse and keyboard: if you use them, Zipsay rightly stops and tries again.
//!
//! Add `swapped` to repeat it with the mouse buttons swapped, as left-handed
//! people have them. That changes the Windows setting for a few seconds.

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    if std::env::args().nth(1).as_deref() == Some("target") {
        window::run();
        std::process::ExitCode::SUCCESS
    } else {
        trial::run()
    }
}

#[cfg(not(windows))]
fn main() {
    println!("This trial only runs on Windows.");
}

/// A window that writes down its clicks and letters in its title.
#[cfg(windows)]
mod window {
    use std::cell::Cell;

    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, KillTimer, MSG,
        PostQuitMessage, RegisterClassW, SetForegroundWindow, SetTimer, SetWindowTextW,
        TranslateMessage, WM_CHAR, WM_DESTROY, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_RBUTTONDOWN,
        WM_RBUTTONUP, WM_TIMER, WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE,
    };
    use windows::core::{HSTRING, PCWSTR, w};

    pub const CLASS: PCWSTR = w!("ZipsayClickTarget");

    /// Two different texts are very unlikely to give the same number.
    pub fn sum_up(sum: i32, unit: u16) -> i32 {
        (sum * 31 + i32::from(unit)) % 1_000_003
    }

    thread_local! {
        /// How many letters, and what they add up to.
        static LETTERS: Cell<(i32, i32)> = const { Cell::new((0, 0)) };
        /// Where the last click was.
        static PLACE: Cell<(i16, i16)> = const { Cell::new((0, 0)) };
        /// Left down, left up, right down, right up.
        static CLICKS: Cell<[u32; 4]> = const { Cell::new([0; 4]) };
    }

    unsafe extern "system" fn on_window(
        window: HWND,
        message: u32,
        first: WPARAM,
        second: LPARAM,
    ) -> LRESULT {
        let which = match message {
            WM_LBUTTONDOWN => 0,
            WM_LBUTTONUP => 1,
            WM_RBUTTONDOWN => 2,
            WM_RBUTTONUP => 3,
            WM_CHAR => {
                let (count, sum) = LETTERS.get();
                LETTERS.set((count + 1, sum_up(sum, first.0 as u16)));
                show(window);
                return LRESULT(0);
            }
            WM_TIMER => {
                // Nobody needs it for this long, so the trial was cut off.
                // SAFETY: plain calls on the thread that owns the window.
                unsafe {
                    let _ = KillTimer(Some(window), 1);
                    PostQuitMessage(0);
                }
                return LRESULT(0);
            }
            WM_DESTROY => return LRESULT(0),
            // SAFETY: passes on exactly what Windows gave us.
            _ => return unsafe { DefWindowProcW(window, message, first, second) },
        };
        let mut clicks = CLICKS.get();
        clicks[which] += 1;
        CLICKS.set(clicks);
        // So that typed letters end up here.
        // SAFETY: a plain call on the thread that owns the window.
        let _ = unsafe { SetForegroundWindow(window) };
        PLACE.set((second.0 as i16, (second.0 >> 16) as i16));
        show(window);
        LRESULT(0)
    }

    fn show(window: HWND) {
        let ([a, b, c, d], (x, y)) = (CLICKS.get(), PLACE.get());
        let (count, sum) = LETTERS.get();
        let title = HSTRING::from(format!("{a} {b} {c} {d} {x} {y} {count} {sum}"));
        // SAFETY: a plain call on the thread that owns the window.
        let _ = unsafe { SetWindowTextW(window, &title) };
    }

    pub fn open(left: i32, top: i32) -> HWND {
        // SAFETY: plain window calls.
        unsafe {
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(on_window),
                lpszClassName: CLASS,
                ..Default::default()
            });
            CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_NOACTIVATE,
                CLASS,
                w!("0 0 0 0 0 0 0 0"),
                WS_POPUP | WS_VISIBLE,
                left,
                top,
                super::SIZE,
                super::SIZE,
                None,
                None,
                None,
                None,
            )
            .expect("the window opens")
        }
    }

    pub fn handle_messages() {
        let mut message = MSG::default();
        // SAFETY: plain calls on the thread that owns the window.
        unsafe {
            while GetMessageW(&mut message, None, 0, 0).0 > 0 {
                // Makes letters out of keys.
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    }

    pub fn run() {
        zipsay_driver::use_real_pixels();
        let window = open(super::TARGET.0, super::TARGET.1);
        // SAFETY: a plain call on the thread that owns the window.
        unsafe { SetTimer(Some(window), 1, 120_000, None) };
        handle_messages();
    }
}

#[cfg(windows)]
const SIZE: i32 = 150;
#[cfg(windows)]
const TARGET: (i32, i32) = (301, 203);
#[cfg(windows)]
const OWN: (i32, i32) = (501, 203);

#[cfg(windows)]
mod trial {
    use std::path::PathBuf;
    use std::process::{Child, Command, ExitCode};
    use std::sync::mpsc;
    use std::thread::{self, sleep};
    use std::time::{Duration, Instant};

    use windows::Win32::Foundation::{HWND, POINT};
    use windows::Win32::UI::Input::KeyboardAndMouse::SwapMouseButton;
    use windows::Win32::UI::WindowsAndMessaging::{
        FindWindowW, GetForegroundWindow, GetPhysicalCursorPos, GetSystemMetrics, GetWindowTextW,
        SM_SWAPBUTTON,
    };
    use zipsay::session::Why;
    use zipsay::supervisor::{StopKey, Supervisor};
    use zipsay::turn::{Blocked, Turn};
    use zipsay_driver::batch::{Batch, Button, Input};
    use zipsay_driver::input;
    use zipsay_driver::text::groups;

    use super::{OWN, SIZE, TARGET, window};

    const TAG: usize = 0x5A49_5053;
    const ROUNDS: i32 = 20;

    struct Target(Child);

    impl Drop for Target {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    /// Swaps the buttons back, whatever happens.
    struct Swapped;

    impl Swapped {
        fn on() -> Self {
            // SAFETY: changes one setting, which `drop` changes back.
            let _ = unsafe { SwapMouseButton(true) };
            Self
        }
    }

    impl Drop for Swapped {
        fn drop(&mut self) {
            // SAFETY: as above.
            let _ = unsafe { SwapMouseButton(false) };
        }
    }

    fn pointer() -> POINT {
        let mut at = POINT::default();
        // SAFETY: `at` is valid for writing.
        let _ = unsafe { GetPhysicalCursorPos(&mut at) };
        at
    }

    fn batch(x: i32, y: i32, button: Button) -> Batch {
        let click = vec![Input::MoveTo { x, y }, Input::Click(button)];
        Batch::new(click).expect("it says where to click")
    }

    fn report(window: HWND) -> Vec<i32> {
        let mut text = [0; 100];
        // SAFETY: Windows writes no more than the array holds.
        let length = unsafe { GetWindowTextW(window, &mut text) };
        let text = String::from_utf16_lossy(&text[..length as usize]);
        text.split(' ').filter_map(|n| n.parse().ok()).collect()
    }

    fn driver_path() -> PathBuf {
        let mut path = std::env::current_exe().expect("this program has a path");
        path.pop();
        path.pop();
        path.join("zipsay-driver.exe")
    }

    /// Runs a batch in a new turn whenever a person interfered.
    struct Turns<'a> {
        supervisor: &'a Supervisor,
        turn: Option<(Turn, mpsc::Receiver<zipsay::session::Ended>)>,
        disturbed: usize,
    }

    impl Turns<'_> {
        /// `None` means that a person interfered, so nothing can be concluded.
        fn run(&mut self, batch: &Batch) -> Option<Result<(), Blocked>> {
            let (turn, ended) = self.turn.get_or_insert_with(|| {
                let key = StopKey::default();
                Turn::start(&driver_path(), TAG, self.supervisor, key, vec![])
                    .expect("the turn starts")
            });
            let result = turn.run(batch);
            if result == Err(Blocked::Ended) {
                let why = ended.recv_timeout(Duration::from_secs(1)).map(|e| e.why);
                self.turn = None;
                self.disturbed += 1;
                assert!(self.disturbed < 50, "someone keeps using this computer");
                assert!(matches!(why, Ok(Why::Person(_))), "it ended: {why:?}");
                sleep(Duration::from_millis(500));
                return None;
            }
            Some(result)
        }
    }

    fn on_target(turns: &mut Turns, target: HWND, name: &str) -> bool {
        let mut right = 0;
        let mut rounds = 0;
        while rounds < ROUNDS * 2 {
            let button = [Button::Left, Button::Right][(rounds % 2) as usize];
            // Different spots, among them the corners.
            let (x, y) = ((rounds * 37) % SIZE, SIZE - 1 - (rounds * 53) % SIZE);
            let mut wanted = report(target);
            match turns.run(&batch(TARGET.0 + x, TARGET.1 + y, button)) {
                None => continue,
                Some(result) => {
                    rounds += 1;
                    let first = if button == Button::Left { 0 } else { 2 };
                    wanted[first] += 1;
                    wanted[first + 1] += 1;
                    wanted[4] = x;
                    wanted[5] = y;
                    let asked = Instant::now();
                    while report(target) != wanted && asked.elapsed() < Duration::from_millis(500) {
                        sleep(Duration::from_millis(2));
                    }
                    let got = report(target);
                    if result == Ok(()) && got == wanted {
                        right += 1;
                    } else {
                        println!("  {button:?}: {result:?}, got {got:?}, wanted {wanted:?}");
                    }
                }
            }
        }
        println!("{name}: {right} of {rounds} clicks landed exactly right");
        right == rounds
    }

    /// Every letter must arrive, and must count as our own.
    fn letters(turns: &mut Turns, target: HWND) -> bool {
        let text = "Hello, سلام 日本語 😀 é! ".repeat(8);
        let groups = groups(&text).expect("it's text");
        let mut wanted = report(target);
        let mut right = 0;
        let mut done = 0;
        while done < groups.len() {
            // SAFETY: only asks which window is in front.
            if unsafe { GetForegroundWindow() } != target {
                println!("Letters: skipped, because another window is in front");
                return false;
            }
            let Some(result) = turns.run(&groups[done]) else {
                // A part of it may have arrived.
                sleep(Duration::from_millis(100));
                wanted = report(target);
                continue;
            };
            done += 1;
            for input in groups[done - 1].inputs() {
                if let Input::Letter(unit) = *input {
                    wanted[6] += 1;
                    wanted[7] = window::sum_up(wanted[7], unit);
                }
            }
            let asked = Instant::now();
            while report(target) != wanted && asked.elapsed() < Duration::from_millis(500) {
                sleep(Duration::from_millis(2));
            }
            if result == Ok(()) && report(target) == wanted {
                right += 1;
            } else {
                println!("  {result:?}, got {:?}, wanted {wanted:?}", report(target));
                wanted = report(target);
            }
        }
        let interfered = turns.disturbed;
        println!(
            "Letters: {right} of {done} groups arrived, interrupted {interfered} times so far"
        );
        right == done
    }

    fn on_our_own(turns: &mut Turns) -> bool {
        let (tell, told) = mpsc::channel();
        thread::spawn(move || {
            let own = window::open(OWN.0, OWN.1);
            let _ = tell.send(own.0 as usize);
            window::handle_messages();
        });
        let own = HWND(told.recv().expect("our window opens") as *mut _);
        let middle = (OWN.0 + SIZE / 2, OWN.1 + SIZE / 2);
        let click = batch(middle.0, middle.1, Button::Left);
        let (x, y) = middle;
        let wheel = Batch::new(vec![Input::MoveTo { x, y }, Input::Wheel(120)]);
        let wheel = wheel.expect("it is balanced");
        let mut refused = true;
        for batch in [&click, &wheel] {
            let result = loop {
                if let Some(result) = turns.run(batch) {
                    break result;
                }
            };
            refused &= result == Err(Blocked::Wait);
        }
        sleep(Duration::from_millis(100));
        let untouched = report(own) == [0; 8];
        println!("Our own window: refused {refused}, untouched {untouched}");
        refused && untouched
    }

    pub fn run() -> ExitCode {
        zipsay_driver::use_real_pixels();
        let before = pointer();
        let this = std::env::current_exe().expect("this program has a path");
        let child = Command::new(this).arg("target").spawn();
        let _target = Target(child.expect("the target starts"));
        let started = Instant::now();
        let target = loop {
            // SAFETY: only looks for a window.
            if let Ok(window) = unsafe { FindWindowW(window::CLASS, None) } {
                break window;
            }
            assert!(started.elapsed() < Duration::from_secs(5), "no target");
            sleep(Duration::from_millis(20));
        };
        sleep(Duration::from_millis(100));

        let supervisor =
            Supervisor::start(StopKey::default()).expect("another app uses the stop key");
        let mut turns = Turns {
            supervisor: &supervisor,
            turn: None,
            disturbed: 0,
        };
        let mut passed = on_target(&mut turns, target, "Usual buttons");
        passed &= letters(&mut turns, target);
        passed &= on_our_own(&mut turns);
        // SAFETY: only asks for a setting.
        let already = unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0;
        if std::env::args().nth(1).as_deref() == Some("swapped") && !already {
            let _swapped = Swapped::on();
            passed &= on_target(&mut turns, target, "Swapped buttons");
        }
        drop(turns);
        let POINT { x, y } = before;
        if let Ok(back) = Batch::new(vec![Input::MoveTo { x, y }]) {
            let _ = input::send(&back, TAG);
            passed &= pointer() == before;
        }
        println!("{}", if passed { "PASSED" } else { "FAILED" });
        if passed {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        }
    }
}
