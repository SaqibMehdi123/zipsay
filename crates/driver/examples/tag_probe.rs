//! Does the tag on our own input survive this computer's drivers?
//!
//! Run it with `cargo run -p zipsay-driver --example tag_probe` and keep your
//! hands off for a few seconds. It sends tiny movements and scrolls that cancel
//! out, and F24. Your own input is only counted, never recorded.

#[cfg(windows)]
fn main() -> windows::core::Result<std::process::ExitCode> {
    probe::run()
}

#[cfg(not(windows))]
fn main() {
    println!("This probe only runs on Windows.");
}

#[cfg(windows)]
mod probe {
    use std::process::ExitCode;
    use std::sync::Mutex;
    use std::thread;
    use std::time::Duration;

    use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, GetMessageW, KBDLLHOOKSTRUCT, LLKHF_INJECTED, LLMHF_INJECTED, MSG,
        MSLLHOOKSTRUCT, PostThreadMessageW, SetWindowsHookExW, UnhookWindowsHookEx, WH_KEYBOARD_LL,
        WH_MOUSE_LL, WM_MOUSEHWHEEL, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_QUIT,
    };
    use zipsay_driver::batch::{Batch, Input};
    use zipsay_driver::input::send;

    const TAG: usize = 0x5A49_5053;
    const ROUNDS: usize = 150;
    const F24: u16 = 0x87;
    const NAMES: [&str; 5] = ["move", "wheel", "side wheel", "key", "other"];

    /// For each kind of event: tagged, injected without our tag, not injected.
    static SEEN: Mutex<[[usize; 3]; 5]> = Mutex::new([[0; 3]; 5]);

    fn sent(inputs: Vec<Input>) -> bool {
        Batch::new(inputs).is_ok_and(|batch| send(&batch, TAG).is_ok())
    }

    fn count(kind: usize, injected: bool, extra: usize) {
        let column = match (injected, extra == TAG) {
            (true, true) => 0,
            (true, false) => 1,
            (false, _) => 2,
        };
        SEEN.lock().unwrap_or_else(|e| e.into_inner())[kind][column] += 1;
    }

    unsafe extern "system" fn on_mouse(code: i32, message: WPARAM, data: LPARAM) -> LRESULT {
        if code >= 0 {
            // SAFETY: for this hook, Windows passes a valid MSLLHOOKSTRUCT when code >= 0.
            let info = unsafe { &*(data.0 as *const MSLLHOOKSTRUCT) };
            let kind = match message.0 as u32 {
                WM_MOUSEMOVE => 0,
                WM_MOUSEWHEEL => 1,
                WM_MOUSEHWHEEL => 2,
                _ => 4,
            };
            count(kind, info.flags & LLMHF_INJECTED != 0, info.dwExtraInfo);
        }
        // SAFETY: passes on exactly what Windows gave us.
        unsafe { CallNextHookEx(None, code, message, data) }
    }

    unsafe extern "system" fn on_key(code: i32, message: WPARAM, data: LPARAM) -> LRESULT {
        if code >= 0 {
            // SAFETY: for this hook, Windows passes a valid KBDLLHOOKSTRUCT when code >= 0.
            let info = unsafe { &*(data.0 as *const KBDLLHOOKSTRUCT) };
            count(3, info.flags.0 & LLKHF_INJECTED.0 != 0, info.dwExtraInfo);
        }
        // SAFETY: passes on exactly what Windows gave us.
        unsafe { CallNextHookEx(None, code, message, data) }
    }

    pub fn run() -> windows::core::Result<ExitCode> {
        // SAFETY: both callbacks match the types these hooks need and live as long as the program.
        let (mouse, keys) = unsafe {
            (
                SetWindowsHookExW(WH_MOUSE_LL, Some(on_mouse), None, 0)?,
                SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), None, 0)?,
            )
        };
        // SAFETY: takes no arguments and can't fail.
        let main_thread = unsafe { GetCurrentThreadId() };
        let sender = thread::spawn(move || {
            thread::sleep(Duration::from_millis(300));
            let mut failed = 0;
            for _ in 0..ROUNDS {
                for sign in [1, -1] {
                    for input in [
                        Input::MoveBy { dx: sign, dy: 0 },
                        Input::Wheel(sign),
                        Input::SideWheel(sign),
                    ] {
                        failed += usize::from(!sent(vec![input]));
                        thread::sleep(Duration::from_millis(4));
                    }
                }
                let press = vec![Input::KeyDown(F24), Input::KeyUp(F24)];
                failed += usize::from(!sent(press));
            }
            thread::sleep(Duration::from_millis(500));
            // SAFETY: only posts a message to a thread that is still running.
            let asked = unsafe { PostThreadMessageW(main_thread, WM_QUIT, WPARAM(0), LPARAM(0)) };
            (failed, asked.is_ok())
        });

        let mut message = MSG::default();
        // SAFETY: `message` is valid for writing. Hooks are called from inside this wait.
        while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {}
        // SAFETY: both handles came from SetWindowsHookExW above and are released once.
        unsafe {
            UnhookWindowsHookEx(mouse)?;
            UnhookWindowsHookEx(keys)?;
        }

        let (failed, _) = sender.join().expect("the sending thread stopped early");
        let seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
        println!(
            "Sent {} of each kind. Refused by Windows: {failed}",
            ROUNDS * 2
        );
        println!("{:<12}{:>8}{:>10}{:>10}", "", "tagged", "tag lost", "yours");
        for (name, [tagged, lost, device]) in NAMES.iter().zip(seen.iter()) {
            println!("{name:<12}{tagged:>8}{lost:>10}{device:>10}");
        }
        let all_tagged = seen[..4].iter().all(|kind| kind[0] == ROUNDS * 2);
        Ok(if all_tagged {
            println!("Every tag survived.");
            ExitCode::SUCCESS
        } else {
            println!("Some tags are missing on this computer.");
            ExitCode::FAILURE
        })
    }
}
