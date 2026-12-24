//! Sends keyboard and mouse input, marked so we can recognise it later.

use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP,
    MOUSE_EVENT_FLAGS, MOUSEEVENTF_HWHEEL, MOUSEEVENTF_MOVE, MOUSEEVENTF_WHEEL, MOUSEINPUT,
    SendInput, VIRTUAL_KEY,
};

use crate::batch::{Batch, Input};

/// Windows accepted only some of the input, or none of it.
///
/// This can't tell you that an app with more rights ignored the input: Windows
/// doesn't report that, so the result always has to be checked another way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rejected {
    pub sent: usize,
    pub wanted: usize,
}

/// Sends everything as one batch. Windows doesn't let other input in between,
/// so a shortcut sent this way can't be left half pressed. If Windows takes only
/// part of it, the keys are let go again.
pub fn send(batch: &Batch, tag: usize) -> Result<(), Rejected> {
    let result = send_raw(batch.inputs(), tag);
    if result.is_err_and(|rejected| rejected.sent > 0) {
        let keys: Vec<u16> = batch.keys().collect();
        let _ = release(&keys, tag);
    }
    result
}

/// Lets go of keys that a killed driver may have left down. This is the only
/// input Zipsay itself ever sends.
pub fn release(keys: &[u16], tag: usize) -> Result<(), Rejected> {
    let ups: Vec<Input> = keys.iter().map(|key| Input::KeyUp(*key)).collect();
    if ups.is_empty() {
        return Ok(());
    }
    send_raw(&ups, tag)
}

fn send_raw(inputs: &[Input], tag: usize) -> Result<(), Rejected> {
    let raw: Vec<INPUT> = inputs.iter().map(|input| to_raw(*input, tag)).collect();
    let size = size_of::<INPUT>() as i32;
    // SAFETY: `raw` holds fully set up INPUT values, and `size` is the real size of one.
    let sent = unsafe { SendInput(&raw, size) } as usize;
    if sent == raw.len() {
        Ok(())
    } else {
        Err(Rejected {
            sent,
            wanted: raw.len(),
        })
    }
}

fn to_raw(input: Input, tag: usize) -> INPUT {
    match input {
        Input::KeyDown(code) => key(code, KEYBD_EVENT_FLAGS(0), tag),
        Input::KeyUp(code) => key(code, KEYEVENTF_KEYUP, tag),
        Input::MoveBy { dx, dy } => mouse(dx, dy, 0, MOUSEEVENTF_MOVE, tag),
        Input::Wheel(amount) => mouse(0, 0, amount, MOUSEEVENTF_WHEEL, tag),
        Input::SideWheel(amount) => mouse(0, 0, amount, MOUSEEVENTF_HWHEEL, tag),
    }
}

fn key(code: u16, flags: KEYBD_EVENT_FLAGS, tag: usize) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(code),
                wScan: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: tag,
            },
        },
    }
}

fn mouse(dx: i32, dy: i32, amount: i32, flags: MOUSE_EVENT_FLAGS, tag: usize) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx,
                dy,
                // Windows reads the amount back as a signed number.
                mouseData: amount as u32,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: tag,
            },
        },
    }
}
