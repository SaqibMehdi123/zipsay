//! Holds the stop key and the driver's permission.
//!
//! Both live in one loop on one thread that does nothing else. If that thread
//! ever hangs, the driver's permission runs out a quarter of a second later.

use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use windows::Win32::UI::Input::KeyboardAndMouse::{
    HOT_KEY_MODIFIERS, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, RegisterHotKey, UnregisterHotKey,
};
use windows::Win32::UI::WindowsAndMessaging::{
    MSG, MsgWaitForMultipleObjects, PM_REMOVE, PeekMessageW, QS_ALLINPUT, WM_HOTKEY,
};
use zipsay_driver::protocol::RENEW_EVERY;

use crate::session::{Session, StopReport};

const HOTKEY_ID: i32 = 1;

/// The key combination that stops everything.
#[derive(Clone, Copy)]
pub struct StopKey {
    modifiers: HOT_KEY_MODIFIERS,
    key: u32,
}

impl Default for StopKey {
    /// Ctrl + Shift + Backspace.
    fn default() -> Self {
        Self {
            modifiers: MOD_CONTROL | MOD_SHIFT,
            key: 0x08,
        }
    }
}

/// Another app already uses the stop key. Without one, Zipsay must not act.
#[derive(Debug)]
pub struct NoStopKey;

/// Starts watching. The driver only gets permission once the stop key works.
/// The report arrives when the session has been stopped.
pub fn watch(session: Arc<Session>, stop_key: StopKey) -> Result<Receiver<StopReport>, NoStopKey> {
    let (ready_in, ready) = mpsc::channel();
    let (report_in, report) = mpsc::channel();
    thread::spawn(move || {
        let modifiers = stop_key.modifiers | MOD_NOREPEAT;
        // SAFETY: with no window given, the key belongs to this thread.
        let registered = unsafe { RegisterHotKey(None, HOTKEY_ID, modifiers, stop_key.key) };
        if ready_in.send(registered.is_ok()).is_err() || registered.is_err() {
            return;
        }
        wait_for_stop_key(&session);
        if let Some(stopped) = session.stop() {
            let _ = report_in.send(stopped);
        }
        // SAFETY: this thread registered the key above.
        let _ = unsafe { UnregisterHotKey(None, HOTKEY_ID) };
    });
    match ready.recv() {
        Ok(true) => Ok(report),
        _ => Err(NoStopKey),
    }
}

/// Renews permission until the stop key is pressed or the driver is gone.
fn wait_for_stop_key(session: &Session) {
    let mut renew_at = Instant::now();
    loop {
        let now = Instant::now();
        if now >= renew_at {
            if session.renew().is_err() {
                return;
            }
            renew_at = now + RENEW_EVERY;
        }
        let wait = renew_at.saturating_duration_since(now) + Duration::from_millis(1);
        // SAFETY: waits for messages only, with no handles passed.
        unsafe { MsgWaitForMultipleObjects(None, false, wait.as_millis() as u32, QS_ALLINPUT) };
        let mut message = MSG::default();
        // SAFETY: `message` is valid for writing.
        while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
            if message.message == WM_HOTKEY {
                return;
            }
        }
    }
}
