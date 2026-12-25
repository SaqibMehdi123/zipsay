//! Is the command bar quick, and does it give the focus back?
//!
//! `cargo run --release -p zipsay --example bar_trial -- 100` opens the bar 100
//! times with its key combination, types into it and sends it off. Don't type
//! yourself while it runs. `show` starts the bar and prints what you type, until you
//! type "quit".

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
    use std::process::ExitCode;
    use std::sync::mpsc::channel;
    use std::thread::{self, sleep};
    use std::time::{Duration, Instant};

    use windows::Win32::Foundation::{HWND, POINT, RECT};
    use windows::Win32::System::ProcessStatus::{
        K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
    };
    use windows::Win32::System::Threading::GetCurrentProcess;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBD_EVENT_FLAGS, KEYBDINPUT,
        KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEINPUT,
        SendInput, VIRTUAL_KEY, VK_CONTROL, VK_ESCAPE, VK_RETURN, VK_SHIFT, VK_SPACE,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DispatchMessageW, FindWindowExW, GUITHREADINFO, GetCursorPos,
        GetForegroundWindow, GetGUIThreadInfo, GetMessageW, GetWindowRect,
        GetWindowThreadProcessId, IsWindowVisible, MSG, SMTO_NORMAL, SendMessageTimeoutW,
        SetCursorPos, WM_NULL, WS_EX_TOPMOST, WS_OVERLAPPEDWINDOW, WS_VISIBLE,
    };
    use windows::core::w;
    use zipsay::ui::bar::{Bar, OpenKey};

    const LIMIT: Duration = Duration::from_millis(150);

    fn send_input(inputs: &[INPUT]) {
        // SAFETY: the inputs are fully set up, and the size is the real one.
        let sent = unsafe { SendInput(inputs, size_of::<INPUT>() as i32) };
        assert_eq!(sent as usize, inputs.len(), "Windows refused the input");
    }

    fn key(which: VIRTUAL_KEY, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: which,
                    wScan: scan,
                    dwFlags: flags,
                    ..Default::default()
                },
            },
        }
    }

    /// Presses the keys in order, then lets go of them.
    fn press(keys: &[VIRTUAL_KEY]) {
        let down = keys.iter().map(|k| key(*k, 0, KEYBD_EVENT_FLAGS(0)));
        let up = keys.iter().rev().map(|k| key(*k, 0, KEYEVENTF_KEYUP));
        send_input(&down.chain(up).collect::<Vec<_>>());
    }

    fn write(text: &str) {
        let nothing = VIRTUAL_KEY(0);
        let letters = text.encode_utf16().flat_map(|unit| {
            [KEYEVENTF_UNICODE, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP]
                .map(|flags| key(nothing, unit, flags))
        });
        send_input(&letters.collect::<Vec<_>>());
    }

    /// A plain window that plays the app the person was using.
    fn other_app() -> HWND {
        let (ready_in, ready) = channel();
        thread::spawn(move || {
            // SAFETY: plain window calls on the thread that runs their messages.
            unsafe {
                let window = CreateWindowExW(
                    WS_EX_TOPMOST,
                    w!("STATIC"),
                    w!("Another app"),
                    WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                    40,
                    40,
                    300,
                    120,
                    None,
                    None,
                    None,
                    None,
                );
                let window = window.expect("the window opens");
                let _ = ready_in.send(window.0 as usize);
                let mut message = MSG::default();
                while GetMessageW(&mut message, None, 0, 0).0 > 0 {
                    DispatchMessageW(&message);
                }
            }
        });
        HWND(ready.recv().expect("the window opens") as *mut _)
    }

    fn click(window: HWND) {
        let mouse = |dw_flags| INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dwFlags: dw_flags,
                    ..Default::default()
                },
            },
        };
        let (mut area, mut before) = (RECT::default(), POINT::default());
        // SAFETY: both are valid for writing.
        unsafe {
            let _ = GetWindowRect(window, &mut area);
            let _ = GetCursorPos(&mut before);
            let _ = SetCursorPos((area.left + area.right) / 2, area.top + 15);
        }
        send_input(&[mouse(MOUSEEVENTF_LEFTDOWN), mouse(MOUSEEVENTF_LEFTUP)]);
        sleep(Duration::from_millis(100));
        // SAFETY: only sets the pointer's position.
        let _ = unsafe { SetCursorPos(before.x, before.y) };
    }

    fn front() -> HWND {
        // SAFETY: only asks which window is in front.
        unsafe { GetForegroundWindow() }
    }

    fn wait_until(mut done: impl FnMut() -> bool) -> bool {
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(1) {
            if done() {
                return true;
            }
            thread::yield_now();
        }
        false
    }

    /// Visible, in front, and with the cursor in the text box.
    fn is_open(bar: HWND) -> bool {
        // SAFETY: every pointer is valid for the length of its call.
        unsafe {
            if front() != bar || !IsWindowVisible(bar).as_bool() {
                return false;
            }
            let mut info = GUITHREADINFO {
                cbSize: size_of::<GUITHREADINFO>() as u32,
                ..Default::default()
            };
            let text = FindWindowExW(Some(bar), None, w!("EDIT"), None);
            let thread = GetWindowThreadProcessId(bar, None);
            GetGUIThreadInfo(thread, &mut info).is_ok()
                && text.is_ok_and(|text| text == info.hwndFocus)
        }
    }

    /// Returns once the bar has finished drawing itself.
    fn wait_for_paint(bar: HWND) {
        // SAFETY: an empty message, which is answered when the earlier work is done.
        unsafe {
            SendMessageTimeoutW(
                bar,
                WM_NULL,
                Default::default(),
                Default::default(),
                SMTO_NORMAL,
                1_000,
                None,
            )
        };
    }

    /// Megabytes that belong to this program alone, and all it has in memory.
    fn memory() -> (usize, usize) {
        let mut counters = PROCESS_MEMORY_COUNTERS_EX::default();
        let size = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
        // SAFETY: Windows accepts the longer struct when told its size.
        let _ = unsafe {
            K32GetProcessMemoryInfo(
                GetCurrentProcess(),
                (&raw mut counters).cast::<PROCESS_MEMORY_COUNTERS>(),
                size,
            )
        };
        let megabytes = |bytes: usize| bytes / (1 << 20);
        (
            megabytes(counters.PrivateUsage),
            megabytes(counters.WorkingSetSize),
        )
    }

    pub fn run() -> ExitCode {
        let argument = std::env::args().nth(1).unwrap_or_default();
        let (typed_in, typed) = channel();
        let bar = Bar::start(OpenKey::default(), typed_in).expect("another app uses the keys");
        if argument == "show" {
            println!("Press Ctrl + Shift + Space.");
            while let Ok(text) = typed.recv() {
                println!("You typed: {text}");
                if text == "quit" {
                    break;
                }
            }
            return ExitCode::SUCCESS;
        }

        let runs: usize = argument.parse().unwrap_or(50);
        let bar_window = bar.window();
        let other = other_app();
        sleep(Duration::from_millis(300));
        let (own, all) = memory();
        println!("Memory while waiting: {own} MB of its own, {all} MB in all");
        click(other);
        assert!(front() == other, "the other window should be in front");

        let mut times = Vec::new();
        let (mut never_opened, mut wrong_text, mut focus_lost) = (0, 0, 0);
        for number in 0..runs {
            let started = Instant::now();
            press(&[VK_CONTROL, VK_SHIFT, VK_SPACE]);
            if !wait_until(|| is_open(bar_window)) {
                never_opened += 1;
                continue;
            }
            wait_for_paint(bar_window);
            times.push(started.elapsed());

            if number % 5 == 4 {
                press(&[VK_ESCAPE]);
            } else {
                // Letters from three alphabets, and one that takes two units.
                let wanted = format!("open فائل ファイル 🗂 {number}");
                write(&format!(" {wanted} "));
                press(&[VK_RETURN]);
                let got = typed.recv_timeout(Duration::from_secs(1));
                wrong_text += usize::from(got.as_deref() != Ok(wanted.as_str()));
            }
            focus_lost += usize::from(!wait_until(|| front() == other));
        }

        times.sort();
        let at = |part: usize| {
            times
                .get(times.len() * part / 100)
                .copied()
                .unwrap_or_default()
        };
        println!("Opened {} of {runs} times", times.len());
        println!(
            "Until ready: middle {:.1?}, 95% within {:.1?}, slowest {:.1?}",
            at(50),
            at(95),
            times.last().copied().unwrap_or_default()
        );
        println!("Wrong text {wrong_text}, focus not given back {focus_lost}");
        let (own, all) = memory();
        println!("Memory afterwards: {own} MB of its own, {all} MB in all");
        let passed = never_opened + wrong_text + focus_lost == 0 && at(95) <= LIMIT;
        println!("{}", if passed { "PASSED" } else { "FAILED" });
        if passed {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        }
    }
}
