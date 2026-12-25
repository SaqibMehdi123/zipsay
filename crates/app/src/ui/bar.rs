//! The bar where you type what you want. It appears on a key combination, takes
//! the focus, and gives it back when it's done.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Once;
use std::sync::mpsc::{self, Sender};
use std::thread::{self, JoinHandle};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    FillRect, HDC, MONITOR_DEFAULTTONEAREST, MonitorFromWindow, UpdateWindow,
};
use windows::Win32::UI::Controls::{EM_SETCUEBANNER, EM_SETSEL};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    HOT_KEY_MODIFIERS, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, RegisterHotKey, SetFocus,
    UnregisterHotKey, VK_ESCAPE, VK_RETURN, VK_SPACE,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

use super::control::{instance, line_height, send, set_text, text_of, work_area};
use super::look::Look;

const CLASS: PCWSTR = w!("ZipsayBar");
const HOTKEY_ID: i32 = 1;
const WIDTH: i32 = 600;
const MARGIN: i32 = 16;
const GAP: i32 = 8;

/// Another app already uses this key combination.
#[derive(Debug)]
pub struct KeyInUse;

/// The key combination that opens the bar.
#[derive(Clone, Copy)]
pub struct OpenKey {
    modifiers: HOT_KEY_MODIFIERS,
    key: u16,
}

impl Default for OpenKey {
    /// Ctrl + Shift + Space.
    fn default() -> Self {
        Self {
            modifiers: MOD_CONTROL | MOD_SHIFT,
            key: VK_SPACE.0,
        }
    }
}

/// The bar, ready but hidden. It goes away when this is dropped.
pub struct Bar {
    window: usize,
    thread: Option<JoinHandle<()>>,
}

impl Bar {
    /// `typed` receives everything the person asks for.
    pub fn start(key: OpenKey, typed: Sender<String>) -> Result<Self, KeyInUse> {
        let (ready_in, ready) = mpsc::channel();
        let thread = thread::spawn(move || {
            let Some(state) = open(typed) else { return };
            let modifiers = key.modifiers | MOD_NOREPEAT;
            let window = state.window;
            // SAFETY: the window belongs to this thread, which runs its messages.
            let taken =
                unsafe { RegisterHotKey(Some(window), HOTKEY_ID, modifiers, u32::from(key.key)) };
            if taken.is_ok() {
                let _ = ready_in.send(window.0 as usize);
                run(&state);
            }
            // SAFETY: both belong to this thread. Unused ones fail harmlessly.
            unsafe {
                let _ = UnregisterHotKey(Some(window), HOTKEY_ID);
                let _ = DestroyWindow(window);
            }
            STATE.set(None);
        });
        Ok(Self {
            window: ready.recv().map_err(|_| KeyInUse)?,
            thread: Some(thread),
        })
    }

    pub fn window(&self) -> HWND {
        HWND(self.window as *mut _)
    }
}

impl Drop for Bar {
    fn drop(&mut self) {
        // SAFETY: sends no pointers. It fails harmlessly if the window is gone.
        let _ = unsafe { PostMessageW(Some(self.window()), WM_CLOSE, WPARAM(0), LPARAM(0)) };
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

struct State {
    window: HWND,
    text: HWND,
    hint: HWND,
    look: RefCell<Look>,
    /// Where the person was before the bar opened.
    before: Cell<HWND>,
    typed: Sender<String>,
}

thread_local! {
    static STATE: RefCell<Option<Rc<State>>> = const { RefCell::new(None) };
}

fn open(typed: Sender<String>) -> Option<Rc<State>> {
    static ONCE: Once = Once::new();
    // SAFETY: plain window calls on the thread that will run their messages.
    // All text outlives the calls.
    unsafe {
        ONCE.call_once(|| {
            RegisterClassExW(&WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(on_window),
                hInstance: instance(),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                lpszClassName: CLASS,
                ..Default::default()
            });
        });
        let window = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_CONTROLPARENT,
            CLASS,
            w!("Zipsay"),
            WS_POPUP | WS_BORDER | WS_CLIPCHILDREN,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance()),
            None,
        )
        .ok()?;
        let control = |class: PCWSTR, text: PCWSTR, style: WINDOW_STYLE| {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                class,
                text,
                WS_CHILD | WS_VISIBLE | style,
                0,
                0,
                0,
                0,
                Some(window),
                None,
                Some(instance()),
                None,
            )
        };
        // The label comes first, so that screen readers use it as the name of
        // the text box.
        let hint = control(
            w!("STATIC"),
            w!("What should I do? Enter starts, Esc closes."),
            WINDOW_STYLE(0),
        );
        let scrolls = WINDOW_STYLE(ES_AUTOHSCROLL as u32);
        let text = control(w!("EDIT"), w!(""), WS_TABSTOP | scrolls);
        let state = Rc::new(State {
            window,
            text: text.ok()?,
            hint: hint.ok()?,
            look: RefCell::new(Look::new(GetDpiForWindow(window))),
            before: Cell::new(HWND::default()),
            typed,
        });
        let example = w!("Open my downloads folder");
        send(state.text, EM_SETCUEBANNER, 1, example.0 as isize);
        dress(&state);
        STATE.set(Some(Rc::clone(&state)));
        Some(state)
    }
}

fn dress(state: &State) {
    let look = state.look.borrow();
    look.dress_window(state.window);
    let corner = DWMWCP_ROUND;
    // SAFETY: passes the value and its size, as this setting requires. Windows 10
    // doesn't know it and keeps square corners.
    let _ = unsafe {
        DwmSetWindowAttribute(
            state.window,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&raw const corner).cast(),
            size_of_val(&corner) as u32,
        )
    };
    look.dress_control(state.text);
    send(state.text, WM_SETFONT, look.heading.0 as usize, 1);
    send(state.hint, WM_SETFONT, look.font.0 as usize, 1);
}

/// Puts the bar in the upper part of the screen the person is using.
fn place(state: &State, near: HWND) {
    // SAFETY: moves windows of ours on their own thread.
    unsafe {
        let area = work_area(MonitorFromWindow(near, MONITOR_DEFAULTTONEAREST));
        let above = Some(HWND_TOPMOST);
        // Moving to another screen can change the scaling, so move first.
        let quietly = SWP_NOACTIVATE | SWP_NOSIZE;
        let _ = SetWindowPos(state.window, above, area.left, area.top, 0, 0, quietly);

        let look = state.look.borrow();
        let (margin, gap) = (look.scale(MARGIN), look.scale(GAP));
        let width = look.scale(WIDTH).min(area.right - area.left);
        let inner = width - 2 * margin;
        let small = line_height(state.hint, look.font);
        let large = line_height(state.text, look.heading);
        let _ = MoveWindow(state.text, margin, margin, inner, large, true);
        let _ = MoveWindow(state.hint, margin, margin + large + gap, inner, small, true);
        let height = 2 * margin + large + gap + small;
        let x = area.left + (area.right - area.left - width) / 2;
        let y = area.top + (area.bottom - area.top) / 4;
        // Moving can lead to a new look, so let go of this one.
        drop(look);
        let _ = SetWindowPos(state.window, above, x, y, width, height, SWP_NOACTIVATE);
    }
}

fn show(state: &State) {
    // SAFETY: plain window calls on the thread that owns the windows. Pressing
    // the key combination gave us the right to come to the front.
    unsafe {
        let front = GetForegroundWindow();
        if front == state.window {
            return hide(state, true);
        }
        state.before.set(front);
        place(state, front);
        let _ = ShowWindow(state.window, SW_SHOW);
        let _ = SetForegroundWindow(state.window);
        let _ = SetFocus(Some(state.text));
        send(state.text, EM_SETSEL, 0, -1);
        let _ = UpdateWindow(state.window);
    }
}

fn hide(state: &State, give_back_focus: bool) {
    // SAFETY: as in `show`. The other window may be gone, which only fails.
    unsafe {
        let before = state.before.replace(HWND::default());
        if give_back_focus && IsWindow(Some(before)).as_bool() {
            let _ = SetForegroundWindow(before);
        }
        let _ = ShowWindow(state.window, SW_HIDE);
    }
}

fn submit(state: &State) {
    let typed = String::from_utf16_lossy(&text_of(state.text));
    let typed = typed.trim();
    if !typed.is_empty() {
        set_text(state.text, "");
        // The focus goes back first, because the task may be about that window.
        hide(state, true);
        let _ = state.typed.send(typed.to_owned());
    }
}

fn run(state: &State) {
    let mut message = MSG::default();
    // SAFETY: `message` is valid for writing. The loop ends with WM_QUIT.
    unsafe {
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            if message.message == WM_KEYDOWN {
                // While an input method is choosing characters, Enter and Escape
                // arrive as another key, so they still belong to it.
                if message.wParam.0 == usize::from(VK_RETURN.0) {
                    submit(state);
                    continue;
                }
                if message.wParam.0 == usize::from(VK_ESCAPE.0) {
                    hide(state, true);
                    continue;
                }
            }
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}

unsafe extern "system" fn on_window(
    window: HWND,
    message: u32,
    first: WPARAM,
    second: LPARAM,
) -> LRESULT {
    // SAFETY: passes on exactly what Windows gave us.
    let usual = || unsafe { DefWindowProcW(window, message, first, second) };
    let Some(state) = STATE.with_borrow(Clone::clone) else {
        return usual();
    };
    match message {
        WM_HOTKEY => show(&state),
        // The person went elsewhere, so leave them there.
        WM_ACTIVATE if first.0 & 0xFFFF == 0 => hide(&state, false),
        WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT => {
            let brush = state.look.borrow().color(HDC(first.0 as *mut _));
            return LRESULT(brush.0 as isize);
        }
        WM_ERASEBKGND => {
            let mut area = RECT::default();
            // SAFETY: Windows passed the canvas for exactly this.
            unsafe {
                let _ = GetClientRect(window, &mut area);
                FillRect(HDC(first.0 as *mut _), &area, state.look.borrow().back);
            }
            return LRESULT(1);
        }
        WM_DPICHANGED => {
            let old = state.look.replace(Look::new((first.0 & 0xFFFF) as u32));
            dress(&state);
            drop(old);
        }
        // Dark mode or high contrast was switched.
        WM_SETTINGCHANGE => {
            let dpi = state.look.borrow().dpi;
            let old = state.look.replace(Look::new(dpi));
            dress(&state);
            drop(old);
        }
        // SAFETY: ends this thread's message loop.
        WM_CLOSE => unsafe { PostQuitMessage(0) },
        _ => return usual(),
    }
    LRESULT(0)
}
