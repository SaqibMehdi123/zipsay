//! The main part of Zipsay. Windows only for now.
#![cfg(windows)]

pub mod session;
pub mod supervisor;
pub mod turn;
pub mod ui;
mod watcher;

use std::sync::{Mutex, MutexGuard, PoisonError};

/// Stopping has to work even after a panic somewhere else.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
