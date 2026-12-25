//! Do our actions work, and do we notice when they don't?
//!
//! `cargo run -p zipsay-driver --example act_trial` opens a small test app. Some
//! of its controls behave, and some don't. Every result is checked a second way,
//! by asking the control itself instead of the accessibility tools we used.
//! It also uses the mouse for a moment, so please keep your hands off it.
//! Add a number to change how often the good ones are used (30).

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    if std::env::args().nth(1).as_deref() == Some("app") {
        app::run();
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
    pub const LATE: i32 = 102;
    pub const NOTHING: i32 = 103;
    pub const DIALOG: i32 = 104;
    pub const GREY: i32 = 105;
    pub const TICK: i32 = 106;
    pub const BOX: i32 = 107;
    pub const LINES: i32 = 108;
    pub const STUBBORN: i32 = 109;
    pub const READ_ONLY: i32 = 110;
    pub const PASSWORD: i32 = 111;
    pub const LIST: i32 = 112;
    pub const RESULT: i32 = 113;
    pub const CHOICE: i32 = 114;
    pub const BLOCKING: i32 = 115;
    pub const CELL: i32 = 116;
    pub const MENU: i32 = 117;
    pub const SLEEPY: i32 = 118;
}

#[cfg(windows)]
mod app {
    use std::cell;
    use std::sync::Mutex;

    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    use windows::Win32::System::Variant::VARIANT;
    use windows::Win32::UI::Accessibility::{
        IInvokeProvider, IInvokeProvider_Impl, IRawElementProviderSimple,
        IRawElementProviderSimple_Impl, IScrollProvider, IScrollProvider_Impl, IValueProvider,
        IValueProvider_Impl, ProviderOptions, ProviderOptions_ServerSideProvider,
        ProviderOptions_UseComThreading, ScrollAmount, ScrollAmount_LargeIncrement,
        UIA_ButtonControlTypeId, UIA_ControlTypePropertyId, UIA_DataItemControlTypeId,
        UIA_InvokePatternId, UIA_PATTERN_ID, UIA_PROPERTY_ID, UIA_PaneControlTypeId,
        UIA_ScrollPatternId, UIA_ValuePatternId, UiaHostProviderFromHwnd,
        UiaReturnRawElementProvider, UiaRootObjectId,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        BS_AUTOCHECKBOX, BS_AUTORADIOBUTTON, CW_USEDEFAULT, CreateWindowExW, DefWindowProcW,
        DispatchMessageW, EN_CHANGE, ES_AUTOHSCROLL, ES_MULTILINE, ES_PASSWORD, ES_READONLY,
        GetDlgItem, GetMessageW, GetWindowTextLengthW, HMENU, KillTimer, LB_ADDSTRING, MB_OK, MSG,
        MessageBoxW, PostQuitMessage, RegisterClassW, SW_SHOWNOACTIVATE, SendMessageW, SetTimer,
        SetWindowTextW, ShowWindow, TranslateMessage, WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP,
        WM_COMMAND, WM_DESTROY, WM_GETOBJECT, WM_TIMER, WNDCLASSW, WS_CHILD, WS_DISABLED,
        WS_EX_NOACTIVATE, WS_EX_TOPMOST, WS_OVERLAPPEDWINDOW, WS_POPUP, WS_VISIBLE, WS_VSCROLL,
    };
    use windows::core::{BOOL, BSTR, Error, HSTRING, IUnknown, PCWSTR, Result, implement, w};

    use super::id;

    pub const TITLE: PCWSTR = w!("Zipsay test controls");
    pub const DIALOG_TITLE: PCWSTR = w!("Zipsay test dialog");

    const FORGOTTEN: usize = 2;

    thread_local! {
        static PRESSED: cell::Cell<u32> = const { cell::Cell::new(0) };
    }

    fn count_a_press(window: HWND) {
        PRESSED.set(PRESSED.get() + 1);
        let text = HSTRING::from(format!("Pressed {}", PRESSED.get()));
        // SAFETY: the label belongs to this window.
        unsafe {
            if let Ok(label) = GetDlgItem(Some(window), id::RESULT) {
                let _ = SetWindowTextW(label, &text);
            }
        }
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
                WM_COMMAND => {
                    let what = (first.0 >> 16) as u32;
                    match (first.0 & 0xffff) as i32 {
                        id::COUNT if what == 0 => count_a_press(window),
                        id::LATE if what == 0 => {
                            SetTimer(Some(window), 1, 400, None);
                        }
                        id::DIALOG if what == 0 => {
                            MessageBoxW(Some(window), w!("Sure?"), DIALOG_TITLE, MB_OK);
                        }
                        // Opens a window of its own that never comes to the front.
                        id::MENU if what == 0 => {
                            let _ = CreateWindowExW(
                                WS_EX_NOACTIVATE,
                                w!("STATIC"),
                                w!("Menu"),
                                WS_POPUP | WS_VISIBLE,
                                0,
                                0,
                                60,
                                40,
                                None,
                                None,
                                None,
                                None,
                            );
                        }
                        // Throws away whatever is put into it.
                        id::STUBBORN if what == EN_CHANGE => {
                            let this = HWND(second.0 as *mut _);
                            if GetWindowTextLengthW(this) > 0 {
                                let _ = SetWindowTextW(this, w!(""));
                            }
                        }
                        _ => {}
                    }
                    LRESULT(0)
                }
                // Nobody needs it for this long, so the trial was cut off.
                WM_TIMER if first.0 == FORGOTTEN => {
                    PostQuitMessage(0);
                    LRESULT(0)
                }
                WM_TIMER => {
                    let _ = KillTimer(Some(window), 1);
                    count_a_press(window);
                    LRESULT(0)
                }
                WM_DESTROY => {
                    PostQuitMessage(0);
                    LRESULT(0)
                }
                _ => DefWindowProcW(window, message, first, second),
            }
        }
    }

    /// A button that some apps draw themselves. It doesn't answer the press
    /// until its dialog is closed.
    #[implement(IRawElementProviderSimple, IInvokeProvider)]
    struct Blocking(
        /// A window handle, as a number that any thread may hold.
        usize,
    );

    impl IRawElementProviderSimple_Impl for Blocking_Impl {
        fn ProviderOptions(&self) -> Result<ProviderOptions> {
            Ok(ProviderOptions_ServerSideProvider | ProviderOptions_UseComThreading)
        }

        fn GetPatternProvider(&self, pattern: UIA_PATTERN_ID) -> Result<IUnknown> {
            if pattern == UIA_InvokePatternId {
                Ok(IInvokeProvider::from(Blocking(self.0)).into())
            } else {
                Err(Error::empty())
            }
        }

        fn GetPropertyValue(&self, property: UIA_PROPERTY_ID) -> Result<VARIANT> {
            Ok(if property == UIA_ControlTypePropertyId {
                VARIANT::from(UIA_ButtonControlTypeId.0)
            } else {
                VARIANT::default()
            })
        }

        fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
            // SAFETY: the window belongs to this program.
            unsafe { UiaHostProviderFromHwnd(HWND(self.0 as *mut _)) }
        }
    }

    impl IInvokeProvider_Impl for Blocking_Impl {
        fn Invoke(&self) -> Result<()> {
            // SAFETY: a plain dialog on the thread that owns the window.
            unsafe {
                let window = HWND(self.0 as *mut _);
                MessageBoxW(Some(window), w!("Sure?"), DIALOG_TITLE, MB_OK);
            }
            Ok(())
        }
    }

    /// Like a cell in Excel: it takes a text and gives it back when asked, but
    /// doesn't use it.
    #[implement(IRawElementProviderSimple, IValueProvider)]
    struct Cell(
        /// A window handle, as a number that any thread may hold.
        usize,
    );

    static CELL_TEXT: Mutex<String> = Mutex::new(String::new());

    impl IRawElementProviderSimple_Impl for Cell_Impl {
        fn ProviderOptions(&self) -> Result<ProviderOptions> {
            Ok(ProviderOptions_ServerSideProvider | ProviderOptions_UseComThreading)
        }

        fn GetPatternProvider(&self, pattern: UIA_PATTERN_ID) -> Result<IUnknown> {
            if pattern == UIA_ValuePatternId {
                Ok(IValueProvider::from(Cell(self.0)).into())
            } else {
                Err(Error::empty())
            }
        }

        fn GetPropertyValue(&self, property: UIA_PROPERTY_ID) -> Result<VARIANT> {
            Ok(if property == UIA_ControlTypePropertyId {
                VARIANT::from(UIA_DataItemControlTypeId.0)
            } else {
                VARIANT::default()
            })
        }

        fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
            // SAFETY: the window belongs to this program.
            unsafe { UiaHostProviderFromHwnd(HWND(self.0 as *mut _)) }
        }
    }

    impl IValueProvider_Impl for Cell_Impl {
        fn SetValue(&self, value: &PCWSTR) -> Result<()> {
            // SAFETY: Windows gives us a text that ends properly.
            let value = unsafe { value.to_string() }.unwrap_or_default();
            *CELL_TEXT.lock().expect("nothing panics here") = value;
            Ok(())
        }

        fn Value(&self) -> Result<BSTR> {
            let text = CELL_TEXT.lock().expect("nothing panics here");
            Ok(BSTR::from(text.as_str()))
        }

        fn IsReadOnly(&self) -> Result<BOOL> {
            Ok(false.into())
        }
    }

    /// Like Notepad on a bad day: it ignores the first request to scroll.
    #[implement(IRawElementProviderSimple, IScrollProvider)]
    struct Sleepy(
        /// A window handle, as a number that any thread may hold.
        usize,
    );

    /// How often it was asked, and where it is, in percent.
    static ASKED_AND_PLACE: Mutex<(u32, f64)> = Mutex::new((0, 0.0));
    /// Asks the control itself where it is.
    pub const WHERE: u32 = WM_APP + 1;

    impl IRawElementProviderSimple_Impl for Sleepy_Impl {
        fn ProviderOptions(&self) -> Result<ProviderOptions> {
            Ok(ProviderOptions_ServerSideProvider | ProviderOptions_UseComThreading)
        }

        fn GetPatternProvider(&self, pattern: UIA_PATTERN_ID) -> Result<IUnknown> {
            if pattern == UIA_ScrollPatternId {
                Ok(IScrollProvider::from(Sleepy(self.0)).into())
            } else {
                Err(Error::empty())
            }
        }

        fn GetPropertyValue(&self, property: UIA_PROPERTY_ID) -> Result<VARIANT> {
            Ok(if property == UIA_ControlTypePropertyId {
                VARIANT::from(UIA_PaneControlTypeId.0)
            } else {
                VARIANT::default()
            })
        }

        fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
            // SAFETY: the window belongs to this program.
            unsafe { UiaHostProviderFromHwnd(HWND(self.0 as *mut _)) }
        }
    }

    impl IScrollProvider_Impl for Sleepy_Impl {
        fn Scroll(&self, _: ScrollAmount, down: ScrollAmount) -> Result<()> {
            let mut now = ASKED_AND_PLACE.lock().expect("nothing panics here");
            now.0 += 1;
            if now.0 > 1 {
                let step = if down == ScrollAmount_LargeIncrement {
                    10.0
                } else {
                    -10.0
                };
                now.1 = (now.1 + step).clamp(0.0, 100.0);
            }
            Ok(())
        }

        fn SetScrollPercent(&self, _: f64, place: f64) -> Result<()> {
            ASKED_AND_PLACE.lock().expect("nothing panics here").1 = place;
            Ok(())
        }

        fn HorizontalScrollPercent(&self) -> Result<f64> {
            Ok(-1.0)
        }

        fn VerticalScrollPercent(&self) -> Result<f64> {
            Ok(ASKED_AND_PLACE.lock().expect("nothing panics here").1)
        }

        fn HorizontalViewSize(&self) -> Result<f64> {
            Ok(100.0)
        }

        fn VerticalViewSize(&self) -> Result<f64> {
            Ok(10.0)
        }

        fn HorizontallyScrollable(&self) -> Result<BOOL> {
            Ok(false.into())
        }

        fn VerticallyScrollable(&self) -> Result<BOOL> {
            Ok(true.into())
        }
    }

    unsafe extern "system" fn on_sleepy(
        window: HWND,
        message: u32,
        first: WPARAM,
        second: LPARAM,
    ) -> LRESULT {
        // SAFETY: passes on exactly what Windows gave us.
        unsafe {
            if message == WM_GETOBJECT && second.0 as i32 == UiaRootObjectId {
                let provider: IRawElementProviderSimple = Sleepy(window.0 as usize).into();
                UiaReturnRawElementProvider(window, first, second, &provider)
            } else if message == WHERE {
                let now = ASKED_AND_PLACE.lock().expect("nothing panics here");
                LRESULT(now.1.round() as isize)
            } else {
                DefWindowProcW(window, message, first, second)
            }
        }
    }

    unsafe extern "system" fn on_cell(
        window: HWND,
        message: u32,
        first: WPARAM,
        second: LPARAM,
    ) -> LRESULT {
        // SAFETY: passes on exactly what Windows gave us.
        unsafe {
            if message == WM_GETOBJECT && second.0 as i32 == UiaRootObjectId {
                let provider: IRawElementProviderSimple = Cell(window.0 as usize).into();
                UiaReturnRawElementProvider(window, first, second, &provider)
            } else {
                DefWindowProcW(window, message, first, second)
            }
        }
    }

    unsafe extern "system" fn on_blocking(
        window: HWND,
        message: u32,
        first: WPARAM,
        second: LPARAM,
    ) -> LRESULT {
        // SAFETY: passes on exactly what Windows gave us.
        unsafe {
            if message == WM_GETOBJECT && second.0 as i32 == UiaRootObjectId {
                let provider: IRawElementProviderSimple = Blocking(window.0 as usize).into();
                UiaReturnRawElementProvider(window, first, second, &provider)
            } else {
                DefWindowProcW(window, message, first, second)
            }
        }
    }

    pub fn run() {
        // SAFETY: plain window calls on the thread that runs their messages.
        // UseComThreading needs COM on this thread.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(on_cell),
                lpszClassName: w!("ZipsayCell"),
                ..Default::default()
            });
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(on_sleepy),
                lpszClassName: w!("ZipsaySleepy"),
                ..Default::default()
            });
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(on_blocking),
                lpszClassName: w!("ZipsayBlocking"),
                ..Default::default()
            });
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(on_window),
                lpszClassName: w!("ZipsayControls"),
                ..Default::default()
            });
            let window = CreateWindowExW(
                // On top, so that the mouse can reach it.
                WS_EX_TOPMOST,
                w!("ZipsayControls"),
                TITLE,
                WS_OVERLAPPEDWINDOW,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                420,
                674,
                None,
                None,
                None,
                None,
            )
            .expect("the window opens");
            SetTimer(Some(window), FORGOTTEN, 120_000, None);
            let mut top = 5;
            let mut add = |class: PCWSTR, text: PCWSTR, id: i32, style: i32, height: i32| {
                let control = CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    class,
                    text,
                    WS_CHILD | WS_VISIBLE | WINDOW_STYLE(style as u32),
                    10,
                    top,
                    370,
                    height,
                    Some(window),
                    Some(HMENU(id as isize as *mut _)),
                    None,
                    None,
                );
                top += height + 4;
                control.expect("the control is made")
            };
            let (button, edit) = (w!("BUTTON"), w!("EDIT"));
            add(button, w!("Count"), id::COUNT, 0, 26);
            add(button, w!("Late"), id::LATE, 0, 26);
            add(button, w!("Nothing"), id::NOTHING, 0, 26);
            add(button, w!("Dialog"), id::DIALOG, 0, 26);
            add(button, w!("Menu"), id::MENU, 0, 26);
            add(button, w!("Grey"), id::GREY, WS_DISABLED.0 as i32, 26);
            add(button, w!("Tick"), id::TICK, BS_AUTOCHECKBOX, 26);
            add(w!("ZipsayBlocking"), w!("Blocking"), id::BLOCKING, 0, 26);
            add(w!("ZipsayCell"), w!("Cell"), id::CELL, 0, 20);
            add(w!("ZipsaySleepy"), w!("Sleepy"), id::SLEEPY, 0, 20);
            add(button, w!("Choice"), id::CHOICE, BS_AUTORADIOBUTTON, 26);
            // A label right before a box gives the box its name.
            let mut label = 200;
            for (name, id, style, height) in [
                (w!("Box"), id::BOX, ES_AUTOHSCROLL, 22),
                (w!("Lines"), id::LINES, ES_MULTILINE, 40),
                (w!("Stubborn"), id::STUBBORN, ES_AUTOHSCROLL, 22),
                (w!("Fixed"), id::READ_ONLY, ES_READONLY, 22),
                (w!("Password"), id::PASSWORD, ES_PASSWORD, 22),
            ] {
                label += 1;
                add(w!("STATIC"), name, label, 0, 16);
                add(edit, w!(""), id, style, height);
            }
            let list = add(w!("LISTBOX"), w!(""), id::LIST, WS_VSCROLL.0 as i32, 60);
            for number in 0..500 {
                let line = HSTRING::from(format!("Line {number}"));
                SendMessageW(
                    list,
                    LB_ADDSTRING,
                    None,
                    Some(LPARAM(line.as_ptr() as isize)),
                );
            }
            add(w!("STATIC"), w!("Pressed 0"), id::RESULT, 0, 18);
            let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
            let mut message = MSG::default();
            while GetMessageW(&mut message, None, 0, 0).0 > 0 {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    }
}

#[cfg(windows)]
mod trial {
    use std::process::{Child, Command, ExitCode};
    use std::thread::sleep;
    use std::time::{Duration, Instant};

    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        BM_GETCHECK, FindWindowW, GetDlgItem, GetWindowThreadProcessId, HWND_TOPMOST,
        LB_GETTOPINDEX, PostMessageW, SWP_NOACTIVATE, SendMessageW, SetWindowPos, WM_CLOSE,
        WM_GETTEXT, WM_SETTEXT,
    };
    use windows::core::{HSTRING, w};
    use zipsay_driver::act::{CannotAct, Proof, Towards};
    use zipsay_driver::batch::{Batch, Button};
    use zipsay_driver::input;
    use zipsay_driver::see::{Eyes, From, Limits, View};

    use super::{app, id};

    struct App(Child, HWND);

    impl Drop for App {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    impl App {
        fn start() -> Self {
            let this = std::env::current_exe().expect("this program has a path");
            let child = Command::new(this).arg("app").spawn();
            let mut app = Self(child.expect("the test app starts"), HWND::default());
            let started = Instant::now();
            while started.elapsed() < Duration::from_secs(5) {
                let mut owner = 0;
                // SAFETY: only looks for a window and asks whose it is.
                let found = unsafe {
                    FindWindowW(None, app::TITLE).inspect(|window| {
                        GetWindowThreadProcessId(*window, Some(&mut owner));
                    })
                };
                if let Ok(window) = found
                    && owner == app.0.id()
                {
                    sleep(Duration::from_millis(200));
                    app.1 = window;
                    return app;
                }
                sleep(Duration::from_millis(20));
            }
            panic!("the test app didn't show its window");
        }

        fn ask(&self, id: i32, message: u32, first: usize, second: isize) -> isize {
            // SAFETY: text buffers passed in here outlive the call, and Windows
            // copies text between programs for these messages.
            unsafe {
                let control = GetDlgItem(Some(self.1), id).expect("the control exists");
                SendMessageW(control, message, Some(WPARAM(first)), Some(LPARAM(second))).0
            }
        }

        fn text(&self, id: i32) -> String {
            let mut text = [0_u16; 300];
            let length = self.ask(id, WM_GETTEXT, text.len(), text.as_mut_ptr() as isize);
            String::from_utf16_lossy(&text[..length as usize])
        }

        fn rename(&self, id: i32, name: &str) {
            self.ask(id, WM_SETTEXT, 0, HSTRING::from(name).as_ptr() as isize);
        }
    }

    struct Trial {
        eyes: Eyes,
        app: App,
        failed: usize,
        times: Vec<Duration>,
    }

    fn never() -> bool {
        false
    }

    impl Trial {
        fn look(&self) -> View {
            self.eyes
                .look(self.app.1, From::Top, &Limits::default(), never)
                .expect("the test app can be read")
        }

        fn place(view: &View, name: &str, kinds: &[i32]) -> usize {
            let is_it = |e: &zipsay_driver::see::Element| {
                e.name == name && (kinds.is_empty() || kinds.contains(&e.kind.0))
            };
            let place = view.elements.iter().position(is_it);
            place.unwrap_or_else(|| panic!("{name} is in the window"))
        }

        fn check<T: PartialEq + std::fmt::Debug>(&mut self, what: &str, got: T, wanted: T) {
            if got != wanted {
                self.failed += 1;
                println!("FAILED: {what}: got {got:?}, wanted {wanted:?}");
            }
        }

        fn press(&mut self, name: &str) -> Result<Proof, CannotAct> {
            let started = Instant::now();
            let view = self.look();
            let result = self.eyes.press(&view, Self::place(&view, name, &[]), never);
            self.times.push(started.elapsed());
            result
        }

        fn fill(&mut self, name: &str, text: &str) -> Result<Proof, CannotAct> {
            // The label has the same name, so look for the box or document.
            const EDIT: i32 = 50004;
            const DOCUMENT: i32 = 50030;
            const DATA_ITEM: i32 = 50029;
            let started = Instant::now();
            let view = self.look();
            let place = Self::place(&view, name, &[EDIT, DOCUMENT, DATA_ITEM]);
            let result = self.eyes.set_text(&view, place, text, never);
            self.times.push(started.elapsed());
            result
        }

        fn scroll(&mut self, towards: Towards) -> Result<Proof, CannotAct> {
            const LIST: i32 = 50008;
            let started = Instant::now();
            let view = self.look();
            let list = view.elements.iter().position(|e| e.kind.0 == LIST);
            let result = self
                .eyes
                .scroll(&view, list.expect("the list is there"), towards, never);
            self.times.push(started.elapsed());
            result
        }

        fn well_behaved(&mut self, round: u32) {
            let pressed = self.press("Count");
            self.check("a button", pressed, Ok(Proof::SomethingChanged));
            let label = self.app.text(id::RESULT);
            self.check("pressed once", label, format!("Pressed {round}"));

            let before = self.app.ask(id::TICK, BM_GETCHECK, 0, 0);
            let ticked = self.press("Tick");
            self.check("a tick box", ticked, Ok(Proof::Seen));
            let after = self.app.ask(id::TICK, BM_GETCHECK, 0, 0);
            self.check("the tick", after, 1 - before);

            for (name, id, text) in [
                ("Box", id::BOX, format!("سلام, 日本語 😀 {round}")),
                ("Lines", id::LINES, format!("one {round}\r\ntwo")),
            ] {
                let filled = self.fill(name, &text);
                self.check(name, filled, Ok(Proof::Seen));
                let holds = self.app.text(id);
                self.check("the text", holds, text);
            }

            let top = self.app.ask(id::LIST, LB_GETTOPINDEX, 0, 0);
            let scrolled = self.scroll(Towards::Down);
            self.check("scrolling", scrolled, Ok(Proof::Seen));
            let lower = self.app.ask(id::LIST, LB_GETTOPINDEX, 0, 0) > top;
            self.check("the list moved", lower, true);
        }

        fn badly_behaved(&mut self) {
            let choice = self.press("Choice");
            self.check("a choice", choice, Ok(Proof::Seen));
            let chosen = self.app.ask(id::CHOICE, BM_GETCHECK, 0, 0);
            self.check("it's chosen", chosen, 1);

            let label = self.app.text(id::RESULT);
            let late = self.press("Late");
            self.check("a slow button", late, Ok(Proof::SomethingChanged));
            let changed = self.app.text(id::RESULT) != label;
            self.check("it was pressed", changed, true);

            let menu = self.press("Menu");
            self.check("a menu", menu, Ok(Proof::SomethingChanged));
            let nothing = self.press("Nothing");
            self.check("a dead button", nothing, Ok(Proof::Nothing));
            let grey = self.press("Grey");
            self.check("a grey button", grey, Err(CannotAct::Disabled));
            let stubborn = self.fill("Stubborn", "hello");
            self.check("a box that forgets", stubborn, Ok(Proof::Nothing));
            let cell = self.fill("Cell", "hello");
            self.check("a cell that lies", cell, Err(CannotAct::Unsupported));
            let fixed = self.fill("Fixed", "hello");
            self.check("a read-only box", fixed, Err(CannotAct::Disabled));
            let secret = self.fill("Password", "hello");
            self.check("a password box", secret, Err(CannotAct::Secret));
            let empty = self.app.text(id::PASSWORD).is_empty();
            self.check("the password box is still empty", empty, true);

            // It ignores the first request, so we ask for a place instead.
            for (towards, place) in [(Towards::Down, 10), (Towards::Down, 20), (Towards::Up, 10)] {
                let view = self.look();
                let sleepy = Self::place(&view, "Sleepy", &[]);
                let scrolled = self.eyes.scroll(&view, sleepy, towards, never);
                self.check("a sleepy page", scrolled, Ok(Proof::Seen));
                let now = self.app.ask(id::SLEEPY, app::WHERE, 0, 0);
                self.check("it moved by one page", now, place);
            }

            self.with_the_mouse();

            // It becomes another button between looking and pressing.
            let label = self.app.text(id::RESULT);
            let view = self.look();
            let count = Self::place(&view, "Count", &[]);
            self.app.rename(id::COUNT, "Delete everything");
            let changed = self.eyes.press(&view, count, never);
            self.check("a renamed button", changed, Err(CannotAct::Changed));
            self.app.rename(id::COUNT, "Count");
            let stopped = self.eyes.press(&view, count, || true);
            self.check("after a stop", stopped, Err(CannotAct::Stopped));
            let same = self.app.text(id::RESULT);
            self.check("neither was pressed", same, label);

            self.opens_a_dialog("Dialog");
            self.opens_a_dialog("Blocking");

            let mut steps = 0;
            let end = loop {
                steps += 1;
                match self.scroll(Towards::Up) {
                    Ok(Proof::Seen) if steps < 200 => {}
                    other => break other,
                }
            };
            self.check("the top of the list", end, Err(CannotAct::AtTheEnd));
            let top = self.app.ask(id::LIST, LB_GETTOPINDEX, 0, 0);
            self.check("it's really the top", top, 0);
        }

        fn with_the_mouse(&mut self) {
            const LIST: i32 = 50008;
            let send = |batch: &Batch| input::send(batch, 0x5A49_5053).is_ok();
            for _ in 0..5 {
                let before = self.app.text(id::RESULT);
                let view = self.look();
                let count = Self::place(&view, "Count", &[]);
                let clicked = self.eyes.click(&view, count, Button::Left, never, send);
                self.check("a click", clicked, Ok(Proof::SomethingChanged));
                let after = self.app.text(id::RESULT);
                self.check("it was clicked", after != before, true);
            }
            let before = self.app.ask(id::TICK, BM_GETCHECK, 0, 0);
            let view = self.look();
            let tick = Self::place(&view, "Tick", &[]);
            let ticked = self.eyes.click(&view, tick, Button::Left, never, send);
            self.check("a click on a tick box", ticked, Ok(Proof::Seen));
            let after = self.app.ask(id::TICK, BM_GETCHECK, 0, 0);
            self.check("it's ticked", after, 1 - before);

            for (towards, lower) in [(Towards::Up, false), (Towards::Down, true)] {
                let before = self.app.ask(id::LIST, LB_GETTOPINDEX, 0, 0);
                let view = self.look();
                let list = view.elements.iter().position(|e| e.kind.0 == LIST);
                let list = list.expect("the list is there");
                let turned = self.eyes.wheel(&view, list, towards, never, send);
                self.check("the wheel", turned, Ok(Proof::SomethingChanged));
                let after = self.app.ask(id::LIST, LB_GETTOPINDEX, 0, 0);
                self.check(
                    "the list moved",
                    (after != before, after > before),
                    (true, lower),
                );
            }

            // Another window moves over the button.
            let before = self.app.text(id::RESULT);
            let view = self.look();
            let count = Self::place(&view, "Count", &[]);
            let area = view.elements[count].area;
            // SAFETY: only moves the test app's own little window.
            let moved = unsafe {
                FindWindowW(w!("STATIC"), w!("Menu")).and_then(|menu| {
                    let (width, height) = (area.right - area.left, area.bottom - area.top);
                    let flags = SWP_NOACTIVATE;
                    let on_top = Some(HWND_TOPMOST);
                    SetWindowPos(menu, on_top, area.left, area.top, width, height, flags)
                })
            };
            self.check("the cover was moved", moved.is_ok(), true);
            let covered = self.eyes.click(&view, count, Button::Left, never, send);
            self.check("a covered button", covered, Err(CannotAct::Covered));
            let same = self.app.text(id::RESULT);
            self.check("it wasn't clicked", same, before);
            let grey = Self::place(&view, "Grey", &[]);
            let grey = self.eyes.click(&view, grey, Button::Left, never, send);
            self.check("a click on a grey button", grey, Err(CannotAct::Disabled));
        }

        fn opens_a_dialog(&mut self, name: &str) {
            let view = self.look();
            let count = Self::place(&view, "Count", &[]);
            let started = Instant::now();
            let pressed = self.press(name);
            let took = started.elapsed();
            self.check(name, pressed, Ok(Proof::SomethingChanged));
            println!("{name}, which opens a dialog, took {took:.0?}");
            // The dialog is in the way now, so nothing behind it may be pressed.
            let behind = self.eyes.press(&view, count, never);
            self.check("behind a dialog", behind, Err(CannotAct::Disabled));
            // SAFETY: only finds the test app's own dialog and closes it.
            let closed = unsafe {
                FindWindowW(None, app::DIALOG_TITLE)
                    .and_then(|dialog| PostMessageW(Some(dialog), WM_CLOSE, WPARAM(0), LPARAM(0)))
            };
            self.check("the dialog was open", closed.is_ok(), true);
            sleep(Duration::from_millis(200));
        }
    }

    pub fn run() -> ExitCode {
        zipsay_driver::use_real_pixels();
        let mut trial = Trial {
            eyes: Eyes::open().expect("Windows always has UI Automation"),
            app: App::start(),
            failed: 0,
            times: Vec::new(),
        };
        let rounds = std::env::args().nth(1).and_then(|n| n.parse().ok());
        for round in 1..=rounds.unwrap_or(30) {
            trial.well_behaved(round);
        }
        trial.times.sort();
        let times = &trial.times;
        println!(
            "{} actions, each with a look before and a check after: middle {:.0?}, 95% within {:.0?}",
            times.len(),
            times[times.len() / 2],
            times[times.len() * 95 / 100]
        );
        trial.badly_behaved();
        if trial.failed == 0 {
            println!("PASSED");
            ExitCode::SUCCESS
        } else {
            println!("FAILED {} checks", trial.failed);
            ExitCode::FAILURE
        }
    }
}
