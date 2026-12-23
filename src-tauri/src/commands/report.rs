//! The bug-report commands: describe this machine, pack the evidence, and — only when the player
//! agrees on the preview — send it.
//!
//! The export ends at a file the player chooses the location of; the upload builds the same bundle
//! privately and posts it to OFMHub (`docs/api/bug-reports.md`). The GitHub form needs no server,
//! and stays the fallback whenever the upload is declined, unavailable, or fails.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use ofm_core::state::StateManager;
use tauri::{Manager, State};

use crate::application::online::{ensure_online, OnlinePermit};
use crate::crash;
use crate::report::bundle::{self, BundleInputs, BundleSummary};
use crate::report::history::{self, SubmittedReport};
use crate::report::http::UreqTransport;
use crate::report::hub::{self, HubEndpoint, Transport, UploadFailure, UploadParts};
use crate::report::payload::{report_json, Machine, ReportFields};
use crate::report::prepared::{Built, PreparedUploads};
use crate::report::redact::Redactor;
// The key itself lives at the crate root, where the other holders of this lock already read it
// from. Spelling it out again here is how two copies of a translation key drift apart.
use crate::{SaveManagerState, SAVE_MANAGER_UNAVAILABLE_ERROR};

const REPORT_BUNDLE_FAILED: &str = "be.error.report.bundleFailed";
const REPORT_SAVE_MISSING: &str = "be.error.report.saveMissing";

/// One log file the report would carry.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct LogFileSummary {
    pub name: String,
    pub bytes: u64,
}

/// What this machine is, for someone reading the report later.
///
/// Everything here is about the build and the platform. Nothing about the player's game is
/// included: the frontend already holds the active career and composes that part of the report
/// itself, so duplicating it across the IPC boundary would be a second copy that can disagree.
#[derive(Debug, Clone, serde::Serialize)]
pub struct DiagnosticsReport {
    pub app_version: String,
    pub os: String,
    pub arch: String,
    pub webview_version: String,
    pub log_directory: String,
    pub crash_on_previous_run: bool,
    /// Whether a career is open, so the preview and the backend cannot disagree about it.
    ///
    /// The preview decides from this whether to offer the save at all. Deriving it here, from the
    /// same `get_save_id()` the export uses, is the point: when the screen computed it for itself
    /// it said "no career is open" while the export attached one.
    pub has_active_save: bool,
    /// The log files this report would carry, newest first, with their sizes.
    ///
    /// Named here rather than described in prose because the preview is the consent screen, and
    /// "your logs" is not consent to something whose size the player cannot see. Chosen by the
    /// same `planned_logs` the export uses, so the two cannot disagree about which files those
    /// are.
    pub log_files: Vec<LogFileSummary>,
    /// Size of the save the tick box would attach, when there is one.
    ///
    /// This is the number that actually changes a decision: a career database is the largest
    /// thing in the bundle by a wide margin, and it is the one part the player chooses.
    pub save_bytes: Option<u64>,
    /// JSON cells of the active save that did not read when it was loaded, kept as they were in its
    /// `unreadable_records` table (`db::json_column`): where each is, never its text, which stays in
    /// the save the player may choose to attach.
    pub unreadable_records: Vec<db::json_column::UnreadableCell>,
    /// Channel, commit, build date and display version (#1487), at the top level beside
    /// `app_version`: the hub stores the object as it comes, so a report from a nightly says which.
    #[serde(flatten)]
    pub build: crate::build_info::BuildIdentity,
}

/// What the preview shows: the diagnostics, and the size of each text file of the bundle they
/// decide (#569). The preview is the consent step, and a row with no size is not consent to it.
///
/// Flattened, so the frontend reads the diagnostics' fields where it always has. Kept apart from
/// [`DiagnosticsReport`] because `diagnostics.json` cannot carry its own size.
#[derive(Debug, Clone, serde::Serialize)]
pub struct ReportPreview {
    #[serde(flatten)]
    pub diagnostics: DiagnosticsReport,
    /// `diagnostics.json` as the bundle packs it.
    pub diagnostics_bytes: Option<u64>,
    /// `last-crash.json` as the bundle packs it; `None` when the last run ended cleanly.
    pub crash_record_bytes: Option<u64>,
}

/// The preview's sizes, counted from what the bundle would write: the same formatting of the
/// diagnostics, and the same redaction of them and of the crash record.
///
/// `None` for the diagnostics only if they cannot be serialised, which the export then reports as
/// a failure of its own; a number the preview only displays is not worth failing over.
fn preview_of(
    redactor: &Redactor,
    diagnostics: DiagnosticsReport,
    crash_json: Option<&str>,
) -> ReportPreview {
    let packed_len = |text: &str| bundle::packed_text(redactor, text).len() as u64;
    ReportPreview {
        diagnostics_bytes: diagnostics_json(&diagnostics)
            .ok()
            .map(|json| packed_len(&json)),
        crash_record_bytes: crash_json.map(packed_len),
        diagnostics,
    }
}

/// `diagnostics.json` before redaction: one formatting for the bundle and the preview's count.
fn diagnostics_json(diagnostics: &DiagnosticsReport) -> serde_json::Result<String> {
    serde_json::to_string_pretty(diagnostics)
}

fn log_dir(app_handle: &tauri::AppHandle) -> Option<PathBuf> {
    app_handle.path().app_log_dir().ok()
}

/// The redactor every path in this module goes through.
///
/// `from_environment` alone knows only the home directory and the account name. On a machine where
/// `XDG_DATA_HOME` (or its log and cache siblings) points outside `$HOME`, the app's own
/// directories carry the identity instead and nothing would strip them — including from
/// `log_directory`, which the preview prints under the sentence promising it has been stripped.
fn redactor_for(app_handle: &tauri::AppHandle) -> Redactor {
    let mut redactor = Redactor::from_environment();
    let paths = app_handle.path();
    for dir in [
        paths.app_log_dir(),
        paths.app_data_dir(),
        paths.app_cache_dir(),
    ]
    .into_iter()
    .flatten()
    {
        redactor.add_path(&dir.to_string_lossy());
    }
    redactor
}

fn collect(
    app_handle: &tauri::AppHandle,
    redactor: &Redactor,
    has_active_save: bool,
    crash_on_previous_run: bool,
    save_bytes: Option<u64>,
    unreadable_records: Vec<db::json_column::UnreadableCell>,
) -> DiagnosticsReport {
    diagnostics_for(
        log_dir(app_handle),
        redactor,
        has_active_save,
        crash_on_previous_run,
        save_bytes,
        unreadable_records,
    )
}

/// `collect` past the one thing it needs the app for, the log directory, so a test can build the
/// diagnostics a report really sends.
fn diagnostics_for(
    log_dir: Option<PathBuf>,
    redactor: &Redactor,
    has_active_save: bool,
    crash_on_previous_run: bool,
    save_bytes: Option<u64>,
    unreadable_records: Vec<db::json_column::UnreadableCell>,
) -> DiagnosticsReport {
    let log_files = log_dir
        .as_deref()
        .map(|dir| {
            bundle::planned_logs(dir)
                .into_iter()
                .map(|candidate| LogFileSummary {
                    // The names are rotation stamps, not anything of the player's, but they go
                    // through the redactor anyway rather than being trusted for their shape.
                    name: redactor.apply(&candidate.name),
                    bytes: candidate.bytes,
                })
                .collect()
        })
        .unwrap_or_default();
    DiagnosticsReport {
        app_version: env!("CARGO_PKG_VERSION").to_owned(),
        os: std::env::consts::OS.to_owned(),
        arch: std::env::consts::ARCH.to_owned(),
        // Free function, not a method: `tauri::webview_version` is re-exported from
        // `tauri_runtime_wry` behind the default `wry` feature.
        webview_version: tauri::webview_version().unwrap_or_else(|_| "unknown".to_owned()),
        // The log directory runs through the player's home directory on every platform, so it is
        // redacted like everything else — this value is shown on the preview screen.
        log_directory: log_dir
            .map(|dir| redactor.apply(&dir.to_string_lossy()))
            .unwrap_or_default(),
        crash_on_previous_run,
        has_active_save,
        log_files,
        save_bytes,
        unreadable_records: redact_cells(redactor, unreadable_records),
        build: crate::build_info::build_identity(),
    }
}

/// The kept cells as the report carries them. A row id is whatever the save keyed the row by, a
/// name or a path among them, so it goes through the redactor like every other string here; the
/// table and column are the game's own names.
fn redact_cells(
    redactor: &Redactor,
    cells: Vec<db::json_column::UnreadableCell>,
) -> Vec<db::json_column::UnreadableCell> {
    cells
        .into_iter()
        .map(|cell| db::json_column::UnreadableCell {
            row_id: redactor.apply(&cell.row_id),
            ..cell
        })
        .collect()
}

/// Size of the active save on disk, or `None` when there is no career or no file behind it.
///
/// A number the preview only displays, so a missing one is not worth failing over — the export
/// is where a save that cannot be found becomes an error the player has to answer.
fn active_save_bytes(state: &StateManager, save_manager: &SaveManagerState) -> Option<u64> {
    let save_id = state.get_save_id()?;
    let manager = save_manager.0.lock().ok()?;
    let path = manager.save_db_path(&save_id)?;
    std::fs::metadata(path).ok().map(|meta| meta.len())
}

/// The active save's cells that did not read on load; none when no career is open.
fn active_save_unreadable_records(
    state: &StateManager,
    save_manager: &SaveManagerState,
) -> Vec<db::json_column::UnreadableCell> {
    let Some(save_id) = state.get_save_id() else {
        return Vec::new();
    };
    let Some(path) = save_manager
        .0
        .lock()
        .ok()
        .and_then(|manager| manager.save_db_path(&save_id))
    else {
        return Vec::new();
    };
    db::json_column::unreadable_cells_in_save(&path)
}

#[tauri::command]
pub fn collect_diagnostics(
    app_handle: tauri::AppHandle,
    state: State<'_, Arc<StateManager>>,
    save_manager: State<'_, Arc<SaveManagerState>>,
    previous_crash: State<'_, crash::PreviousCrash>,
) -> ReportPreview {
    let redactor = redactor_for(&app_handle);
    let diagnostics = collect(
        &app_handle,
        &redactor,
        state.get_save_id().is_some(),
        previous_crash.0.is_some(),
        active_save_bytes(&state, &save_manager),
        active_save_unreadable_records(&state, &save_manager),
    );
    preview_of(&redactor, diagnostics, previous_crash.as_json().as_deref())
}

/// A private copy of the save, removed when it goes out of scope.
///
/// Kept in its own directory so the copy can carry the save's real filename into the zip rather
/// than a scratch name. `Drop` does the cleanup because the bundle write can fail, and a copy of
/// the player's career must not be left behind either way.
struct TempSaveCopy {
    dir: PathBuf,
    file: PathBuf,
}

impl Drop for TempSaveCopy {
    fn drop(&mut self) {
        if let Err(error) = std::fs::remove_dir_all(&self.dir) {
            log::warn!("[report] could not remove the temporary save copy: {error}");
        }
    }
}

/// Copy the active save **while holding the save-manager lock**.
///
/// Reading the database in place can capture a half-written transaction: no `journal_mode` is set
/// anywhere in `crates/db`, so SQLite's default rollback journal edits pages in place, and a raw
/// read during a commit can yield a file that will not open. Every writer goes through this same
/// mutex, so copying under it is what makes the attached save consistent.
///
/// It copies rather than holding the lock across the whole export, so a concurrent save waits for
/// one file copy instead of the entire compression pass.
fn copy_active_save(
    state: &StateManager,
    save_manager: &SaveManagerState,
    scratch_root: &Path,
) -> Result<Option<TempSaveCopy>, String> {
    // No career open is not a failure — the preview does not offer the save in that case, and the
    // request simply carries nothing.
    let Some(save_id) = state.get_save_id() else {
        return Ok(None);
    };
    let manager = save_manager
        .0
        .lock()
        .map_err(|_| SAVE_MANAGER_UNAVAILABLE_ERROR.to_owned())?;
    // A career IS open and its file cannot be found — a stale id, a save deleted underneath us.
    // Returning `Ok(None)` here would write a bundle without the save and report success, so the
    // player is told their career was attached when it was not. On the one screen that exists to
    // say what is being sent, a quiet omission is worse than a failure they can retry.
    let Some(source) = manager.save_db_path(&save_id) else {
        log::error!("[report] the active save {save_id} is not in the index");
        return Err(REPORT_SAVE_MISSING.to_owned());
    };
    let file_name = source.file_name().map_or_else(
        || std::ffi::OsString::from("save.db"),
        |name| name.to_owned(),
    );

    std::fs::create_dir_all(scratch_root).map_err(|error| {
        log::error!("[report] could not prepare the save copy: {error}");
        REPORT_BUNDLE_FAILED.to_owned()
    })?;
    // The directory must be unique even when two exports of the same career overlap.
    let dir = tempfile::Builder::new()
        .prefix("ofm-report-")
        .tempdir_in(scratch_root)
        .map_err(|error| {
            log::error!("[report] could not prepare the save copy: {error}");
            REPORT_BUNDLE_FAILED.to_owned()
        })?
        .keep();
    let file = dir.join(file_name);
    std::fs::copy(&source, &file).map_err(|error| {
        log::error!("[report] could not copy the save: {error}");
        // Best effort: the guard does not exist yet, so clean up by hand.
        let _ = std::fs::remove_dir_all(&dir);
        REPORT_BUNDLE_FAILED.to_owned()
    })?;
    Ok(Some(TempSaveCopy { dir, file }))
}

/// Write the report bundle to a path the player chose, and say what went into it.
///
/// `async` deliberately. A plain `#[tauri::command]` runs inline on the main thread, and this one
/// reads a save that can be tens of megabytes, redacts several megabytes of logs and deflates all
/// of it — which froze the window for the duration. `spawn_blocking` keeps that work off the UI
/// thread and off the async workers both.
#[tauri::command]
pub async fn export_report_bundle(
    app_handle: tauri::AppHandle,
    state: State<'_, Arc<StateManager>>,
    save_manager: State<'_, Arc<SaveManagerState>>,
    previous_crash: State<'_, crash::PreviousCrash>,
    output_path: String,
    report_text: String,
    include_save: bool,
) -> Result<BundleSummary, String> {
    // Read everything off `State` before crossing the thread boundary: the guards themselves are
    // not `Send`, and nothing may be held across the await.
    let state = state.inner().clone();
    let save_manager = save_manager.inner().clone();
    let crash_json = previous_crash.as_json();

    tauri::async_runtime::spawn_blocking(move || {
        let snapshot =
            snapshot_diagnostics(&app_handle, &state, &save_manager, crash_json.is_some());
        write_report_bundle(
            &app_handle,
            &state,
            &save_manager,
            &snapshot,
            BundleChoices {
                crash_json,
                report_text: &report_text,
                include_save,
            },
            &output_path,
        )
    })
    .await
    .map_err(|error| {
        log::error!("[report] the export task did not run: {error}");
        REPORT_BUNDLE_FAILED.to_owned()
    })?
}

/// The redactor and the machine description one report is built from, taken once so the bundle's
/// `diagnostics.json` and the upload's `report` part cannot disagree.
fn snapshot_diagnostics(
    app_handle: &tauri::AppHandle,
    state: &StateManager,
    save_manager: &SaveManagerState,
    crash_on_previous_run: bool,
) -> (Redactor, DiagnosticsReport) {
    let redactor = redactor_for(app_handle);
    let diagnostics = collect(
        app_handle,
        &redactor,
        state.get_save_id().is_some(),
        crash_on_previous_run,
        active_save_bytes(state, save_manager),
        active_save_unreadable_records(state, save_manager),
    );
    (redactor, diagnostics)
}

struct BundleChoices<'a> {
    crash_json: Option<String>,
    report_text: &'a str,
    include_save: bool,
}

fn write_report_bundle(
    app_handle: &tauri::AppHandle,
    state: &StateManager,
    save_manager: &SaveManagerState,
    (redactor, diagnostics): &(Redactor, DiagnosticsReport),
    choices: BundleChoices<'_>,
    output_path: &str,
) -> Result<BundleSummary, String> {
    let BundleChoices {
        crash_json,
        report_text,
        include_save,
    } = choices;
    let diagnostics_json =
        diagnostics_json(diagnostics).map_err(|_| REPORT_BUNDLE_FAILED.to_owned())?;

    // Only when the player ticked the box on the preview screen, and only if a career is open.
    // The copy lives until the bundle is written, then `Drop` removes it.
    let save_copy = if include_save {
        let scratch_root = app_handle
            .path()
            .app_cache_dir()
            .unwrap_or_else(|_| std::env::temp_dir());
        copy_active_save(state, save_manager, &scratch_root)?
    } else {
        None
    };

    let summary = bundle::write_bundle(
        &BundleInputs {
            log_dir: &log_dir(app_handle).unwrap_or_default(),
            diagnostics_json: &diagnostics_json,
            report_text,
            crash_json: crash_json.as_deref(),
            save_path: save_copy.as_ref().map(|copy| copy.file.as_path()),
        },
        Path::new(output_path),
        redactor,
    )
    .map_err(|error| {
        log::error!("[report] could not write the bundle: {error}");
        REPORT_BUNDLE_FAILED.to_owned()
    })?;

    log::info!(
        "[report] bundle written: {} bytes, {} log file(s), save={}, crash={}",
        summary.bytes,
        summary.log_files.len(),
        summary.included_save,
        summary.included_crash
    );
    Ok(summary)
}

fn hub_endpoint() -> Option<HubEndpoint> {
    HubEndpoint::resolve(
        std::env::var(hub::HUB_URL_VARIABLE).ok().as_deref(),
        cfg!(debug_assertions),
    )
}

/// Read when the dialog opens, as the contract asks: the config carries the kill switch, which is
/// flipped without a release. Offline, disabled and unusable all mean "no".
#[tauri::command]
pub async fn report_upload_available(app_handle: tauri::AppHandle) -> bool {
    let online = ensure_online(crate::commands::settings::online_features_enabled(
        &app_handle,
    ));
    tauri::async_runtime::spawn_blocking(move || {
        let still_online = || crate::commands::settings::online_features_enabled(&app_handle);
        upload_available(online, hub_endpoint(), |permit, endpoint| {
            hub::fetch_config(&UreqTransport::gated(permit, &still_online), endpoint).is_ok()
        })
    })
    .await
    .unwrap_or(false)
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct UploadReceipt {
    /// The `OFM-…` reference; called `code` in `reports.json` and the UI.
    pub code: String,
    /// The upload succeeded either way, but a player who is not told the list write failed has no
    /// reason to note the code down, and then has nothing to quote to ask for deletion.
    pub recorded: bool,
}

/// What an upload needs before anything is built: online features on, the player's consent, and
/// an endpoint. The permit is what lets the upload reach the network at all.
fn upload_preconditions(
    online: Result<OnlinePermit, String>,
    consent: bool,
    endpoint: Option<HubEndpoint>,
) -> Result<(OnlinePermit, HubEndpoint), UploadFailure> {
    let permit = online.map_err(|key| UploadFailure::key(&key))?;
    if !consent {
        return Err(UploadFailure::key(hub::UPLOAD_CONSENT_REQUIRED));
    }
    let endpoint = endpoint.ok_or_else(|| UploadFailure::key(hub::UPLOAD_NOT_CONFIGURED))?;
    Ok((permit, endpoint))
}

/// Whether OFMHub takes reports right now. With online features off it is "no" without asking:
/// the config fetch is a network call like any other.
fn upload_available(
    online: Result<OnlinePermit, String>,
    endpoint: Option<HubEndpoint>,
    fetch_config: impl FnOnce(&OnlinePermit, &HubEndpoint) -> bool,
) -> bool {
    match (online, endpoint) {
        (Ok(permit), Some(endpoint)) => fetch_config(&permit, &endpoint),
        _ => false,
    }
}

/// The export's errors, reworded for the upload where they would mislead.
///
/// `bundleFailed` tells the player to check the folder they chose; an upload never asks for one.
/// Everything else — a missing save, the save manager — means the same on both paths.
fn as_upload_error(key: String) -> UploadFailure {
    if key == REPORT_BUNDLE_FAILED {
        UploadFailure::key(hub::UPLOAD_PREPARE_FAILED)
    } else {
        UploadFailure::key(&key)
    }
}

fn send_and_record(
    transport: &dyn Transport,
    endpoint: &HubEndpoint,
    parts: &UploadParts,
    include_save: bool,
    reports_path: Option<&Path>,
    submitted_at: String,
    build_id: &str,
) -> Result<UploadReceipt, UploadFailure> {
    let game_version = hub::version_header(
        env!("CARGO_PKG_VERSION"),
        &crate::build_info::build_identity(),
    );
    let submitted = hub::submit(transport, endpoint, &game_version, parts);
    let mut entry = SubmittedReport {
        code: String::new(),
        submitted_at,
        included_save: include_save,
        app_version: env!("CARGO_PKG_VERSION").to_owned(),
        id: history::new_id(),
        build_id: build_id.to_owned(),
        unconfirmed: false,
    };
    let code = match submitted {
        Ok(code) => code,
        Err(failure) => {
            if failure.kind == hub::UploadFailureKind::Unconfirmed {
                entry.unconfirmed = true;
                if let Some(path) = reports_path {
                    history::record_unconfirmed(path, &entry).unwrap_or_else(|error| {
                        log::error!("[report] could not record the unknown outcome: {error}");
                    });
                }
            }
            return Err(failure);
        }
    };
    entry.code = code.clone();
    let recorded = match reports_path {
        Some(path) => history::record_accepted(path, &entry)
            .inspect_err(|error| {
                log::error!("[report] report {code} was sent but not recorded: {error}");
            })
            .is_ok(),
        None => false,
    };
    Ok(UploadReceipt { code, recorded })
}

/// `consent` is the tick on the preview screen, passed through rather than assumed: this is the
/// last place that can refuse to send on the player's behalf. `include_save` is never dropped to
/// make a bundle fit; a bundle too large for the server is an error the player answers. The save
/// travels inside the bundle, never as its own part.
#[derive(Debug, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UploadRequest {
    report_text: String,
    fields: ReportFields,
    include_save: bool,
    consent: bool,
    screenshot_paths: Vec<String>,
    package_paths: Vec<String>,
}

/// Attachment paths arrive from the webview, and nothing the webview names may be read from disk
/// and sent. Until a native picker in Rust supplies them, any path is refused.
fn refuse_webview_paths(request: &UploadRequest) -> Result<(), UploadFailure> {
    if request.screenshot_paths.is_empty() && request.package_paths.is_empty() {
        Ok(())
    } else {
        Err(UploadFailure::key(hub::UPLOAD_ATTACHMENTS_UNAVAILABLE))
    }
}

impl UploadRequest {
    /// Two requests with the same identity are the same report, so a retry reuses the first build.
    fn identity(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }
}

struct UploadSession {
    app_handle: tauri::AppHandle,
    state: Arc<StateManager>,
    save_manager: Arc<SaveManagerState>,
    crash_json: Option<String>,
    crash_on_previous_run: bool,
    prepared: Arc<PreparedUploads>,
}

fn build_report(
    session: &UploadSession,
    request: &UploadRequest,
    scratch: &Path,
) -> Result<Built, UploadFailure> {
    let snapshot = snapshot_diagnostics(
        &session.app_handle,
        &session.state,
        &session.save_manager,
        session.crash_on_previous_run,
    );
    let bundle = scratch.join("report.zip");
    write_report_bundle(
        &session.app_handle,
        &session.state,
        &session.save_manager,
        &snapshot,
        BundleChoices {
            crash_json: session.crash_json.clone(),
            report_text: &request.report_text,
            include_save: request.include_save,
        },
        &bundle.to_string_lossy(),
    )
    .map_err(as_upload_error)?;
    let (redactor, diagnostics) = &snapshot;
    let machine = Machine {
        os: &diagnostics.os,
        arch: &diagnostics.arch,
        webview_version: &diagnostics.webview_version,
    };
    Ok((
        report_json(redactor, &request.fields, &machine, diagnostics),
        bundle,
    ))
}

fn upload_report(
    session: &UploadSession,
    permit: &OnlinePermit,
    endpoint: &HubEndpoint,
    request: UploadRequest,
) -> Result<UploadReceipt, UploadFailure> {
    let scratch_root = session
        .app_handle
        .path()
        .app_cache_dir()
        .unwrap_or_else(|_| std::env::temp_dir());
    let (report_json, bundle) =
        session
            .prepared
            .begin(&request.identity(), &scratch_root, |scratch| {
                build_report(session, &request, scratch)
            })?;
    let build_id = session.prepared.build_id();
    let parts = UploadParts {
        report_json,
        bundle,
        screenshots: request.screenshot_paths.iter().map(PathBuf::from).collect(),
        packages: request.package_paths.iter().map(PathBuf::from).collect(),
    };
    let reports_path = session
        .app_handle
        .path()
        .app_data_dir()
        .ok()
        .map(|dir| history::reports_file_in(&dir));
    // Re-read before each request: the player may turn online features off while this runs.
    let still_online = || crate::commands::settings::online_features_enabled(&session.app_handle);
    let outcome = send_and_record(
        &UreqTransport::gated(permit, &still_online),
        endpoint,
        &parts,
        request.include_save,
        reports_path.as_deref(),
        chrono::Utc::now().to_rfc3339(),
        &build_id,
    );
    session.prepared.settle(worth_resending_unchanged(&outcome));
    outcome
}

/// Only an upload whose outcome is unknown can be resent as the same bytes. The held copy may
/// contain the player's save, so it is not kept after an answer that settles the matter.
fn worth_resending_unchanged(outcome: &Result<UploadReceipt, UploadFailure>) -> bool {
    matches!(outcome, Err(failure) if failure.kind == hub::UploadFailureKind::Unconfirmed)
}

/// The dialog is gone: remove the held build, which may contain the player's save.
#[tauri::command]
pub fn discard_prepared_report(prepared: State<'_, Arc<PreparedUploads>>) {
    prepared.discard();
}

#[tauri::command]
pub async fn upload_report_bundle(
    app_handle: tauri::AppHandle,
    state: State<'_, Arc<StateManager>>,
    save_manager: State<'_, Arc<SaveManagerState>>,
    previous_crash: State<'_, crash::PreviousCrash>,
    prepared: State<'_, Arc<PreparedUploads>>,
    request: UploadRequest,
) -> Result<UploadReceipt, UploadFailure> {
    refuse_webview_paths(&request)?;
    let online = ensure_online(crate::commands::settings::online_features_enabled(
        &app_handle,
    ));
    let (permit, endpoint) = upload_preconditions(online, request.consent, hub_endpoint())?;
    let session = UploadSession {
        app_handle,
        state: state.inner().clone(),
        save_manager: save_manager.inner().clone(),
        crash_json: previous_crash.as_json(),
        crash_on_previous_run: previous_crash.0.is_some(),
        prepared: prepared.inner().clone(),
    };
    tauri::async_runtime::spawn_blocking(move || {
        upload_report(&session, &permit, &endpoint, request)
    })
    .await
    .map_err(|error| {
        log::error!("[report] the upload task did not run: {error}");
        UploadFailure::key(hub::UPLOAD_PREPARE_FAILED)
    })?
}

#[tauri::command]
pub fn list_submitted_reports(app_handle: tauri::AppHandle) -> Vec<SubmittedReport> {
    app_handle
        .path()
        .app_data_dir()
        .map(|dir| history::load(&history::reports_file_in(&dir)))
        .unwrap_or_default()
}

#[tauri::command]
pub fn crash_notice(
    app_handle: tauri::AppHandle,
    previous_crash: State<'_, crash::PreviousCrash>,
    dismissed: State<'_, crash::CrashPromptDismissed>,
) -> Option<crash::CrashNotice> {
    // The bundle's own redactor: the notice's message prefills a report that reaches GitHub.
    crash::pending_notice(&previous_crash, &dismissed, &redactor_for(&app_handle))
}

#[tauri::command]
pub fn dismiss_crash_notice(dismissed: State<'_, crash::CrashPromptDismissed>) {
    dismissed.dismiss();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Given the diagnostics a report is built from, through the same path `collect_diagnostics`
    /// and the upload take
    /// When they are serialised
    /// Then they carry this build's identity: its channel, commit, date and display version, not
    ///      an empty one.
    #[test]
    fn the_diagnostics_a_report_sends_carry_this_builds_identity() {
        let diagnostics = diagnostics_for(
            None,
            &Redactor::new(None, None, None),
            false,
            false,
            None,
            Vec::new(),
        );

        let build = crate::build_info::build_identity();
        assert!(!build.channel.is_empty());
        assert_eq!(diagnostics.build, build);
        let json = serde_json::to_value(&diagnostics).expect("serialises");
        assert_eq!(json["channel"], build.channel.as_str());
        assert_eq!(json["display_version"], build.display_version.as_str());
    }

    /// Given the diagnostics of a nightly build
    /// When they are serialised for the report
    /// Then the channel, commit, build date and display version are fields of the diagnostics
    ///      object itself, beside the semver, where the hub stores them.
    #[test]
    fn the_diagnostics_name_the_build() {
        let diagnostics = DiagnosticsReport {
            app_version: "0.3.0".to_owned(),
            os: "linux".to_owned(),
            arch: "x86_64".to_owned(),
            webview_version: "2.44".to_owned(),
            log_directory: String::new(),
            crash_on_previous_run: false,
            has_active_save: false,
            log_files: Vec::new(),
            save_bytes: None,
            unreadable_records: Vec::new(),
            build: crate::build_info::BuildIdentity {
                channel: "nightly".to_owned(),
                commit: Some("abc1234".to_owned()),
                build_date: Some("20261130".to_owned()),
                display_version: "0.3.0-nightly.20261130+abc1234".to_owned(),
            },
        };

        let json = serde_json::to_value(&diagnostics).expect("serialises");

        assert_eq!(json["app_version"], "0.3.0");
        assert_eq!(json["channel"], "nightly");
        assert_eq!(json["commit"], "abc1234");
        assert_eq!(json["build_date"], "20261130");
        assert_eq!(json["display_version"], "0.3.0-nightly.20261130+abc1234");
    }
    use crate::application::online::ONLINE_OFF_ERROR;
    use crate::report::http::GatedTransport;
    use chrono::{TimeZone, Utc};
    use db::save_manager::SaveManager;
    use domain::manager::Manager;
    use ofm_core::clock::GameClock;
    use ofm_core::game::Game;
    use std::sync::Mutex;

    fn save_manager_in(dir: &Path) -> SaveManagerState {
        SaveManagerState(Mutex::new(
            SaveManager::init(&dir.join("saves")).expect("a save manager"),
        ))
    }

    const CONFIG_JSON: &str = r#"{"enabled":true,"max_total_bytes":26214400,"max_bundle_bytes":20971520,"max_screenshot_bytes":5242880,"max_package_bytes":20971520,"max_files":6,"accepted_types":{"bundle":["zip"],"screenshots":["png"],"packages":["ofm"]}}"#;

    struct CannedHub {
        post: Result<hub::HubResponse, hub::TransportFailure>,
        posts: std::cell::Cell<usize>,
    }

    impl CannedHub {
        fn answering(status: u16, body: &str) -> Self {
            Self {
                post: Ok(hub::HubResponse {
                    status,
                    body: body.as_bytes().to_vec(),
                    retry_after_seconds: Some(90),
                }),
                posts: std::cell::Cell::new(0),
            }
        }
    }

    impl Transport for CannedHub {
        fn get(&self, _url: &str) -> Result<hub::HubResponse, hub::TransportFailure> {
            Ok(hub::HubResponse {
                status: 200,
                body: CONFIG_JSON.as_bytes().to_vec(),
                retry_after_seconds: None,
            })
        }

        fn post_multipart(
            &self,
            _url: &str,
            _game_version: &str,
            _content_type: &str,
            _body: Vec<u8>,
        ) -> Result<hub::HubResponse, hub::TransportFailure> {
            self.posts.set(self.posts.get() + 1);
            self.post.clone()
        }
    }

    fn test_endpoint() -> HubEndpoint {
        HubEndpoint::from_base_url("https://hub.example.test/api/v1").expect("endpoint")
    }

    fn small_parts(dir: &Path) -> UploadParts {
        let path = dir.join("report.zip");
        std::fs::write(&path, b"PK").expect("zip");
        UploadParts {
            report_json: "{}".to_owned(),
            bundle: path,
            screenshots: Vec::new(),
            packages: Vec::new(),
        }
    }

    fn key(key: &str) -> UploadFailure {
        UploadFailure::key(key)
    }

    /// The hub as the player changes their mind: online features go off while the config is
    /// being fetched, when `turns_offline_on_get` is set.
    struct HubWhileThePlayerChooses<'a> {
        hub: CannedHub,
        gets: std::cell::Cell<usize>,
        online: &'a std::cell::Cell<bool>,
        turns_offline_on_get: bool,
    }

    impl Transport for HubWhileThePlayerChooses<'_> {
        fn get(&self, url: &str) -> Result<hub::HubResponse, hub::TransportFailure> {
            self.gets.set(self.gets.get() + 1);
            if self.turns_offline_on_get {
                self.online.set(false);
            }
            self.hub.get(url)
        }

        fn post_multipart(
            &self,
            url: &str,
            game_version: &str,
            content_type: &str,
            body: Vec<u8>,
        ) -> Result<hub::HubResponse, hub::TransportFailure> {
            self.hub
                .post_multipart(url, game_version, content_type, body)
        }
    }

    /// Given an upload under way, its config already being fetched
    /// When the player turns online features off before the report is posted
    /// Then nothing is posted, nothing is recorded, and the upload ends with the offline key.
    #[test]
    fn an_upload_stops_when_online_features_go_off_before_it_is_sent() {
        let dir = tempfile::tempdir().expect("temp dir");
        let reports = history::reports_file_in(dir.path());
        let online = std::cell::Cell::new(true);
        let hub = HubWhileThePlayerChooses {
            hub: CannedHub::answering(201, r#"{"reference":"OFM-7K2QX9DM"}"#),
            gets: std::cell::Cell::new(0),
            online: &online,
            turns_offline_on_get: true,
        };
        let permit = ensure_online(true).expect("a permit while on");
        let still_online = || online.get();

        let outcome = send_and_record(
            &GatedTransport::over(&hub, &permit, &still_online),
            &test_endpoint(),
            &small_parts(dir.path()),
            true,
            Some(&reports),
            "2026-12-02T12:00:00+00:00".to_owned(),
            "build-1",
        );

        assert_eq!(outcome, Err(key(ONLINE_OFF_ERROR)));
        assert_eq!(hub.hub.posts.get(), 0, "the report was posted");
        assert!(history::load(&reports).is_empty());
    }

    /// Given a permit taken while online features were on
    /// When the player has turned them off before the config is fetched
    /// Then the config is never asked for, and the answer is the offline key.
    #[test]
    fn the_config_is_not_fetched_once_online_features_went_off() {
        let online = std::cell::Cell::new(true);
        let hub = HubWhileThePlayerChooses {
            hub: CannedHub::answering(201, "{}"),
            gets: std::cell::Cell::new(0),
            online: &online,
            turns_offline_on_get: false,
        };
        let permit = ensure_online(true).expect("a permit while on");
        online.set(false);
        let still_online = || online.get();

        let fetched = hub::fetch_config(
            &GatedTransport::over(&hub, &permit, &still_online),
            &test_endpoint(),
        );

        assert_eq!(fetched.map(|_| ()), Err(key(ONLINE_OFF_ERROR)));
        assert_eq!(hub.gets.get(), 0, "the config was asked for");
    }

    /// Given a player who has not ticked the consent box,
    /// when an upload is requested — even with an endpoint configured,
    /// then it is refused before anything is built or sent.
    #[test]
    fn an_upload_without_consent_is_refused() {
        assert_eq!(
            upload_preconditions(ensure_online(true), false, Some(test_endpoint())).map(|_| ()),
            Err(key(hub::UPLOAD_CONSENT_REQUIRED))
        );
    }

    /// Given an override that is not a valid https endpoint,
    /// when a consented upload is requested,
    /// then it is refused as not configured, so the player is sent to the GitHub form.
    #[test]
    fn an_upload_with_no_endpoint_is_refused() {
        assert_eq!(
            upload_preconditions(ensure_online(true), true, None).map(|_| ()),
            Err(key(hub::UPLOAD_NOT_CONFIGURED))
        );
        assert_eq!(
            upload_preconditions(ensure_online(true), true, Some(test_endpoint()))
                .map(|(_, endpoint)| endpoint),
            Ok(test_endpoint())
        );
    }

    /// Given a player who has not turned online features on, who ticked consent and has an
    /// endpoint
    /// When an upload is requested
    /// Then it is refused as offline before anything is built or sent.
    #[test]
    fn an_upload_with_online_features_off_is_refused() {
        assert_eq!(
            upload_preconditions(ensure_online(false), true, Some(test_endpoint())).map(|_| ()),
            Err(key(ONLINE_OFF_ERROR))
        );
    }

    /// Given online features off
    /// When the report dialog asks whether OFMHub takes reports
    /// Then the answer is no, and the hub's config is never fetched.
    #[test]
    fn the_report_config_is_not_fetched_while_offline() {
        let fetched = std::cell::Cell::new(false);

        let available = upload_available(ensure_online(false), Some(test_endpoint()), |_, _| {
            fetched.set(true);
            true
        });

        assert!(!available);
        assert!(!fetched.get());
    }

    /// Given online features on
    /// When the report dialog asks whether OFMHub takes reports
    /// Then the hub's config is fetched and its answer used.
    #[test]
    fn the_report_config_is_fetched_once_online() {
        assert!(upload_available(
            ensure_online(true),
            Some(test_endpoint()),
            |_, _| true
        ));
        assert!(!upload_available(
            ensure_online(true),
            Some(test_endpoint()),
            |_, _| false
        ));
    }

    /// Given a bundle that could not be written for an upload,
    /// when the error reaches the player,
    /// then it does not talk about a folder they never chose — but a missing save still says so.
    #[test]
    fn an_upload_never_blames_a_folder_the_player_did_not_choose() {
        assert_eq!(
            as_upload_error(REPORT_BUNDLE_FAILED.to_owned()),
            key(hub::UPLOAD_PREPARE_FAILED)
        );
        assert_eq!(
            as_upload_error(REPORT_SAVE_MISSING.to_owned()),
            key(REPORT_SAVE_MISSING)
        );
    }

    /// Given a server that accepts the report,
    /// when it is sent,
    /// then the reference comes back and is recorded in reports.json with the save choice and date.
    #[test]
    fn an_accepted_report_is_recorded_with_its_reference() {
        let dir = tempfile::tempdir().expect("temp dir");
        let reports = history::reports_file_in(dir.path());
        let hub = CannedHub::answering(201, r#"{"reference":"OFM-7K2QX9DM"}"#);

        let receipt = send_and_record(
            &hub,
            &test_endpoint(),
            &small_parts(dir.path()),
            true,
            Some(&reports),
            "2026-10-03T12:00:00+00:00".to_owned(),
            "build-1",
        );

        assert_eq!(
            receipt,
            Ok(UploadReceipt {
                code: "OFM-7K2QX9DM".to_owned(),
                recorded: true
            })
        );
        let listed = history::load(&reports);
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].code, "OFM-7K2QX9DM");
        assert!(listed[0].included_save);
        assert_eq!(listed[0].submitted_at, "2026-10-03T12:00:00+00:00");
        assert_eq!(listed[0].app_version, env!("CARGO_PKG_VERSION"));
    }

    /// Given a server that rate-limits the report,
    /// when it is sent,
    /// then the player gets the translated reason with the wait, and nothing is recorded.
    #[test]
    fn a_refused_report_records_nothing() {
        let dir = tempfile::tempdir().expect("temp dir");
        let reports = history::reports_file_in(dir.path());
        let hub = CannedHub::answering(429, r#"{"message":"Slow down.","code":"rate_limited"}"#);

        let receipt = send_and_record(
            &hub,
            &test_endpoint(),
            &small_parts(dir.path()),
            false,
            Some(&reports),
            "2026-10-03T12:00:00+00:00".to_owned(),
            "build-1",
        );

        assert!(
            receipt.as_ref().is_err_and(|failure| failure
                .detail
                .as_deref()
                .is_some_and(|d| d.starts_with("HTTP 429"))),
            "the server's answer reaches the command's rejection: {receipt:?}"
        );
        let told = receipt.map_err(|failure| UploadFailure {
            detail: None,
            ..failure
        });
        assert_eq!(
            told,
            Err(UploadFailure {
                retry_after_seconds: Some(90),
                ..key(hub::UPLOAD_RATE_LIMITED)
            })
        );
        assert!(history::load(&reports).is_empty());
        assert_eq!(hub.posts.get(), 1);
    }

    /// Given a server that accepts the report but a reports file that cannot be written,
    /// when it is sent,
    /// then the upload still succeeds with its reference, marked as not recorded so the player is
    /// told to note it down.
    #[test]
    fn an_accepted_report_that_cannot_be_recorded_still_returns_its_reference() {
        let dir = tempfile::tempdir().expect("temp dir");
        // A directory where the file should be: every write to it fails.
        let reports = history::reports_file_in(dir.path());
        std::fs::create_dir_all(&reports).expect("blocking dir");
        let hub = CannedHub::answering(201, r#"{"reference":"OFM-7K2QX9DM"}"#);

        let receipt = send_and_record(
            &hub,
            &test_endpoint(),
            &small_parts(dir.path()),
            false,
            Some(&reports),
            "2026-10-03T12:00:00+00:00".to_owned(),
            "build-1",
        );

        assert_eq!(
            receipt,
            Ok(UploadReceipt {
                code: "OFM-7K2QX9DM".to_owned(),
                recorded: false
            })
        );
    }

    /// Given each way an upload can end,
    /// when it is decided whether to keep the built report for a resend,
    /// then only an outcome the game cannot know is kept — and a held copy of the save is dropped
    /// after an acceptance or a definite refusal.
    #[test]
    fn only_an_unconfirmed_upload_keeps_its_build() {
        let accepted = Ok(UploadReceipt {
            code: "OFM-7K2QX9DM".to_owned(),
            recorded: true,
        });

        assert!(!worth_resending_unchanged(&accepted));
        assert!(!worth_resending_unchanged(&Err(key(hub::UPLOAD_TOO_LARGE))));
        assert!(!worth_resending_unchanged(&Err(key(
            hub::UPLOAD_UNREACHABLE
        ))));
        assert!(worth_resending_unchanged(&Err(key(
            hub::UPLOAD_UNCONFIRMED
        ))));
    }

    /// Given a server whose answer never arrived (the connection dropped after the post began),
    /// when the report is sent,
    /// then the player is told the outcome is unknown, and one unconfirmed entry (no code) is
    /// recorded so the report list can say so.
    #[test]
    fn an_unconfirmed_upload_is_recorded_as_unknown() {
        let dir = tempfile::tempdir().expect("temp dir");
        let reports = history::reports_file_in(dir.path());
        let mut hub = CannedHub::answering(201, "{}");
        hub.post = Err(hub::TransportFailure::Interrupted("reset".to_owned()));

        let outcome = send_and_record(
            &hub,
            &test_endpoint(),
            &small_parts(dir.path()),
            true,
            Some(&reports),
            "2026-10-12T10:00:00+00:00".to_owned(),
            "build-1",
        );

        assert_eq!(outcome, Err(key(hub::UPLOAD_UNCONFIRMED)));
        let listed = history::load(&reports);
        assert_eq!(listed.len(), 1);
        assert!(listed[0].unconfirmed);
        assert_eq!(listed[0].code, "");
        assert!(listed[0].included_save);
    }

    /// Given definite failures (rate limit, unreachable),
    /// when the report is sent,
    /// then nothing is recorded: only an unknown outcome leaves a trace.
    #[test]
    fn a_definite_failure_leaves_no_entry() {
        let dir = tempfile::tempdir().expect("temp dir");
        let reports = history::reports_file_in(dir.path());
        let mut hub = CannedHub::answering(201, "{}");
        hub.post = Err(hub::TransportFailure::Unreachable("dns".to_owned()));

        let outcome = send_and_record(
            &hub,
            &test_endpoint(),
            &small_parts(dir.path()),
            false,
            Some(&reports),
            "2026-10-12T10:00:00+00:00".to_owned(),
            "build-1",
        );

        assert_eq!(outcome, Err(key(hub::UPLOAD_UNREACHABLE)));
        assert!(history::load(&reports).is_empty());
    }

    fn request_with(screenshots: &[&str], packages: &[&str]) -> UploadRequest {
        UploadRequest {
            report_text: String::new(),
            fields: ReportFields::default(),
            include_save: false,
            consent: true,
            screenshot_paths: screenshots.iter().map(|path| (*path).to_owned()).collect(),
            package_paths: packages.iter().map(|path| (*path).to_owned()).collect(),
        }
    }

    /// Given a request whose attachment paths came from the webview,
    /// when it is checked before anything is built,
    /// then any screenshot or package path is refused with a typed error, and none is read;
    /// a request without paths passes.
    #[test]
    fn a_path_from_the_webview_is_never_accepted() {
        assert_eq!(refuse_webview_paths(&request_with(&[], &[])), Ok(()));
        for request in [
            request_with(&["/etc/passwd"], &[]),
            request_with(&[], &["/home/x/.ssh/id_rsa"]),
            request_with(&["a.png"], &["b.ofm"]),
        ] {
            assert_eq!(
                refuse_webview_paths(&request),
                Err(key(hub::UPLOAD_ATTACHMENTS_UNAVAILABLE))
            );
        }
    }

    /// Given an earlier attempt recorded as unknown,
    /// when a resend of that report is accepted,
    /// then the unknown entry is replaced by the accepted one — not left beside it.
    #[test]
    fn an_accepted_resend_replaces_the_unknown_entry() {
        let dir = tempfile::tempdir().expect("temp dir");
        let reports = history::reports_file_in(dir.path());
        let mut dropped = CannedHub::answering(201, "{}");
        dropped.post = Err(hub::TransportFailure::Interrupted("reset".to_owned()));
        let accepted = CannedHub::answering(201, r#"{"reference":"OFM-7K2QX9DM"}"#);
        let send = |hub: &CannedHub, at: &str| {
            send_and_record(
                hub,
                &test_endpoint(),
                &small_parts(dir.path()),
                false,
                Some(&reports),
                at.to_owned(),
                "build-1",
            )
        };

        let first = send(&dropped, "2026-10-12T10:00:00+00:00");
        let second = send(&accepted, "2026-10-12T10:05:00+00:00");

        assert!(first.is_err());
        assert!(second.is_ok());
        let listed = history::load(&reports);
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].code, "OFM-7K2QX9DM");
        assert!(!listed[0].unconfirmed);
    }

    /// Given two accepted reports with the same code and time,
    /// when both are recorded,
    /// then each entry has its own id, which the list uses as its key.
    #[test]
    fn each_recorded_entry_gets_its_own_id() {
        let dir = tempfile::tempdir().expect("temp dir");
        let reports = history::reports_file_in(dir.path());
        let hub = CannedHub::answering(201, r#"{"reference":"OFM-7K2QX9DM"}"#);
        for _ in 0..2 {
            send_and_record(
                &hub,
                &test_endpoint(),
                &small_parts(dir.path()),
                false,
                Some(&reports),
                "2026-10-12T10:00:00+00:00".to_owned(),
                "build-1",
            )
            .expect("accepted");
        }

        let listed = history::load(&reports);

        assert_eq!(listed.len(), 2);
        assert!(!listed[0].id.is_empty());
        assert_ne!(listed[0].id, listed[1].id);
    }

    /// Given an attempt of one build whose outcome was unknown,
    /// when a report built separately (a different build) is accepted,
    /// then both entries are kept: the unknown one may be the only local trace of a report the
    /// server holds, and the accepted one is not a resend of it.
    #[test]
    fn a_different_report_does_not_replace_an_unknown_entry() {
        let dir = tempfile::tempdir().expect("temp dir");
        let reports = history::reports_file_in(dir.path());
        let mut dropped = CannedHub::answering(201, "{}");
        dropped.post = Err(hub::TransportFailure::Interrupted("reset".to_owned()));
        let accepted = CannedHub::answering(201, r#"{"reference":"OFM-7K2QX9DM"}"#);

        let _ = send_and_record(
            &dropped,
            &test_endpoint(),
            &small_parts(dir.path()),
            false,
            Some(&reports),
            "2026-10-12T10:00:00+00:00".to_owned(),
            "build-a",
        );
        send_and_record(
            &accepted,
            &test_endpoint(),
            &small_parts(dir.path()),
            false,
            Some(&reports),
            "2026-10-12T10:30:00+00:00".to_owned(),
            "build-b",
        )
        .expect("accepted");

        let listed = history::load(&reports);
        assert_eq!(listed.len(), 2);
        assert!(listed[1].unconfirmed);
        assert_eq!(listed[0].code, "OFM-7K2QX9DM");
    }

    #[test]
    fn redacts_every_field_the_url_will_carry() {
        // The prefilled issue URL used to carry what the player typed verbatim, while the copy of
        // the same words inside the zip was redacted. A path in the description then reached
        // GitHub and the browser's history, and neither gives it back.
        let mut redactor = Redactor::new(Some("/home/srobot"), Some("srobot"), None);
        redactor.add_path("/mnt/diagnostics-data/openfootmanager/logs");

        let out = redact_all(
            &redactor,
            &[
                "it died loading /home/srobot/saves/a.db".to_owned(),
                "srobot expected it to open".to_owned(),
                "logs at /mnt/diagnostics-data/openfootmanager/logs/today.log".to_owned(),
            ],
        );

        assert_eq!(out[0], "it died loading ~/saves/a.db");
        assert!(!out[1].contains("srobot"), "{out:?}");
        assert_eq!(out[2], "logs at ~/today.log");
    }

    /// The uncompressed size of each entry of a written bundle, by name.
    fn entry_sizes(bundle: &Path) -> std::collections::HashMap<String, u64> {
        let file = std::fs::File::open(bundle).expect("bundle");
        let mut zip = zip::ZipArchive::new(file).expect("a zip");
        (0..zip.len())
            .map(|index| {
                let entry = zip.by_index(index).expect("entry");
                (entry.name().expect("entry name").into_owned(), entry.size())
            })
            .collect()
    }

    /// The diagnostics, the crash record and a bundle written from them, as an export would.
    fn previewed_and_packed(
        crash: Option<&str>,
    ) -> (ReportPreview, std::collections::HashMap<String, u64>) {
        let dir = tempfile::tempdir().expect("temp dir");
        let redactor = Redactor::new(Some("/home/srobot"), Some("srobot"), None);
        let diagnostics = diagnostics_for(
            Some(PathBuf::from("/home/srobot/.local/share/ofm/logs")),
            &redactor,
            false,
            crash.is_some(),
            None,
            Vec::new(),
        );
        let preview = preview_of(&redactor, diagnostics.clone(), crash);
        let json = diagnostics_json(&diagnostics).expect("serialises");
        let output = dir.path().join("report.zip");
        bundle::write_bundle(
            &BundleInputs {
                log_dir: dir.path(),
                diagnostics_json: &json,
                report_text: "It froze",
                crash_json: crash,
                save_path: None,
            },
            &output,
            &redactor,
        )
        .expect("bundle");
        (preview, entry_sizes(&output))
    }

    /// Given diagnostics and a crash record whose message holds the player's home path
    /// When the preview sizes them and the bundle packs them
    /// Then each size is the size of the entry the bundle wrote, redaction included: the screen
    ///      shows what leaves, not what is on disk
    #[test]
    fn the_preview_sizes_each_file_as_the_bundle_packs_it() {
        let crash = r#"{"message":"panicked at /home/srobot/src/main.rs","thread":"main"}"#;

        let (preview, packed) = previewed_and_packed(Some(crash));

        assert_eq!(
            preview.diagnostics_bytes,
            packed.get("diagnostics.json").copied()
        );
        assert_eq!(
            preview.crash_record_bytes,
            packed.get("last-crash.json").copied()
        );
        assert!(
            packed["last-crash.json"] < crash.len() as u64,
            "the packed record is the redacted one"
        );
    }

    /// Given a previous run that ended cleanly
    /// When the preview sizes the bundle
    /// Then it sizes no crash record, and still sizes the diagnostics
    #[test]
    fn a_clean_previous_run_sizes_no_crash_record() {
        let (preview, packed) = previewed_and_packed(None);

        assert_eq!(preview.crash_record_bytes, None);
        assert!(!packed.contains_key("last-crash.json"));
        assert_eq!(
            preview.diagnostics_bytes,
            packed.get("diagnostics.json").copied()
        );
    }

    /// Given the preview's diagnostics
    /// When they cross to the frontend
    /// Then the diagnostics' fields sit at the top level beside the sizes, where the screen reads them
    #[test]
    fn the_preview_keeps_the_diagnostics_fields_where_the_screen_reads_them() {
        let (preview, _) = previewed_and_packed(None);

        let json = serde_json::to_value(&preview).expect("serialises");

        assert_eq!(json["log_directory"], "~/.local/share/ofm/logs");
        assert!(json.get("diagnostics_bytes").is_some());
        assert!(json.get("diagnostics").is_none());
    }

    /// Given a kept cell whose row id holds the player's home path
    /// When the report lists it
    /// Then the row id comes out redacted, and the table and column as they were
    #[test]
    fn a_kept_cells_row_id_is_redacted() {
        let redactor = Redactor::new(Some("/home/srobot"), Some("srobot"), None);
        let cells = vec![db::json_column::UnreadableCell {
            table: "players".to_owned(),
            row_id: "/home/srobot/mods/p1".to_owned(),
            column: "career".to_owned(),
        }];

        let listed = redact_cells(&redactor, cells);

        assert_eq!(listed[0].row_id, "~/mods/p1");
        assert_eq!(
            (listed[0].table.as_str(), listed[0].column.as_str()),
            ("players", "career")
        );
    }

    #[test]
    fn copies_nothing_when_no_career_is_open() {
        let dir = tempfile::tempdir().expect("temp dir");
        let state = StateManager::new();

        let copied =
            copy_active_save(&state, &save_manager_in(dir.path()), dir.path()).expect("no error");

        assert!(copied.is_none());
    }

    #[test]
    fn fails_rather_than_quietly_omitting_a_save_it_cannot_find() {
        // The player ticked the box. Writing the bundle without the save and calling it a success
        // tells them their career went along when it did not.
        let dir = tempfile::tempdir().expect("temp dir");
        let state = StateManager::new();
        state.set_save_id("no-such-save".to_owned());

        let result = copy_active_save(&state, &save_manager_in(dir.path()), dir.path());

        assert_eq!(result.err(), Some(REPORT_SAVE_MISSING.to_owned()));
    }

    #[test]
    fn the_temporary_copy_is_removed_when_it_goes_out_of_scope() {
        // It is a copy of the player's career; leaving it in a cache directory is not acceptable,
        // and the bundle write above it can fail.
        let dir = tempfile::tempdir().expect("temp dir");
        let scratch = dir.path().join("ofm-report-test");
        std::fs::create_dir_all(&scratch).expect("scratch");
        let file = scratch.join("career.db");
        std::fs::write(&file, b"bytes").expect("write");

        {
            let _copy = TempSaveCopy {
                dir: scratch.clone(),
                file: file.clone(),
            };
            assert!(file.exists());
        }

        assert!(!scratch.exists(), "the copy should not outlive its guard");
    }

    #[test]
    fn overlapping_exports_keep_their_own_save_copies() {
        let dir = tempfile::tempdir().expect("temp dir");
        let state = StateManager::new();
        let manager = save_manager_in(dir.path());
        let game = Game::new(
            GameClock::new(Utc.with_ymd_and_hms(2026, 9, 29, 0, 0, 0).unwrap()),
            Manager::new(
                "manager-1".to_owned(),
                "Test".to_owned(),
                "Manager".to_owned(),
                "1980-01-01".to_owned(),
                "England".to_owned(),
            ),
            vec![],
            vec![],
            vec![],
            vec![],
        );
        let save_id = manager
            .0
            .lock()
            .unwrap()
            .create_save(&game, "Career")
            .expect("save");
        state.set_save_id(save_id);
        let scratch_root = dir.path().join("cache");
        let first = copy_active_save(&state, &manager, &scratch_root)
            .expect("first copy")
            .expect("active save");
        let second = copy_active_save(&state, &manager, &scratch_root)
            .expect("second copy")
            .expect("active save");
        assert_ne!(first.dir, second.dir);

        let redactor = Redactor::new(None, None, None);
        let first_bundle = bundle::write_bundle(
            &BundleInputs {
                log_dir: dir.path(),
                diagnostics_json: "{}",
                report_text: "Report",
                crash_json: None,
                save_path: Some(&first.file),
            },
            &dir.path().join("first.zip"),
            &redactor,
        )
        .expect("first export");
        assert!(first_bundle.included_save);
        drop(first);

        let second_bundle = bundle::write_bundle(
            &BundleInputs {
                log_dir: dir.path(),
                diagnostics_json: "{}",
                report_text: "Report",
                crash_json: None,
                save_path: Some(&second.file),
            },
            &dir.path().join("second.zip"),
            &redactor,
        )
        .expect("second export after first copy is cleaned up");
        assert!(second_bundle.included_save);
        assert!(second.file.exists());
        let second_dir = second.dir.clone();
        drop(second);
        assert!(!second_dir.exists());
    }
}

/// Redact free text the same way the bundle does, for the parts that leave by another route.
///
/// The prefilled issue URL carried the player's own words verbatim while the copy inside the zip
/// was redacted — so a path they pasted into the description reached GitHub and their browser
/// history, and neither of those is somewhere it can be taken back from. One call for the whole
/// set rather than one per field: the redactor reads the environment on construction, and doing
/// that four times to answer one screen is waste.
#[tauri::command]
pub fn redact_report_fields(app_handle: tauri::AppHandle, values: Vec<String>) -> Vec<String> {
    redact_all(&redactor_for(&app_handle), &values)
}

/// Split from the command so it can be tested against a redactor built for the test.
///
/// `from_environment` reads the real machine, and a test that set `HOME` to assert on the result
/// would be mutating process-wide state under a parallel test runner.
fn redact_all(redactor: &Redactor, values: &[String]) -> Vec<String> {
    values.iter().map(|value| redactor.apply(value)).collect()
}

/// A dated default for the save dialog, so a second report does not overwrite the first.
#[tauri::command]
pub fn suggested_report_file_name() -> String {
    bundle::suggested_file_name(chrono::Utc::now())
}
