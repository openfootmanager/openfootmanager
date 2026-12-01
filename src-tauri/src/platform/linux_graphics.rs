//! WebKitGTK rendering policy for Linux.
//!
//! Tauri renders through WebKitGTK on Linux, and WebKitGTK's DMABuf renderer has a long history
//! of failing on NVIDIA's proprietary driver. On this project's reference machine (Wayland, KDE,
//! GTX 1060) the app does not start at all without a workaround: it dies with
//! `Error 71 (Protocol error) dispatching to Wayland display`.
//!
//! The app used to work around that with `WEBKIT_DISABLE_DMABUF_RENDERER=1` on every Linux
//! machine. That cures the crash and costs **13x on compositing** — measured 224 ms and 372 ms per
//! composited frame against 17 ms with the renderer left enabled. The variable is heavier than it
//! looks: it once selected WebKitGTK's WPE/X11 fallback renderer, which was still
//! hardware-accelerated, but that renderer was removed during the 2.43 cycle, so today it means
//! compositing on the CPU.
//!
//! `__NV_DISABLE_EXPLICIT_SYNC=1` fixes the same crash while keeping the DMABuf renderer — one
//! rung cheaper on Tauri's ladder of workarounds, and the one this now prefers.
//!
//! Full measurements, including the options that turned out to be dead ends, are in
//! `docs/LINUX_GRAPHICS.md`.

use std::path::PathBuf;
use std::sync::OnceLock;

/// What `configure` decided, held until there is a logger to write it to.
///
/// `configure` has to run before `tauri::Builder`, because WebKitGTK and the NVIDIA driver read
/// these variables when the web process starts. That is also before `tauri-plugin-log` is
/// installed, so logging the decision at the point it is made silently discards it — which is
/// exactly the message we most want in a bug report. Stash it and let `setup` emit it.
static DECISION: OnceLock<String> = OnceLock::new();

/// What the user asked for, via `OFM_GPU_PROFILE`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GpuProfile {
    /// Choose based on the hardware present. The default.
    Auto,
    /// Force the conservative workaround. Slow, but starts on hardware where nothing else does.
    Safe,
    /// Set nothing at all. The measurement baseline.
    Off,
}

/// What we actually do about it. Separate from [`GpuProfile`] because `Auto` resolves to
/// different policies on different hardware, and because the policy is what the tests assert on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Policy {
    /// Touch nothing. Correct on AMD and Intel, where the DMABuf renderer works.
    Nothing,
    /// Keep the DMABuf renderer, but disable NVIDIA's explicit sync. Accelerated and stable.
    NvidiaExplicitSyncOff,
    /// Disable the DMABuf renderer outright. Costs the accelerated compositing path.
    DisableDmabuf,
}

/// The facts the policy is derived from. Passed in rather than read inside, so the decision is
/// testable on a machine with no GPU at all.
#[derive(Debug, Clone, Default)]
struct GraphicsEnvironment {
    /// DRM driver names, e.g. `["nvidia", "i915"]`.
    gpu_drivers: Vec<String>,
    /// How many launches in a row failed to survive startup. See [`startup_state_path`].
    consecutive_failures: u32,
}

/// Failed launches tolerated before giving up on the accelerated path.
///
/// A count rather than a flag, because a single failure is not good evidence. The process can die
/// young for reasons that have nothing to do with rendering — the user closing a mistakenly
/// launched app, a `kill`, an OOM, a panic elsewhere in startup — and a flag would read all of
/// those as "the GPU path is broken" and impose the 13x compositing penalty on hardware that was
/// never faulty.
///
/// With a count, one spurious failure costs nothing: the next launch retries the fast path and,
/// on surviving, clears the counter. Only a genuinely repeatable failure reaches the threshold.
const ESCALATE_AFTER: u32 = 2;

impl GraphicsEnvironment {
    fn has_nvidia(&self) -> bool {
        self.gpu_drivers.iter().any(|driver| driver == "nvidia")
    }
}

impl GpuProfile {
    /// Parse the `OFM_GPU_PROFILE` value. Unrecognised values fall back to [`GpuProfile::Auto`]
    /// so a typo degrades to the supported path rather than to no workaround at all.
    fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "safe" => Self::Safe,
            "off" | "none" => Self::Off,
            _ => Self::Auto,
        }
    }
}

/// Decide what to do. The whole policy, in one readable place.
fn policy_for(profile: GpuProfile, env: &GraphicsEnvironment) -> Policy {
    match profile {
        GpuProfile::Off => Policy::Nothing,
        GpuProfile::Safe => Policy::DisableDmabuf,
        // Repeated failures to survive startup are evidence the accelerated path does not work
        // here, whatever the hardware claims. Drop to the configuration that always starts.
        GpuProfile::Auto if env.consecutive_failures >= ESCALATE_AFTER => Policy::DisableDmabuf,
        GpuProfile::Auto if env.has_nvidia() => Policy::NvidiaExplicitSyncOff,
        GpuProfile::Auto => Policy::Nothing,
    }
}

/// Whether this launch should be counted if it fails to survive startup.
///
/// Only `auto` gets to fall back, and only when it is attempting a path that might not start.
/// Two cases must stay out of it:
///
/// - `off` and `safe` are explicit user choices. `off` in particular is the measurement baseline
///   and is *expected* to crash on this hardware; letting it record a failure would push the next
///   `auto` launch onto the slow path because of a deliberate experiment.
/// - `auto` that already resolved to `DisableDmabuf` **is** the fallback, so there is nothing
///   further to fall back to. Crucially this also means the fallback never touches the counter,
///   so it cannot erase the evidence that put it there — an earlier version cleared the marker on
///   every successful launch, which made a permanently broken machine alternate crash/works/crash
///   forever instead of settling on the path that works.
fn should_track_startup(profile: GpuProfile, policy: Policy) -> bool {
    profile == GpuProfile::Auto && policy != Policy::DisableDmabuf
}

/// Whether this launch records a startup attempt, and later clears it.
///
/// A headless (`--no-gui`) run never presents a window, so it proves nothing about rendering: it
/// must not clear the record a real GUI crash left (that would erase the evidence the fallback
/// counts), and it must not add one of its own.
fn tracks_this_launch(headless: bool, profile: GpuProfile, policy: Policy) -> bool {
    !headless && should_track_startup(profile, policy)
}

fn vars_for(policy: Policy) -> &'static [(&'static str, &'static str)] {
    match policy {
        Policy::Nothing => &[],
        Policy::NvidiaExplicitSyncOff => &[("__NV_DISABLE_EXPLICIT_SYNC", "1")],
        Policy::DisableDmabuf => &[("WEBKIT_DISABLE_DMABUF_RENDERER", "1")],
    }
}

/// The variables that should actually be set, given what the environment already defines.
///
/// A variable the user set themselves is never overridden — an explicit
/// `WEBKIT_DISABLE_DMABUF_RENDERER=0` has to survive, because it is WebKitGTK's own documented
/// way to opt back into the accelerated path (it compares the value against the string `0`).
fn vars_to_set(
    profile: GpuProfile,
    env: &GraphicsEnvironment,
    already_set: impl Fn(&str) -> bool,
) -> Vec<(&'static str, &'static str)> {
    vars_for(policy_for(profile, env))
        .iter()
        .filter(|(name, _)| !already_set(name))
        .copied()
        .collect()
}

/// DRM driver names for every card the kernel knows about.
///
/// Reads `/sys/class/drm/card*/device/uevent`, which is plain text and always readable. Any
/// failure yields an empty list, which resolves to "change nothing" — the safe direction.
fn detect_gpu_drivers() -> Vec<String> {
    let mut drivers = Vec::new();
    let Ok(entries) = std::fs::read_dir("/sys/class/drm") else {
        return drivers;
    };

    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        // `card0`, but not `card0-HDMI-A-1` (a connector) or `renderD128`.
        if !name.starts_with("card") || name.contains('-') {
            continue;
        }
        let Ok(uevent) = std::fs::read_to_string(entry.path().join("device/uevent")) else {
            continue;
        };
        for line in uevent.lines() {
            if let Some(driver) = line.strip_prefix("DRIVER=") {
                let driver = driver.trim().to_owned();
                if !drivers.contains(&driver) {
                    drivers.push(driver);
                }
            }
        }
    }
    drivers
}

/// Counter file recording consecutive launches that did not survive startup.
///
/// Incremented before the webview exists and deleted once the app has been alive long enough to
/// have rendered. A launch that dies the way the NVIDIA failures do — quickly, before anything is
/// painted — leaves the increment behind for the next launch to see.
///
/// Deleting this file by hand retries the accelerated path immediately; an app upgrade does the
/// same thing automatically (see [`read_consecutive_failures`]).
fn startup_state_path() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".cache")))?;
    Some(base.join("openfootmanager").join("startup-failures"))
}

/// The file's contents: the app version that recorded the failures, the pid that wrote them, and
/// the count.
///
/// Stamping the version is what stops an escalation being permanent. Once the counter reaches
/// the threshold the fallback is chosen, and the fallback deliberately never touches the counter
/// — that is what keeps a genuinely broken machine from oscillating. But it also means nothing
/// ever clears it, so two unlucky launches (a mistaken double-click, an unrelated startup crash)
/// would pin a perfectly healthy machine to CPU compositing forever, with no route back that a
/// player would ever find.
///
/// A version stamp bounds that: any upgrade is a plausible reason for the accelerated path to
/// behave differently, so a new version starts from zero and re-earns the verdict. The cost of a
/// wrong escalation becomes "until the next update" instead of "forever".
/// The pid makes the record unique to this launch, which is what lets `watch_startup` tell its own
/// record apart from another instance's. Comparing contents alone is not enough: two launches
/// started together write byte-identical text, so a survivor would happily delete the record left
/// by the one that actually crashed — erasing the very evidence the fallback depends on.
fn format_state(failures: u32) -> String {
    format!(
        "{} {} {}",
        env!("CARGO_PKG_VERSION"),
        std::process::id(),
        failures
    )
}

fn parse_state(raw: &str) -> u32 {
    let mut parts = raw.split_whitespace();
    match (parts.next(), parts.next(), parts.next()) {
        // Written by a different version: the verdict was about different code, so start over.
        (Some(env!("CARGO_PKG_VERSION")), Some(_pid), Some(count)) => count.parse().unwrap_or(0),
        _ => 0,
    }
}

fn read_consecutive_failures() -> u32 {
    startup_state_path()
        .and_then(|path| std::fs::read_to_string(path).ok())
        .map(|raw| parse_state(&raw))
        .unwrap_or(0)
}

/// How long the app must stay up before a launch counts as successful.
///
/// The failures this guards against kill the process in well under a second, so this only needs
/// to clear that by a wide margin — not to be long enough for a human to finish anything. A quit
/// inside the window costs one increment, which the next successful launch clears.
const STARTUP_GRACE: std::time::Duration = std::time::Duration::from_secs(8);

/// Exactly what this launch wrote to the state file, or `None` if it wrote nothing.
///
/// `watch_startup` clears the counter only when the file still holds this — a cheap ownership
/// check, made meaningful by the pid in [`format_state`].
///
/// This is not a lock, and the read-modify-write is still not atomic: two launches racing can both
/// read the same count and one increment is lost. That is the mild failure — escalation is delayed
/// by one launch and the next real failure still reaches the threshold. The severe failure, a
/// survivor deleting a crashed instance's record so the crash is never counted at all, is what the
/// ownership check removes.
///
/// **Replace this with a lock or a compare-and-swap** as soon as the exact count starts to matter:
/// if escalation ever has to happen on precisely the Nth failure, if `ESCALATE_AFTER` is raised far
/// enough that a lost increment meaningfully delays recovery, or if the app stops being a
/// single-player desktop game that is launched once at a time. Until then a dropped increment costs
/// one extra launch on the fast path and nothing else, which is cheaper than the machinery to
/// prevent it.
static WROTE: OnceLock<String> = OnceLock::new();

/// The record this launch will write, decided by `configure_graphics` and held back until
/// `record_startup_attempt`. Empty for a launch that tracks nothing.
static PENDING: OnceLock<String> = OnceLock::new();

/// Apply the rendering policy for this machine.
///
/// Must be called before Tauri builds the webview — WebKitGTK and the NVIDIA driver read these
/// variables when the web process starts, so setting them later has no effect.
///
/// This sets the environment and decides what to record; it writes **nothing** to disk. The record
/// is [`record_startup_attempt`]'s job, once the single-instance check has accepted the launch: a
/// second launch is stopped by that check before `watch_startup` can run, so whatever it wrote
/// would never be cleared, and two double-clicks while the game runs would push the next real
/// launch onto CPU compositing.
pub fn configure_graphics(headless: bool) {
    let raw = std::env::var("OFM_GPU_PROFILE").unwrap_or_default();
    let profile = GpuProfile::parse(&raw);

    let env = GraphicsEnvironment {
        gpu_drivers: detect_gpu_drivers(),
        consecutive_failures: read_consecutive_failures(),
    };

    let policy = policy_for(profile, &env);
    // `var_os`, not `var`: a variable set to a non-UTF-8 value is still set, and overriding it
    // would contradict the promise that a user's own choice always wins.
    let to_set = vars_to_set(profile, &env, |name| std::env::var_os(name).is_some());
    for (name, value) in &to_set {
        std::env::set_var(name, value);
    }

    let tracking = tracks_this_launch(headless, profile, policy);

    let mut decision = format!(
        "Linux graphics: profile={profile:?} policy={policy:?} gpus={:?} (OFM_GPU_PROFILE={}), set {to_set:?}",
        env.gpu_drivers,
        if raw.is_empty() { "<unset>" } else { &raw },
    );
    if policy == Policy::DisableDmabuf && profile == GpuProfile::Auto {
        decision.push_str(&format!(
            " — {} launches in a row failed to survive startup, so the conservative path was \
             chosen. It will retry by itself after the next update, or delete {} to retry now; \
             see docs/LINUX_GRAPHICS.md",
            env.consecutive_failures,
            startup_state_path()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "the startup-failures file".to_owned()),
        ));
    }
    let _ = DECISION.set(decision);

    if tracking {
        // Saturating is defence in depth rather than a live fix: any count at or above
        // ESCALATE_AFTER resolves to the fallback, which is not tracked, so only 0 and 1 can
        // reach here today. It costs nothing and survives someone raising the threshold.
        // `configure_graphics` runs once per process; if it ever ran twice the first record wins.
        PENDING.get_or_init(|| format_state(env.consecutive_failures.saturating_add(1)));
    }
}

/// Write the startup record `configure_graphics` decided on, if this launch tracks one.
///
/// Pessimistic: record the failure up front and let a launch that survives take it back. The
/// alternative — writing on the way down — cannot work, because the failures this guards against
/// kill the process without unwinding.
///
/// Call it once the single-instance check has accepted the launch and before the webview exists
/// (Tauri builds the plugins before it creates the windows, so a plugin's setup is the place; see
/// `platform::startup_attempt_plugin`).
pub fn record_startup_attempt() {
    let Some(contents) = PENDING.get() else {
        return;
    };
    let Some(path) = startup_state_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if std::fs::write(&path, contents).is_ok() {
        WROTE.get_or_init(|| contents.clone());
    }
}

/// Report the rendering decision and clear the startup marker once the app has clearly survived.
///
/// Call from Tauri's `setup` hook — by then there is a logger, and reaching this point at all is
/// most of the evidence that the chosen path works.
pub fn watch_startup() {
    match DECISION.get() {
        Some(decision) => log::info!("{decision}"),
        None => log::warn!("Linux graphics policy was never configured"),
    }

    // Only a launch that recorded an attempt may clear it. A launch that already fell back to the
    // conservative path wrote nothing, and must not delete the evidence that sent it there — the
    // next launch would otherwise retry the path that just failed, forever.
    let Some(ours) = WROTE.get().cloned() else {
        return;
    };
    let Some(path) = startup_state_path() else {
        return;
    };

    std::thread::spawn(move || {
        std::thread::sleep(STARTUP_GRACE);
        // Clear only our own record. If another instance has written since, the file is now its
        // attempt to account for, and deleting it would hide a crash that really happened.
        match std::fs::read_to_string(&path) {
            Ok(current) if current == ours => {
                let _ = std::fs::remove_file(&path);
            }
            _ => {}
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Serialises the tests that point `XDG_CACHE_HOME` at a folder of their own.
    static CACHE_ENV: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// Given a first launch whose cache folder belongs to the test
    /// When the graphics are configured, and only afterwards the app is built with the startup
    ///      attempt plugin (a duplicate launch is stopped by the single-instance check before
    ///      that plugin is set up, and never gets that far)
    /// Then configuring writes nothing, and building the app writes this launch's record: one
    ///      failure.
    #[test]
    fn a_launch_is_recorded_only_once_it_is_accepted() {
        let _guard = CACHE_ENV
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let cache = std::env::temp_dir().join(format!("ofm-graphics-{}", std::process::id()));
        let previous = std::env::var_os("XDG_CACHE_HOME");
        let previous_profile = std::env::var_os("OFM_GPU_PROFILE");
        std::env::set_var("XDG_CACHE_HOME", &cache);
        std::env::remove_var("OFM_GPU_PROFILE");
        let record = cache.join("openfootmanager").join("startup-failures");

        configure_graphics(false);
        let written_by_configuring = record.exists();
        tauri::test::mock_builder()
            .plugin(crate::platform::startup_attempt_plugin())
            .build(tauri::test::mock_context(tauri::test::noop_assets()))
            .expect("a mock app");
        let written_by_recording = std::fs::read_to_string(&record).ok();

        match previous {
            Some(value) => std::env::set_var("XDG_CACHE_HOME", value),
            None => std::env::remove_var("XDG_CACHE_HOME"),
        }
        if let Some(value) = previous_profile {
            std::env::set_var("OFM_GPU_PROFILE", value);
        }
        let _ = std::fs::remove_dir_all(&cache);

        assert!(
            !written_by_configuring,
            "configuring the graphics must not record an attempt"
        );
        assert_eq!(written_by_recording, Some(format_state(1)));
    }

    /// Given a headless run on a machine whose policy would otherwise track the launch
    /// When the launch decides whether to record and clear a startup attempt
    /// Then it does neither, so it cannot erase a GUI crash's evidence; a GUI run is unchanged.
    #[test]
    fn a_headless_run_leaves_the_startup_record_alone() {
        assert!(!tracks_this_launch(true, GpuProfile::Auto, Policy::Nothing));
        assert!(tracks_this_launch(false, GpuProfile::Auto, Policy::Nothing));
        assert!(!tracks_this_launch(
            false,
            GpuProfile::Auto,
            Policy::DisableDmabuf
        ));
    }

    fn nothing_set(_: &str) -> bool {
        false
    }

    fn env_with(drivers: &[&str]) -> GraphicsEnvironment {
        GraphicsEnvironment {
            gpu_drivers: drivers.iter().map(|d| (*d).to_owned()).collect(),
            consecutive_failures: 0,
        }
    }

    fn env_failing(drivers: &[&str], failures: u32) -> GraphicsEnvironment {
        GraphicsEnvironment {
            consecutive_failures: failures,
            ..env_with(drivers)
        }
    }

    /// Replays consecutive launches, returning the policy each one chose.
    ///
    /// `survives` decides whether a launch lives long enough to clear the counter, which is the
    /// only way to exercise the interaction between escalation and reset.
    ///
    /// Caveat worth knowing before trusting a green run: this models the counter bookkeeping that
    /// `configure_graphics` and `watch_startup` perform, rather than calling them — they touch
    /// the real filesystem and process environment. It pins the *decision sequence*, so a change
    /// to when the counter is written could drift from this model and still pass. Keep the two in
    /// step by hand.
    fn replay(launches: usize, survives: impl Fn(Policy) -> bool) -> Vec<Policy> {
        let mut failures = 0;
        let mut chosen = Vec::new();
        for _ in 0..launches {
            let env = env_failing(&["nvidia"], failures);
            let policy = policy_for(GpuProfile::Auto, &env);
            let tracking = should_track_startup(GpuProfile::Auto, policy);
            if tracking {
                failures += 1; // written up front, before the webview exists
            }
            if survives(policy) && tracking {
                failures = 0; // the launch lived; take the increment back
            }
            chosen.push(policy);
        }
        chosen
    }

    #[test]
    fn parses_the_documented_profile_names() {
        assert_eq!(GpuProfile::parse("auto"), GpuProfile::Auto);
        assert_eq!(GpuProfile::parse("safe"), GpuProfile::Safe);
        assert_eq!(GpuProfile::parse("off"), GpuProfile::Off);
    }

    #[test]
    fn profile_names_are_case_and_whitespace_insensitive() {
        assert_eq!(GpuProfile::parse("  SAFE "), GpuProfile::Safe);
        assert_eq!(GpuProfile::parse("Off"), GpuProfile::Off);
    }

    #[test]
    fn unknown_profile_falls_back_to_auto() {
        assert_eq!(GpuProfile::parse("banana"), GpuProfile::Auto);
        assert_eq!(GpuProfile::parse(""), GpuProfile::Auto);
    }

    #[test]
    fn nvidia_gets_the_accelerated_workaround() {
        // The measured win: 17ms per composited frame instead of 224ms.
        assert_eq!(
            vars_to_set(GpuProfile::Auto, &env_with(&["nvidia"]), nothing_set),
            vec![("__NV_DISABLE_EXPLICIT_SYNC", "1")]
        );
    }

    #[test]
    fn optimus_laptops_count_as_nvidia() {
        // The reference machine is Intel + NVIDIA. Order must not matter.
        assert_eq!(
            policy_for(GpuProfile::Auto, &env_with(&["i915", "nvidia"])),
            Policy::NvidiaExplicitSyncOff
        );
        assert_eq!(
            policy_for(GpuProfile::Auto, &env_with(&["nvidia", "i915"])),
            Policy::NvidiaExplicitSyncOff
        );
    }

    #[test]
    fn amd_and_intel_machines_are_left_alone() {
        // These never had the bug, and previously every one of them was pushed onto CPU
        // compositing by the blanket workaround.
        for drivers in [&["amdgpu"][..], &["i915"][..], &["nouveau"][..]] {
            assert!(
                vars_to_set(GpuProfile::Auto, &env_with(drivers), nothing_set).is_empty(),
                "expected no variables for {drivers:?}"
            );
        }
    }

    #[test]
    fn undetectable_hardware_changes_nothing() {
        // detect_gpu_drivers() returns empty on any read failure; that must not be read as
        // "NVIDIA" nor trigger the slow path.
        assert_eq!(
            policy_for(GpuProfile::Auto, &GraphicsEnvironment::default()),
            Policy::Nothing
        );
    }

    #[test]
    fn one_failure_is_not_enough_to_give_up_the_fast_path() {
        // A process can die young for reasons that have nothing to do with rendering. Treating a
        // single failure as proof would impose the 13x compositing penalty on healthy hardware.
        let env = env_failing(&["nvidia"], 1);
        assert_eq!(
            policy_for(GpuProfile::Auto, &env),
            Policy::NvidiaExplicitSyncOff
        );
    }

    #[test]
    fn repeated_failures_drop_to_the_conservative_path() {
        let env = env_failing(&["nvidia"], ESCALATE_AFTER);
        assert_eq!(policy_for(GpuProfile::Auto, &env), Policy::DisableDmabuf);
        assert_eq!(
            vars_to_set(GpuProfile::Auto, &env, nothing_set),
            vec![("WEBKIT_DISABLE_DMABUF_RENDERER", "1")]
        );
    }

    #[test]
    fn a_permanently_broken_machine_settles_instead_of_alternating() {
        // The bug this guards: the fallback used to clear the counter when it survived, so the
        // next launch retried the path that had just crashed. Users saw crash / works / crash /
        // works forever. The fallback must stay put once chosen.
        let chosen = replay(6, |policy| policy == Policy::DisableDmabuf);
        assert_eq!(
            chosen,
            vec![
                Policy::NvidiaExplicitSyncOff, // crashes
                Policy::NvidiaExplicitSyncOff, // crashes again — now we believe it
                Policy::DisableDmabuf,
                Policy::DisableDmabuf,
                Policy::DisableDmabuf,
                Policy::DisableDmabuf,
            ],
        );
    }

    #[test]
    fn healthy_hardware_never_degrades_however_often_it_is_relaunched() {
        // Every launch survives, so the counter is taken back each time and the fast path is
        // kept indefinitely.
        let chosen = replay(6, |_| true);
        assert!(chosen.iter().all(|p| *p == Policy::NvidiaExplicitSyncOff));
    }

    #[test]
    fn a_single_quick_quit_costs_nothing() {
        // Closing a mistakenly launched app leaves one increment behind. The next launch must
        // still take the fast path, and on surviving must clear it.
        let mut failures = 1; // the quick quit
        let env = env_failing(&["nvidia"], failures);
        let policy = policy_for(GpuProfile::Auto, &env);
        assert_eq!(policy, Policy::NvidiaExplicitSyncOff);
        failures += 1;
        if should_track_startup(GpuProfile::Auto, policy) {
            failures = 0; // survives
        }
        assert_eq!(failures, 0);
    }

    #[test]
    fn an_escalation_does_not_outlive_the_version_that_earned_it() {
        // Without this the fallback is permanent: once escalated, `auto` resolves to
        // DisableDmabuf, which is not tracked, so nothing ever writes or clears the counter
        // again. Two unlucky launches would pin a healthy machine to CPU compositing forever,
        // with no route back a player would find. An upgrade re-earns the verdict.
        let stamped = format_state(ESCALATE_AFTER);
        assert_eq!(parse_state(&stamped), ESCALATE_AFTER);

        let from_an_older_build = format!("0.0.1-old {ESCALATE_AFTER}");
        assert_eq!(parse_state(&from_an_older_build), 0);
    }

    #[test]
    fn a_launchs_record_is_distinguishable_from_another_launchs() {
        // Without the pid, two instances started together write byte-identical text, and the one
        // that survives deletes the record belonging to the one that crashed — so the crash is
        // never counted and the fallback never engages. The count must still be readable.
        let ours = format_state(1);
        let theirs = format!(
            "{} {} {}",
            env!("CARGO_PKG_VERSION"),
            std::process::id() + 1,
            1
        );

        assert_ne!(ours, theirs, "records from two launches must not collide");
        assert_eq!(parse_state(&ours), 1);
        assert_eq!(
            parse_state(&theirs),
            1,
            "any launch's count is still readable"
        );
    }

    #[test]
    fn unreadable_state_counts_as_no_failures() {
        // Fail toward the fast path: a corrupt or truncated file must not strand anyone on the
        // slow one, and must not panic.
        // Includes the two-field shape written before the pid was added, so an upgrade over a
        // pre-existing file starts clean rather than misreading the pid as a count.
        for raw in [
            "",
            "   ",
            "garbage",
            "1.2.3",
            "not a version 4",
            "\0",
            concat!(env!("CARGO_PKG_VERSION"), " 2"),
        ] {
            assert_eq!(parse_state(raw), 0, "input: {raw:?}");
        }
    }

    #[test]
    fn an_absurd_counter_still_resolves_to_the_fallback() {
        // The file is user-writable, so a huge value has to be handled. It round-trips, and it
        // reaches the fallback rather than the increment — which is why the saturating add is
        // defence in depth rather than the thing preventing an overflow panic.
        let raw = format_state(u32::MAX);
        assert_eq!(parse_state(&raw), u32::MAX);

        let env = env_failing(&["nvidia"], u32::MAX);
        assert_eq!(policy_for(GpuProfile::Auto, &env), Policy::DisableDmabuf);
        assert!(!should_track_startup(
            GpuProfile::Auto,
            Policy::DisableDmabuf
        ));
    }

    #[test]
    fn explicit_profiles_ignore_the_failure_counter() {
        // `off` is the measurement baseline and must stay inert, or the matrix silently
        // measures the fallback instead of the row it claims to.
        let env = env_failing(&["nvidia"], 99);
        assert_eq!(policy_for(GpuProfile::Off, &env), Policy::Nothing);
        assert_eq!(policy_for(GpuProfile::Safe, &env), Policy::DisableDmabuf);
    }

    #[test]
    fn safe_profile_still_means_what_the_app_used_to_do() {
        assert_eq!(
            vars_to_set(GpuProfile::Safe, &env_with(&["nvidia"]), nothing_set),
            vec![("WEBKIT_DISABLE_DMABUF_RENDERER", "1")]
        );
    }

    #[test]
    fn off_sets_nothing_at_all() {
        assert!(vars_to_set(GpuProfile::Off, &env_with(&["nvidia"]), nothing_set).is_empty());
    }

    #[test]
    fn only_auto_records_a_startup_attempt() {
        // `off` is expected to crash on NVIDIA -- it is the measurement baseline. If it planted
        // the marker, running the benchmark matrix would force the next `auto` launch onto the
        // slow path because of a deliberate experiment.
        assert!(!should_track_startup(GpuProfile::Off, Policy::Nothing));
        assert!(!should_track_startup(
            GpuProfile::Safe,
            Policy::DisableDmabuf
        ));
    }

    #[test]
    fn the_fallback_path_does_not_track_itself() {
        // Nothing left to fall back to, so recording a failure would achieve nothing.
        assert!(!should_track_startup(
            GpuProfile::Auto,
            Policy::DisableDmabuf
        ));
    }

    #[test]
    fn auto_tracks_the_paths_that_might_not_start() {
        assert!(should_track_startup(
            GpuProfile::Auto,
            Policy::NvidiaExplicitSyncOff
        ));
        assert!(should_track_startup(GpuProfile::Auto, Policy::Nothing));
    }

    #[test]
    fn a_user_set_variable_is_never_overridden() {
        let already = |name: &str| name == "__NV_DISABLE_EXPLICIT_SYNC";
        assert!(vars_to_set(GpuProfile::Auto, &env_with(&["nvidia"]), already).is_empty());
    }
}
