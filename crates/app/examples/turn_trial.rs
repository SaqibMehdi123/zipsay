//! Does everything still work when the separate driver program does it, and does
//! it stop halfway when it has to?
//!
//! `cargo build && cargo run -p zipsay --example turn_trial` opens a small window
//! in another program and uses it for about half a minute. Please keep your hands
//! off the mouse and keyboard: if you use them, Zipsay rightly stops.

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    if std::env::args().nth(1).as_deref() == Some("target") {
        target::run();
        std::process::ExitCode::SUCCESS
    } else {
        trial::run()
    }
}

#[cfg(not(windows))]
fn main() {
    println!("This trial only runs on Windows.");
}

/// The controls, by number.
#[cfg(windows)]
mod id {
    pub const COUNT: i32 = 101;
    pub const TICK: i32 = 102;
    pub const BOX: i32 = 103;
    pub const PASSWORD: i32 = 104;
    pub const LIST: i32 = 105;
    pub const RESULT: i32 = 106;
}

/// A window with a few ordinary controls.
#[cfg(windows)]
mod target {
    use std::cell::Cell;

    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        BS_AUTOCHECKBOX, CreateWindowExW, DefWindowProcW, DispatchMessageW, ES_AUTOHSCROLL,
        ES_PASSWORD, GetDlgItem, GetMessageW, HMENU, LB_ADDSTRING, MSG, PostQuitMessage,
        RegisterClassW, SendMessageW, SetForegroundWindow, SetTimer, SetWindowTextW,
        TranslateMessage, WINDOW_EX_STYLE, WINDOW_STYLE, WM_COMMAND, WM_DESTROY, WM_TIMER,
        WNDCLASSW, WS_CAPTION, WS_CHILD, WS_EX_TOPMOST, WS_VISIBLE, WS_VSCROLL,
    };
    use windows::core::{HSTRING, PCWSTR, w};

    use super::id;

    pub const CLASS: PCWSTR = w!("ZipsayTurnTarget");

    thread_local! {
        static PRESSED: Cell<u32> = const { Cell::new(0) };
    }

    unsafe extern "system" fn on_window(
        window: HWND,
        message: u32,
        first: WPARAM,
        second: LPARAM,
    ) -> LRESULT {
        // SAFETY: plain window calls on the thread that owns the window.
        unsafe {
            match message {
                WM_COMMAND if first.0 == id::COUNT as usize => {
                    PRESSED.set(PRESSED.get() + 1);
                    let text = HSTRING::from(format!("Pressed {}", PRESSED.get()));
                    if let Ok(label) = GetDlgItem(Some(window), id::RESULT) {
                        let _ = SetWindowTextW(label, &text);
                    }
                }
                // Nobody needs it for this long, so the trial was cut off.
                WM_TIMER | WM_DESTROY => PostQuitMessage(0),
                _ => return DefWindowProcW(window, message, first, second),
            }
            LRESULT(0)
        }
    }

    pub fn open() -> HWND {
        // SAFETY: plain window calls on the thread that runs their messages.
        unsafe {
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(on_window),
                lpszClassName: CLASS,
                ..Default::default()
            });
            let window = CreateWindowExW(
                WS_EX_TOPMOST,
                CLASS,
                w!("Zipsay turn trial"),
                WS_CAPTION | WS_VISIBLE,
                100,
                100,
                400,
                400,
                None,
                None,
                None,
                None,
            )
            .expect("the window opens");
            SetTimer(Some(window), 1, 120_000, None);
            let mut top = 5;
            let mut add = |class: PCWSTR, text: PCWSTR, id: i32, style: i32, height: i32| {
                let control = CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    class,
                    text,
                    WS_CHILD | WS_VISIBLE | WINDOW_STYLE(style as u32),
                    10,
                    top,
                    360,
                    height,
                    Some(window),
                    Some(HMENU(id as isize as *mut _)),
                    None,
                    None,
                );
                top += height + 4;
                control.expect("the control is made")
            };
            add(w!("BUTTON"), w!("Count"), id::COUNT, 0, 26);
            add(w!("BUTTON"), w!("Tick"), id::TICK, BS_AUTOCHECKBOX, 26);
            // A label right before a box gives the box its name.
            add(w!("STATIC"), w!("Box"), 201, 0, 18);
            add(w!("EDIT"), w!(""), id::BOX, ES_AUTOHSCROLL, 24);
            add(w!("STATIC"), w!("Password"), 202, 0, 18);
            add(w!("EDIT"), w!(""), id::PASSWORD, ES_PASSWORD, 24);
            let list = add(w!("LISTBOX"), w!(""), id::LIST, WS_VSCROLL.0 as i32, 120);
            for number in 0..300 {
                let line = HSTRING::from(format!("Line {number}"));
                let text = LPARAM(line.as_ptr() as isize);
                SendMessageW(list, LB_ADDSTRING, None, Some(text));
            }
            add(w!("STATIC"), w!("Pressed 0"), id::RESULT, 0, 18);
            let _ = SetForegroundWindow(window);
            window
        }
    }

    pub fn handle_messages() {
        let mut message = MSG::default();
        // SAFETY: `message` is valid for writing.
        unsafe {
            while GetMessageW(&mut message, None, 0, 0).0 > 0 {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    }

    pub fn run() {
        zipsay_driver::use_real_pixels();
        open();
        handle_messages();
    }
}

#[cfg(windows)]
mod trial {
    use std::path::PathBuf;
    use std::process::{Child, Command, ExitCode};
    use std::sync::mpsc::{self, Receiver};
    use std::thread::{self, sleep};
    use std::time::{Duration, Instant};

    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP, keybd_event,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        BM_GETCHECK, FindWindowW, GetDlgItem, LB_GETTOPINDEX, SendMessageW, WM_GETTEXT, WM_SETTEXT,
    };
    use windows::core::HSTRING;
    use zipsay::session::{Ended, Why};
    use zipsay::supervisor::{StopKey, Supervisor};
    use zipsay::turn::{Blocked, Done, Sight, Turn};
    use zipsay_driver::answer::{CannotAct, CannotLook, Proof, Towards};
    use zipsay_driver::batch::Button;
    use zipsay_driver::protocol::Action;
    use zipsay_guard::Rule;

    use super::{id, target};

    const TAG: usize = 0x5A49_5053;
    const ROUNDS: usize = 10;
    const STOPS: usize = 5;
    const EDIT: i32 = 50004;

    /// A program that is ended together with this one.
    struct Target(Child);

    impl Drop for Target {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    fn driver_path() -> PathBuf {
        let mut path = std::env::current_exe().expect("this program has a path");
        path.pop();
        path.pop();
        path.join("zipsay-driver.exe")
    }

    /// Zipsay was right to stop, so nothing can be concluded.
    fn somebody_is_here(rule: Rule) -> ! {
        println!("Someone used the mouse or keyboard ({rule:?}), so this says nothing.");
        println!("Leave the computer alone and try again.");
        // The window that we opened closes itself.
        std::process::exit(2);
    }

    struct OneTurn {
        turn: Turn,
        ended: Receiver<Ended>,
    }

    impl OneTurn {
        /// Leaves with the reason if the turn has ended.
        fn unless_ended<T>(&self, result: Result<T, Blocked>) -> T {
            result.unwrap_or_else(|blocked| {
                let ended = self.ended.recv_timeout(Duration::from_secs(3));
                if let Ok(Ended {
                    why: Why::Person(rule),
                    ..
                }) = ended
                {
                    somebody_is_here(rule);
                }
                panic!("the turn didn't go on: {blocked:?}, {ended:?}")
            })
        }
    }

    struct Trial<'a> {
        supervisor: &'a Supervisor,
        window: HWND,
        failed: usize,
        times: Vec<Duration>,
    }

    impl Trial<'_> {
        fn check<T: PartialEq + std::fmt::Debug>(&mut self, what: &str, got: T, wanted: T) {
            if got != wanted {
                println!("FAILED: {what}: got {got:?}, wanted {wanted:?}");
                self.failed += 1;
            }
        }

        /// Asks a control directly, so that we don't depend on what we test.
        fn ask(&self, id: i32, message: u32, first: usize, second: isize) -> isize {
            // SAFETY: the callers pass what each message needs.
            unsafe {
                let control = GetDlgItem(Some(self.window), id).expect("the control is there");
                SendMessageW(control, message, Some(WPARAM(first)), Some(LPARAM(second))).0
            }
        }

        fn text(&self, id: i32) -> String {
            let mut text = vec![0; 8000];
            let pointer = text.as_mut_ptr() as isize;
            let length = self.ask(id, WM_GETTEXT, text.len(), pointer);
            String::from_utf16_lossy(&text[..length as usize])
        }

        fn empty_the_box(&self) {
            let nothing = HSTRING::new();
            self.ask(id::BOX, WM_SETTEXT, 0, nothing.as_ptr() as isize);
        }

        fn turn(&self) -> OneTurn {
            let key = StopKey::default();
            let turn = Turn::start(&driver_path(), TAG, self.supervisor, key, vec![]);
            let (turn, ended) = turn.expect("the turn starts");
            OneTurn { turn, ended }
        }

        fn look(&self, turn: &OneTurn) -> Sight {
            let look = turn.unless_ended(turn.turn.look(self.window, false));
            look.expect("the window can be read")
        }

        /// Uses the last look if there is one, does it, and says how it went.
        fn act(
            &mut self,
            turn: &OneTurn,
            seen: &mut Option<Sight>,
            name: &str,
            action: Action,
        ) -> Result<Proof, CannotAct> {
            let started = Instant::now();
            let sight = seen.take().unwrap_or_else(|| self.look(turn));
            let which = place(&sight, name);
            let done = turn.unless_ended(turn.turn.act(&sight, which, action));
            self.times.push(started.elapsed());
            done.map(|Done { proof, now }| {
                *seen = now;
                proof
            })
        }

        fn everyday(&mut self, turn: &OneTurn) {
            let mut seen = None;
            for round in 1..=ROUNDS {
                let pressed = self.act(turn, &mut seen, "Count", Action::Press);
                self.check("a press", pressed, Ok(Proof::SomethingChanged));
                self.check("it looked again", seen.is_some(), true);
                let label = self.text(id::RESULT);
                self.check("pressed once", label, format!("Pressed {round}"));

                let before = self.ask(id::TICK, BM_GETCHECK, 0, 0);
                let ticked = self.act(turn, &mut seen, "Tick", Action::Click(Button::Left));
                self.check("a click", ticked, Ok(Proof::Seen));
                let after = self.ask(id::TICK, BM_GETCHECK, 0, 0);
                self.check("the tick", after, 1 - before);

                let text = format!("Hello سلام 日本語 😀 {round}");
                self.empty_the_box();
                for (what, action) in [
                    ("typing", Action::Type(text.clone())),
                    ("filling in", Action::Fill(text.to_uppercase())),
                ] {
                    let wanted = match &action {
                        Action::Fill(text) | Action::Type(text) => text.clone(),
                        _ => unreachable!("both have a text"),
                    };
                    let done = self.act(turn, &mut seen, "Box", action);
                    self.check(what, done, Ok(Proof::Seen));
                    let holds = self.text(id::BOX);
                    self.check(what, holds, wanted);
                }

                let top = self.ask(id::LIST, LB_GETTOPINDEX, 0, 0);
                let turned = self.act(turn, &mut seen, "Line", Action::Wheel(Towards::Down));
                self.check("the wheel", turned, Ok(Proof::SomethingChanged));
                let lower = self.ask(id::LIST, LB_GETTOPINDEX, 0, 0) > top;
                self.check("the list moved", lower, true);
                let scrolled = self.act(turn, &mut seen, "Line", Action::Scroll(Towards::Up));
                self.check("scrolling", scrolled, Ok(Proof::Seen));
            }
        }

        fn refusals(&mut self, turn: &OneTurn) {
            let secret = self.act(turn, &mut None, "Password", Action::Fill("hello".into()));
            self.check("a password box", secret, Err(CannotAct::Secret));
            let secret = self.act(turn, &mut None, "Password", Action::Type("hello".into()));
            self.check("typing a password", secret, Err(CannotAct::Secret));

            let old = self.look(turn);
            for _ in 0..4 {
                self.look(turn);
            }
            let label = self.text(id::RESULT);
            let late = turn.turn.act(&old, place(&old, "Count"), Action::Press);
            let late = turn.unless_ended(late).map(|done| done.proof);
            self.check("a look from long ago", late, Err(CannotAct::Changed));
            let same = self.text(id::RESULT);
            self.check("it wasn't pressed", same, label);

            let (tell, told) = mpsc::channel();
            thread::spawn(move || {
                let _ = tell.send(target::open().0 as usize);
                target::handle_messages();
            });
            let own = HWND(told.recv().expect("our window opens") as *mut _);
            let look = turn.unless_ended(turn.turn.look(own, false));
            self.check("our own window", look.err(), Some(CannotLook::Refused));
            let cell = turn.unless_ended(turn.turn.use_cell(own, "A1", None));
            let cell = cell.map(|done| done.proof);
            self.check("our own cell", cell, Err(CannotAct::Refused));
        }

        /// Stops it while it types a long text. Nothing may arrive afterwards.
        fn is_stopped_while_typing(&mut self, keys: &[u8], wanted: impl Fn(Why) -> bool) {
            let one = self.turn();
            self.empty_the_box();
            let sight = self.look(&one);
            let OneTurn { turn, ended } = one;
            let long = "All work and no play. ".repeat(200);
            let result = thread::scope(|scope| {
                let typing = scope.spawn(|| {
                    let action = Action::Type(long.clone());
                    turn.act(&sight, place(&sight, "Box"), action)
                });
                let started = Instant::now();
                while self.text(id::BOX).len() < 100 && started.elapsed() < Duration::from_secs(5) {
                    sleep(Duration::from_millis(5));
                }
                press(keys);
                typing.join().expect("it doesn't panic")
            });
            self.check("typing was cut off", result.err(), Some(Blocked::Ended));
            let ended = ended.recv_timeout(Duration::from_secs(3));
            if let Ok(Ended {
                why: Why::Person(rule),
                ..
            }) = ended
                && rule != Rule::Key
            {
                somebody_is_here(rule);
            }
            let right = ended
                .as_ref()
                .is_ok_and(|ended| ended.report.gone && wanted(ended.why));
            self.check("it ended for the right reason", right, true);
            // What was sent before the stop may still be on its way to the box.
            sleep(Duration::from_millis(100));
            let after = self.text(id::BOX);
            sleep(Duration::from_millis(500));
            let later = self.text(id::BOX);
            self.check("nothing came later", later.len(), after.len());
            println!(
                "Stopped after {} of {} letters: {:?}",
                after.len(),
                long.len(),
                ended.map(|ended| (ended.why, ended.report))
            );
            let again = turn.look(self.window, false);
            self.check("the turn is over", again.err(), Some(Blocked::Ended));
        }
    }

    /// Presses these keys as a person would, without our mark.
    fn press(keys: &[u8]) {
        for (keys, flags) in [
            (keys.to_vec(), KEYBD_EVENT_FLAGS(0)),
            (keys.iter().rev().copied().collect(), KEYEVENTF_KEYUP),
        ] {
            for key in keys {
                // SAFETY: only sends a key.
                unsafe { keybd_event(key, 0, flags, 0) };
            }
        }
    }

    /// The box, and not the label with the same name. The first line in view
    /// stands for the list.
    fn place(sight: &Sight, name: &str) -> usize {
        let is_box = ["Box", "Password"].contains(&name);
        let mut things = sight.scene.things.iter();
        let place = things.position(|thing| {
            (thing.name == name || name == "Line" && thing.name.starts_with("Line "))
                && (!is_box || thing.kind == EDIT)
        });
        place.unwrap_or_else(|| panic!("{name} is in the window"))
    }

    pub fn run() -> ExitCode {
        zipsay_driver::use_real_pixels();
        let this = std::env::current_exe().expect("this program has a path");
        let child = Command::new(this).arg("target").spawn();
        let _target = Target(child.expect("the target starts"));
        let started = Instant::now();
        let window = loop {
            // SAFETY: only looks for a window.
            if let Ok(window) = unsafe { FindWindowW(target::CLASS, None) } {
                break window;
            }
            assert!(started.elapsed() < Duration::from_secs(5), "no target");
            sleep(Duration::from_millis(20));
        };
        sleep(Duration::from_millis(200));

        let supervisor =
            Supervisor::start(StopKey::default()).expect("another app uses the stop key");
        let mut trial = Trial {
            supervisor: &supervisor,
            window,
            failed: 0,
            times: Vec::new(),
        };
        let turn = trial.turn();
        trial.everyday(&turn);
        trial.times.sort();
        let count = trial.times.len();
        println!(
            "{count} actions through the driver: middle {:.0?}, 95% within {:.0?}",
            trial.times[count / 2],
            trial.times[count * 95 / 100]
        );
        const CTRL: u8 = 0x11;
        const SHIFT: u8 = 0x10;
        const BACKSPACE: u8 = 0x08;
        /// A key code that no keyboard has, so no app reacts to it.
        const NO_SUCH_KEY: u8 = 0xE8;
        for _ in 0..STOPS {
            trial.is_stopped_while_typing(&[CTRL, SHIFT, BACKSPACE], |why| why == Why::StopKey);
            trial.is_stopped_while_typing(&[NO_SUCH_KEY], |why| why == Why::Person(Rule::Key));
        }
        // Last, because it opens a window on top of the other one.
        let turn = trial.turn();
        trial.refusals(&turn);

        if trial.failed == 0 {
            println!("PASSED");
            ExitCode::SUCCESS
        } else {
            println!("FAILED {} checks", trial.failed);
            ExitCode::FAILURE
        }
    }
}
