//! One game window at a time (#1486).
//!
//! Two copies of one build share a data folder and both write the saves index, the save files and
//! the settings, without knowing of each other. Tauri's single-instance plugin removes the whole
//! class of problem: a second launch exits at once and the running window is brought forward.

use tauri::plugin::TauriPlugin;
use tauri::{AppHandle, Manager, Runtime, WebviewWindow};

use crate::main_window::MAIN_WINDOW;

/// The steps that bring a window in front of the player. A trait so that a test can record them: a
/// real window cannot be asked afterwards what was done to it.
pub(crate) trait RunningWindow {
    fn unminimize(&self) -> tauri::Result<()>;
    fn show(&self) -> tauri::Result<()>;
    fn set_focus(&self) -> tauri::Result<()>;
}

impl<R: Runtime> RunningWindow for WebviewWindow<R> {
    fn unminimize(&self) -> tauri::Result<()> {
        WebviewWindow::unminimize(self)
    }

    fn show(&self) -> tauri::Result<()> {
        WebviewWindow::show(self)
    }

    fn set_focus(&self) -> tauri::Result<()> {
        WebviewWindow::set_focus(self)
    }
}

/// Brings `window` in front of the player: restored if it was minimized, shown if it was hidden,
/// and focused.
pub(crate) fn bring_to_front(window: &impl RunningWindow) {
    // Every step runs whatever the one before it did: a window that is not minimized cannot be
    // restored, and should still be shown and focused.
    for (step, result) in [
        ("unminimize", window.unminimize()),
        ("show", window.show()),
        ("set_focus", window.set_focus()),
    ] {
        if let Err(error) = result {
            log::warn!("[single-instance] {step} failed: {error}");
        }
    }
}

/// What a second launch does in the running app: the main window comes forward. Whether there was
/// a main window to bring.
pub(crate) fn focus_main_window<R: Runtime>(app: &AppHandle<R>) -> bool {
    match app.get_webview_window(MAIN_WINDOW) {
        Some(window) => {
            log::info!("[single-instance] a second launch: the main window comes forward");
            bring_to_front(&window);
            true
        }
        None => {
            log::warn!("[single-instance] a second launch, and no main window to bring forward");
            false
        }
    }
}

/// Whether this launch is guarded. A launch that asks for the MCP server is not: agent instances
/// run side by side on purpose (`docs/MCP_SERVER.md`, "Multi-Instance Competition Setup").
pub(crate) fn guards_launch(mcp_launch: bool) -> bool {
    !mcp_launch
}

/// Whether the plugin can start on Linux, with the session address zbus will build for it. Its setup
/// builds that address with an `unwrap`, so an address zbus cannot parse would stop the game from
/// starting. zbus (5.19, the version in the lock) builds it from `DBUS_SESSION_BUS_ADDRESS` when
/// that is set at all (an empty value, or one that is not `<transport>:<options>`, is an error), and
/// otherwise from `XDG_RUNTIME_DIR` (a directory with a comma in it makes an invalid address). A bus
/// that is not running is no panic: the plugin swallows it and the game runs unguarded. It asks
/// zbus itself, the call the plugin makes first, which does not connect.
#[cfg(target_os = "linux")]
fn session_address_usable() -> bool {
    zbus::Address::session().is_ok()
}

/// Whether this machine can take the guard. Only Linux has anything to look at; Windows and macOS
/// use a mutex and a socket, which the plugin takes without a lookup that can panic. Android and
/// iOS keep one instance per app already.
fn guard_can_start() -> bool {
    #[cfg(all(mobile, not(test)))]
    {
        false
    }
    #[cfg(all(target_os = "linux", not(all(mobile, not(test)))))]
    {
        session_address_usable()
    }
    #[cfg(all(not(target_os = "linux"), not(all(mobile, not(test)))))]
    {
        true
    }
}

/// Whether this launch asks for the MCP server, which is how an agent instance is started. An
/// argument set the MCP parser refuses counts too: the launch asked for it, and the error that
/// follows is the parser's to report.
#[cfg(feature = "mcp")]
fn mcp_launch_requested(args: impl IntoIterator<Item = String>) -> bool {
    !matches!(
        crate::mcp_server::config::parse_mcp_config_from_iter(args),
        Ok(None)
    )
}

/// A build without the `mcp` feature has no agent instances.
#[cfg(not(feature = "mcp"))]
fn mcp_launch_requested(_args: impl IntoIterator<Item = String>) -> bool {
    false
}

/// The plugin itself: it takes the second launch's callback and, on Linux, the session bus name.
#[cfg(all(not(test), not(mobile)))]
fn single_instance_plugin<R: Runtime>() -> TauriPlugin<R> {
    tauri_plugin_single_instance::init(|app, _args, _cwd| {
        focus_main_window(app);
    })
}

/// A phone never takes the guard (`guard_can_start` is false there), so this is only the type the
/// shared code needs; it registers nothing.
#[cfg(all(not(test), mobile))]
fn single_instance_plugin<R: Runtime>() -> TauriPlugin<R> {
    tauri::plugin::Builder::new("single-instance-unused").build()
}

/// Under test the plugin is a stand-in that notes its setup in the building thread's log, so a
/// test can see through [`guard_launch`] whether a launch registered one, and in what order,
/// without a session bus.
#[cfg(test)]
fn single_instance_plugin<R: Runtime>() -> TauriPlugin<R> {
    tests::logging_plugin("single-instance")
}

/// The builder every launch starts from, with its first two plugins: the single-instance guard,
/// when this launch is guarded, and then the one that records the graphics startup attempt. Call it
/// on the bare builder: the guard must be the first plugin registered, to see a second launch before
/// anything else starts, and the second launch (which exits in the guard's setup) must never reach
/// the record. A second launch exits at once and the running window comes forward; its arguments
/// and working directory are not logged, because they are paths on the player's machine.
pub(crate) fn guarded_builder<R: Runtime>(builder: tauri::Builder<R>) -> tauri::Builder<R> {
    with_startup_plugins(
        builder,
        std::env::args().skip(1),
        crate::platform::startup_attempt_plugin(),
    )
}

/// [`guarded_builder`] for a launch with the given arguments (the program name left out) and the
/// plugin that records the startup attempt given, so that a test can see their order.
fn with_startup_plugins<R: Runtime>(
    builder: tauri::Builder<R>,
    args: impl IntoIterator<Item = String>,
    startup_attempt: TauriPlugin<R>,
) -> tauri::Builder<R> {
    guard_launch(builder, args).plugin(startup_attempt)
}

/// The single-instance registration for a launch with the given arguments: the decision, made
/// from what the launch asked for and what the machine can take, and the registration it leads to.
fn guard_launch<R: Runtime>(
    builder: tauri::Builder<R>,
    args: impl IntoIterator<Item = String>,
) -> tauri::Builder<R> {
    let guarded = guards_launch(mcp_launch_requested(args)) && guard_can_start();
    guard_with(builder, guarded, single_instance_plugin)
}

/// [`guard`] with the decision and the plugin given, so that a test can see what it registers and in
/// what order without starting the real plugin. The plugin is only built for a guarded launch.
fn guard_with<R: Runtime>(
    builder: tauri::Builder<R>,
    guarded: bool,
    plugin: impl FnOnce() -> TauriPlugin<R>,
) -> tauri::Builder<R> {
    if guarded {
        builder.plugin(plugin())
    } else {
        builder
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::sync::{Arc, Mutex};

    use tauri::test::mock_app;
    use tauri::{WebviewUrl, WebviewWindowBuilder};

    use super::*;

    /// A window that records what it was asked to do, and fails the steps it is told to.
    #[derive(Default)]
    struct RecordingWindow {
        steps: RefCell<Vec<&'static str>>,
        failing: Vec<&'static str>,
    }

    impl RecordingWindow {
        fn step(&self, name: &'static str) -> tauri::Result<()> {
            self.steps.borrow_mut().push(name);
            if self.failing.contains(&name) {
                return Err(tauri::Error::WindowNotFound);
            }
            Ok(())
        }
    }

    impl RunningWindow for RecordingWindow {
        fn unminimize(&self) -> tauri::Result<()> {
            self.step("unminimize")
        }

        fn show(&self) -> tauri::Result<()> {
            self.step("show")
        }

        fn set_focus(&self) -> tauri::Result<()> {
            self.step("set_focus")
        }
    }

    /// Given the running window
    /// When a second launch brings it forward
    /// Then it is unminimized, shown and focused, in that order.
    #[test]
    fn a_second_launch_restores_shows_and_focuses_the_running_window() {
        let window = RecordingWindow::default();

        bring_to_front(&window);

        assert_eq!(
            *window.steps.borrow(),
            vec!["unminimize", "show", "set_focus"]
        );
    }

    /// Given a window that refuses one step (it is not minimized, so it cannot be restored)
    /// When a second launch brings it forward
    /// Then the other steps still happen.
    #[test]
    fn a_step_that_fails_does_not_stop_the_steps_after_it() {
        let window = RecordingWindow {
            failing: vec!["unminimize"],
            ..RecordingWindow::default()
        };

        bring_to_front(&window);

        assert_eq!(
            *window.steps.borrow(),
            vec!["unminimize", "show", "set_focus"]
        );
    }

    /// Given an app whose window is labelled main, and one with no such window
    /// When a second launch is handled
    /// Then the first finds its window and the second says there was none.
    #[test]
    fn a_second_launch_looks_for_the_main_window() {
        let with_window = mock_app();
        WebviewWindowBuilder::new(
            &with_window,
            MAIN_WINDOW,
            WebviewUrl::App("index.html".into()),
        )
        .build()
        .expect("a mock window");
        let without_window = mock_app();

        assert!(focus_main_window(with_window.handle()));
        assert!(!focus_main_window(without_window.handle()));
    }

    /// Given a normal launch and a launch that asks for the MCP server
    /// When the guard is decided
    /// Then only the normal launch is guarded.
    #[test]
    fn only_a_launch_that_asks_for_the_mcp_server_is_left_unguarded() {
        assert!(guards_launch(false));
        assert!(!guards_launch(true));
    }

    /// Runs `check` with the two variables the session address comes from set as given (`None`
    /// removes one) and puts both back after, even if `check` panics. It holds the crate's one
    /// environment lock (`test_env`), so no other test changes the environment meanwhile.
    #[cfg(target_os = "linux")]
    fn with_session_env<T>(
        dbus_session_address: Option<&str>,
        xdg_runtime_dir: Option<&str>,
        check: impl FnOnce() -> T,
    ) -> T {
        use std::ffi::OsString;

        struct Restore(Vec<(&'static str, Option<OsString>)>);
        impl Drop for Restore {
            fn drop(&mut self) {
                for (name, value) in self.0.drain(..) {
                    match value {
                        Some(value) => std::env::set_var(name, value),
                        None => std::env::remove_var(name),
                    }
                }
            }
        }

        let _lock = crate::test_env::lock();
        let names = ["DBUS_SESSION_BUS_ADDRESS", "XDG_RUNTIME_DIR"];
        let _restore = Restore(
            names
                .iter()
                .map(|name| (*name, std::env::var_os(name)))
                .collect(),
        );
        for (name, value) in names.iter().zip([dbus_session_address, xdg_runtime_dir]) {
            match value {
                Some(value) => std::env::set_var(name, value),
                None => std::env::remove_var(name),
            }
        }
        check()
    }

    /// Given DBUS_SESSION_BUS_ADDRESS unset, set to a bus address, set but empty, and set to text
    ///       that is no address
    /// When Linux decides whether the plugin can start
    /// Then it can with the first two, and with the others its setup would panic, so the guard is
    ///      left out. (Whether a bus is running does not matter: that is not a panic.)
    #[cfg(target_os = "linux")]
    #[test]
    fn the_guard_starts_unless_the_session_address_is_set_to_something_unusable() {
        let runtime = Some("/run/user/1000");

        assert!(with_session_env(None, runtime, session_address_usable));
        assert!(with_session_env(
            Some("unix:path=/run/user/1000/bus"),
            runtime,
            session_address_usable
        ));
        assert!(!with_session_env(Some(""), runtime, session_address_usable));
        assert!(!with_session_env(
            Some("garbage"),
            runtime,
            session_address_usable
        ));
    }

    /// Given DBUS_SESSION_BUS_ADDRESS unset, so that the address is built from XDG_RUNTIME_DIR, and
    ///       a runtime directory with a comma in its name
    /// When Linux decides whether the plugin can start
    /// Then the address that makes is invalid, so the guard is left out; with an ordinary directory
    ///      it starts.
    #[cfg(target_os = "linux")]
    #[test]
    fn the_guard_checks_the_address_made_from_the_runtime_directory_too() {
        assert!(with_session_env(
            None,
            Some("/run/user/1000"),
            session_address_usable
        ));
        assert!(!with_session_env(
            None,
            Some("/tmp/ofm,runtime"),
            session_address_usable
        ));
    }

    /// A plugin that notes, in `log`, that its setup ran. Setups run in the order the plugins were
    /// registered, so the log is that order.
    fn recording_plugin<R: Runtime>(
        name: &'static str,
        log: &Arc<Mutex<Vec<&'static str>>>,
    ) -> TauriPlugin<R> {
        let log = Arc::clone(log);
        tauri::plugin::Builder::new(name)
            .setup(move |_app, _api| {
                log.lock().expect("the log").push(name);
                Ok(())
            })
            .build()
    }

    /// The order the setups ran in when `guard_with` is called on a bare mock builder, and another
    /// plugin is registered after it.
    fn setup_order(guarded: bool) -> Vec<&'static str> {
        let log = Arc::new(Mutex::new(Vec::new()));
        guard_with(tauri::test::mock_builder(), guarded, || {
            recording_plugin("single-instance", &log)
        })
        .plugin(recording_plugin("opener", &log))
        .build(tauri::test::mock_context(tauri::test::noop_assets()))
        .expect("a mock app");
        let order = log.lock().expect("the log").clone();
        order
    }

    /// Given a guarded launch, and another plugin registered after the guard
    /// When the app is built
    /// Then the guard's plugin is set up first (the plugin has to see a second launch before
    ///      anything else starts), and it is there at all.
    #[test]
    fn a_guarded_launch_sets_the_single_instance_plugin_up_first() {
        assert_eq!(setup_order(true), vec!["single-instance", "opener"]);
    }

    /// Given a launch that is not guarded
    /// When the app is built
    /// Then the guard's plugin is never built or registered.
    #[test]
    fn an_unguarded_launch_registers_no_single_instance_plugin() {
        assert_eq!(setup_order(false), vec!["opener"]);
    }

    thread_local! {
        /// The plugins set up on this thread, in order. Mock apps are built and set up on the
        /// calling thread, so a parallel test never sees another's entries.
        static LOG: std::cell::RefCell<Vec<&'static str>> = const { std::cell::RefCell::new(Vec::new()) };
    }

    /// A plugin that notes its setup in [`LOG`]; also the stand-in for the real single-instance one.
    pub(super) fn logging_plugin<R: Runtime>(name: &'static str) -> TauriPlugin<R> {
        tauri::plugin::Builder::new(name)
            .setup(move |_app, _api| {
                LOG.with(|log| log.borrow_mut().push(name));
                Ok(())
            })
            .build()
    }

    /// A launch with a session bus the plugin can use: a made-up unix address, which zbus accepts
    /// without connecting.
    fn with_usable_session<T>(check: impl FnOnce() -> T) -> T {
        #[cfg(target_os = "linux")]
        {
            with_session_env(Some("unix:path=/tmp/ofm-single-instance-test"), None, check)
        }
        #[cfg(not(target_os = "linux"))]
        {
            check()
        }
    }

    /// The plugins `with_startup_plugins` sets up for a launch with these arguments, in order, with
    /// a plugin standing for the startup record and another registered after them.
    fn startup_setup_order(args: &[&str]) -> Vec<&'static str> {
        LOG.with(|log| log.borrow_mut().clear());
        with_startup_plugins(
            tauri::test::mock_builder(),
            args.iter().map(|arg| (*arg).to_owned()),
            logging_plugin("startup-attempt"),
        )
        .plugin(logging_plugin("opener"))
        .build(tauri::test::mock_context(tauri::test::noop_assets()))
        .expect("a mock app");
        LOG.with(|log| log.borrow().clone())
    }

    /// How many single-instance plugins a launch with these arguments registers.
    fn plugins_registered_for(args: &[&str]) -> usize {
        startup_setup_order(args)
            .into_iter()
            .filter(|name| *name == "single-instance")
            .count()
    }

    /// Given a launch with a session bus the plugin can use
    /// When the guard decides for a launch that asks for no MCP server
    /// Then the single-instance plugin is registered: the decision turns the guard on.
    #[test]
    fn a_game_window_launch_registers_the_single_instance_plugin() {
        assert_eq!(with_usable_session(|| plugins_registered_for(&[])), 1);
    }

    /// Given a launch with a session bus the plugin can use
    /// When the plugins are set up
    /// Then the guard comes first, the startup record second and any later plugin after them: a
    ///      second launch exits in the guard's setup, so it never reaches the record, and the guard
    ///      sees it before anything else starts.
    #[test]
    fn the_guard_is_set_up_before_the_startup_record_and_both_before_the_rest() {
        assert_eq!(
            with_usable_session(|| startup_setup_order(&[])),
            vec!["single-instance", "startup-attempt", "opener"]
        );
    }

    /// Given a launch that asks for the MCP server, which the guard leaves out
    /// When the plugins are set up
    /// Then the startup record is still the first plugin: an agent instance is not a duplicate.
    #[cfg(feature = "mcp")]
    #[test]
    fn an_mcp_launch_still_records_its_startup_first() {
        assert_eq!(
            with_usable_session(|| startup_setup_order(&["--mcp-port", "3001"])),
            vec!["startup-attempt", "opener"]
        );
    }

    /// Given the same machine
    /// When the guard decides for a launch that asks for the MCP server
    /// Then no single-instance plugin is registered: agent instances run side by side.
    #[cfg(feature = "mcp")]
    #[test]
    fn an_mcp_launch_registers_no_single_instance_plugin() {
        let registered = with_usable_session(|| plugins_registered_for(&["--mcp-port", "3001"]));

        assert_eq!(registered, 0);
    }

    /// Given `run()` in `lib.rs`
    /// When its builder statement is read
    /// Then it starts from `guarded_builder` on the bare builder, which is what the order tests
    ///      above pin: no plugin can be registered before the guard.
    #[test]
    fn run_starts_its_builder_from_the_guarded_builder() {
        let builder: String = include_str!("lib.rs")
            .split("let result = ")
            .nth(1)
            .expect("the builder statement in run()")
            .split_whitespace()
            .collect();

        assert!(
            builder.starts_with("single_instance::guarded_builder(tauri::Builder::default())"),
            "the builder statement starts with: {builder:.80}"
        );
    }
}
