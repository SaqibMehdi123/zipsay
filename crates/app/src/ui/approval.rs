//! The window that asks before something risky happens.
//!
//! "Yes" is not a standard button. Any program can tell a standard button that
//! it was clicked, and so can assistive software, which programs can imitate.
//! Ours asks Windows where each press really came from. That is a second line of
//! defence. The first is that everything Zipsay does is paused while it asks.

use std::cell::{Cell, RefCell};
use std::io;
use std::rc::Rc;
use std::sync::Once;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, DRAW_TEXT_FORMAT, DT_CALCRECT, DT_CENTER, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER,
    DT_WORDBREAK, DrawFocusRect, DrawTextW, EndPaint, FillRect, HDC, HFONT, HGDIOBJ,
    InvalidateRect, MONITOR_DEFAULTTONEAREST, MonitorFromPoint, MonitorFromWindow, PAINTSTRUCT,
    SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
};
use windows::Win32::System::Diagnostics::Debug::MessageBeep;
use windows::Win32::System::SystemServices::{SS_NOPREFIX, SS_NOTIFY};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::{
    CAccPropServices, IAccPropServices, PROPID_ACC_ROLE, ROLE_SYSTEM_PUSHBUTTON,
};
use windows::Win32::UI::Controls::{
    BP_PUSHBUTTON, CloseThemeData, DrawThemeBackground, EM_GETFIRSTVISIBLELINE, EM_GETLINECOUNT,
    EM_GETRECT, EM_SETMARGINS, PBS_DISABLED, PBS_NORMAL, PBS_PRESSED,
};
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow, OpenThemeDataForDpi};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetFocus, ReleaseCapture, SetCapture, SetFocus, VK_SPACE,
};
use windows::Win32::UI::Input::{GetCurrentInputMessageSource, IMO_HARDWARE, INPUT_MESSAGE_SOURCE};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, w};
use zipsay_guard::{Approval, Millis, Refusal, Weight, reveal};

use super::control::{instance, line_height, send, set_text, text_of, with_font, work_area};
use super::look::Look;

/// What is being asked. Zipsay's own code writes all of it, never a model.
#[derive(Debug, Clone)]
pub struct Question {
    /// For example "Delete 3 files?"
    pub title: String,
    /// What it is about, as a name and a value.
    pub facts: Vec<Fact>,
    /// What "Yes" does, for example "Delete". It says exactly what will happen.
    pub yes: String,
    pub weight: Weight,
}

#[derive(Debug, Clone)]
pub struct Fact {
    pub name: String,
    pub value: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Yes,
    No,
    /// Nobody answered in time. Treat it as a no.
    Nobody,
}

/// A question on the screen. Dropping it takes the question away.
pub struct Asking {
    window: usize,
    answer: Receiver<Answer>,
}

impl Asking {
    /// Waits for the answer. If the window goes away in any other way, that is a no.
    pub fn wait(&self) -> Answer {
        self.answer.recv().unwrap_or(Answer::No)
    }

    pub fn wait_at_most(&self, time: Duration) -> Option<Answer> {
        match self.answer.recv_timeout(time) {
            Ok(answer) => Some(answer),
            Err(mpsc::RecvTimeoutError::Timeout) => None,
            Err(mpsc::RecvTimeoutError::Disconnected) => Some(Answer::No),
        }
    }

    /// The question's window.
    pub fn window(&self) -> HWND {
        HWND(self.window as *mut _)
    }
}

impl Drop for Asking {
    fn drop(&mut self) {
        // SAFETY: sends no pointers. It fails harmlessly if the window is gone.
        let _ = unsafe { PostMessageW(Some(self.window()), WM_CLOSE, WPARAM(0), LPARAM(0)) };
    }
}

/// Shows the question and returns straight away.
pub fn ask(question: Question) -> io::Result<Asking> {
    let (ready_in, ready) = mpsc::channel();
    let (answer_in, answer) = mpsc::channel();
    thread::spawn(move || {
        let window = match open(question) {
            Ok(window) => window,
            Err(error) => {
                let _ = ready_in.send(Err(error));
                return;
            }
        };
        let _ = ready_in.send(Ok(window.0 as usize));
        run(window, &answer_in);
    });
    let window = ready
        .recv()
        .map_err(|_| io::Error::other("the window's thread stopped"))??;
    Ok(Asking { window, answer })
}

const WINDOW_CLASS: PCWSTR = w!("ZipsayApproval");
const YES_CLASS: PCWSTR = w!("ZipsayYes");
/// Windows itself uses the low numbers, such as 2 for Escape.
const TITLE_ID: usize = 100;
const FACTS_ID: usize = 101;
const HINT_ID: usize = 102;
const NO_ID: usize = 103;
const YES_ID: usize = 104;
const TICK: usize = 1;
const TICK_EVERY: u32 = 50;

/// Sizes on a normal screen. Everything is scaled from here.
const WIDTH: i32 = 460;
const MARGIN: i32 = 20;
const GAP: i32 = 12;
const BUTTON_WIDTH: i32 = 112;
const BUTTON_HEIGHT: i32 = 32;
/// Longer text gets a scroll bar.
const MOST_LINES: i32 = 12;

struct State {
    began: Instant,
    approval: RefCell<Approval>,
    look: RefCell<Look>,
    window: Cell<HWND>,
    title: Cell<HWND>,
    facts: Cell<HWND>,
    hint: Cell<HWND>,
    no: Cell<HWND>,
    yes: Cell<HWND>,
    /// What the person has to see. Checked again when they say yes.
    text: Vec<u16>,
    title_text: Vec<u16>,
    yes_text: Vec<u16>,
    weight: Weight,
    refused: Cell<Option<Refusal>>,
    answer: Cell<Option<Answer>>,
}

thread_local! {
    /// Kept here and not in the window, where other programs could reach it.
    static STATE: RefCell<Option<Rc<State>>> = const { RefCell::new(None) };
}

fn state() -> Option<Rc<State>> {
    STATE.with_borrow(Clone::clone)
}

impl State {
    fn now(&self) -> Millis {
        self.began.elapsed().as_millis() as Millis
    }

    fn finish(&self, answer: Answer) {
        if self.answer.get().is_none() {
            self.answer.set(Some(answer));
            // SAFETY: called on the window's own thread.
            let _ = unsafe { DestroyWindow(self.window.get()) };
        }
    }

    /// Whether the last line can be seen.
    fn read_all(&self) -> bool {
        let facts = self.facts.get();
        let lines = send(facts, EM_GETLINECOUNT, 0, 0) as i32;
        let first = send(facts, EM_GETFIRSTVISIBLELINE, 0, 0) as i32;
        let mut inside = RECT::default();
        // SAFETY: `inside` is valid for writing.
        unsafe {
            SendMessageW(
                facts,
                EM_GETRECT,
                None,
                Some(LPARAM(&raw mut inside as isize)),
            )
        };
        let look = self.look.borrow();
        let line = line_height(facts, look.font).max(1);
        first + (inside.bottom - inside.top) / line >= lines
    }

    /// Other programs can change the text in our controls, so check that the
    /// question on the screen is still ours.
    fn still_says_the_same(&self) -> bool {
        text_of(self.facts.get()) == self.text
            && text_of(self.title.get()) == self.title_text
            && text_of(self.yes.get()) == self.yes_text
    }

    fn press(&self) {
        let (now, person, read_all) = (self.now(), is_a_person(), self.read_all());
        let result = self.approval.borrow_mut().press(now, person, read_all);
        self.show_result(result.err());
    }

    fn let_go(&self) {
        let (now, person) = (self.now(), is_a_person());
        let result = self.approval.borrow_mut().release(now, person);
        match result {
            Ok(true) if self.still_says_the_same() => self.finish(Answer::Yes),
            Ok(true) => self.finish(Answer::No),
            Ok(false) => self.show_result(self.refused.get()),
            Err(refusal) => self.show_result(Some(refusal)),
        }
    }

    fn show_result(&self, refusal: Option<Refusal>) {
        self.refused.set(refusal);
        self.refresh();
    }

    fn refresh(&self) {
        let ready = self.approval.borrow().ready(self.now(), self.read_all());
        let hint = match (self.refused.get(), ready, self.weight) {
            (Some(Refusal::NotAPerson), ..) => {
                "That press came from a program, so it didn't count."
            }
            (_, Err(Refusal::Unread), _) => "Scroll to the end first.",
            (_, _, Weight::Serious) => "This can't be undone. Hold the button down to confirm.",
            _ => "",
        };
        let hint_text: Vec<u16> = hint.encode_utf16().collect();
        if text_of(self.hint.get()) != hint_text {
            set_text(self.hint.get(), hint);
        }
        // SAFETY: only asks for the button to be drawn again.
        let _ = unsafe { InvalidateRect(Some(self.yes.get()), None, false) };
    }

    fn tick(&self) {
        if self.approval.borrow().has_run_out(self.now()) {
            self.finish(Answer::Nobody);
        } else {
            self.refresh();
        }
    }
}

/// Whether the message being handled came from a real device. Windows also says
/// so for assistive tools that it trusts, such as its on-screen keyboard.
fn is_a_person() -> bool {
    let mut source = INPUT_MESSAGE_SOURCE::default();
    // SAFETY: `source` is valid for writing.
    let known = unsafe { GetCurrentInputMessageSource(&mut source) };
    known.is_ok() && source.originId == IMO_HARDWARE
}

fn text_height(window: HWND, font: HFONT, width: i32) -> i32 {
    let mut text = text_of(window);
    with_font(window, font, |canvas| {
        let mut area = RECT {
            right: width,
            ..Default::default()
        };
        // SAFETY: with DT_CALCRECT nothing is drawn, and the text isn't changed.
        unsafe {
            DrawTextW(
                canvas,
                &mut text,
                &mut area,
                DT_CALCRECT | DT_WORDBREAK | DT_NOPREFIX,
            )
        };
        area.bottom
    })
}

fn register_classes() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        // SAFETY: both functions match what a window class needs, and live as
        // long as the program. If this fails, making the window fails too.
        unsafe {
            let cursor = LoadCursorW(None, IDC_ARROW).unwrap_or_default();
            for (name, handler) in [
                (
                    WINDOW_CLASS,
                    on_window as unsafe extern "system" fn(_, _, _, _) -> _,
                ),
                (YES_CLASS, on_yes),
            ] {
                RegisterClassExW(&WNDCLASSEXW {
                    cbSize: size_of::<WNDCLASSEXW>() as u32,
                    lpfnWndProc: Some(handler),
                    hInstance: instance(),
                    hCursor: cursor,
                    lpszClassName: name,
                    ..Default::default()
                });
            }
        }
    });
}

fn open(question: Question) -> io::Result<HWND> {
    register_classes();
    let title = reveal(&question.title);
    let yes = reveal(&question.yes);
    let facts: Vec<String> = question
        .facts
        .iter()
        .map(|fact| format!("{}: {}", reveal(&fact.name), reveal(&fact.value)))
        .collect();
    let facts = facts.join("\r\n");

    // SAFETY: plain window calls on the thread that will run their messages.
    // All text outlives the calls.
    unsafe {
        let window = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_CONTROLPARENT,
            WINDOW_CLASS,
            w!("Zipsay is asking"),
            WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            0,
            0,
            None,
            None,
            Some(instance()),
            None,
        )?;
        // Go to the screen the person is using first, because its scaling decides
        // every other size.
        let mut pointer = POINT::default();
        let _ = GetCursorPos(&mut pointer);
        let area = work_area(MonitorFromPoint(pointer, MONITOR_DEFAULTTONEAREST));
        let quietly = SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOZORDER;
        SetWindowPos(window, None, area.left, area.top, 0, 0, quietly)?;

        let control = |class: PCWSTR, text: &str, style: WINDOW_STYLE, id: usize| {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                class,
                &HSTRING::from(text),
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
        };
        let label = WINDOW_STYLE(SS_NOPREFIX.0 | SS_NOTIFY.0);
        let reading = WS_TABSTOP
            | WS_VSCROLL
            | WINDOW_STYLE((ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL) as u32);
        let state = Rc::new(State {
            began: Instant::now(),
            approval: RefCell::new(Approval::new(question.weight, 0)),
            look: RefCell::new(Look::new(GetDpiForWindow(window))),
            window: Cell::new(window),
            title: Cell::new(control(w!("STATIC"), &title, label, TITLE_ID)?),
            facts: Cell::new(control(w!("EDIT"), &facts, reading, FACTS_ID)?),
            hint: Cell::new(control(w!("STATIC"), "", label, HINT_ID)?),
            no: Cell::new(control(w!("BUTTON"), "No", WS_TABSTOP, NO_ID)?),
            yes: Cell::new(control(YES_CLASS, &yes, WS_TABSTOP, YES_ID)?),
            text: facts.encode_utf16().collect(),
            title_text: title.encode_utf16().collect(),
            yes_text: yes.encode_utf16().collect(),
            weight: question.weight,
            refused: Cell::new(None),
            answer: Cell::new(None),
        });
        STATE.set(Some(Rc::clone(&state)));
        // Without this, screen readers wouldn't call it a button.
        let _ = announce_as_button(state.yes.get());
        dress(&state);
        place(&state, None);
        state.refresh();
        SetTimer(Some(window), TICK, TICK_EVERY, None);

        // It doesn't take the focus, so nothing being typed elsewhere can land
        // in it. The sound and the flashing taskbar button point to it.
        let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
        let _ = MessageBeep(MB_ICONQUESTION);
        let _ = FlashWindowEx(&FLASHWINFO {
            cbSize: size_of::<FLASHWINFO>() as u32,
            hwnd: window,
            dwFlags: FLASHW_ALL | FLASHW_TIMERNOFG,
            uCount: 3,
            dwTimeout: 0,
        });
        Ok(window)
    }
}

fn announce_as_button(window: HWND) -> windows::core::Result<()> {
    // SAFETY: plain calls on this thread, which then keeps running messages.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let services: IAccPropServices =
            CoCreateInstance(&CAccPropServices, None, CLSCTX_INPROC_SERVER)?;
        let role = VARIANT::from(ROLE_SYSTEM_PUSHBUTTON as i32);
        let part = (OBJID_CLIENT.0 as u32, CHILDID_SELF);
        services.SetHwndProp(window, part.0, part.1, PROPID_ACC_ROLE, &role)
    }
}

fn dress(state: &State) {
    let look = state.look.borrow();
    look.dress_window(state.window.get());
    for control in [&state.facts, &state.hint, &state.no, &state.yes] {
        look.dress_control(control.get());
        send(control.get(), WM_SETFONT, look.font.0 as usize, 1);
    }
    send(state.title.get(), WM_SETFONT, look.heading.0 as usize, 1);
    // Lines the text up with the rest.
    let sides = (EC_LEFTMARGIN | EC_RIGHTMARGIN) as usize;
    send(state.facts.get(), EM_SETMARGINS, sides, 0);
}

/// Gives every control its place, and the window its size. Without `corner`, the
/// window goes to the middle of its screen.
fn place(state: &State, corner: Option<POINT>) {
    let look = state.look.borrow();
    let (margin, gap) = (look.scale(MARGIN), look.scale(GAP));
    let width = look.scale(WIDTH);
    let inner = width - 2 * margin;
    let move_to = |control: HWND, x: i32, y: i32, width: i32, height: i32| {
        // SAFETY: moves a control of ours on its own thread.
        let _ = unsafe { MoveWindow(control, x, y, width, height, true) };
    };

    let mut y = margin;
    let title = state.title.get();
    let height = text_height(title, look.heading, inner);
    move_to(title, margin, y, inner, height);
    y += height + gap;

    // The number of lines depends on the width, so set that first.
    let facts = state.facts.get();
    let line = line_height(facts, look.font);
    move_to(facts, margin, y, inner, line * MOST_LINES);
    let lines = send(facts, EM_GETLINECOUNT, 0, 0) as i32;
    // SAFETY: shows or hides our own scroll bar.
    let _ =
        unsafe { windows::Win32::UI::Controls::ShowScrollBar(facts, SB_VERT, lines > MOST_LINES) };
    let height = line * lines.clamp(1, MOST_LINES) + look.scale(2);
    move_to(facts, margin, y, inner, height);
    y += height + gap;

    let hint = state.hint.get();
    move_to(hint, margin, y, inner, line);
    y += line + gap;

    let yes = state.yes.get();
    let label = with_font(yes, look.font, |canvas| {
        let mut area = RECT::default();
        // SAFETY: with DT_CALCRECT nothing is drawn, and the text isn't changed.
        unsafe {
            DrawTextW(
                canvas,
                &mut text_of(yes),
                &mut area,
                DT_CALCRECT | DT_NOPREFIX,
            )
        };
        area.right + 2 * look.scale(GAP)
    });
    let (button, tall) = (look.scale(BUTTON_WIDTH), look.scale(BUTTON_HEIGHT));
    let yes_width = label.clamp(button, inner - button - gap);
    let right = margin + inner;
    move_to(yes, right - yes_width, y, yes_width, tall);
    move_to(
        state.no.get(),
        right - yes_width - gap - button,
        y,
        button,
        tall,
    );
    y += tall + margin;

    let mut frame = RECT {
        right: width,
        bottom: y,
        ..Default::default()
    };
    let window = state.window.get();
    let style = WS_POPUP | WS_CAPTION | WS_SYSMENU;
    // SAFETY: every pointer is valid for the length of its call.
    unsafe {
        let _ = AdjustWindowRectExForDpi(&mut frame, style, false, WS_EX_TOPMOST, look.dpi);
        let (wide, high) = (frame.right - frame.left, frame.bottom - frame.top);
        let corner = corner.unwrap_or_else(|| {
            let area = work_area(MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST));
            POINT {
                x: area.left + (area.right - area.left - wide) / 2,
                y: area.top + (area.bottom - area.top - high) / 2,
            }
        });
        // Moving can lead to a new look, so let go of this one.
        drop(look);
        let _ = SetWindowPos(
            window,
            Some(HWND_TOPMOST),
            corner.x,
            corner.y,
            wide,
            high,
            SWP_NOACTIVATE,
        );
    }
}

fn run(window: HWND, answer: &Sender<Answer>) {
    let mut message = MSG::default();
    // SAFETY: `message` is valid for writing. The loop ends with WM_QUIT.
    unsafe {
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            if !IsDialogMessageW(window, &message).as_bool() {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    }
    let state = STATE.take();
    let _ = answer.send(state.and_then(|s| s.answer.get()).unwrap_or(Answer::No));
}

unsafe extern "system" fn on_window(
    window: HWND,
    message: u32,
    first: WPARAM,
    second: LPARAM,
) -> LRESULT {
    // SAFETY: passes on exactly what Windows gave us.
    let usual = || unsafe { DefWindowProcW(window, message, first, second) };
    let Some(state) = state() else { return usual() };
    match message {
        // Anyone may say no: Escape, the close button, or another program.
        WM_CLOSE => state.finish(Answer::No),
        // The upper half says what happened. Zero is a click.
        WM_COMMAND if first.0 == NO_ID || first.0 == IDCANCEL.0 as usize => {
            state.finish(Answer::No);
        }
        WM_TIMER => state.tick(),
        WM_ACTIVATE if first.0 & 0xFFFF != 0 => {
            // Start with the text, so that screen readers read it and no key
            // press does anything yet.
            // SAFETY: gives the focus to a control of ours on its own thread.
            let _ = unsafe { SetFocus(Some(state.facts.get())) };
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORBTN => {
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
            // SAFETY: for this message, Windows passes a valid RECT.
            let better = unsafe { *(second.0 as *const RECT) };
            let old = state.look.replace(Look::new((first.0 & 0xFFFF) as u32));
            dress(&state);
            drop(old);
            place(
                &state,
                Some(POINT {
                    x: better.left,
                    y: better.top,
                }),
            );
        }
        // SAFETY: ends this thread's message loop.
        WM_DESTROY => unsafe { PostQuitMessage(0) },
        _ => {
            if (WM_MOUSEFIRST..=WM_MOUSELAST).contains(&message) && is_a_person() {
                let now = state.now();
                state.approval.borrow_mut().person_is_here(now);
            }
            return usual();
        }
    }
    LRESULT(0)
}

unsafe extern "system" fn on_yes(
    window: HWND,
    message: u32,
    first: WPARAM,
    second: LPARAM,
) -> LRESULT {
    // SAFETY: passes on exactly what Windows gave us.
    let usual = || unsafe { DefWindowProcW(window, message, first, second) };
    let Some(state) = state() else { return usual() };
    let is_space = first.0 == usize::from(VK_SPACE.0);
    match message {
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            // SAFETY: both act on a control of ours on its own thread.
            unsafe {
                let _ = SetFocus(Some(window));
                SetCapture(window);
            }
            state.press();
        }
        WM_LBUTTONUP => {
            let mut area = RECT::default();
            // SAFETY: `area` is valid for writing. This thread may hold the capture.
            unsafe {
                let _ = GetClientRect(window, &mut area);
                let _ = ReleaseCapture();
            }
            let (x, y) = (
                i32::from(second.0 as i16),
                i32::from((second.0 >> 16) as i16),
            );
            let inside = (0..area.right).contains(&x) && (0..area.bottom).contains(&y);
            if !inside {
                state.approval.borrow_mut().cancel();
            }
            state.let_go();
        }
        // Bit 30 means the key was already down, so this isn't a new press.
        WM_KEYDOWN if is_space && second.0 & (1 << 30) == 0 => state.press(),
        WM_KEYUP if is_space => state.let_go(),
        WM_KILLFOCUS => {
            state.approval.borrow_mut().cancel();
            state.refresh();
        }
        WM_SETFOCUS => state.refresh(),
        WM_PAINT => paint_yes(window, &state),
        WM_ERASEBKGND => return LRESULT(1),
        _ => return usual(),
    }
    LRESULT(0)
}

fn paint_yes(window: HWND, state: &State) {
    let look = state.look.borrow();
    let approval = state.approval.borrow();
    let now = state.now();
    let ready = approval.ready(now, state.read_all()).is_ok();
    let progress = approval.progress(now);
    let mut text = text_of(window);
    // SAFETY: draws only between BeginPaint and EndPaint, and puts back what it
    // changes on the canvas.
    unsafe {
        let mut paint = PAINTSTRUCT::default();
        let canvas = BeginPaint(window, &mut paint);
        let mut area = RECT::default();
        let _ = GetClientRect(window, &mut area);
        FillRect(canvas, &area, look.back);
        let theme = OpenThemeDataForDpi(Some(window), w!("BUTTON"), look.dpi);
        let draw = |looks: i32, clip: Option<*const RECT>| {
            let _ = DrawThemeBackground(theme, canvas, BP_PUSHBUTTON.0, looks, &area, clip);
        };
        draw(if ready { PBS_NORMAL.0 } else { PBS_DISABLED.0 }, None);
        if progress > 0.0 {
            // Fills up from the left while the button is held down.
            let filled = RECT {
                right: (area.right as f32 * progress) as i32,
                ..area
            };
            draw(PBS_PRESSED.0, Some(&filled));
        }
        let _ = CloseThemeData(theme);

        let old_font = SelectObject(canvas, HGDIOBJ(look.font.0));
        let old_mode = SetBkMode(canvas, TRANSPARENT);
        let grey = windows::Win32::Foundation::COLORREF(0x0080_8080);
        let old_color = SetTextColor(canvas, if ready { look.text_color } else { grey });
        let middle: DRAW_TEXT_FORMAT = DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX;
        let mut inside = area;
        DrawTextW(canvas, &mut text, &mut inside, middle);
        SetTextColor(canvas, old_color);
        if GetFocus() == window {
            let edge = look.scale(3);
            let ring = RECT {
                left: edge,
                top: edge,
                right: area.right - edge,
                bottom: area.bottom - edge,
            };
            let _ = DrawFocusRect(canvas, &ring);
        }
        SetBkMode(
            canvas,
            windows::Win32::Graphics::Gdi::BACKGROUND_MODE(old_mode as u32),
        );
        SelectObject(canvas, old_font);
        let _ = EndPaint(window, &paint);
    }
}
