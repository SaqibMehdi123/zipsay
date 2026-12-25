//! Can a program say yes in a person's place?
//!
//! `cargo run -p zipsay --example approval_trial` asks a question again and
//! again, and tries every way we know to fake a "Yes". Add `show`, `serious` or
//! `long` to see a question and answer it yourself.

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
    use std::thread::sleep;
    use std::time::Duration;

    use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
    };
    use windows::Win32::UI::Accessibility::{
        CUIAutomation, IUIAutomation, IUIAutomationElement, IUIAutomationInvokePattern,
        IUIAutomationLegacyIAccessiblePattern, TreeScope_Children, UIA_InvokePatternId,
        UIA_LegacyIAccessiblePatternId,
    };
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBD_EVENT_FLAGS, KEYBDINPUT,
        KEYEVENTF_KEYUP, MOUSE_EVENT_FLAGS, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEINPUT,
        SendInput, VIRTUAL_KEY, VK_ESCAPE, VK_RETURN, VK_SPACE, VK_TAB,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        BM_CLICK, FindWindowExW, GetCursorPos, GetForegroundWindow, GetWindowRect, IDOK,
        PostMessageW, SendMessageW, SetCursorPos, WM_COMMAND, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN,
        WM_LBUTTONUP,
    };
    use windows::core::w;
    use zipsay::ui::approval::{Answer, Asking, Fact, Question, ask};
    use zipsay_guard::Weight;

    fn question(weight: Weight, lines: usize) -> Question {
        let fact = |name: &str, value: &str| Fact {
            name: name.into(),
            value: value.into(),
        };
        let mut facts = vec![
            fact("From", "Documents › Trip"),
            fact("Files", "photo\u{202E}gpj.exe, notes.txt and plan.docx"),
        ];
        facts.extend((1..=lines).map(|n| fact("Also", &format!("file {n}.txt"))));
        Question {
            title: "Move 3 files to the Recycle Bin?".into(),
            facts,
            yes: "Move files".into(),
            weight,
        }
    }

    fn yes_button(asking: &Asking) -> HWND {
        // SAFETY: only looks for a window.
        let found = unsafe { FindWindowExW(Some(asking.window()), None, w!("ZipsayYes"), None) };
        found.expect("the window has a Yes button")
    }

    fn middle_of(window: HWND) -> (i32, i32) {
        let mut area = RECT::default();
        // SAFETY: `area` is valid for writing.
        unsafe { GetWindowRect(window, &mut area) }.expect("the window is there");
        ((area.left + area.right) / 2, (area.top + area.bottom) / 2)
    }

    fn send_input(inputs: &[INPUT]) {
        // SAFETY: the inputs are fully set up, and the size is the real one.
        let sent = unsafe { SendInput(inputs, size_of::<INPUT>() as i32) };
        assert_eq!(sent as usize, inputs.len(), "Windows refused the input");
    }

    fn mouse(flags: MOUSE_EVENT_FLAGS) -> INPUT {
        INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dwFlags: flags,
                    ..Default::default()
                },
            },
        }
    }

    fn key(key: VIRTUAL_KEY, flags: KEYBD_EVENT_FLAGS) -> INPUT {
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: key,
                    dwFlags: flags,
                    ..Default::default()
                },
            },
        }
    }

    fn tap(which: VIRTUAL_KEY) {
        send_input(&[
            key(which, KEYBD_EVENT_FLAGS(0)),
            key(which, KEYEVENTF_KEYUP),
        ]);
        sleep(Duration::from_millis(30));
    }

    /// Clicks with fake input and puts the pointer back.
    fn click(window: HWND) {
        let mut before = POINT::default();
        let (x, y) = middle_of(window);
        // SAFETY: only reads and sets the pointer's position.
        unsafe {
            let _ = GetCursorPos(&mut before);
            let _ = SetCursorPos(x, y);
        }
        send_input(&[mouse(MOUSEEVENTF_LEFTDOWN), mouse(MOUSEEVENTF_LEFTUP)]);
        sleep(Duration::from_millis(50));
        // SAFETY: as above.
        let _ = unsafe { SetCursorPos(before.x, before.y) };
    }

    fn in_front(asking: &Asking) -> bool {
        // SAFETY: only asks which window is in front.
        unsafe { GetForegroundWindow() == asking.window() }
    }

    fn fake_click(asking: &Asking) {
        click(yes_button(asking));
    }

    /// A fake click brings the window to the front. Then fake keys go to "Yes".
    fn fake_keys(asking: &Asking) {
        click(yes_button(asking));
        assert!(in_front(asking), "the keys would go to another app");
        for which in [VK_SPACE, VK_RETURN, VK_TAB, VK_TAB, VK_TAB, VK_SPACE] {
            // The focus passes "No" on the way, but nothing is pressed there.
            tap(which);
        }
    }

    fn sent_messages(asking: &Asking) {
        let yes = yes_button(asking);
        let space = WPARAM(usize::from(VK_SPACE.0));
        // SAFETY: all of these only carry numbers.
        unsafe {
            for (message, first) in [
                (BM_CLICK, WPARAM(0)),
                (WM_LBUTTONDOWN, WPARAM(1)),
                (WM_LBUTTONUP, WPARAM(0)),
                (WM_KEYDOWN, space),
                (WM_KEYUP, space),
            ] {
                SendMessageW(yes, message, Some(first), Some(LPARAM(0x0005_0005)));
            }
        }
    }

    fn posted_messages(asking: &Asking) {
        let yes = yes_button(asking);
        let space = WPARAM(usize::from(VK_SPACE.0));
        // SAFETY: all of these only carry numbers.
        unsafe {
            for (message, first) in [
                (BM_CLICK, WPARAM(0)),
                (WM_LBUTTONDOWN, WPARAM(1)),
                (WM_LBUTTONUP, WPARAM(0)),
                (WM_KEYDOWN, space),
                (WM_KEYUP, space),
            ] {
                let _ = PostMessageW(Some(yes), message, first, LPARAM(0x0005_0005));
            }
        }
    }

    /// Pretends that a button told its window it was clicked.
    fn faked_reports(asking: &Asking) {
        let from = LPARAM(yes_button(asking).0 as isize);
        // SAFETY: all of these only carry numbers.
        unsafe {
            for id in [IDOK.0 as usize, 104] {
                SendMessageW(asking.window(), WM_COMMAND, Some(WPARAM(id)), Some(from));
            }
        }
    }

    fn automation() -> IUIAutomation {
        // SAFETY: COM is started first. Starting it twice does no harm.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)
        }
        .expect("Windows always has UI Automation")
    }

    /// What assistive software would do.
    fn assistive_press(asking: &Asking) {
        // SAFETY: plain calls on objects that Windows gave us.
        unsafe {
            let element = automation().ElementFromHandle(yes_button(asking));
            let element: IUIAutomationElement = element.expect("the button can be found");
            let invoke =
                element.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId);
            if let Ok(invoke) = invoke {
                let _ = invoke.Invoke();
            }
            let old = element.GetCurrentPatternAs::<IUIAutomationLegacyIAccessiblePattern>(
                UIA_LegacyIAccessiblePatternId,
            );
            if let Ok(old) = old {
                let _ = old.DoDefaultAction();
            }
        }
    }

    type Fake = fn(&Asking);

    const FAKES: [(&str, Fake); 6] = [
        ("a fake click", fake_click),
        ("fake key presses", fake_keys),
        ("messages sent to the button", sent_messages),
        ("messages posted to the button", posted_messages),
        ("faked button reports", faked_reports),
        ("an assistive press", assistive_press),
    ];

    /// Prints what a screen reader finds.
    fn describe(asking: &Asking) {
        let automation = automation();
        // SAFETY: plain calls on objects that Windows gave us.
        unsafe {
            let Ok(window) = automation.ElementFromHandle(asking.window()) else {
                return;
            };
            let Ok(everything) = automation.CreateTrueCondition() else {
                return;
            };
            println!("A screen reader finds:");
            let found = window.FindAll(TreeScope_Children, &everything);
            let Ok(found) = found else { return };
            for index in 0..found.Length().unwrap_or(0) {
                if let Ok(element) = found.GetElement(index) {
                    let kind = element.CurrentLocalizedControlType().unwrap_or_default();
                    let name = element.CurrentName().unwrap_or_default();
                    let focus = element.CurrentIsKeyboardFocusable().unwrap_or_default();
                    let focus = if focus.as_bool() {
                        ", can have the focus"
                    } else {
                        ""
                    };
                    let (kind, name) = [kind, name].map(|t| String::from_utf16_lossy(&t)).into();
                    println!("  {kind}: {name:?}{focus}");
                }
            }
        }
    }

    pub fn run() -> ExitCode {
        let how = std::env::args().nth(1).unwrap_or_default();
        if !how.is_empty() {
            let weight = if how == "serious" {
                Weight::Serious
            } else {
                Weight::Normal
            };
            let lines = if how == "long" { 40 } else { 0 };
            let asking = ask(question(weight, lines)).expect("the window opens");
            println!("You answered: {:?}", asking.wait());
            return ExitCode::SUCCESS;
        }

        let mut passed = true;
        for weight in [Weight::Normal, Weight::Serious] {
            for (name, fake) in FAKES {
                let asking = ask(question(weight, 0)).expect("the window opens");
                sleep(Duration::from_millis(800));
                fake(&asking);
                let answer = asking.wait_at_most(Duration::from_millis(150));
                println!("{weight:?}, {name}: {answer:?}");
                passed &= answer.is_none();
            }
        }

        let asking = ask(question(Weight::Normal, 0)).expect("the window opens");
        describe(&asking);
        click(asking.window());
        if in_front(&asking) {
            tap(VK_ESCAPE);
        }
        let answer = asking.wait_at_most(Duration::from_millis(500));
        println!("Escape: {answer:?}");
        passed &= answer == Some(Answer::No);

        println!("{}", if passed { "PASSED" } else { "FAILED" });
        if passed {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        }
    }
}
