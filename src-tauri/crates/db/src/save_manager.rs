use domain::date::Moment;
use domain::stats::StatsState;
use log::info;
use rusqlite::{Connection, OpenFlags};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use domain::player::{Player, Position};
use ofm_core::game::Game;
use ofm_core::generator;
use ofm_core::player_identity;
use ofm_core::player_rating::{
    effective_rating_for_assignment, formation_row_lengths, reconcile_wonderkid_trait, team_slots,
};
use ofm_core::turn::missed_days::Progress;

use crate::game_database::{GameDatabase, has_older_tables};
use crate::game_persistence::{GamePersistenceReader, GamePersistenceWriter};
use crate::repositories::{league_repo, meta_repo};
use crate::save_index::{
    NamedFile, SaveEntry, compute_checksum, named_file, save_entry_metadata_from_game,
};
use crate::save_index_manager::SaveIndexManager;
use crate::save_load_error::SaveLoadError;

/// A save's in-game time progress, read from that save's database: the date
/// the game has reached and the whole days since the career started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveProgress {
    pub game_date: String,
    pub days_elapsed: u32,
}

/// Manages save sessions: creating, loading, saving, deleting, and listing.
pub struct SaveManager {
    saves_dir: PathBuf,
    save_index: SaveIndexManager,
    /// The entry each career was opened with here, by its id. Two files can hold one career, and
    /// a listing during play can put the other in the index: play still goes back to the file it
    /// came from (#1709).
    opened: HashMap<String, SaveEntry>,
    accepting_saves: bool,
}

/// The key the UI shows when the save-manager mutex is poisoned, or the saves
/// directory cannot be created. One definition: the app crate re-exports it.
pub const SAVE_MANAGER_UNAVAILABLE_ERROR: &str = "be.error.saveManagerUnavailable";
const SAVE_DELETE_ERROR: &str = "be.error.saveDeleteFailed";

fn backend_error_with_param(key: &str, param_name: &str, param_value: &str) -> String {
    let mut message = String::with_capacity(key.len() + param_name.len() + param_value.len() + 2);
    message.push_str(key);
    message.push('?');
    message.push_str(param_name);
    message.push('=');
    message.push_str(param_value);
    message
}

fn save_not_found_error(save_id: &str) -> String {
    backend_error_with_param("be.error.saveNotFound", "saveId", save_id)
}

/// Number of `.db.snap-*` files to keep next to each save when the
/// `save-snapshots` Cargo feature is enabled. Older snapshots are pruned
/// automatically.
#[cfg(feature = "save-snapshots")]
const MAX_SNAPSHOTS_PER_SAVE: usize = 20;

/// Copy `db_path` to a date-stamped sibling before the file is overwritten,
/// then prune older snapshots so at most `MAX_SNAPSHOTS_PER_SAVE` survive.
///
/// Only compiled when the `save-snapshots` Cargo feature is on. Without it
/// this is a zero-cost no-op (the `_db_path` arg is ignored).
#[cfg(feature = "save-snapshots")]
fn snapshot_db_before_write(db_path: &Path) -> Result<(), String> {
    if !db_path.exists() {
        return Ok(());
    }
    let stamp = domain::date::Moment::from(std::time::SystemTime::now()).file_stamp_snapshot();
    let file_name = db_path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| "save-snapshot: invalid db filename".to_string())?;
    let snap_name = format!("{}.snap-{}", file_name, stamp);
    let snap_path = db_path.with_file_name(&snap_name);
    fs::copy(db_path, &snap_path).map_err(|err| format!("save-snapshot: copy failed: {err}"))?;
    info!(
        "[save_manager] snapshot {} -> {}",
        db_path.display(),
        snap_path.display()
    );
    prune_old_snapshots(db_path, MAX_SNAPSHOTS_PER_SAVE);
    Ok(())
}

#[cfg(not(feature = "save-snapshots"))]
fn snapshot_db_before_write(_db_path: &Path) -> Result<(), String> {
    Ok(())
}

/// Drop the oldest `.db.snap-*` siblings of `db_path` until at most `keep`
/// remain. Errors are swallowed (best-effort cleanup) — losing the prune is
/// far less bad than failing a save.
#[cfg(feature = "save-snapshots")]
fn prune_old_snapshots(db_path: &Path, keep: usize) {
    let Some(parent) = db_path.parent() else {
        return;
    };
    let Some(file_name) = db_path.file_name().and_then(|name| name.to_str()) else {
        return;
    };
    let prefix = format!("{}.snap-", file_name);

    let Ok(entries) = fs::read_dir(parent) else {
        return;
    };
    let mut snapshots: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with(&prefix))
        })
        .collect();
    // Names share a fixed prefix and end with a sortable timestamp, so
    // lexicographic order matches chronological order.
    snapshots.sort();
    while snapshots.len() > keep {
        if let Some(oldest) = snapshots.first() {
            let _ = fs::remove_file(oldest);
        }
        snapshots.remove(0);
    }
}

/// The ordered upgrade and repair stages a loaded save runs before it is returned.
///
/// The order is load-bearing; each stage carries its own comment, and the ordering constraints
/// that span stages are stated where the later stage depends on the earlier one. The statistics of
/// the matches a repair plays are added to `played`; the game does not hold them.
fn apply_load_upgrades(
    db: &GameDatabase,
    game: &mut Game,
    save_id: &str,
    meta: Option<&meta_repo::GameMeta>,
    save_format_version: u32,
    played: &mut StatsState,
    on_progress: &mut impl FnMut(Progress),
) -> Result<bool, String> {
    let mut needs_resave =
        crate::repositories::competition_repo::needs_calendar_backfill(db.conn())?;
    needs_resave |= apply_save_format_upgrades(game, save_id, save_format_version);
    needs_resave |= backfill_lost_sent_ledger(db, game, save_id, meta, save_format_version);
    needs_resave |= repair_legacy_roster_and_managers(game);
    needs_resave |= upgrade_identities_and_finances(db, game, save_format_version)?;
    needs_resave |= backfill_derived_player_facts(game, save_id);
    needs_resave |=
        repair_academies_and_calendar(game, save_id, save_format_version, played, on_progress);
    if save_format_version < 12 {
        // apply_save_format_upgrades flags the write that saves them with the new format, so a save
        // is updated here once; from then on the season's end, 1 January and 1 July do it.
        update_values_of_an_old_save(game);
    }
    announce_set_aside_cells(db, game);
    if league_repo::needs_cleanup(
        db.conn(),
        game.league.as_ref().map(|league| league.id.as_str()),
    )? {
        needs_resave = true;
    }
    Ok(needs_resave)
}

/// Values the players of a save from before values followed the player, keeping a price only an
/// author can have given. After [`backfill_derived_player_facts`]: the ratings are what the values
/// are worked from.
pub(crate) fn update_values_of_an_old_save(game: &mut Game) {
    ofm_core::contracts::remember_authored_values(game);
    ofm_core::contracts::refresh_market_values(game);
}

/// Seed what a save written under an older format needs, and flag the resave that restamps it.
fn apply_save_format_upgrades(game: &mut Game, save_id: &str, save_format_version: u32) -> bool {
    if save_format_version >= meta_repo::CURRENT_SAVE_FORMAT_VERSION {
        return false;
    }
    info!(
        "[save_manager] upgrading save {} from format {} to {}",
        save_id,
        save_format_version,
        meta_repo::CURRENT_SAVE_FORMAT_VERSION
    );
    if save_format_version < 4 {
        let seeded = ofm_core::transfers::seed_opening_ai_loan_market(game);
        info!(
            "[save_manager] seeded {} opening AI loan listings for save {}",
            seeded, save_id
        );
    }
    if save_format_version < 5 {
        // Adopt the inbox of a save written before the sent-ledger, or
        // the first advance re-announces everything still in it. Gated on
        // the format version rather than on the ledger being empty: a
        // career started from an existing save legitimately has an empty
        // ledger and a populated \`world_history\`, and seeding that would
        // suppress every World Cup the *previous* career had seen.
        ofm_core::inbox::seed_ledger_from_save(game);
    }
    if save_format_version < 7 {
        // A save from before games had a seed. Derived from the save's own
        // id rather than drawn, so the same old save is the same game
        // every time it is opened; the resave below keeps it from then on.
        game.seed = ofm_core::seed::seed_for_unseeded_save(save_id);
    }
    if save_format_version < 8 {
        // A career already in progress keeps the World Cup draws it was promised; only
        // a new game is drawn from its seed.
        game.legacy_world_cup_draw = true;
    }
    if save_format_version < 10 {
        // Grounds were a draw unrelated to reputation. Every club is resized once, the player's
        // included, by the rule a new world is built with; after the seed above, which the
        // resize is derived from. Nothing already posted to the journal is touched.
        ofm_core::stadium_capacity::resize_every_club(game.seed, &mut game.teams);
    }
    true
}

/// Rebuild a sent-ledger that had a value and lost it, before any repair sends a message.
fn backfill_lost_sent_ledger(
    db: &GameDatabase,
    game: &mut Game,
    save_id: &str,
    meta: Option<&meta_repo::GameMeta>,
    save_format_version: u32,
) -> bool {
    // A save that had a sent-ledger and lost it (its cell did not read: \`read_game\` loaded it
    // empty and kept the cell). Left empty, the next advance would announce again everything it
    // held, so it is rebuilt from the inbox, and saved now so later loads read the rebuilt one.
    // A pre-v5 save was seeded above. Before the repairs below, which may send messages and
    // are deduped by this ledger.
    let ledger_lost = save_format_version >= 5
        && meta.is_some_and(|meta| {
            crate::json_column::try_read::<std::collections::BTreeSet<String>>(
                db.conn(),
                crate::json_column::Cell::new("game_meta", "singleton", "emitted_events_json"),
                &meta.emitted_events_json,
            )
            .is_none()
        });
    if !ledger_lost {
        return false;
    }
    log::warn!(
        "[save_manager] the sent-ledger of save {save_id} did not read; rebuilt from its mail"
    );
    ofm_core::inbox::rebuild_lost_ledger(game);
    true
}

/// Retirees used to stay on the roster flagged retired (saves below format 9), and managers were
/// seeded later than some saves; archive and seed both so the roster and dugouts are complete.
fn repair_legacy_roster_and_managers(game: &mut Game) -> bool {
    let mut needs_resave = false;
    // Whatever the format version, one found on the roster is archived, so the roster only ever
    // holds people who play; the resave deletes the old active rows.
    if ofm_core::retirees::archive_legacy_retirees(game) > 0 {
        needs_resave = true;
    }
    // Before the squads are repaired, which signs free agents.
    needs_resave |= ofm_core::without_a_club::note_who_is_free(game);
    // Before any path below that appoints a manager, so the managers already in post are
    // adopted with their real start dates and not the day of this load.
    if ofm_core::board_state::adopt(game) {
        needs_resave = true;
    }
    let manager_count_before = game.managers.len();
    let assigned_manager_count_before = game
        .teams
        .iter()
        .filter(|team| team.manager_id.is_some())
        .count();

    ofm_core::ai_hiring::seed_ai_managers(game);
    if game.managers.len() != manager_count_before
        || game
            .teams
            .iter()
            .filter(|team| team.manager_id.is_some())
            .count()
            != assigned_manager_count_before
    {
        needs_resave = true;
    }

    needs_resave |= canonicalize_game_starting_xi_ids(game);
    needs_resave
}

/// Backfill the identity and finance facts a save written before them cannot carry.
fn upgrade_identities_and_finances(
    db: &GameDatabase,
    game: &mut Game,
    save_format_version: u32,
) -> Result<bool, String> {
    let mut needs_resave = false;

    let missing_weak_foot = db.needs_weak_foot_backfill()?;
    let identity_changed = if missing_weak_foot {
        player_identity::backfill_game_player_weak_feet(game)
    } else {
        player_identity::upgrade_loaded_player_identities(game)
    };
    if identity_changed || missing_weak_foot {
        needs_resave = true;
    }

    if ofm_core::football_identity::upgrade_game_football_identities(game) {
        needs_resave = true;
    }

    if ofm_core::player_rating::drop_unplayable_slot_moves(&mut game.teams) {
        needs_resave = true;
    }

    if ofm_core::finances::backfill_opening_balances(game) {
        needs_resave = true;
    }

    if ofm_core::generator::backfill_zero_staff_wages(game) {
        needs_resave = true;
    }

    if save_format_version < 6 && ofm_core::finances::apply_weekly_unit_runway_floor(game) {
        needs_resave = true;
    }

    Ok(needs_resave)
}

/// Backfill OVR/potential and re-judge the wonderkid tag on the game clock's date.
pub(crate) fn backfill_derived_player_facts(game: &mut Game, save_id: &str) -> bool {
    let mut needs_resave = false;

    // Backfill OVR/potential for players from older saves that don't have them yet.
    // Ages are reckoned on the game clock's date.
    let today = game.clock.today();
    let backfill_count = player_identity::rate_unrated_players(game);
    if backfill_count > 0 {
        info!(
            "[save_manager] backfilled OVR/potential for {} players in save {}",
            backfill_count, save_id
        );
        needs_resave = true;
    }

    // The wonderkid tag is a rule, not a stored fact: apply the current rule to every player,
    // so a save written under an older one is judged by this one.
    let retagged = game
        .players
        .iter_mut()
        .map(|player| reconcile_wonderkid_trait(player, today))
        .filter(|changed| *changed)
        .count();
    if retagged > 0 {
        info!(
            "[save_manager] re-judged the wonderkid tag for {} players in save {}",
            retagged, save_id
        );
        needs_resave = true;
    }

    needs_resave
}

/// Repair the academies, rollover day and squads, then the fixtures that repair leaves stranded.
fn repair_academies_and_calendar(
    game: &mut Game,
    save_id: &str,
    save_format_version: u32,
    played: &mut StatsState,
    on_progress: &mut impl FnMut(Progress),
) -> bool {
    let mut needs_resave = false;

    if generator::repair_opening_youth_academies(game) {
        info!(
            "[save_manager] backfilled opening youth academy players for save {}",
            save_id
        );
        needs_resave = true;
    }

    // A save from before the rollover day was kept would call every scout report current until
    // its next season end; the day comes from its last league season instead. Once: the day is
    // then saved.
    if ofm_core::end_of_season::backfill_last_season_rollover(game) {
        info!("[save_manager] backfilled the last season rollover day for save {save_id}");
        needs_resave = true;
    }

    // Through format 10 the stored figure was remaining room. Only this season's
    // fees belong in the limit, so the rollover day must already be known.
    // apply_save_format_upgrades flags the same write that saves the new format.
    if save_format_version < 11 {
        // Freeze the old date boundary before lifting. A later hire can backfill
        // a missing day, and new fees can arrive on the rollover day itself.
        let prefix = game
            .last_season_rollover_on
            .as_deref()
            .and_then(|day| {
                game.cash_journal
                    .iter()
                    .rposition(|post| post.date.as_str() <= day)
            })
            .map_or(0, |last| last + 1);
        game.last_season_rollover_journal_len = Some(u32::try_from(prefix).unwrap_or(u32::MAX));
        ofm_core::transfers::lift_transfer_budgets_by_settled_spend(game);
    }

    // After the rollover day, which it starts from. Worked out alike at every load until the
    // career is saved again, so it asks for no write of its own.
    ofm_core::end_of_season::backfill_world_year(game);

    // A save written before the squad floor was enforced can open with
    // clubs already short of it. Before the stranded-fixture repair below:
    // that one plays matches with the squads, and may not sign anybody itself.
    if ofm_core::squad_floor::repair_squads_on_load(game) {
        info!("[save_manager] brought short squads up to the floor in save {save_id}");
        needs_resave = true;
    }

    // LAST of the data backfills, and that ordering is load-bearing. The repair plays each
    // stranded match with the clubs' squads, and the resave makes the results permanent. So
    // whatever a side is picked from, positions and academy players included, must already be
    // there.
    //
    // Unconditional, not gated on the save format: "no fixture stays Scheduled in the past" is
    // an invariant, not a one-time migration, so this also heals a future regression of the
    // class #608 was. Idempotent, so a load that finds nothing does not resave.
    let repaired_fixtures =
        ofm_core::catchup::repair_stranded_fixtures_with_progress(game, on_progress);
    played.append(repaired_fixtures.stats);
    if repaired_fixtures.count > 0 {
        info!(
            "[save_manager] repaired {} fixture(s) left scheduled in the past for save {}",
            repaired_fixtures.count, save_id
        );
        needs_resave = true;
    }

    // After the stranded fixtures are resolved, so that what remains unplayed is the calendar
    // from here on. Matches inside the rest window, or on an international window, move to the
    // earliest legal day; each is recorded as postponed and the user is told once. Idempotent.
    let repaired_calendar = ofm_core::calendar_repair::repair_loaded_calendar(game);
    if repaired_calendar > 0 {
        info!(
            "[save_manager] moved {} clashing fixture(s) for save {}",
            repaired_calendar, save_id
        );
        needs_resave = true;
    }

    needs_resave
}

/// Writes a repaired career. The statistics of the matches its repair `played` go in with it, after
/// the ones the file holds: a result in the table with nobody's statistics behind it is never saved.
/// Returns the career's statistics when that took reading them, so that the load need not read them
/// again.
fn write_repaired(
    db: &GameDatabase,
    game: &Game,
    played: StatsState,
    save_id: &str,
    save_name: &str,
) -> Result<Option<StatsState>, String> {
    if played.team_matches().next().is_none() {
        GamePersistenceWriter::write_game(db, game, save_id, save_name)?;
        return Ok(None);
    }
    let mut stats = GamePersistenceReader::read_stats_state(db)?;
    stats.append(played);
    GamePersistenceWriter::write_game_and_stats(db, game, &stats, save_id, save_name)?;
    Ok(Some(stats))
}

/// Tell the player once about data the loader had to set aside, after every repair has run.
fn announce_set_aside_cells(db: &GameDatabase, game: &mut Game) {
    // After the rebuild of a lost sent-ledger above, the version seeding and every repair, so
    // the notice is judged against the finished ledger. (Sent before the rebuild, it would be
    // deduped the same way, since the rebuild adopts the inbox the notice is in; after is
    // simply the order that needs no such argument.) Not a reason to resave: the next save
    // keeps the notice, and a load that is never saved tells the player again, since they
    // never kept it.
    let kept_cells = crate::json_column::unreadable_cells(db.conn()).unwrap_or_else(|error| {
        log::warn!("[save_manager] could not count the save's set-aside cells: {error}");
        Vec::new()
    });
    ofm_core::save_notice::announce_set_aside_data(game, kept_cells.len());
}

/// `error`, for a career that opened and then did not read: once it had to be upgraded first, the
/// player is told of the copy that was kept.
fn not_read(error: String, upgraded_now: bool, entry: &SaveEntry) -> String {
    if !upgraded_now {
        return error;
    }
    // A full disk fails a read too: SQLite sorts in temporary files.
    log::error!(
        "[save_manager] {} was to be upgraded and did not load: {error}",
        entry.db_filename
    );
    crate::save_load_error::SaveLoadError::NotLoadedAfterUpgrade.i18n_key()
}

fn remove_orphaned_sidecars(database: &Path) {
    for suffix in crate::save_copy::SQLITE_SIDECARS {
        let path = crate::save_copy::sidecar(database, suffix);
        // A full save in another window can bring the database back between
        // removals. Check the database last, just before each removal.
        if matches!(crate::save_copy::regular_file_present(&path), Ok(true))
            && crate::save_copy::is_absent(database)
            && let Err(error) = fs::remove_file(&path)
        {
            log::warn!("[save_manager] could not remove {path:?}: {error}");
        }
    }
}

impl SaveManager {
    /// Initialize the SaveManager without blocking startup on a missing save index.
    pub fn init(saves_dir: &Path) -> Result<Self, String> {
        fs::create_dir_all(saves_dir).map_err(|_| SAVE_MANAGER_UNAVAILABLE_ERROR.to_string())?;
        let save_index = SaveIndexManager::init(saves_dir)?;

        Ok(Self {
            saves_dir: saves_dir.to_path_buf(),
            save_index,
            opened: HashMap::new(),
            accepting_saves: true,
        })
    }

    /// A request to exit can return before the process stops. Keep queued saves
    /// from starting in that gap, even after the caller releases the manager lock.
    pub fn stop_accepting_saves(&mut self) {
        self.accepting_saves = false;
    }

    fn ensure_open(&self) -> Result<(), String> {
        if !self.accepting_saves {
            return Err(SAVE_MANAGER_UNAVAILABLE_ERROR.to_string());
        }
        Ok(())
    }

    fn ensure_save_index_ready(&mut self) -> Result<(), String> {
        self.ensure_open()?;
        self.save_index.ensure_loaded()
    }

    /// The saves this build's index lists on disk now, with nothing written: with no index, the
    /// files are listed as a rebuild would list them, and no missing names are filled in.
    pub fn saves_on_disk(&self) -> Result<Vec<SaveEntry>, String> {
        Ok(self.save_index.read_on_disk()?.saves)
    }

    /// Keep retries from inspecting a copy in progress (#1640).
    pub fn guard_index_writes_with(&mut self, lock_path: PathBuf) {
        self.save_index.guard_writes_with(lock_path);
    }

    /// The save files that could not be read when the saves were last listed, by file name: the
    /// menu names them rather than leaving them out without a word (#1640).
    pub fn unread_save_files(&self) -> Vec<String> {
        self.save_index.unread_files().to_vec()
    }

    pub fn uncompared_save_files(&self) -> Vec<String> {
        self.save_index.uncompared_files()
    }

    /// How many bytes are kept of a career from before it was upgraded (#1704), or `None` when
    /// nothing is: deleting the career deletes that too, and says so first. Looked up in the index
    /// on disk: another window can have copied the career here. An error when nobody can tell, and
    /// when that index no longer names the file this window lists, which is the one it would delete.
    pub fn bytes_kept_from_before_upgrades(&self, save_id: &str) -> Result<Option<u64>, String> {
        let saves = self.saves_on_disk()?;
        let on_disk = saves.iter().find(|entry| entry.id == save_id);
        if let Some(listed) = self.save_index.find(save_id)
            && on_disk.is_none_or(|entry| entry.db_filename != listed.db_filename)
        {
            log::warn!(
                "[save_manager] {save_id} is no longer listed as {}",
                listed.db_filename
            );
            return Err(crate::save_load_error::SaveLoadError::Unknown.i18n_key());
        }
        // An entry that names no save of the folder has no copies either.
        let Some(Ok(file)) = on_disk.map(|entry| self.file_to_write(entry)) else {
            return Ok(None);
        };
        crate::before_upgrade::bytes_kept(&file).map_err(|error| {
            log::warn!("[save_manager] the copies of {file:?} could not be listed: {error}");
            crate::save_load_error::SaveLoadError::Unknown.i18n_key()
        })
    }

    /// List all save entries.
    pub fn list_saves(&self) -> &[SaveEntry] {
        self.save_index.list_saves()
    }

    /// Where a save's database file lives, or `None` if no such save is indexed.
    ///
    /// Exists so the bug-report bundler can attach the active save without working out for itself
    /// which file that is.
    pub fn save_db_path(&self, save_id: &str) -> Option<PathBuf> {
        self.file_of(&self.career_opened(save_id).ok()?).ok()
    }

    /// [`Self::career_opened`], or the file a career in play was opened from when the list no longer
    /// names it: another window deleted the career, and a full save brings it back.
    fn career_to_save(&self, save_id: &str) -> Result<SaveEntry, String> {
        self.career_opened(save_id)
            .or_else(|not_listed| self.opened.get(save_id).cloned().ok_or(not_listed))
    }

    /// The entry of the career `save_id` as it is played here: the listed one, unless the career
    /// was opened from another file.
    fn career_opened(&self, save_id: &str) -> Result<SaveEntry, String> {
        let listed = self
            .save_index
            .find(save_id)
            .ok_or_else(|| save_not_found_error(save_id))?;
        Ok(match self.opened.get(save_id) {
            Some(opened) if opened.db_filename != listed.db_filename => opened.clone(),
            _ => listed.clone(),
        })
    }

    /// Where `entry`'s file is. Not found when there is none, or when the entry names something that
    /// is not the game's to open or delete, which only an edited index does (#1709).
    fn file_of(&self, entry: &SaveEntry) -> Result<PathBuf, String> {
        match named_file(&self.saves_dir, &entry.db_filename) {
            NamedFile::Save(path) => Ok(path),
            NamedFile::Free(_) | NamedFile::NotASave => Err(save_not_found_error(&entry.id)),
        }
    }

    /// Where a full save of `entry` goes: its file, there or not.
    fn file_to_write(&self, entry: &SaveEntry) -> Result<PathBuf, String> {
        match named_file(&self.saves_dir, &entry.db_filename) {
            NamedFile::Save(path) | NamedFile::Free(path) => Ok(path),
            NamedFile::NotASave => Err(save_not_found_error(&entry.id)),
        }
    }

    /// A save's in-game time progress, read from its database. `None` when the
    /// save is not indexed, its file is gone, or its meta row is unreadable: a
    /// save that cannot be read for progress still lists, just without dates.
    pub fn save_progress(&self, save_id: &str) -> Option<SaveProgress> {
        // The listed file, which Load Game opens. A career in play can have come from another one.
        let db_path = self.file_of(self.save_index.find(save_id)?).ok()?;
        // SQLite puts files beside a save with a write-ahead log even to read it. The game never
        // makes such a save; another program can.
        if crate::save_copy::uses_write_ahead_log(&db_path) {
            return None;
        }
        // Read-only: listing saves must never migrate or write a save file.
        let conn = Connection::open_with_flags(&db_path, OpenFlags::SQLITE_OPEN_READ_ONLY).ok()?;
        // A save another window is writing is listed without its dates this once: the wait, five
        // seconds unless told otherwise, would be for each such save with the saves locked.
        conn.busy_timeout(Duration::ZERO).ok()?;
        // Only the two date columns: a save written before a later game_meta migration
        // (such as board_json) still lists its progress, and no future migration can hide it.
        let (start_raw, game_date) = conn
            .query_row(
                "SELECT start_date, game_date FROM game_meta WHERE id = 'singleton'",
                [],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
            )
            .ok()?;
        let start = Moment::parse_rfc3339(&start_raw)?;
        let current = Moment::parse_rfc3339(&game_date)?;
        let days_elapsed = u32::try_from(current.whole_days_since(start)).unwrap_or(0);
        Some(SaveProgress {
            game_date,
            days_elapsed,
        })
    }

    /// The folder this manager keeps its save files in.
    pub fn saves_dir(&self) -> &Path {
        &self.saves_dir
    }

    /// Read the index from disk now. Another window of this build (or an MCP agent) may have
    /// written it since this one loaded it. Import decisions need the current files before a
    /// copy lands or a delete selects its file. For a read that must never publish a rebuild,
    /// use [`Self::saves_on_disk`].
    pub fn reread_index(&mut self) -> Result<(), String> {
        self.ensure_open()?;
        self.save_index.reload()
    }

    /// Whether the index lists a save stored in this file.
    pub(crate) fn lists_save_file(&self, db_filename: &str) -> bool {
        self.save_index
            .list_saves()
            .iter()
            .any(|entry| entry.db_filename == db_filename)
    }

    /// Index a save file that was put into this manager's folder from elsewhere: a copy from
    /// another build's folder (#583). The file is read the way an index rebuild reads it, which
    /// migrates it to this build's schema.
    ///
    /// `Ok(true)` when the index now lists the save under this file. `Ok(false)` when it already
    /// lists the same save under another file, which the caller should keep instead.
    ///
    /// `copied_from` is the play time the other build's index gives the save, once checked
    /// against the copied file; `None` when nothing could be checked. The entry records it as the
    /// time the copy was copied from, and takes it over the save's own game_meta time, which
    /// saving stamps a moment earlier: a copy neither build has played since compares equal
    /// (#583).
    pub(crate) fn adopt_save_file(
        &mut self,
        db_path: &Path,
        copied_from: Option<&str>,
    ) -> Result<bool, String> {
        self.ensure_save_index_ready()?;
        // First what an index rebuild asks of a file, so its more specific reasons (no game_meta
        // row, a schema that does not validate) are the ones reported.
        let mut entry = crate::save_index::validate_db_file(db_path)?;
        if let Some(copied_from) = copied_from {
            entry.last_played_at = copied_from.to_string();
            entry.copied_from_played_at = copied_from.to_string();
        }
        // Then what load_game asks: the same format gate, since a save's schema can match this
        // build's while its format is newer; and a career that reads back, which an index rebuild
        // does not need but a copy that promises a playable save does.
        check_loadable(db_path)?;
        // The importer only adopts an existing file if it was unlisted. A listed
        // destination here was absent and has just been published without replacing anything.
        let destination_was_listed = self.lists_save_file(&entry.db_filename);
        self.save_index
            .record_if_absent(entry, destination_was_listed)
    }

    pub fn load_saves(&mut self) -> Result<Vec<SaveEntry>, String> {
        // The listing is where a save named as not read just now is tried again (#1640).
        self.ensure_open()?;
        self.save_index.retry_unread()?;
        let missing: Vec<_> = self
            .save_index
            .list_saves()
            .iter()
            .filter(|save| !save.names_known && save.team_name.is_empty())
            .cloned()
            .collect();
        for save in missing {
            if let Err(error) = self.save_index.backfill_names(&save) {
                log::warn!(
                    "[save_manager] failed to persist metadata backfill for save {}: {}",
                    save.id,
                    error
                );
            }
        }

        Ok(self.save_index.list_saves().to_vec())
    }

    /// Create a new save from the current in-memory Game state.
    /// Returns the save_id.
    pub fn create_save(&mut self, game: &Game, save_name: &str) -> Result<String, String> {
        self.ensure_save_index_ready()?;

        let save_id = uuid::Uuid::new_v4().to_string();
        let db_filename = format!("{}.db", save_id);
        let db_path = self.saves_dir.join(&db_filename);
        let mut persisted_game = game.clone();

        canonicalize_game_starting_xi_ids(&mut persisted_game);

        let db = GameDatabase::open(&db_path)?;
        GamePersistenceWriter::write_game(&db, &persisted_game, &save_id, save_name)?;
        drop(db);

        let checksum = compute_checksum(&db_path)?;
        let now = crate::metadata_time_now();
        let (manager_name, team_name) = save_entry_metadata_from_game(game);

        let entry = SaveEntry {
            id: save_id.clone(),
            name: save_name.to_string(),
            manager_name,
            team_name,
            names_known: true,
            db_filename,
            checksum,
            created_at: now.clone(),
            last_played_at: now,
            copied_from_played_at: String::new(),
        };

        if let Err(error) = self.save_index.record_new_save(entry.clone()) {
            let _ = fs::remove_file(&db_path);
            return Err(error);
        }
        self.opened.insert(save_id.clone(), entry);

        Ok(save_id)
    }

    pub fn create_save_with_stats(
        &mut self,
        game: &Game,
        stats: &StatsState,
        save_name: &str,
    ) -> Result<String, String> {
        self.ensure_save_index_ready()?;

        let save_id = uuid::Uuid::new_v4().to_string();
        let db_filename = format!("{}.db", save_id);
        let db_path = self.saves_dir.join(&db_filename);
        let total_timer = Instant::now();

        let clone_timer = Instant::now();
        let mut persisted_game = game.clone();
        canonicalize_game_starting_xi_ids(&mut persisted_game);
        let clone_ms = clone_timer.elapsed().as_millis();

        let db_open_timer = Instant::now();
        let db = GameDatabase::open(&db_path)?;
        let db_open_ms = db_open_timer.elapsed().as_millis();

        let write_timer = Instant::now();
        GamePersistenceWriter::write_game_and_stats(
            &db,
            &persisted_game,
            stats,
            &save_id,
            save_name,
        )?;
        let write_ms = write_timer.elapsed().as_millis();
        drop(db);

        let checksum_timer = Instant::now();
        let checksum = compute_checksum(&db_path)?;
        let checksum_ms = checksum_timer.elapsed().as_millis();

        let now = crate::metadata_time_now();
        let (manager_name, team_name) = save_entry_metadata_from_game(game);

        let index_timer = Instant::now();
        let entry = SaveEntry {
            id: save_id.clone(),
            name: save_name.to_string(),
            manager_name,
            team_name,
            names_known: true,
            db_filename,
            checksum,
            created_at: now.clone(),
            last_played_at: now,
            copied_from_played_at: String::new(),
        };
        if let Err(error) = self.save_index.record_new_save(entry.clone()) {
            let _ = fs::remove_file(&db_path);
            return Err(error);
        }
        self.opened.insert(save_id.clone(), entry);
        let index_ms = index_timer.elapsed().as_millis();

        info!(
            "[save_manager] create_save_with_stats save_id={} clone_ms={} db_open_ms={} write_ms={} checksum_ms={} index_ms={} total_ms={}",
            save_id,
            clone_ms,
            db_open_ms,
            write_ms,
            checksum_ms,
            index_ms,
            total_timer.elapsed().as_millis()
        );

        Ok(save_id)
    }

    /// Save the current Game state to an existing save.
    pub fn save_game(&mut self, game: &Game, save_id: &str) -> Result<(), String> {
        self.ensure_save_index_ready()?;

        let entry = self.career_to_save(save_id)?;
        let db_path = self.file_to_write(&entry)?;
        let save_name = entry.name.clone();
        let mut persisted_game = game.clone();

        canonicalize_game_starting_xi_ids(&mut persisted_game);

        snapshot_db_before_write(&db_path)?;
        let db = GameDatabase::open(&db_path)?;
        GamePersistenceWriter::write_game(&db, &persisted_game, save_id, &save_name)?;
        drop(db);

        let checksum = compute_checksum(&db_path)?;
        let now = crate::metadata_time_now();
        let (manager_name, team_name) = save_entry_metadata_from_game(game);

        self.save_index.record_saved_game(SaveEntry {
            id: save_id.to_string(),
            name: save_name,
            manager_name,
            team_name,
            names_known: true,
            db_filename: entry.db_filename.clone(),
            checksum,
            created_at: entry.created_at.clone(),
            last_played_at: now,
            copied_from_played_at: entry.copied_from_played_at,
        })?;
        Ok(())
    }

    pub fn save_stats_state(&mut self, stats: &StatsState, save_id: &str) -> Result<(), String> {
        self.ensure_save_index_ready()?;

        let entry = self.career_opened(save_id)?;
        let db_path = self.file_of(&entry)?;
        snapshot_db_before_write(&db_path)?;
        let db = GameDatabase::open(&db_path)?;
        GamePersistenceWriter::write_stats_state(&db, stats)?;
        drop(db);

        let checksum = compute_checksum(&db_path)?;
        let now = crate::metadata_time_now();
        self.save_index.update_save(SaveEntry {
            checksum,
            last_played_at: now,
            ..entry
        })?;

        Ok(())
    }

    pub fn save_game_with_stats(
        &mut self,
        game: &Game,
        stats: &StatsState,
        save_id: &str,
    ) -> Result<(), String> {
        self.ensure_save_index_ready()?;

        let entry = self.career_to_save(save_id)?;
        let db_path = self.file_to_write(&entry)?;
        let total_timer = Instant::now();

        let clone_timer = Instant::now();
        let mut persisted_game = game.clone();
        canonicalize_game_starting_xi_ids(&mut persisted_game);
        let clone_ms = clone_timer.elapsed().as_millis();

        snapshot_db_before_write(&db_path)?;

        let db_open_timer = Instant::now();
        let db = GameDatabase::open(&db_path)?;
        let db_open_ms = db_open_timer.elapsed().as_millis();

        let write_timer = Instant::now();
        GamePersistenceWriter::write_game_and_stats(
            &db,
            &persisted_game,
            stats,
            save_id,
            &entry.name,
        )?;
        let write_ms = write_timer.elapsed().as_millis();
        drop(db);

        let checksum_timer = Instant::now();
        let checksum = compute_checksum(&db_path)?;
        let checksum_ms = checksum_timer.elapsed().as_millis();

        let now = crate::metadata_time_now();
        let (manager_name, team_name) = save_entry_metadata_from_game(game);

        let index_timer = Instant::now();
        self.save_index.record_saved_game(SaveEntry {
            id: save_id.to_string(),
            name: entry.name,
            manager_name,
            team_name,
            names_known: true,
            db_filename: entry.db_filename,
            checksum,
            created_at: entry.created_at,
            last_played_at: now,
            copied_from_played_at: entry.copied_from_played_at,
        })?;
        let index_ms = index_timer.elapsed().as_millis();

        info!(
            "[save_manager] save_game_with_stats save_id={} clone_ms={} db_open_ms={} write_ms={} checksum_ms={} index_ms={} total_ms={}",
            save_id,
            clone_ms,
            db_open_ms,
            write_ms,
            checksum_ms,
            index_ms,
            total_timer.elapsed().as_millis()
        );

        Ok(())
    }

    pub fn load_stats_state(&mut self, save_id: &str) -> Result<StatsState, String> {
        self.ensure_save_index_ready()?;

        let entry = self.career_opened(save_id)?;
        self.stats_in(&entry)
    }

    fn stats_in(&self, entry: &SaveEntry) -> Result<StatsState, String> {
        let db = GameDatabase::open(&self.file_of(entry)?)?;
        GamePersistenceReader::read_stats_state(&db)
    }

    /// Load a career: its game and its statistics, from the one file listed for it. That file is
    /// the one it is saved to from here on, but only once both are read: until then the career in
    /// play is still the one from before.
    pub fn load_career(&mut self, save_id: &str) -> Result<(Game, StatsState), String> {
        self.load_career_with_progress(save_id, &mut |_| {})
    }

    /// [`Self::load_career`], telling `on_progress` of each day whose missed matches are played. It is
    /// never told anything when the career missed none.
    pub fn load_career_with_progress(
        &mut self,
        save_id: &str,
        on_progress: &mut impl FnMut(Progress),
    ) -> Result<(Game, StatsState), String> {
        let (game, stats, entry, upgraded_now) = self.read_career(save_id, on_progress)?;
        let stats = match stats {
            Some(stats) => stats,
            None => self
                .stats_in(&entry)
                .map_err(|error| not_read(error, upgraded_now, &entry))?,
        };
        self.opened.insert(save_id.to_string(), entry);
        Ok((game, stats))
    }

    /// [`Self::load_career`], for a caller with no use for the statistics.
    pub fn load_game(&mut self, save_id: &str) -> Result<Game, String> {
        self.load_career(save_id).map(|(game, _)| game)
    }

    /// The listed career `save_id`, upgraded and repaired, with its statistics if the repair had to
    /// read them, the entry it was read from and whether this upgraded it.
    fn read_career(
        &mut self,
        save_id: &str,
        on_progress: &mut impl FnMut(Progress),
    ) -> Result<(Game, Option<StatsState>, SaveEntry, bool), String> {
        self.ensure_save_index_ready()?;

        let entry = self
            .save_index
            .find(save_id)
            .ok_or_else(|| save_not_found_error(save_id))?
            .clone();

        let db_path = self.file_of(&entry)?;

        // Classify load failures (corrupted vs incompatible version) so the UI
        // can explain why, rather than showing a single generic error.
        let to_migrate = has_older_tables(&db_path);
        let db = GameDatabase::open_save(&db_path).map_err(|error| error.i18n_key())?;
        // The save format is restamped only once the whole load is done, so an older one says that
        // this load upgrades the career, or that one before it began to.
        let upgraded_now = to_migrate
            || matches!(
                meta_repo::load_meta(db.conn()),
                Ok(Some(meta)) if meta.save_format_version < meta_repo::CURRENT_SAVE_FORMAT_VERSION
            );
        let (game, stats) = self
            .read_opened(db, &entry, &db_path, on_progress)
            .map_err(|error| not_read(error, upgraded_now, &entry))?;
        Ok((game, stats, entry, upgraded_now))
    }

    /// The career in `db`, opened from `db_path`: read, repaired, and saved again when that changed it,
    /// with its statistics if the repair had to read them.
    fn read_opened(
        &mut self,
        db: GameDatabase,
        entry: &SaveEntry,
        db_path: &Path,
        on_progress: &mut impl FnMut(Progress),
    ) -> Result<(Game, Option<StatsState>), String> {
        let (save_id, save_name) = (entry.id.as_str(), entry.name.clone());
        db.reclaim_free_space();
        let mut game = GamePersistenceReader::read_game(&db)
            .map_err(|_| crate::save_load_error::SaveLoadError::MissingData.i18n_key())?;

        // Save-format gate: reject saves from a newer build whose format this
        // build can't understand, and flag older saves so the migrations below
        // are restamped at the current format on resave.
        let meta = meta_repo::load_meta(db.conn())?;
        let save_format_version = readable_save_format(meta.as_ref())?;
        let mut played = StatsState::default();
        let needs_resave = apply_load_upgrades(
            &db,
            &mut game,
            save_id,
            meta.as_ref(),
            save_format_version,
            &mut played,
            on_progress,
        )?;

        drop(db);

        let mut stats = None;
        if needs_resave {
            snapshot_db_before_write(db_path)?;
            let db = GameDatabase::open(db_path)?;
            stats = write_repaired(&db, &game, played, save_id, &save_name)?;
            game.cash_journal_dirty_ids.clear();
            drop(db);

            let checksum = compute_checksum(db_path)?;
            let now = crate::metadata_time_now();
            let (manager_name, team_name) = save_entry_metadata_from_game(&game);

            self.save_index.record_saved_game(SaveEntry {
                id: save_id.to_string(),
                name: save_name,
                manager_name,
                team_name,
                names_known: true,
                db_filename: entry.db_filename.clone(),
                checksum,
                created_at: entry.created_at.clone(),
                last_played_at: now,
                copied_from_played_at: String::new(),
            })?;
        }

        Ok((game, stats))
    }

    /// Delete a save (removes DB file and index entry).
    /// The copies kept of it from before an upgrade go too, which the player is told first
    /// ([`Self::bytes_kept_from_before_upgrades`]).
    pub fn delete_save(&mut self, save_id: &str) -> Result<bool, String> {
        self.ensure_save_index_ready()?;

        let entry = match self.save_index.find(save_id) {
            Some(e) => e.clone(),
            None => return Ok(false),
        };

        // An entry that names no save of the folder is only forgotten.
        let file = self.file_of(&entry).ok();
        if let Some(path) = &file {
            fs::remove_file(path).map_err(|_| SAVE_DELETE_ERROR.to_string())?;
        }

        self.finish_deletion(&entry, file.as_deref())
    }

    fn finish_deletion(
        &mut self,
        entry: &SaveEntry,
        removed: Option<&Path>,
    ) -> Result<bool, String> {
        if let Some(path) = removed {
            remove_orphaned_sidecars(path);
        }
        let update = self.save_index.remove_save(&entry.id);
        // The index write can fail or wait behind a full save in another window.
        // Only a career still gone at that point loses its kept copies.
        if let NamedFile::Free(path) = named_file(&self.saves_dir, &entry.db_filename) {
            crate::before_upgrade::delete_copies(&path);
        }
        update?;
        self.opened.remove(&entry.id);
        Ok(true)
    }

    /// Create a new game by loading an existing save, stripping session data,
    /// and resetting the clock. Returns the loaded Game with clean session state.
    /// This does NOT create a new save — the caller should use `create_save` afterwards.
    ///
    /// The custom tactics library is kept (maintainer ruling on #883): it is the manager's own
    /// toolkit, not something the old career was told.
    pub fn new_game_from_save(&mut self, source_save_id: &str) -> Result<Game, String> {
        let (mut game, ..) = self.read_career(source_save_id, &mut |_| {})?;

        // Strip session-specific data
        game.messages.clear();
        // The archive is inbox history too: a new career must not show the old career's mail.
        game.archived_messages.clear();
        // The sent-ledger records what *this career* has been told, so it is
        // session state like the inbox it guards. Carried over, the new career
        // would silently never receive anything the old one already saw — its
        // board objectives briefing, its season summaries, a World Cup result in
        // a year the previous save had reached.
        game.emitted_events.clear();
        game.news.clear();
        game.scouting_assignments.clear();
        game.youth_scouting_assignments.clear();
        game.scouted_players.clear();
        game.board_objectives.clear();
        game.days_since_last_job_offer = None;

        // A new career is a new game: its World Cups are drawn from its own seed, whatever the
        // save it began from did.
        game.legacy_world_cup_draw = false;
        // It keeps the save's tactics library and owns no browser one, so the old browser library
        // is never copied into it.
        game.legacy_tactics_imported = true;

        // Reset clock to start date
        game.clock.current_date = game.clock.start_date;

        // Reset manager
        game.manager.satisfaction = 100;
        game.manager.fan_approval = 50;
        game.manager.career_stats = Default::default();
        game.manager.career_history.clear();
        game.sync_user_manager_record();

        // Reset team season data
        for team in &mut game.teams {
            team.form.clear();
            team.season_income = 0;
            team.season_expenses = 0;
        }

        // Reset player stats
        for player in &mut game.players {
            player.reset_season_totals();
            player.transfer_listed = false;
            player.loan_listed = false;
            player.transfer_offers.clear();
            player.loan_offers.clear();
            if let Some(loan) = player.active_loan.take() {
                for team in &mut game.teams {
                    team.remove_player_references(&player.id);
                }
                player.team_id = Some(loan.parent_team_id);
            }
        }
        ofm_core::transfers::seed_opening_ai_loan_market(&mut game);

        // The stints and forecasts are the old career's history: the new one starts from the
        // managers now in post, on the reset clock.
        ofm_core::board_state::restart(&mut game);

        // Clear league (will be regenerated)
        game.league = None;
        Ok(game)
    }
}

pub(crate) fn canonicalize_game_starting_xi_ids(game: &mut Game) -> bool {
    let players_by_id: HashMap<String, Player> = game
        .players
        .iter()
        .cloned()
        .map(|player| (player.id.clone(), player))
        .collect();
    let mut changed = false;

    for team in &mut game.teams {
        changed |= canonicalize_team_starting_xi_ids(team, &players_by_id);
    }

    changed
}

fn canonicalize_team_starting_xi_ids(
    team: &mut domain::team::Team,
    players_by_id: &HashMap<String, Player>,
) -> bool {
    let row_lengths = formation_row_lengths(&team.formation);
    let slots = team_slots(team);
    let mut row_start_index = 0;
    let mut changed = false;

    for row_length in row_lengths {
        if row_length < 2 {
            row_start_index += row_length;
            continue;
        }

        let left_index = row_start_index;
        let right_index = row_start_index + row_length - 1;
        let left_slot = slots.get(left_index);
        let right_slot = slots.get(right_index);

        row_start_index += row_length;

        let (Some(left_slot), Some(right_slot)) = (left_slot, right_slot) else {
            continue;
        };

        if !is_mirrored_side_pair(left_slot, right_slot) {
            continue;
        }

        let left_player = team
            .starting_xi_ids
            .get(left_index)
            .and_then(|id| players_by_id.get(id));
        let right_player = team
            .starting_xi_ids
            .get(right_index)
            .and_then(|id| players_by_id.get(id));

        let (Some(left_player), Some(right_player)) = (left_player, right_player) else {
            continue;
        };

        let current_fit = effective_rating_for_assignment(left_player, left_slot)
            + effective_rating_for_assignment(right_player, right_slot);
        let swapped_fit = effective_rating_for_assignment(left_player, right_slot)
            + effective_rating_for_assignment(right_player, left_slot);

        if swapped_fit > current_fit {
            team.starting_xi_ids.swap(left_index, right_index);
            changed = true;
        }
    }

    changed
}

fn is_mirrored_side_pair(left_position: &Position, right_position: &Position) -> bool {
    matches!(
        (left_position, right_position),
        (Position::LeftBack, Position::RightBack)
            | (Position::LeftWingBack, Position::RightWingBack)
            | (Position::LeftMidfielder, Position::RightMidfielder)
            | (Position::LeftWinger, Position::RightWinger)
    )
}

/// Whether `load_game` can open this save, asked the way `load_game` asks it: opened with
/// `open_save` (a version this build knows, and tables that match it), a format this build reads,
/// and a career that reads back. An index rebuild lists a file without asking this, so it is asked
/// wherever a save is chosen to be listed: a copy brought in from another build (#583), and the
/// copy listed when two files hold one save (#1492).
pub(crate) fn check_loadable(db_path: &Path) -> Result<(), String> {
    match loadability(db_path, GameDatabase::open_save) {
        Loadability::Loads => Ok(()),
        Loadability::Refused(key) | Loadability::NotRead(key) => Err(key),
    }
}

/// What [`check_loadable`] finds, as an index rebuild needs it: whether a save that does not
/// load was refused for what the file holds, or could not be read just now. `check_loadable`
/// answers "missing data" for both, since the player is told the same either way; a rebuild
/// lists the first and names the second for another try (#1640).
pub(crate) enum Loadability {
    Loads,
    /// A newer format, tables that contradict the save's version, or a career not in the file
    /// (no meta row, no manager, a date that is not one). Carries `check_loadable`'s key.
    Refused(String),
    /// Anything else: an open or a migration that failed, or a read of the game that failed.
    /// Carries `check_loadable`'s key.
    NotRead(String),
}

/// `open` is `GameDatabase::open_save`, or its like for a throwaway copy.
pub(crate) fn loadability(
    db_path: &Path,
    open: fn(&Path) -> Result<GameDatabase, SaveLoadError>,
) -> Loadability {
    let db = match open(db_path) {
        Ok(db) => db,
        Err(
            error @ (SaveLoadError::IncompatibleVersion { .. }
            | SaveLoadError::IncompatibleLayout { .. }),
        ) => return Loadability::Refused(error.i18n_key()),
        Err(error) => return Loadability::NotRead(error.i18n_key()),
    };
    let meta = match meta_repo::load_meta(db.conn()) {
        Ok(meta) => meta,
        Err(key) => return Loadability::NotRead(key),
    };
    if let Err(key) = readable_save_format(meta.as_ref()) {
        return Loadability::Refused(key);
    }
    match GamePersistenceReader::read_game(&db) {
        Ok(_) => Loadability::Loads,
        Err(key) if crate::game_persistence::names_absent_data(&key) => {
            Loadability::Refused(SaveLoadError::MissingData.i18n_key())
        }
        Err(_) => Loadability::NotRead(SaveLoadError::MissingData.i18n_key()),
    }
}

/// The save's format version, or the "made by a newer version" error when this build cannot
/// read that format. A save without a `game_meta` row counts as the current format.
fn readable_save_format(meta: Option<&meta_repo::GameMeta>) -> Result<u32, String> {
    let save_format_version = meta.map_or(meta_repo::CURRENT_SAVE_FORMAT_VERSION, |meta| {
        meta.save_format_version
    });
    if save_format_version > meta_repo::CURRENT_SAVE_FORMAT_VERSION {
        return Err(SaveLoadError::IncompatibleVersion {
            save_version: i64::from(save_format_version),
            supported: i64::from(meta_repo::CURRENT_SAVE_FORMAT_VERSION),
        }
        .i18n_key());
    }
    Ok(save_format_version)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repositories::{competition_repo, staff_repo, team_repo};
    use domain::date::Day;
    use domain::league::{Fixture, FixtureCompetition, FixtureStatus, League, StandingEntry};
    use domain::player::{Footedness, Player, PlayerAttributes, Position, SquadRole};
    use domain::staff::{StaffAttributes, StaffRole};
    use domain::stats::{PlayerMatchStatsRecord, StatsState, TeamMatchStatsRecord};
    use domain::team::Team;
    use ofm_core::clock::GameClock;
    use ofm_core::game::{
        BoardObjective, ObjectiveType, ScoutingAssignment, YouthScoutingAssignment,
    };
    use rusqlite::params;

    fn db_file_count(dir: &std::path::Path) -> usize {
        fs::read_dir(dir)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|entry| entry.path().extension().and_then(|ext| ext.to_str()) == Some("db"))
            .count()
    }

    #[test]
    fn save_db_path_points_at_the_file_for_that_save() {
        // The bug-report bundler attaches whatever this returns, so resolving to the wrong save
        // would attach a career the player did not choose.
        let dir = tempfile::tempdir().unwrap();
        let mut sm = SaveManager::init(dir.path()).unwrap();
        let save_id = sm.create_save(&sample_game(), "Career").unwrap();

        let path = sm.save_db_path(&save_id).expect("a path for a known save");

        assert_eq!(path.parent(), Some(dir.path()));
        assert!(path.exists(), "{path:?}");
        assert_eq!(path.extension().and_then(|e| e.to_str()), Some("db"));
    }

    #[test]
    fn save_db_path_is_none_for_an_id_that_is_not_indexed() {
        // A stale id must resolve to nothing rather than to some other save's file.
        let dir = tempfile::tempdir().unwrap();
        let mut sm = SaveManager::init(dir.path()).unwrap();
        sm.create_save(&sample_game(), "Career").unwrap();

        assert!(sm.save_db_path("not-a-real-save-id").is_none());
    }

    #[test]
    fn save_db_path_distinguishes_two_saves() {
        let dir = tempfile::tempdir().unwrap();
        let mut sm = SaveManager::init(dir.path()).unwrap();
        let first = sm.create_save(&sample_game(), "First").unwrap();
        let second = sm.create_save(&sample_game(), "Second").unwrap();

        assert_ne!(
            sm.save_db_path(&first).unwrap(),
            sm.save_db_path(&second).unwrap()
        );
    }

    /// Given a save whose career started 2026-07-01 and has played until 2026-08-15
    /// When its progress is read
    /// Then the in-game date and the 45 days between start and now come back.
    #[test]
    fn save_progress_reports_the_in_game_date_and_days_for_a_save() {
        let dir = tempfile::tempdir().unwrap();
        let mut sm = SaveManager::init(dir.path()).unwrap();
        let save_id = sm.create_save(&sample_game(), "Career").unwrap();

        let progress = sm
            .save_progress(&save_id)
            .expect("progress for a readable save");

        // Dates are stored as `to_rfc3339()` output, which uses a `+00:00` offset, not `Z`.
        assert_eq!(progress.game_date, "2026-08-15T00:00:00+00:00");
        assert_eq!(progress.days_elapsed, 45);
    }

    /// Given an id that is not in the index
    /// When its progress is read
    /// Then nothing comes back rather than another save's dates.
    #[test]
    fn save_progress_is_none_for_an_id_that_is_not_indexed() {
        let dir = tempfile::tempdir().unwrap();
        let mut sm = SaveManager::init(dir.path()).unwrap();
        sm.create_save(&sample_game(), "Career").unwrap();

        assert!(sm.save_progress("not-a-real-save-id").is_none());
    }

    /// Given a save whose database file has been removed
    /// When its progress is read
    /// Then nothing comes back rather than a failure.
    #[test]
    fn save_progress_is_none_when_the_save_database_file_is_missing() {
        let dir = tempfile::tempdir().unwrap();
        let mut sm = SaveManager::init(dir.path()).unwrap();
        let save_id = sm.create_save(&sample_game(), "Career").unwrap();
        fs::remove_file(sm.save_db_path(&save_id).unwrap()).unwrap();

        assert!(sm.save_progress(&save_id).is_none());
    }

    /// Given a save written by a build whose game_meta has no board_json column
    /// When its progress is read
    /// Then the in-game date and days still come back, rather than the row silently disappearing.
    #[test]
    fn save_progress_survives_a_save_without_the_board_json_column() {
        let dir = tempfile::tempdir().unwrap();
        let mut sm = SaveManager::init(dir.path()).unwrap();
        let save_id = sm.create_save(&sample_game(), "Career").unwrap();
        // Drop the column a later migration added, the way an older build's save lacks it.
        rusqlite::Connection::open(sm.save_db_path(&save_id).unwrap())
            .unwrap()
            .execute("ALTER TABLE game_meta DROP COLUMN board_json", [])
            .unwrap();

        let progress = sm
            .save_progress(&save_id)
            .expect("progress for a save that predates board_json");

        assert_eq!(progress.game_date, "2026-08-15T00:00:00+00:00");
        assert_eq!(progress.days_elapsed, 45);
    }

    /// Given a career in play, and a list that has since come to name a later copy of it
    /// When its progress is read
    /// Then it is the copy's: that is the file the row stands for, and the one it would load.
    #[test]
    fn save_progress_is_read_from_the_file_the_list_names() {
        let dir = tempfile::tempdir().unwrap();
        let mut sm = SaveManager::init(dir.path()).unwrap();
        let save_id = sm.create_save(&sample_game(), "Career").unwrap();
        let copy = dir.path().join("copy.db");
        fs::copy(sm.save_db_path(&save_id).unwrap(), &copy).unwrap();
        Connection::open(&copy)
            .unwrap()
            .execute_batch(
                "UPDATE game_meta SET game_date = '2026-09-01T00:00:00+00:00',
                                      last_played_at = '2099-03-01T18:00:00+00:00';",
            )
            .unwrap();
        fs::remove_file(dir.path().join("save_index.json")).unwrap();
        sm.reread_index().unwrap();
        assert_eq!(sm.list_saves()[0].db_filename, "copy.db");

        let progress = sm.save_progress(&save_id).expect("the copy's progress");

        assert_eq!(progress.game_date, "2026-09-01T00:00:00+00:00");
        assert_eq!(progress.days_elapsed, 62);
    }

    fn file_names_in(folder: &Path) -> std::collections::BTreeSet<std::ffi::OsString> {
        fs::read_dir(folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect()
    }

    /// Given a save another program left with a write-ahead log, which even a read-only connection
    ///       adds files to
    /// When its progress is read
    /// Then there is none, and nothing was put beside the save.
    #[test]
    fn save_progress_leaves_no_file_beside_a_save_with_a_write_ahead_log() {
        let dir = tempfile::tempdir().unwrap();
        let mut sm = SaveManager::init(dir.path()).unwrap();
        let save_id = sm.create_save(&sample_game(), "Career").unwrap();
        let conn = Connection::open(sm.save_db_path(&save_id).unwrap()).unwrap();
        conn.pragma_update(None, "journal_mode", "WAL").unwrap();
        drop(conn);
        let before = file_names_in(dir.path());

        let progress = sm.save_progress(&save_id);

        assert_eq!(file_names_in(dir.path()), before);
        assert_eq!(progress, None);
    }

    /// Given a save another window is writing
    /// When its progress is read
    /// Then there is none for now, at once: the whole list waits behind this read.
    #[test]
    fn save_progress_does_not_wait_for_a_save_being_written() {
        let dir = tempfile::tempdir().unwrap();
        let mut sm = SaveManager::init(dir.path()).unwrap();
        let save_id = sm.create_save(&sample_game(), "Career").unwrap();
        let other_window = Connection::open(sm.save_db_path(&save_id).unwrap()).unwrap();
        other_window.execute_batch("BEGIN EXCLUSIVE").unwrap();
        let asked = Instant::now();

        let progress = sm.save_progress(&save_id);

        assert_eq!(progress, None);
        assert!(
            asked.elapsed() < Duration::from_secs(4),
            "it waited for the other window: {:?}",
            asked.elapsed()
        );
        other_window.execute_batch("ROLLBACK").unwrap();
        assert!(sm.save_progress(&save_id).is_some());
    }

    /// Given a career v0.2.0 saved a month after it began, with none of the columns added since
    /// When the saves are listed and its progress is read
    /// Then it is at 1 August, 31 days in, and the file is byte for byte what v0.2.0 wrote, with
    ///      nothing new beside it.
    #[test]
    fn save_progress_reads_a_v020_save_and_leaves_it_as_it_was() {
        let (saves, career) = crate::v020_saves::v020_saves();
        let written_by_v020 = fs::read(&career).unwrap();
        let mut sm = SaveManager::init(saves.path()).unwrap();
        sm.load_saves().unwrap();
        let before = file_names_in(saves.path());

        let progress = sm
            .save_progress(crate::v020_saves::SAVE_ID)
            .expect("progress for a v0.2.0 save");

        assert_eq!(progress.game_date, "2026-08-01T00:00:00+00:00");
        assert_eq!(progress.days_elapsed, 31);
        assert!(
            fs::read(&career).unwrap() == written_by_v020,
            "reading its progress changed the save"
        );
        assert_eq!(file_names_in(saves.path()), before);
    }

    /// Given a career saved on 15 August, 45 days in
    /// When it plays a week on, is saved again, and the saves folder is opened afresh
    /// Then its progress is at 22 August, 52 days in.
    #[test]
    fn save_progress_moves_on_when_the_career_is_saved_again() {
        let dir = tempfile::tempdir().unwrap();
        let mut sm = SaveManager::init(dir.path()).unwrap();
        let mut game = sample_game();
        let save_id = sm.create_save(&game, "Career").unwrap();
        assert_eq!(sm.save_progress(&save_id).unwrap().days_elapsed, 45);

        game.clock.advance_days(7);
        sm.save_game(&game, &save_id).unwrap();

        let mut reopened = SaveManager::init(dir.path()).unwrap();
        reopened.load_saves().unwrap();
        let progress = reopened.save_progress(&save_id).expect("its progress");
        assert_eq!(progress.game_date, "2026-08-22T00:00:00+00:00");
        assert_eq!(progress.days_elapsed, 52);
    }

    fn sample_game() -> Game {
        let start = Day::from_ymd(2026, 7, 1).unwrap().midnight();
        let mut clock = GameClock::new(start);
        clock.current_date = Day::from_ymd(2026, 8, 15).unwrap().midnight();

        let mut manager = domain::manager::Manager::new(
            "mgr-user".to_string(),
            "John".to_string(),
            "Smith".to_string(),
            "1990-01-15".to_string(),
            "British".to_string(),
        );
        manager.hire("team-001".to_string());

        let team = Team::new(
            "team-001".to_string(),
            "London FC".to_string(),
            "LFC".to_string(),
            "GB".to_string(),
            "London".to_string(),
            "London Stadium".to_string(),
            50000,
        );

        let player = domain::player::Player::new(
            "p-001".to_string(),
            "J. Doe".to_string(),
            "John Doe".to_string(),
            "2000-01-01".to_string(),
            "GB".to_string(),
            Position::Midfielder,
            PlayerAttributes {
                pace: 70,
                stamina: 75,
                strength: 65,
                agility: 72,
                passing: 80,
                shooting: 60,
                tackling: 55,
                dribbling: 68,
                defending: 50,
                positioning: 65,
                vision: 78,
                decisions: 70,
                composure: 60,
                aggression: 55,
                teamwork: 80,
                leadership: 45,
                handling: 20,
                reflexes: 25,
                aerial: 40,
            },
        );

        let staff = domain::staff::Staff::new(
            "staff-001".to_string(),
            "Alice".to_string(),
            "Coach".to_string(),
            "1980-05-10".to_string(),
            StaffRole::Coach,
            StaffAttributes {
                coaching: 75,
                judging_ability: 60,
                judging_potential: 55,
                physiotherapy: 40,
            },
        );

        Game::new(
            clock,
            manager,
            vec![team],
            vec![player],
            vec![staff],
            vec![],
        )
    }

    fn sample_game_with_league() -> Game {
        let start = Day::from_ymd(2026, 7, 1).unwrap().midnight();
        let clock = GameClock::new(start);
        let mut manager = domain::manager::Manager::new(
            "mgr-user".to_string(),
            "John".to_string(),
            "Smith".to_string(),
            "1990-01-15".to_string(),
            "British".to_string(),
        );
        manager.hire("team-001".to_string());

        let team_one = Team::new(
            "team-001".to_string(),
            "London FC".to_string(),
            "LFC".to_string(),
            "GB".to_string(),
            "London".to_string(),
            "London Stadium".to_string(),
            50000,
        );
        let team_two = Team::new(
            "team-002".to_string(),
            "Rivals FC".to_string(),
            "RFC".to_string(),
            "GB".to_string(),
            "Manchester".to_string(),
            "Rivals Stadium".to_string(),
            42000,
        );

        let league = League {
            id: "league-current".to_string(),
            name: "Premier Division".to_string(),
            season: 2027,
            fixtures: vec![Fixture {
                id: "fix-current".to_string(),
                matchday: 1,
                date: "2027-08-15".to_string(),
                home_team_id: "team-001".to_string(),
                away_team_id: "team-002".to_string(),
                competition: FixtureCompetition::League,
                status: FixtureStatus::Scheduled,
                result: None,
                ..Default::default()
            }],
            standings: vec![
                StandingEntry::new("team-001".to_string()),
                StandingEntry::new("team-002".to_string()),
            ],
            transfer_log: vec![],
            transfer_rumours: vec![],
            ..Default::default()
        };

        let mut game = Game::new(
            clock,
            manager,
            vec![team_one, team_two],
            vec![],
            vec![],
            vec![],
        );
        game.league = Some(league);
        game
    }

    /// Given an old Apertura with a result and the return match still to play,
    /// When a fresh save manager loads the career,
    /// Then both fixtures and the table survive and the next edition still has two meetings.
    #[test]
    fn loading_an_old_apertura_keeps_its_matches_table_and_return_leg() {
        assert_an_old_apertura_survives_loading(true);
    }

    /// Given the same Apertura in a save from before calendars were stored,
    /// When a fresh save manager loads the career,
    /// Then its two meetings are read from the fixtures, and it survives the same way.
    #[test]
    fn loading_an_old_apertura_without_a_calendar_keeps_its_two_meetings() {
        assert_an_old_apertura_survives_loading(false);
    }

    fn assert_an_old_apertura_survives_loading(stored_calendar: bool) {
        let mut game = sample_game_with_league();
        let start = Day::from_ymd(2033, 2, 1).unwrap().midnight();
        game.clock = GameClock::new(start);
        game.clock.advance_days(1);
        let id = "ar-d1-apertura";
        let definition = serde_json::from_value(serde_json::json!({
            "id": id, "name": "Apertura", "type": "League", "scope": "Domestic",
            "countryId": "AR", "format": {"kind": "LeagueTable"},
            "seasonStartMonth": 2, "seasonStartDay": 1,
            "participants": {"explicit": ["team-001", "team-002"]},
            "calendar": {"division": {"familyId": "ar-league", "tier": 1, "phase": "opening"},
                         "windowEnd": {"month": 6, "day": 30}}
        }))
        .unwrap();
        let mut table = generator::build_explicit_competition(&definition, 2033, start).unwrap();
        if !stored_calendar {
            table.calendar = None;
        }
        table.fixtures[0].status = FixtureStatus::Completed;
        table.fixtures[0].result = Some(domain::league::MatchResult {
            home_goals: 2,
            ..Default::default()
        });
        table.standings[0].record_result(2, 0);
        table.standings[1].record_result(0, 2);
        assert_eq!(table.fixtures.len(), 2);
        assert_eq!(table.fixtures[1].status, FixtureStatus::Scheduled);
        let matches = serde_json::to_value(&table.fixtures).unwrap();
        let standings = serde_json::to_value(&table.standings).unwrap();
        game.competitions = vec![table];
        game.sync_legacy_league();
        let dir = tempfile::tempdir().unwrap();
        let save_id = SaveManager::init(dir.path())
            .unwrap()
            .create_save(&game, "Career")
            .unwrap();

        let mut loaded = SaveManager::init(dir.path())
            .unwrap()
            .load_game(&save_id)
            .unwrap();
        let half = loaded.competition_by_id_mut(id).unwrap();
        assert_eq!(serde_json::to_value(&half.fixtures).unwrap(), matches);
        assert_eq!(serde_json::to_value(&half.standings).unwrap(), standings);
        assert_eq!(ofm_core::schedule::league_table_legs(half), 2);
        let next = Day::from_ymd(2034, 2, 1).unwrap();
        ofm_core::schedule::regenerate_league_for_season(half, 2034, next);
        assert_eq!(half.fixtures.len(), 2);
    }

    fn sample_game_with_ai_loan_candidates() -> Game {
        let mut game = sample_game();
        game.players[0].team_id = Some("team-001".to_string());
        game.players[0].stage_contract_end(Some("2028-06-30".to_string()));
        game.teams.push(Team::new(
            "team-002".to_string(),
            "Rivals FC".to_string(),
            "RFC".to_string(),
            "GB".to_string(),
            "Manchester".to_string(),
            "Rivals Stadium".to_string(),
            42000,
        ));

        for (id, date_of_birth) in [
            ("ai-loan-1", "2007-01-01"),
            ("ai-loan-2", "2006-01-01"),
            ("ai-loan-3", "2005-01-01"),
        ] {
            let mut player = make_opening_repair_player(id, Position::Midfielder, date_of_birth);
            player.team_id = Some("team-002".to_string());
            player.stage_contract_end(Some("2028-06-30".to_string()));
            game.players.push(player);
        }

        game
    }

    fn sample_stats_state() -> StatsState {
        StatsState::from_records(
            vec![PlayerMatchStatsRecord {
                fixture_id: "fix-current".to_string(),
                season: 2027,
                matchday: 1,
                date: "2027-08-15".to_string(),
                competition: FixtureCompetition::League,
                player_id: "p-001".to_string(),
                team_id: "team-001".to_string(),
                opponent_team_id: "team-002".to_string(),
                home_team_id: "team-001".to_string(),
                away_team_id: "team-002".to_string(),
                home_goals: 2,
                away_goals: 1,
                minutes_played: 90,
                goals: 1,
                assists: 1,
                shots: 4,
                shots_on_target: 2,
                passes_completed: 38,
                passes_attempted: 44,
                tackles_won: 3,
                interceptions: 2,
                fouls_committed: 1,
                yellow_cards: 0,
                red_cards: 0,
                rating: 7.8,
            }],
            vec![TeamMatchStatsRecord {
                fixture_id: "fix-current".to_string(),
                season: 2027,
                matchday: 1,
                date: "2027-08-15".to_string(),
                competition: FixtureCompetition::League,
                team_id: "team-001".to_string(),
                opponent_team_id: "team-002".to_string(),
                home_team_id: "team-001".to_string(),
                away_team_id: "team-002".to_string(),
                goals_for: 2,
                goals_against: 1,
                possession_pct: 54,
                shots: 12,
                shots_on_target: 6,
                passes_completed: 410,
                passes_attempted: 470,
                tackles_won: 15,
                interceptions: 9,
                fouls_committed: 11,
                yellow_cards: 2,
                red_cards: 0,
            }],
        )
    }

    fn make_lineup_player(id: &str, position: Position, footedness: Footedness) -> Player {
        let mut player = Player::new(
            id.to_string(),
            id.to_uppercase(),
            format!("Player {}", id),
            "2000-01-01".to_string(),
            "GB".to_string(),
            position.clone(),
            PlayerAttributes {
                pace: 70,
                stamina: 70,
                strength: 70,
                agility: 70,
                passing: 70,
                shooting: 70,
                tackling: 70,
                dribbling: 70,
                defending: 70,
                positioning: 70,
                vision: 70,
                decisions: 70,
                composure: 70,
                aggression: 70,
                teamwork: 70,
                leadership: 70,
                handling: 20,
                reflexes: 20,
                aerial: 70,
            },
        );
        player.natural_position = position;
        player.footedness = footedness;
        player.weak_foot = 1;
        player.team_id = Some("team-001".to_string());
        player
    }

    fn sample_game_with_side_specific_starting_xi(mirrored: bool) -> Game {
        let start = Day::from_ymd(2026, 7, 1).unwrap().midnight();
        let clock = GameClock::new(start);
        let mut manager = domain::manager::Manager::new(
            "mgr-user".to_string(),
            "John".to_string(),
            "Smith".to_string(),
            "1990-01-15".to_string(),
            "British".to_string(),
        );
        manager.hire("team-001".to_string());

        let mut team = Team::new(
            "team-001".to_string(),
            "London FC".to_string(),
            "LFC".to_string(),
            "GB".to_string(),
            "London".to_string(),
            "London Stadium".to_string(),
            50000,
        );
        team.formation = "4-4-2".to_string();
        team.starting_xi_ids = if mirrored {
            vec![
                "gk", "rb", "cb1", "cb2", "lb", "rm", "cm1", "cm2", "lm", "st1", "st2",
            ]
        } else {
            vec![
                "gk", "lb", "cb1", "cb2", "rb", "lm", "cm1", "cm2", "rm", "st1", "st2",
            ]
        }
        .into_iter()
        .map(str::to_string)
        .collect();

        let players = vec![
            make_lineup_player("gk", Position::Goalkeeper, Footedness::Right),
            make_lineup_player("lb", Position::LeftBack, Footedness::Left),
            make_lineup_player("cb1", Position::CenterBack, Footedness::Right),
            make_lineup_player("cb2", Position::CenterBack, Footedness::Right),
            make_lineup_player("rb", Position::RightBack, Footedness::Right),
            make_lineup_player("lm", Position::LeftMidfielder, Footedness::Left),
            make_lineup_player("cm1", Position::CentralMidfielder, Footedness::Right),
            make_lineup_player("cm2", Position::CentralMidfielder, Footedness::Right),
            make_lineup_player("rm", Position::RightMidfielder, Footedness::Right),
            make_lineup_player("st1", Position::Striker, Footedness::Right),
            make_lineup_player("st2", Position::Striker, Footedness::Right),
        ];

        Game::new(clock, manager, vec![team], players, vec![], vec![])
    }

    fn make_opening_repair_player(id: &str, position: Position, date_of_birth: &str) -> Player {
        let mut player = Player::new(
            id.to_string(),
            id.to_uppercase(),
            format!("Player {}", id),
            date_of_birth.to_string(),
            "GB".to_string(),
            position,
            PlayerAttributes {
                pace: 70,
                stamina: 70,
                strength: 70,
                agility: 70,
                passing: 70,
                shooting: 70,
                tackling: 70,
                dribbling: 70,
                defending: 70,
                positioning: 70,
                vision: 70,
                decisions: 70,
                composure: 70,
                aggression: 70,
                teamwork: 70,
                leadership: 70,
                handling: 20,
                reflexes: 20,
                aerial: 70,
            },
        );
        player.team_id = Some("team-001".to_string());
        player.squad_role = SquadRole::Senior;
        player
    }

    fn sample_opening_save_without_youth_academy() -> Game {
        let start = Day::from_ymd(2026, 7, 1).unwrap().midnight();
        let clock = GameClock::new(start);
        let mut manager = domain::manager::Manager::new(
            "mgr-user".to_string(),
            "John".to_string(),
            "Smith".to_string(),
            "1990-01-15".to_string(),
            "British".to_string(),
        );
        manager.hire("team-001".to_string());

        let team = Team::new(
            "team-001".to_string(),
            "London FC".to_string(),
            "LFC".to_string(),
            "GB".to_string(),
            "London".to_string(),
            "London Stadium".to_string(),
            50000,
        );

        let players = vec![
            make_opening_repair_player("gk", Position::Goalkeeper, "2002-01-01"),
            make_opening_repair_player("def", Position::Defender, "2008-01-01"),
            make_opening_repair_player("mid", Position::Midfielder, "2007-01-01"),
            make_opening_repair_player("fwd", Position::Forward, "2006-01-01"),
            make_opening_repair_player("senior", Position::Defender, "2000-01-01"),
        ];

        Game::new(clock, manager, vec![team], players, vec![], vec![])
    }

    /// Given a second-season career saved before the rollover day was kept, whose league season
    ///      finished on 22 May 2026
    /// When the save is loaded
    /// Then the day is taken from that season and written back to the file (read with plain SQL,
    ///      not by loading again), so it is backfilled once, not on every load.
    ///
    /// A freshly created save trips other backfills that resave anyway, so the save is settled by
    /// one load first and the day cleared behind `load_game`'s back: on the second load the
    /// backfill's own resave flag is the only thing that can write it, which is what this pins.
    #[test]
    fn loading_an_old_career_backfills_its_rollover_day_and_persists_it() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        let mut sm = SaveManager::init(&saves_dir).unwrap();
        let mut game = sample_game();
        let clubs = ["team-001".to_string(), "team-002".to_string()];
        game.competitions.push(domain::league::League::new(
            "division-one".to_string(),
            "Division One".to_string(),
            2026,
            &clubs,
        ));
        game.edition_archive
            .push(domain::edition_archive::CompletedEdition {
                competition_id: "division-one".to_string(),
                season: 2025,
                completed_on: "2026-05-22".to_string(),
                champion_id: "team-002".to_string(),
                participant_ids: clubs.to_vec(),
                standings: vec![],
                groups: vec![],
                knockout_rounds: vec![],
                fixtures: vec![],
            });
        game.last_season_rollover_on = None;
        let save_id = sm.create_save(&game, "Career").unwrap();
        let db_path = saves_dir.join(format!("{save_id}.db"));
        sm.load_game(&save_id).unwrap();
        GameDatabase::open_save(&db_path)
            .unwrap()
            .conn()
            .execute(
                "UPDATE game_meta SET last_season_rollover_on = NULL, world_year_json = '{}'",
                [],
            )
            .unwrap();

        let loaded = sm.load_game(&save_id).unwrap();

        assert_eq!(
            loaded.last_season_rollover_on.as_deref(),
            Some("2026-05-22")
        );
        let db = GameDatabase::open_save(&db_path).unwrap();
        let stored: Option<String> = db
            .conn()
            .query_row("SELECT last_season_rollover_on FROM game_meta", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(stored.as_deref(), Some("2026-05-22"));
    }

    /// Given a saved career whose young prospect has an S-tier ceiling but no wonderkid tag, and
    /// whose other young player carries the tag with a ceiling below the S tier,
    /// When the save is loaded,
    /// Then the rule is applied on load: the first gets the tag and the second loses it.
    #[test]
    fn loading_a_save_applies_the_wonderkid_rule() {
        use domain::player::PlayerTrait;

        let dir = tempfile::tempdir().unwrap();
        let mut sm = SaveManager::init(&dir.path().join("saves")).unwrap();
        let mut game = sample_game();
        let mut second = game.players[0].clone();
        second.id = "p-002".to_string();
        game.players.push(second);
        let today = game.clock.today();
        let born = format!("{}-01-01", today.year() - 19);
        let ids: Vec<String> = game.players.iter().take(2).map(|p| p.id.clone()).collect();
        for (n, player) in game.players.iter_mut().take(2).enumerate() {
            // Their identity is already upgraded, so loading leaves the ratings below as set.
            ofm_core::player_identity::upgrade_player_identity(player, None);
            player.date_of_birth = born.clone();
            player.traits.retain(|t| *t != PlayerTrait::Wonderkid);
            if n == 0 {
                player.ovr = 65;
                player.potential = 85;
            } else {
                player.ovr = 60;
                player.potential = 75;
                player.traits.push(PlayerTrait::Wonderkid);
            }
        }
        let save_id = sm.create_save(&game, "Career").unwrap();

        let loaded = SaveManager::init(&dir.path().join("saves"))
            .unwrap()
            .load_game(&save_id)
            .unwrap();

        let has_tag = |id: &str| {
            loaded
                .players
                .iter()
                .find(|p| p.id == id)
                .unwrap()
                .traits
                .contains(&PlayerTrait::Wonderkid)
        };
        assert!(
            has_tag(&ids[0]),
            "the S-tier prospect was not tagged on load"
        );
        assert!(!has_tag(&ids[1]), "the stale tag was kept on load");
    }

    /// Given a career saved after each of three days, each day adding a match and an article
    /// (and reading the previous one)
    /// When a second manager, with no memory of those saves, loads the file
    /// Then it holds exactly the matches and articles in memory, none twice and none missing.
    #[test]
    fn stats_and_news_saved_day_by_day_reload_exactly_as_they_were() {
        use domain::news::{NewsArticle, NewsCategory};

        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        let mut sm = SaveManager::init(&saves_dir).unwrap();

        let mut game = sample_game();
        let mut stats = StatsState::default();
        let save_id = sm.create_save_with_stats(&game, &stats, "Career").unwrap();

        let day_one = sample_stats_state();
        for day in 0..3 {
            let mut player = day_one.player_matches().next().unwrap().into_owned();
            player.fixture_id = format!("fix-{day}");
            let mut team = day_one.team_matches().next().unwrap().into_owned();
            team.fixture_id = format!("fix-{day}");
            stats.append(StatsState::from_records(vec![player], vec![team]));

            if let Some(previous) = game.news.last_mut() {
                previous.read = true;
            }
            game.news.push(NewsArticle::new(
                format!("news-{day}"),
                format!("Headline {day}"),
                String::new(),
                String::new(),
                "2027-08-15".to_string(),
                NewsCategory::MatchReport,
            ));
            sm.save_game_with_stats(&game, &stats, &save_id).unwrap();
        }

        let mut fresh = SaveManager::init(&saves_dir).unwrap();
        let loaded_stats = fresh.load_stats_state(&save_id).unwrap();
        let loaded = fresh.load_game(&save_id).unwrap();

        let mut fixtures: Vec<_> = loaded_stats
            .player_matches()
            .map(|r| r.fixture_id)
            .collect();
        fixtures.sort();
        assert_eq!(fixtures, ["fix-0", "fix-1", "fix-2"]);
        assert_eq!(loaded_stats.team_matches().len(), 3);

        let mut articles: Vec<_> = loaded.news.iter().map(|a| (a.id.clone(), a.read)).collect();
        articles.sort();
        assert_eq!(
            articles,
            [
                ("news-0".to_string(), true),
                ("news-1".to_string(), true),
                ("news-2".to_string(), false),
            ]
        );
    }

    /// Given a career whose stats alone are saved after each of two matches (the live-match path),
    /// When a second manager, with no memory of those saves, loads the stats,
    /// Then both matches are there, once each.
    #[test]
    fn stats_saved_on_their_own_reload_exactly_as_they_were() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        let mut sm = SaveManager::init(&saves_dir).unwrap();
        let save_id = sm
            .create_save_with_stats(&sample_game(), &StatsState::default(), "Career")
            .unwrap();

        let mut stats = StatsState::default();
        for fixture in ["fix-0", "fix-1"] {
            let mut player = sample_stats_state()
                .player_matches()
                .next()
                .unwrap()
                .into_owned();
            player.fixture_id = fixture.to_string();
            let mut team = sample_stats_state()
                .team_matches()
                .next()
                .unwrap()
                .into_owned();
            team.fixture_id = fixture.to_string();
            stats.append(StatsState::from_records(vec![player], vec![team]));
            sm.save_stats_state(&stats, &save_id).unwrap();
        }

        let loaded = SaveManager::init(&saves_dir)
            .unwrap()
            .load_stats_state(&save_id)
            .unwrap();

        let mut fixtures: Vec<_> = loaded.player_matches().map(|r| r.fixture_id).collect();
        fixtures.sort();
        assert_eq!(fixtures, ["fix-0", "fix-1"]);
        assert_eq!(loaded.team_matches().len(), 2);
    }

    /// Removing someone from `game.staff` has to survive the save.
    ///
    /// Staff were written with `INSERT OR REPLACE` and read back whole, with no
    /// delete anywhere in `db/`, so anyone removed in memory was resurrected by
    /// the next load. The free-agent market is where that showed: it is cleared
    /// and redrawn every 30 days, but the clear never reached disk, so a loaded
    /// save listed every candidate ever generated and the list only ever grew.
    #[test]
    fn a_staff_member_removed_from_the_game_stays_removed_after_a_reload() {
        use domain::staff::{Staff, StaffAttributes, StaffRole};

        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        let mut sm = SaveManager::init(&saves_dir).unwrap();

        let attributes = StaffAttributes {
            coaching: 60,
            judging_ability: 60,
            judging_potential: 60,
            physiotherapy: 20,
        };
        let mut promoted = Staff::new(
            "staff-departed".to_string(),
            "Marco".to_string(),
            "Rossi".to_string(),
            "1980-01-01".to_string(),
            StaffRole::AssistantManager,
            attributes.clone(),
        );
        promoted.team_id = Some("team-001".to_string());
        let mut kept = Staff::new(
            "staff-kept".to_string(),
            "Amy".to_string(),
            "Coach".to_string(),
            "1985-01-01".to_string(),
            StaffRole::Coach,
            attributes,
        );
        kept.team_id = Some("team-001".to_string());

        let mut game = sample_game();
        game.staff = vec![promoted, kept];
        let save_id = sm.create_save(&game, "Career").unwrap();

        game.staff.retain(|member| member.id != "staff-departed");
        sm.save_game(&game, &save_id).unwrap();

        let loaded = sm.load_game(&save_id).unwrap();
        assert!(
            !loaded
                .staff
                .iter()
                .any(|member| member.id == "staff-departed"),
            "the removed staff member came back on load"
        );
        assert_eq!(loaded.staff.len(), 1, "staff list grew across the save");
    }

    fn listed_career() -> Game {
        let mut game = crate::save_copy::tests::career();
        game.manager.first_name = "Sam".into();
        game.manager.last_name = "Vale".into();
        game.manager.refresh_display_name();
        game.teams[0].name = "Alpha FC".into();
        game
    }

    fn old_list(folder: &Path, game: &Game) -> (SaveManager, String) {
        old_list_with_names(folder, game, "Sam Vale", None)
    }

    fn old_list_with_names(
        folder: &Path,
        game: &Game,
        manager_name: &str,
        team_name: Option<&str>,
    ) -> (SaveManager, String) {
        let mut writer = SaveManager::init(folder).unwrap();
        let id = writer.create_save(game, "Career A").unwrap();
        let mut index = serde_json::json!({
            "version": 1,
            "saves": [{
                "id": id,
                "name": "Career A",
                "manager_name": manager_name,
                "db_filename": format!("{id}.db"),
                "checksum": "stale",
                "created_at": "2026-01-01",
                "last_played_at": "2026-01-02"
            }]
        });
        if let Some(name) = team_name {
            index["saves"][0]["team_name"] = name.into();
        }
        fs::write(folder.join("save_index.json"), index.to_string()).unwrap();
        (SaveManager::init(folder).unwrap(), id)
    }

    fn list_with_checks(manager: &mut SaveManager, expected: usize) -> SaveEntry {
        manager.save_index.start_counting_checks();
        let mut listed = manager.load_saves().unwrap();
        assert_eq!(
            SaveIndexManager::checks(),
            expected,
            "copies made to check saves"
        );
        assert_eq!(listed.len(), 1);
        listed.remove(0)
    }

    /// Given an old list with no club field
    /// When the player opens the list and restarts the app
    /// Then the club is read once and kept on disk.
    #[test]
    fn an_old_list_reads_the_club_once() {
        let dir = tempfile::tempdir().unwrap();
        let (mut saves, id) = old_list(dir.path(), &listed_career());

        let entry = list_with_checks(&mut saves, 1);
        assert_eq!(entry.id, id);
        assert_eq!(entry.team_name, "Alpha FC");
        let mut restarted = SaveManager::init(dir.path()).unwrap();
        assert_eq!(list_with_checks(&mut restarted, 0), entry);
    }

    /// Given an older build that stored the club name without a lookup flag
    /// When the list opens
    /// Then the stored name is enough to skip the copy.
    #[test]
    fn an_old_list_that_names_the_club_needs_no_lookup() {
        let dir = tempfile::tempdir().unwrap();
        let (mut saves, _) =
            old_list_with_names(dir.path(), &listed_career(), "Sam Vale", Some("Alpha FC"));

        assert_eq!(list_with_checks(&mut saves, 0).team_name, "Alpha FC");
    }

    /// Given an old list and a career in a newer format, which this build refuses to load
    /// When the player opens the list
    /// Then the club is still read, and only once.
    #[test]
    fn a_newer_builds_career_is_named_after_one_read() {
        let dir = tempfile::tempdir().unwrap();
        let (mut saves, id) = old_list(dir.path(), &listed_career());
        stamp_format(&saves, &id, meta_repo::CURRENT_SAVE_FORMAT_VERSION + 1);

        assert_eq!(list_with_checks(&mut saves, 1).team_name, "Alpha FC");
        assert_eq!(list_with_checks(&mut saves, 0).team_name, "Alpha FC");
    }

    /// Given an older list with an empty club name and a busy save
    /// When the writer releases the file
    /// Then the next visit tries again and keeps the result across a restart.
    #[test]
    fn a_busy_clubless_save_is_retried_until_read() {
        let dir = tempfile::tempdir().unwrap();
        let (mut saves, id) =
            old_list_with_names(dir.path(), &clubless_career(), "Sam Vale", Some(""));
        let writer = Connection::open(saves.save_db_path(&id).unwrap()).unwrap();
        writer.execute_batch("BEGIN EXCLUSIVE").unwrap();
        assert!(list_with_checks(&mut saves, 1).team_name.is_empty());

        drop(writer);
        let entry = list_with_checks(&mut saves, 1);
        assert!(entry.team_name.is_empty());
        let mut restarted = SaveManager::init(dir.path()).unwrap();
        assert_eq!(list_with_checks(&mut restarted, 0), entry);
    }

    /// Given a lost index and a career in a newer format, which this build refuses to load
    /// When the list is rebuilt
    /// Then it shows the manager and the club, and a restart reads nothing again.
    #[test]
    fn a_rebuild_names_a_newer_builds_career() {
        let dir = tempfile::tempdir().unwrap();
        let mut writer = SaveManager::init(dir.path()).unwrap();
        let id = writer.create_save(&listed_career(), "Career A").unwrap();
        stamp_format(&writer, &id, meta_repo::CURRENT_SAVE_FORMAT_VERSION + 1);
        fs::remove_file(dir.path().join("save_index.json")).unwrap();

        let mut saves = SaveManager::init(dir.path()).unwrap();
        let entry = list_with_checks(&mut saves, 1);
        assert_eq!(entry.manager_name, "Sam Vale");
        assert_eq!(entry.team_name, "Alpha FC");
        let mut restarted = SaveManager::init(dir.path()).unwrap();
        assert_eq!(list_with_checks(&mut restarted, 0), entry);
    }

    /// Given a lost index and a career whose manager can't be found in its file
    /// When the list is rebuilt, and the file holds him again after a restart
    /// Then the rebuilt list has no names, and the next visit reads them.
    #[test]
    fn a_rebuild_leaves_names_it_can_not_read_for_later() {
        let dir = tempfile::tempdir().unwrap();
        let mut writer = SaveManager::init(dir.path()).unwrap();
        let id = writer.create_save(&listed_career(), "Career A").unwrap();
        let file = writer.save_db_path(&id).unwrap();
        let change = |sql: &str| Connection::open(&file).unwrap().execute(sql, []).unwrap();
        change("UPDATE game_meta SET manager_id = '-' || manager_id");
        fs::remove_file(dir.path().join("save_index.json")).unwrap();
        let mut saves = SaveManager::init(dir.path()).unwrap();
        let rebuilt = saves.load_saves().unwrap();
        assert_eq!(rebuilt.len(), 1);
        assert!(rebuilt[0].team_name.is_empty());

        change("UPDATE game_meta SET manager_id = substr(manager_id, 2)");
        let mut restarted = SaveManager::init(dir.path()).unwrap();
        assert_eq!(list_with_checks(&mut restarted, 1).team_name, "Alpha FC");
    }

    fn clubless_career() -> Game {
        let mut game = listed_career();
        game.manager.fire("2026-07-01");
        game
    }

    /// Given a new career saved without a club
    /// When the player opens the list
    /// Then it shows the manager without copying the file for a club name.
    #[test]
    fn a_new_clubless_career_needs_no_name_lookup() {
        let dir = tempfile::tempdir().unwrap();
        let mut saves = SaveManager::init(dir.path()).unwrap();
        let id = saves.create_save(&clubless_career(), "Career A").unwrap();

        let entry = list_with_checks(&mut saves, 0);
        assert_eq!(entry.id, id);
        assert_eq!(entry.manager_name, "Sam Vale");
        assert!(entry.team_name.is_empty());
        let mut restarted = SaveManager::init(dir.path()).unwrap();
        assert_eq!(list_with_checks(&mut restarted, 0), entry);
    }

    /// Given an old list that already names the manager
    /// When the first lookup finds no club
    /// Then neither the next visit nor a restart reads the career again.
    #[test]
    fn an_old_list_remembers_no_club_after_one_read() {
        let dir = tempfile::tempdir().unwrap();
        let (mut saves, _) = old_list(dir.path(), &clubless_career());

        let entry = list_with_checks(&mut saves, 1);
        assert_eq!(entry.manager_name, "Sam Vale");
        assert!(entry.team_name.is_empty());
        assert_eq!(list_with_checks(&mut saves, 0), entry);
        let mut restarted = SaveManager::init(dir.path()).unwrap();
        assert_eq!(list_with_checks(&mut restarted, 0), entry);
    }

    /// Given a listed career with no club
    /// When the manager joins a club and the player saves
    /// Then the same entry shows the new club without another lookup.
    #[test]
    fn saving_after_a_hire_lists_the_new_club() {
        let dir = tempfile::tempdir().unwrap();
        let mut saves = SaveManager::init(dir.path()).unwrap();
        let mut game = clubless_career();
        let stats = StatsState::default();
        let id = saves
            .create_save_with_stats(&game, &stats, "Career A")
            .unwrap();
        assert!(list_with_checks(&mut saves, 0).team_name.is_empty());

        game.manager.hire(game.teams[0].id.clone());
        saves.save_game_with_stats(&game, &stats, &id).unwrap();

        let mut restarted = SaveManager::init(dir.path()).unwrap();
        let entry = list_with_checks(&mut restarted, 0);
        assert_eq!(entry.id, id);
        assert_eq!(entry.team_name, "Alpha FC");
    }

    /// Given two windows that both list a career with no club
    /// When the manager joins a club in one, the player saves, and the other opens its list
    /// Then the other shows the new club without reading the career.
    #[test]
    fn a_hire_in_another_window_is_listed() {
        let dir = tempfile::tempdir().unwrap();
        let mut first = SaveManager::init(dir.path()).unwrap();
        let mut game = clubless_career();
        let id = first.create_save(&game, "Career A").unwrap();
        let mut second = SaveManager::init(dir.path()).unwrap();
        assert!(list_with_checks(&mut second, 0).team_name.is_empty());

        game.manager.hire(game.teams[0].id.clone());
        first.save_game(&game, &id).unwrap();

        assert_eq!(list_with_checks(&mut second, 0).team_name, "Alpha FC");
    }

    /// Given an old entry awaiting a club lookup
    /// When a full save records that the manager has left
    /// Then the next listing already knows the result.
    #[test]
    fn a_full_save_records_the_loss_of_a_club() {
        let dir = tempfile::tempdir().unwrap();
        let (mut saves, id) = old_list(dir.path(), &listed_career());
        saves.save_game(&clubless_career(), &id).unwrap();

        let mut restarted = SaveManager::init(dir.path()).unwrap();
        assert!(list_with_checks(&mut restarted, 0).team_name.is_empty());
    }

    /// Given an old list without a club name
    /// When only statistics are saved
    /// Then the club still has to be read from the career.
    #[test]
    fn saving_statistics_leaves_a_missing_club_name_pending() {
        let dir = tempfile::tempdir().unwrap();
        let (mut saves, id) = old_list(dir.path(), &listed_career());
        saves.save_stats_state(&StatsState::default(), &id).unwrap();

        let mut restarted = SaveManager::init(dir.path()).unwrap();
        assert_eq!(list_with_checks(&mut restarted, 1).team_name, "Alpha FC");
    }

    /// Given two windows with the same old list
    /// When one finds no club and the other saves only statistics
    /// Then the second window keeps the first window's lookup on disk.
    #[test]
    fn a_stale_stats_write_keeps_a_completed_lookup() {
        let dir = tempfile::tempdir().unwrap();
        let (mut first, id) = old_list(dir.path(), &clubless_career());
        let mut second = SaveManager::init(dir.path()).unwrap();
        assert!(list_with_checks(&mut first, 1).team_name.is_empty());

        second
            .save_stats_state(&StatsState::default(), &id)
            .unwrap();

        let mut restarted = SaveManager::init(dir.path()).unwrap();
        assert!(list_with_checks(&mut restarted, 0).team_name.is_empty());
    }

    /// Given an older entry without a club name
    /// When the player saves a clubless career together with statistics
    /// Then the list knows there is no club even after a restart.
    #[test]
    fn saving_a_clubless_game_with_stats_completes_the_lookup() {
        let dir = tempfile::tempdir().unwrap();
        let (mut saves, id) = old_list(dir.path(), &clubless_career());
        saves
            .save_game_with_stats(&clubless_career(), &StatsState::default(), &id)
            .unwrap();

        let mut restarted = SaveManager::init(dir.path()).unwrap();
        assert!(list_with_checks(&mut restarted, 0).team_name.is_empty());
    }

    /// Given a clubless career and a lost index
    /// When the list is rebuilt
    /// Then the rebuild's one copy also supplies the names for later visits.
    #[test]
    fn a_rebuild_reads_a_clubless_career_only_once() {
        let dir = tempfile::tempdir().unwrap();
        let mut writer = SaveManager::init(dir.path()).unwrap();
        writer.create_save(&clubless_career(), "Career A").unwrap();
        fs::remove_file(dir.path().join("save_index.json")).unwrap();

        let mut saves = SaveManager::init(dir.path()).unwrap();
        let entry = list_with_checks(&mut saves, 1);
        assert_eq!(entry.manager_name, "Sam Vale");
        assert!(entry.team_name.is_empty());
        let mut restarted = SaveManager::init(dir.path()).unwrap();
        assert_eq!(list_with_checks(&mut restarted, 0), entry);
    }

    /// Given a clubless career copied from another folder
    /// When the importer adds the file to the list
    /// Then opening the list needs no further copy.
    #[test]
    fn an_imported_clubless_career_needs_no_name_lookup() {
        let (dir, _, id, source) = saved(&clubless_career());
        let folder = dir.path().join("target");
        let mut saves = SaveManager::init(&folder).unwrap();
        saves.ensure_save_index_ready().unwrap();
        let destination = folder.join(format!("{id}.db"));
        fs::copy(source, &destination).unwrap();
        assert!(saves.adopt_save_file(&destination, None).unwrap());

        let mut restarted = SaveManager::init(&folder).unwrap();
        let entry = list_with_checks(&mut restarted, 0);
        assert_eq!(entry.manager_name, "Sam Vale");
        assert!(entry.team_name.is_empty());
    }

    /// Given an old entry with neither name
    /// When its manager has no club
    /// Then the list fills in the manager and keeps the empty club.
    #[test]
    fn an_old_list_fills_in_a_clubless_managers_name() {
        let dir = tempfile::tempdir().unwrap();
        let mut game = clubless_career();
        game.teams.clear();
        let (mut saves, _) = old_list_with_names(dir.path(), &game, "", None);

        let entry = list_with_checks(&mut saves, 1);
        assert_eq!(entry.manager_name, "Sam Vale");
        assert!(entry.team_name.is_empty());
        assert_eq!(list_with_checks(&mut saves, 0), entry);
    }

    /// A career of two clubs, the user's and "team-002", with fifteen players each, and one league
    /// match between them, "stranded-1", still to be played a week ago. The managers a load would
    /// appoint are in post already, so the match is the one thing it has to repair.
    fn career_with_a_stranded_match() -> Game {
        let mut game = sample_game_with_league();
        game.competitions = game.league.clone().into_iter().collect();
        for team_id in ["team-001", "team-002"] {
            for ((group, _), count) in ofm_core::squad_floor::MIN_PLAYERS_PER_GROUP
                .into_iter()
                .zip([2, 5, 5, 3])
            {
                for index in 0..count {
                    let mut player = make_opening_repair_player(
                        &format!("{team_id}-{group:?}-{index}"),
                        group.clone(),
                        "1998-01-01",
                    );
                    player.team_id = Some(team_id.to_string());
                    player.stage_contract_end(Some("2030-06-30".to_string()));
                    game.players.push(player);
                }
            }
        }
        ofm_core::ai_hiring::seed_ai_managers(&mut game);
        ofm_core::football_identity::upgrade_game_football_identities(&mut game);
        let a_week_ago = game.clock.today().add_days(-7).to_iso();
        let league = game.competitions.first_mut().expect("a league");
        league.fixtures.push(Fixture {
            id: "stranded-1".to_string(),
            competition_id: league.id.clone(),
            matchday: 1,
            date: a_week_ago,
            home_team_id: "team-001".to_string(),
            away_team_id: "team-002".to_string(),
            ..Default::default()
        });
        game
    }

    /// The result of "stranded-1", which a load has settled.
    fn stranded_result(game: &Game) -> domain::league::MatchResult {
        game.competitions
            .iter()
            .flat_map(|competition| &competition.fixtures)
            .find(|fixture| fixture.id == "stranded-1")
            .and_then(|fixture| fixture.result.clone())
            .expect("the stranded match has a result")
    }

    /// How many players and clubs have statistics of the match `fixture_id` in the save's file.
    fn statistics_in_the_file(db: &GameDatabase, fixture_id: &str) -> (i64, i64) {
        let rows_in = |table: &str| -> i64 {
            db.conn()
                .query_row(
                    &format!(
                        "SELECT COUNT(*) FROM {table} AS record
                         JOIN match_stat_matches AS played ON played.id = record.match_id
                         WHERE played.fixture_id = ?1"
                    ),
                    [fixture_id],
                    |row| row.get(0),
                )
                .unwrap()
        };
        (rows_in("match_stat_players"), rows_in("match_stat_teams"))
    }

    /// Given a save with the statistics of one match, and another match left `Scheduled` a week ago
    ///       (#608)
    /// When it is loaded
    /// Then the match was played: its report and the statistics of both sides are in the career
    ///      returned and in the save's own file, after the statistics that were there, and the two
    ///      hold the same statistics
    #[test]
    fn loading_a_save_plays_a_stranded_match_and_writes_it_with_its_statistics() {
        let dir = tempfile::tempdir().unwrap();
        let mut sm = SaveManager::init(dir.path()).unwrap();
        let save_id = sm
            .create_save_with_stats(
                &career_with_a_stranded_match(),
                &sample_stats_state(),
                "Stranded Career",
            )
            .unwrap();

        let (loaded, stats) = sm.load_career(&save_id).unwrap();

        assert!(stranded_result(&loaded).report.is_some());
        let matches: Vec<&str> = stats.team_matches().map(|row| row.fixture_id).collect();
        assert_eq!(matches, ["fix-current", "stranded-1", "stranded-1"]);

        // The file itself: a second load would play the match again and prove nothing.
        let db = GameDatabase::open_save(&dir.path().join(format!("{save_id}.db"))).unwrap();
        let from_disk = GamePersistenceReader::read_game(&db).unwrap();
        assert!(stranded_result(&from_disk).report.is_some());
        let (players, clubs) = statistics_in_the_file(&db, "stranded-1");
        assert!(players >= 22, "{players} players");
        assert_eq!(clubs, 2);
        assert_eq!(statistics_in_the_file(&db, "fix-current"), (1, 1));
        assert_eq!(
            serde_json::to_value(&stats).unwrap(),
            serde_json::to_value(GamePersistenceReader::read_stats_state(&db).unwrap()).unwrap()
        );
    }

    /// Given a save with the statistics of one match and another match stranded, whose file refuses new
    ///       statistics of a club
    /// When it is loaded, and loaded again once the file takes them
    /// Then the first load fails and keeps nothing of the repair, the match still to be played and the
    ///      old statistics alone, and the second plays it and writes its statistics once
    #[test]
    fn a_repair_whose_statistics_are_not_written_is_not_kept() {
        let dir = tempfile::tempdir().unwrap();
        let mut sm = SaveManager::init(dir.path()).unwrap();
        let save_id = sm
            .create_save_with_stats(
                &career_with_a_stranded_match(),
                &sample_stats_state(),
                "Stranded Career",
            )
            .unwrap();
        let path = dir.path().join(format!("{save_id}.db"));
        let run_in_the_file = |sql: &str| {
            let db = GameDatabase::open(&path).unwrap();
            db.conn().execute_batch(sql).unwrap();
        };
        run_in_the_file(
            "CREATE TRIGGER refused BEFORE INSERT ON match_stat_teams
             BEGIN SELECT RAISE(ABORT, 'refused'); END;",
        );

        assert_eq!(
            sm.load_career(&save_id).err().as_deref(),
            Some("be.error.gamePersistence.writeFailed")
        );

        {
            let db = GameDatabase::open_save(&path).unwrap();
            let from_disk = GamePersistenceReader::read_game(&db).unwrap();
            let stranded = from_disk
                .competitions
                .iter()
                .flat_map(|competition| &competition.fixtures)
                .find(|fixture| fixture.id == "stranded-1")
                .expect("the stranded match");
            assert_eq!(stranded.status, FixtureStatus::Scheduled);
            assert!(stranded.result.is_none());
            assert_eq!(statistics_in_the_file(&db, "stranded-1"), (0, 0));
            assert_eq!(statistics_in_the_file(&db, "fix-current"), (1, 1));
        }

        run_in_the_file("DROP TRIGGER refused;");
        let (loaded, _) = sm.load_career(&save_id).unwrap();

        assert!(stranded_result(&loaded).report.is_some());
        let db = GameDatabase::open_save(&path).unwrap();
        let (players, clubs) = statistics_in_the_file(&db, "stranded-1");
        assert!(players >= 22, "{players} players");
        assert_eq!(clubs, 2);
        assert_eq!(statistics_in_the_file(&db, "fix-current"), (1, 1));
    }

    /// Given a save whose stranded match a load has played
    /// When it is loaded again
    /// Then the match ends as it did, its statistics are in the file once, and the save was not
    ///      written again
    #[test]
    fn a_second_load_plays_nothing_and_writes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let mut sm = SaveManager::init(dir.path()).unwrap();
        let save_id = sm
            .create_save(&career_with_a_stranded_match(), "Stranded Career")
            .unwrap();
        let first = sm.load_game(&save_id).unwrap();
        let listed = sm.load_saves().unwrap();

        let second = sm.load_game(&save_id).unwrap();

        let score_and_report = |game: &Game| {
            let result = stranded_result(game);
            let report = serde_json::to_value(&result.report).unwrap();
            (result.home_goals, result.away_goals, report)
        };
        assert_eq!(score_and_report(&second), score_and_report(&first));
        assert_eq!(sm.load_saves().unwrap(), listed);
        let db = GameDatabase::open_save(&dir.path().join(format!("{save_id}.db"))).unwrap();
        assert_eq!(statistics_in_the_file(&db, "stranded-1").1, 2);
    }

    /// Given a save from before competitions had a table of their own, whose match of a week ago ended
    ///       7-0, is in the table, and has a status no version writes any more
    /// When it is loaded
    /// Then its file holds that score and that table still, the match as completed, and no statistics
    ///      of it, and the league the home screen reads shows it as completed too
    #[test]
    fn a_match_with_a_score_and_an_unknown_status_is_not_played_over() {
        let dir = tempfile::tempdir().unwrap();
        let mut sm = SaveManager::init(dir.path()).unwrap();
        let mut game = career_with_a_stranded_match();
        let league = game.competitions.first_mut().expect("a league");
        let played = league
            .fixtures
            .iter_mut()
            .find(|fixture| fixture.id == "stranded-1")
            .expect("the match");
        played.result = Some(domain::league::MatchResult {
            home_goals: 7,
            ..Default::default()
        });
        league.standings[0].record_result(7, 0);
        league.standings[1].record_result(0, 7);
        game.league = Some(league.clone());
        let save_id = sm
            .create_save_with_stats(&game, &sample_stats_state(), "Legacy Career")
            .unwrap();
        let path = dir.path().join(format!("{save_id}.db"));
        GameDatabase::open(&path)
            .unwrap()
            .conn()
            .execute_batch(
                "DELETE FROM competitions;
                 UPDATE fixtures SET status = 'Finished' WHERE id = 'stranded-1';",
            )
            .unwrap();

        let loaded = sm.load_game(&save_id).unwrap();

        assert!(loaded.league.is_some_and(|league| {
            league.fixtures.iter().any(|fixture| {
                fixture.id == "stranded-1" && fixture.status == FixtureStatus::Completed
            })
        }));
        let db = GameDatabase::open_save(&path).unwrap();
        let from_disk = GamePersistenceReader::read_game(&db).unwrap();
        let league = from_disk.competitions.first().expect("the league");
        let kept = league
            .fixtures
            .iter()
            .find(|fixture| fixture.id == "stranded-1")
            .expect("the match");
        assert_eq!(kept.status, FixtureStatus::Completed);
        let result = stranded_result(&from_disk);
        assert_eq!((result.home_goals, result.away_goals), (7, 0));
        let played: u32 = league.standings.iter().map(|entry| entry.played).sum();
        let goals: u32 = league.standings.iter().map(|entry| entry.goals_for).sum();
        assert_eq!((played, goals), (2, 7), "one match in the table");
        assert_eq!(statistics_in_the_file(&db, "stranded-1"), (0, 0));
        assert_eq!(statistics_in_the_file(&db, "fix-current"), (1, 1));
    }

    /// Given a save whose AI club has nobody left, with a stranded match and enough free agents
    /// When it is loaded
    /// Then the club has its squad before the match is played: it was not forfeited
    #[test]
    fn a_short_ai_club_is_filled_before_its_stranded_match_is_played() {
        let dir = tempfile::tempdir().unwrap();
        let mut sm = SaveManager::init(dir.path()).unwrap();
        let mut game = career_with_a_stranded_match();
        for player in &mut game.players {
            if player.team_id.as_deref() == Some("team-002") {
                player.team_id = None;
                player.stage_contract_end(None);
            }
        }
        let save_id = sm.create_save(&game, "Short Career").unwrap();

        let loaded = sm.load_game(&save_id).unwrap();

        assert!(stranded_result(&loaded).report.is_some());
    }

    /// Given a save whose unplayed matches clash (one club, two matches on consecutive days),
    /// When it is loaded, Then the clash is repaired, the move is recorded as a postponement, and
    /// the repair is on disk: it is not recomputed, or lost, on the next load.
    #[test]
    fn loading_a_save_repairs_clashing_matches_and_persists_them() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        let mut sm = SaveManager::init(&saves_dir).unwrap();
        let mut game = sample_game_with_league();
        if game.competitions.is_empty() {
            game.competitions = game.league.clone().into_iter().collect();
        }
        let day = |offset: i64| game.clock.today().add_days(offset).to_iso();
        let (first_day, second_day) = (day(30), day(31));
        let competition = game.competitions.first_mut().expect("a league");
        for (id, date) in [("clash-1", first_day), ("clash-2", second_day)] {
            competition.fixtures.push(Fixture {
                postponement: None,
                id: id.to_string(),
                competition_id: competition.id.clone(),
                matchday: 99,
                date,
                home_team_id: "team-001".to_string(),
                away_team_id: "team-002".to_string(),
                competition: FixtureCompetition::League,
                status: FixtureStatus::Scheduled,
                result: None,
            });
        }
        let save_id = sm.create_save(&game, "Clashing Career").unwrap();

        let loaded = sm.load_game(&save_id).unwrap();

        let dates = |game: &Game| -> Vec<(String, String, bool)> {
            game.competitions
                .iter()
                .flat_map(|competition| competition.fixtures.iter())
                .filter(|fixture| fixture.id.starts_with("clash-"))
                .map(|fixture| {
                    (
                        fixture.id.clone(),
                        fixture.date.clone(),
                        fixture.postponement.is_some(),
                    )
                })
                .collect()
        };
        let in_memory = dates(&loaded);
        let gap = |rows: &[(String, String, bool)]| {
            let parse = |date: &str| Day::parse_lenient(date).unwrap();
            parse(&rows[1].1).days_since(parse(&rows[0].1)).abs()
        };
        assert!(gap(&in_memory) >= 3, "{in_memory:?}");
        assert_eq!(
            in_memory.iter().filter(|row| row.2).count(),
            1,
            "exactly one of the two moved, and is marked: {in_memory:?}"
        );

        // From the file itself, not a second load (which would repair again and prove nothing).
        let db = GameDatabase::open_save(&saves_dir.join(format!("{save_id}.db"))).unwrap();
        let from_disk = GamePersistenceReader::read_game(&db).unwrap();
        assert_eq!(dates(&from_disk), in_memory);
    }

    #[test]
    fn only_the_repairs_own_resave_flag_writes_a_late_stranded_fixture_back() {
        // The test above proves the repair reaches disk, but not that the repair is what put it
        // there: a freshly created save trips several other backfills, any one of which sets
        // `needs_resave`, so the write happens regardless.
        //
        // So let the save settle first. One load runs every backfill and resaves; a second load has
        // nothing left to do. Only *then* write a stranded fixture straight into the database,
        // behind `load_game`'s back. Now the repair's own flag is the only thing that can persist
        // it, which is what dropping that flag has to break.
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        let mut sm = SaveManager::init(&saves_dir).unwrap();

        let mut game = sample_game_with_league();
        if game.competitions.is_empty() {
            game.competitions = game.league.clone().into_iter().collect();
        }
        let save_id = sm.create_save(&game, "Settled Career").unwrap();
        let db_path = saves_dir.join(format!("{save_id}.db"));

        // Settle it: whatever the other backfills want to do, they do now.
        sm.load_game(&save_id).unwrap();

        // Injected after settling, so no other backfill has a reason to fire on the next load.
        let stranded_date = game.clock.today().add_days(-7).to_iso();
        {
            let db = GameDatabase::open_save(&db_path).unwrap();
            let mut competitions = competition_repo::load_competitions(db.conn()).unwrap();
            let competition = competitions
                .first_mut()
                .expect("the settled save has a competition");
            competition.fixtures.push(Fixture {
                postponement: None,
                id: "late-stranded".to_string(),
                competition_id: competition.id.clone(),
                matchday: 2,
                date: stranded_date,
                home_team_id: "team-001".to_string(),
                away_team_id: "team-002".to_string(),
                competition: FixtureCompetition::League,
                status: FixtureStatus::Scheduled,
                result: None,
            });
            competition_repo::replace_competitions(db.conn(), &competitions).unwrap();
        }

        // Confirm the premise: the fixture really is stranded on disk before the load.
        {
            let db = GameDatabase::open_save(&db_path).unwrap();
            let before = competition_repo::load_competitions(db.conn()).unwrap();
            let injected = before
                .iter()
                .flat_map(|competition| competition.fixtures.iter())
                .find(|fixture| fixture.id == "late-stranded")
                .expect("the injected fixture is in the file");
            assert_eq!(
                injected.status,
                FixtureStatus::Scheduled,
                "the premise: nothing has played it yet"
            );
        }

        sm.load_game(&save_id).unwrap();

        let db = GameDatabase::open_save(&db_path).unwrap();
        let from_disk = competition_repo::load_competitions(db.conn()).unwrap();
        let persisted = from_disk
            .iter()
            .flat_map(|competition| competition.fixtures.iter())
            .find(|fixture| fixture.id == "late-stranded")
            .expect("the fixture is still in the saved file");
        assert_eq!(
            persisted.status,
            FixtureStatus::Completed,
            "the repair's own resave flag is what writes it back — nothing else had a reason to"
        );
        assert!(
            persisted.result.is_some(),
            "and the result reached the file with it"
        );
    }

    #[test]
    fn only_the_calendar_repairs_own_resave_flag_writes_a_late_clash_back() {
        // As above, for the calendar: let the save settle, inject a clash straight into the
        // database, and let the repair's own flag be the only thing that can persist the move.
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        let mut sm = SaveManager::init(&saves_dir).unwrap();
        let mut game = sample_game_with_league();
        if game.competitions.is_empty() {
            game.competitions = game.league.clone().into_iter().collect();
        }
        let save_id = sm.create_save(&game, "Settled Clash Career").unwrap();
        let db_path = saves_dir.join(format!("{save_id}.db"));
        sm.load_game(&save_id).unwrap();

        let day = |offset: i64| game.clock.today().add_days(offset).to_iso();
        {
            let db = GameDatabase::open_save(&db_path).unwrap();
            let mut competitions = competition_repo::load_competitions(db.conn()).unwrap();
            let competition = competitions.first_mut().expect("a settled competition");
            for (id, date) in [("late-clash-1", day(40)), ("late-clash-2", day(41))] {
                competition.fixtures.push(Fixture {
                    postponement: None,
                    id: id.to_string(),
                    competition_id: competition.id.clone(),
                    matchday: 98,
                    date,
                    home_team_id: "team-001".to_string(),
                    away_team_id: "team-002".to_string(),
                    competition: FixtureCompetition::League,
                    status: FixtureStatus::Scheduled,
                    result: None,
                });
            }
            competition_repo::replace_competitions(db.conn(), &competitions).unwrap();
        }

        sm.load_game(&save_id).unwrap();

        let db = GameDatabase::open_save(&db_path).unwrap();
        let from_disk = competition_repo::load_competitions(db.conn()).unwrap();
        let persisted: Vec<_> = from_disk
            .iter()
            .flat_map(|competition| competition.fixtures.iter())
            .filter(|fixture| fixture.id.starts_with("late-clash-"))
            .collect();
        assert_eq!(persisted.len(), 2);
        assert!(
            persisted
                .iter()
                .any(|fixture| fixture.postponement.is_some()),
            "the repair's own resave flag is what writes the move back"
        );
    }

    #[test]
    fn loading_a_pre_v3_save_promotes_competitions_and_restamps_format() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        let mut sm = SaveManager::init(&saves_dir).unwrap();

        // Vintage shape: a legacy league with no competitions.
        let save_id = sm
            .create_save(&sample_game_with_league(), "Vintage Career")
            .unwrap();

        // Stamp it as a pre-v3 save, as an old build would have written.
        let db_path = saves_dir.join(format!("{save_id}.db"));
        {
            let db = GameDatabase::open(&db_path).unwrap();
            db.conn()
                .execute(
                    "UPDATE game_meta SET save_format_version = 2 WHERE id = 'singleton'",
                    [],
                )
                .unwrap();
        }

        let game = sm.load_game(&save_id).unwrap();

        // The legacy league is now the source-of-truth competition.
        assert_eq!(game.competitions.len(), 1);
        assert_eq!(game.competitions[0].id, "league-current");

        // The upgrade was persisted and restamped at the current format.
        let db = GameDatabase::open(&db_path).unwrap();
        let meta = meta_repo::load_meta(db.conn()).unwrap().unwrap();
        assert_eq!(
            meta.save_format_version,
            meta_repo::CURRENT_SAVE_FORMAT_VERSION
        );
    }

    #[test]
    fn loading_a_future_format_save_is_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        let mut sm = SaveManager::init(&saves_dir).unwrap();
        let save_id = sm
            .create_save(&sample_game_with_league(), "Future Career")
            .unwrap();

        let db_path = saves_dir.join(format!("{save_id}.db"));
        {
            let db = GameDatabase::open(&db_path).unwrap();
            db.conn()
                .execute(
                    "UPDATE game_meta SET save_format_version = ?1 WHERE id = 'singleton'",
                    params![(meta_repo::CURRENT_SAVE_FORMAT_VERSION + 1) as i64],
                )
                .unwrap();
        }

        let error = sm
            .load_game(&save_id)
            .expect_err("a newer-format save must be rejected");
        assert!(
            error.starts_with("be.error.saveLoad.incompatibleVersion"),
            "got: {error}"
        );
    }

    #[test]
    fn test_init_creates_directory() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");

        let sm = SaveManager::init(&saves_dir).unwrap();
        assert!(saves_dir.exists());
        assert!(sm.list_saves().is_empty());
    }

    #[test]
    fn test_init_returns_backend_key_when_saves_path_is_file() {
        let dir = tempfile::tempdir().unwrap();
        let saves_path = dir.path().join("saves");
        fs::write(&saves_path, "not a directory").unwrap();

        let result = SaveManager::init(&saves_path);

        match result {
            Err(error) => assert_eq!(error, SAVE_MANAGER_UNAVAILABLE_ERROR),
            Ok(_) => panic!("expected save manager init to fail for a file path"),
        }
    }

    #[test]
    fn test_missing_index_rebuilds_lazily_on_first_save_query() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        let index_path = saves_dir.join("save_index.json");

        {
            let mut sm = SaveManager::init(&saves_dir).unwrap();
            let game = sample_game();
            sm.create_save(&game, "Deferred Index Career").unwrap();
        }

        assert!(index_path.exists());
        fs::remove_file(&index_path).unwrap();
        assert!(!index_path.exists());

        let mut sm = SaveManager::init(&saves_dir).unwrap();
        assert!(sm.list_saves().is_empty());
        assert!(!index_path.exists());

        let saves = sm.load_saves().unwrap();
        assert_eq!(saves.len(), 1);
        assert_eq!(saves[0].name, "Deferred Index Career");
        assert!(index_path.exists());
    }

    #[test]
    fn test_create_and_list_save() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");

        let mut sm = SaveManager::init(&saves_dir).unwrap();
        let game = sample_game();

        let save_id = sm.create_save(&game, "John's Career").unwrap();
        assert!(!save_id.is_empty());

        let saves = sm.list_saves();
        assert_eq!(saves.len(), 1);
        assert_eq!(saves[0].name, "John's Career");
        assert_eq!(saves[0].manager_name, "John Smith");
        assert_eq!(saves[0].team_name, "London FC");
        assert!(!saves[0].checksum.is_empty());
    }

    #[test]
    fn test_create_save_removes_db_when_index_write_fails() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        let index_path = saves_dir.join("save_index.json");
        let mut sm = SaveManager::init(&saves_dir).unwrap();
        let game = sample_game();

        assert!(sm.load_saves().unwrap().is_empty());
        fs::remove_file(&index_path).unwrap();
        fs::create_dir(&index_path).unwrap();

        let result = sm.create_save(&game, "Broken Index Career");

        assert_eq!(result.unwrap_err(), "be.error.saveIndex.writeFailed");
        assert_eq!(db_file_count(&saves_dir), 0);
    }

    #[test]
    fn test_create_save_with_stats_removes_db_when_index_write_fails() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        let index_path = saves_dir.join("save_index.json");
        let mut sm = SaveManager::init(&saves_dir).unwrap();
        let game = sample_game();
        let stats = sample_stats_state();

        assert!(sm.load_saves().unwrap().is_empty());
        fs::remove_file(&index_path).unwrap();
        fs::create_dir(&index_path).unwrap();

        let result = sm.create_save_with_stats(&game, &stats, "Broken Stats Career");

        assert_eq!(result.unwrap_err(), "be.error.saveIndex.writeFailed");
        assert_eq!(db_file_count(&saves_dir), 0);
    }

    #[test]
    fn test_create_and_load_game() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");

        let mut sm = SaveManager::init(&saves_dir).unwrap();
        let game = sample_game();

        let save_id = sm.create_save(&game, "Test Career").unwrap();
        let loaded = sm.load_game(&save_id).unwrap();

        assert_eq!(loaded.manager.id, "mgr-user");
        assert_eq!(loaded.manager.first_name, "John");
        assert_eq!(loaded.manager.last_name, "Smith");
        assert_eq!(loaded.teams.len(), 1);
        assert_eq!(loaded.teams[0].name, "London FC");
        assert_eq!(loaded.players.len(), 1);
        assert_eq!(loaded.staff.len(), 1);
        assert_eq!(loaded.clock.start_date, game.clock.start_date);
        assert_eq!(loaded.clock.current_date, game.clock.current_date);
    }

    #[test]
    fn test_create_and_load_game_archives_a_retired_player() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");

        let mut sm = SaveManager::init(&saves_dir).unwrap();
        let mut game = sample_game();
        game.players[0].retired = true;
        game.players[0].team_id = None;

        let save_id = sm.create_save(&game, "Retired Career").unwrap();
        let loaded = sm.load_game(&save_id).unwrap();

        assert!(loaded.players.is_empty(), "a retiree is not on the roster");
        assert_eq!(loaded.retired_players.len(), 1);
        let retired = loaded.retired_players[0].to_player();
        assert!(retired.retired);
        assert_eq!(retired.team_id, None);
    }

    fn check_package_feet(players: serde_json::Value, check: impl Fn(&Game)) {
        use ofm_core::career::{CareerScope, begin_career};
        use ofm_core::world::build::{PastHistory, build_game_from_imported_world};
        use ofm_core::world::start_date_for_year;
        use serde_json::json;

        let mut package = generator::WorldPackage::default();
        package.meta = Some(
            serde_json::from_value(json!({
                "id": "package-a", "name": "Package A", "version": "1.0.0", "license": "CC0-1.0"
            }))
            .unwrap(),
        );
        for club in ["alpha", "beta"] {
            package.teams.push(
                serde_json::from_value(json!({
                    "id": club, "name": format!("{club} FC"), "city": club, "country": "ENG",
                    "colors": {"primary": "#112233", "secondary": "#ffffff"}
                }))
                .unwrap(),
            );
        }
        package.players = serde_json::from_value(players).unwrap();
        for def in &mut package.players {
            def.name = def.id.clone();
            def.club = "alpha".into();
            def.nationality = "ENG".into();
            def.age = Some(25);
            def.attributes = Some(
                make_lineup_player(&def.id, def.position.clone(), Footedness::Right).attributes,
            );
        }
        let errors = generator::validate_package(&package);
        assert!(errors.is_empty(), "{errors:?}");
        let world = generator::build_world_from_package_seeded(
            1924,
            &package,
            Some(2027),
            &generator::DefinitionSources::embedded_only(),
        )
        .unwrap();
        let manager = domain::manager::Manager::new(
            "manager-a".into(),
            "Alex".into(),
            "Test".into(),
            "1980-01-01".into(),
            "ENG".into(),
        );
        let (mut game, stats) = build_game_from_imported_world(
            GameClock::new(start_date_for_year(2027).unwrap()),
            manager,
            PastHistory {
                start_year: 2027,
                depth_years: 0,
            },
            world,
            generator::ReputationBasis::Authored(&generator::authored_reputations(&package)),
        );
        let stats = begin_career(&mut game, "alpha", CareerScope::default(), stats).unwrap();
        check(&game);

        let dir = tempfile::tempdir().unwrap();
        let mut writer = SaveManager::init(dir.path()).unwrap();
        let id = writer
            .create_save_with_stats(&game, &stats, "Career A")
            .unwrap();
        drop(writer);
        let mut reader = SaveManager::init(dir.path()).unwrap();
        let (loaded, _) = reader.load_career(&id).unwrap();
        check(&loaded);
    }

    fn package_player<'a>(game: &'a Game, id: &str) -> &'a Player {
        game.players.iter().find(|player| player.id == id).unwrap()
    }

    /// Given three keepers whose ids suggest different feet from the package,
    /// When the career opens and is reloaded, Then each keeps his written foot and its weak rating.
    #[test]
    fn keepers_keep_all_three_written_feet_at_opening_and_reload() {
        check_package_feet(
            serde_json::json!([
                {"id": "keeper-0", "position": "Goalkeeper", "footedness": "Left"},
                {"id": "keeper-1", "position": "Goalkeeper", "footedness": "Right"},
                {"id": "keeper-2", "position": "Goalkeeper", "footedness": "Both"}
            ]),
            |game| {
                for (id, foot, weak) in [
                    ("keeper-0", Footedness::Left, 3),
                    ("keeper-1", Footedness::Right, 3),
                    ("keeper-2", Footedness::Both, 5),
                ] {
                    let player = package_player(game, id);
                    assert_eq!((player.footedness, player.weak_foot), (foot, weak), "{id}");
                }
            },
        );
    }

    /// Given general outfield positions with written feet, When the career opens and is reloaded,
    /// Then each player has his usual exact position and a weak rating based on the written foot.
    #[test]
    fn general_outfield_positions_become_specific_without_replacing_written_feet() {
        check_package_feet(
            serde_json::json!([
                {"id": "back-0", "position": "Defender", "footedness": "Right"},
                {"id": "mid-0", "position": "Midfielder", "footedness": "Both"},
                {"id": "forward-0", "position": "Forward", "footedness": "Left"}
            ]),
            |game| {
                for (id, position, foot, weak) in [
                    ("back-0", Position::LeftBack, Footedness::Right, 4),
                    ("mid-0", Position::CentralMidfielder, Footedness::Both, 5),
                    ("forward-0", Position::Striker, Footedness::Left, 4),
                ] {
                    let player = package_player(game, id);
                    assert_eq!(player.natural_position, position, "{id}");
                    assert_eq!((player.footedness, player.weak_foot), (foot, weak), "{id}");
                }
            },
        );
    }

    /// Given a two-footed specialist without a weak rating, When the career opens and is reloaded,
    /// Then both feet are rated equally.
    #[test]
    fn a_two_footed_specialist_gets_the_top_weak_foot_rating() {
        check_package_feet(
            serde_json::json!([
                {"id": "back-1", "position": "LeftBack", "footedness": "Both"}
            ]),
            |game| {
                let player = package_player(game, "back-1");
                assert_eq!((player.footedness, player.weak_foot), (Footedness::Both, 5));
            },
        );
    }

    /// Given an exact position and a written weak rating, When the career opens and is reloaded,
    /// Then the written rating takes priority over the one his attributes would give him.
    #[test]
    fn a_written_weak_foot_survives_opening_and_reload() {
        check_package_feet(
            serde_json::json!([
                {"id": "back-1", "position": "LeftBack", "footedness": "Left", "weakFoot": 1}
            ]),
            |game| {
                let player = package_player(game, "back-1");
                assert_eq!((player.footedness, player.weak_foot), (Footedness::Left, 1));
            },
        );
    }

    /// Given no written feet, When the career opens and is reloaded,
    /// Then the keeper's id and the defender's side still decide their feet.
    #[test]
    fn omitted_feet_still_follow_the_id_and_the_side() {
        check_package_feet(
            serde_json::json!([
                {"id": "keeper-6", "position": "Goalkeeper"},
                {"id": "back-0", "position": "Defender"}
            ]),
            |game| {
                let keeper = package_player(game, "keeper-6");
                assert_eq!((keeper.footedness, keeper.weak_foot), (Footedness::Left, 3));
                let back = package_player(game, "back-0");
                assert_eq!(back.natural_position, Position::LeftBack);
                assert_eq!((back.footedness, back.weak_foot), (Footedness::Left, 4));
            },
        );
    }

    /// Given a developed goalkeeper whose stored weak foot differs from today's inference,
    /// when the career is saved and loaded by a fresh manager, then the value survives.
    #[test]
    fn a_developed_players_weak_foot_survives_a_save_and_reload() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        let mut manager = SaveManager::init(&saves_dir).unwrap();
        let mut game = sample_game();
        let mut player =
            make_lineup_player("developed-keeper", Position::Goalkeeper, Footedness::Right);
        player.weak_foot = 2;
        game.players.push(player);
        let save_id = manager.create_save(&game, "Developed player").unwrap();
        drop(manager);

        let mut reader = SaveManager::init(&saves_dir).unwrap();
        let loaded = reader.load_game(&save_id).unwrap();
        let player = loaded
            .players
            .iter()
            .find(|p| p.id == "developed-keeper")
            .unwrap();
        assert_eq!(player.weak_foot, 2);
    }

    /// Given a non-default weak foot, when saved and reloaded, then SQLite retains it.
    #[test]
    fn a_non_default_weak_foot_survives_sqlite_reload() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        let mut manager = SaveManager::init(&saves_dir).unwrap();
        let mut game = sample_game();
        let mut player =
            make_lineup_player("weak-foot-one", Position::Goalkeeper, Footedness::Right);
        player.weak_foot = 1;
        game.players.push(player);
        let id = manager.create_save(&game, "Career").unwrap();
        drop(manager);
        let mut reader = SaveManager::init(&saves_dir).unwrap();
        let loaded = reader.load_game(&id).unwrap();
        assert_eq!(
            loaded
                .players
                .iter()
                .find(|p| p.id == "weak-foot-one")
                .unwrap()
                .weak_foot,
            1
        );
        let db = GameDatabase::open(&saves_dir.join(format!("{id}.db"))).unwrap();
        let persisted = GamePersistenceReader::read_game(&db).unwrap();
        assert_eq!(
            persisted
                .players
                .iter()
                .find(|p| p.id == "weak-foot-one")
                .unwrap()
                .weak_foot,
            1
        );
    }

    /// Given a pre-v11 save without weak-foot data, when loaded, then the old inference runs.
    #[test]
    fn a_pre_v11_save_backfills_the_missing_weak_foot() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        let mut manager = SaveManager::init(&saves_dir).unwrap();
        let mut game = sample_game();
        let player = make_lineup_player("keeper-6", Position::Goalkeeper, Footedness::Right);
        game.players.push(player);
        let mut granular =
            make_lineup_player("granular-player", Position::RightBack, Footedness::Right);
        granular.attributes.passing = 80;
        granular.attributes.dribbling = 80;
        granular.attributes.decisions = 80;
        granular.attributes.composure = 80;
        granular.attributes.teamwork = 80;
        game.players.push(granular);
        let id = manager.create_save(&game, "Career").unwrap();
        let path = saves_dir.join(format!("{id}.db"));
        let old_path = dir.path().join("old.db");
        let mut old = rusqlite::Connection::open(&old_path).unwrap();
        crate::migrations::all_migrations()
            .to_version(&mut old, 10)
            .unwrap();
        old.execute("ATTACH DATABASE ?1 AS source", [path.to_str().unwrap()])
            .unwrap();
        let tables: Vec<String> = old.prepare("SELECT name FROM main.sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%'").unwrap()
            .query_map([], |row| row.get(0)).unwrap().map(Result::unwrap).collect();
        for table in tables {
            let columns: Vec<String> = old
                .prepare(&format!("PRAGMA main.table_info(\"{table}\")"))
                .unwrap()
                .query_map([], |row| row.get::<_, String>(1))
                .unwrap()
                .map(Result::unwrap)
                .collect();
            let names = columns
                .iter()
                .map(|name| format!("\"{name}\""))
                .collect::<Vec<_>>()
                .join(", ");
            old.execute_batch(&format!(
                "INSERT INTO main.\"{table}\" ({names}) SELECT {names} FROM source.\"{table}\""
            ))
            .unwrap();
        }
        drop(old);
        std::fs::copy(old_path, &path).unwrap();
        // Metadata access can migrate the database before the career is loaded.
        drop(GameDatabase::open(&path).unwrap());
        let loaded = manager.load_game(&id).unwrap();
        let player = loaded.players.iter().find(|p| p.id == "keeper-6").unwrap();
        assert_eq!(player.footedness, Footedness::Left);
        assert_eq!(player.weak_foot, 3);
        assert_eq!(
            loaded
                .players
                .iter()
                .find(|p| p.id == "granular-player")
                .unwrap()
                .weak_foot,
            4
        );
        let db = GameDatabase::open(&path).unwrap();
        assert!(!db.needs_weak_foot_backfill().unwrap());
        assert_eq!(
            GamePersistenceReader::read_game(&db)
                .unwrap()
                .players
                .iter()
                .find(|p| p.id == "granular-player")
                .unwrap()
                .weak_foot,
            4
        );
        assert_eq!(
            GamePersistenceReader::read_game(&db)
                .unwrap()
                .players
                .iter()
                .find(|p| p.id == "keeper-6")
                .unwrap()
                .weak_foot,
            3
        );
    }

    #[test]
    fn test_load_game_upgrades_football_identity_fields() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");

        let mut sm = SaveManager::init(&saves_dir).unwrap();
        let mut game = sample_game();
        game.manager.nationality = "British".to_string();
        game.manager.football_nation.clear();
        game.manager.birth_country = None;
        game.teams[0].football_nation.clear();
        game.players[0].football_nation.clear();
        game.players[0].birth_country = None;

        let save_id = sm.create_save(&game, "Legacy Identity Career").unwrap();
        let loaded = sm.load_game(&save_id).unwrap();

        assert_eq!(loaded.manager.nationality, "ENG");
        assert_eq!(loaded.manager.football_nation, "ENG");
        // Derived from the nationality this load resolved, as the next load used to derive it:
        // the settled value, reached in one load.
        assert_eq!(loaded.manager.birth_country.as_deref(), Some("ENG"));
        assert_eq!(loaded.teams[0].football_nation, "ENG");
        assert_eq!(loaded.players[0].football_nation, "GB");
        assert_eq!(loaded.players[0].birth_country, None);
    }

    /// Given a save whose club holds a legacy bucket for slot 6 next to a real move of slot 7 to
    ///       defensive midfield (written in the days a bucket could be)
    /// When it is loaded
    /// Then the club's moves hold the real move only, and the save is written back so.
    #[test]
    fn test_load_game_drops_the_slot_moves_no_slot_can_play() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        let mut sm = SaveManager::init(&saves_dir).unwrap();
        let mut game = sample_game();
        game.teams[0].formation = "4-4-2".to_string();
        let mut stored = ofm_core::player_rating::formation_slots("4-4-2");
        stored[6] = domain::player::Position::Midfielder;
        stored[7] = domain::player::Position::DefensiveMidfielder;
        game.teams[0].slot_positions = stored;
        let save_id = sm.create_save(&game, "Legacy Slot Moves").unwrap();
        let mut expected = ofm_core::player_rating::formation_slots("4-4-2");
        expected[7] = domain::player::Position::DefensiveMidfielder;

        let loaded = sm.load_game(&save_id).unwrap();

        assert_eq!(loaded.teams[0].slot_positions, expected);
        let db_path = saves_dir.join(format!("{save_id}.db"));
        let db = GameDatabase::open(&db_path).unwrap();
        let persisted = GamePersistenceReader::read_game(&db).unwrap();
        assert_eq!(persisted.teams[0].slot_positions, expected);
    }

    #[test]
    fn test_load_game_seeds_ai_loan_market_when_upgrading_format_v3_save() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        let mut sm = SaveManager::init(&saves_dir).unwrap();
        let game = sample_game_with_ai_loan_candidates();
        let save_id = sm.create_save(&game, "Legacy Loan Market").unwrap();
        let db_path = saves_dir.join(format!("{save_id}.db"));

        {
            let db = GameDatabase::open(&db_path).unwrap();
            let mut meta = meta_repo::load_meta(db.conn()).unwrap().unwrap();
            meta.save_format_version = 3;
            meta_repo::upsert_meta(db.conn(), &meta).unwrap();
        }

        let loaded = sm.load_game(&save_id).unwrap();

        assert_eq!(
            loaded
                .players
                .iter()
                .filter(|player| {
                    player.team_id.as_deref() == Some("team-002") && player.loan_listed
                })
                .count(),
            2
        );
        assert!(
            loaded
                .players
                .iter()
                .filter(|player| player.team_id.as_deref() == Some("team-001"))
                .all(|player| !player.loan_listed)
        );

        let db = GameDatabase::open(&db_path).unwrap();
        let meta = meta_repo::load_meta(db.conn()).unwrap().unwrap();
        assert_eq!(
            meta.save_format_version,
            meta_repo::CURRENT_SAVE_FORMAT_VERSION
        );
        assert!(meta.save_format_version > 3);
    }

    #[test]
    fn test_load_game_seeds_the_sent_ledger_when_upgrading_a_pre_v5_save() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        let mut sm = SaveManager::init(&saves_dir).unwrap();
        let mut game = sample_game();
        game.messages.push(domain::message::InboxMessage::new(
            "world_cup_champion_2030".to_string(),
            String::new(),
            String::new(),
            String::new(),
            "2030-07-15".to_string(),
        ));
        game.emitted_events.clear();
        let save_id = sm.create_save(&game, "Legacy Ledger").unwrap();
        let db_path = saves_dir.join(format!("{save_id}.db"));

        {
            let db = GameDatabase::open(&db_path).unwrap();
            let mut meta = meta_repo::load_meta(db.conn()).unwrap().unwrap();
            meta.save_format_version = 4;
            meta_repo::upsert_meta(db.conn(), &meta).unwrap();
        }

        let loaded = sm.load_game(&save_id).unwrap();

        assert!(loaded.emitted_events.contains("world_cup_champion_2030"));
    }

    /// Given a save written before identities were upgraded: a "British" manager at a "GB" club,
    ///       neither with a football nation or birth country yet
    /// When it is loaded, and then loaded again
    /// Then the first load resolves the manager to "ENG" through his club, birth country included,
    ///      and the second writes nothing: one load settles it, not one load per field
    #[test]
    fn one_load_settles_a_legacy_gb_identity() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        let mut sm = SaveManager::init(&saves_dir).unwrap();
        let mut game = sample_game();
        // `Game::new` upgrades identities itself, so the legacy fields are set back after it, as a
        // save from before the upgrade holds them.
        game.manager.nationality = "British".to_string();
        game.manager.football_nation.clear();
        game.manager.birth_country = None;
        game.teams[0].football_nation.clear();
        let save_id = sm.create_save(&game, "Legacy GB").unwrap();
        let db_path = saves_dir.join(format!("{save_id}.db"));

        let first = sm.load_game(&save_id).unwrap();
        let settled = compute_checksum(&db_path).unwrap();
        sm.load_game(&save_id).unwrap();

        assert_eq!(first.manager.nationality, "ENG");
        assert_eq!(first.manager.birth_country.as_deref(), Some("ENG"));
        assert_eq!(
            compute_checksum(&db_path).unwrap(),
            settled,
            "the second load wrote the save again"
        );
    }

    /// Given a current-format save whose inbox holds an announcement, and whose sent-ledger cell
    ///       no longer parses
    /// When it is loaded, and the day's generators send that announcement again
    /// Then it is not sent twice: the ledger was rebuilt from the inbox, and its cell kept
    #[test]
    fn an_unreadable_ledger_is_rebuilt_so_nothing_is_announced_twice() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        let mut sm = SaveManager::init(&saves_dir).unwrap();
        let mut game = sample_game();
        // A save that settles in one load, so the lost ledger can be the only reason the load
        // under test writes: identities already in their current form (the sample's legacy "GB"
        // takes several loads to settle), and the manager between jobs (the warning about the
        // user's short club keeps its state in the ledger too).
        game.manager.team_id = None;
        for player in &mut game.players {
            player.nationality = "ENG".to_string();
            player.football_nation = "ENG".to_string();
            player.birth_country = Some("ENG".to_string());
        }
        for team in &mut game.teams {
            team.football_nation = "ENG".to_string();
        }
        let announcement = || {
            domain::message::InboxMessage::new(
                "promotion_2032".to_string(),
                String::new(),
                String::new(),
                String::new(),
                "2032-05-30".to_string(),
            )
        };
        assert!(ofm_core::inbox::emit(&mut game, announcement()));
        let save_id = sm.create_save(&game, "Lost Ledger").unwrap();
        let db_path = saves_dir.join(format!("{save_id}.db"));
        // One load first, so the save's one-time repairs are done and saved; then the precondition:
        // a plain reload writes nothing.
        sm.load_game(&save_id).unwrap();
        let settled = compute_checksum(&db_path).unwrap();
        sm.load_game(&save_id).unwrap();
        assert_eq!(
            compute_checksum(&db_path).unwrap(),
            settled,
            "a plain reload of the settled save writes nothing"
        );
        {
            let db = GameDatabase::open(&db_path).unwrap();
            let meta = meta_repo::load_meta(db.conn()).unwrap().unwrap();
            assert!(meta.save_format_version >= 5, "a save that has a ledger");
            db.conn()
                .execute("UPDATE game_meta SET emitted_events_json = '[\"promo'", [])
                .unwrap();
        }

        let mut loaded = sm.load_game(&save_id).unwrap();
        let sent_again = ofm_core::inbox::emit(&mut loaded, announcement());

        assert!(!sent_again, "the announcement went out a second time");
        let stored = meta_repo::load_meta(GameDatabase::open(&db_path).unwrap().conn())
            .unwrap()
            .unwrap()
            .emitted_events_json;
        let rebuilt: std::collections::BTreeSet<String> = serde_json::from_str(&stored)
            .expect("the load saved the rebuilt ledger, so a fresh reader reads it");
        assert!(rebuilt.contains("promotion_2032"), "{rebuilt:?}");
        let copies = loaded
            .messages
            .iter()
            .filter(|message| message.id == "promotion_2032")
            .count();
        assert_eq!(copies, 1);
        let db = GameDatabase::open(&db_path).unwrap();
        let kept = crate::json_column::unreadable_cells(db.conn()).unwrap();
        assert_eq!(kept.len(), 1, "{kept:?}");
        assert_eq!(kept[0].column, "emitted_events_json");
    }

    /// Given a current-format save whose sent-ledger reads, and whose inbox holds a message the
    ///       ledger does not (not every message is sent through it)
    /// When it is loaded
    /// Then the ledger is left as stored: only a ledger that was lost is rebuilt
    #[test]
    fn a_ledger_that_reads_is_not_rebuilt() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        let mut sm = SaveManager::init(&saves_dir).unwrap();
        let mut game = sample_game();
        game.messages.push(domain::message::InboxMessage::new(
            "unledgered_note".to_string(),
            String::new(),
            String::new(),
            String::new(),
            "2032-05-30".to_string(),
        ));
        let save_id = sm.create_save(&game, "Ledger Reads").unwrap();

        let loaded = sm.load_game(&save_id).unwrap();

        assert!(
            !loaded.emitted_events.contains("unledgered_note"),
            "{:?}",
            loaded.emitted_events
        );
    }

    /// The set-aside-data notices in a loaded game.
    fn set_aside_notices(game: &Game) -> usize {
        game.messages
            .iter()
            .filter(|message| {
                message.subject_key.as_deref() == Some("be.msg.savedDataSetAside.subject")
            })
            .count()
    }

    /// A save on disk, its id and its file.
    fn saved(game: &Game) -> (tempfile::TempDir, SaveManager, String, std::path::PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        let mut sm = SaveManager::init(&saves_dir).unwrap();
        let save_id = sm.create_save(game, "Damaged").unwrap();
        let db_path = saves_dir.join(format!("{save_id}.db"));
        (dir, sm, save_id, db_path)
    }

    fn corrupt(db_path: &std::path::Path, sql: &str) {
        GameDatabase::open(db_path)
            .unwrap()
            .conn()
            .execute(sql, [])
            .unwrap();
    }

    /// Given a save whose player career no longer parses
    /// When it is loaded, saved, and loaded again
    /// Then the first load tells the user once, and the second, of a save that kept the notice,
    ///      does not
    #[test]
    fn a_load_that_sets_data_aside_tells_the_user_once() {
        let (_dir, mut sm, save_id, db_path) = saved(&sample_game());
        corrupt(&db_path, "UPDATE players SET career = '[oops'");

        let first = sm.load_game(&save_id).unwrap();
        assert_eq!(set_aside_notices(&first), 1);
        sm.save_game(&first, &save_id).unwrap();
        let second = sm.load_game(&save_id).unwrap();

        assert_eq!(
            set_aside_notices(&second),
            1,
            "the same notice, not a new one"
        );
    }

    /// Given a save with nothing unreadable
    /// When it is loaded
    /// Then no notice is sent
    #[test]
    fn a_clean_load_tells_the_user_nothing() {
        let (_dir, mut sm, save_id, _db_path) = saved(&sample_game());

        let loaded = sm.load_game(&save_id).unwrap();

        assert_eq!(set_aside_notices(&loaded), 0);
    }

    /// Given a save that set a cell aside and kept the notice, and later a second cell that no
    ///       longer parses
    /// When it is loaded again
    /// Then one more notice is sent: a new loss is told
    #[test]
    fn a_later_loss_is_told_again() {
        let (_dir, mut sm, save_id, db_path) = saved(&sample_game());
        corrupt(&db_path, "UPDATE players SET career = '[oops'");
        let first = sm.load_game(&save_id).unwrap();
        sm.save_game(&first, &save_id).unwrap();
        corrupt(&db_path, "UPDATE teams SET form = '[oops'");

        let second = sm.load_game(&save_id).unwrap();

        assert_eq!(set_aside_notices(&second), 2);
    }

    /// Given a save whose sent-ledger itself no longer parses
    /// When it is loaded, saved, and loaded again
    /// Then the first load tells the user once (after the ledger was rebuilt), and the next none
    #[test]
    fn a_lost_ledger_is_told_once_too() {
        let (_dir, mut sm, save_id, db_path) = saved(&sample_game());
        corrupt(
            &db_path,
            "UPDATE game_meta SET emitted_events_json = '[oops'",
        );

        let first = sm.load_game(&save_id).unwrap();
        assert_eq!(set_aside_notices(&first), 1);
        sm.save_game(&first, &save_id).unwrap();
        let second = sm.load_game(&save_id).unwrap();

        assert_eq!(set_aside_notices(&second), 1);
    }

    /// Given a save that set a cell aside, loaded and then left without an explicit save
    /// When it is loaded again
    /// Then it shows one notice, never two: either the load's own repair resave kept the first,
    ///      or it was never kept and is told again
    #[test]
    fn a_reload_without_saving_still_shows_one_notice() {
        let (_dir, mut sm, save_id, db_path) = saved(&sample_game());
        corrupt(&db_path, "UPDATE players SET career = '[oops'");
        sm.load_game(&save_id).unwrap();

        let again = sm.load_game(&save_id).unwrap();

        assert_eq!(set_aside_notices(&again), 1);
    }

    /// Given a save written before games had a seed,
    /// When it is loaded, twice,
    /// Then it has a seed — the same one both times, derived from the save, so
    ///      an old career replays the same days however often it is opened.
    #[test]
    fn loading_a_pre_v7_save_gives_it_one_stable_seed() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        let mut sm = SaveManager::init(&saves_dir).unwrap();
        let mut game = sample_game();
        game.seed = 0;
        let save_id = sm.create_save(&game, "Pre Seed").unwrap();
        let db_path = saves_dir.join(format!("{save_id}.db"));

        {
            let db = GameDatabase::open(&db_path).unwrap();
            let mut meta = meta_repo::load_meta(db.conn()).unwrap().unwrap();
            meta.save_format_version = 6;
            meta_repo::upsert_meta(db.conn(), &meta).unwrap();
        }

        let first = sm.load_game(&save_id).unwrap();
        let second = sm.load_game(&save_id).unwrap();

        assert_eq!(first.seed, ofm_core::seed::seed_for_unseeded_save(&save_id));
        assert_ne!(first.seed, 0);
        assert_eq!(second.seed, first.seed);

        // And it was written back: the derivation is deterministic, so the two loads
        // above agree whether or not anything was stored. Only the file can say the
        // seed is now a stored one rather than a recomputed one.
        let db = GameDatabase::open(&db_path).unwrap();
        let meta = meta_repo::load_meta(db.conn()).unwrap().unwrap();
        assert_eq!(meta.seed as u64, first.seed);
        assert_eq!(
            meta.save_format_version,
            meta_repo::CURRENT_SAVE_FORMAT_VERSION
        );
    }

    /// Twelve national teams with a friendly each today, named so that the order a save reloads
    /// them in (by name) is not the order they were made in.
    fn game_with_a_window_today() -> Game {
        let mut game = sample_game();
        game.clock.current_date = Day::from_ymd(2026, 9, 9).unwrap().midnight();
        let today = "2026-09-09".to_string();
        let names = [
            "Zulu", "Alpha", "Yankee", "Bravo", "Xray", "Charlie", "Whiskey", "Delta", "Victor",
            "Echo", "Uniform", "Foxtrot",
        ];
        let mut teams: Vec<domain::national_team::NationalTeam> = names
            .iter()
            .enumerate()
            .map(|(n, name)| {
                domain::national_team::NationalTeam::new(
                    format!("nt-{n}"),
                    (*name).to_string(),
                    format!("C{n}"),
                    None,
                )
            })
            .collect();
        for pair in 0..6 {
            let (home, away) = (format!("nt-{}", pair * 2), format!("nt-{}", pair * 2 + 1));
            teams[pair * 2].fixtures.push(domain::league::Fixture {
                postponement: None,
                id: format!("ntf-{pair}"),
                competition_id: "international-friendlies".to_string(),
                matchday: 1,
                date: today.clone(),
                home_team_id: home,
                away_team_id: away,
                competition: domain::league::FixtureCompetition::InternationalNation,
                status: domain::league::FixtureStatus::Scheduled,
                result: None,
            });
        }
        game.national_teams = teams;
        game
    }

    fn friendly_scores(game: &Game) -> std::collections::BTreeMap<String, (u8, u8)> {
        game.national_teams
            .iter()
            .flat_map(|team| team.fixtures.iter())
            .filter_map(|fixture| {
                let result = fixture.result.as_ref()?;
                Some((
                    format!("{}-{}", fixture.home_team_id, fixture.away_team_id),
                    (result.home_goals, result.away_goals),
                ))
            })
            .collect()
    }

    /// Given national-team friendlies due today,
    /// When the game is saved and reloaded before the day is played — the .db hands the national
    ///      teams back in name order, not the order they were made in —
    /// Then the day plays out as it would have without the reload: each fixture has a stream of
    ///      its own, so no fixture depends on how many were played before it.
    #[test]
    fn a_reload_before_a_national_window_does_not_change_its_results() {
        let dir = tempfile::tempdir().unwrap();
        let mut sm = SaveManager::init(&dir.path().join("saves")).unwrap();
        let mut game = game_with_a_window_today();
        game.seed = 11;
        let save_id = sm.create_save(&game, "Window").unwrap();
        let mut reloaded = sm.load_game(&save_id).unwrap();
        assert_ne!(
            game.national_teams
                .iter()
                .map(|t| t.id.clone())
                .collect::<Vec<_>>(),
            reloaded
                .national_teams
                .iter()
                .map(|t| t.id.clone())
                .collect::<Vec<_>>(),
            "the fixture must reorder the teams or this proves nothing"
        );

        ofm_core::turn::process_day(&mut game);
        ofm_core::turn::process_day(&mut reloaded);

        let scores = friendly_scores(&game);
        assert_eq!(scores.len(), 6, "the window was played");
        assert!(
            scores
                .values()
                .collect::<std::collections::BTreeSet<_>>()
                .len()
                > 1,
            "the six fixtures were not all settled by one stream"
        );
        assert_eq!(scores, friendly_scores(&reloaded));
    }

    /// Given a save written before World Cups were drawn from the game's seed,
    /// When it is loaded, twice,
    /// Then it is marked to keep drawing them the old way, and the mark is in the file:
    ///      the career in progress keeps the field and groups it was promised.
    #[test]
    fn loading_a_pre_v8_save_keeps_its_old_world_cup_draw() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        let mut sm = SaveManager::init(&saves_dir).unwrap();
        let save_id = sm
            .create_save(&sample_game(), "Pre World Cup Seed")
            .unwrap();
        let db_path = saves_dir.join(format!("{save_id}.db"));
        {
            let db = GameDatabase::open(&db_path).unwrap();
            let mut meta = meta_repo::load_meta(db.conn()).unwrap().unwrap();
            meta.save_format_version = 7;
            meta_repo::upsert_meta(db.conn(), &meta).unwrap();
        }

        let first = sm.load_game(&save_id).unwrap();
        let second = sm.load_game(&save_id).unwrap();

        assert!(first.legacy_world_cup_draw);
        assert!(second.legacy_world_cup_draw);
        let db = GameDatabase::open(&db_path).unwrap();
        let meta = meta_repo::load_meta(db.conn()).unwrap().unwrap();
        assert!(meta.legacy_world_cup_draw, "the mark was written back");
        assert_eq!(
            meta.save_format_version,
            meta_repo::CURRENT_SAVE_FORMAT_VERSION
        );
    }

    /// Eighteen players for `team_id`, enough that neither a load nor the day adds any.
    fn full_squad(team_id: &str) -> Vec<Player> {
        let template = sample_game().players.remove(0);
        [
            (Position::Goalkeeper, 2),
            (Position::Defender, 6),
            (Position::Midfielder, 6),
            (Position::Forward, 4),
        ]
        .into_iter()
        .flat_map(|(position, count)| (0..count).map(move |n| (position.clone(), n)))
        .map(|(position, n)| {
            let id = format!("{team_id}-{position:?}-{n}");
            let mut player = Player::new(
                id.clone(),
                id.clone(),
                id,
                "2000-01-01".to_string(),
                "GB".to_string(),
                position,
                template.attributes.clone(),
            );
            player.team_id = Some(team_id.to_string());
            player.stage_contract_end(Some("2029-06-30".to_string()));
            player
        })
        .collect()
    }

    /// Twelve leagues the player does not follow, each with one fixture today between two clubs of
    /// full squads and the return two weeks later. A league whose last match is today would be
    /// renewed at the end of the day, and its scores with it.
    fn game_with_unfollowed_leagues_today() -> Game {
        let mut game = sample_game();
        // Not an international-window date (9 September is one): a loaded save moves a match off
        // a window, and this test is about the reload not changing what is played.
        game.clock.current_date = Day::from_ymd(2026, 9, 16).unwrap().midnight();
        // No free agent for a load to sign.
        game.players.clear();
        let names = [
            "Zulu", "Alpha", "Yankee", "Bravo", "Xray", "Charlie", "Whiskey", "Delta", "Victor",
            "Echo", "Uniform", "Foxtrot",
        ];
        game.competitions.clear();
        for (n, name) in names.iter().enumerate() {
            let (home, away) = (format!("uh-{n}"), format!("ua-{n}"));
            for id in [&home, &away] {
                game.teams.push(Team::new(
                    id.clone(),
                    format!("{id} FC"),
                    id.to_uppercase(),
                    "GB".to_string(),
                    "Town".to_string(),
                    "Ground".to_string(),
                    20_000,
                ));
                game.players.extend(full_squad(id));
            }
            let mut league = domain::league::League::new(
                format!("unfollowed-{n}"),
                (*name).to_string(),
                2026,
                &[home.clone(), away.clone()],
            );
            let fixture = |id: String, matchday: u32, date: &str, home: &str, away: &str| Fixture {
                id,
                competition_id: format!("unfollowed-{n}"),
                matchday,
                date: date.to_string(),
                home_team_id: home.to_string(),
                away_team_id: away.to_string(),
                competition: FixtureCompetition::League,
                status: FixtureStatus::Scheduled,
                ..Default::default()
            };
            league.fixtures = vec![
                fixture(format!("uf-{n}"), 1, "2026-09-16", &home, &away),
                fixture(format!("ur-{n}"), 2, "2026-09-30", &away, &home),
            ];
            game.competitions.push(league);
        }
        game.followed_competition_ids = vec!["another-league".to_string()];
        game
    }

    /// The scores of the unfollowed leagues' matches, each played by the match engine.
    fn unfollowed_scores(game: &Game) -> std::collections::BTreeMap<String, (u8, u8)> {
        game.competitions
            .iter()
            .flat_map(|competition| competition.fixtures.iter())
            .filter_map(|fixture| {
                let result = fixture.result.as_ref()?;
                assert!(result.report.is_some(), "{} has no report", fixture.id);
                Some((fixture.id.clone(), (result.home_goals, result.away_goals)))
            })
            .collect()
    }

    /// Given leagues the player does not follow with a match each today,
    /// When the game is saved and reloaded before the day is played, and the .db hands the
    ///      competitions back in another order (by priority, season and name),
    /// Then every match is played and ends as it would have without the reload.
    #[test]
    fn a_reload_before_an_unfollowed_matchday_does_not_change_its_results() {
        let dir = tempfile::tempdir().unwrap();
        let mut sm = SaveManager::init(&dir.path().join("saves")).unwrap();
        let mut made = game_with_unfollowed_leagues_today();
        made.seed = 11;
        let made_id = sm.create_save(&made, "Made").unwrap();
        // What a load does to a hand-made game (positions, contracts) is done to both sides.
        let mut game = sm.load_game(&made_id).unwrap();
        game.competitions.reverse();
        let save_id = sm.create_save(&game, "Reordered").unwrap();
        let mut reloaded = sm.load_game(&save_id).unwrap();
        let order = |g: &Game| {
            g.competitions
                .iter()
                .map(|c| c.id.clone())
                .collect::<Vec<_>>()
        };
        assert_ne!(
            order(&game),
            order(&reloaded),
            "the reload must reorder the competitions or this proves nothing"
        );

        ofm_core::turn::process_day(&mut game);
        ofm_core::turn::process_day(&mut reloaded);

        let scores = unfollowed_scores(&game);
        assert_eq!(scores.len(), 12, "every match was played");
        let distinct: std::collections::BTreeSet<_> = scores.values().collect();
        assert!(distinct.len() > 1, "all twelve matches ended alike");
        assert_eq!(scores, unfollowed_scores(&reloaded));
    }

    /// Given a career begun from an old save (a new game from a save),
    /// When it is loaded for that purpose,
    /// Then it is a new game, drawn from its own seed: the mark that keeps an old career's World
    ///      Cup draws is not carried into the new one.
    #[test]
    fn a_new_game_from_an_old_save_is_not_marked_legacy() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        let mut sm = SaveManager::init(&saves_dir).unwrap();
        let save_id = sm.create_save(&sample_game(), "Old").unwrap();
        {
            let db = GameDatabase::open(&saves_dir.join(format!("{save_id}.db"))).unwrap();
            let mut meta = meta_repo::load_meta(db.conn()).unwrap().unwrap();
            meta.save_format_version = 7;
            meta_repo::upsert_meta(db.conn(), &meta).unwrap();
        }

        let fresh = sm.new_game_from_save(&save_id).unwrap();

        assert!(!fresh.legacy_world_cup_draw);
    }

    /// Given an old career that never had its browser tactics copied in (its save is unmarked)
    /// When a new game is begun from that save
    /// Then the new career is marked as already imported: it keeps the save's own tactics library
    ///      (#883) and must not pull in a browser library that belongs to some other career.
    #[test]
    fn a_new_game_from_a_save_never_imports_the_browser_tactics() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        let mut sm = SaveManager::init(&saves_dir).unwrap();
        let mut old = sample_game();
        old.legacy_tactics_imported = false;
        let save_id = sm.create_save(&old, "Old").unwrap();

        let fresh = sm.new_game_from_save(&save_id).unwrap();

        assert!(fresh.legacy_tactics_imported);
    }

    /// Given a save written after World Cups were seeded from the game,
    /// When it is loaded,
    /// Then it is not marked: a new game re-rolls its World Cups from its own seed.
    #[test]
    fn loading_a_current_format_save_is_not_marked_legacy() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        let mut sm = SaveManager::init(&saves_dir).unwrap();
        let save_id = sm.create_save(&sample_game(), "New").unwrap();

        let loaded = sm.load_game(&save_id).unwrap();

        assert!(!loaded.legacy_world_cup_draw);
    }

    /// The fallback is for saves that have no seed, not a reseed: a current-format
    /// save keeps the one it was given, or every load would change the game.
    #[test]
    fn loading_a_current_format_save_keeps_its_seed() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        let mut sm = SaveManager::init(&saves_dir).unwrap();
        let mut game = sample_game();
        game.seed = 0xC0FF_EE00_1234_5678;
        let save_id = sm.create_save(&game, "Seeded").unwrap();

        let loaded = sm.load_game(&save_id).unwrap();

        assert_eq!(loaded.seed, 0xC0FF_EE00_1234_5678);
    }

    #[test]
    fn loading_a_pre_v6_save_floors_cash_to_sixteen_weeks_of_wages() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        let mut sm = SaveManager::init(&saves_dir).unwrap();
        let mut game = sample_game();
        game.players[0].team_id = Some("team-001".to_string());
        game.players[0].stage_wage(5_000);
        game.teams[0].finance = 1_000;
        let save_id = sm.create_save(&game, "Pre Weekly Lock").unwrap();
        let db_path = saves_dir.join(format!("{save_id}.db"));

        {
            let db = GameDatabase::open(&db_path).unwrap();
            let mut meta = meta_repo::load_meta(db.conn()).unwrap().unwrap();
            meta.save_format_version = 5;
            meta_repo::upsert_meta(db.conn(), &meta).unwrap();
        }

        let loaded = sm.load_game(&save_id).unwrap();
        assert_eq!(
            loaded.teams[0].finance,
            5_000 * ofm_core::finances::MIN_OPENING_RUNWAY_WEEKS
        );

        let db = GameDatabase::open(&db_path).unwrap();
        let meta = meta_repo::load_meta(db.conn()).unwrap().unwrap();
        assert_eq!(
            meta.save_format_version,
            meta_repo::CURRENT_SAVE_FORMAT_VERSION
        );

        let loaded_again = sm.load_game(&save_id).unwrap();
        assert_eq!(
            loaded_again.teams[0].finance,
            5_000 * ofm_core::finances::MIN_OPENING_RUNWAY_WEEKS
        );
    }

    #[test]
    fn loading_a_current_format_save_does_not_apply_the_weekly_unit_runway_floor() {
        // Guard only: develop never topped up, so this also passed there.
        // Proof of the format-6 migration is the pre-v6 load tests above.
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        let mut sm = SaveManager::init(&saves_dir).unwrap();
        let mut game = sample_game();
        game.players[0].team_id = Some("team-001".to_string());
        game.players[0].stage_wage(5_000);
        game.teams[0].finance = 1_000;
        let save_id = sm.create_save(&game, "Current Format").unwrap();

        let loaded = sm.load_game(&save_id).unwrap();
        assert_eq!(loaded.teams[0].finance, 1_000);
    }

    /// Given a settled current-format save whose employed coach is unpaid and whose wage cap is
    /// below the new bill
    /// When the save is loaded
    /// Then the closed formula prices the coach, the cap covers the new bill, cash and the journal
    /// stay put, and a fresh reader sees the repair on disk.
    #[test]
    fn loading_a_current_format_save_prices_unpaid_staff_and_persists_the_lifted_cap() {
        // Let other load repairs settle first so this test's resave is the staff repair's own
        // flag: employ the coach and pay him before create, load once, then inject wage 0 and a
        // deficient cap behind load_game. Employing only at inject time would also trip football
        // identity.
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        let mut sm = SaveManager::init(&saves_dir).unwrap();
        let mut game = sample_game();
        {
            let coach = game
                .staff
                .iter_mut()
                .find(|member| member.id == "staff-001")
                .expect("sample staff");
            coach.team_id = Some("team-001".to_string());
            coach.wage = 999;
        }
        let save_id = sm.create_save(&game, "Unpaid Staff Career").unwrap();
        let db_path = saves_dir.join(format!("{save_id}.db"));
        sm.load_game(&save_id).unwrap();

        const COACH_WAGE: u32 = 3_700; // Coach coaching 75, club reputation 500.
        let (cash_before, journal_len_before, player_bill) = {
            let db = GameDatabase::open_save(&db_path).unwrap();
            let mut staff = staff_repo::load_all_staff(db.conn()).unwrap();
            let coach = staff
                .iter_mut()
                .find(|member| member.id == "staff-001")
                .expect("the settled save still has the coach");
            assert_eq!(coach.team_id.as_deref(), Some("team-001"));
            assert_ne!(coach.wage, 0, "the premise: settle left him paid");
            coach.wage = 0;
            staff_repo::replace_staff_list(db.conn(), &staff).unwrap();

            let mut teams = team_repo::load_all_teams(db.conn()).unwrap();
            let club = teams
                .iter_mut()
                .find(|team| team.id == "team-001")
                .expect("the settled save has the club");
            club.wage_budget = 1_000;
            team_repo::upsert_teams(db.conn(), &teams).unwrap();

            let injected = GamePersistenceReader::read_game(&db).unwrap();
            let coach = injected
                .staff
                .iter()
                .find(|member| member.id == "staff-001")
                .expect("injected coach");
            assert_eq!(coach.wage, 0, "the premise: the unpaid wage is on disk");
            let club = injected
                .teams
                .iter()
                .find(|team| team.id == "team-001")
                .expect("injected club");
            assert_eq!(club.wage_budget, 1_000);
            let player_bill: i64 = injected
                .players
                .iter()
                .filter(|player| player.team_id.as_deref() == Some("team-001"))
                .map(|player| i64::from(player.wage()))
                .sum();
            (club.finance, injected.cash_journal.len(), player_bill)
        };

        sm.load_game(&save_id).unwrap();

        let expected_cap = player_bill + i64::from(COACH_WAGE);
        {
            let db = GameDatabase::open_save(&db_path).unwrap();
            let from_disk = GamePersistenceReader::read_game(&db).unwrap();
            let coach = from_disk
                .staff
                .iter()
                .find(|member| member.id == "staff-001")
                .expect("the coach is still in the save");
            let club = from_disk
                .teams
                .iter()
                .find(|team| team.id == "team-001")
                .expect("the club is still in the save");
            assert_eq!(coach.wage, COACH_WAGE);
            assert_eq!(club.wage_budget, expected_cap);
            assert_eq!(club.finance, cash_before);
            assert_eq!(from_disk.cash_journal.len(), journal_len_before);
        }

        sm.load_game(&save_id).unwrap();
        let db = GameDatabase::open_save(&db_path).unwrap();
        let again = GamePersistenceReader::read_game(&db).unwrap();
        let coach_again = again
            .staff
            .iter()
            .find(|member| member.id == "staff-001")
            .expect("the coach survives a second load");
        let club_again = again
            .teams
            .iter()
            .find(|team| team.id == "team-001")
            .expect("the club survives a second load");
        assert_eq!(coach_again.wage, COACH_WAGE);
        assert_eq!(club_again.wage_budget, expected_cap);
        assert_eq!(club_again.finance, cash_before);
        assert_eq!(again.cash_journal.len(), journal_len_before);
    }

    #[test]
    fn test_load_game_does_not_seed_a_current_save_whose_ledger_is_merely_empty() {
        // A career started from an existing save has an empty ledger and inherits
        // the world's `world_history`. Seeding on emptiness rather than on the
        // save format would take the previous career's World Cup winners as
        // already announced, and this one would never hear about them.
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        let mut sm = SaveManager::init(&saves_dir).unwrap();
        let mut game = sample_game();
        game.world_history.record_world_cup_champion(
            domain::world_history::WorldCupChampionRecord {
                year: 2030,
                nation_code: "BRA".to_string(),
                nation_name: "Brazil".to_string(),
            },
        );
        game.emitted_events.clear();
        let save_id = sm.create_save(&game, "Fresh Career").unwrap();

        let loaded = sm.load_game(&save_id).unwrap();

        // Only the seed is under test: the sample club is below the squad floor,
        // so loading it rightly warns about that, and that warning is ledgered.
        assert!(
            !loaded.emitted_events.contains("world_cup_champion_2030"),
            "a current-format save must not be seeded from its world history, got {:?}",
            loaded.emitted_events
        );
    }

    #[test]
    fn test_save_game_updates_existing() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");

        let mut sm = SaveManager::init(&saves_dir).unwrap();
        let mut game = sample_game();

        let save_id = sm.create_save(&game, "Career").unwrap();
        let old_checksum = sm.list_saves()[0].checksum.clone();

        // Advance the game
        game.clock.advance_days(7);
        game.manager.reputation = 999;

        sm.save_game(&game, &save_id).unwrap();

        let saves = sm.list_saves();
        assert_eq!(saves.len(), 1);
        // Checksum should change since data changed
        assert_ne!(saves[0].checksum, old_checksum);

        // Reload and verify
        let loaded = sm.load_game(&save_id).unwrap();
        assert_eq!(loaded.manager.reputation, 999);
    }

    #[test]
    fn test_save_and_load_roundtrips_all_managers() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");

        let mut sm = SaveManager::init(&saves_dir).unwrap();
        let mut game = sample_game_with_league();

        let mut rival_team = Team::new(
            "team-003".to_string(),
            "Rivals City".to_string(),
            "RIV".to_string(),
            "GB".to_string(),
            "Manchester".to_string(),
            "Rivals Park".to_string(),
            42000,
        );
        rival_team.manager_id = Some("mgr-ai".to_string());
        game.teams.push(rival_team);

        let mut ai_manager = domain::manager::Manager::new(
            "mgr-ai".to_string(),
            "Marco".to_string(),
            "Rossi".to_string(),
            "1978-03-12".to_string(),
            "Italy".to_string(),
        );
        ai_manager.hire("team-003".to_string());
        game.managers.push(ai_manager);

        let save_id = sm.create_save(&game, "Manager World").unwrap();
        let loaded = sm.load_game(&save_id).unwrap();

        // Not an exact count: clubs without a manager are now given a
        // generated one, so the total depends on how many teams the fixture
        // has. What matters here is that the authored manager round-trips.
        assert!(loaded.managers.len() >= 2);
        assert!(
            loaded
                .managers
                .iter()
                .any(|manager| manager.id == "mgr-user")
        );
        assert!(loaded.managers.iter().any(|manager| {
            manager.id == "mgr-ai" && manager.team_id.as_deref() == Some("team-003")
        }));
    }

    #[test]
    fn test_load_game_backfills_missing_ai_managers() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");

        let mut sm = SaveManager::init(&saves_dir).unwrap();
        let mut game = sample_game_with_league();

        let rival_team = Team::new(
            "team-003".to_string(),
            "Rivals City".to_string(),
            "RIV".to_string(),
            "GB".to_string(),
            "Manchester".to_string(),
            "Rivals Park".to_string(),
            42000,
        );
        game.teams.push(rival_team);

        let mut assistant = domain::staff::Staff::new(
            "staff-ai".to_string(),
            "Marco".to_string(),
            "Rossi".to_string(),
            "1978-03-12".to_string(),
            StaffRole::AssistantManager,
            StaffAttributes {
                coaching: 70,
                judging_ability: 60,
                judging_potential: 60,
                physiotherapy: 30,
            },
        );
        assistant.nationality = "Italy".to_string();
        assistant.team_id = Some("team-003".to_string());
        game.staff.push(assistant);

        let save_id = sm.create_save(&game, "Legacy Single Manager").unwrap();
        let loaded = sm.load_game(&save_id).unwrap();

        assert!(loaded.managers.len() >= 2);
        // The club gets a manager, but not by promoting its assistant: an
        // assistant manager stays an assistant, and a hand-authored one must
        // never be handed a job the author did not write.
        let manager = loaded
            .managers
            .iter()
            .find(|manager| manager.team_id.as_deref() == Some("team-003"))
            .expect("the club was left without a manager");
        let assistant = loaded
            .staff
            .iter()
            .find(|member| member.id == "staff-ai")
            .expect("the assistant was taken off the staff list");
        // Compared field by field against the assistant rather than to a name
        // literal: the promotion copied name *and* date of birth, so checking
        // only one of them would pass a half-regression.
        assert_ne!(
            (&manager.first_name, &manager.last_name),
            (&assistant.first_name, &assistant.last_name),
            "the manager took the assistant's name"
        );
        assert_ne!(
            manager.date_of_birth, assistant.date_of_birth,
            "the manager took the assistant's date of birth"
        );
        assert!(
            loaded
                .teams
                .iter()
                .find(|team| team.id == "team-003")
                .and_then(|team| team.manager_id.clone())
                .is_some()
        );

        // `load_game` seeds on every load and only resaves when something
        // changed, so everything above holds whether the backfill reached disk
        // or is quietly re-invented on each load. Loading a second time does not
        // separate those either: generation is deterministic, so a regenerated
        // manager comes back identical down to the id. Reading the file settles
        // it — the save itself has to carry the manager.
        let manager_id = manager.id.clone();
        let db = crate::game_database::GameDatabase::open(&saves_dir.join(format!("{save_id}.db")))
            .unwrap();
        let stored = crate::repositories::manager_repo::load_all_managers(db.conn()).unwrap();
        assert!(
            stored.iter().any(|candidate| candidate.id == manager_id),
            "the backfilled manager was never written to the save"
        );
        let stored_staff = crate::repositories::staff_repo::load_all_staff(db.conn()).unwrap();
        let stored_assistant = stored_staff
            .iter()
            .find(|member| member.id == "staff-ai")
            .expect("the assistant is missing from the save");
        assert_eq!(
            stored_assistant.role,
            StaffRole::AssistantManager,
            "the stored assistant's role changed"
        );
        assert_eq!(
            stored_assistant.team_id.as_deref(),
            Some("team-003"),
            "the stored assistant left the club"
        );
    }

    /// A board state with nothing at its default: a closed and an open stint, a forecast closed
    /// with its real points and one still open, a club's mandate for the edition and a newcomer's
    /// contract for its remaining matches, the next id and the adoption step moved on.
    fn a_board_nothing_like_the_default() -> domain::board::BoardState {
        use domain::board::{
            AmbitionContribution, AmbitionFactor, BoardState, ClubEditionForecast, MandateKind,
            RequestBasis, SeasonMandate, Stint,
        };
        let forecast = |club: &str, season: u32, actual: Option<(u32, u32)>| ClubEditionForecast {
            club_id: club.into(),
            competition_id: "league-1".into(),
            season,
            model_version: 1,
            issued_on: format!("{season}-07-01"),
            club_ovr: 68.125,
            ovr_rank: 4,
            clubs: 18,
            games: 34,
            ovr_points: 51.75,
            residual_points: -3.25,
            partial: actual.is_none(),
            actual_points: actual.map(|(points, _)| points),
            actual_games: actual.map(|(_, games)| games),
            settlement: Some(domain::board::Settlement::Scoreline),
        };
        BoardState {
            // The current step: an older one would be adopted again on load.
            adoption_version: 2,
            income_history_from: Some("2027-05-24".into()),
            wage_budgets_judged: [("team-002".to_string(), 2027)].into(),
            next_stint_id: 7,
            stints: vec![
                Stint {
                    id: 5,
                    manager_id: "mgr-ai".into(),
                    club_id: "team-002".into(),
                    started_on: "2025-08-01".into(),
                    ended_on: Some("2026-03-09".into()),
                    finance_used: 2,
                    finance_last_applied: Some("2026-01-05".into()),
                    // Non-default, so the round trip proves the field is stored.
                    opened_after_the_days_matches: true,
                    league_matches_judged: Some(23),
                    reviews: vec![domain::board::EditionReview {
                        competition_id: "league-1".into(),
                        season: 2026,
                        verdict: domain::board::ReviewVerdict::NearMiss,
                        points_short: 2,
                        change: 0,
                        reviewed_on: "2026-05-30".into(),
                    }],
                    pressure: domain::board::BoardPressure {
                        results: -8,
                        finance: -4,
                        review: 0,
                        drift: 1,
                    },
                },
                Stint {
                    id: 6,
                    manager_id: "mgr-user".into(),
                    club_id: "team-001".into(),
                    started_on: "2026-07-01".into(),
                    league_matches_judged: Some(4),
                    ..Stint::default()
                },
            ],
            forecasts: vec![
                forecast("team-001", 2025, Some((58, 34))),
                forecast("team-001", 2026, None),
            ],
            mandates: vec![
                SeasonMandate {
                    club_id: "team-001".into(),
                    competition_id: "league-1".into(),
                    season: 2026,
                    kind: MandateKind::FullEdition,
                    stint_id: None,
                    issued_on: "2026-07-01".into(),
                    model_version: 2,
                    position_target: Some(5),
                    points_floor: 49,
                    games: 34,
                    requested_points: 53.25,
                    expected_wins: 14,
                    ambition: vec![
                        AmbitionContribution {
                            factor: AmbitionFactor::RecentFinishes,
                            points: 1.25,
                        },
                        AmbitionContribution {
                            factor: AmbitionFactor::Reputation,
                            points: 0.5,
                        },
                    ],
                    request_basis: Some(RequestBasis {
                        ovr_rank: 4,
                        clubs: 18,
                        squad_points: 50.25,
                        form_points: 1.25,
                        season_limit_points: 0.0,
                    }),
                },
                SeasonMandate {
                    club_id: "team-002".into(),
                    competition_id: "league-1".into(),
                    season: 2026,
                    kind: MandateKind::Remaining,
                    stint_id: Some(5),
                    issued_on: "2026-11-02".into(),
                    model_version: 2,
                    position_target: None,
                    points_floor: 23,
                    games: 20,
                    requested_points: 27.75,
                    expected_wins: 7,
                    ambition: Vec::new(),
                    // A takeover contract held at its matches' points, so every part of its basis
                    // differs from the default.
                    request_basis: Some(RequestBasis {
                        ovr_rank: 7,
                        clubs: 18,
                        squad_points: 24.5,
                        form_points: 1.0,
                        season_limit_points: 2.25,
                    }),
                },
            ],
        }
    }

    /// Given a career whose board state has stints (one ended) and forecasts (one closed)
    /// When it is saved and loaded by a fresh manager
    /// Then the board state is exactly what was saved, and it sits in the board_json cell
    #[test]
    fn the_board_state_survives_a_save_and_a_fresh_load() {
        let dir = tempfile::tempdir().unwrap();
        let saves = dir.path().join("saves");
        let mut game = sample_game();
        game.board = a_board_nothing_like_the_default();
        let id = SaveManager::init(&saves)
            .unwrap()
            .create_save(&game, "Board")
            .unwrap();

        let stored: String = rusqlite::Connection::open(saves.join(format!("{id}.db")))
            .unwrap()
            .query_row("SELECT board_json FROM game_meta", [], |row| row.get(0))
            .unwrap();
        let loaded = SaveManager::init(&saves).unwrap().load_game(&id).unwrap();

        assert_ne!(stored, "{}");
        assert_eq!(loaded.board, game.board);
    }

    /// Takes a save's file back to the version before `migration`, wherever that sits now: a later
    /// one must not make a test claim a layout its file does not have. Every table and column added
    /// since is dropped, and every table removed since is put back empty.
    fn take_back_to_before(save: &rusqlite::Connection, migration: &str) {
        let version = crate::migrations::MIGRATIONS
            .iter()
            .position(|(name, _)| *name == migration)
            .expect("the migration is registered");
        let before = crate::migrations::expected_layout(version).unwrap();
        let latest =
            crate::migrations::expected_layout(crate::migrations::MIGRATION_COUNT).unwrap();
        for (table, columns) in &latest {
            let Some(kept) = before.get(table) else {
                save.execute(&format!(r#"DROP TABLE "{table}""#), [])
                    .unwrap();
                continue;
            };
            for column in columns {
                if !kept.contains(column) {
                    save.execute(
                        &format!(r#"ALTER TABLE "{table}" DROP COLUMN "{column}""#),
                        [],
                    )
                    .unwrap();
                }
            }
        }
        let mut reference = rusqlite::Connection::open_in_memory().unwrap();
        crate::migrations::all_migrations()
            .to_version(&mut reference, version)
            .unwrap();
        for table in before.keys().filter(|table| !latest.contains_key(*table)) {
            let sql: String = reference
                .query_row(
                    "SELECT sql FROM sqlite_master WHERE type = 'table' AND name = ?1",
                    [table],
                    |row| row.get(0),
                )
                .unwrap();
            save.execute(&sql, []).unwrap();
        }
        assert_eq!(crate::migrations::layout_of(save).unwrap(), before);
        save.pragma_update(None, "user_version", version as i64)
            .unwrap();
    }

    /// A pre-SQLite `saves.db` in `folder` holding `game`, as a legacy save held one.
    fn write_pre_sqlite_save(folder: &std::path::Path, game: &Game) {
        let conn = rusqlite::Connection::open(folder.join("saves.db")).unwrap();
        conn.execute_batch(
            "CREATE TABLE saves (
                id              TEXT PRIMARY KEY,
                name            TEXT NOT NULL,
                manager_name    TEXT NOT NULL,
                game_data       TEXT NOT NULL,
                created_at      TEXT NOT NULL DEFAULT (datetime('now')),
                last_played_at  TEXT NOT NULL DEFAULT (datetime('now'))
            );",
        )
        .unwrap();
        let json = ofm_core::wire::truthful_value(game).unwrap().to_string();
        conn.execute(
            "INSERT INTO saves (id, name, manager_name, game_data) VALUES ('old', 'Old', 'M', ?1)",
            [json],
        )
        .unwrap();
    }

    /// Given a v074 save and a save from before SQLite, their players unmarked, one without a club
    /// When each is loaded, and the academies then take in recruits
    /// Then every player of the save is marked, the free agent waits from the day of loading, and
    ///      no recruit is marked
    #[test]
    fn everyone_in_an_older_save_is_marked() {
        let dir = tempfile::tempdir().unwrap();
        let saves = dir.path().join("saves");
        let mut game = sample_game_with_side_specific_starting_xi(false);
        let mut agent = make_lineup_player("free", Position::Striker, Footedness::Right);
        agent.team_id = None;
        game.players.push(agent);
        let from_v074 = SaveManager::init(&saves)
            .unwrap()
            .create_save(&game, "Before the marks")
            .unwrap();
        {
            let old = rusqlite::Connection::open(saves.join(format!("{from_v074}.db"))).unwrap();
            take_back_to_before(&old, "v075_player_leaving.sql");
        }
        write_pre_sqlite_save(dir.path(), &game);
        let mut manager = SaveManager::init(&saves).unwrap();
        let migrated =
            crate::legacy_migration::migrate_legacy_saves(dir.path(), &mut manager).unwrap();
        let [
            crate::legacy_migration::LegacyMigrationResult::Success {
                new_id: pre_sqlite, ..
            },
        ] = migrated.as_slice()
        else {
            panic!("the save from before SQLite was not migrated: {migrated:?}");
        };

        for id in [&from_v074, pre_sqlite] {
            let mut loaded = manager.load_game(id).unwrap();
            let known: Vec<String> = loaded.players.iter().map(|p| p.id.clone()).collect();
            assert_eq!(known.len(), game.players.len());
            assert!(loaded.players.iter().all(|p| p.protected_from_leaving));
            let free = loaded.players.iter().find(|p| p.id == "free").unwrap();
            assert_eq!(free.without_a_club_since(), Some("2026-07-01"));

            let today = loaded.clock.today();
            ofm_core::youth_intake::apply_youth_intake(&mut loaded, today, 2026);

            let recruits: Vec<_> = loaded
                .players
                .iter()
                .filter(|p| !known.contains(&p.id))
                .collect();
            assert!(!recruits.is_empty());
            assert!(recruits.iter().all(|p| !p.protected_from_leaving));
        }
    }

    /// Given a v074 save whose computer club has no keeper, and two free keepers nobody marked
    /// When it is loaded, which signs them both for that club
    /// Then the two it signed are marked, and are so in the file the repair wrote
    #[test]
    fn a_player_signed_while_an_older_save_loads_is_marked() {
        let dir = tempfile::tempdir().unwrap();
        let mut manager = SaveManager::init(dir.path()).unwrap();
        let mut game = two_sound_clubs();
        release_the_keepers(&mut game);
        assert!(game.players.iter().all(|p| !p.protected_from_leaving));
        let id = manager.create_save(&game, "Before the marks").unwrap();
        let file = dir.path().join(format!("{id}.db"));
        {
            let old = rusqlite::Connection::open(&file).unwrap();
            take_back_to_before(&old, "v075_player_leaving.sql");
        }

        let loaded = SaveManager::init(dir.path())
            .unwrap()
            .load_game(&id)
            .unwrap();

        let db = GameDatabase::open(&file).unwrap();
        let written = GamePersistenceReader::read_game(&db).unwrap();
        for game in [&loaded, &written] {
            let keepers: Vec<_> = game
                .players
                .iter()
                .filter(|p| p.id.starts_with("team-002-Goalkeeper"))
                .map(|p| (p.team_id.as_deref(), p.protected_from_leaving))
                .collect();
            assert_eq!(keepers, [(Some("team-002"), true); 2]);
        }
    }

    /// Given a player made to fill a national squad, 100 days ago
    /// When the career is saved and loaded
    /// Then he has still been without a club for 100 days
    #[test]
    fn waiting_time_survives_a_save() {
        use ofm_core::without_a_club::days_without_a_club;
        let dir = tempfile::tempdir().unwrap();
        let mut manager = SaveManager::init(&dir.path().join("saves")).unwrap();
        let mut game = sample_game();
        let mut rng = ofm_core::seed::rng_for_seed(597, "test", "-");
        let mut agent = ofm_core::generator::generate_national_team_player("GB", 5, 2026, &mut rng);
        agent.note_without_a_club(&game.clock.today().to_iso());
        let id = agent.id.clone();
        game.players.push(agent);
        game.clock.advance_days(100);
        let save = manager.create_save(&game, "Waiting").unwrap();

        let loaded = manager.load_game(&save).unwrap();

        let agent = loaded.players.iter().find(|p| p.id == id).unwrap();
        assert_eq!(days_without_a_club(agent, loaded.clock.today()), 100);
    }

    /// Given a save from before 0.4.0, with one match given a score when the career began and one
    ///       when a load found it missed, and a forecast made for a league settled that way
    /// When it is loaded
    /// Then the words those builds wrote for all three are still read, and both scores stand
    #[test]
    fn a_save_with_matches_an_older_build_only_scored_still_loads() {
        use domain::league::{MatchResult, UnplayedReason};
        let dir = tempfile::tempdir().unwrap();
        let mut sm = SaveManager::init(dir.path()).unwrap();
        let mut game = sample_game_with_league();
        let mut league = game.league.clone().expect("a league");
        for (id, date, unplayed) in [
            ("before", "2026-06-20", UnplayedReason::BeforeTheCareer),
            ("missed", "2026-06-27", UnplayedReason::MissedDay),
        ] {
            league.fixtures.push(Fixture {
                id: id.to_string(),
                date: date.to_string(),
                status: FixtureStatus::Completed,
                result: Some(MatchResult {
                    home_goals: 4,
                    unplayed: Some(unplayed),
                    ..Default::default()
                }),
                ..league.fixtures[0].clone()
            });
        }
        game.competitions = vec![league];
        game.board = a_board_nothing_like_the_default();
        let id = sm.create_save(&game, "Older Career").unwrap();
        let (fixtures, board): (String, String) = {
            let db = GameDatabase::open_save(&dir.path().join(format!("{id}.db"))).unwrap();
            db.conn()
                .query_row(
                    "SELECT fixtures_json, board_json FROM competitions, game_meta",
                    [],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .unwrap()
        };
        assert!(
            fixtures.contains(r#""unplayed":"BeforeTheCareer""#),
            "{fixtures}"
        );
        assert!(fixtures.contains(r#""unplayed":"MissedDay""#), "{fixtures}");
        assert!(board.contains(r#""settlement":"Scoreline""#), "{board}");

        let loaded = sm.load_game(&id).unwrap();

        let scored: Vec<_> = loaded.competitions[0]
            .fixtures
            .iter()
            .filter_map(|fixture| fixture.result.as_ref())
            .map(|result| (result.home_goals, result.unplayed))
            .collect();
        assert_eq!(
            scored,
            [
                (4, Some(UnplayedReason::BeforeTheCareer)),
                (4, Some(UnplayedReason::MissedDay))
            ]
        );
        assert_eq!(loaded.board.forecasts, game.board.forecasts);
    }

    /// Given a save written by the build before the board existed: its game_meta has no
    /// board_json column and the database is at the previous migration, and its user is in
    /// charge of a club since 1 July 2026
    /// When it is loaded
    /// Then the board state is the default, adopted: one stint for that club from that date, the
    /// career entry carrying its id, and the adoption step set
    #[test]
    fn a_save_from_before_the_board_loads_with_the_default_state_and_is_adopted() {
        let dir = tempfile::tempdir().unwrap();
        let saves = dir.path().join("saves");
        let mut game = sample_game();
        game.teams[0].manager_id = Some("mgr-user".to_string());
        game.manager
            .career_history
            .push(domain::manager::ManagerCareerEntry::open(
                "team-001".into(),
                "London FC".into(),
                "2026-07-01".into(),
            ));
        game.sync_user_manager_record();
        game.board = domain::board::BoardState::default();
        let id = SaveManager::init(&saves)
            .unwrap()
            .create_save(&game, "Before the board")
            .unwrap();
        // One load first, so every other first-load repair is settled and saved: the load under
        // test then has only the adoption to save.
        SaveManager::init(&saves).unwrap().load_game(&id).unwrap();
        {
            let old = rusqlite::Connection::open(saves.join(format!("{id}.db"))).unwrap();
            take_back_to_before(&old, "v069_board_state.sql");
        }

        let loaded = SaveManager::init(&saves).unwrap().load_game(&id).unwrap();

        assert_eq!(loaded.board.adoption_version, 2);
        assert_eq!(loaded.board.stints.len(), 1);
        let stint = &loaded.board.stints[0];
        assert_eq!(
            (stint.manager_id.as_str(), stint.club_id.as_str()),
            ("mgr-user", "team-001")
        );
        assert_eq!(stint.started_on, "2026-07-01");
        assert_eq!(
            loaded.manager.current_stint("team-001").unwrap().stint_id,
            Some(stint.id)
        );
        let stored: String = rusqlite::Connection::open(saves.join(format!("{id}.db")))
            .unwrap()
            .query_row("SELECT board_json FROM game_meta", [], |row| row.get(0))
            .unwrap();
        let stored: domain::board::BoardState = serde_json::from_str(&stored).unwrap();
        assert_eq!(stored, loaded.board, "the adoption was saved");
    }

    /// Given a save whose board_json no longer parses
    /// When it is loaded
    /// Then the load fails, and does not start the board over from the default
    #[test]
    fn a_save_whose_board_state_does_not_read_does_not_load() {
        let dir = tempfile::tempdir().unwrap();
        let saves = dir.path().join("saves");
        let mut game = sample_game();
        game.board = a_board_nothing_like_the_default();
        let id = SaveManager::init(&saves)
            .unwrap()
            .create_save(&game, "Broken board")
            .unwrap();
        rusqlite::Connection::open(saves.join(format!("{id}.db")))
            .unwrap()
            .execute("UPDATE game_meta SET board_json = '{\"stints\": [oops'", [])
            .unwrap();

        let loaded = SaveManager::init(&saves).unwrap().load_game(&id);

        assert!(loaded.is_err());
    }

    /// Given a career with stints and forecasts, and a manager in post at a club
    /// When a new career is started from its save
    /// Then the old career's stints and forecasts are gone and the managers now in post are
    ///      adopted afresh
    #[test]
    fn a_new_career_from_a_save_does_not_inherit_the_old_boards_history() {
        let dir = tempfile::tempdir().unwrap();
        let mut manager = SaveManager::init(&dir.path().join("saves")).unwrap();
        let mut game = sample_game();
        game.teams[0].manager_id = Some("mgr-user".to_string());
        game.board = a_board_nothing_like_the_default();
        let id = manager.create_save(&game, "Old career").unwrap();

        let fresh = manager.new_game_from_save(&id).unwrap();

        assert!(fresh.board.forecasts.is_empty());
        let stints: Vec<(u64, &str)> = fresh
            .board
            .stints
            .iter()
            .map(|stint| (stint.id, stint.manager_id.as_str()))
            .collect();
        assert_eq!(stints, vec![(1, "mgr-user")]);
        assert_eq!(fresh.board.adoption_version, 2);
    }

    /// Given an active job-offer cooldown
    /// When the career is saved and loaded by a fresh manager
    /// Then the elapsed cooldown days survive.
    #[test]
    fn job_offer_cooldown_survives_save_and_load() {
        let dir = tempfile::tempdir().unwrap();
        let saves = dir.path().join("saves");
        let mut game = sample_game();
        game.days_since_last_job_offer = Some(17);
        let id = SaveManager::init(&saves)
            .unwrap()
            .create_save(&game, "Cooldown")
            .unwrap();

        let reader = rusqlite::Connection::open(saves.join(format!("{id}.db"))).unwrap();
        let stored: Option<u32> = reader
            .query_row(
                "SELECT days_since_last_job_offer FROM game_meta",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(stored, Some(17));
        let loaded = SaveManager::init(&saves).unwrap().load_game(&id).unwrap();
        assert_eq!(loaded.days_since_last_job_offer, Some(17));
    }

    /// Given a career whose season ended with 7 journal posts
    /// When it is saved and loaded by a fresh manager
    /// Then the journal cursor survives
    #[test]
    fn rollover_journal_len_survives_save_and_load() {
        let dir = tempfile::tempdir().unwrap();
        let saves = dir.path().join("saves");
        let mut game = sample_game();
        game.last_season_rollover_on = Some("2027-05-25".to_string());
        game.last_season_rollover_journal_len = Some(7);
        let id = SaveManager::init(&saves)
            .unwrap()
            .create_save(&game, "Rollover")
            .unwrap();

        let reader = rusqlite::Connection::open(saves.join(format!("{id}.db"))).unwrap();
        let stored: Option<u32> = reader
            .query_row(
                "SELECT last_season_rollover_journal_len FROM game_meta",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(stored, Some(7));
        let loaded = SaveManager::init(&saves).unwrap().load_game(&id).unwrap();
        assert_eq!(loaded.last_season_rollover_journal_len, Some(7));
    }

    /// Given a saved career with a job-offer cooldown
    /// When a new career is started from that save
    /// Then the new career has no cooldown from the previous career.
    #[test]
    fn a_new_career_does_not_inherit_the_job_offer_cooldown() {
        let dir = tempfile::tempdir().unwrap();
        let mut manager = SaveManager::init(&dir.path().join("saves")).unwrap();
        let mut game = sample_game();
        game.days_since_last_job_offer = Some(17);
        let id = manager.create_save(&game, "Cooldown").unwrap();
        let fresh = manager.new_game_from_save(&id).unwrap();
        assert_eq!(fresh.days_since_last_job_offer, None);
    }

    #[test]
    fn test_save_and_load_roundtrips_vacant_team_days() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");

        let mut sm = SaveManager::init(&saves_dir).unwrap();
        let mut game = sample_game_with_league();
        game.vacant_team_days.insert("team-002".to_string(), 4);
        game.vacant_team_days.insert("team-003".to_string(), 2);

        let save_id = sm.create_save(&game, "Vacancy Tracker").unwrap();
        let loaded = sm.load_game(&save_id).unwrap();

        assert_eq!(loaded.vacant_team_days.get("team-002"), Some(&4));
        assert_eq!(loaded.vacant_team_days.get("team-003"), Some(&2));
    }

    #[test]
    fn test_save_and_load_stats_state_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");

        let mut sm = SaveManager::init(&saves_dir).unwrap();
        let game = sample_game_with_league();
        let stats = sample_stats_state();

        let save_id = sm
            .create_save_with_stats(&game, &stats, "Stats Career")
            .unwrap();

        let loaded_stats = sm.load_stats_state(&save_id).unwrap();

        assert_eq!(loaded_stats.player_matches().len(), 1);
        assert_eq!(loaded_stats.team_matches().len(), 1);
        assert_eq!(
            loaded_stats.player_matches().next().unwrap().player_id,
            "p-001"
        );
        assert_eq!(loaded_stats.player_matches().next().unwrap().shots, 4);
        assert_eq!(
            loaded_stats.team_matches().next().unwrap().team_id,
            "team-001"
        );
        assert_eq!(
            loaded_stats.team_matches().next().unwrap().shots_on_target,
            6
        );
    }

    /// Given a saved career, when another write reaches the manager after shutdown begins,
    /// then the last completed game and match history are still on disk.
    #[test]
    fn shutdown_keeps_the_last_completed_save() {
        let dir = tempfile::tempdir().unwrap();
        let mut saves = SaveManager::init(dir.path()).unwrap();
        let mut game = sample_game_with_league();
        game.manager.reputation = 777;
        let id = saves
            .create_save_with_stats(&game, &sample_stats_state(), "Career")
            .unwrap();

        saves.stop_accepting_saves();
        game.manager.reputation = 123;
        let empty = StatsState::default();
        assert_eq!(
            saves.save_game_with_stats(&game, &empty, &id).unwrap_err(),
            SAVE_MANAGER_UNAVAILABLE_ERROR
        );
        assert_eq!(
            saves.save_game(&game, &id).unwrap_err(),
            SAVE_MANAGER_UNAVAILABLE_ERROR
        );
        assert_eq!(
            saves.save_stats_state(&empty, &id).unwrap_err(),
            SAVE_MANAGER_UNAVAILABLE_ERROR
        );

        let mut reader = SaveManager::init(dir.path()).unwrap();
        let (saved, stats) = reader.load_career(&id).unwrap();
        assert_eq!(saved.manager.reputation, 777);
        assert_eq!(stats.player_matches().len(), 1);
    }

    /// Given an existing career, when shutdown begins, then a load that could rewrite
    /// the career cannot start either.
    #[test]
    fn shutdown_refuses_to_open_a_career_for_repair() {
        let dir = tempfile::tempdir().unwrap();
        let mut saves = SaveManager::init(dir.path()).unwrap();
        let id = saves.create_save(&sample_game(), "Career").unwrap();
        saves.stop_accepting_saves();

        assert_eq!(
            saves.load_game(&id).unwrap_err(),
            SAVE_MANAGER_UNAVAILABLE_ERROR
        );
    }

    /// Given a manager shutting down, when a listing could rebuild the index,
    /// then no new index work starts.
    #[test]
    fn shutdown_refuses_to_refresh_the_save_index() {
        let dir = tempfile::tempdir().unwrap();
        let mut saves = SaveManager::init(dir.path()).unwrap();
        saves.stop_accepting_saves();

        assert_eq!(
            saves.reread_index().unwrap_err(),
            SAVE_MANAGER_UNAVAILABLE_ERROR
        );
        assert_eq!(
            saves.load_saves().unwrap_err(),
            SAVE_MANAGER_UNAVAILABLE_ERROR
        );
    }

    /// Given a manager shutting down, when a new career tries to save,
    /// then no database is created.
    #[test]
    fn shutdown_refuses_to_create_a_new_save() {
        let dir = tempfile::tempdir().unwrap();
        let mut saves = SaveManager::init(dir.path()).unwrap();
        let game = sample_game();
        saves.stop_accepting_saves();

        assert_eq!(
            saves
                .create_save_with_stats(&game, &StatsState::default(), "Career")
                .unwrap_err(),
            SAVE_MANAGER_UNAVAILABLE_ERROR
        );
        assert_eq!(
            saves.create_save(&game, "Career").unwrap_err(),
            SAVE_MANAGER_UNAVAILABLE_ERROR
        );
        assert_eq!(db_file_count(dir.path()), 0);
    }

    #[test]
    fn test_save_game_with_stats_updates_existing_and_roundtrips_stats() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");

        let mut sm = SaveManager::init(&saves_dir).unwrap();
        let mut game = sample_game_with_league();
        let save_id = sm.create_save(&game, "Combined Save Career").unwrap();
        let old_checksum = sm.list_saves()[0].checksum.clone();

        game.clock.advance_days(3);
        game.manager.reputation = 777;

        let stats = sample_stats_state();
        sm.save_game_with_stats(&game, &stats, &save_id).unwrap();

        let saves = sm.list_saves();
        assert_eq!(saves.len(), 1);
        assert_ne!(saves[0].checksum, old_checksum);

        let loaded = sm.load_game(&save_id).unwrap();
        assert_eq!(loaded.manager.reputation, 777);

        let loaded_stats = sm.load_stats_state(&save_id).unwrap();
        assert_eq!(loaded_stats.player_matches().len(), 1);
        assert_eq!(loaded_stats.team_matches().len(), 1);
        assert_eq!(
            loaded_stats.player_matches().next().unwrap().player_id,
            "p-001"
        );
        assert_eq!(
            loaded_stats.team_matches().next().unwrap().team_id,
            "team-001"
        );
    }

    /// Given a career whose file is mostly free space
    /// When its statistics are read, it is saved, and its statistics are saved
    /// Then none of them shrinks the file: on a disk with no room to shrink it, each would try and
    ///      fail again. Loading the career does.
    #[test]
    fn only_loading_a_career_shrinks_its_file() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        let mut sm = SaveManager::init(&saves_dir).unwrap();
        let (game, stats) = (sample_game_with_league(), sample_stats_state());
        let save_id = sm.create_save_with_stats(&game, &stats, "Career").unwrap();
        let db_path = saves_dir.join(format!("{save_id}.db"));
        rusqlite::Connection::open(&db_path)
            .unwrap()
            .execute_batch(
                "CREATE TABLE ballast (bytes BLOB);
                 INSERT INTO ballast VALUES (zeroblob(16000000));
                 DROP TABLE ballast;",
            )
            .unwrap();
        let size = || std::fs::metadata(&db_path).unwrap().len();
        assert!(size() > 16_000_000);

        sm.load_stats_state(&save_id).unwrap();
        sm.save_game_with_stats(&game, &stats, &save_id).unwrap();
        sm.save_game(&game, &save_id).unwrap();
        sm.save_stats_state(&stats, &save_id).unwrap();
        assert!(size() > 16_000_000);

        sm.load_game(&save_id).unwrap();
        assert!(size() < 4_000_000);
    }

    #[test]
    fn test_load_stats_state_without_saved_history_returns_empty_state() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");

        let mut sm = SaveManager::init(&saves_dir).unwrap();
        let game = sample_game();
        let save_id = sm.create_save(&game, "Legacy Style Career").unwrap();

        let loaded_stats = sm.load_stats_state(&save_id).unwrap();

        assert!(loaded_stats.player_matches().next().is_none());
        assert!(loaded_stats.team_matches().next().is_none());
    }

    #[test]
    fn test_create_save_canonicalizes_mirrored_starting_xi_order_on_write() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");

        let mut sm = SaveManager::init(&saves_dir).unwrap();
        let game = sample_game_with_side_specific_starting_xi(true);

        let save_id = sm.create_save(&game, "Mirrored XI Career").unwrap();
        let db_path = saves_dir.join(format!("{}.db", save_id));
        let db = GameDatabase::open(&db_path).unwrap();
        let starting_xi_json: String = db
            .conn()
            .query_row(
                "SELECT starting_xi_ids FROM teams WHERE id = ?1",
                params!["team-001"],
                |row| row.get(0),
            )
            .unwrap();
        let starting_xi_ids: Vec<String> = serde_json::from_str(&starting_xi_json).unwrap();

        assert_eq!(
            starting_xi_ids,
            vec![
                "gk", "lb", "cb1", "cb2", "rb", "lm", "cm1", "cm2", "rm", "st1", "st2"
            ]
            .into_iter()
            .map(str::to_string)
            .collect::<Vec<_>>()
        );
    }

    /// Given an old save's club whose formation does not parse ("5-3-3": eleven outfielders), so the
    ///      game lays it out as 4-4-2, with its full-backs and wide midfielders on the wrong sides
    /// When its starting XI is put back in order
    /// Then both pairs are swapped back: the lines are read from the layout the slots come from
    ///      (they were read from the formation text, so the line of four backs was taken as five and
    ///      no pair was checked)
    #[test]
    fn an_unparseable_formation_is_put_in_order_by_the_lines_it_is_laid_out_in() {
        let mut game = sample_game_with_side_specific_starting_xi(true);
        game.teams[0].formation = "5-3-3".to_string();

        let changed = canonicalize_game_starting_xi_ids(&mut game);

        assert!(changed);
        assert_eq!(
            game.teams[0].starting_xi_ids,
            vec![
                "gk", "lb", "cb1", "cb2", "rb", "lm", "cm1", "cm2", "rm", "st1", "st2"
            ]
            .into_iter()
            .map(str::to_string)
            .collect::<Vec<_>>()
        );
    }

    #[test]
    fn test_load_game_repairs_existing_mirrored_starting_xi_order() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");

        let mut sm = SaveManager::init(&saves_dir).unwrap();
        let game = sample_game_with_side_specific_starting_xi(false);
        let save_id = sm.create_save(&game, "Repair XI Career").unwrap();
        let db_path = saves_dir.join(format!("{}.db", save_id));

        {
            let db = GameDatabase::open(&db_path).unwrap();
            let mirrored_xi_json = serde_json::to_string(&vec![
                "gk", "rb", "cb1", "cb2", "lb", "rm", "cm1", "cm2", "lm", "st1", "st2",
            ])
            .unwrap();
            db.conn()
                .execute(
                    "UPDATE teams SET starting_xi_ids = ?1 WHERE id = ?2",
                    params![mirrored_xi_json, "team-001"],
                )
                .unwrap();
        }

        let loaded = sm.load_game(&save_id).unwrap();
        let team = loaded
            .teams
            .iter()
            .find(|team| team.id == "team-001")
            .unwrap();

        assert_eq!(
            team.starting_xi_ids,
            vec![
                "gk", "lb", "cb1", "cb2", "rb", "lm", "cm1", "cm2", "rm", "st1", "st2"
            ]
            .into_iter()
            .map(str::to_string)
            .collect::<Vec<_>>()
        );

        let db = GameDatabase::open(&db_path).unwrap();
        let starting_xi_json: String = db
            .conn()
            .query_row(
                "SELECT starting_xi_ids FROM teams WHERE id = ?1",
                params!["team-001"],
                |row| row.get(0),
            )
            .unwrap();
        let starting_xi_ids: Vec<String> = serde_json::from_str(&starting_xi_json).unwrap();

        assert_eq!(starting_xi_ids, team.starting_xi_ids);
    }

    /// The user's club and "team-002", each with the fifteen seniors a sound club has.
    fn two_sound_clubs() -> Game {
        let mut game = sample_opening_save_without_youth_academy();
        game.teams.push(Team::new(
            "team-002".to_string(),
            "Keeperless Town".to_string(),
            "KPT".to_string(),
            "GB".to_string(),
            "Leeds".to_string(),
            "Town Ground".to_string(),
            10_000,
        ));
        // Both clubs sound: 2/5/5/3, fifteen seniors.
        for team_id in ["team-001", "team-002"] {
            for ((group, _), count) in ofm_core::squad_floor::MIN_PLAYERS_PER_GROUP
                .into_iter()
                .zip([2, 5, 5, 3])
            {
                for index in 0..count {
                    let mut player = make_opening_repair_player(
                        &format!("{team_id}-{group:?}-{index}"),
                        group.clone(),
                        "1998-01-01",
                    );
                    player.team_id = Some(team_id.to_string());
                    player.stage_contract_end(Some("2030-06-30".to_string()));
                    game.players.push(player);
                }
            }
        }
        // Seeded and normalised up front: AI managers seeded during a load are
        // re-normalised by the identity upgrade on every later load, which
        // would rewrite the file for a reason of its own and hide whether the
        // floor repair asked for the write.
        ofm_core::ai_hiring::seed_ai_managers(&mut game);
        ofm_core::football_identity::upgrade_game_football_identities(&mut game);
        game
    }

    /// Releases both keepers of "team-002".
    fn release_the_keepers(game: &mut Game) {
        for player in game.players.iter_mut() {
            if player.id.starts_with("team-002-Goalkeeper") {
                // Released: his contract ends, which is a movement, not an edit.
                player
                    .record_movement(domain::player::PlayerMovementEntry::new(
                        "2026-07-01",
                        domain::player::PlayerMovementKind::Released,
                    ))
                    .unwrap();
                player.team_id = None;
            }
        }
    }

    /// Given a save whose every other repair has already been written back,
    /// and an AI club that has since lost both its keepers to free agency,
    /// when the save is loaded, then the club signs two keepers back and the
    /// signings are in the `.db` — read from the file, because a reload would
    /// simply repair the world again. The first load settles every other
    /// load-time repair, so nothing but the squad floor can be what rewrote the
    /// file the second time.
    #[test]
    fn test_load_game_brings_a_short_ai_club_up_to_the_squad_floor_and_saves_it() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        let mut sm = SaveManager::init(&saves_dir).unwrap();

        let game = two_sound_clubs();
        let save_id = sm.create_save(&game, "Floor Career").unwrap();
        let mut settled = sm.load_game(&save_id).unwrap();

        release_the_keepers(&mut settled);
        sm.save_game(&settled, &save_id).unwrap();
        let db_path = saves_dir.join(format!("{}.db", save_id));
        let db = GameDatabase::open(&db_path).unwrap();
        let before = GamePersistenceReader::read_game(&db).unwrap();
        assert!(
            !ofm_core::squad_floor::squad_shortfall(&before, "team-002").is_empty(),
            "the fixture must reach the file short of keepers"
        );
        drop(db);

        sm.load_game(&save_id).unwrap();

        let db = GameDatabase::open(&db_path).unwrap();
        let persisted = GamePersistenceReader::read_game(&db).unwrap();
        assert!(
            ofm_core::squad_floor::squad_shortfall(&persisted, "team-002").is_empty(),
            "the repaired squad was not written back"
        );
    }

    #[test]
    fn test_load_game_backfills_opening_youth_academy_for_legacy_save() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");

        let mut sm = SaveManager::init(&saves_dir).unwrap();
        let game = sample_opening_save_without_youth_academy();
        let save_id = sm
            .create_save(&game, "Legacy Youth Academy Career")
            .unwrap();
        let db_path = saves_dir.join(format!("{}.db", save_id));

        let loaded = sm.load_game(&save_id).unwrap();
        let youth_players: Vec<_> = loaded
            .players
            .iter()
            .filter(|player| player.squad_role == SquadRole::Youth)
            .collect();

        assert_eq!(youth_players.len(), 3);
        assert!(
            youth_players
                .iter()
                .all(|player| player.position != Position::Goalkeeper)
        );

        let db = GameDatabase::open(&db_path).unwrap();
        let persisted = GamePersistenceReader::read_game(&db).unwrap();
        assert_eq!(
            persisted
                .players
                .iter()
                .filter(|player| player.squad_role == SquadRole::Youth)
                .count(),
            3
        );
    }

    #[test]
    fn test_load_game_does_not_backfill_opening_youth_academy_after_opening_window() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");

        let mut sm = SaveManager::init(&saves_dir).unwrap();
        let mut game = sample_opening_save_without_youth_academy();
        game.clock.advance_days(31);

        let save_id = sm
            .create_save(&game, "Late Legacy Youth Academy Career")
            .unwrap();
        let loaded = sm.load_game(&save_id).unwrap();

        assert_eq!(
            loaded
                .players
                .iter()
                .filter(|player| player.squad_role == SquadRole::Youth)
                .count(),
            0
        );
    }

    #[test]
    fn test_delete_save() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");

        let mut sm = SaveManager::init(&saves_dir).unwrap();
        let game = sample_game();

        let save_id = sm.create_save(&game, "To Delete").unwrap();
        assert_eq!(sm.list_saves().len(), 1);

        let deleted = sm.delete_save(&save_id).unwrap();
        assert!(deleted);
        assert!(sm.list_saves().is_empty());

        // File should be gone
        let db_path = saves_dir.join(format!("{}.db", save_id));
        assert!(!db_path.exists());
    }

    fn sqlite_files(file: &Path) -> [PathBuf; 3] {
        ["-journal", "-wal", "-shm"].map(|suffix| {
            let path = crate::save_copy::sidecar(file, suffix);
            fs::write(&path, b"rollback data").unwrap();
            path
        })
    }

    /// Given a save with SQLite files beside it, when deletion succeeds,
    /// then neither rollback nor write-ahead data can affect a future copy.
    #[test]
    fn deleting_a_save_removes_its_sqlite_files() {
        let dir = tempfile::tempdir().unwrap();
        let mut saves = SaveManager::init(dir.path()).unwrap();
        let id = saves.create_save(&sample_game(), "Cup").unwrap();
        let file = saves.save_db_path(&id).unwrap();
        let siblings = sqlite_files(&file);

        assert!(saves.delete_save(&id).unwrap());

        assert!(!file.exists());
        assert!(siblings.iter().all(|path| !path.exists()));
    }

    /// Given a stale entry with no database, when the stale entry is cleared,
    /// then the file sharing its journal name is left alone.
    #[test]
    fn forgetting_a_missing_save_does_not_delete_an_unidentified_journal() {
        let dir = tempfile::tempdir().unwrap();
        let mut saves = SaveManager::init(dir.path()).unwrap();
        let id = saves.create_save(&sample_game(), "Cup").unwrap();
        let file = saves.save_db_path(&id).unwrap();
        fs::remove_file(&file).unwrap();
        let journal = crate::save_copy::sidecar(&file, "-journal");
        fs::write(&journal, b"unknown").unwrap();

        assert!(saves.delete_save(&id).unwrap());

        assert_eq!(fs::read(journal).unwrap(), b"unknown");
        assert!(
            SaveManager::init(dir.path())
                .unwrap()
                .list_saves()
                .is_empty()
        );
    }

    /// Given a blocked save, when removing the database fails,
    /// then the rollback files stay intact.
    #[test]
    fn a_failed_delete_keeps_the_sqlite_files() {
        let dir = tempfile::tempdir().unwrap();
        let mut saves = SaveManager::init(dir.path()).unwrap();
        let id = saves.create_save(&sample_game(), "Cup").unwrap();
        let file = saves.save_db_path(&id).unwrap();
        fs::remove_file(&file).unwrap();
        fs::create_dir(&file).unwrap();
        let siblings = sqlite_files(&file);

        assert_eq!(saves.delete_save(&id).unwrap_err(), SAVE_DELETE_ERROR);

        for path in siblings {
            assert_eq!(fs::read(path).unwrap(), b"rollback data");
        }
    }

    /// Given a database just removed, when another window saves it again
    /// before cleanup, then its copies, SQLite files and new entry all stay.
    #[test]
    fn a_career_saved_again_before_cleanup_keeps_its_copies_and_sqlite_files() {
        let dir = tempfile::tempdir().unwrap();
        let mut playing = SaveManager::init(dir.path()).unwrap();
        let mut game = sample_game();
        let id = playing.create_save(&game, "Cup").unwrap();
        let file = playing.save_db_path(&id).unwrap();
        crate::before_upgrade::plant_copy(&file, "v26.1", "2025-02-01T00:00:00Z");
        let copy = dir
            .path()
            .join("before-upgrade/v26.1")
            .join(format!("{id}.db"));
        let kept = fs::read(&copy).unwrap();
        let mut deleting = SaveManager::init(dir.path()).unwrap();
        let entry = deleting.list_saves()[0].clone();
        fs::remove_file(&file).unwrap();
        game.manager.first_name = "Bea".into();
        game.manager.refresh_display_name();
        playing.save_game(&game, &id).unwrap();
        let siblings = sqlite_files(&file);

        deleting.finish_deletion(&entry, Some(&file)).unwrap();

        assert_eq!(fs::read(copy).unwrap(), kept);
        for path in siblings {
            assert_eq!(fs::read(path).unwrap(), b"rollback data");
        }
        let reader = SaveManager::init(dir.path()).unwrap();
        assert_eq!(reader.save_db_path(&id), Some(file));
        assert!(reader.list_saves()[0].manager_name.contains("Bea"));
    }

    #[test]
    fn test_delete_nonexistent_save() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");

        let mut sm = SaveManager::init(&saves_dir).unwrap();
        let deleted = sm.delete_save("nonexistent").unwrap();
        assert!(!deleted);
    }

    #[test]
    fn test_load_nonexistent_save_uses_backend_key() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");

        let mut sm = SaveManager::init(&saves_dir).unwrap();
        let result = sm.load_game("nonexistent");
        assert_eq!(
            result.unwrap_err(),
            "be.error.saveNotFound?saveId=nonexistent"
        );
    }

    #[test]
    fn test_save_to_nonexistent_save_uses_backend_key() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");

        let mut sm = SaveManager::init(&saves_dir).unwrap();
        let game = sample_game();
        let result = sm.save_game(&game, "nonexistent");
        assert_eq!(
            result.unwrap_err(),
            "be.error.saveNotFound?saveId=nonexistent"
        );
    }

    #[test]
    fn test_load_stats_for_nonexistent_save_uses_backend_key() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");

        let mut sm = SaveManager::init(&saves_dir).unwrap();
        let result = sm.load_stats_state("nonexistent");

        assert_eq!(
            result.unwrap_err(),
            "be.error.saveNotFound?saveId=nonexistent"
        );
    }

    #[test]
    fn test_multiple_saves() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");

        let mut sm = SaveManager::init(&saves_dir).unwrap();
        let game = sample_game();

        let id1 = sm.create_save(&game, "Career 1").unwrap();
        let id2 = sm.create_save(&game, "Career 2").unwrap();
        let id3 = sm.create_save(&game, "Career 3").unwrap();

        assert_eq!(sm.list_saves().len(), 3);
        assert_ne!(id1, id2);
        assert_ne!(id2, id3);

        // Delete one
        sm.delete_save(&id2).unwrap();
        assert_eq!(sm.list_saves().len(), 2);

        // Others still loadable
        sm.load_game(&id1).unwrap();
        sm.load_game(&id3).unwrap();
    }

    #[test]
    fn test_index_persists_across_reinit() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");

        // Create a save
        {
            let mut sm = SaveManager::init(&saves_dir).unwrap();
            let game = sample_game();
            sm.create_save(&game, "Persistent Career").unwrap();
        }

        // Re-init — should find the save in the index
        let sm = SaveManager::init(&saves_dir).unwrap();
        assert_eq!(sm.list_saves().len(), 1);
        assert_eq!(sm.list_saves()[0].name, "Persistent Career");
    }

    #[test]
    fn test_game_with_objectives_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");

        let mut sm = SaveManager::init(&saves_dir).unwrap();
        let mut game = sample_game();
        game.board_objectives.push(BoardObjective {
            id: "obj-001".to_string(),
            description: "Finish top 4".to_string(),
            target: 4,
            objective_type: ObjectiveType::LeaguePosition,
            met: false,
        });

        let save_id = sm.create_save(&game, "With Objectives").unwrap();
        let loaded = sm.load_game(&save_id).unwrap();

        assert_eq!(loaded.board_objectives.len(), 1);
        assert_eq!(loaded.board_objectives[0].description, "Finish top 4");
    }

    #[test]
    fn test_game_with_scouting_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");

        let mut sm = SaveManager::init(&saves_dir).unwrap();
        let mut game = sample_game();
        game.scouting_assignments.push(ScoutingAssignment {
            id: "sa-001".to_string(),
            scout_id: "staff-001".to_string(),
            player_id: "p-001".to_string(),
            days_remaining: 7,
        });
        game.youth_scouting_assignments
            .push(YouthScoutingAssignment {
                id: "ysa-001".to_string(),
                scout_id: "staff-001".to_string(),
                region: ofm_core::game::YouthScoutingRegion::Domestic,
                objective: ofm_core::game::YouthScoutingObjective::Balanced,
                target_position: Some(domain::player::Position::Defender),
                days_remaining: 5,
            });

        let save_id = sm.create_save(&game, "With Scouting").unwrap();
        let loaded = sm.load_game(&save_id).unwrap();

        assert_eq!(loaded.scouting_assignments.len(), 1);
        assert_eq!(loaded.scouting_assignments[0].days_remaining, 7);
        assert_eq!(loaded.youth_scouting_assignments.len(), 1);
        assert_eq!(
            loaded.youth_scouting_assignments[0].target_position,
            Some(domain::player::Position::Defender)
        );
        assert_eq!(loaded.youth_scouting_assignments[0].days_remaining, 5);
    }

    /// Given a game with a scouted player, his scout Ann Scout's opinion of his potential 63-71
    /// When it is saved and loaded from the .db
    /// Then the date, the full attribute snapshot, the range and the scout's name come back
    #[test]
    fn scouted_players_survive_save_and_load() {
        let dir = tempfile::tempdir().unwrap();
        let mut sm = SaveManager::init(&dir.path().join("saves")).unwrap();
        let mut game = sample_game();
        let mut attributes = game.players[0].attributes.clone();
        attributes.pace = 91;
        attributes.composure = 33;
        game.scouted_players.push(ofm_core::game::ScoutedPlayer {
            player_id: game.players[0].id.clone(),
            scouted_on: "2026-08-10".to_string(),
            attributes,
            potential: Some(ofm_core::game::PotentialRange { low: 63, high: 71 }),
            scout_name: Some("Ann Scout".to_string()),
        });

        let save_id = sm.create_save(&game, "Scouted").unwrap();
        let loaded = sm.load_game(&save_id).unwrap();

        assert_eq!(loaded.scouted_players.len(), 1);
        assert_eq!(loaded.scouted_players[0].scouted_on, "2026-08-10");
        assert_eq!(loaded.scouted_players[0].attributes.pace, 91);
        assert_eq!(loaded.scouted_players[0].attributes.composure, 33);
        assert_eq!(
            loaded.scouted_players[0].potential,
            Some(ofm_core::game::PotentialRange { low: 63, high: 71 })
        );
        assert_eq!(
            loaded.scouted_players[0].scout_name.as_deref(),
            Some("Ann Scout")
        );
    }

    /// Given a game with a report written before reports carried an opinion of potential
    /// When it is saved and loaded from the .db
    /// Then it comes back with no opinion and no scout named, not an empty or zero range
    #[test]
    fn a_report_without_an_opinion_survives_save_and_load_without_one() {
        let dir = tempfile::tempdir().unwrap();
        let mut sm = SaveManager::init(&dir.path().join("saves")).unwrap();
        let mut game = sample_game();
        game.scouted_players.push(ofm_core::game::ScoutedPlayer {
            player_id: game.players[0].id.clone(),
            scouted_on: "2026-08-10".to_string(),
            attributes: game.players[0].attributes.clone(),
            potential: None,
            scout_name: None,
        });

        let save_id = sm.create_save(&game, "Scouted").unwrap();
        let loaded = sm.load_game(&save_id).unwrap();

        assert_eq!(loaded.scouted_players[0].potential, None);
        assert_eq!(loaded.scouted_players[0].scout_name, None);
    }

    /// Given a save with scouted players
    /// When a new career starts from it
    /// Then the new career has scouted nobody
    #[test]
    fn a_new_career_from_a_save_starts_with_nobody_scouted() {
        let dir = tempfile::tempdir().unwrap();
        let mut sm = SaveManager::init(&dir.path().join("saves")).unwrap();
        let mut game = sample_game();
        game.scouted_players.push(ofm_core::game::ScoutedPlayer {
            player_id: game.players[0].id.clone(),
            scouted_on: "2026-08-10".to_string(),
            attributes: game.players[0].attributes.clone(),
            potential: Some(ofm_core::game::PotentialRange { low: 63, high: 71 }),
            scout_name: Some("Ann Scout".to_string()),
        });
        let save_id = sm.create_save(&game, "Scouted").unwrap();

        let fresh = sm.new_game_from_save(&save_id).unwrap();

        assert!(fresh.scouted_players.is_empty());
    }

    #[test]
    fn test_new_game_from_save_strips_session_data() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");

        let mut sm = SaveManager::init(&saves_dir).unwrap();
        let mut game = sample_game();

        // Add session-specific data
        game.clock.advance_days(30);
        game.board_objectives.push(BoardObjective {
            id: "obj-1".to_string(),
            description: "Win".to_string(),
            target: 10,
            objective_type: ObjectiveType::Wins,
            met: false,
        });
        game.scouting_assignments.push(ScoutingAssignment {
            id: "sa-1".to_string(),
            scout_id: "staff-001".to_string(),
            player_id: "p-001".to_string(),
            days_remaining: 5,
        });
        game.youth_scouting_assignments
            .push(YouthScoutingAssignment {
                id: "ysa-1".to_string(),
                scout_id: "staff-001".to_string(),
                region: ofm_core::game::YouthScoutingRegion::Domestic,
                objective: ofm_core::game::YouthScoutingObjective::Balanced,
                target_position: Some(domain::player::Position::Forward),
                days_remaining: 6,
            });
        game.manager.reputation = 999;
        game.emitted_events.insert("board_objectives_1".to_string());

        let save_id = sm.create_save(&game, "Source Save").unwrap();

        // Create new game from this save
        let new_game = sm.new_game_from_save(&save_id).unwrap();

        // Session data should be stripped
        assert!(new_game.messages.is_empty());
        assert!(new_game.news.is_empty());
        assert!(new_game.scouting_assignments.is_empty());
        assert!(new_game.youth_scouting_assignments.is_empty());
        assert!(new_game.board_objectives.is_empty());
        // The sent-ledger is session state too: carried over, the new career would
        // never receive its own board objectives briefing.
        assert!(new_game.emitted_events.is_empty());
        assert!(new_game.league.is_none());

        // Clock should be reset
        assert_eq!(new_game.clock.current_date, new_game.clock.start_date);

        // World data should be preserved
        assert_eq!(new_game.teams.len(), 1);
        assert_eq!(new_game.teams[0].name, "London FC");
        assert_eq!(new_game.players.len(), 1);
        assert_eq!(new_game.staff.len(), 1);

        // Manager should be reset
        assert_eq!(new_game.manager.satisfaction, 100);
        assert_eq!(new_game.manager.fan_approval, 50);

        // Player stats should be reset
        assert!(!new_game.players[0].transfer_listed);
        assert!(!new_game.players[0].loan_listed);
    }

    /// Given a save whose player is in the middle of a stint (a closed stint and an arrival
    ///      baseline), and has season stats
    /// When a new game is begun from it
    /// Then his stats and his stints are both cleared: a stale baseline against fresh stats would
    ///      give the new career the wrong rows.
    #[test]
    fn test_new_game_from_save_clears_the_season_stints_with_the_stats() {
        let dir = tempfile::tempdir().unwrap();
        let mut sm = SaveManager::init(&dir.path().join("saves")).unwrap();
        let mut game = sample_game();
        let player = &mut game.players[0];
        player.stats.appearances = 12;
        player.stats.goals = 8;
        player
            .record_movement(domain::player::PlayerMovementEntry {
                from_team_id: Some("team-a".to_string()),
                from_team_name: Some("Alpha FC".to_string()),
                ..domain::player::PlayerMovementEntry::new(
                    "2026-01-12",
                    domain::player::PlayerMovementKind::PermanentTransfer,
                )
            })
            .unwrap();
        assert!(!player.season_stints.closed.is_empty());
        let player_id = player.id.clone();
        let save_id = sm.create_save(&game, "Source Save").unwrap();

        let new_game = sm.new_game_from_save(&save_id).unwrap();

        let fresh = new_game.players.iter().find(|p| p.id == player_id).unwrap();
        assert_eq!(fresh.stats.appearances, 0);
        assert_eq!(
            fresh.season_stints,
            domain::career_stints::SeasonStints::default()
        );
    }

    #[test]
    fn test_new_game_from_save_reseeds_ai_loan_market() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        let mut sm = SaveManager::init(&saves_dir).unwrap();
        let mut game = sample_game_with_ai_loan_candidates();
        for player in &mut game.players {
            player.loan_listed = false;
        }
        let save_id = sm.create_save(&game, "Reusable World").unwrap();

        let new_game = sm.new_game_from_save(&save_id).unwrap();

        assert_eq!(
            new_game
                .players
                .iter()
                .filter(|player| {
                    player.team_id.as_deref() == Some("team-002") && player.loan_listed
                })
                .count(),
            2
        );
    }

    #[test]
    fn test_new_game_from_nonexistent_save() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");

        let mut sm = SaveManager::init(&saves_dir).unwrap();
        let result = sm.new_game_from_save("nonexistent");
        assert!(result.is_err());
    }

    #[test]
    fn test_load_game_cleans_stale_league_rows() {
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");

        let mut sm = SaveManager::init(&saves_dir).unwrap();
        let game = sample_game_with_league();
        let save_id = sm.create_save(&game, "League Cleanup Career").unwrap();
        let db_path = saves_dir.join(format!("{}.db", save_id));

        {
            let db = GameDatabase::open(&db_path).unwrap();
            db.conn()
                .execute(
                    "INSERT INTO league (id, name, season) VALUES (?1, ?2, ?3)",
                    rusqlite::params!["league-stale", "Premier Division", 2026],
                )
                .unwrap();
            db.conn()
                .execute(
                    "INSERT INTO fixtures (id, league_id, matchday, date, home_team_id, away_team_id, status, result)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                    rusqlite::params![
                        "fix-stale",
                        "league-stale",
                        1,
                        "2026-08-15",
                        "team-001",
                        "team-002",
                        "Completed",
                        None::<String>,
                    ],
                )
                .unwrap();
        }

        let loaded = sm.load_game(&save_id).unwrap();
        let loaded_league = loaded.league.expect("league should load");

        assert_eq!(loaded_league.id, "league-current");
        assert_eq!(loaded_league.season, 2027);
        assert_eq!(loaded_league.fixtures.len(), 1);
        assert_eq!(loaded_league.fixtures[0].id, "fix-current");

        let db = GameDatabase::open(&db_path).unwrap();
        let league_count: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM league", [], |row| row.get(0))
            .unwrap();
        let fixture_count: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM fixtures", [], |row| row.get(0))
            .unwrap();

        assert_eq!(league_count, 1);
        assert_eq!(fixture_count, 1);
    }

    /// Given a manager whose old club's board asked for the title, and a weaker club whose board
    ///       has a contract ready for whoever takes over its last match
    /// When the manager moves there mid-season and the game is saved and loaded
    /// Then the loaded game keeps the new club's contract: points and wins over the match left,
    ///      and no place in the table the manager inherited
    #[test]
    fn board_objectives_follow_a_mid_season_move_through_save_and_load() {
        use domain::board::{MandateKind, SeasonMandate};
        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        let mut sm = SaveManager::init(&saves_dir).unwrap();

        let mut game = sample_game_with_league();
        let mut league = game.league.take().expect("the sample has a league");
        league.fixtures = vec![
            Fixture {
                id: "fix-played".to_string(),
                matchday: 1,
                date: "2026-08-15".to_string(),
                home_team_id: "team-001".to_string(),
                away_team_id: "team-002".to_string(),
                competition: FixtureCompetition::League,
                status: FixtureStatus::Completed,
                ..Default::default()
            },
            Fixture {
                id: "fix-left".to_string(),
                matchday: 2,
                date: "2026-12-20".to_string(),
                home_team_id: "team-002".to_string(),
                away_team_id: "team-001".to_string(),
                competition: FixtureCompetition::League,
                status: FixtureStatus::Scheduled,
                ..Default::default()
            },
        ];
        let edition = |club_id: &str, place: u32| SeasonMandate {
            club_id: club_id.to_string(),
            competition_id: league.id.clone(),
            season: league.season,
            kind: MandateKind::FullEdition,
            position_target: Some(place),
            points_floor: 4,
            games: 2,
            expected_wins: 1,
            ..SeasonMandate::default()
        };
        game.board.mandates = vec![edition("team-001", 1), edition("team-002", 2)];
        game.board.mandates.push(SeasonMandate {
            kind: MandateKind::Remaining,
            stint_id: Some(game.board.next_stint_id),
            position_target: None,
            points_floor: 2,
            games: 1,
            expected_wins: 1,
            ..edition("team-002", 2)
        });
        game.league = Some(league);

        ofm_core::board_objectives::generate_objectives(&mut game);
        let target = |game: &Game, objective_type: ObjectiveType| {
            game.board_objectives
                .iter()
                .find(|objective| objective.objective_type == objective_type)
                .map(|objective| objective.target)
        };
        assert_eq!(target(&game, ObjectiveType::LeaguePosition), Some(1));

        ofm_core::job_offers::switch_manager_team(&mut game, "team-002", "2026-12-01")
            .expect("a vacant club");

        assert_eq!(target(&game, ObjectiveType::LeaguePosition), None);
        assert_eq!(target(&game, ObjectiveType::LeaguePoints), Some(2));
        assert_eq!(target(&game, ObjectiveType::Wins), Some(1));

        let save_id = sm.create_save(&game, "Mid-season move").unwrap();
        let loaded = sm.load_game(&save_id).unwrap();

        assert_eq!(loaded.board_objectives.len(), 3);
        assert_eq!(target(&loaded, ObjectiveType::LeaguePosition), None);
        assert_eq!(target(&loaded, ObjectiveType::LeaguePoints), Some(2));
        assert_eq!(target(&loaded, ObjectiveType::Wins), Some(1));
    }

    #[test]
    fn load_game_backfills_opening_balances_from_the_legacy_ledger() {
        use domain::finance::CashKind;
        use domain::team::{FinancialTransaction, FinancialTransactionKind};

        let dir = tempfile::tempdir().unwrap();
        let saves_dir = dir.path().join("saves");
        let mut sm = SaveManager::init(&saves_dir).unwrap();

        let mut game = sample_game();
        game.teams[0].finance = 1_000_000;
        game.teams[0].financial_ledger.push(FinancialTransaction {
            date: "2026-01-01".to_string(),
            description: "prize".to_string(),
            amount: 5_000_000,
            kind: FinancialTransactionKind::PrizeMoney,
        });
        let save_id = sm.create_save(&game, "Opening Balance Career").unwrap();

        let loaded = sm.load_game(&save_id).unwrap();
        assert_eq!(loaded.cash_journal.cash_for(&loaded.teams[0].id), 1_000_000);
        assert!(loaded.cash_journal_dirty_ids.is_empty());
        let opening = loaded
            .cash_journal
            .iter()
            .find(|post| post.kind == CashKind::OpeningBalance)
            .expect("opening balance");
        assert_eq!(opening.amount, -4_000_000);

        let loaded_again = sm.load_game(&save_id).unwrap();
        assert_eq!(loaded_again.cash_journal.len(), loaded.cash_journal.len());
    }
    /// Given a finished edition in a saved career, when saved again after its competition
    /// restarts and reloaded, then the frozen record is still there, byte for byte.
    #[test]
    fn edition_archive_survives_save_load_and_competition_restart() {
        let dir = tempfile::tempdir().unwrap();
        let mut manager = SaveManager::init(&dir.path().join("saves")).unwrap();
        let mut game = sample_game_with_league();
        game.competitions = vec![game.league.clone().unwrap()];
        let competition = &game.competitions[0];
        game.edition_archive
            .push(domain::edition_archive::CompletedEdition {
                competition_id: competition.id.clone(),
                season: competition.season,
                completed_on: "2033-06-30".into(),
                champion_id: "champion-club".into(),
                participant_ids: competition.participant_ids.clone(),
                standings: competition.sorted_standings(),
                groups: Vec::new(),
                knockout_rounds: Vec::new(),
                fixtures: Vec::new(),
            });
        let id = manager.create_save(&game, "Archive").unwrap();

        game.competitions[0].season += 1;
        game.competitions[0].fixtures.clear();
        manager.save_game(&game, &id).unwrap();
        let loaded = manager.load_game(&id).unwrap();

        assert_eq!(
            serde_json::to_value(&loaded.edition_archive).unwrap(),
            serde_json::to_value(&game.edition_archive).unwrap()
        );
        assert_eq!(loaded.edition_archive.len(), 1);
    }

    fn load_after_intake(game: &Game, joined: &str, expected: SquadRole) -> (Game, String) {
        let dir = tempfile::tempdir().unwrap();
        let mut manager = SaveManager::init(dir.path()).unwrap();
        let keeper = game
            .players
            .iter()
            .find(|p| {
                p.team_id.as_deref() == Some("team-002")
                    && p.position.to_group_position() == Position::Goalkeeper
            })
            .unwrap();
        assert_eq!(keeper.squad_role, SquadRole::Youth);
        assert_eq!(keeper.joined_current_club_on(), Some(joined));
        let keeper_id = keeper.id.clone();
        let id = manager.create_save(game, "Intake").unwrap();

        let loaded = manager.load_game(&id).unwrap();

        let reader = rusqlite::Connection::open(manager.save_db_path(&id).unwrap()).unwrap();
        let role: String = reader
            .query_row(
                "SELECT squad_role FROM players WHERE id = ?1",
                [&keeper_id],
                |row| row.get(0),
            )
            .unwrap();
        let stored = match expected {
            SquadRole::Youth => "Youth",
            SquadRole::Senior => "Senior",
        };
        assert_eq!(role, stored);
        assert_eq!(keeper_role(&loaded, &keeper_id), expected);
        (loaded, keeper_id)
    }

    fn keeper_role(game: &Game, id: &str) -> SquadRole {
        game.players.iter().find(|p| p.id == id).unwrap().squad_role
    }

    fn anniversary_abroad() -> Game {
        let mut game = sample_game_with_league();
        game.world_year.known = true;
        game.world_year.decided_by = Some("BRA".into());
        game.clock.current_date = Day::from_ymd(2027, 7, 1).unwrap().midnight();
        game
    }

    /// Given a manager abroad whose anniversary intake follows the daily squad check,
    /// when the first save on the next morning is loaded, then its keeper stays in the academy.
    #[test]
    fn loading_the_morning_after_the_anniversary_keeps_the_recruit_in_the_academy() {
        let mut game = anniversary_abroad();
        ofm_core::turn::process_day(&mut game);
        assert_eq!(game.clock.today().to_iso(), "2027-07-02");
        assert_eq!(game.last_season_rollover_on.as_deref(), Some("2027-07-01"));
        assert_eq!(ofm_core::end_of_season::last_rollover_on(&game), None);

        let (mut loaded, keeper_id) = load_after_intake(&game, "2027-07-01", SquadRole::Youth);

        ofm_core::turn::process_day(&mut loaded);
        assert_eq!(keeper_role(&loaded, &keeper_id), SquadRole::Senior);
    }

    /// Given an anniversary intake followed by a full day with both senior keepers,
    /// when a later save opens without them, then repair can promote the intake keeper.
    #[test]
    fn a_later_shortage_on_load_can_promote_the_anniversary_keeper() {
        let mut game = anniversary_abroad();
        game.players.extend(full_squad("team-002"));
        ofm_core::turn::process_day(&mut game);
        ofm_core::turn::process_day(&mut game);
        assert_eq!(game.clock.today().to_iso(), "2027-07-03");
        game.players
            .retain(|p| !p.id.starts_with("team-002-Goalkeeper"));

        load_after_intake(&game, "2027-07-01", SquadRole::Senior);
    }

    /// Given a club with no keeper until today's intake, when the save is loaded,
    /// then the recruit stays in the academy on disk and can fill the gap tomorrow.
    #[test]
    fn loading_on_intake_day_leaves_the_new_keeper_in_the_academy() {
        let mut game = sample_game_with_league();
        game.clock.current_date = Day::from_ymd(2027, 5, 30).unwrap().midnight();
        let today = game.clock.today();
        ofm_core::end_of_season::run_the_worlds_year(
            &mut game,
            today,
            2027,
            ofm_core::end_of_season::RunAt::SeasonEnd,
        );

        let (mut loaded, keeper_id) = load_after_intake(&game, "2027-05-30", SquadRole::Youth);

        loaded.clock.advance_days(1);
        assert!(ofm_core::squad_floor::repair_squads_on_load(&mut loaded));
        assert_eq!(keeper_role(&loaded, &keeper_id), SquadRole::Senior);
    }

    fn archived_veteran(id: &str, full_name: &str) -> domain::retired_player::RetiredPlayer {
        let mut player = sample_game().players[0].clone();
        player.id = id.to_string();
        player.full_name = full_name.to_string();
        player.retired = true;
        player.team_id = None;
        domain::retired_player::RetiredPlayer::from_player(&player, "2035-06-30", 2035)
    }

    fn rows(connection: &rusqlite::Connection, sql: &str, id: &str) -> i64 {
        connection
            .query_row(sql, [id], |row| row.get(0))
            .expect("the query runs")
    }

    /// Given an archived retiree who is still a row in `players`, when the career is saved,
    /// then a second connection finds one `retired_players` row and no active `players` row.
    #[test]
    fn saving_moves_an_archived_player_out_of_the_active_table() {
        let dir = tempfile::tempdir().unwrap();
        let mut manager = SaveManager::init(&dir.path().join("saves")).unwrap();
        let mut game = sample_game();
        let mut retiree = game.players[0].clone();
        retiree.id = "p-retired".into();
        retiree.retired = true;
        retiree.team_id = None;
        game.retired_players
            .push(domain::retired_player::RetiredPlayer::from_player(
                &retiree,
                "2035-06-30",
                2035,
            ));
        game.players.push(retiree);
        let id = manager.create_save(&game, "Archive").unwrap();

        let reader = rusqlite::Connection::open(manager.save_db_path(&id).unwrap()).unwrap();
        assert_eq!(
            rows(
                &reader,
                "SELECT COUNT(*) FROM retired_players WHERE player_id = ?1",
                "p-retired"
            ),
            1
        );
        assert_eq!(
            rows(
                &reader,
                "SELECT COUNT(*) FROM players WHERE id = ?1",
                "p-retired"
            ),
            0
        );
        assert_eq!(
            rows(
                &reader,
                "SELECT COUNT(*) FROM players WHERE id = ?1",
                &game.players[0].id
            ),
            1,
            "an active player is not touched"
        );
    }

    /// Given a long career saved under another name, when nobody else retires,
    /// then the new file already holds everyone and the archive needs no write access.
    #[test]
    fn a_second_save_needs_no_writes_to_an_unchanged_archive() {
        use crate::repositories::retired_player_repo;
        let dir = tempfile::tempdir().unwrap();
        let mut manager = SaveManager::init(dir.path()).unwrap();
        let mut game = sample_game();
        let veteran = archived_veteran("old", "Ada Old");
        game.retired_players = (0..2_000)
            .map(|n| {
                let mut player = veteran.clone();
                player.id = format!("old-{n:04}");
                player
            })
            .collect();
        let original = manager.create_save(&game, "Original").unwrap();
        let loaded = manager.load_game(&original).unwrap();
        let copy = manager.create_save(&loaded, "Copy").unwrap();

        let reader = rusqlite::Connection::open(manager.save_db_path(&copy).unwrap()).unwrap();
        assert_eq!(
            retired_player_repo::load_retired_players(&reader).unwrap(),
            game.retired_players
        );
        // Even an ignored insert or a delete matching no rows requires write access.
        reader.pragma_update(None, "query_only", true).unwrap();
        retired_player_repo::archive_retired_players(&reader, &loaded.retired_players).unwrap();
    }

    /// Given an old roster still listing someone already archived,
    /// when load repairs it, then his roster row goes without another attempt to archive him.
    #[test]
    fn a_stale_roster_copy_is_removed_without_archiving_him_again() {
        let dir = tempfile::tempdir().unwrap();
        let mut manager = SaveManager::init(dir.path()).unwrap();
        let (game, player_id) = game_with_a_retiree_on_the_roster();
        let id = manager.create_save(&game, "Old career").unwrap();
        let path = manager.save_db_path(&id).unwrap();
        let original = archived_veteran(&player_id, "Original");
        let writer = rusqlite::Connection::open(&path).unwrap();
        writer
            .execute(
                "INSERT INTO retired_players (player_id, record_json) VALUES (?1, ?2)",
                params![player_id, serde_json::to_string(&original).unwrap()],
            )
            .unwrap();
        writer
            .execute_batch(
                "CREATE TRIGGER existing_record BEFORE INSERT ON retired_players
             BEGIN SELECT RAISE(ABORT, 'already archived'); END;",
            )
            .unwrap();
        drop(writer);

        manager.load_game(&id).unwrap();

        let reader = rusqlite::Connection::open(path).unwrap();
        assert_eq!(
            rows(
                &reader,
                "SELECT COUNT(*) FROM players WHERE id = ?1",
                &player_id
            ),
            0
        );
        assert_eq!(
            crate::repositories::retired_player_repo::load_retired_players(&reader).unwrap(),
            vec![original]
        );
    }

    /// Given a saved retiree and one new departure, when the career is saved again,
    /// then only the new record is attempted and the departing player's shirt is freed.
    #[test]
    fn only_the_new_retiree_is_sent_to_the_archive() {
        let dir = tempfile::tempdir().unwrap();
        let mut manager = SaveManager::init(dir.path()).unwrap();
        let mut game = sample_game();
        game.retired_players
            .push(archived_veteran("old", "Ada Old"));
        let id = manager.create_save(&game, "Archive").unwrap();
        let path = manager.save_db_path(&id).unwrap();
        rusqlite::Connection::open(&path)
            .unwrap()
            .execute_batch(
                "CREATE TABLE attempts (id TEXT);
             CREATE TRIGGER count_attempts BEFORE INSERT ON retired_players
             BEGIN INSERT INTO attempts VALUES (NEW.player_id); END;",
            )
            .unwrap();
        let leaving = game.players.remove(0);
        game.retired_players
            .insert(0, archived_veteran(&leaving.id, "Bo New"));

        manager.save_game(&game, &id).unwrap();

        let reader = rusqlite::Connection::open(path).unwrap();
        assert_eq!(
            rows(
                &reader,
                "SELECT COUNT(*) FROM attempts WHERE id = ?1",
                "old"
            ),
            0
        );
        assert_eq!(
            rows(
                &reader,
                "SELECT COUNT(*) FROM attempts WHERE id = ?1",
                &leaving.id
            ),
            1
        );
        assert_eq!(
            rows(
                &reader,
                "SELECT COUNT(*) FROM players WHERE id = ?1",
                &leaving.id
            ),
            0
        );
        assert_eq!(
            rows(
                &reader,
                "SELECT COUNT(*) FROM retired_players WHERE player_id = ?1",
                &leaving.id
            ),
            1
        );
    }

    /// Given a saved archive, when the career is loaded, then every field of every record survives.
    #[test]
    fn the_retired_archive_survives_save_and_load() {
        let dir = tempfile::tempdir().unwrap();
        let mut manager = SaveManager::init(&dir.path().join("saves")).unwrap();
        let mut game = sample_game();
        game.retired_players = vec![
            archived_veteran("p-old-1", "Ada Old"),
            archived_veteran("p-old-2", "Bo Older"),
        ];
        let id = manager.create_save(&game, "Archive").unwrap();

        let loaded = manager.load_game(&id).unwrap();

        assert_eq!(loaded.retired_players, game.retired_players);
    }

    /// Given an archived record, when a later save carries a different payload for the same id,
    /// then the save succeeds and the first record stays (immutability is by id, not payload).
    #[test]
    fn an_archived_record_is_never_rewritten() {
        let dir = tempfile::tempdir().unwrap();
        let mut manager = SaveManager::init(&dir.path().join("saves")).unwrap();
        let mut game = sample_game();
        game.retired_players = vec![archived_veteran("p-old", "Ada Old")];
        let id = manager.create_save(&game, "Archive").unwrap();

        game.retired_players = vec![archived_veteran("p-old", "Ada Renamed")];
        manager.save_game(&game, &id).unwrap();
        let loaded = manager.load_game(&id).unwrap();

        assert_eq!(loaded.retired_players.len(), 1);
        assert_eq!(loaded.retired_players[0].full_name, "Ada Old");
    }

    fn retired_veteran_manager(id: &str, first_name: &str) -> domain::manager::Manager {
        let mut manager = domain::manager::Manager::new(
            id.to_string(),
            first_name.to_string(),
            "Veteran".to_string(),
            "1950-01-01".to_string(),
            "England".to_string(),
        );
        manager.reputation = 640;
        manager.career_stats.trophies = 4;
        manager
            .career_history
            .push(domain::manager::ManagerCareerEntry::open(
                "club-1".to_string(),
                "Club One".to_string(),
                "2010-07-01".to_string(),
            ));
        manager
    }

    /// Opens the save's file through a connection of its own, as a later session would.
    fn fresh_reader(manager: &SaveManager, id: &str) -> rusqlite::Connection {
        rusqlite::Connection::open(manager.save_db_path(id).unwrap()).unwrap()
    }

    /// Given a club's stand-in, marked interim, and a permanent manager
    /// When the career is saved to its file and loaded by a new save manager
    /// Then the file holds the stand-in as interim and the other as not, and so does the load
    #[test]
    fn an_interim_manager_is_still_interim_after_save_and_load() {
        let dir = tempfile::tempdir().unwrap();
        let saves = dir.path().join("saves");
        let mut game = sample_game();
        let mut stand_in = domain::manager::Manager::new(
            "mgr-stand-in".to_string(),
            "Stand".to_string(),
            "In".to_string(),
            "1975-01-01".to_string(),
            "England".to_string(),
        );
        stand_in.interim = true;
        let mut permanent = stand_in.clone();
        permanent.id = "mgr-permanent".to_string();
        permanent.interim = false;
        game.managers.push(stand_in);
        game.managers.push(permanent);
        let id = SaveManager::init(&saves)
            .unwrap()
            .create_save(&game, "Interim")
            .unwrap();

        let mut later = SaveManager::init(&saves).unwrap();
        let reader = fresh_reader(&later, &id);
        let stored = |manager_id: &str| -> bool {
            reader
                .query_row(
                    "SELECT interim FROM managers WHERE id = ?1",
                    params![manager_id],
                    |row| row.get(0),
                )
                .unwrap()
        };
        assert!(stored("mgr-stand-in"));
        assert!(!stored("mgr-permanent"));
        let loaded = later.load_game(&id).unwrap();
        let interim = |manager_id: &str| {
            loaded
                .managers
                .iter()
                .find(|manager| manager.id == manager_id)
                .unwrap()
                .interim
        };
        assert!(interim("mgr-stand-in"));
        assert!(!interim("mgr-permanent"));
    }

    /// Given a staff member known by a short name
    /// When the career is saved to its file and loaded by a new save manager
    /// Then the file holds the short name, and the loaded staff member is displayed by it
    #[test]
    fn a_staff_members_short_name_survives_save_and_load() {
        let dir = tempfile::tempdir().unwrap();
        let saves = dir.path().join("saves");
        let mut game = sample_game();
        let mut coach = domain::staff::Staff::new(
            "staff-pep".to_string(),
            "Josep".to_string(),
            "Guardiola i Sala".to_string(),
            "1971-01-18".to_string(),
            StaffRole::Coach,
            StaffAttributes {
                coaching: 80,
                judging_ability: 70,
                judging_potential: 70,
                physiotherapy: 20,
            },
        );
        coach.set_known_as(Some("Pep Guardiola".to_string()));
        game.staff.push(coach);
        let id = SaveManager::init(&saves)
            .unwrap()
            .create_save(&game, "Known as")
            .unwrap();

        let mut later = SaveManager::init(&saves).unwrap();
        let stored: Option<String> = fresh_reader(&later, &id)
            .query_row(
                "SELECT known_as FROM staff WHERE id = ?1",
                params!["staff-pep"],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(stored.as_deref(), Some("Pep Guardiola"));
        let loaded = later.load_game(&id).unwrap();
        let coach = loaded.staff.iter().find(|s| s.id == "staff-pep").unwrap();
        assert_eq!(coach.display_name, "Pep Guardiola");
    }

    /// Given a player with 12 appearances of which 9 were rated
    /// When the career is saved to its file and loaded by a new save manager
    /// Then the file's stats hold 9 rated appearances, and so does the loaded player
    #[test]
    fn a_players_rated_appearances_survive_save_and_load() {
        let dir = tempfile::tempdir().unwrap();
        let saves = dir.path().join("saves");
        let mut game = sample_game();
        let player = game.players.first_mut().expect("the sample has a player");
        player.stats.appearances = 12;
        player.stats.rated_appearances = 9;
        let player_id = player.id.clone();
        let id = SaveManager::init(&saves)
            .unwrap()
            .create_save(&game, "Rated")
            .unwrap();

        let mut later = SaveManager::init(&saves).unwrap();
        let stats_json: String = fresh_reader(&later, &id)
            .query_row(
                "SELECT stats FROM players WHERE id = ?1",
                params![player_id],
                |row| row.get(0),
            )
            .unwrap();
        let stored: serde_json::Value = serde_json::from_str(&stats_json).unwrap();
        assert_eq!(stored["rated_appearances"], 9);
        let loaded = later.load_game(&id).unwrap();
        let player = loaded.players.iter().find(|p| p.id == player_id).unwrap();
        assert_eq!(player.stats.rated_appearances, 9);
        assert_eq!(player.stats.appearances, 12);
    }

    /// Given an archived manager who is still a row in `managers`, when the career is saved,
    /// then a second connection finds one `retired_managers` row and no active `managers` row.
    #[test]
    fn saving_moves_an_archived_manager_out_of_the_active_table() {
        let dir = tempfile::tempdir().unwrap();
        let mut manager = SaveManager::init(&dir.path().join("saves")).unwrap();
        let mut game = sample_game();
        let veteran = retired_veteran_manager("mgr-veteran", "Ada");
        let id = manager.create_save(&game, "Archive").unwrap();
        game.managers.push(veteran.clone());
        manager.save_game(&game, &id).unwrap();
        game.managers.retain(|m| m.id != veteran.id);
        game.retired_managers.push(veteran);
        manager.save_game(&game, &id).unwrap();

        let reader = rusqlite::Connection::open(manager.save_db_path(&id).unwrap()).unwrap();
        assert_eq!(
            rows(
                &reader,
                "SELECT COUNT(*) FROM retired_managers WHERE manager_id = ?1",
                "mgr-veteran"
            ),
            1
        );
        assert_eq!(
            rows(
                &reader,
                "SELECT COUNT(*) FROM managers WHERE id = ?1",
                "mgr-veteran"
            ),
            0
        );
        assert_eq!(
            rows(
                &reader,
                "SELECT COUNT(*) FROM managers WHERE id = ?1",
                &game.manager.id
            ),
            1,
            "the user's manager is not touched"
        );
    }

    /// Given an archive of managers, when the career is loaded, then every record survives whole
    /// and none of them is back in the active pool.
    #[test]
    fn the_retired_manager_archive_survives_save_and_load() {
        let dir = tempfile::tempdir().unwrap();
        let mut manager = SaveManager::init(&dir.path().join("saves")).unwrap();
        let mut game = sample_game();
        game.retired_managers = vec![
            retired_veteran_manager("veteran-a", "Ada"),
            retired_veteran_manager("veteran-b", "Bo"),
        ];
        let id = manager.create_save(&game, "Archive").unwrap();

        let loaded = manager.load_game(&id).unwrap();

        assert_eq!(
            serde_json::to_value(&loaded.retired_managers).unwrap(),
            serde_json::to_value(&game.retired_managers).unwrap()
        );
        assert!(
            loaded
                .managers
                .iter()
                .all(|m| !m.id.starts_with("veteran-"))
        );
    }

    /// Given an archived manager, when a later save carries a different payload for the same id,
    /// then the save succeeds and the first record stays.
    #[test]
    fn an_archived_manager_is_never_rewritten() {
        let dir = tempfile::tempdir().unwrap();
        let mut manager = SaveManager::init(&dir.path().join("saves")).unwrap();
        let mut game = sample_game();
        game.retired_managers = vec![retired_veteran_manager("mgr-old", "Ada")];
        let id = manager.create_save(&game, "Archive").unwrap();

        game.retired_managers = vec![retired_veteran_manager("mgr-old", "Renamed")];
        manager.save_game(&game, &id).unwrap();
        let loaded = manager.load_game(&id).unwrap();

        assert_eq!(loaded.retired_managers.len(), 1);
        assert_eq!(loaded.retired_managers[0].first_name, "Ada");
    }

    /// Given a career with saved tactics in a chosen order, one of them since deleted (#390)
    /// When it is saved and loaded
    /// Then the tactics come back in order, with the deleted one gone.
    #[test]
    fn custom_tactics_survive_save_and_load_in_order() {
        let dir = tempfile::tempdir().unwrap();
        let mut manager = SaveManager::init(&dir.path().join("saves")).unwrap();
        let mut game = sample_game();
        let tactic = |id: &str, name: &str| domain::custom_tactic::CustomTactic {
            id: id.to_string(),
            name: name.to_string(),
            description: "d".to_string(),
            formation: "4-4-2".to_string(),
            play_style: "Counter".to_string(),
            source_preset_name: Some("Counter".to_string()),
            contents: None,
        };
        game.custom_tactics = vec![
            tactic("a", "First"),
            tactic("b", "Second"),
            tactic("c", "Third"),
        ];
        let id = manager.create_save(&game, "Tactics").unwrap();

        game.custom_tactics.remove(1);
        manager.save_game(&game, &id).unwrap();
        let loaded = manager.load_game(&id).unwrap();

        assert_eq!(loaded.custom_tactics, game.custom_tactics);
        let names: Vec<&str> = loaded
            .custom_tactics
            .iter()
            .map(|t| t.name.as_str())
            .collect();
        assert_eq!(names, ["First", "Third"]);
    }

    /// Given a save whose career has saved tactics
    /// When a new career is started from it
    /// Then it has the same tactics library: the tactics are the manager's, not the session's.
    #[test]
    fn a_career_started_from_a_save_keeps_the_custom_tactics_library() {
        let dir = tempfile::tempdir().unwrap();
        let mut manager = SaveManager::init(&dir.path().join("saves")).unwrap();
        let mut game = sample_game();
        game.custom_tactics = vec![domain::custom_tactic::CustomTactic {
            id: "a".to_string(),
            name: "Mine".to_string(),
            description: String::new(),
            formation: "3-5-2".to_string(),
            play_style: "Counter".to_string(),
            source_preset_name: None,
            contents: None,
        }];
        let id = manager.create_save(&game, "Source").unwrap();

        let fresh = manager.new_game_from_save(&id).unwrap();

        assert_eq!(fresh.custom_tactics, game.custom_tactics);
    }

    /// Given a career with mail old enough to archive, read and unread
    /// When it is archived, saved and loaded
    /// Then the archive survives in its own table, nothing is left behind in `messages`, and the
    ///      live inbox keeps what stayed.
    #[test]
    fn archived_mail_survives_save_and_load() {
        let dir = tempfile::tempdir().unwrap();
        let mut manager = SaveManager::init(&dir.path().join("saves")).unwrap();
        let mut game = sample_game();
        let mail = |id: &str, date: &str, read: bool| {
            let mut m = domain::message::InboxMessage::new(
                id.to_string(),
                "S".to_string(),
                "B".to_string(),
                "Board".to_string(),
                date.to_string(),
            );
            m.read = read;
            m
        };
        let today = game.clock.today().to_iso();
        game.messages = vec![
            mail("old-read", "1990-01-01", true),
            mail("old-unread", "1990-01-02", false),
            mail("fresh", &today, true),
        ];
        ofm_core::inbox_archive::archive_old_mail(&mut game);
        let id = manager.create_save(&game, "Archive").unwrap();

        let loaded = manager.load_game(&id).unwrap();

        let ids = |messages: &[domain::message::InboxMessage]| {
            let mut ids: Vec<String> = messages.iter().map(|m| m.id.clone()).collect();
            ids.sort();
            ids
        };
        assert_eq!(ids(&loaded.archived_messages), ["old-read"]);
        // Loading may add its own mail (the squad-floor warnings), so look for ours by id.
        let live = ids(&loaded.messages);
        assert!(live.contains(&"fresh".to_string()) && live.contains(&"old-unread".to_string()));
        assert!(!live.contains(&"old-read".to_string()));

        let conn =
            rusqlite::Connection::open(dir.path().join("saves").join(format!("{id}.db"))).unwrap();
        let archived_rows: i64 = conn
            .query_row("SELECT COUNT(*) FROM archived_messages", [], |r| r.get(0))
            .unwrap();
        let live_copy: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM messages WHERE id = 'old-read'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!((archived_rows, live_copy), (1, 0));
    }

    /// Given a save whose career has archived mail
    /// When a new career is started from it, and saved
    /// Then the new career has no archived mail, in memory and in its own database, and the source
    ///      save still has its own.
    #[test]
    fn a_career_started_from_a_save_starts_with_an_empty_archive() {
        let dir = tempfile::tempdir().unwrap();
        let mut manager = SaveManager::init(&dir.path().join("saves")).unwrap();
        let mut game = sample_game();
        game.archived_messages
            .push(domain::message::InboxMessage::new(
                "old-1".to_string(),
                "S".to_string(),
                "B".to_string(),
                "Board".to_string(),
                "1990-01-01".to_string(),
            ));
        let source = manager.create_save(&game, "Source").unwrap();

        let fresh = manager.new_game_from_save(&source).unwrap();
        let new_save = manager.create_save(&fresh, "New").unwrap();

        assert!(fresh.archived_messages.is_empty());
        let archived_in = |id: &str| -> i64 {
            rusqlite::Connection::open(dir.path().join("saves").join(format!("{id}.db")))
                .unwrap()
                .query_row("SELECT COUNT(*) FROM archived_messages", [], |r| r.get(0))
                .unwrap()
        };
        assert_eq!(archived_in(&new_save), 0);
        assert_eq!(archived_in(&source), 1);
    }

    /// Given a retiree archived in a transaction that is then abandoned, when the database is
    /// read, then the person is still active and no archive row exists: neither half committed.
    #[test]
    fn an_archive_write_that_is_abandoned_commits_neither_half() {
        let dir = tempfile::tempdir().unwrap();
        let mut manager = SaveManager::init(&dir.path().join("saves")).unwrap();
        let mut game = sample_game();
        let id = manager.create_save(&game, "Archive").unwrap();
        let active_id = game.players[0].id.clone();
        game.retired_players = vec![archived_veteran(&active_id, "Ada Old")];

        let database =
            crate::game_database::GameDatabase::open(&manager.save_db_path(&id).unwrap()).unwrap();
        {
            let transaction = database.conn().unchecked_transaction().unwrap();
            crate::repositories::retired_player_repo::archive_retired_players(
                &transaction,
                &game.retired_players,
            )
            .unwrap();
            // Dropped without commit: the transaction rolls back.
        }

        let reader = rusqlite::Connection::open(manager.save_db_path(&id).unwrap()).unwrap();
        assert_eq!(
            rows(
                &reader,
                "SELECT COUNT(*) FROM retired_players WHERE player_id = ?1",
                &active_id
            ),
            0
        );
        assert_eq!(
            rows(
                &reader,
                "SELECT COUNT(*) FROM players WHERE id = ?1",
                &active_id
            ),
            1
        );
    }

    fn game_with_a_retiree_on_the_roster() -> (Game, String) {
        let mut game = sample_game();
        let mut retiree = game.players[0].clone();
        retiree.id = "p-legacy-retiree".into();
        retiree.full_name = "Ada Old".into();
        retiree.retired = true;
        retiree.team_id = None;
        let id = retiree.id.clone();
        game.players.push(retiree);
        (game, id)
    }

    fn stamp_format(manager: &SaveManager, save_id: &str, version: u32) {
        let connection =
            rusqlite::Connection::open(manager.save_db_path(save_id).unwrap()).unwrap();
        connection
            .execute("UPDATE game_meta SET save_format_version = ?1", [version])
            .unwrap();
    }

    /// `sample_game`'s player, stored at `value` in a save of `format`, as the save's file holds him
    /// after the save is loaded.
    fn player_on_disk_after_a_load(value: u64, format: u32) -> domain::player::Player {
        let dir = tempfile::tempdir().unwrap();
        let mut manager = SaveManager::init(&dir.path().join("saves")).unwrap();
        let mut game = sample_game();
        game.players[0].ovr = 70;
        game.players[0].market_value = value;
        let id = manager.create_save(&game, "Career").unwrap();
        stamp_format(&manager, &id, format);

        manager.load_game(&id).unwrap();

        let db = GameDatabase::open(&manager.save_db_path(&id).unwrap()).unwrap();
        crate::repositories::player_repo::load_all_players(db.conn())
            .unwrap()
            .into_iter()
            .find(|player| player.id == "p-001")
            .unwrap()
    }

    /// What `sample_game`'s player, 26 in it, is worth at the rating he has.
    fn worth_at_26(player: &domain::player::Player) -> u64 {
        ofm_core::contracts::player_worth(u32::from(player.ovr), 26)
    }

    /// Given a format-11 save whose player is still valued at the 1,000,000 he was generated with
    /// When it is loaded
    /// Then the save's own file holds what he is worth now
    #[test]
    fn a_save_from_before_values_followed_the_player_has_them_updated_on_load() {
        let player = player_on_disk_after_a_load(1_000_000, 11);

        assert_eq!(player.market_value, worth_at_26(&player));
    }

    /// Given a save of this format whose player is valued at 1,000,000, not yet what he is worth
    /// When it is loaded
    /// Then he keeps it until the next update day: loading a save is not one
    #[test]
    fn loading_a_current_save_updates_no_value() {
        let player = player_on_disk_after_a_load(1_000_000, meta_repo::CURRENT_SAVE_FORMAT_VERSION);

        assert_eq!(player.market_value, 1_000_000);
    }

    /// Given a format-11 save whose player is valued at 9,000,000, which the formula cannot give
    /// When it is loaded
    /// Then that is kept as his author's price, measured from what he is worth now
    #[test]
    fn an_old_saves_authored_price_is_kept_on_load() {
        let player = player_on_disk_after_a_load(9_000_000, 11);

        assert_eq!(player.market_value, 9_000_000);
        assert_eq!(
            player.authored_value,
            Some(domain::player::AuthoredValue {
                value: 9_000_000,
                worth_at_start: worth_at_26(&player),
            })
        );
    }

    /// Given a format-11 save whose player is valued at 7,500,000, just above the 7,350,750 that is
    ///       the most the formula gives
    /// When it is loaded
    /// Then that is kept as his author's price
    #[test]
    fn an_old_saves_price_just_above_the_formulas_highest_is_kept_on_load() {
        let player = player_on_disk_after_a_load(7_500_000, 11);

        assert_eq!(player.market_value, 7_500_000);
        assert_eq!(
            player.authored_value.map(|authored| authored.value),
            Some(7_500_000)
        );
    }

    /// Given a format-11 save whose player has no value
    /// When it is loaded
    /// Then he is valued at what he is worth, not kept at nothing as if an author had said so
    #[test]
    fn an_old_saves_player_with_no_value_gets_one_on_load() {
        let player = player_on_disk_after_a_load(0, 11);

        assert_eq!(player.market_value, worth_at_26(&player));
    }

    /// Given a save written before the archive (format 8) whose roster still holds a retiree,
    /// when it is loaded, then he is in the archive and off the roster, once.
    #[test]
    fn a_save_from_before_the_archive_partitions_its_retirees_on_load() {
        let dir = tempfile::tempdir().unwrap();
        let mut manager = SaveManager::init(&dir.path().join("saves")).unwrap();
        let (game, retiree_id) = game_with_a_retiree_on_the_roster();
        let id = manager.create_save(&game, "Old career").unwrap();
        stamp_format(&manager, &id, 8);

        let loaded = manager.load_game(&id).unwrap();

        assert!(loaded.players.iter().all(|player| player.id != retiree_id));
        assert_eq!(loaded.retired_players.len(), 1);
        assert_eq!(loaded.retired_players[0].id, retiree_id);
    }

    /// A game whose three clubs have grounds that follow nothing (none a multiple of a hundred,
    /// so none can be a size the rule gives), the user's club among them.
    fn game_with_grounds_unrelated_to_reputation() -> Game {
        let mut game = sample_game();
        // Not the default 0, so the expected resize and the loaded one agree only if the seed that
        // was saved is the seed the upgrade read.
        game.seed = 0x5EED_0678;
        for (n, reputation) in [(0, 400), (1, 150), (2, 950)] {
            if n > 0 {
                game.teams.push(Team::new(
                    format!("team-10{n}"),
                    format!("Club {n}"),
                    format!("C{n}"),
                    "GB".to_string(),
                    "Leeds".to_string(),
                    "Ground".to_string(),
                    0,
                ));
            }
            game.teams[n].reputation = reputation;
            game.teams[n].stadium_capacity = 12_345 + n as u32;
        }
        game
    }

    fn stored_capacity(manager: &SaveManager, save_id: &str, team_id: &str) -> u32 {
        rusqlite::Connection::open(manager.save_db_path(save_id).unwrap())
            .unwrap()
            .query_row(
                "SELECT stadium_capacity FROM teams WHERE id = ?1",
                [team_id],
                |row| row.get(0),
            )
            .unwrap()
    }

    /// Given a save whose only league is the legacy one (no competitions), saved and loaded through
    ///       the real save manager, which loads that league with no country
    /// When a listed club's finance snapshot is taken
    /// Then its recurring income counts the standing income of a top flight, and an unlisted
    ///      club's counts the lowest rate: the loader's league is the game's one table
    #[test]
    fn a_loaded_legacy_leagues_clubs_are_paid_as_the_top_flight() {
        let dir = tempfile::tempdir().unwrap();
        let mut manager = SaveManager::init(&dir.path().join("saves")).unwrap();
        let mut game = sample_game_with_league();
        game.teams[0].reputation = 600;
        game.teams[1].reputation = 600;
        game.teams.push(Team::new(
            "team-003".to_string(),
            "Outsiders FC".to_string(),
            "OUT".to_string(),
            "GB".to_string(),
            "Leeds".to_string(),
            "Ground".to_string(),
            20_000,
        ));
        game.teams[2].reputation = 600;
        let id = manager.create_save(&game, "Legacy league").unwrap();

        let mut loaded = manager.load_game(&id).unwrap();

        assert_eq!(loaded.competitions.len(), 1);
        assert_eq!(
            loaded.competitions[0].country_id, None,
            "as the loader builds it"
        );
        loaded.competitions[0].fixtures.clear();
        let recurring = |game: &Game, club: &str| {
            ofm_core::finances::team_finance_snapshot(game, club)
                .unwrap()
                .weekly_recurring_income
        };
        assert_eq!(
            recurring(&loaded, "team-001"),
            ofm_core::finances::commercial::weekly_commercial(600, Some(1)).total()
        );
        assert_eq!(
            recurring(&loaded, "team-003"),
            ofm_core::finances::commercial::weekly_commercial(600, None).total()
        );
    }

    /// Given a save made before grounds followed reputation (format 9), the user's club among
    ///       its clubs,
    /// When it is loaded,
    /// Then every club's ground is the rule's for its reputation and the save's seed, the
    ///      user's club included, and the resize is in the file for a reader that opens it next
    #[test]
    fn a_save_from_before_the_rule_has_every_ground_resized_on_load() {
        let dir = tempfile::tempdir().unwrap();
        let mut manager = SaveManager::init(&dir.path().join("saves")).unwrap();
        let game = game_with_grounds_unrelated_to_reputation();
        let id = manager.create_save(&game, "Old grounds").unwrap();
        stamp_format(&manager, &id, 9);
        let mut expected = game.clone();
        assert!(ofm_core::stadium_capacity::resize_every_club(
            expected.seed,
            &mut expected.teams
        ));

        let loaded = manager.load_game(&id).unwrap();

        assert_eq!(loaded.teams.len(), 3);
        for club in &loaded.teams {
            let wanted = expected.teams.iter().find(|t| t.id == club.id).unwrap();
            assert_eq!(
                club.stadium_capacity, wanted.stadium_capacity,
                "{}",
                club.id
            );
            assert_eq!(
                stored_capacity(&manager, &id, &club.id),
                wanted.stadium_capacity,
                "{} is in the file",
                club.id
            );
        }
        let users_club = loaded
            .teams
            .iter()
            .find(|club| Some(club.id.as_str()) == loaded.manager.team_id.as_deref())
            .expect("the user's club");
        assert_ne!(users_club.stadium_capacity, 12_345, "the user's club too");
    }

    /// Given a save that has had the rule applied once,
    /// When a ground is changed and the game is saved, and it is loaded again,
    /// Then the second load leaves it alone: the resize ran once, at the format upgrade
    #[test]
    fn the_resize_runs_once_not_on_every_open() {
        let dir = tempfile::tempdir().unwrap();
        let mut manager = SaveManager::init(&dir.path().join("saves")).unwrap();
        let id = manager
            .create_save(&game_with_grounds_unrelated_to_reputation(), "Old grounds")
            .unwrap();
        stamp_format(&manager, &id, 9);
        let mut once = manager.load_game(&id).unwrap();
        once.teams
            .iter_mut()
            .find(|t| t.id == "team-101")
            .unwrap()
            .stadium_capacity = 33_333;
        manager.save_game(&once, &id).unwrap();

        let twice = manager.load_game(&id).unwrap();

        let club = twice.teams.iter().find(|t| t.id == "team-101").unwrap();
        assert_eq!(club.stadium_capacity, 33_333);
    }

    /// Given a save made under the rule (the current format) whose grounds are not the rule's,
    /// When it is loaded,
    /// Then they are untouched: only a save from before the rule is resized
    #[test]
    fn a_save_made_under_the_rule_keeps_the_grounds_it_has() {
        let dir = tempfile::tempdir().unwrap();
        let mut manager = SaveManager::init(&dir.path().join("saves")).unwrap();
        let game = game_with_grounds_unrelated_to_reputation();
        let id = manager.create_save(&game, "New grounds").unwrap();

        let loaded = manager.load_game(&id).unwrap();

        for club in &loaded.teams {
            let before = game.teams.iter().find(|t| t.id == club.id).unwrap();
            assert_eq!(
                club.stadium_capacity, before.stadium_capacity,
                "{}",
                club.id
            );
        }
    }

    /// Given a career that has been loaded once (so every other backfill has already been written
    ///       back) and then saved with a retiree on its roster,
    /// When it is only loaded again (nothing saves it afterwards),
    /// Then a second connection already finds him archived and off the active roster: the archive
    ///      move is what makes the load write itself back.
    #[test]
    fn loading_a_save_with_a_retiree_on_its_roster_writes_the_move_back() {
        let dir = tempfile::tempdir().unwrap();
        let mut manager = SaveManager::init(&dir.path().join("saves")).unwrap();
        let id = manager.create_save(&sample_game(), "Career").unwrap();
        let mut settled = manager.load_game(&id).unwrap();
        let mut retiree = settled.players[0].clone();
        retiree.id = "p-late-retiree".into();
        retiree.retired = true;
        retiree.team_id = None;
        settled.players.push(retiree);
        manager.save_game(&settled, &id).unwrap();

        manager.load_game(&id).unwrap();

        let reader = rusqlite::Connection::open(manager.save_db_path(&id).unwrap()).unwrap();
        assert_eq!(
            rows(
                &reader,
                "SELECT COUNT(*) FROM retired_players WHERE player_id = ?1",
                "p-late-retiree"
            ),
            1
        );
        assert_eq!(
            rows(
                &reader,
                "SELECT COUNT(*) FROM players WHERE id = ?1",
                "p-late-retiree"
            ),
            0
        );
    }

    /// Given that old save loaded and saved again, when the `.db` is read through a second
    /// connection, then the retiree has an archive row and no active row, and a further load
    /// finds him in the archive once.
    #[test]
    fn the_next_save_moves_the_legacy_retiree_in_the_database() {
        let dir = tempfile::tempdir().unwrap();
        let mut manager = SaveManager::init(&dir.path().join("saves")).unwrap();
        let (game, retiree_id) = game_with_a_retiree_on_the_roster();
        let id = manager.create_save(&game, "Old career").unwrap();
        stamp_format(&manager, &id, 8);
        let loaded = manager.load_game(&id).unwrap();

        manager.save_game(&loaded, &id).unwrap();

        let reader = rusqlite::Connection::open(manager.save_db_path(&id).unwrap()).unwrap();
        assert_eq!(
            rows(
                &reader,
                "SELECT COUNT(*) FROM retired_players WHERE player_id = ?1",
                &retiree_id
            ),
            1
        );
        assert_eq!(
            rows(
                &reader,
                "SELECT COUNT(*) FROM players WHERE id = ?1",
                &retiree_id
            ),
            0
        );
        let reloaded = manager.load_game(&id).unwrap();
        assert_eq!(reloaded.retired_players.len(), 1);
    }

    /// Given a save at the current format whose roster somehow still holds a retiree, when it is
    /// loaded, then he is archived too: the roster never plays a retiree, whatever the version.
    #[test]
    fn a_retiree_on_the_roster_of_a_current_save_is_archived_on_load() {
        let dir = tempfile::tempdir().unwrap();
        let mut manager = SaveManager::init(&dir.path().join("saves")).unwrap();
        let (game, retiree_id) = game_with_a_retiree_on_the_roster();
        let id = manager.create_save(&game, "New career").unwrap();

        let loaded = manager.load_game(&id).unwrap();

        assert!(loaded.players.iter().all(|player| player.id != retiree_id));
        assert_eq!(loaded.retired_players.len(), 1);
    }

    fn world_cup_game() -> Game {
        let mut game = sample_game_with_league();
        let kickoff = Day::from_ymd(2030, 6, 10).unwrap().midnight();
        ofm_core::world_cup::schedule_world_cup(
            &mut game,
            kickoff,
            &ofm_core::world_cup::FORMAT_48,
        );
        game
    }

    fn world_cup_calendars(game: &Game) -> Vec<(String, serde_json::Value)> {
        let mut calendars: Vec<_> = game
            .competitions
            .iter()
            .filter(|c| ofm_core::world_cup::is_world_cup_competition(c))
            .map(|c| (c.id.clone(), serde_json::to_value(&c.calendar).unwrap()))
            .collect();
        calendars.sort_by(|a, b| a.0.cmp(&b.0));
        calendars
    }

    /// Given a career with a freshly created World Cup, when it is saved and loaded, then
    /// each World Cup competition's calendar after the load equals its calendar before the save.
    #[test]
    fn live_and_reloaded_world_cup_calendars_agree() {
        let dir = tempfile::tempdir().unwrap();
        let mut manager = SaveManager::init(&dir.path().join("saves")).unwrap();
        let game = world_cup_game();
        let before = world_cup_calendars(&game);
        assert!(!before.is_empty() && before.iter().all(|(_, calendar)| !calendar.is_null()));
        let id = manager.create_save(&game, "World Cup").unwrap();
        assert_eq!(
            world_cup_calendars(&manager.load_game(&id).unwrap()),
            before
        );
    }

    /// Given a save written before World Cup calendars were set live, when it is loaded,
    /// then the backfill gives its World Cup competitions the calendar a new one gets.
    #[test]
    fn older_world_cup_save_is_backfilled_to_the_live_calendar() {
        let dir = tempfile::tempdir().unwrap();
        let mut manager = SaveManager::init(&dir.path().join("saves")).unwrap();
        let game = world_cup_game();
        let live = world_cup_calendars(&game);
        let mut older = game.clone();
        older
            .competitions
            .iter_mut()
            .filter(|c| ofm_core::world_cup::is_world_cup_competition(c))
            .for_each(|c| c.calendar = None);
        let id = manager.create_save(&older, "Older").unwrap();
        assert_eq!(world_cup_calendars(&manager.load_game(&id).unwrap()), live);
    }

    /// Given a saved career whose stored fixtures were corrupted on disk, when it is loaded, then the
    /// load is refused and the career never comes back with an empty fixture list.
    #[test]
    fn a_save_with_corrupt_fixtures_refuses_to_load() {
        let dir = tempfile::tempdir().unwrap();
        let mut manager = SaveManager::init(&dir.path().join("saves")).unwrap();
        let mut game = sample_game_with_league();
        game.competitions = vec![game.league.clone().unwrap()];
        let id = manager.create_save(&game, "Corrupt").unwrap();
        assert!(
            !manager.load_game(&id).unwrap().competitions[0]
                .fixtures
                .is_empty()
        );

        let db =
            GameDatabase::open_save(&dir.path().join("saves").join(format!("{id}.db"))).unwrap();
        db.conn()
            .execute("UPDATE competitions SET fixtures_json = '[{\"postponement\":{\"reason\":\"CupTie\"}}]'", [])
            .unwrap();
        drop(db);
        assert!(manager.load_game(&id).is_err());
    }

    /// Given a postponed fixture with non-default fields, when the career is saved and loaded, then
    /// the original date and reason come back on the path the UI reads (the legacy mirror), on the
    /// competitions, and in the `.db`'s stored fixtures.
    #[test]
    fn a_rescheduled_fixture_survives_save_and_load_on_every_path() {
        use domain::league::{Postponement, RescheduleReason};
        let dir = tempfile::tempdir().unwrap();
        let mut manager = SaveManager::init(&dir.path().join("saves")).unwrap();
        let mut game = sample_game_with_league();
        game.competitions = vec![game.league.clone().unwrap()];
        let moved = Postponement {
            original_date: "2026-08-01".into(),
            reason: RescheduleReason::CupTie,
        };
        game.competitions[0].fixtures[0].postponement = Some(moved.clone());
        let fixture_id = game.competitions[0].fixtures[0].id.clone();
        let id = manager.create_save(&game, "Postponed").unwrap();

        let loaded = manager.load_game(&id).unwrap();
        let find = |fixtures: &[domain::league::Fixture]| {
            fixtures
                .iter()
                .find(|f| f.id == fixture_id)
                .and_then(|f| f.postponement.clone())
        };
        assert_eq!(
            find(&loaded.league.as_ref().unwrap().fixtures),
            Some(moved.clone())
        );
        assert_eq!(find(&loaded.competitions[0].fixtures), Some(moved.clone()));

        let db =
            GameDatabase::open_save(&dir.path().join("saves").join(format!("{id}.db"))).unwrap();
        let stored: String = db
            .conn()
            .query_row(
                "SELECT fixtures_json FROM competitions LIMIT 1",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert!(
            stored.contains("\"original_date\":\"2026-08-01\"") && stored.contains("CupTie"),
            "{stored}"
        );
    }

    #[test]
    fn migrated_calendar_is_resaved_by_its_own_flag() {
        let dir = tempfile::tempdir().unwrap();
        let saves = dir.path().join("saves");
        let mut manager = SaveManager::init(&saves).unwrap();
        let game = sample_game_with_league();
        let id = manager.create_save(&game, "Calendar").unwrap();
        manager.load_game(&id).unwrap();
        let path = saves.join(format!("{id}.db"));
        {
            let db = GameDatabase::open_save(&path).unwrap();
            db.conn()
                .execute("UPDATE competitions SET calendar_json = NULL", [])
                .unwrap();
        }
        let loaded = manager.load_game(&id).unwrap();
        assert!(!loaded.competitions.is_empty());
        let db = GameDatabase::open_save(&path).unwrap();
        let stored: String = db
            .conn()
            .query_row("SELECT calendar_json FROM competitions LIMIT 1", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert!(!stored.is_empty());
        // Observe real writes: comparing identical JSON would miss an unnecessary resave.
        db.conn().execute_batch("CREATE TABLE calendar_write_probe (writes INTEGER NOT NULL); INSERT INTO calendar_write_probe VALUES (0); CREATE TRIGGER calendar_insert_probe AFTER INSERT ON competitions BEGIN UPDATE calendar_write_probe SET writes = writes + 1; END;").unwrap();
        drop(db);
        manager.load_game(&id).unwrap();
        let db = GameDatabase::open_save(&path).unwrap();
        let writes: i64 = db
            .conn()
            .query_row("SELECT writes FROM calendar_write_probe", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(
            writes, 0,
            "settled second load must not resave calendar metadata"
        );
        let next: String = db
            .conn()
            .query_row("SELECT calendar_json FROM competitions LIMIT 1", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(stored, next);
    }
}
