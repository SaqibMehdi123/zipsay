//! The part of Zipsay that touches other apps. Windows only for now.
//!
//! It runs as a separate program, so it can be shut down even when it's stuck.

pub mod batch;
pub mod protocol;

#[cfg(windows)]
pub mod act;
#[cfg(windows)]
pub mod input;
#[cfg(windows)]
pub mod see;
