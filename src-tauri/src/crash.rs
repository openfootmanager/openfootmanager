//! Recording a Rust panic so that something survives it.
//!
//! Before this existed a panic in the backend produced the default message on stderr and nothing
//! else: no log line, because the log plugin never sees a panic, and no file, so the next launch
//! had no idea the previous one had died. A player whose game vanished could only report that it
//! vanished, and the logs they attached ended at the last thing that went *right*.
//!
//! Two pieces. The hook writes `last-crash.json` into the app's data directory ([`crash_file_in`])
//! and mirrors the panic into the log file; the next launch reports and clears it. Keeping the crash in its own file rather than
//! relying on the log alone means the next launch can *find* it without parsing 5 MB of text.

use std::panic::PanicHookInfo;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::report::redact::Redactor;

/// What a panic left behind.
///
/// Every field carries `#[serde(default)]` for the same reason save files do: a crash file written
/// by an older build must still parse, and the one moment we must not fail to read it is while
/// reporting that the app already failed once.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrashRecord {
    #[serde(default)]
    pub app_version: String,
    #[serde(default)]
    pub occurred_at: String,
    #[serde(default)]
    pub thread: String,
    #[serde(default)]
    pub location: String,
    #[serde(default)]
    pub message: String,
    #[serde(default)]
    pub backtrace: String,
    /// Channel, commit, build date and display version, at the top level of the file beside
    /// `app_version`. A record written before #1487 has none and reads them as unknown.
    #[serde(flatten)]
    pub build: crate::build_info::BuildIdentity,
}

impl CrashRecord {
    /// One line, for the log file. It names the source location, so a report is prefilled from
    /// [`CrashNotice`] instead.
    pub fn summary(&self) -> String {
        format!(
            "{} (thread `{}` at {}, version {})",
            self.message, self.thread, self.location, self.app_version
        )
    }
}

/// Where the hook writes.
///
/// A `OnceLock` because the hook has to be installed before Tauri builds — a panic during plugin
/// setup is exactly the kind we most want to catch — but the app data directory is only resolvable
/// once the app handle exists. Until it is set the hook still logs; it just has nowhere durable to
/// write, which is the right trade against not being installed at all.
static CRASH_FILE: OnceLock<PathBuf> = OnceLock::new();

pub fn crash_file_in(app_data_dir: &Path) -> PathBuf {
    app_data_dir.join("last-crash.json")
}

/// Point the already-installed hook at a real file. Ignored if called twice.
pub fn set_crash_file(path: PathBuf) {
    let _ = CRASH_FILE.set(path);
}

fn build_record(
    message: String,
    location: String,
    thread: String,
    backtrace: String,
) -> CrashRecord {
    CrashRecord {
        app_version: env!("CARGO_PKG_VERSION").to_owned(),
        occurred_at: domain::date::Moment::from(std::time::SystemTime::now()).to_rfc3339_offset(),
        thread,
        location,
        message,
        backtrace,
        build: crate::build_info::build_identity(),
    }
}

/// A panic payload is `Box<dyn Any>`; in practice it is one of these two, and anything else is
/// reported as such rather than silently becoming an empty string.
fn payload_message(info: &PanicHookInfo<'_>) -> String {
    let payload = info.payload();
    if let Some(text) = payload.downcast_ref::<&str>() {
        (*text).to_owned()
    } else if let Some(text) = payload.downcast_ref::<String>() {
        text.clone()
    } else {
        "panic with a non-string payload".to_owned()
    }
}

fn record_from(info: &PanicHookInfo<'_>) -> CrashRecord {
    let location = info
        .location()
        .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
        .unwrap_or_else(|| "unknown".to_owned());
    let thread = std::thread::current()
        .name()
        .unwrap_or("unnamed")
        .to_owned();
    build_record(
        payload_message(info),
        location,
        thread,
        // `force_capture`, not `capture`: the latter is a no-op unless the player happens to
        // have set RUST_BACKTRACE, which no player ever has. The release profile sets
        // `strip = "debuginfo"`, which keeps the symbol table — so this comes back with function
        // names, though without file and line numbers.
        std::backtrace::Backtrace::force_capture().to_string(),
    )
}

fn write_record(path: &Path, record: &CrashRecord) -> std::io::Result<()> {
    // Beside the target and then renamed, rather than straight over the top. `fs::write` truncates
    // first, so a process that dies partway through this — which is not far-fetched, given what
    // has just happened to it — used to leave a `last-crash.json` that exists, parses as nothing,
    // and makes the next launch believe it has a crash record when it has half of one.
    crate::atomic_file::write_json(path, record)
}

/// Install the hook. Safe to call once, early, before anything else can panic.
pub fn install_panic_hook() {
    install_panic_hook_logging_to(log_crash);
}

/// The log file's copy of the panic: what a player attaches when they have nothing else.
fn log_crash(line: &str) {
    log::error!("{line}");
}

/// [`install_panic_hook`], with the log line handed to `log_line`: the `log` crate takes one logger
/// per process, so a test cannot install its own beside the app's to see the line written.
fn install_panic_hook_logging_to(log_line: fn(&str)) {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let record = record_from(info);

        // The file first, the log second, and the order is load-bearing. The logger formats its
        // arguments *inside* its own stream lock, so a panic raised while a log line is being
        // formatted arrives here with that lock already held by this thread — and the log line
        // below then blocks on it forever. Writing the record first means the evidence survives
        // even in that case; a crash that hangs is bad, a crash that hangs having recorded nothing
        // is the failure this module exists to prevent.
        if let Some(path) = CRASH_FILE.get() {
            if let Err(error) = write_record(path, &record) {
                // Deliberately not `log::error!`: see below — this is the one path where the
                // logger may be the thing that is stuck.
                eprintln!("[crash] could not write {}: {error}", path.display());
            }
        }

        // Chain rather than replace, and do it here rather than last: the default hook's stderr
        // output is what a developer running `cargo tauri dev` actually reads. Leaving it until
        // after the log line below meant that in the deadlock this comment describes — the
        // one case where the ordering matters at all — stderr never printed a thing.
        previous(info);

        log_line(&format!(
            "[crash] {}\n{}",
            record.summary(),
            record.backtrace
        ));
    }));
}

/// The crash the previous launch left, held for as long as this process runs.
///
/// `take_previous_crash` deletes the file it reads — it has to, or the same crash is reported on
/// every launch forever. But the bug report is filed *later in the same session*, and it used to
/// look for that file, so the row it shows for "a crash from your last session" could never appear
/// for an actual crash. Keeping the record in managed state is what closes that gap: the file is
/// still cleared exactly once, and the evidence still reaches the report.
pub struct PreviousCrash(pub Option<CrashRecord>);

impl PreviousCrash {
    /// The record as the bundle stores it, or `None` when the last run ended cleanly.
    pub fn as_json(&self) -> Option<String> {
        self.0
            .as_ref()
            .and_then(|record| serde_json::to_string_pretty(record).ok())
    }
}

/// How much of a panic message the notice carries, in characters. The message has no limit of its
/// own (a failed `assert_eq!` prints both of its values), and this is text the player reads and
/// edits in a form.
const NOTICE_MESSAGE_MAX_CHARS: usize = 1_000;

/// What the launch prompt needs to say that the last session crashed, and what the report it
/// opens is prefilled with (#569).
///
/// The prompt itself shows only the date and the version. No location and no backtrace: the full
/// record goes into the report bundle, redacted, if the player chooses to report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
pub struct CrashNotice {
    pub occurred_at: String,
    pub app_version: String,
    /// The start of the panic message, through the redactor the report bundle uses, because the
    /// prefill reaches the GitHub form: no home folder, account name or computer name.
    pub message: String,
}

/// Read and dismissed as two separate
/// calls rather than one "take", because React runs effects twice in development, and a take
/// consumed by the discarded first run would leave the prompt invisible to the one person
/// checking that it works.
#[derive(Debug, Default)]
pub struct CrashPromptDismissed(AtomicBool);

impl CrashPromptDismissed {
    pub fn dismiss(&self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

pub fn pending_notice(
    previous: &PreviousCrash,
    dismissed: &CrashPromptDismissed,
    redactor: &Redactor,
) -> Option<CrashNotice> {
    if dismissed.0.load(Ordering::SeqCst) {
        return None;
    }
    previous.0.as_ref().map(|record| CrashNotice {
        occurred_at: record.occurred_at.clone(),
        app_version: record.app_version.clone(),
        // Redacted before it is cut: a name cut in half would no longer be recognised.
        message: excerpt(redactor.apply(record.message.trim())),
    })
}

fn excerpt(message: String) -> String {
    let cut = message.char_indices().nth(NOTICE_MESSAGE_MAX_CHARS);
    match cut {
        Some((end, _)) => format!("{}…", &message[..end]),
        None => message,
    }
}

/// Report and clear a crash left by the previous launch.
///
/// Returns what was found, so a caller can do more than log it — which is what the crash-report
/// prompt will want.
pub fn take_previous_crash(app_data_dir: &Path) -> Option<CrashRecord> {
    let path = crash_file_in(app_data_dir);
    let raw = std::fs::read_to_string(&path).ok()?;
    // Remove it whether or not it parsed: an unreadable crash file that stays put would be
    // re-reported on every launch for the rest of the install's life.
    if let Err(error) = std::fs::remove_file(&path) {
        log::warn!("[crash] could not clear {}: {error}", path.display());
    }
    match serde_json::from_str::<CrashRecord>(&raw) {
        Ok(record) => {
            log::warn!(
                "[crash] previous launch ended in a panic: {}",
                record.summary()
            );
            Some(record)
        }
        Err(error) => {
            log::warn!("[crash] previous crash file was unreadable: {error}");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Given a crash, when the record is built, then it carries a numeric UTC offset.
    #[test]
    fn crash_times_keep_the_numeric_utc_offset() {
        let text = sample().occurred_at;
        assert!(text.ends_with("+00:00"));
        assert!(domain::date::Moment::parse_rfc3339(&text).is_some());
    }

    fn sample() -> CrashRecord {
        build_record(
            "something exploded".to_owned(),
            "src/lib.rs:10:5".to_owned(),
            "main".to_owned(),
            "0: frame".to_owned(),
        )
    }

    #[test]
    fn stamps_the_version_and_a_timestamp() {
        let record = sample();
        assert_eq!(record.app_version, env!("CARGO_PKG_VERSION"));
        assert!(
            record.occurred_at.contains('T'),
            "expected an RFC 3339 timestamp, got {:?}",
            record.occurred_at
        );
    }

    /// Given a panic in this build
    /// When its crash record is written
    /// Then the file names the build's channel, commit, date and display version beside the
    ///      semver, so a crash from a nightly says which nightly.
    #[test]
    fn the_crash_record_names_the_build() {
        let json: serde_json::Value = serde_json::to_value(sample()).expect("serialises");
        let build = crate::build_info::build_identity();

        assert_eq!(json["app_version"], env!("CARGO_PKG_VERSION"));
        assert!(!build.channel.is_empty());
        assert_eq!(json["channel"], build.channel.as_str());
        assert_eq!(json["display_version"], build.display_version.as_str());
        assert_eq!(json["commit"], serde_json::json!(build.commit));
        assert_eq!(json["build_date"], serde_json::json!(build.build_date));
    }

    /// Given a crash record written by a build from before #1487, which names no build
    /// When it is read on the next launch
    /// Then it still reads, with the build unknown.
    #[test]
    fn a_crash_record_from_before_the_build_identity_still_reads() {
        let old = r#"{"app_version":"0.3.0","occurred_at":"2026-11-01T10:00:00+00:00","thread":"main","location":"src/lib.rs:1:1","message":"boom","backtrace":""}"#;

        let parsed: CrashRecord = serde_json::from_str(old).expect("an old record reads");

        assert_eq!(parsed.app_version, "0.3.0");
        assert_eq!(parsed.build, crate::build_info::BuildIdentity::default());
    }

    #[test]
    fn summary_names_the_message_thread_and_location() {
        let summary = sample().summary();
        assert!(summary.contains("something exploded"), "{summary}");
        assert!(summary.contains("main"), "{summary}");
        assert!(summary.contains("src/lib.rs:10:5"), "{summary}");
    }

    #[test]
    fn round_trips_through_the_file() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = crash_file_in(dir.path());
        let record = sample();

        write_record(&path, &record).expect("write");
        let raw = std::fs::read_to_string(&path).expect("read");
        let parsed: CrashRecord = serde_json::from_str(&raw).expect("parse");

        assert_eq!(parsed, record);
    }

    #[test]
    fn never_creates_the_crash_file_it_cannot_fill() {
        // `fs::write` truncates the destination before writing a byte, so a process that died
        // partway through — not far-fetched, given what has just happened to it — left a
        // `last-crash.json` that exists and parses as nothing, and the next launch believed it had
        // a crash record when it had half of one.
        //
        // A directory sitting where the scratch file goes is the cheapest way to fail the write
        // after the point `fs::write` would already have created the destination.
        let dir = tempfile::tempdir().expect("temp dir");
        let path = crash_file_in(dir.path());
        std::fs::create_dir_all(path.parent().expect("parent")).expect("parent dir");
        let mut scratch_name = path.file_name().expect("name").to_owned();
        scratch_name.push(".part");
        std::fs::create_dir(path.with_file_name(scratch_name)).expect("blocking dir");

        assert!(write_record(&path, &sample()).is_err());
        assert!(
            !path.exists(),
            "the name must not appear without a record behind it"
        );
    }

    #[test]
    fn reads_a_crash_file_written_before_the_fields_existed() {
        // The compatibility that matters: a file from an older build must not make the reporting
        // path itself fail.
        let dir = tempfile::tempdir().expect("temp dir");
        let path = crash_file_in(dir.path());
        std::fs::write(&path, r#"{"message":"old format"}"#).expect("write");

        let record = take_previous_crash(dir.path()).expect("a record");

        assert_eq!(record.message, "old format");
        assert_eq!(record.backtrace, "");
    }

    #[test]
    fn clears_the_file_so_it_is_reported_once() {
        let dir = tempfile::tempdir().expect("temp dir");
        write_record(&crash_file_in(dir.path()), &sample()).expect("write");

        assert!(take_previous_crash(dir.path()).is_some());
        assert!(
            take_previous_crash(dir.path()).is_none(),
            "a crash must not be reported on every subsequent launch"
        );
    }

    #[test]
    fn clears_an_unreadable_file_too() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = crash_file_in(dir.path());
        std::fs::write(&path, "not json at all").expect("write");

        assert!(take_previous_crash(dir.path()).is_none());
        assert!(
            !path.exists(),
            "a corrupt crash file must not be re-read forever"
        );
    }

    #[test]
    fn a_held_crash_serialises_for_the_bundle() {
        // One instance throughout: `sample()` stamps a fresh timestamp on every call, so
        // comparing against a second one compares two different records.
        let record = sample();
        let held = PreviousCrash(Some(record.clone()));

        let json = held.as_json().expect("a held crash should serialise");

        assert!(json.contains("something exploded"), "{json}");
        assert_eq!(
            serde_json::from_str::<CrashRecord>(&json).expect("round trip"),
            record
        );
    }

    #[test]
    fn a_clean_previous_run_holds_nothing() {
        assert!(PreviousCrash(None).as_json().is_none());
    }

    #[test]
    fn the_record_outlives_the_file_it_came_from() {
        // The whole point: the file is gone after startup, and the record is not.
        let dir = tempfile::tempdir().expect("temp dir");
        write_record(&crash_file_in(dir.path()), &sample()).expect("write");

        let held = PreviousCrash(take_previous_crash(dir.path()));

        assert!(
            !crash_file_in(dir.path()).exists(),
            "the file should be cleared"
        );
        assert!(held.as_json().is_some(), "the record should survive it");
    }

    /// Given a crash held from the previous launch and a prompt not yet answered,
    /// when the frontend asks whether to offer a report,
    /// then it gets when it happened and which version it was — and asking again gives the same.
    #[test]
    fn a_held_crash_is_offered_until_the_player_answers() {
        let record = sample();
        let held = PreviousCrash(Some(record.clone()));
        let dismissed = CrashPromptDismissed::default();

        let redactor = Redactor::new(None, None, None);

        let expected = Some(CrashNotice {
            occurred_at: record.occurred_at.clone(),
            app_version: record.app_version.clone(),
            message: "something exploded".to_owned(),
        });
        assert_eq!(pending_notice(&held, &dismissed, &redactor), expected);
        assert_eq!(pending_notice(&held, &dismissed, &redactor), expected);
    }

    /// Given a panic whose message names the player's home folder, account and computer,
    /// when the frontend asks for the notice it prefills the report with,
    /// then the message keeps what went wrong and carries none of the three (#569).
    #[test]
    fn the_notice_carries_the_panic_message_redacted() {
        let record = build_record(
            "index out of bounds reading /home/alice/.local/share/ofm/saves/a.db as alice on thinkpad-x1"
                .to_owned(),
            "src/lib.rs:10:5".to_owned(),
            "main".to_owned(),
            "0: frame".to_owned(),
        );
        let redactor = Redactor::new(Some("/home/alice"), Some("alice"), Some("thinkpad-x1"));

        let notice = pending_notice(
            &PreviousCrash(Some(record)),
            &CrashPromptDismissed::default(),
            &redactor,
        )
        .expect("a held crash is offered");

        assert!(
            notice.message.contains("index out of bounds"),
            "{}",
            notice.message
        );
        assert!(
            notice.message.contains("~/.local/share/ofm"),
            "{}",
            notice.message
        );
        for identity in ["/home/alice", "alice", "thinkpad-x1"] {
            assert!(
                !notice.message.contains(identity),
                "{identity} leaked: {}",
                notice.message
            );
        }
    }

    fn notice_of(message: &str, redactor: &Redactor) -> CrashNotice {
        let record = CrashRecord {
            message: message.to_owned(),
            ..sample()
        };
        pending_notice(
            &PreviousCrash(Some(record)),
            &CrashPromptDismissed::default(),
            redactor,
        )
        .expect("a held crash is offered")
    }

    /// Given a panic message that quotes the account and the computer before a colon, and has the
    ///       home folder in an `asset://` URL, encoded whole,
    /// when the notice is built,
    /// then it names none of them (#1666 review).
    #[test]
    fn the_notice_hides_a_quoted_name_and_an_encoded_home_folder() {
        let notice = notice_of(
            r#"no profile "alice": "thinkpad-x1": asset://localhost/%2Fhome%2Falice%2Fa.png"#,
            &Redactor::new(Some("/home/alice"), Some("alice"), Some("thinkpad-x1")),
        );

        assert_eq!(
            notice.message,
            r#"no profile "<redacted>": "<redacted>": asset://localhost/~%2Fa.png"#
        );
    }

    /// Given a panic message far longer than anyone reads in a form, in letters of two bytes,
    /// when the notice is built,
    /// then it carries the first thousand characters and a sign that there is more, and the
    ///      bundle still carries the whole message.
    #[test]
    fn a_long_panic_message_is_an_excerpt_in_the_notice_and_whole_in_the_bundle() {
        let message = "é".repeat(5_000);
        let held = PreviousCrash(Some(CrashRecord {
            message: message.clone(),
            ..sample()
        }));

        let notice = pending_notice(
            &held,
            &CrashPromptDismissed::default(),
            &Redactor::new(None, None, None),
        )
        .expect("a held crash is offered");

        assert_eq!(notice.message, format!("{}…", "é".repeat(1_000)));
        assert!(held.as_json().expect("the record").contains(&message));
    }

    /// Given a message with nothing past the thousandth character,
    /// when the notice is built,
    /// then it is carried whole, with no sign that there is more.
    #[test]
    fn a_message_that_just_fits_is_not_cut() {
        let message = "x".repeat(1_000);

        let notice = notice_of(&message, &Redactor::new(None, None, None));

        assert_eq!(notice.message, message);
    }

    /// Given a long message with the account name across the place where it is cut,
    /// when the notice is built,
    /// then no part of the name is left: it is redacted before the cut.
    #[test]
    fn a_name_across_the_cut_leaves_no_part_of_itself() {
        let before = "x".repeat(997);

        let notice = notice_of(
            &format!("{before} alice was signed in"),
            &Redactor::new(None, Some("alice"), None),
        );

        assert_eq!(notice.message, format!("{before} <r…"));
    }

    /// Given a crash record with a location and a backtrace,
    /// when the notice is built,
    /// then neither reaches it: they stay in the bundle, which the player sees file by file.
    #[test]
    fn the_notice_carries_no_location_or_backtrace() {
        let notice = pending_notice(
            &PreviousCrash(Some(sample())),
            &CrashPromptDismissed::default(),
            &Redactor::new(None, None, None),
        )
        .expect("a held crash is offered");

        assert!(!notice.message.contains("src/lib.rs"), "{}", notice.message);
        assert!(!notice.message.contains("0: frame"), "{}", notice.message);
    }

    /// Given a previous launch that ended cleanly,
    /// when the frontend asks,
    /// then there is nothing to offer.
    #[test]
    fn a_clean_previous_run_offers_nothing() {
        assert_eq!(
            pending_notice(
                &PreviousCrash(None),
                &CrashPromptDismissed::default(),
                &Redactor::new(None, None, None)
            ),
            None
        );
    }

    /// Given a crash the player has answered the prompt about,
    /// when the frontend asks again during the same launch,
    /// then nothing is offered — but the record is still held for the report bundle.
    #[test]
    fn an_answered_prompt_is_not_offered_again_but_the_record_stays() {
        let held = PreviousCrash(Some(sample()));
        let dismissed = CrashPromptDismissed::default();

        dismissed.dismiss();

        assert_eq!(
            pending_notice(&held, &dismissed, &Redactor::new(None, None, None)),
            None
        );
        assert!(
            held.as_json().is_some(),
            "the bundle still needs the record"
        );
    }

    #[test]
    fn reports_nothing_when_the_app_has_never_crashed() {
        let dir = tempfile::tempdir().expect("temp dir");
        assert!(take_previous_crash(dir.path()).is_none());
    }

    /// The end-to-end path: an installed hook, a real panic, a file on disk.
    ///
    /// Note the process-wide residue this leaves, because it is not obvious: `CRASH_FILE` is a
    /// `OnceLock`, so the temporary directory set here is where *every* later panic in this test
    /// binary writes — including ordinary assertion failures — and the directory is gone by then,
    /// so each one recreates it and captures a backtrace. Harmless, but it is why a failing test
    /// run leaves a stray `last-crash.json` behind and costs a little extra time.
    ///
    /// Everything else here tests the pieces, which would all keep passing if the hook were never
    /// installed or never fired — the one failure that makes the whole module pointless. Worth the
    /// process-global side effects: the hook chains to the previous one, so any other test that
    /// panics behaves exactly as before and merely also writes this file.
    #[test]
    fn an_installed_hook_writes_a_record_for_a_real_panic() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = crash_file_in(dir.path());
        set_crash_file(path.clone());
        let _hooks = installing_hooks(install_panic_hook);

        let result = std::panic::catch_unwind(|| panic!("deliberate test panic"));
        assert!(result.is_err(), "the panic should still propagate");

        let raw = std::fs::read_to_string(&path).expect("the hook should have written a record");
        let record: CrashRecord = serde_json::from_str(&raw).expect("a well-formed record");
        // Not asserting the message: tests run in parallel, and another test panicking would
        // legitimately overwrite this file. What must hold is that a panic produced a complete
        // record — with the backtrace that makes it worth having.
        assert!(
            !record.backtrace.is_empty(),
            "expected a captured backtrace"
        );
        assert!(!record.location.is_empty(), "expected a panic location");
        assert_eq!(record.app_version, env!("CARGO_PKG_VERSION"));
    }

    /// Held by a test from installing its hook until its last assertion. `take_hook` then
    /// `set_hook` is two steps, and between them the default hook is the one installed: two tests
    /// installing at once can each chain to the default and the later drop the other's, and a
    /// test whose panic lands while another is between the two steps bypasses both hooks.
    static HOOK_INSTALL: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// Install a hook, holding [`HOOK_INSTALL`] until the guard returned is dropped. The hooks
    /// never take this lock, so a panic while it is held does not wait on it.
    fn installing_hooks(install: impl FnOnce()) -> std::sync::MutexGuard<'static, ()> {
        let held = HOOK_INSTALL
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        install();
        held
    }

    /// The lines the hook under test sent to the log.
    static LOGGED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

    fn capture(line: &str) {
        LOGGED
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(line.to_owned());
    }

    /// Given the installed hook, when the backend panics, then the log file gets a `[crash]` line
    /// naming the panic: the log is what a player attaches when the crash record is lost, and it
    /// used to end at the last thing that went right.
    #[test]
    fn an_installed_hook_writes_the_panic_to_the_log() {
        let _hooks = installing_hooks(|| install_panic_hook_logging_to(capture));

        let result = std::panic::catch_unwind(|| panic!("deliberate panic for the log line"));
        assert!(result.is_err(), "the panic should still propagate");

        // Other tests' panics land here too, through the chain: look for this one. Copied out
        // before asserting, because a failing assert panics into this same hook, which would then
        // wait forever on a lock this thread still held.
        let logged = LOGGED
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        assert!(
            logged.iter().any(|line| line.starts_with("[crash] ")
                && line.contains("deliberate panic for the log line")),
            "expected a [crash] line naming the panic, got {logged:?}"
        );
    }
}
