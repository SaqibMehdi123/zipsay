//! The part of Zipsay that touches other apps. Windows only for now.
//!
//! It runs as a separate program, so it can be shut down even when it's stuck.

#[cfg(windows)]
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};

/// Call this first in every program that looks at or clicks on the screen.
/// Otherwise Windows gives us made-up positions on screens with scaling.
#[cfg(windows)]
pub fn use_real_pixels() {
    // SAFETY: changes one setting of this program. It fails if that has been
    // set already, for example by a manifest.
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
}

pub mod address;
pub mod answer;
pub mod batch;
pub mod protocol;
pub mod text;

#[cfg(windows)]
pub mod act;
#[cfg(windows)]
mod excel;
#[cfg(windows)]
pub mod input;
#[cfg(windows)]
pub mod see;
#[cfg(windows)]
mod sheet;
#[cfg(windows)]
mod typing;
