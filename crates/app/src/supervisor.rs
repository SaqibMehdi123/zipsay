//! Holds the stop key and the driver's permission.
//!
//! Both live in one loop on one thread that does nothing else. If that thread
//! ever hangs, the driver's permission runs out a quarter of a second later.

use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Threading::{GetCurrentThreadId, INFINITE};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, HOT_KEY_MODIFIERS, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, RegisterHotKey,
    UnregisterHotKey, VK_CONTROL, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    MSG, MsgWaitForMultipleObjects, PM_REMOVE, PeekMessageW, PostThreadMessageW, QS_ALLINPUT,
    WM_APP, WM_HOTKEY, WM_QUIT,
};
use zipsay_driver::protocol::RENEW_EVERY;

use crate::lock;
use crate::session::{Ended, Session, Why};

const HOTKEY_ID: i32 = 1;
const NEW_SESSION: u32 = WM_APP;

/// The key that stops everything, together with Ctrl and Shift.
#[derive(Clone, Copy)]
pub struct StopKey(u16);

impl Default for StopKey {
    /// Backspace.
    fn default() -> Self {
        Self(0x08)
    }
}

impl StopKey {
    const MODIFIERS: HOT_KEY_MODIFIERS = HOT_KEY_MODIFIERS(MOD_CONTROL.0 | MOD_SHIFT.0);

    /// Another key, by its Windows virtual key code. Ctrl and Shift stay.
    pub fn from_code(code: u16) -> Self {
        Self(code)
    }

    /// Whether pressing `key` at this moment completes the stop combination.
    pub(crate) fn is_completed_by(self, key: u32) -> bool {
        // SAFETY: only reads the state of a key.
        let is_down = |key: u16| unsafe { GetAsyncKeyState(i32::from(key)) } < 0;
        key == u32::from(self.0) && is_down(VK_CONTROL.0) && is_down(VK_SHIFT.0)
    }
}

/// Another app already uses the stop key. Without one, Zipsay must not act.
#[derive(Debug)]
pub struct NoStopKey;

#[derive(Clone)]
struct Guarded {
    session: Arc<Session>,
    ended: Sender<Ended>,
}

/// Start one when Zipsay starts, so the stop key is always there.
pub struct Supervisor {
    current: Arc<Mutex<Option<Guarded>>>,
    thread_id: u32,
    thread: Option<JoinHandle<()>>,
}

impl Supervisor {
    pub fn start(stop_key: StopKey) -> Result<Self, NoStopKey> {
        let current = Arc::new(Mutex::new(None));
        let watched = Arc::clone(&current);
        let (ready_in, ready) = mpsc::channel();
        let thread = thread::spawn(move || {
            let modifiers = StopKey::MODIFIERS | MOD_NOREPEAT;
            // SAFETY: with no window given, the key belongs to this thread.
            let key = unsafe { RegisterHotKey(None, HOTKEY_ID, modifiers, u32::from(stop_key.0)) };
            if key.is_err() {
                return;
            }
            // SAFETY: it has no conditions.
            let _ = ready_in.send(unsafe { GetCurrentThreadId() });
            run(&watched);
            // SAFETY: this thread registered the key above.
            let _ = unsafe { UnregisterHotKey(None, HOTKEY_ID) };
        });
        Ok(Self {
            thread_id: ready.recv().map_err(|_| NoStopKey)?,
            current,
            thread: Some(thread),
        })
    }

    /// Gives a driver permission to act until the stop key is pressed. Any
    /// earlier driver is stopped first. `ended` is told if this stops it.
    pub fn guard(&self, session: Arc<Session>, ended: Sender<Ended>) {
        let previous = lock(&self.current).replace(Guarded { session, ended });
        if let Some(previous) = previous {
            previous.session.stop();
        }
        self.wake(NEW_SESSION);
    }

    fn wake(&self, message: u32) {
        // SAFETY: sends no pointers. It fails harmlessly if the thread is gone.
        let _ = unsafe { PostThreadMessageW(self.thread_id, message, WPARAM(0), LPARAM(0)) };
    }
}

impl Drop for Supervisor {
    fn drop(&mut self) {
        self.wake(WM_QUIT);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn run(current: &Mutex<Option<Guarded>>) {
    let finish = |why| {
        let guarded = lock(current).take();
        if let Some(Guarded { session, ended }) = guarded {
            session.end(why, &ended);
        }
    };
    let mut renew_at = Instant::now();
    loop {
        let guarded = lock(current).clone();
        let wait = if let Some(guarded) = guarded {
            let now = Instant::now();
            if now >= renew_at {
                if guarded.session.renew().is_err() {
                    // Only forget this one. A newer one may have arrived.
                    let mut current = lock(current);
                    current.take_if(|newer| Arc::ptr_eq(&newer.session, &guarded.session));
                    drop(current);
                    guarded.session.end(Why::DriverGone, &guarded.ended);
                    continue;
                }
                renew_at = now + RENEW_EVERY;
            }
            let left = renew_at.saturating_duration_since(now) + Duration::from_millis(1);
            left.as_millis() as u32
        } else {
            // Nothing to renew, so use no power at all.
            INFINITE
        };
        // SAFETY: waits for messages only, with no handles passed.
        unsafe { MsgWaitForMultipleObjects(None, false, wait, QS_ALLINPUT) };
        let mut message = MSG::default();
        // SAFETY: `message` is valid for writing.
        while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
            match message.message {
                WM_HOTKEY => finish(Why::StopKey),
                NEW_SESSION => renew_at = Instant::now(),
                WM_QUIT => return finish(Why::Closing),
                _ => {}
            }
        }
    }
}
