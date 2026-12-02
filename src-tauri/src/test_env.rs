//! The one lock for tests that change the process environment.
//!
//! The environment is shared by every test thread in the binary, so two tests that set variables
//! at the same time can read each other's values, and one that sets a variable while another
//! reads it is a data race. Every test in this crate that calls `std::env::set_var` or
//! `remove_var` holds this lock for as long as it needs its values, however different the
//! variables are: the readers (`zbus` for the session address, `configure_graphics` for the GPU
//! profile) are not in the test's control.

use std::sync::{Mutex, MutexGuard};

static PROCESS_ENV: Mutex<()> = Mutex::new(());

/// Takes the lock; a test that panicked while holding it does not poison it for the others.
pub(crate) fn lock() -> MutexGuard<'static, ()> {
    PROCESS_ENV
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}
