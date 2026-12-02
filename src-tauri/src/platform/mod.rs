//! Platform-specific startup configuration.
//!
//! Every function here exists on **all** platforms; only the implementation varies. Callers in
//! `lib.rs` are written without `#[cfg]`, so a platform that needs nothing gets a documented
//! no-op rather than a missing symbol, and adding Windows or macOS behaviour later has an
//! obvious home instead of another conditional at the call site.

#[cfg(target_os = "linux")]
mod linux_graphics;

#[cfg(target_os = "linux")]
mod web_process;

#[cfg(target_os = "linux")]
pub use linux_graphics::{configure_graphics, record_startup_attempt, watch_startup};

#[cfg(target_os = "linux")]
pub use web_process::watch_web_processes;

/// Windows renders through WebView2 and macOS through WKWebView. Neither has the WebKitGTK
/// DMABuf/NVIDIA problem that `linux_graphics` exists to work around, and neither reads the
/// environment variables it sets — so there is deliberately nothing to do here.
#[cfg(not(target_os = "linux"))]
pub fn configure_graphics(_headless: bool) {}

/// See [`configure_graphics`] — no rendering policy is chosen off Linux, so there is no
/// startup attempt to record and nothing to clear.
#[cfg(not(target_os = "linux"))]
pub fn record_startup_attempt() {}

/// See [`record_startup_attempt`].
#[cfg(not(target_os = "linux"))]
pub fn watch_startup() {}

/// The plugin that records this launch's graphics startup attempt, from its setup.
///
/// It is registered right after the single-instance guard, so a second launch (which the guard
/// ends in its own setup) never records anything, and before the windows are created (Tauri sets
/// plugins up in `build`, windows in `run`), so the record is still on disk if the web process
/// dies at once. See [`configure_graphics`] and `single_instance`.
pub fn startup_attempt_plugin<R: tauri::Runtime>() -> tauri::plugin::TauriPlugin<R> {
    tauri::plugin::Builder::new("startup-attempt")
        .setup(|_app, _api| {
            record_startup_attempt();
            Ok(())
        })
        .build()
}

/// Only Linux uses WebKitGTK's web-process-terminated signal.
#[cfg(not(target_os = "linux"))]
pub fn watch_web_processes(_app: &tauri::App) {}
