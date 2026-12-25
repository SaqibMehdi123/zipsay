//! Small helpers for working with Windows' own controls.

use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    GetDC, GetMonitorInfoW, GetTextMetricsW, HDC, HFONT, HGDIOBJ, HMONITOR, MONITORINFO, ReleaseDC,
    SelectObject, TEXTMETRICW,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowTextLengthW, GetWindowTextW, SendMessageW, SetWindowTextW,
};
use windows::core::HSTRING;

pub fn send(window: HWND, message: u32, first: usize, second: isize) -> isize {
    // SAFETY: only used for messages that carry plain numbers.
    unsafe { SendMessageW(window, message, Some(WPARAM(first)), Some(LPARAM(second))) }.0
}

pub fn text_of(window: HWND) -> Vec<u16> {
    // SAFETY: the buffer is one longer than the text, to hold the final zero.
    unsafe {
        let mut text = vec![0; GetWindowTextLengthW(window) as usize + 1];
        let length = GetWindowTextW(window, &mut text);
        text.truncate(length as usize);
        text
    }
}

pub fn set_text(window: HWND, text: &str) {
    // SAFETY: the text outlives the call.
    let _ = unsafe { SetWindowTextW(window, &HSTRING::from(text)) };
}

/// Runs `measure` with a font chosen on a window's canvas.
pub fn with_font<T>(window: HWND, font: HFONT, measure: impl FnOnce(HDC) -> T) -> T {
    // SAFETY: the canvas is given back with its old font.
    unsafe {
        let canvas = GetDC(Some(window));
        let old = SelectObject(canvas, HGDIOBJ(font.0));
        let result = measure(canvas);
        SelectObject(canvas, old);
        ReleaseDC(Some(window), canvas);
        result
    }
}

pub fn line_height(window: HWND, font: HFONT) -> i32 {
    with_font(window, font, |canvas| {
        let mut metrics = TEXTMETRICW::default();
        // SAFETY: `metrics` is valid for writing.
        let _ = unsafe { GetTextMetricsW(canvas, &mut metrics) };
        metrics.tmHeight
    })
}

pub fn instance() -> HINSTANCE {
    // SAFETY: asks for this program itself, which is always there.
    unsafe { GetModuleHandleW(None) }.map_or(HINSTANCE::default(), Into::into)
}

/// The part of a screen that isn't covered by the taskbar.
pub fn work_area(screen: HMONITOR) -> RECT {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: `info` has the size it says.
    let _ = unsafe { GetMonitorInfoW(screen, &mut info) };
    info.rcWork
}
