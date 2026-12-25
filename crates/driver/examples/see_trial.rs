//! How quickly can we read a window, and does the app survive it?
//!
//! `cargo run -p zipsay-driver --example see_trial` reads a test app whose list
//! never ends, and checks that the app still answers. Then it shows that asking
//! for the whole list at once would have frozen it.
//!
//! Add `open` to read every window you have open, or `window` and a part of a title
//! to test one app thoroughly. Both print how many things there are and how long
//! it took, never what they say.

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    trial::run()
}

#[cfg(not(windows))]
fn main() {
    println!("This trial only runs on Windows.");
}

/// An app with a list that never ends.
#[cfg(windows)]
mod endless {
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::Com::SAFEARRAY;
    use windows::Win32::System::Ole::{SafeArrayCreateVector, SafeArrayPutElement};
    use windows::Win32::System::Variant::{VARIANT, VT_I4};
    use windows::Win32::UI::Accessibility::{
        IRawElementProviderFragment, IRawElementProviderFragment_Impl,
        IRawElementProviderFragmentRoot, IRawElementProviderFragmentRoot_Impl,
        IRawElementProviderSimple, IRawElementProviderSimple_Impl, NavigateDirection,
        NavigateDirection_FirstChild, NavigateDirection_LastChild, NavigateDirection_NextSibling,
        NavigateDirection_Parent, NavigateDirection_PreviousSibling, ProviderOptions,
        ProviderOptions_ServerSideProvider, ProviderOptions_UseComThreading,
        UIA_ButtonControlTypeId, UIA_ControlTypePropertyId, UIA_IsContentElementPropertyId,
        UIA_IsControlElementPropertyId, UIA_IsPasswordPropertyId, UIA_ListControlTypeId,
        UIA_ListItemControlTypeId, UIA_NamePropertyId, UIA_PATTERN_ID, UIA_PROPERTY_ID,
        UiaAppendRuntimeId, UiaHostProviderFromHwnd, UiaRect, UiaReturnRawElementProvider,
        UiaRootObjectId,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CW_USEDEFAULT, CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, MSG,
        PostQuitMessage, RegisterClassW, SW_SHOWNOACTIVATE, ShowWindow, WINDOW_EX_STYLE,
        WM_DESTROY, WM_GETOBJECT, WNDCLASSW, WS_OVERLAPPEDWINDOW,
    };
    use windows::core::{BSTR, Error, IUnknown, Result, implement, w};

    pub const TITLE: windows::core::PCWSTR = w!("Zipsay endless list");

    #[derive(Clone, Copy, PartialEq)]
    enum Part {
        Window,
        List,
        Item(i32),
        /// Comes after the list, and must still be found.
        Button,
        Password,
    }

    #[implement(
        IRawElementProviderSimple,
        IRawElementProviderFragment,
        IRawElementProviderFragmentRoot
    )]
    struct Provider {
        /// A window handle, as a number that any thread may hold.
        window: usize,
        part: Part,
    }

    impl Provider {
        fn other(&self, part: Part) -> Result<IRawElementProviderFragment> {
            let window = self.window;
            Ok(Provider { window, part }.into())
        }
    }

    /// How a provider says "there is none".
    fn none<T>() -> Result<T> {
        Err(Error::empty())
    }

    impl IRawElementProviderSimple_Impl for Provider_Impl {
        fn ProviderOptions(&self) -> Result<ProviderOptions> {
            Ok(ProviderOptions_ServerSideProvider | ProviderOptions_UseComThreading)
        }

        fn GetPatternProvider(&self, _: UIA_PATTERN_ID) -> Result<IUnknown> {
            none()
        }

        fn GetPropertyValue(&self, property: UIA_PROPERTY_ID) -> Result<VARIANT> {
            let (kind, name) = match self.part {
                Part::Window => return Ok(VARIANT::default()),
                Part::List => (UIA_ListControlTypeId, "Colours".to_owned()),
                Part::Item(n) => (UIA_ListItemControlTypeId, format!("Colour {n}")),
                Part::Button => (UIA_ButtonControlTypeId, "OK".to_owned()),
                Part::Password => (UIA_ButtonControlTypeId, "Secret".to_owned()),
            };
            #[allow(non_upper_case_globals, reason = "Windows' own names")]
            Ok(match property {
                UIA_ControlTypePropertyId => VARIANT::from(kind.0),
                UIA_NamePropertyId => VARIANT::from(BSTR::from(name.as_str())),
                UIA_IsPasswordPropertyId => VARIANT::from(self.part == Part::Password),
                UIA_IsControlElementPropertyId | UIA_IsContentElementPropertyId => {
                    VARIANT::from(true)
                }
                _ => VARIANT::default(),
            })
        }

        fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
            if self.part == Part::Window {
                // SAFETY: the window belongs to this program.
                unsafe { UiaHostProviderFromHwnd(HWND(self.window as *mut _)) }
            } else {
                none()
            }
        }
    }

    impl IRawElementProviderFragment_Impl for Provider_Impl {
        fn Navigate(&self, to: NavigateDirection) -> Result<IRawElementProviderFragment> {
            #[allow(non_upper_case_globals, reason = "Windows' own names")]
            let part = match (self.part, to) {
                (Part::Window, NavigateDirection_FirstChild) => Part::List,
                (Part::Window, NavigateDirection_LastChild) => Part::Password,
                (Part::List, NavigateDirection_FirstChild) => Part::Item(0),
                (Part::List, NavigateDirection_NextSibling) => Part::Button,
                (Part::Button, NavigateDirection_NextSibling) => Part::Password,
                (Part::Password, NavigateDirection_PreviousSibling) => Part::Button,
                (Part::Button, NavigateDirection_PreviousSibling) => Part::List,
                // This is the trap: there is always another one.
                (Part::Item(n), NavigateDirection_NextSibling) => Part::Item(n.wrapping_add(1)),
                (Part::Item(n), NavigateDirection_PreviousSibling) if n > 0 => Part::Item(n - 1),
                (Part::Item(_), NavigateDirection_Parent) => Part::List,
                (Part::List | Part::Button | Part::Password, NavigateDirection_Parent) => {
                    Part::Window
                }
                _ => return none(),
            };
            self.other(part)
        }

        fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
            let (kind, number) = match self.part {
                Part::Window => return none(),
                Part::List => (1, 0),
                Part::Item(n) => (2, n),
                Part::Button => (3, 0),
                Part::Password => (4, 0),
            };
            // SAFETY: the array has room for the three numbers put into it, and
            // Windows frees it.
            unsafe {
                let array = SafeArrayCreateVector(VT_I4, 0, 3);
                for (index, value) in [UiaAppendRuntimeId as i32, kind, number].iter().enumerate() {
                    SafeArrayPutElement(array, &(index as i32), (value as *const i32).cast())?;
                }
                Ok(array)
            }
        }

        fn BoundingRectangle(&self) -> Result<UiaRect> {
            Ok(UiaRect {
                left: 10.0,
                top: 10.0,
                width: 50.0,
                height: 20.0,
            })
        }

        fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
            none()
        }

        fn SetFocus(&self) -> Result<()> {
            Ok(())
        }

        fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
            let (window, part) = (self.window, Part::Window);
            Ok(Provider { window, part }.into())
        }
    }

    impl IRawElementProviderFragmentRoot_Impl for Provider_Impl {
        fn ElementProviderFromPoint(&self, _: f64, _: f64) -> Result<IRawElementProviderFragment> {
            none()
        }

        fn GetFocus(&self) -> Result<IRawElementProviderFragment> {
            none()
        }
    }

    unsafe extern "system" fn on_window(
        window: HWND,
        message: u32,
        first: WPARAM,
        second: LPARAM,
    ) -> LRESULT {
        // SAFETY: passes on exactly what Windows gave us.
        unsafe {
            match message {
                WM_GETOBJECT if second.0 as i32 == UiaRootObjectId => {
                    let provider: IRawElementProviderSimple = Provider {
                        window: window.0 as usize,
                        part: Part::Window,
                    }
                    .into();
                    UiaReturnRawElementProvider(window, first, second, &provider)
                }
                WM_DESTROY => {
                    PostQuitMessage(0);
                    LRESULT(0)
                }
                _ => DefWindowProcW(window, message, first, second),
            }
        }
    }

    /// Shows the app until it is ended.
    pub fn run() {
        // SAFETY: plain window calls on the thread that runs their messages.
        // UseComThreading needs COM on this thread.
        unsafe {
            use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(on_window),
                lpszClassName: w!("ZipsayEndless"),
                ..Default::default()
            });
            let window = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("ZipsayEndless"),
                TITLE,
                WS_OVERLAPPEDWINDOW,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                300,
                200,
                None,
                None,
                None,
                None,
            )
            .expect("the window opens");
            let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
            let mut message = MSG::default();
            while GetMessageW(&mut message, None, 0, 0).0 > 0 {
                DispatchMessageW(&message);
            }
        }
    }
}

#[cfg(windows)]
mod trial {
    use std::collections::BTreeMap;
    use std::io::{BufRead, BufReader};
    use std::process::{Child, Command, ExitCode, Stdio};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread::{self, sleep};
    use std::time::{Duration, Instant};

    use windows::Win32::Foundation::{CloseHandle, FILETIME, HWND, LPARAM};
    use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
    };
    use windows::Win32::System::Threading::{
        GetCurrentProcessId, GetProcessTimes, OpenProcess, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
    };
    use windows::Win32::UI::Accessibility::{
        CUIAutomation, IUIAutomation, TreeScope_Subtree, UIA_DocumentControlTypeId,
        UIA_NamePropertyId,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, FindWindowW, GWL_EXSTYLE, GetForegroundWindow, GetWindowLongW,
        GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
        WS_EX_TOOLWINDOW,
    };
    use windows::core::{BOOL, PWSTR};
    use zipsay_driver::see::{CannotLook, Eyes, From, HEALTHY_WITHIN, Limits, View, is_healthy};

    use super::endless;

    /// The test app. It is ended when this is dropped, even when it is frozen.
    struct App(Child, HWND);

    impl App {
        fn start() -> Self {
            let this = std::env::current_exe().expect("this program has a path");
            let child = Command::new(this).arg("endless").spawn();
            let mut app = Self(child.expect("the test app starts"), HWND::default());
            let started = Instant::now();
            while started.elapsed() < Duration::from_secs(5) {
                // SAFETY: only looks for a window.
                if let Ok(window) = unsafe { FindWindowW(None, endless::TITLE) } {
                    sleep(Duration::from_millis(100));
                    app.1 = window;
                    return app;
                }
                sleep(Duration::from_millis(20));
            }
            panic!("the test app didn't show its window");
        }

        /// Asks for a sign of life ten times a second. Returns how often it failed.
        fn failures_in(&self, time: Duration) -> usize {
            let started = Instant::now();
            let mut failures = 0;
            while started.elapsed() < time {
                failures += usize::from(is_healthy(self.1).is_err());
                sleep(Duration::from_millis(100));
            }
            failures
        }
    }

    impl Drop for App {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    /// What we must never do. It asks for the whole window at once.
    fn read_all_at_once(window: usize) {
        thread::spawn(move || {
            // SAFETY: plain calls on objects that Windows gave us.
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                let automation: IUIAutomation =
                    CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
                let everything = automation.CreateCacheRequest()?;
                everything.AddProperty(UIA_NamePropertyId)?;
                everything.SetTreeScope(TreeScope_Subtree)?;
                automation
                    .ElementFromHandleBuildCache(HWND(window as *mut _), &everything)
                    .map(drop)
            }
        });
    }

    fn endless_list(eyes: &Eyes) -> bool {
        let app = App::start();
        let mut times = Vec::new();
        for _ in 0..30 {
            match eyes.look(app.1, From::Top, &Limits::default(), || false) {
                Ok(view) => {
                    let names = || view.elements.iter().map(|e| e.name.as_str());
                    let after_the_list = names().any(|name| name == "OK");
                    let items = names().filter(|name| name.starts_with("Colour ")).count();
                    let secrets = view.elements.iter().filter(|e| e.secret).count();
                    if !after_the_list || items != 50 || secrets != 1 || view.complete {
                        println!("read it wrongly: {items} items, {secrets} secrets, {view:?}");
                        return false;
                    }
                    times.push(view.took);
                }
                Err(error) => {
                    println!("couldn't read it: {error:?}");
                    return false;
                }
            }
        }
        times.sort();
        println!(
            "Endless list: read 30 times, middle {:.1?}, slowest {:.1?}",
            times[15], times[29]
        );
        let failures = app.failures_in(Duration::from_secs(5));
        println!("  afterwards it failed to answer {failures} times");

        let stopped = eyes
            .look(app.1, From::Top, &Limits::default(), || true)
            .err();
        println!("  told to stop: {stopped:?}");

        read_all_at_once(app.1.0 as usize);
        sleep(Duration::from_millis(500));
        let frozen = app.failures_in(Duration::from_secs(2));
        let refused = eyes
            .look(app.1, From::Top, &Limits::default(), || false)
            .err();
        println!("  read all at once instead: it failed to answer {frozen} times");
        println!("  looking at a frozen app: {refused:?}");
        failures == 0
            && stopped == Some(CannotLook::Stopped)
            && frozen > 0
            && refused == Some(CannotLook::NotAnswering)
    }

    fn program_of(window: HWND) -> String {
        let mut process = 0;
        let mut path = [0; 260];
        let mut length = path.len() as u32;
        // SAFETY: every pointer is valid, and the handle is closed.
        unsafe {
            GetWindowThreadProcessId(window, Some(&mut process));
            let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process) else {
                return "?".into();
            };
            let text = PWSTR(path.as_mut_ptr());
            let found = QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, text, &mut length);
            let _ = CloseHandle(handle);
            if found.is_err() {
                return "?".into();
            }
        }
        let path = String::from_utf16_lossy(&path[..length as usize]);
        path.rsplit('\\').next().unwrap_or("?").to_owned()
    }

    unsafe extern "system" fn collect(window: HWND, list: LPARAM) -> BOOL {
        // SAFETY: `list` is the Vec that `open_windows` passed in.
        unsafe {
            let list = &mut *(list.0 as *mut Vec<HWND>);
            let mut process = 0;
            GetWindowThreadProcessId(window, Some(&mut process));
            let small = GetWindowLongW(window, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0;
            if IsWindowVisible(window).as_bool()
                && !IsIconic(window).as_bool()
                && GetWindowTextLengthW(window) > 0
                && !small
                && !is_hidden_by_windows(window)
                && process != GetCurrentProcessId()
            {
                list.push(window);
            }
        }
        true.into()
    }

    /// Store apps in the background keep a window that looks visible but isn't.
    /// They are paused, so they can't answer.
    fn is_hidden_by_windows(window: HWND) -> bool {
        let mut hidden = 0_u32;
        // SAFETY: the pointer and the size belong to `hidden`.
        let asked =
            unsafe { DwmGetWindowAttribute(window, DWMWA_CLOAKED, (&raw mut hidden).cast(), 4) };
        asked.is_ok() && hidden != 0
    }

    fn all_windows() -> Vec<HWND> {
        let mut windows: Vec<HWND> = Vec::new();
        // SAFETY: the callback matches, and the list outlives the call.
        let _ = unsafe { EnumWindows(Some(collect), LPARAM(&raw mut windows as isize)) };
        windows
    }

    fn title_of(window: HWND) -> String {
        let mut title = [0; 512];
        // SAFETY: Windows writes no more than the array holds.
        let length = unsafe { GetWindowTextW(window, &mut title) };
        String::from_utf16_lossy(&title[..length as usize])
    }

    /// How much processor time the window's program has used so far.
    fn work_done(window: HWND) -> Duration {
        let mut process = 0;
        let mut times = [FILETIME::default(); 4];
        let [made, ended, system, own] = &mut times;
        // SAFETY: every pointer is valid, and the handle is closed.
        unsafe {
            GetWindowThreadProcessId(window, Some(&mut process));
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process)
                .expect("the program is running");
            let asked = GetProcessTimes(handle, made, ended, system, own);
            let _ = CloseHandle(handle);
            asked.expect("Windows knows the times");
        }
        // In steps of 100 ns.
        let steps = |t: &FILETIME| u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime);
        Duration::from_nanos((steps(&times[2]) + steps(&times[3])) * 100)
    }

    /// Reads the window from another process, and ends that process in the middle.
    fn end_in_the_middle(window: HWND) {
        let this = std::env::current_exe().expect("this program has a path");
        let mut child = Command::new(this)
            .args(["forever", &(window.0 as usize).to_string()])
            .stdout(Stdio::piped())
            .spawn()
            .expect("the reader starts");
        let mut line = String::new();
        let output = child.stdout.take().expect("it was asked for");
        let _ = BufReader::new(output).read_line(&mut line);
        sleep(Duration::from_millis(130));
        let _ = child.kill();
        let _ = child.wait();
    }

    fn read_forever(eyes: &Eyes, window: HWND) {
        println!("reading");
        loop {
            let _ = eyes.look(window, From::Top, &Limits::default(), || false);
        }
    }

    /// Reads one app many times and watches whether it stays well.
    fn one_window(eyes: &Eyes, part: &str) -> bool {
        let found = all_windows()
            .into_iter()
            .find(|w| title_of(*w).contains(part));
        let Some(window) = found else {
            println!("no window has that in its title");
            return false;
        };
        let address = window.0 as usize;
        let done = AtomicBool::new(false);
        let started = Instant::now();
        thread::scope(|scope| {
            let watching = scope.spawn(|| {
                let window = HWND(address as *mut _);
                let mut silences: Vec<(Duration, Duration)> = Vec::new();
                while !done.load(Ordering::Relaxed) {
                    let from = started.elapsed();
                    while is_healthy(window) == Err(CannotLook::NotAnswering) {}
                    let to = started.elapsed();
                    if to - from >= HEALTHY_WITHIN {
                        silences.push((from, to));
                    }
                    sleep(Duration::from_millis(50));
                }
                silences
            });
            let idle = Duration::from_secs(3);
            let before = work_done(window);
            sleep(idle);
            let before = work_done(window) - before;
            let mut refused = 0;
            // Some apps only fill in their content once somebody looks.
            let mut pages = None;
            // SAFETY: only asks which window is in front.
            let in_front = unsafe { GetForegroundWindow() } == window;
            let starts = if in_front {
                &[From::Top, From::Focus][..]
            } else {
                &[From::Top]
            };
            for from in starts {
                println!("at {:.1?} reading from {from:?}", started.elapsed());
                let mut times = Vec::new();
                let mut last = String::new();
                for _ in 0..30 {
                    match eyes.look(window, *from, &Limits::default(), || false) {
                        Ok(view) => {
                            times.push(view.took);
                            last = summary(&view);
                            let now = filled_pages(&view);
                            if pages != Some(now) {
                                pages = Some(now);
                                let (filled, all) = now;
                                let at = started.elapsed();
                                println!("  at {at:.1?} {filled} of {all} pages have content");
                            }
                        }
                        Err(error) => {
                            refused += 1;
                            println!("  at {:.1?} {error:?}", started.elapsed());
                        }
                    }
                }
                times.sort();
                let middle = times.get(times.len() / 2);
                let slowest = times.last();
                println!("  {last}, middle {middle:.0?}, slowest {slowest:.0?}");
            }
            println!("at {:.1?} ending readers in the middle", started.elapsed());
            for _ in 0..5 {
                end_in_the_middle(window);
            }
            println!("at {:.1?} leaving it alone", started.elapsed());
            sleep(Duration::from_secs(17));
            let after = work_done(window);
            sleep(idle);
            let after = work_done(window) - after;
            done.store(true, Ordering::Relaxed);
            let silences = watching.join().expect("the watcher doesn't panic");
            println!("no sign of life from and to: {silences:.1?}");
            println!("its work in {idle:?}: {before:.0?} before, {after:.0?} 17 s afterwards");
            refused == 0 && silences.is_empty() && after <= before + idle / 10
        })
    }

    fn open_windows(eyes: &Eyes) {
        let mut seen: BTreeMap<String, usize> = BTreeMap::new();
        for window in all_windows() {
            let program = program_of(window);
            let number = seen.entry(program.clone()).or_default();
            *number += 1;
            let mut starts = vec![From::Top];
            // SAFETY: only asks which window is in front.
            if unsafe { GetForegroundWindow() } == window {
                starts.push(From::Focus);
            }
            for from in starts {
                let mut times = Vec::new();
                let mut outcome = String::new();
                for _ in 0..5 {
                    match eyes.look(window, from, &Limits::default(), || false) {
                        Ok(view) => {
                            times.push(view.took);
                            outcome = summary(&view);
                        }
                        Err(error) => outcome = format!("{error:?}"),
                    }
                }
                println!("{program} {number}, from {from:?}: {outcome}, {times:.0?}");
            }
        }
    }

    /// How many documents have something in them, and how many there are.
    fn filled_pages(view: &View) -> (usize, usize) {
        let elements = view.elements.iter().enumerate();
        let pages = elements.filter(|(_, e)| e.kind == UIA_DocumentControlTypeId);
        let all: Vec<usize> = pages.map(|(place, _)| place).collect();
        let is_filled = |page: &&usize| view.elements.iter().any(|e| e.parent == Some(**page));
        (all.iter().filter(is_filled).count(), all.len())
    }

    fn summary(view: &View) -> String {
        let more = if view.complete { "" } else { ", cut off" };
        let focus = view.elements.iter().position(|e| e.focused);
        let focus = focus.map_or("not reached".into(), |place| format!("number {place}"));
        let count = view.elements.len();
        format!("{count} things{more}, the focus is {focus}")
    }

    pub fn run() -> ExitCode {
        let how = std::env::args().nth(1).unwrap_or_default();
        if how == "endless" {
            endless::run();
            return ExitCode::SUCCESS;
        }
        let eyes = Eyes::open().expect("Windows always has UI Automation");
        if how == "open" {
            open_windows(&eyes);
            return ExitCode::SUCCESS;
        }
        let more = std::env::args().nth(2).unwrap_or_default();
        if how == "forever" {
            let window: usize = more.parse().expect("a window handle");
            read_forever(&eyes, HWND(window as *mut _));
        }
        let passed = if how == "window" {
            one_window(&eyes, &more)
        } else {
            endless_list(&eyes)
        };
        println!("{}", if passed { "PASSED" } else { "FAILED" });
        if passed {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        }
    }
}
