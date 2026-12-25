//! The small window that says what Zipsay is doing, with a Stop button. It
//! never takes the focus from the app you're working in.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{FillRect, HDC, MONITOR_DEFAULTTONEAREST, MonitorFromWindow};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::System::SystemServices::{SS_CENTERIMAGE, SS_ENDELLIPSIS, SS_NOPREFIX};
use windows::Win32::UI::Accessibility::{LiveSetting_Property_GUID, NotifyWinEvent, Polite};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};
use zipsay_guard::reveal;

use super::control::{
    annotate, instance, line_height, register, round_corners, send, set_text, work_area,
};
use super::look::Look;
use crate::lock;

/// How a task ended. "Done" is only for results that were checked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Result {
    Done,
    Failed,
    NotSure,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum View {
    Hidden,
    /// What it is doing now, for example "Opening Downloads".
    Working(String),
    /// Why it is waiting, for example "You moved the mouse".
    Paused(String),
    Ended(Result, String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pressed {
    Stop,
    Continue,
}

/// Ready but hidden. It goes away when this is dropped.
pub struct Status {
    window: usize,
    view: Arc<Mutex<View>>,
    thread: Option<JoinHandle<()>>,
}

impl Status {
    /// `pressed` hears about the buttons. Returns `None` if Windows won't make
    /// the window.
    pub fn new(pressed: Sender<Pressed>) -> Option<Self> {
        let view = Arc::new(Mutex::new(View::Hidden));
        let shown = Arc::clone(&view);
        let (ready_in, ready) = mpsc::channel();
        let thread = thread::spawn(move || {
            let Some(state) = open(shown, pressed) else {
                return;
            };
            let _ = ready_in.send(state.window.0 as usize);
            let mut message = MSG::default();
            // SAFETY: `message` is valid for writing. The window belongs to this
            // thread, which ends with WM_QUIT.
            unsafe {
                while GetMessageW(&mut message, None, 0, 0).0 > 0 {
                    let _ = TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
            }
            STATE.set(None);
        });
        Some(Self {
            window: ready.recv().ok()?,
            view,
            thread: Some(thread),
        })
    }

    /// Never waits, so a slow screen can't slow the work down.
    pub fn set(&self, view: View) {
        *lock(&self.view) = view;
        // SAFETY: sends no pointers. It fails harmlessly if the window is gone.
        let _ = unsafe { PostMessageW(Some(self.window()), NEW_VIEW, WPARAM(0), LPARAM(0)) };
    }

    pub fn window(&self) -> HWND {
        HWND(self.window as *mut _)
    }
}

impl Drop for Status {
    fn drop(&mut self) {
        // SAFETY: as in `set`.
        let _ = unsafe { PostMessageW(Some(self.window()), WM_CLOSE, WPARAM(0), LPARAM(0)) };
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

const NEW_VIEW: u32 = WM_APP;
const HIDE_LATER: usize = 1;
/// A finished task stays readable for this long.
const READ_FOR: u32 = 8_000;
const STOP_ID: usize = 100;
const CONTINUE_ID: usize = 101;
const WIDTH: i32 = 440;
const MARGIN: i32 = 12;
const BUTTON_WIDTH: i32 = 88;
const BUTTON_HEIGHT: i32 = 30;

struct State {
    window: HWND,
    text: HWND,
    stop: HWND,
    go_on: HWND,
    look: RefCell<Look>,
    visible: Cell<bool>,
    view: Arc<Mutex<View>>,
    pressed: Sender<Pressed>,
}

thread_local! {
    static STATE: RefCell<Option<Rc<State>>> = const { RefCell::new(None) };
}

fn open(view: Arc<Mutex<View>>, pressed: Sender<Pressed>) -> Option<Rc<State>> {
    let class = w!("ZipsayStatus");
    register(class, on_window);
    // SAFETY: plain window calls on the thread that will run their messages.
    // All text outlives the calls.
    unsafe {
        // Only needed for screen readers, so a failure doesn't matter.
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let window = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class,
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
        let control = |class: PCWSTR, text: PCWSTR, style: WINDOW_STYLE, id: usize| {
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
                Some(HMENU(id as *mut _)),
                Some(instance()),
                None,
            )
            .ok()
        };
        let one_line = SS_ENDELLIPSIS.0 | SS_CENTERIMAGE.0 | SS_NOPREFIX.0;
        let state = Rc::new(State {
            window,
            text: control(w!("STATIC"), w!(""), WINDOW_STYLE(one_line), 0)?,
            stop: control(w!("BUTTON"), w!("Stop"), WINDOW_STYLE(0), STOP_ID)?,
            go_on: control(w!("BUTTON"), w!("Continue"), WINDOW_STYLE(0), CONTINUE_ID)?,
            look: RefCell::new(Look::new(GetDpiForWindow(window))),
            visible: Cell::new(false),
            view,
            pressed,
        });
        // Screen readers then read each new line without being asked.
        let _ = annotate(state.text, LiveSetting_Property_GUID, Polite.0);
        dress(&state);
        STATE.set(Some(Rc::clone(&state)));
        Some(state)
    }
}

fn dress(state: &State) {
    let look = state.look.borrow();
    look.dress_window(state.window);
    round_corners(state.window);
    for control in [state.text, state.stop, state.go_on] {
        look.dress_control(control);
        send(control, WM_SETFONT, look.font.0 as usize, 1);
    }
}

fn update(state: &State) {
    let view = lock(&state.view).clone();
    let (text, stop, go_on) = match &view {
        View::Hidden => {
            state.visible.set(false);
            // SAFETY: only hides a window of ours.
            let _ = unsafe { ShowWindow(state.window, SW_HIDE) };
            return;
        }
        View::Working(what) => (format!("{what}…"), true, false),
        View::Paused(why) => (format!("Paused. {why}."), true, true),
        View::Ended(Result::Done, what) => (format!("✓ Done: {what}"), false, false),
        View::Ended(Result::Failed, what) => (format!("✗ Failed: {what}"), false, false),
        View::Ended(Result::NotSure, what) => (format!("? Not sure: {what}"), false, false),
    };
    set_text(state.text, &reveal(&text));
    // SAFETY: plain window calls on the thread that owns the windows.
    unsafe {
        NotifyWinEvent(
            EVENT_OBJECT_LIVEREGIONCHANGED,
            state.text,
            OBJID_CLIENT.0,
            0,
        );
        let shown = |yes| if yes { SW_SHOWNA } else { SW_HIDE };
        let _ = ShowWindow(state.stop, shown(stop));
        let _ = ShowWindow(state.go_on, shown(go_on));
        // It stays where it is during a task, so that Stop never moves away
        // from the pointer.
        if !state.visible.replace(true) {
            go_to_screen(state, GetForegroundWindow());
        }
        place(state, stop, go_on);
        let _ = KillTimer(Some(state.window), HIDE_LATER);
        if matches!(view, View::Ended(..)) {
            SetTimer(Some(state.window), HIDE_LATER, READ_FOR, None);
        }
        let _ = ShowWindow(state.window, SW_SHOWNOACTIVATE);
    }
}

/// Goes to the bottom of the screen that shows `near`.
fn go_to_screen(state: &State, near: HWND) {
    // SAFETY: moves a window of ours on its own thread.
    unsafe {
        let area = work_area(MonitorFromWindow(near, MONITOR_DEFAULTTONEAREST));
        let above = Some(HWND_TOPMOST);
        let quietly = SWP_NOACTIVATE | SWP_NOSIZE;
        // Moving to another screen can change the scaling, so move first.
        let _ = SetWindowPos(state.window, above, area.left, area.top, 0, 0, quietly);
        let look = state.look.borrow();
        let wide = look.scale(WIDTH).min(area.right - area.left);
        let high = look.scale(BUTTON_HEIGHT + 2 * MARGIN);
        let x = area.left + (area.right - area.left - wide) / 2;
        let y = area.bottom - high - look.scale(MARGIN);
        // Moving can lead to a new look, so let go of this one.
        drop(look);
        let _ = SetWindowPos(state.window, above, x, y, wide, high, SWP_NOACTIVATE);
    }
}

/// Stop always has the same place, on the far right.
fn place(state: &State, stop: bool, go_on: bool) {
    let look = state.look.borrow();
    let (margin, button, tall) = (
        look.scale(MARGIN),
        look.scale(BUTTON_WIDTH),
        look.scale(BUTTON_HEIGHT),
    );
    let mut area = RECT::default();
    // SAFETY: `area` is valid for writing, and all windows are ours.
    unsafe {
        let _ = GetClientRect(state.window, &mut area);
        let mut right = area.right - margin;
        let y = (area.bottom - tall) / 2;
        for (control, shown) in [(state.stop, stop), (state.go_on, go_on)] {
            if shown {
                right -= button;
                let _ = MoveWindow(control, right, y, button, tall, true);
                right -= margin;
            }
        }
        let line = line_height(state.text, look.font).max(tall);
        let _ = MoveWindow(state.text, margin, y, right - margin, line, true);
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
        NEW_VIEW => update(&state),
        WM_COMMAND if first.0 == STOP_ID => {
            let _ = state.pressed.send(Pressed::Stop);
        }
        WM_COMMAND if first.0 == CONTINUE_ID => {
            let _ = state.pressed.send(Pressed::Continue);
        }
        WM_TIMER if first.0 == HIDE_LATER => {
            *lock(&state.view) = View::Hidden;
            update(&state);
        }
        // A click must not take the focus from the app being worked on.
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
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
        WM_DPICHANGED | WM_SETTINGCHANGE => {
            let dpi = if message == WM_DPICHANGED {
                (first.0 & 0xFFFF) as u32
            } else {
                state.look.borrow().dpi
            };
            let old = state.look.replace(Look::new(dpi));
            dress(&state);
            drop(old);
        }
        // SAFETY: ends this thread's message loop.
        WM_DESTROY => unsafe { PostQuitMessage(0) },
        _ => return usual(),
    }
    LRESULT(0)
}
