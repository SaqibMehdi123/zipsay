//! Fake input and a stand-in app, for the trials.
#![allow(dead_code, reason = "no trial uses all of it")]

use std::sync::mpsc::channel;
use std::thread::{self, sleep};
use std::time::Duration;

use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP,
    KEYEVENTF_UNICODE, MOUSE_EVENT_FLAGS, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEINPUT,
    SendInput, VIRTUAL_KEY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DispatchMessageW, GetCursorPos, GetForegroundWindow, GetMessageW,
    GetWindowRect, MSG, SetCursorPos, WS_EX_TOPMOST, WS_OVERLAPPEDWINDOW, WS_VISIBLE,
};
use windows::core::w;

pub fn send_input(inputs: &[INPUT]) {
    // SAFETY: the inputs are fully set up, and the size is the real one.
    let sent = unsafe { SendInput(inputs, size_of::<INPUT>() as i32) };
    assert_eq!(sent as usize, inputs.len(), "Windows refused the input");
}

fn key(which: VIRTUAL_KEY, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: which,
                wScan: scan,
                dwFlags: flags,
                ..Default::default()
            },
        },
    }
}

/// Presses the keys in order, then lets go of them.
pub fn press(keys: &[VIRTUAL_KEY]) {
    let down = keys.iter().map(|k| key(*k, 0, KEYBD_EVENT_FLAGS(0)));
    let up = keys.iter().rev().map(|k| key(*k, 0, KEYEVENTF_KEYUP));
    send_input(&down.chain(up).collect::<Vec<_>>());
}

pub fn write(text: &str) {
    let nothing = VIRTUAL_KEY(0);
    let letters = text.encode_utf16().flat_map(|unit| {
        [KEYEVENTF_UNICODE, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP]
            .map(|flags| key(nothing, unit, flags))
    });
    send_input(&letters.collect::<Vec<_>>());
}

/// A plain window that plays the app the person was using.
pub fn other_app() -> HWND {
    let (ready_in, ready) = channel();
    thread::spawn(move || {
        // SAFETY: plain window calls on the thread that runs their messages.
        unsafe {
            let window = CreateWindowExW(
                WS_EX_TOPMOST,
                w!("STATIC"),
                w!("Another app"),
                WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                40,
                40,
                300,
                120,
                None,
                None,
                None,
                None,
            );
            let window = window.expect("the window opens");
            let _ = ready_in.send(window.0 as usize);
            let mut message = MSG::default();
            while GetMessageW(&mut message, None, 0, 0).0 > 0 {
                DispatchMessageW(&message);
            }
        }
    });
    HWND(ready.recv().expect("the window opens") as *mut _)
}

fn mouse(flags: MOUSE_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dwFlags: flags,
                ..Default::default()
            },
        },
    }
}

/// Clicks a place on the screen, and puts the pointer back.
pub fn click_at(x: i32, y: i32) {
    let mut before = POINT::default();
    // SAFETY: `before` is valid for writing.
    unsafe {
        let _ = GetCursorPos(&mut before);
        let _ = SetCursorPos(x, y);
    }
    send_input(&[mouse(MOUSEEVENTF_LEFTDOWN), mouse(MOUSEEVENTF_LEFTUP)]);
    sleep(Duration::from_millis(100));
    // SAFETY: only sets the pointer's position.
    let _ = unsafe { SetCursorPos(before.x, before.y) };
}

pub fn area_of(window: HWND) -> RECT {
    let mut area = RECT::default();
    // SAFETY: `area` is valid for writing.
    unsafe { GetWindowRect(window, &mut area) }.expect("the window is there");
    area
}

/// Clicks the middle of a window.
pub fn click(window: HWND) {
    let area = area_of(window);
    click_at((area.left + area.right) / 2, (area.top + area.bottom) / 2);
}

pub fn front() -> HWND {
    // SAFETY: only asks which window is in front.
    unsafe { GetForegroundWindow() }
}
