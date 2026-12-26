//! Do our actions work, and do we notice when they don't?
//!
//! `cargo run -p zipsay-driver --example act_trial` opens a small test app. Some
//! of its controls behave, and some don't. Every result is checked a second way,
//! by asking the control itself instead of the accessibility tools we used.
//! It also uses the mouse and keyboard for a moment, so please keep your hands
//! off them.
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
    pub const CORRECTING: i32 = 119;
    pub const JUMPY: i32 = 120;
    pub const SLOW: i32 = 121;
    pub const SHEET: i32 = 122;
    pub const DESK: i32 = 123;
    pub const STUCK: i32 = 124;
}

#[cfg(windows)]
mod app {
    use std::cell::{self, RefCell};
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread::sleep;
    use std::time::{Duration, Instant};

    use windows::Win32::Foundation::{DISP_E_EXCEPTION, DISP_E_UNKNOWNNAME, RPC_E_CALL_REJECTED};
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
    use windows::Win32::Graphics::Gdi::MapWindowPoints;
    use windows::Win32::System::Com::{
        COINIT_APARTMENTTHREADED, CoInitializeEx, DISPATCH_FLAGS, DISPPARAMS, EXCEPINFO, IDispatch,
        IDispatch_Impl, ITypeInfo,
    };
    use windows::Win32::System::Variant::{VARIANT, VT_BSTR};
    use windows::Win32::UI::Accessibility::LresultFromObject;
    use windows::Win32::UI::Accessibility::{
        IInvokeProvider, IInvokeProvider_Impl, IRawElementProviderSimple,
        IRawElementProviderSimple_Impl, IScrollProvider, IScrollProvider_Impl, IToggleProvider,
        IToggleProvider_Impl, IValueProvider, IValueProvider_Impl, ProviderOptions,
        ProviderOptions_ServerSideProvider, ProviderOptions_UseComThreading, ScrollAmount,
        ScrollAmount_LargeIncrement, ToggleState, ToggleState_Off, ToggleState_On,
        UIA_ButtonControlTypeId, UIA_CheckBoxControlTypeId, UIA_ControlTypePropertyId,
        UIA_DataItemControlTypeId, UIA_InvokePatternId, UIA_PATTERN_ID, UIA_PROPERTY_ID,
        UIA_PaneControlTypeId, UIA_ScrollPatternId, UIA_TogglePatternId, UIA_ValuePatternId,
        UiaHostProviderFromHwnd, UiaReturnRawElementProvider, UiaRootObjectId,
    };
    use windows::Win32::UI::Input::KeyboardAndMouse::{SetFocus, VK_DELETE, VK_ESCAPE, VK_RETURN};
    use windows::Win32::UI::WindowsAndMessaging::{
        BS_AUTOCHECKBOX, BS_AUTORADIOBUTTON, CW_USEDEFAULT, CallWindowProcW, CreateWindowExW,
        DefWindowProcW, DestroyWindow, DispatchMessageW, EN_CHANGE, ES_AUTOHSCROLL, ES_MULTILINE,
        ES_PASSWORD, ES_READONLY, FindWindowExW, GetClassInfoW, GetClientRect, GetDlgItem,
        GetMessageW, GetParent, GetWindowTextLengthW, GetWindowTextW, HMENU, HWND_TOP, KillTimer,
        LB_ADDSTRING, MB_OK, MSG, MessageBoxW, OBJID_NATIVEOM, PM_NOREMOVE, PM_QS_SENDMESSAGE,
        PeekMessageW, PostQuitMessage, RegisterClassW, SW_SHOWNOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
        SendMessageW, SetTimer, SetWindowPos, SetWindowTextW, ShowWindow, TranslateMessage,
        WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP, WM_CHAR, WM_COMMAND, WM_DESTROY, WM_GETOBJECT,
        WM_KEYDOWN, WM_SETTEXT, WM_TIMER, WNDCLASSW, WNDPROC, WS_CHILD, WS_DISABLED,
        WS_EX_NOACTIVATE, WS_EX_TOPMOST, WS_OVERLAPPEDWINDOW, WS_POPUP, WS_VISIBLE, WS_VSCROLL,
    };
    use windows::core::{BOOL, BSTR, Error, HSTRING, IUnknown, PCWSTR, Result, implement, w};
    use windows::core::{GUID, Interface};

    use super::id;

    pub const TITLE: PCWSTR = w!("Zipsay test controls");
    pub const DIALOG_TITLE: PCWSTR = w!("Zipsay test dialog");

    const FORGOTTEN: usize = 2;
    const REFUSAL: usize = 3;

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

    /// Like Notepad, which can need 80 ms for a letter, but still answers when
    /// someone asks for its text.
    fn be_slow() {
        let until = Instant::now() + Duration::from_millis(80);
        let mut message = MSG::default();
        while Instant::now() < until {
            // SAFETY: only answers what other programs ask.
            unsafe {
                let _ = PeekMessageW(&mut message, None, 0, 0, PM_NOREMOVE | PM_QS_SENDMESSAGE);
            }
            sleep(Duration::from_millis(1));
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
                        // Like spelling correction.
                        id::CORRECTING if what == EN_CHANGE => {
                            let this = HWND(second.0 as *mut _);
                            let mut text = [0; 20];
                            let length = GetWindowTextW(this, &mut text) as usize;
                            if String::from_utf16_lossy(&text[..length]) == "teh" {
                                let _ = SetWindowTextW(this, w!("the"));
                            }
                        }
                        id::SLOW if what == EN_CHANGE => be_slow(),
                        // Jumps on to the password box, like boxes for a code.
                        id::JUMPY if what == EN_CHANGE => {
                            let this = HWND(second.0 as *mut _);
                            if GetWindowTextLengthW(this) >= 10
                                && let Ok(next) = GetDlgItem(Some(window), id::PASSWORD)
                            {
                                let _ = SetFocus(Some(next));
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
                WM_TIMER if first.0 == REFUSAL => {
                    let _ = KillTimer(Some(window), REFUSAL);
                    MessageBoxW(Some(window), w!("Not allowed"), DIALOG_TITLE, MB_OK);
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

    /// A tick box that keeps its whole program busy before it changes.
    #[implement(IRawElementProviderSimple, IToggleProvider)]
    struct Stuck(
        /// A window handle, as a number that any thread may hold.
        usize,
    );

    static STUCK_TICK: AtomicBool = AtomicBool::new(false);

    impl IRawElementProviderSimple_Impl for Stuck_Impl {
        fn ProviderOptions(&self) -> Result<ProviderOptions> {
            Ok(ProviderOptions_ServerSideProvider | ProviderOptions_UseComThreading)
        }

        fn GetPatternProvider(&self, pattern: UIA_PATTERN_ID) -> Result<IUnknown> {
            if pattern == UIA_TogglePatternId {
                Ok(IToggleProvider::from(Stuck(self.0)).into())
            } else {
                Err(Error::empty())
            }
        }

        fn GetPropertyValue(&self, property: UIA_PROPERTY_ID) -> Result<VARIANT> {
            Ok(if property == UIA_ControlTypePropertyId {
                VARIANT::from(UIA_CheckBoxControlTypeId.0)
            } else {
                VARIANT::default()
            })
        }

        fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
            // SAFETY: the window belongs to this program.
            unsafe { UiaHostProviderFromHwnd(HWND(self.0 as *mut _)) }
        }
    }

    impl IToggleProvider_Impl for Stuck_Impl {
        fn Toggle(&self) -> Result<()> {
            sleep(Duration::from_secs(2));
            STUCK_TICK.fetch_xor(true, Ordering::SeqCst);
            Ok(())
        }

        fn ToggleState(&self) -> Result<ToggleState> {
            Ok(if STUCK_TICK.load(Ordering::SeqCst) {
                ToggleState_On
            } else {
                ToggleState_Off
            })
        }
    }

    unsafe extern "system" fn on_stuck(
        window: HWND,
        message: u32,
        first: WPARAM,
        second: LPARAM,
    ) -> LRESULT {
        // SAFETY: passes on exactly what Windows gave us.
        unsafe {
            if message == WM_GETOBJECT && second.0 as i32 == UiaRootObjectId {
                let provider: IRawElementProviderSimple = Stuck(window.0 as usize).into();
                UiaReturnRawElementProvider(window, first, second, &provider)
            } else if message == WHERE {
                LRESULT(STUCK_TICK.load(Ordering::SeqCst).into())
            } else {
                DefWindowProcW(window, message, first, second)
            }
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

    /// Like Excel in the ways that matter for typing. It has one cell, B2. The
    /// first letter opens a small box on top of it, and Enter puts the text in the
    /// cell. This is every object that Excel offers to other programs at once.
    #[implement(IDispatch, Agile = false)]
    struct Excel(
        /// The sheet's window, as a number that any thread may hold.
        usize,
    );

    thread_local! {
        static SHEET_TEXT: RefCell<String> = const { RefCell::new(String::new()) };
        static SUGGESTS: cell::Cell<bool> = const { cell::Cell::new(false) };
        static CHOSEN: cell::Cell<bool> = const { cell::Cell::new(false) };
        static EDIT: cell::Cell<WNDPROC> = const { cell::Cell::new(None) };
    }

    const NAMES: [PCWSTR; 19] = [
        w!("ActiveSheet"),
        w!("Application"),
        w!("ActiveCell"),
        w!("VisibleRange"),
        w!("Panes"),
        w!("Item"),
        w!("Range"),
        w!("Goto"),
        w!("Address"),
        w!("Formula"),
        w!("Text"),
        w!("Left"),
        w!("Top"),
        w!("Width"),
        w!("Height"),
        w!("Count"),
        w!("AllowEdit"),
        w!("PointsToScreenPixelsX"),
        w!("PointsToScreenPixelsY"),
    ];

    impl Excel {
        fn sheet(&self) -> HWND {
            HWND(self.0 as *mut _)
        }

        fn choose(&self) {
            // Like the inside of merged cells: Excel chooses another one.
            CHOSEN.set(SHEET_TEXT.with_borrow(|text| text != "merged"));
            // SAFETY: plain window calls on the thread that owns the windows.
            unsafe {
                let _ = SetFocus(Some(self.sheet()));
            }
        }

        fn answer(&self, name: &str, about: Option<&VARIANT>) -> Result<VARIANT> {
            let number = || about.map_or(Ok(0), i32::try_from);
            let mut spot = [POINT::default()];
            let mut area = RECT::default();
            // SAFETY: plain window calls on the thread that owns the windows, and
            // the kind says that there is a text.
            let asked = unsafe {
                if FindWindowExW(GetParent(self.sheet()).ok(), None, CELL_EDITOR, None).is_ok() {
                    return Err(RPC_E_CALL_REJECTED.into());
                }
                let _ = GetClientRect(self.sheet(), &mut area);
                let _ = MapWindowPoints(Some(self.sheet()), None, &mut spot);
                about.and_then(|about| {
                    let about = &about.Anonymous.Anonymous;
                    (about.vt == VT_BSTR).then(|| about.Anonymous.bstrVal.to_vec())
                })
            };
            let text = SHEET_TEXT.with_borrow(Clone::clone);
            Ok(match name {
                "Range" if asked != Some("B2".encode_utf16().collect()) => {
                    return Err(DISP_E_EXCEPTION.into());
                }
                "Goto" => {
                    self.choose();
                    VARIANT::default()
                }
                "Address" => VARIANT::from(if CHOSEN.get() { "$B$2" } else { "$B$3" }),
                "Formula" | "Text" => VARIANT::from(text.as_str()),
                "Left" | "Top" => VARIANT::from(0.0),
                "Width" => VARIANT::from(f64::from(area.right)),
                "Height" => VARIANT::from(f64::from(area.bottom)),
                "Count" => VARIANT::from(1),
                "AllowEdit" => VARIANT::from(text != "locked"),
                "PointsToScreenPixelsX" => VARIANT::from(spot[0].x + number()?),
                "PointsToScreenPixelsY" => VARIANT::from(spot[0].y + number()?),
                _ => VARIANT::from(IDispatch::from(Excel(self.0))),
            })
        }
    }

    impl IDispatch_Impl for Excel_Impl {
        fn GetTypeInfoCount(&self) -> Result<u32> {
            Ok(0)
        }

        fn GetTypeInfo(&self, _: u32, _: u32) -> Result<ITypeInfo> {
            Err(Error::empty())
        }

        fn GetIDsOfNames(
            &self,
            _: *const GUID,
            names: *const PCWSTR,
            _: u32,
            _: u32,
            numbers: *mut i32,
        ) -> Result<()> {
            // SAFETY: Windows gives us a name and a place for its number.
            unsafe {
                let place = NAMES
                    .iter()
                    .position(|it| it.as_wide() == (*names).as_wide());
                *numbers = place.ok_or(DISP_E_UNKNOWNNAME)? as i32;
            }
            Ok(())
        }

        fn Invoke(
            &self,
            number: i32,
            _: *const GUID,
            _: u32,
            _: DISPATCH_FLAGS,
            question: *const DISPPARAMS,
            answer: *mut VARIANT,
            _: *mut EXCEPINFO,
            _: *mut u32,
        ) -> Result<()> {
            // SAFETY: Windows gives us a question, and a place for the answer or
            // nothing.
            unsafe {
                let about = ((*question).cArgs > 0).then(|| &*(*question).rgvarg);
                let name = NAMES[number as usize].to_string().unwrap_or_default();
                let says = self.answer(&name, about)?;
                if !answer.is_null() {
                    answer.write(says);
                }
            }
            Ok(())
        }
    }

    pub const CELL_EDITOR: PCWSTR = w!("EXCEL6");

    unsafe extern "system" fn on_sheet(
        window: HWND,
        message: u32,
        first: WPARAM,
        second: LPARAM,
    ) -> LRESULT {
        // SAFETY: plain window calls on the thread that owns the windows.
        unsafe {
            if message == WM_GETOBJECT && second.0 as i32 == OBJID_NATIVEOM.0 {
                let excel: IDispatch = Excel(window.0 as usize).into();
                return LresultFromObject(&IDispatch::IID, first, &excel);
            } else if message == WM_SETTEXT {
                SHEET_TEXT.take();
                if let Ok(editor) = FindWindowExW(GetParent(window).ok(), None, CELL_EDITOR, None) {
                    let _ = DestroyWindow(editor);
                }
            } else if message == WM_CHAR && first.0 >= 32 {
                let mut area = RECT::default();
                let mut corner = [POINT::default()];
                let _ = GetClientRect(window, &mut area);
                let _ = MapWindowPoints(Some(window), GetParent(window).ok(), &mut corner);
                let editor = CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    CELL_EDITOR,
                    w!(""),
                    WS_CHILD | WS_VISIBLE | WINDOW_STYLE(ES_AUTOHSCROLL as u32),
                    corner[0].x,
                    corner[0].y,
                    area.right,
                    area.bottom,
                    GetParent(window).ok(),
                    None,
                    None,
                    None,
                )
                .expect("the box opens");
                let _ = SetWindowPos(editor, Some(HWND_TOP), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
                let _ = SetFocus(Some(editor));
                SUGGESTS.set(true);
                return SendMessageW(editor, message, Some(first), Some(second));
            }
            DefWindowProcW(window, message, first, second)
        }
    }

    unsafe extern "system" fn on_desk(
        window: HWND,
        message: u32,
        first: WPARAM,
        second: LPARAM,
    ) -> LRESULT {
        // SAFETY: passes on exactly what Windows gave us.
        unsafe { DefWindowProcW(window, message, first, second) }
    }

    fn leave_the_editor(editor: HWND) {
        // SAFETY: plain window calls on the thread that owns the windows.
        unsafe {
            let sheet = GetParent(editor).ok();
            let _ = DestroyWindow(editor);
            if let Some(cell) = sheet.and_then(|it| GetDlgItem(Some(it), id::SHEET).ok()) {
                let _ = SetFocus(Some(cell));
            }
        }
    }

    unsafe extern "system" fn on_cell_editor(
        window: HWND,
        message: u32,
        first: WPARAM,
        second: LPARAM,
    ) -> LRESULT {
        // SAFETY: plain window calls on the thread that owns the windows.
        unsafe {
            if message == WM_KEYDOWN && first.0 == usize::from(VK_DELETE.0) {
                SUGGESTS.set(false);
            } else if message == WM_KEYDOWN && first.0 == usize::from(VK_ESCAPE.0) {
                leave_the_editor(window);
                return LRESULT(0);
            } else if message == WM_KEYDOWN && first.0 == usize::from(VK_RETURN.0) {
                let mut text = [0; 200];
                let length = GetWindowTextW(window, &mut text) as usize;
                let mut text = String::from_utf16_lossy(&text[..length]);
                if text.starts_with('=') {
                    text = "a formula".into();
                } else if let Some(plain) = text.strip_prefix('\'') {
                    text = plain.into();
                }
                if SUGGESTS.get() {
                    text += "sauce";
                }
                // It already shows a text that it is about to complain about.
                let refuses = text == "refused";
                CHOSEN.set(refuses);
                SHEET_TEXT.set(text);
                let sheet = GetParent(window).ok();
                leave_the_editor(window);
                if refuses {
                    SetTimer(sheet.and_then(|it| GetParent(it).ok()), REFUSAL, 100, None);
                }
                return LRESULT(0);
            }
            CallWindowProcW(EDIT.get(), window, message, first, second)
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
                lpfnWndProc: Some(on_sheet),
                lpszClassName: w!("EXCEL7"),
                ..Default::default()
            });
            let mut edit = WNDCLASSW::default();
            GetClassInfoW(None, w!("EDIT"), &mut edit).expect("Windows has text boxes");
            EDIT.set(edit.lpfnWndProc);
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(on_cell_editor),
                lpszClassName: CELL_EDITOR,
                ..edit
            });
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(on_desk),
                lpszClassName: w!("XLDESK"),
                ..Default::default()
            });
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(on_sleepy),
                lpszClassName: w!("ZipsaySleepy"),
                ..Default::default()
            });
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(on_stuck),
                lpszClassName: w!("ZipsayStuck"),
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
                756,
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
                top += height + 2;
                control.expect("the control is made")
            };
            let (button, edit) = (w!("BUTTON"), w!("EDIT"));
            add(button, w!("Count"), id::COUNT, 0, 26);
            add(button, w!("Late"), id::LATE, 0, 26);
            add(button, w!("Nothing"), id::NOTHING, 0, 26);
            add(button, w!("Dialog"), id::DIALOG, 0, 20);
            add(button, w!("Menu"), id::MENU, 0, 20);
            add(button, w!("Grey"), id::GREY, WS_DISABLED.0 as i32, 20);
            add(button, w!("Tick"), id::TICK, BS_AUTOCHECKBOX, 26);
            add(w!("ZipsayBlocking"), w!("Blocking"), id::BLOCKING, 0, 26);
            add(w!("ZipsayStuck"), w!("Stuck"), id::STUCK, 0, 14);
            add(w!("ZipsayCell"), w!("Cell"), id::CELL, 0, 20);
            let desk = add(w!("XLDESK"), w!("Desk"), id::DESK, 0, 20);
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("EXCEL7"),
                w!("Sheet"),
                WS_CHILD | WS_VISIBLE,
                0,
                0,
                370,
                20,
                Some(desk),
                Some(HMENU(id::SHEET as isize as *mut _)),
                None,
                None,
            )
            .expect("the sheet is made");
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
                (w!("Correcting"), id::CORRECTING, ES_AUTOHSCROLL, 22),
                (w!("Jumpy"), id::JUMPY, ES_AUTOHSCROLL, 22),
                (w!("Slow"), id::SLOW, ES_AUTOHSCROLL, 22),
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
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP, VK_CONTROL, VK_ESCAPE, keybd_event,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        BM_GETCHECK, CreateWindowExW, DestroyWindow, FindWindowExW, FindWindowW, GetClassNameW,
        GetDlgItem, GetForegroundWindow, GetWindowThreadProcessId, HWND_TOPMOST, LB_GETTOPINDEX,
        PostMessageW, SWP_NOACTIVATE, SWP_NOSIZE, SendMessageW, SetForegroundWindow, SetWindowPos,
        WINDOW_EX_STYLE, WM_CLOSE, WM_GETTEXT, WM_SETTEXT, WS_POPUP, WS_VISIBLE,
    };
    use windows::core::{HSTRING, w};
    use zipsay_driver::act::{CannotAct, Proof, Towards};
    use zipsay_driver::batch::{Batch, Button, Input};
    use zipsay_driver::input;
    use zipsay_driver::see::{Eyes, From, Limits, View};

    use super::{app, id};

    struct App(Child, HWND);

    /// A window that takes the keyboard away.
    struct InFront(HWND);

    impl Drop for InFront {
        fn drop(&mut self) {
            // SAFETY: closes the window that this thread made.
            let _ = unsafe { DestroyWindow(self.0) };
        }
    }

    impl InFront {
        fn open() -> Self {
            let (class, name) = (w!("STATIC"), w!("In front"));
            let style = WS_POPUP | WS_VISIBLE;
            // SAFETY: a plain window, on this thread.
            unsafe {
                let window = CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    class,
                    name,
                    style,
                    0,
                    0,
                    60,
                    40,
                    None,
                    None,
                    None,
                    None,
                );
                let window = window.expect("the window opens");
                let _ = SetForegroundWindow(window);
                Self(window)
            }
        }
    }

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

        /// Windows shows other programs an empty text for a password box, but
        /// does tell how long the text is.
        fn secret_length(&self) -> isize {
            const EM_LINELENGTH: u32 = 0xC1;
            self.ask(id::PASSWORD, EM_LINELENGTH, 0, 0)
        }

        fn empty_the_cell(&self) {
            // SAFETY: only sends a message to the test app's own sheet.
            unsafe {
                let desk = GetDlgItem(Some(self.1), id::DESK).ok();
                let sheet = desk.and_then(|desk| GetDlgItem(Some(desk), id::SHEET).ok());
                SendMessageW(sheet.expect("it's there"), WM_SETTEXT, None, None);
            }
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
                if let Some(class) = self.other_program_in_front() {
                    println!(
                        "{what}: got {got:?}, but a window of another program ({class}) is in"
                    );
                    println!(
                        "front, so this says nothing. Leave the computer alone and try again."
                    );
                    let _ = self.app.0.kill();
                    std::process::exit(2);
                }
                println!("FAILED: {what}: got {got:?}, wanted {wanted:?}");
            }
        }

        fn other_program_in_front(&self) -> Option<String> {
            let mut class = [0; 64];
            // SAFETY: only asks about windows, and `class` is valid for writing.
            unsafe {
                let front = GetForegroundWindow();
                let mut owner = 0;
                GetWindowThreadProcessId(front, Some(&mut owner));
                let length = GetClassNameW(front, &mut class) as usize;
                let mut tested = 0;
                GetWindowThreadProcessId(self.app.1, Some(&mut tested));
                let is_ours = [tested, std::process::id()].contains(&owner);
                (!is_ours).then(|| String::from_utf16_lossy(&class[..length]))
            }
        }

        fn press(&mut self, name: &str) -> Result<Proof, CannotAct> {
            let started = Instant::now();
            let view = self.look();
            let result = self
                .eyes
                .press(&view, Self::place(&view, name, &[]), never)
                .map(|done| done.proof);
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
            // It does it in the end, so "nothing happened" would be wrong.
            let stuck = self.press("Stuck");
            self.check("a stuck app", stuck, Err(CannotAct::NotAnswering));
            let ticked = self.app.ask(id::STUCK, app::WHERE, 0, 0);
            self.check("it was ticked later", ticked, 1);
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
            let length = self.app.secret_length();
            self.check("the password box is still empty", length, 0);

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
            self.with_the_keyboard();

            // It becomes another button between looking and pressing.
            let label = self.app.text(id::RESULT);
            let view = self.look();
            let count = Self::place(&view, "Count", &[]);
            self.app.rename(id::COUNT, "Delete everything");
            let changed = self.eyes.press(&view, count, never).map(|done| done.proof);
            self.check("a renamed button", changed, Err(CannotAct::Changed));
            self.app.rename(id::COUNT, "Count");
            let stopped = self
                .eyes
                .press(&view, count, || true)
                .map(|done| done.proof);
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
                let clicked = self
                    .eyes
                    .click(&view, count, Button::Left, never, send)
                    .map(|done| done.proof);
                self.check("a click", clicked, Ok(Proof::SomethingChanged));
                let after = self.app.text(id::RESULT);
                self.check("it was clicked", after != before, true);
            }
            let before = self.app.ask(id::TICK, BM_GETCHECK, 0, 0);
            let view = self.look();
            let tick = Self::place(&view, "Tick", &[]);
            let ticked = self
                .eyes
                .click(&view, tick, Button::Left, never, send)
                .map(|done| done.proof);
            self.check("a click on a tick box", ticked, Ok(Proof::Seen));
            let after = self.app.ask(id::TICK, BM_GETCHECK, 0, 0);
            self.check("it's ticked", after, 1 - before);

            for (towards, lower) in [(Towards::Up, false), (Towards::Down, true)] {
                let before = self.app.ask(id::LIST, LB_GETTOPINDEX, 0, 0);
                let view = self.look();
                let list = view.elements.iter().position(|e| e.kind.0 == LIST);
                let list = list.expect("the list is there");
                let turned = self
                    .eyes
                    .wheel(&view, list, towards, never, send)
                    .map(|done| done.proof);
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
            let covered = self
                .eyes
                .click(&view, count, Button::Left, never, send)
                .map(|done| done.proof);
            self.check("a covered button", covered, Err(CannotAct::Covered));
            let same = self.app.text(id::RESULT);
            self.check("it wasn't clicked", same, before);
            let grey = Self::place(&view, "Grey", &[]);
            let grey = self
                .eyes
                .click(&view, grey, Button::Left, never, send)
                .map(|done| done.proof);
            self.check("a click on a grey button", grey, Err(CannotAct::Disabled));
        }

        /// Types into a box, and checks what it really holds. `allowed` is how many
        /// groups may be sent before the person stops us.
        fn types(
            &mut self,
            name: &str,
            text: &str,
            allowed: usize,
        ) -> (Result<Proof, CannotAct>, usize) {
            const BOXES: [i32; 3] = [50004, 50030, 50029];
            let mut sent = 0;
            let send = |batch: &Batch| {
                sent += 1;
                sent <= allowed && input::send(batch, 0x5A49_5053).is_ok()
            };
            let result = self.type_with(name, text, &BOXES, send);
            (result, sent)
        }

        /// B2 is the cell of the imitation Excel, and all others are boxes.
        fn type_with(
            &self,
            name: &str,
            text: &str,
            kinds: &[i32],
            send: impl FnMut(&Batch) -> bool,
        ) -> Result<Proof, CannotAct> {
            if name == "B2" {
                return self.eyes.type_in_cell(self.app.1, name, text, never, send);
            }
            let view = self.look();
            let place = Self::place(&view, name, kinds);
            self.eyes.type_text(&view, place, text, never, send)
        }

        fn with_the_keyboard(&mut self) {
            const ANY: usize = usize::MAX;
            const EM_SETSEL: u32 = 0xB1;
            self.app.rename(id::BOX, "");
            let mut whole = String::new();
            for text in [
                "plain",
                " سلام, 日本語 😀",
                " and a longer text 👩‍👩‍👧 that takes a few groups.",
            ] {
                whole += text;
                let (typed, _) = self.types("Box", text, ANY);
                self.check("typing", typed, Ok(Proof::Seen));
                let holds = self.app.text(id::BOX);
                self.check("the typed text", holds, whole.clone());
            }

            // At "hell|one" it already looks as if "hello" was typed over the "o".
            self.app.rename(id::SLOW, "one");
            for wanted in ["helloone", "hellohelloone"] {
                let (typed, _) = self.types("Slow", "hello", ANY);
                self.check("a slow box", typed, Ok(Proof::Seen));
                let holds = self.app.text(id::SLOW);
                self.check("all of it is there", holds, wanted.into());
            }
            self.app.rename(id::SLOW, "");
            let (typed, _) = self.types("Slow", "This takes more than two seconds.", ANY);
            self.check("a long text in a slow box", typed, Ok(Proof::Seen));

            // Typing replaces what is selected.
            self.app.ask(id::BOX, EM_SETSEL, 0, 5);
            whole.replace_range(..5, "new");
            let (typed, _) = self.types("Box", "new", ANY);
            self.check("over a selection", typed, Ok(Proof::Seen));
            let holds = self.app.text(id::BOX);
            self.check("only that was replaced", holds, whole.clone());

            // Nothing may arrive in any of these.
            for (name, text, wanted) in [
                ("Box", "send\n", CannotAct::NotText),
                ("Box", "next\tbox", CannotAct::NotText),
                ("Password", "hello", CannotAct::Secret),
                ("Fixed", "hello", CannotAct::Disabled),
                ("Cell", "hello", CannotAct::Unsupported),
            ] {
                let typed = self.types(name, text, ANY);
                self.check(name, typed, (Err(wanted), 0));
            }
            let holds = self.app.text(id::BOX);
            self.check("the box is still the same", holds, whole);
            let length = self.app.secret_length();
            self.check("nothing was typed in the password box", length, 0);

            let (corrected, _) = self.types("Correcting", "teh", ANY);
            self.check("a box that corrects", corrected, Ok(Proof::Altered));
            // It stops after the first group.
            let stubborn = self.types("Stubborn", &"hello ".repeat(9), ANY);
            self.check("typing in vain", stubborn, (Ok(Proof::Nothing), 1));
            let jumpy = self.types("Jumpy", &"hello ".repeat(9), ANY);
            let secret = (Err(CannotAct::Secret), 1);
            self.check("a box that jumps to the password", jumpy, secret);
            // Six letters are the rest of the only group.
            let rest = self.app.secret_length();
            self.check("the letters that went along", rest, 6);

            self.app.rename(id::BOX, "");
            let refused = self.types("Box", &"hello ".repeat(9), 0);
            self.check("not allowed", refused, (Err(CannotAct::Refused), 1));
            let halfway = self.types("Box", &"hello ".repeat(9), 2);
            self.check("stopped halfway", halfway, (Err(CannotAct::Stopped), 3));
            let holds = self.app.text(id::BOX);
            self.check("only a part", holds, "hello ".repeat(9)[..32].into());

            // It must not take the keyboard from another window.
            let other = InFront::open();
            let behind = self.types("Box", "hello", ANY);
            let elsewhere = (Err(CannotAct::KeyboardElsewhere), 0);
            self.check("a window at the back", behind, elsewhere);
            drop(other);

            // Together with Ctrl, letters would be shortcuts.
            let ctrl = |flags| {
                // SAFETY: only presses or releases Ctrl.
                unsafe { keybd_event(VK_CONTROL.0 as u8, 0, flags, 0) };
                sleep(Duration::from_millis(50));
            };
            ctrl(KEYBD_EVENT_FLAGS(0));
            let held = self.types("Box", "hello", ANY);
            ctrl(KEYEVENTF_KEYUP);
            self.check("Ctrl is down", held, (Err(CannotAct::KeyHeldDown), 0));

            for text in [
                "Apple",
                "=1+1",
                "'quoted'",
                "A text of a few groups. 😀 سلام",
            ] {
                let typed = self.types("B2", text, ANY).0;
                self.check(text, typed, Ok(Proof::Seen));
            }
            let refused = self.types("B2", "refused", ANY).0;
            self.check("a refused text", refused, Ok(Proof::SomethingChanged));
            self.close_the_dialog();

            let window = self.app.1;
            for name in ["Box", "B2"] {
                self.is_interrupted(name, 0, || Some(InFront::open()));
            }
            self.is_interrupted("B2", 1, || {
                // As if the person chose another cell.
                // SAFETY: only moves the test app's own little box.
                unsafe {
                    let desk = GetDlgItem(Some(window), id::DESK).ok();
                    let editor = FindWindowExW(desk, None, app::CELL_EDITOR, None);
                    let flags = SWP_NOACTIVATE | SWP_NOSIZE;
                    let moved =
                        editor.and_then(|editor| SetWindowPos(editor, None, 0, 15, 0, 0, flags));
                    moved.expect("the box is open");
                }
                None
            });

            for (holds, error) in [
                ("locked", CannotAct::Disabled),
                ("merged", CannotAct::NoSuchCell),
            ] {
                let typed = self.types("B2", holds, ANY).0;
                self.check(holds, typed, Ok(Proof::Seen));
                let ignored = self.types("B2", "hello", ANY);
                self.check("a cell that won't take it", ignored, (Err(error), 0));
                self.app.empty_the_cell();
            }
        }

        /// Something happens between two groups, so the second must not be sent.
        /// Our letters are only taken back if they opened a box on another cell.
        fn is_interrupted(
            &mut self,
            name: &str,
            taken_back: usize,
            happens: impl Fn() -> Option<InFront>,
        ) {
            let mut other = None;
            let (mut groups, mut escapes) = (0, 0);
            let text = "hello ".repeat(9);
            let result = self.type_with(name, &text, &[50004], |batch: &Batch| {
                if batch.inputs()[0] == Input::KeyDown(VK_ESCAPE.0) {
                    escapes += 1;
                    return input::send(batch, 0x5A49_5053).is_ok();
                }
                groups += 1;
                if groups == 2 {
                    return false;
                }
                let done = input::send(batch, 0x5A49_5053).is_ok();
                sleep(Duration::from_millis(100));
                other = happens();
                done
            });
            let elsewhere = (Err(CannotAct::KeyboardElsewhere), 1, taken_back);
            self.check("interrupted", (result, groups, escapes), elsewhere);
            self.app.empty_the_cell();
            drop(other);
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
            let behind = self.eyes.press(&view, count, never).map(|done| done.proof);
            self.check("behind a dialog", behind, Err(CannotAct::Disabled));
            self.close_the_dialog();
        }

        fn close_the_dialog(&mut self) {
            // SAFETY: only finds the test app's own dialog and closes it.
            let close = || unsafe {
                FindWindowW(None, app::DIALOG_TITLE)
                    .and_then(|dialog| PostMessageW(Some(dialog), WM_CLOSE, WPARAM(0), LPARAM(0)))
            };
            // The window behind it is switched off a moment before it shows.
            let closed = (0..20).any(|_| {
                let closed = close().is_ok();
                if !closed {
                    sleep(Duration::from_millis(20));
                }
                closed
            });
            self.check("the dialog was open", closed, true);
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
