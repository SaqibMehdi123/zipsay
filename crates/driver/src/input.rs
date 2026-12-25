//! Sends keyboard and mouse input, marked so we can recognise it later.

use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBD_EVENT_FLAGS, KEYBDINPUT,
    KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, MOUSE_EVENT_FLAGS, MOUSEEVENTF_ABSOLUTE,
    MOUSEEVENTF_HWHEEL, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MOVE,
    MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_VIRTUALDESK, MOUSEEVENTF_WHEEL,
    MOUSEINPUT, SendInput, VIRTUAL_KEY, VK_LBUTTON, VK_RBUTTON,
};

use windows::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_SWAPBUTTON, SM_XVIRTUALSCREEN,
    SM_YVIRTUALSCREEN,
};

use crate::batch::{Batch, Button, Input, Pressed};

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
        let _ = release(&batch.pressed(), tag);
    }
    result
}

/// Lets go of what a killed driver may have left down. This is the only input
/// Zipsay itself ever sends.
pub fn release(pressed: &Pressed, tag: usize) -> Result<(), Rejected> {
    let keys = pressed.keys.iter();
    let mut ups: Vec<INPUT> = keys.map(|code| key(*code, KEYEVENTF_KEYUP, tag)).collect();
    for button in &pressed.buttons {
        let (_, up, code) = real_button(*button);
        // Letting go of a button that isn't down could still open a menu.
        // SAFETY: only asks about a button.
        if unsafe { GetAsyncKeyState(i32::from(code.0)) } < 0 {
            ups.push(mouse(0, 0, 0, up, tag));
        }
    }
    if ups.is_empty() {
        return Ok(());
    }
    send_all(&ups)
}

fn send_raw(inputs: &[Input], tag: usize) -> Result<(), Rejected> {
    let raw: Vec<INPUT> = inputs
        .iter()
        .flat_map(|input| to_raw(*input, tag))
        .collect();
    send_all(&raw)
}

fn send_all(raw: &[INPUT]) -> Result<(), Rejected> {
    let size = size_of::<INPUT>() as i32;
    // SAFETY: `raw` holds fully set up INPUT values, and `size` is the real size of one.
    let sent = unsafe { SendInput(raw, size) } as usize;
    if sent == raw.len() {
        Ok(())
    } else {
        Err(Rejected {
            sent,
            wanted: raw.len(),
        })
    }
}

/// How to press a button, how to let go of it, and which one it is on the mouse.
fn real_button(button: Button) -> (MOUSE_EVENT_FLAGS, MOUSE_EVENT_FLAGS, VIRTUAL_KEY) {
    // SAFETY: only asks for a setting.
    let swapped = unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0;
    if (button == Button::Left) != swapped {
        (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, VK_LBUTTON)
    } else {
        (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, VK_RBUTTON)
    }
}

/// Windows wants 0 to 65,535 across all screens together. Rounding up here makes
/// Windows, which rounds down, end up on exactly the pixel we mean.
fn on_scale(pixel: i32, start: i32, length: i32) -> i32 {
    let length = i64::from(length.max(1));
    let from_start = (i64::from(pixel) - i64::from(start)).clamp(0, length - 1);
    ((from_start * 65_536 + length - 1) / length) as i32
}

fn move_to(x: i32, y: i32, tag: usize) -> INPUT {
    // SAFETY: only asks for sizes.
    let [left, top, width, height] = unsafe {
        [
            SM_XVIRTUALSCREEN,
            SM_YVIRTUALSCREEN,
            SM_CXVIRTUALSCREEN,
            SM_CYVIRTUALSCREEN,
        ]
        .map(|what| GetSystemMetrics(what))
    };
    let flags = MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK;
    let (x, y) = (on_scale(x, left, width), on_scale(y, top, height));
    mouse(x, y, 0, flags, tag)
}

fn to_raw(input: Input, tag: usize) -> Vec<INPUT> {
    vec![match input {
        Input::Click(button) => {
            let (down, up, _) = real_button(button);
            return vec![mouse(0, 0, 0, down, tag), mouse(0, 0, 0, up, tag)];
        }
        Input::Letter(unit) => {
            let up = KEYEVENTF_UNICODE | KEYEVENTF_KEYUP;
            return vec![letter(unit, KEYEVENTF_UNICODE, tag), letter(unit, up, tag)];
        }
        Input::MoveTo { x, y } => move_to(x, y, tag),
        Input::KeyDown(code) => key(code, KEYBD_EVENT_FLAGS(0), tag),
        Input::KeyUp(code) => key(code, KEYEVENTF_KEYUP, tag),
        Input::MoveBy { dx, dy } => mouse(dx, dy, 0, MOUSEEVENTF_MOVE, tag),
        Input::Wheel(amount) => mouse(0, 0, amount, MOUSEEVENTF_WHEEL, tag),
        Input::SideWheel(amount) => mouse(0, 0, amount, MOUSEEVENTF_HWHEEL, tag),
    }]
}

fn key(code: u16, flags: KEYBD_EVENT_FLAGS, tag: usize) -> INPUT {
    keyboard(code, 0, flags, tag)
}

/// Windows passes the letter itself along instead of a key.
fn letter(unit: u16, flags: KEYBD_EVENT_FLAGS, tag: usize) -> INPUT {
    keyboard(0, unit, flags, tag)
}

fn keyboard(code: u16, unit: u16, flags: KEYBD_EVENT_FLAGS, tag: usize) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(code),
                wScan: unit,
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

#[cfg(test)]
mod tests {
    use super::on_scale;

    #[test]
    fn every_pixel_can_be_reached() {
        // One screen, two of them, one on the left of the main one, and four large ones.
        for (start, length) in [(0, 1366), (0, 3840), (-1920, 4480), (-7680, 15360)] {
            for pixel in start..start + length {
                let sent = i64::from(on_scale(pixel, start, length));
                let reached = sent * i64::from(length) / 65_536 + i64::from(start);
                assert_eq!(reached, i64::from(pixel));
            }
        }
    }
}
