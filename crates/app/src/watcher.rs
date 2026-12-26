//! Watches real input while Zipsay acts, to notice when a person takes over.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::Threading::{
    GetCurrentProcessId, GetCurrentThread, GetCurrentThreadId, SetThreadPriority,
    THREAD_PRIORITY_HIGHEST,
};
use windows::Win32::UI::Input::KeyboardAndMouse::VK_PACKET;
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetForegroundWindow, GetMessageW, GetPhysicalCursorPos,
    GetWindowThreadProcessId, HC_ACTION, KBDLLHOOKSTRUCT, LLKHF_INJECTED, LLKHF_UP, LLMHF_INJECTED,
    MSG, MSLLHOOKSTRUCT, PostThreadMessageW, SetWindowsHookExW, UnhookWindowsHookEx,
    WH_KEYBOARD_LL, WH_MOUSE_LL, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP,
    WM_MOUSEHWHEEL, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_QUIT, WM_RBUTTONDOWN, WM_RBUTTONUP,
    WM_XBUTTONDOWN, WM_XBUTTONUP, WindowFromPoint,
};
use zipsay_driver::batch::{self, Batch, Input};
use zipsay_guard::{
    Button, Detector, Event, Held, Key, Kind, Millis, Point, Settings, Source, State, Tag,
};

use crate::lock;
use crate::session::Why;
use crate::supervisor::StopKey;

/// Our own input normally shows up at once. If it takes longer than this, we
/// can no longer tell what the person is doing.
const SEEN_WITHIN: Duration = Duration::from_millis(100);

/// Windows refused to let us watch the input. Zipsay must not act then.
#[derive(Debug)]
pub struct CannotWatch;

struct Shared {
    detector: Mutex<Detector>,
    began: Instant,
    tag: Tag,
    stop_key: StopKey,
    told: AtomicBool,
    takeover: Sender<Why>,
}

impl Shared {
    fn now(&self) -> Millis {
        self.began.elapsed().as_millis() as Millis
    }

    /// Called for every key press and mouse movement on the computer, so it has
    /// to be quick.
    fn notice(&self, kind: Kind, injected: bool, extra_info: usize, on_our_window: bool) {
        let event = Event {
            at: self.now(),
            source: Source::from_hook(injected, extra_info, self.tag),
            kind,
            on_our_window,
        };
        let stop_key = match kind {
            Kind::KeyDown(Key(key)) => self.stop_key.is_completed_by(key),
            _ => false,
        };
        // Locked until we have said why. Otherwise `announce` could see the
        // takeover first and give the wrong reason.
        let mut detector = lock(&self.detector);
        let state = detector.observe(event);
        self.tell(state, stop_key);
    }

    fn tell(&self, state: State, stop_key: bool) {
        if let State::TakenOver(rule) = state
            && !self.told.swap(true, Ordering::SeqCst)
        {
            let why = if stop_key {
                Why::StopKey
            } else {
                Why::Person(rule)
            };
            let _ = self.takeover.send(why);
        }
    }
}

thread_local! {
    /// Windows calls the hooks on the thread that set them, and passes nothing
    /// of ours along.
    static HERE: RefCell<Option<Arc<Shared>>> = const { RefCell::new(None) };
}

/// Using our own windows, such as the Stop button, isn't taking over.
pub(crate) fn is_ours(window: HWND) -> bool {
    let mut process = 0;
    // SAFETY: `process` is valid for writing.
    unsafe {
        GetWindowThreadProcessId(window, Some(&mut process));
        process == GetCurrentProcessId()
    }
}

fn notice(kind: Kind, injected: bool, extra_info: usize, window: HWND) {
    HERE.with_borrow(|shared| {
        if let Some(shared) = shared {
            shared.notice(kind, injected, extra_info, is_ours(window));
        }
    });
}

unsafe extern "system" fn on_key(code: i32, message: WPARAM, data: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        // SAFETY: for this code, Windows passes a valid KBDLLHOOKSTRUCT.
        let info = unsafe { &*(data.0 as *const KBDLLHOOKSTRUCT) };
        let key = if info.vkCode == u32::from(VK_PACKET.0) {
            Key::letter(info.scanCode as u16)
        } else {
            Key(info.vkCode)
        };
        let kind = if info.flags.contains(LLKHF_UP) {
            Kind::KeyUp(key)
        } else {
            Kind::KeyDown(key)
        };
        // SAFETY: only asks which window is in front.
        let window = unsafe { GetForegroundWindow() };
        notice(
            kind,
            info.flags.contains(LLKHF_INJECTED),
            info.dwExtraInfo,
            window,
        );
    }
    // SAFETY: passes on exactly what Windows gave us.
    unsafe { CallNextHookEx(None, code, message, data) }
}

unsafe extern "system" fn on_mouse(code: i32, message: WPARAM, data: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        // SAFETY: for this code, Windows passes a valid MSLLHOOKSTRUCT.
        let info = unsafe { &*(data.0 as *const MSLLHOOKSTRUCT) };
        if let Some(kind) = mouse_kind(message.0 as u32, info) {
            let injected = info.flags & LLMHF_INJECTED != 0;
            // SAFETY: only asks which window is there.
            let window = unsafe { WindowFromPoint(info.pt) };
            notice(kind, injected, info.dwExtraInfo, window);
        }
    }
    // SAFETY: passes on exactly what Windows gave us.
    unsafe { CallNextHookEx(None, code, message, data) }
}

fn mouse_kind(message: u32, info: &MSLLHOOKSTRUCT) -> Option<Kind> {
    let high = (info.mouseData >> 16) as u16;
    let amount = i32::from(high as i16);
    Some(match message {
        WM_MOUSEMOVE => Kind::Move(Point {
            x: info.pt.x,
            y: info.pt.y,
        }),
        WM_LBUTTONDOWN => Kind::ButtonDown(Button::Left),
        WM_LBUTTONUP => Kind::ButtonUp(Button::Left),
        WM_RBUTTONDOWN => Kind::ButtonDown(Button::Right),
        WM_RBUTTONUP => Kind::ButtonUp(Button::Right),
        WM_MBUTTONDOWN => Kind::ButtonDown(Button::Middle),
        WM_MBUTTONUP => Kind::ButtonUp(Button::Middle),
        WM_XBUTTONDOWN => Kind::ButtonDown(Button::Other(high)),
        WM_XBUTTONUP => Kind::ButtonUp(Button::Other(high)),
        WM_MOUSEWHEEL => Kind::Wheel(amount),
        WM_MOUSEHWHEEL => Kind::SideWheel(amount),
        _ => return None,
    })
}

/// What an input will look like when it comes back to us.
fn announced(input: Input) -> Vec<Kind> {
    // Windows reports plain Shift, Ctrl and Alt as the left ones.
    let as_reported = |key| match key {
        0x10 => Key(0xA0),
        0x11 => Key(0xA2),
        0x12 => Key(0xA4),
        key => Key(u32::from(key)),
    };
    match input {
        Input::Letter(unit) => {
            let letter = Key::letter(unit);
            vec![Kind::KeyDown(letter), Kind::KeyUp(letter)]
        }
        Input::KeyDown(key) => vec![Kind::KeyDown(as_reported(key))],
        Input::KeyUp(key) => vec![Kind::KeyUp(as_reported(key))],
        Input::Click(button) => {
            let button = match button {
                batch::Button::Left => Button::Left,
                batch::Button::Right => Button::Right,
            };
            vec![Kind::ButtonDown(button), Kind::ButtonUp(button)]
        }
        Input::Wheel(amount) => vec![Kind::Wheel(amount)],
        Input::SideWheel(amount) => vec![Kind::SideWheel(amount)],
        // We don't know where the pointer will end up, because Windows may
        // speed it up, or whether it moves at all. The tag has to be enough.
        Input::MoveBy { .. } | Input::MoveTo { .. } => vec![],
    }
}

/// Whether the mouse would touch one of our own windows.
fn points_at_ours(batch: &Batch) -> bool {
    let mut pointer = POINT::default();
    // SAFETY: `pointer` is valid for writing.
    let _ = unsafe { GetPhysicalCursorPos(&mut pointer) };
    batch.inputs().iter().any(|input| match *input {
        Input::MoveTo { x, y } => {
            pointer = POINT { x, y };
            false
        }
        Input::Click(_) | Input::Wheel(_) | Input::SideWheel(_) => {
            // SAFETY: only asks which window is there.
            is_ours(unsafe { WindowFromPoint(pointer) })
        }
        _ => false,
    })
}

/// What must be seen before a batch counts as noticed.
pub(crate) struct Announced(usize);

/// Watches from the moment it starts until it is dropped.
pub(crate) struct Watcher {
    shared: Arc<Shared>,
    thread_id: u32,
    thread: Option<JoinHandle<()>>,
}

impl Watcher {
    /// `takeover` is told once, when a person takes over.
    pub fn start(
        tag: usize,
        stop_key: StopKey,
        starting: Vec<Held>,
        takeover: Sender<Why>,
    ) -> Result<Self, CannotWatch> {
        let mut pointer = POINT::default();
        // SAFETY: `pointer` is valid for writing.
        unsafe { GetPhysicalCursorPos(&mut pointer) }.map_err(|_| CannotWatch)?;
        let pointer = Point {
            x: pointer.x,
            y: pointer.y,
        };
        let shared = Arc::new(Shared {
            detector: Mutex::new(Detector::new(Settings::default(), pointer, starting)),
            began: Instant::now(),
            tag: Tag(tag),
            stop_key,
            told: AtomicBool::new(false),
            takeover,
        });
        let (ready_in, ready) = mpsc::channel();
        let here = Arc::clone(&shared);
        let thread = thread::spawn(move || {
            HERE.set(Some(here));
            watch(&ready_in);
            HERE.set(None);
        });
        Ok(Self {
            shared,
            thread_id: ready.recv().map_err(|_| CannotWatch)?,
            thread: Some(thread),
        })
    }

    /// Checks that nothing stands in the way, and announces what is coming.
    pub fn announce(&self, batch: &Batch) -> Result<Announced, State> {
        // SAFETY: only asks which window is in front.
        if is_ours(unsafe { GetForegroundWindow() }) || points_at_ours(batch) {
            // Zipsay must never type into or click on its own windows.
            return Err(State::Hold);
        }
        let now = self.shared.now();
        let mut detector = lock(&self.shared.detector);
        let state = detector.state(now);
        if state != State::Clear {
            drop(detector);
            self.shared.tell(state, false);
            return Err(state);
        }
        let coming = batch.inputs().iter().flat_map(|input| announced(*input));
        let mut wanted = detector.recognised();
        for kind in coming {
            detector.expect(now, kind);
            wanted += 1;
        }
        Ok(Announced(wanted))
    }

    /// Nothing was sent after all.
    pub fn cancel(&self) {
        lock(&self.shared.detector).forget_announcements();
    }

    /// Checks that our own input came past. If it didn't, a person's input
    /// wouldn't be noticed either: Windows quietly drops hooks that were too
    /// slow, and hides input meant for apps with administrator rights.
    pub fn saw(&self, announced: &Announced) -> bool {
        let asked = Instant::now();
        loop {
            if lock(&self.shared.detector).recognised() >= announced.0 {
                return true;
            }
            if asked.elapsed() > SEEN_WITHIN {
                return false;
            }
            thread::sleep(Duration::from_millis(1));
        }
    }

    fn quit(&self) {
        // SAFETY: sends no pointers. It fails harmlessly if the thread is gone.
        let _ = unsafe { PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0)) };
    }

    /// Makes it blind, as Windows does when it drops a hook.
    #[cfg(test)]
    pub fn go_blind(&mut self) {
        self.quit();
        let _ = self.thread.take().map(JoinHandle::join);
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        self.quit();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn watch(ready: &Sender<u32>) {
    // SAFETY: both callbacks match their hooks and live as long as the program.
    // The hooks are removed on the thread that set them.
    unsafe {
        // Every key press on the computer waits for this thread.
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
        let Ok(keys) = SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), None, 0) else {
            return;
        };
        if let Ok(mouse) = SetWindowsHookExW(WH_MOUSE_LL, Some(on_mouse), None, 0) {
            let _ = ready.send(GetCurrentThreadId());
            let mut message = MSG::default();
            // The hooks are called in here.
            while GetMessageW(&mut message, None, 0, 0).0 > 0 {}
            let _ = UnhookWindowsHookEx(mouse);
        }
        let _ = UnhookWindowsHookEx(keys);
    }
}
