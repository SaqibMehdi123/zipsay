//! Small helpers for working with Windows' own controls.

use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    GetDC, GetMonitorInfoW, GetTextMetricsW, HDC, HFONT, HGDIOBJ, HMONITOR, MONITORINFO, ReleaseDC,
    SelectObject, TEXTMETRICW,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::{CAccPropServices, IAccPropServices};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{GUID, HSTRING, PCWSTR};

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

/// Tells Windows about a kind of window, once.
pub fn register(
    name: PCWSTR,
    handler: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT,
) {
    // SAFETY: the handler matches what a window class needs, and lives as long
    // as the program. A second time only fails. If the first time fails, making
    // the window fails too.
    unsafe {
        RegisterClassExW(&WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(handler),
            hInstance: instance(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: name,
            ..Default::default()
        });
    }
}

/// Tells assistive software something that Windows can't work out by itself.
/// COM must have been started on this thread.
pub fn annotate(window: HWND, what: GUID, value: i32) -> windows::core::Result<()> {
    // SAFETY: plain calls on the thread that owns the window.
    unsafe {
        let services: IAccPropServices =
            CoCreateInstance(&CAccPropServices, None, CLSCTX_INPROC_SERVER)?;
        let value = VARIANT::from(value);
        services.SetHwndProp(window, OBJID_CLIENT.0 as u32, CHILDID_SELF, what, &value)
    }
}

/// Windows 10 doesn't know this setting and keeps square corners.
pub fn round_corners(window: HWND) {
    let corner = DWMWCP_ROUND;
    // SAFETY: passes the value and its size, as this setting requires.
    let _ = unsafe {
        DwmSetWindowAttribute(
            window,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&raw const corner).cast(),
            size_of_val(&corner) as u32,
        )
    };
}
