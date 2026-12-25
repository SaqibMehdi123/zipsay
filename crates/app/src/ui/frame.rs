//! The frame around whatever Zipsay is about to use. Clicks go straight
//! through it, and it never takes the focus.

use std::sync::mpsc;
use std::thread::{self, JoinHandle};

use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::DwmGetColorizationColor;
use windows::Win32::Graphics::Gdi::{
    CombineRgn, CreateRectRgn, CreateSolidBrush, DeleteObject, FillRect, HDC, HGDIOBJ, RGN_DIFF,
    SetWindowRgn,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, w};

use super::control::{instance, register};

const THICKNESS: i32 = 4;

/// Ready but hidden. It goes away when this is dropped.
pub struct Frame {
    window: usize,
    thread: Option<JoinHandle<()>>,
}

impl Frame {
    /// Returns `None` if Windows won't make the window. Zipsay can do without.
    pub fn new() -> Option<Self> {
        let (ready_in, ready) = mpsc::channel();
        let thread = thread::spawn(move || {
            let Some(window) = open() else { return };
            let _ = ready_in.send(window.0 as usize);
            let mut message = MSG::default();
            // SAFETY: `message` is valid for writing. The window belongs to this
            // thread, which ends with WM_QUIT.
            unsafe {
                while GetMessageW(&mut message, None, 0, 0).0 > 0 {
                    DispatchMessageW(&message);
                }
            }
        });
        Some(Self {
            window: ready.recv().ok()?,
            thread: Some(thread),
        })
    }

    pub fn window(&self) -> HWND {
        HWND(self.window as *mut _)
    }

    /// Puts the frame just outside `area`, in real screen pixels.
    pub fn show(&self, area: RECT) {
        let (wide, high) = (area.right - area.left, area.bottom - area.top);
        if wide <= 0 || high <= 0 {
            return self.hide();
        }
        let edge = THICKNESS;
        let (outer_wide, outer_high) = (wide + 2 * edge, high + 2 * edge);
        // SAFETY: Windows owns the frame's shape after SetWindowRgn accepts it.
        // We delete the hole, and the shape too if it isn't accepted.
        unsafe {
            let shape = CreateRectRgn(0, 0, outer_wide, outer_high);
            let hole = CreateRectRgn(edge, edge, edge + wide, edge + high);
            CombineRgn(Some(shape), Some(shape), Some(hole), RGN_DIFF);
            let _ = DeleteObject(HGDIOBJ(hole.0));
            if SetWindowRgn(self.window(), Some(shape), false) == 0 {
                let _ = DeleteObject(HGDIOBJ(shape.0));
                return self.hide();
            }
            let _ = SetWindowPos(
                self.window(),
                Some(HWND_TOPMOST),
                area.left - edge,
                area.top - edge,
                outer_wide,
                outer_high,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
    }

    pub fn hide(&self) {
        // SAFETY: only hides a window of ours.
        let _ = unsafe { ShowWindow(self.window(), SW_HIDE) };
    }
}

impl Drop for Frame {
    fn drop(&mut self) {
        // SAFETY: sends no pointers. It fails harmlessly if the window is gone.
        let _ = unsafe { PostMessageW(Some(self.window()), WM_CLOSE, WPARAM(0), LPARAM(0)) };
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// The person's own accent colour, or orange.
fn color() -> COLORREF {
    let (mut found, mut blended) = (0, BOOL(0));
    // SAFETY: both are valid for writing.
    if unsafe { DwmGetColorizationColor(&mut found, &mut blended) }.is_err() {
        return COLORREF(0x0000_8CFF);
    }
    let [blue, green, red, _] = found.to_le_bytes();
    COLORREF(u32::from_le_bytes([red, green, blue, 0]))
}

fn open() -> Option<HWND> {
    register(w!("ZipsayFrame"), on_window);
    let see_through = WS_EX_LAYERED | WS_EX_TRANSPARENT;
    let quiet = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
    // SAFETY: plain window calls on the thread that will run the messages.
    unsafe {
        let window = CreateWindowExW(
            see_through | quiet,
            w!("ZipsayFrame"),
            w!(""),
            WS_POPUP,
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
        SetLayeredWindowAttributes(window, COLORREF(0), 255, LWA_ALPHA).ok()?;
        Some(window)
    }
}

unsafe extern "system" fn on_window(
    window: HWND,
    message: u32,
    first: WPARAM,
    second: LPARAM,
) -> LRESULT {
    match message {
        WM_ERASEBKGND => {
            let mut area = RECT::default();
            // SAFETY: Windows passed the canvas for exactly this, and the brush
            // is deleted after use.
            unsafe {
                let _ = GetClientRect(window, &mut area);
                let brush = CreateSolidBrush(color());
                FillRect(HDC(first.0 as *mut _), &area, brush);
                let _ = DeleteObject(HGDIOBJ(brush.0));
            }
            LRESULT(1)
        }
        WM_DESTROY => {
            // SAFETY: ends this thread's message loop.
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        // SAFETY: passes on exactly what Windows gave us.
        _ => unsafe { DefWindowProcW(window, message, first, second) },
    }
}
