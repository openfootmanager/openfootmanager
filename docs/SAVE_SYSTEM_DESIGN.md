# Save System Redesign — Architecture Document

## Overview

Replace the current single `saves.db` (JSON blob per save) with a proper relational
database per save session. Each save is its own SQLite file with a well-defined schema
managed through migrations.

## Current State (to be replaced)

- `db` crate: `DbManager` opens a single `saves.db`, stores entire `Game` struct as a
  JSON TEXT column.
- All game state is serialized/deserialized as one monolithic blob.
- No schema validation, no checksums, no migration support.

## Target Architecture

### 1. One Database Per Save

```
~/.local/share/com.sturdyrobot.openfootmanager/
├── saves/
│   ├── save_index.json     # Manifest of all saves
│   ├── save_index.lock     # Shared by this build's index writers
│   ├── <uuid1>.db          # Save session 1
│   ├── <uuid2>.db          # Save session 2
│   ├── ...
│   └── before-upgrade/     # Careers as they were before an upgrade, see below
│       └── v26.1/
│           └── <uuid1>.db
├── settings.json            # App settings (unchanged)
├── databases/               # User-imported world databases (unchanged)
├── packages/                # Installed archives named <id>.ofm
├── package-assets/          # Artwork extracted by package ID
└── saves.db.migrated        # Renamed legacy file (if existed)
```

#### A career is copied before it is upgraded (#1704)

Opening a career an older version saved upgrades its file in place, and that version then refuses
it. So `db::before_upgrade::keep` copies the file first. `GameDatabase::open` and `open_save`, the
only ways to open a career for writing, call it whenever the career needs an upgrade: a schema
version below `MIGRATION_COUNT`, or a save format below `CURRENT_SAVE_FORMAT_VERSION`. A new
migration or save format is covered without any code of its own. Listing and index rebuilds upgrade
only throwaway copies and call nothing.

- **What is copied.** One committed state, taken as a copy from the stable build is
  (`save_copy::consistent_copy`). A slow disk has all the time it needs: the copy stops only while
  the career stays locked, or keeps being written. A career whose last write was cut short is copied
  with its journal and rolled back on the copy, before anything opens the career itself.
- **What is checked.** The copy is written under a temporary name, synced, compared with the career
  page for page and only then given its name. A rolled-back copy has nothing to be compared with and
  goes through SQLite's `quick_check`. What a copy cut short left is removed at the next attempt, by
  its whole name: any other file in the folder is the player's.
- **Another window.** The upgrade's transaction reads `PRAGMA data_version`, and undoes itself when
  another connection has written the career since before the copy. A career that another window
  upgraded before it was copied is not kept at all. The player is told the career is in use. A lock
  held from the copy to the upgrade would not do: on Unix, closing any handle to a file drops every
  lock the process has on it.
- **When no copy can be made** the career is neither upgraded nor changed, and the player is told
  why. For a full disk that includes the room needed: twice the career's size. The copy
  and the upgrade have been measured to take up to 1.9 times it together.
- **When the career opens but does not load on its way to this format** the player is told so, and
  that a copy was kept (`notLoadedAfterUpgrade`). Its tables can be upgraded by then, or nothing
  written yet. A disk that fills up late does this: the career loads once there is room.
- **Where.** `before-upgrade/v<schema>.<save format>/<career>.db`. A second copy from the same
  format, of a career put back and played on, goes in `v<schema>.<save format>-2`: no copy replaces
  another. Links there are never followed, and a `before-upgrade` that is one is refused. Listing,
  index rebuilds and the copy between stable and nightly read only the files directly in `saves/`,
  in released versions too.
- **How many.** Two per career (`COPIES_KEPT`): the oldest, and the one just made. Only those between
  the two are dropped, and only once the upgrade has succeeded, which for an older save format is when
  the career has been written back: until then the upgrade can still fail, and another window can have
  upgraded the career from later play, whose copy would be one of them. So a failed upgrade can leave
  one copy more, until the next that succeeds. One that comes after the one just made is never dropped,
  since another window can have made it. So a copy from a newer format stays as a third, until an
  upgrade from that format or a later one. A career already copied, by its id and last-played time,
  is not copied again if that copy still holds the same, so an upgrade cut short and tried again adds
  nothing.
- **Deleting the career** deletes its copies once the career's own file is gone. The confirmation
  says so first, with their size (`get_bytes_kept_from_before_upgrades`), and waits for it before it
  lets the player confirm. A career deleted in 0.2.0 leaves its copy behind.
  After removing the database, the game checks that it is still absent before removing each
  SQLite file beside it (`-journal`, `-wal`, `-shm`). A career saved again before the index
  update finishes keeps its copies. Another window of the same build could still save that
  career between the last check and the removal of a file.
- **Copying into an empty slot** moves any regular SQLite files left beside a missing
  database to names ending in `.leftover` before publishing the copy. This preserves the
  bytes and keeps SQLite from replaying old pages. If a name is taken, the game adds a
  unique ID. A link, folder or failed move stops the copy. Only names ending in `.db`
  count as saves for listing, rebuilding the index, counting unread files and planning copies.

**Clear All Saves** (#1721) reads the current index and tries each listed career once. It keeps
the career open in this window and its copies. It leaves unread files for Load Game to try again
and reports how many remain. A failed delete leaves that career and its copies in place and the
player sees its name. If only the index update fails, the file and its copies are gone and the
player can clear again to remove the stale entry from Load Game. Another window can still
bring a career back with a full save. A career saved again after deletion is left out of the
failure list. Settings reads both versions' offers again after each clear. A busy import lock
stops a clear. On a disk without file locks, clearing logs a warning and continues.

**To go back to the version that made a career:**

1. Close the game.
2. Open the saves folder (`saves` in the folder the table below gives for the system).
3. In `before-upgrade`, open the folder of the version to go back to. `v26.1` is 0.2.0. If there is a `v26.1-2` or higher as well, the highest number has the latest play.
4. Copy the career's file from there into `saves`, replacing the one with the same name. What was
   played since the upgrade is in the file being replaced: move that file elsewhere first to have
   both. If a file with the same name and `-journal` at the end is beside it, move it with it: it
   belongs to the replaced file and would damage the copy.
5. Open the older version and load the career.

#### Stable and nightly keep separate folders (#583)

The folder is Tauri's `app_data_dir()`: the OS data directory joined with the build's identifier.
The stable build is `com.sturdyrobot.openfootmanager` (`src-tauri/tauri.conf.json`). The nightly
build is `com.sturdyrobot.openfootmanager.nightly`, from the overlay
`src-tauri/tauri.nightly.conf.json` that only the nightly workflow passes to `tauri build --config`.

| OS | Stable | Nightly |
|---|---|---|
| Linux | `~/.local/share/com.sturdyrobot.openfootmanager/` | `~/.local/share/com.sturdyrobot.openfootmanager.nightly/` |
| macOS | `~/Library/Application Support/com.sturdyrobot.openfootmanager/` | `~/Library/Application Support/com.sturdyrobot.openfootmanager.nightly/` |
| Windows | `%APPDATA%\com.sturdyrobot.openfootmanager\` | `%APPDATA%\com.sturdyrobot.openfootmanager.nightly\` |

On Linux, an absolute `XDG_DATA_HOME` replaces `~/.local/share`.
For [manual installation](modding/INSTALLING_PACKAGES.md#manual-installation), put each
`<id>.ofm` in the `packages` subfolder of the selected path.

Everything under the folder is separate: saves, `settings.json`, logs, reports and installed
packages. The separation exists because a save opened in a nightly gains that build's migrations,
and an older stable build then refuses it (`IncompatibleVersion`).

So that a nightly does not start empty-handed, its main menu offers to copy the stable build's
saves (`channel_save_copy_offer` / `answer_channel_save_copy_offer`, logic in
`db::save_copy`). The offer is made only when the nightly has no saves of its own and the stable
folder holds at least one it can open. The rule is that saves move only toward a build that can
open them:

- A save whose SQLite `user_version` is at most this build's `MIGRATION_COUNT` is copied.
- A save with a higher `user_version` was written by a newer build. It is listed as left where it
  is.
- A file that is not an SQLite database is listed as unreadable.
- A file with tables but a `user_version` of 0 is in the format development builds wrote in early
  March 2026, before the save index. No release wrote it. It is listed as left behind, with that
  reason (`be.error.saveCopy.legacyFormat`), and nothing migrates it (#1528).
- A save with a `-wal` file beside it, or a header that says WAL, is reported as not copied: a
  read-only connection would create its `-shm`/`-wal` sidecars in the stable folder.
- A save is copied through a read-only SQLite snapshot (the online backup API), so a write that
  begins, spills and rolls back during the copy is not included: the snapshot is tried first and
  the writer's lock is what it waits on. Only continuous contention beyond 250 ms refuses it as
  in use; repeated backup restarts under a source that keeps committing have their own 30-second
  bound.
- A hot `-journal` left by a write no process holds (a cut-short write) cannot be snapshotted
  read-only, so the save and its journal are copied together and SQLite rolls the write back on
  the copy, leaving the career as it was before it. The stable folder keeps its journal. A journal
  that cannot be read at all refuses the copy.
- Only regular files with text names are considered: no symlinks, no non-UTF-8 names.
- Before anything migrates a copy, its tables must match the version it claims (the check
  `load_game` makes). A copy whose tables do not match came from a development build that numbered
  its own migrations, and is refused as such (`be.error.saveCopy.developmentBuild`, #1528).
- Each copy must then pass `load_game`'s own checks before it is listed: its save format
  (`readable_save_format`) and a career that reads back. A copy that fails is removed and reported.
- A first-launch copy that brought nothing over leaves the offer open, unless every save was
  refused for a reason no later attempt can change: too new, unreadable, the legacy format, or a
  development build.

It is a copy. The stable folder is never written: its index is read as plain JSON, each save's
version comes from the SQLite header bytes, and a read-only SQLite connection is opened only for
the snapshot, which holds its lock just long enough to read one committed state and never
migrates. Only saves are copied, never settings, logs or reports.

Two nightly windows can be open at once, and the save manager's lock is per process. So an
answer to the offer holds an OS file lock, `stable-save-copy.lock` in the nightly's folder, from
plan to recorded answer. A second window that answers meanwhile is told the copy is busy
(`be.error.saveCopy.busy`) and does nothing. Under the lock the nightly's index is re-read from
disk before any copy lands, each copy stages under a unique name created exclusively, and it is
hard-linked into place, which never replaces a file already there. A copy that a stopped run
published but never indexed is indexed on the next try: a file only counts as already there when
the index lists it.

The player's answer, copied or declined, is kept in the nightly's `stable-save-copy.json`, and the
offer does not return once it is there. A decline that cannot be written is reported
(`be.error.saveCopy.answerNotRecorded`) and the dialog stays open. A copy that brought nothing
over leaves the offer open for the next launch, unless every save was refused as made by a newer
version: that could never end differently, so it counts as answered.

Settings offers the same copy again on the nightly, whatever the player answered at first launch
(#1482): "Copy careers from the stable version" lists the stable saves (`channel_save_copy_plan`)
and copies them (`copy_other_channel_saves`) under the same import lock and the same rules. It never
overwrites a save already in the nightly (it is reported as already there), and it records no
answer, so a declined first-launch offer stays declined.

**The way back (#583, slice E2).** The stable build makes the same copy in the other direction,
from the nightly's folder into its own, with every rule above. A player who tried the nightly
and switches back can bring its careers home. The differences:

- The stable build's offer does not wait for an empty folder: it is made while unanswered and
  the nightly holds careers the stable build does not have and can open. A career whose file
  name (its id) is already listed here is left out. The save copied from stable in the first
  place is the obvious case.
- A nightly save often carries migrations the stable release lacks, and is then listed as left
  behind as too new. That is the same rule, not a special case: saves move only toward a build
  that can open them.
- The stable build records its answer in its own folder's `nightly-save-copy.json` and locks
  `nightly-save-copy.lock`, so neither build's answer can close the other's offer.
- Its Settings entry, "Copy careers from the nightly build", appears once the nightly's data
  folder holds a saves folder. Before any nightly has run on the machine there is no entry.

**A career played in both builds (#583, slice E2-1b).** The maintainer ruled on 14 Dec 2026:
copy it as a second career, never overwrite. A career that is listed here under the same file,
but was played on in the other build since the two builds last shared it, arrives beside the one
here as a career of its own (`SaveCopyPlan.played_since`, `SaveCopyReport.copied_as_new`):

- **The copy records where it came from.** A later ruling the same day (14 Dec) replaced the
  first one's "nothing records the copy". Each copy's save index entry records
  `copied_from_played_at`: the play time the other build's index gave the save when it was
  copied. It is `serde(default)`, lives in the JSON index only, and needs no SQLite column and
  no migration. Saving keeps it. The copy is listed with that time too.
- "Played on since" is read from the copy records, never from the two builds' last-played times
  alone. A career there was played on since the copies off both sides last shared it when its
  index time is later than the later copy record carried on either side: a career that went to
  the other build and came back can hold a record both here and there. When only one side holds
  a record, that one is the baseline. Both times come from the source builds' own indexes. The
  save's own `game_meta` time, which saving stamps a moment before the index, never enters the
  comparison.
- With no record on either side, a career is never a second career. That covers a copy made
  before copies were recorded, and an index rebuilt from the files, which reads only
  `game_meta`. Both stay "already here".
- Before a copy is published, it is checked against the source. The source's index must still
  give the planned time, and the copied save's `game_meta` time must be no later than it. A save
  made in the other build after the plan fails one or the other, even in the moment between its
  file being written and its index being stamped. That copy is refused as in use, and the next
  attempt plans again. A copy left unindexed by an earlier, interrupted attempt is indexed with
  its own time and no record: nothing ties that file to what the source holds now.
- Its id is derived from the career's file there, the channel and when it was last played there
  (SHA-256 into a version 8 UUID). Copying the same play twice lands on the same file, which is
  then already here; any later play lands on another.
- The staged copy takes that id and its new name in one narrow update of `game_meta`, before
  anything migrates it, so a copy in an older layout works the same way. The source is never
  opened.
- Its name is a key, `be.save.copiedFromNightly` or `be.save.copiedFromStable`, carrying the
  name it had there and that last-played time, so it follows the player's language. A name that
  is already such a key keeps only its inner name: the suffix never stacks.
- The player can copy, play on in the other build and copy again. Each copy is a new career,
  and the date and time it was last played there, in its name and beside it in the offer, tell
  them apart.
- A career that comes back is a career of its own: the build it first came from offers it like
  any other, named for the build it now comes from.
- A last-played time that does not parse is never later. Without it there is no telling the
  career was played on, and a duplicate career is worse than none.

**Deleting the copy that is behind (#583, slice E2-2).** Settings in each build lists the careers
here that the player has carried on with in the other build since it copied them
(`careers_played_on_there`), and deletes one here at the player's word
(`delete_career_played_on_there`). The maintainer's ruling is that the owner deletes, and only
after checking the other build's copy. As built:

- **Lineage decides, not play times alone.** The maintainer ruled on 14 Dec 2026 that a career is
  offered only when the copy's record (`copied_from_played_at`, above) shows that the save there
  holds everything here. That happens in one of two ways. The save there is a copy of the career
  here, which has not moved here since it was copied, and was saved there since. Or the career
  here is a copy of the save there, not saved here since it was copied, and the save there was
  saved since (`db::played_on_there`).
- A career played on in both builds since the copy is listed in neither: each side holds play
  the other lacks, and deleting either would lose it. A copy with no record (one made before
  copies were recorded, or an index rebuilt from the files) is never listed.
- The save there must be whole and settled. The other build's index lists the same save id. Its
  file is a regular file in that build's saves folder, not a link, and its bytes have the
  checksum that index records. It has tables and no hot journal or write-ahead log beside it. A
  copy cut short on disk keeps its header and index entry, and fails the checksum. A save opened
  there and migrated without being saved fails it too, and is not listed until it is saved. The
  other folder is read as files only: the index as JSON, the save as bytes. Unlike the copy,
  which snapshots the source through a read-only SQLite connection, the offer opens no
  connection there.
- Links fail closed. The other build's index, and a save's journal on either side, are read only
  when they are files of their folder. A link at a journal's or log's name, even a broken one,
  counts as a write under way.
- The file here must be whole and settled too: a regular file whose bytes have the checksum
  this build's index records, with no write-ahead log or hot journal beside it. Saving writes
  the file before the index, so a game that stopped between the two leaves a file holding play
  that its index entry, with the older time the record compares, does not show; a log or journal
  can hold play the file itself does not show yet. Such a career is neither listed nor deleted.
- Reading never writes. The list, the copy's offer and plan, and the delete's re-check read this
  build's index from disk with nothing written (`SaveManager::saves_on_disk`): no names filled
  in, and with no index, the files listed as a rebuild would list them, in memory. Copy and
  delete hold the import lock while they act on the offer. Each takes the separate index lock
  only when publishing a change in its own folder.
- "Saved since" is **strictly later**, on purpose. Both builds can be open at once and neither may
  write or lock the other's folder. With "at least as recent", a copy neither had played since
  would be listed in both, both could delete it, and it would be gone from both. With a strict
  order at most one build lists a career. A copy nobody has played yet is not offered; it is
  offered once the player has saved it in the other build, which moves its last-played time.
  Opening a career alone usually moves nothing: `load_game` stamps the index only when the save
  needed an upgrade.
- A delete re-reads this build's index, then checks that one career again under the save manager
  lock and the import lock. It skips the career open in this window and calls
  `delete_save_internal` only in this build's own folder.
- **The remaining race (#1617, item 6).** Suppose the deleting window stops after its last
  check, just before removing the file. Another window commits new play to that same file.
  Even if the first window held both locks, the saver needs neither for SQLite and proceeds
  without the index lock after 150 ms. The first window can then remove the new play.
  Reading the index once more only moves that pause. Making the saver take a compulsory
  lock before opening the database would make it wait beyond that limit or fail if the
  deleting window stayed paused. The locks and save behaviour stay unchanged. Close other
  windows of this build before accepting the offer.
- A second career (E2-1b) has an id of its own, which the other build does not have, so it is
  never listed against the career it came from.

Neither build ever writes the other's folder. The backend says which build an offer comes from
(`ChannelSaveCopyOffer.from`), and the dialog's words follow it.

### 2. Database Schema (per save `.db` file)

#### Adding a migration

A new column or table needs a migration. A field inside an existing JSON column
can use a deserialization default if the repository already reads and writes it.

1. Add the next consecutive `vNNN_description.sql` file in
   [the SQL directory](../src-tauri/crates/db/src/sql/). Give existing rows a
   suitable value. For a new column, match the default used for older saves.
2. In [migrations.rs](../src-tauri/crates/db/src/migrations.rs), append the filename
   and its `include_str!("sql/vNNN_description.sql")` to `MIGRATIONS` as a pair.
   Keep shipped scripts and their order intact. SQLite's `user_version` records
   how many entries have run.
3. Raise `EXPECTED_MIGRATION_COUNT` to the new total. The compiler checks it
   against `MIGRATION_COUNT`, which comes from the list length. Leave
   `all_migrations()` alone. It builds the runner from the list and attaches
   the upgrade hook to the last entry.
4. Append the filename and its SQL fingerprint to `SHIPPED` in the same file.
   Use the value from `fingerprint` for the new script. It ignores carriage
   returns. Keep earlier fingerprints intact. The test
   `shipped_migrations_are_never_edited_in_place` checks every entry.
5. Test an upgrade from the previous schema and check the old rows. Run the
   upgrade again. It should skip applied scripts. Check a non-default value
   through a save and a fresh read.

#### Schema overview

Managed by `rusqlite_migration`. The initial schema starts at V1, and the current save schema also includes later additive migrations such as V14 for football identity fields. V58 adds the `archived_messages` table (read mail older than 180 days, moved out of the live inbox). It does not bump the save format version, because the migration count already makes an older build refuse the save with the "newer version" message (`IncompatibleVersion`); the archived mail stays on disk. V59 adds `game_meta.legacy_tactics_imported`, the mark that the old browser library of custom tactics was copied into the career (it is copied once, so a deleted tactic is not copied back); a save from before it reads 0 and is copied in once more, then marked. V60 adds `game_meta.gate_settled_from`, the first date a completed home fixture is paid a gate for; a save from before it reads NULL, and its first settlement fixes the date on the day after the old code's last payday that posted a gate, but never more than six days back (the reach of the old weekly gate), so a first settlement on any weekday does not pay again the fixtures that payday already paid. V61 adds `game_meta.last_season_rollover_on`, the day the yearly work last ran, when every player aged and the year's growth applied; a scout's report taken before it is out of date. A save from before it reads NULL, and on load the day is taken from the last finished league season the manager's club played (`end_of_season::backfill_last_season_rollover`), then saved; a career still in its first season keeps NULL. The days a career row and a season's stint began and ended (`CareerEntry::from`/`until`/`season_began_on`, `ClosedStint::from`/`until`, `SeasonStints::since`) are fields inside the `players.career` and `players.season_stints` JSON columns, so they needed no column and no migration; a save from before them reads each as absent and the career projection places such a row by the order of his visits (#1402). An absent day is not written. V73 adds `players.authored_value`, the market value an author set for a player and what he was worth when the career opened, as JSON (`Player::authored_value`); it is NULL for a player no author priced, and for every player of a save from before it. V74 adds `game_meta.world_year_json`, the record of the world's yearly work (`Game::world_year`): which country's season end ran it last and under which season, the days and seasons of the last two season ends, and the day twelve months are counted from before the first run. A save from before it reads `{}`, and on load the record is worked out from the club the manager had on `last_season_rollover_on`, the archived editions and the career rows (`end_of_season::backfill_world_year`). It needs no write of its own: the same save always gives the same record. V75 adds `players.protected_from_leaving`, whether a player may never leave the game for being unwanted (`Player::protected_from_leaving`), and `players.free_since`, the day a free agent who was never released has been without a club since (`Player::free_since`). Every player of a save from before it is protected, by the column's default; such a free agent waits from the day of loading (`without_a_club::note_who_is_free`), which is then saved.

```sql
-- Game clock / session metadata
CREATE TABLE game_meta (
    id              TEXT PRIMARY KEY DEFAULT 'singleton',
    save_id         TEXT NOT NULL,
    save_name       TEXT NOT NULL,
    manager_id      TEXT NOT NULL,
    start_date      TEXT NOT NULL,
    current_date    TEXT NOT NULL,
    created_at      TEXT NOT NULL DEFAULT (datetime('now')),
    last_played_at  TEXT NOT NULL DEFAULT (datetime('now'))
    -- Later migrations add JSON columns here, among them V26 `world_history_json`
    -- and V43 `emitted_events_json`. The latter is the inbox sent-ledger: the set
    -- of event keys already announced to the player. It has to be persisted and
    -- must never be pruned, because the inbox cannot serve as that record — the
    -- player deletes from it, and a generator that read it would send the event
    -- again (see the sent-ledger section in GAME_SYSTEMS.md).
);

CREATE TABLE managers (
    id              TEXT PRIMARY KEY,
    first_name      TEXT NOT NULL,
    last_name       TEXT NOT NULL,
    date_of_birth   TEXT NOT NULL,
    nationality     TEXT NOT NULL,
    football_nation TEXT NOT NULL DEFAULT '',
    birth_country   TEXT,
    reputation      INTEGER NOT NULL DEFAULT 500,
    satisfaction    INTEGER NOT NULL DEFAULT 100,
    fan_approval    INTEGER NOT NULL DEFAULT 50,
    team_id         TEXT,
    career_stats    TEXT NOT NULL DEFAULT '{}',   -- JSON for ManagerCareerStats
    career_history  TEXT NOT NULL DEFAULT '[]'    -- JSON for Vec<ManagerCareerEntry>
);

CREATE TABLE teams (
    id                  TEXT PRIMARY KEY,
    name                TEXT NOT NULL,
    short_name          TEXT NOT NULL,
    country             TEXT NOT NULL,
    football_nation     TEXT NOT NULL DEFAULT '',
    city                TEXT NOT NULL,
    stadium_name        TEXT NOT NULL,
    stadium_capacity    INTEGER NOT NULL,
    finance             INTEGER NOT NULL DEFAULT 1000000,
    manager_id          TEXT,
    reputation          INTEGER NOT NULL DEFAULT 500,
    wage_budget         INTEGER NOT NULL,
    transfer_budget     INTEGER NOT NULL,
    season_income       INTEGER NOT NULL DEFAULT 0,
    season_expenses     INTEGER NOT NULL DEFAULT 0,
    formation           TEXT NOT NULL DEFAULT '4-4-2',
    play_style          TEXT NOT NULL DEFAULT 'Balanced',
    training_focus      TEXT NOT NULL DEFAULT 'Physical',
    training_intensity  TEXT NOT NULL DEFAULT 'Medium',
    training_schedule   TEXT NOT NULL DEFAULT 'Balanced',
    founded_year        INTEGER NOT NULL DEFAULT 1900,
    colors_primary      TEXT NOT NULL DEFAULT '#10b981',
    colors_secondary    TEXT NOT NULL DEFAULT '#ffffff',
    starting_xi_ids     TEXT NOT NULL DEFAULT '[]',   -- JSON array
    form                TEXT NOT NULL DEFAULT '[]',   -- JSON array
    history             TEXT NOT NULL DEFAULT '[]'    -- JSON for Vec<TeamSeasonRecord>
);

CREATE TABLE players (
    id                  TEXT PRIMARY KEY,
    match_name          TEXT NOT NULL,
    full_name           TEXT NOT NULL,
    date_of_birth       TEXT NOT NULL,
    nationality         TEXT NOT NULL,
    football_nation     TEXT NOT NULL DEFAULT '',
    birth_country       TEXT,
    position            TEXT NOT NULL,
    attributes          TEXT NOT NULL,    -- JSON for PlayerAttributes
    condition           INTEGER NOT NULL DEFAULT 100,
    morale              INTEGER NOT NULL DEFAULT 100,
    injury              TEXT,             -- JSON for Option<Injury> (NULL if none)
    team_id             TEXT,
    traits              TEXT NOT NULL DEFAULT '[]',  -- JSON array
    contract_start      TEXT,             -- a copy of the current contract; see "Contract history" below. NULL = unknown
    contract_end        TEXT,             -- (copy) the current contract's end
    wage                INTEGER NOT NULL DEFAULT 0,  -- (copy) the current contract's weekly wage
    market_value        INTEGER NOT NULL DEFAULT 0,
    authored_value      TEXT,             -- JSON for Option<AuthoredValue> (NULL if no author priced him)
    protected_from_leaving INTEGER NOT NULL DEFAULT 1, -- a package author's player, or one of an older save
    free_since          TEXT,             -- ISO date, for a free agent with no release in his history
    stats               TEXT NOT NULL DEFAULT '{}',  -- JSON for PlayerSeasonStats
    career              TEXT NOT NULL DEFAULT '[]',  -- JSON for Vec<CareerEntry>
    transfer_listed     INTEGER NOT NULL DEFAULT 0,
    loan_listed         INTEGER NOT NULL DEFAULT 0,
    transfer_offers     TEXT NOT NULL DEFAULT '[]'   -- JSON array
);

CREATE TABLE staff (
    id                  TEXT PRIMARY KEY,
    first_name          TEXT NOT NULL,
    last_name           TEXT NOT NULL,
    date_of_birth       TEXT NOT NULL,
    nationality         TEXT NOT NULL,
    football_nation     TEXT NOT NULL DEFAULT '',
    birth_country       TEXT,
    role                TEXT NOT NULL,
    attributes          TEXT NOT NULL,   -- JSON for StaffAttributes
    team_id             TEXT,
    specialization      TEXT,            -- NULL if none
    wage                INTEGER NOT NULL DEFAULT 0,
    contract_end        TEXT
);

CREATE TABLE league (
    id              TEXT PRIMARY KEY,
    name            TEXT NOT NULL,
    season          INTEGER NOT NULL
);

CREATE TABLE fixtures (
    id              TEXT PRIMARY KEY,
    league_id       TEXT NOT NULL REFERENCES league(id),
    matchday        INTEGER NOT NULL,
    date            TEXT NOT NULL,
    home_team_id    TEXT NOT NULL REFERENCES teams(id),
    away_team_id    TEXT NOT NULL REFERENCES teams(id),
    status          TEXT NOT NULL DEFAULT 'Scheduled',
    result          TEXT       -- JSON for Option<MatchResult> (NULL if not played)
);

CREATE TABLE standings (
    league_id       TEXT NOT NULL REFERENCES league(id),
    team_id         TEXT NOT NULL REFERENCES teams(id),
    played          INTEGER NOT NULL DEFAULT 0,
    won             INTEGER NOT NULL DEFAULT 0,
    drawn           INTEGER NOT NULL DEFAULT 0,
    lost            INTEGER NOT NULL DEFAULT 0,
    goals_for       INTEGER NOT NULL DEFAULT 0,
    goals_against   INTEGER NOT NULL DEFAULT 0,
    points          INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (league_id, team_id)
);

CREATE TABLE messages (
    id              TEXT PRIMARY KEY,
    subject         TEXT NOT NULL,
    body            TEXT NOT NULL,
    sender          TEXT NOT NULL,
    sender_role     TEXT NOT NULL DEFAULT '',
    date            TEXT NOT NULL,
    read            INTEGER NOT NULL DEFAULT 0,
    category        TEXT NOT NULL DEFAULT 'System',
    priority        TEXT NOT NULL DEFAULT 'Normal',
    actions         TEXT NOT NULL DEFAULT '[]',   -- JSON
    context         TEXT NOT NULL DEFAULT '{}',   -- JSON
    i18n            TEXT NOT NULL DEFAULT '{}'    -- JSON for all i18n fields
);

CREATE TABLE news (
    id              TEXT PRIMARY KEY,
    headline        TEXT NOT NULL,
    body            TEXT NOT NULL,
    source          TEXT NOT NULL,
    date            TEXT NOT NULL,
    category        TEXT NOT NULL,
    team_ids        TEXT NOT NULL DEFAULT '[]',
    player_ids      TEXT NOT NULL DEFAULT '[]',
    match_score     TEXT,            -- JSON, NULL if none
    read            INTEGER NOT NULL DEFAULT 0,
    i18n            TEXT NOT NULL DEFAULT '{}'
);

CREATE TABLE board_objectives (
    id              TEXT PRIMARY KEY,
    description     TEXT NOT NULL,
    target          INTEGER NOT NULL,
    objective_type  TEXT NOT NULL,
    met             INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE scouting_assignments (
    id              TEXT PRIMARY KEY,
    scout_id        TEXT NOT NULL REFERENCES staff(id),
    player_id       TEXT NOT NULL REFERENCES players(id),
    days_remaining  INTEGER NOT NULL
);
```

### Contract history

A player's contracts are kept in `players.movement_history` (a JSON array, present since v041),
not in the three columns above. An entry that makes a contract carries a `contract` block
(`start`, `end`, `weekly_wage`, `source`); the current contract is the latest such entry unless a
later `released` or `retired` entry ended it. Loan entries carry no contract: a loaned player is
still on his parent club's agreement.

A player has no wage or contract-date fields. `wage()`, `contract_start()` and `contract_end()`
read the ledger, and `contract_start`, `contract_end` and `wage` are **written from it** when a
player is saved (and when it is serialized for the frontend), so anything that reads the `.db`
directly, and the frontend, see the same shape as before. On load those three columns are a
**read-only legacy input**: they are used only when the entries hold no contract (a save from
before the ledger), and ignored as soon as they do.

No migration was needed: every new field is optional. A save from before the ledger gets **one**
`initial_contract` entry per player under contract when it is loaded, with `source =
legacy_migrated`, the end and wage from the old columns, and the start the old columns knew (NULL
when they did not: it is never invented). A player with no contract gets none.

### Retired players

A player who retires leaves `game.players` and the `players` table and is kept as a frozen
`RetiredPlayer` record (`domain::retired_player`): who he was, his final ability, his career and
movements, when he retired and from which club. Records live in `retired_players` (migration
v052: `player_id` primary key, `record_json`) and are loaded into `Game::retired_players`, which
is skipped on the IPC payload because it only grows.

- **Written once.** `INSERT OR IGNORE` by id: an archived record is never rewritten, so a field
  added to the record later cannot make an old row "differ". Archiving a player and deleting his
  `players` row happen in the same transaction as the save, so a failure leaves him in exactly
  one place.
- **Save format 9.** A save written before the archive carries its retirees as `retired = 1`
  rows. On load, a save below format 9 has them moved into the archive once, each dated by his
  own `retired` movement and filed under the season of his last career entry; the resave deletes
  the old rows. The check is not tied to the format: whatever a save's version, a retiree found on
  a loaded roster is archived on that load and the load writes the move back, so the roster only
  ever holds people who play. An older build refuses a format 9 save rather than open it with its
  retirees missing.
- **Readers.** The Hall of Fame, a retiree's profile, his stats overview and the names on old
  results read the archive (`ofm_core::retirees`, `ofm_core::hall_of_fame`).

### Stadium capacity

- **Save format 10.** A save written before a club's ground followed its reputation has every
  club's `stadium_capacity` resized once on load by `ofm_core::stadium_capacity::resize_every_club`
  (the player's club included), each club's place in the spread taken from the game's seed and its id,
  so the same old save is resized the same way every time; the resave writes it, and a format 10 save
  is never resized again. An older build refuses a format 10 save rather than open it with grounds
  it did not draw.

### Market values

- **Save format 12.** A save written before a player's market value followed him holds the values
  its players were generated with. On load, a save below format 12 has every value updated once to
  what the player is worth on the save's date (`ofm_core::contracts::refresh_market_values`). A
  value the formula cannot give is taken for an author's: it is kept, and `authored_value` is
  filled in with it and with what the player is worth that day, so later updates move it in
  proportion. A value it can give is replaced even if an author wrote it, because such a save does
  not say who did. A value of 0 is not taken for an author's. Converting a career from the old
  single-file `saves.db` runs the same step, since it writes the new save in the current format. The
  resave writes the result, and a format
  12 save is not updated by loading it. Nothing is stored differently, so the format number exists
  only to run that step once: migration V73 already keeps an older build from opening the save.

### Football Identity Notes

- Legacy saves may still store `nationality` / `country` values such as `"GB"`, `"British"`, or demonyms like `"English"`.
- New additive columns persist the normalized football-facing identity separately from the legacy source fields.
- Load-time migration fills missing `football_nation` and `birth_country` values conservatively and auto-resaves upgraded saves.
- Ambiguous legacy `GB` values are not blanket-rewritten. Deterministic cases, such as known bundled English clubs, can be upgraded to `ENG` via migration heuristics.

### 3. Save Index (`save_index.json`)

```json
{
  "version": 1,
  "saves": [
    {
      "id": "uuid-1",
      "name": "John's Career",
      "manager_name": "John Smith",
      "db_filename": "uuid-1.db",
      "checksum": "sha256hex...",
      "created_at": "2026-03-05T18:00:00Z",
      "last_played_at": "2026-03-05T19:30:00Z"
    }
  ]
}
```

- **Concurrent writes** (#1617, item 12). Each writer takes `save_index.lock` beside the index,
  reads the current index, applies its change and writes the result. The window caches that result.
  The lock file stays in place so all writers open the same file. When both locks are needed,
  the import lock comes first. Ordinary saves take only the index lock. After 150 ms of contention,
  or when locking is unavailable, the writer logs a warning and still applies its change to a fresh
  read. Writers can race in that fallback.
- **Atomic replacement** (#1617, item 17). Write and sync a private temporary file beside
  the index and rename it over the index. If the index is a symbolic link, follow the chain
  and replace its target in the target's folder. A missing target can be created. A loop or
  an existing target that cannot be read as an index stops the write. A failure to remove
  the temporary file is logged with its path.
  On Unix a new index starts with mode `0600`. For a replacement, keep the old group with
  `std::os::unix::fs::fchown` before restoring the access bits. If the system refuses the
  group, keep only the old owner bits. The index lock stays beside the original index name.
- **On save**, the database commit and checksum precede the index update. Saving the listed
  file keeps its copy origin. If another window deleted the career, a completed full save can
  list the file it just wrote again. A metadata or stats update cannot recreate a missing entry.
  A failed creation leaves the list and unread names as they were because the caller may remove
  the file. An unreadable index raises an error and is never replaced from the window's cache.
- **On listing** (#1617, item 11), compare the names directly in `saves/` with the listed
  filenames. A complete list costs one directory read, with no extra lock or file checks.
  A name read from a copy is written back only if the entry still matches the one that needed it.
  Only regular files with text names ending in `.db` qualify. This skips links, everything
  under `before-upgrade/`, snapshots, staged copies, SQLite sidecars and their leftovers.
- **An older writer can drop unread names.** Check unlisted names against the fresh index under
  the import lock. A published second career belongs to the importer until it releases that
  lock. If it stops first, listing can recover the file without guessing its copy origin.
  If the index is missing and an import holds the lock, show an in-memory rebuild. Skip
  second-career filenames (version 8 UUIDs), publish nothing and try again next visit.
  Newly found files use the same checks, retry list and comparison as a rebuild.
- **The optional `checked_files` map** saves repeated copies of large files. A stamp includes
  size, modification time and the SQLite change counter when available. A changed or uncertain
  stamp calls for a fresh check. Remember files with no career and remember an unsupported
  schema only for this build's migration count. Losing the map costs another check.
- **Other copies of a career** can skip the full check only beside the same playable winner.
  Check the index entry, both stamps and the build's schema number. A short read-only query
  verifies that the winner still opens under the same career ID. A missing or unreadable
  winner lets a playable backup take its place. Retry a temporarily unreadable winner on
  the next visit. A listed file this build refuses cannot stand in for a playable one.
- **Deleting a career from the menu** removes its listed file and kept upgrade copies.
  Leave the player's own backups on disk. Keep previously compared, unchanged backups out
  of the list after a deliberate deletion, also when one could not be read at the time or when
  this build refuses every copy. New play
  makes a backup eligible again. A rebuild or an older writer that drops the record can also
  bring it back.
- **If index missing**: scan `saves/` directory and rebuild the index from each `.db` that is a
  regular file. A link is skipped: the game never makes one, and a player's link to the other
  build's save must not be upgraded by a listing (#1617). Each save is validated on a copy in a
  temporary folder, since opening a save migrates it: the rebuild changes no file, and an older
  save is listed as it is, to be upgraded when it is loaded. The copy is one committed state,
  taken as a copy from the stable build is (`save_copy::consistent_copy`). The scan runs without
  the index lock. Once locked, the writer checks again and uses any index published during the
  scan, including when the index disappeared between loading a career and saving it.
- **A save that cannot be read just now** (#1640) is neither listed nor dropped. No usable
  temporary folder, another connection writing it, a journal that cannot be read, a disk that fills
  while its copy is migrated: the rebuild publishes the careers it could read and names that file
  in the index's `unread_files`. The Load Game menu lists the careers it has and names the unread
  files beside them, never "no saves" while it has some. Each listing (`SaveManager::load_saves`)
  tries the named files again under the import lock (`save_index_manager::try_lock_import`).
  If the lock is busy or the retry cannot write, the listing keeps the known careers and tries
  the unread files again on the next visit. The retry checks copies outside the
  index lock, then takes it to read again, merge and write. It keeps other windows' changes and
  any newly unread names. When a save competes with a recovered copy of the same career, the
  rebuild's ordering selects one whole entry by loadability, play time and then file modification
  time (#1617, item 13). When checking the listed copy, the retry uses the later of the play
  times in its file and its index entry. It forgets a name only if the file is confirmed gone,
  replaced by something other than a regular file, or found to hold no save this build lists.
  If a file was read but the listed copy could not be checked, keep the file in
  `unread_files` for the next attempt. Load Game names it separately as not fully checked,
  both on screen and in the spoken notice. Only this listing knows which comparisons failed.
  Creating and saving a career preserve unread names without retrying the files.
  Only a verdict leaves a file out: not an SQLite database, one holding no career (no
  `game_meta` row), a schema this build's migrations do not reach, or one newer than this build's,
  as before. A save this build refuses for what it holds (a newer format, tables against its
  version, a career that is not in the file: no manager, a date that is not one) is listed as it
  always was, and fails when opened. Everything else, however it failed, is named: a failed
  migration of the copy, since migrating writes, and a read of the game that failed, since the
  repositories report a SQLite read that failed and a stored value that does not parse alike. So
  a truly corrupt file of a new kind is named on every visit rather than dropped. A save in
  write-ahead-log mode, which the game never writes, is named the same way. A listed save with no
  team name, as every refused save is, has its names filled in from a copy too: the listing never
  opens a save itself.
- **If DB invalid**: mark as corrupted in UI, do not crash.

### 3a. Query Safety and Atomicity

- Repository queries use static SQL with positional placeholders and `rusqlite`
  parameter binding for runtime values such as save names, manager names, player
  names, news text, and message content.
- User-controlled or imported strings are persisted as bound values, not spliced
  into SQL text, which is the primary defense against SQL injection in the save
  layer.
- Raw `execute_batch` usage is reserved for fixed internal statements such as
  migrations and savepoint management, not arbitrary user input.
- Save writes are grouped transactionally so game state and stats state commit as
  one unit, while repository-level savepoints protect multi-step updates such as
  league rewrites from partial failure.
- If dynamic identifiers or query fragments are ever introduced later, they must
  be whitelisted explicitly rather than assembled from unchecked input.

### 4. Crate Boundaries

```
db crate (persistence layer):
├── migrations.rs       — Migration definitions (rusqlite_migration)
├── game_database.rs    — GameDatabase struct (open, apply migrations, close)
├── repositories/
│   ├── mod.rs
│   ├── team_repo.rs
│   ├── player_repo.rs
│   ├── staff_repo.rs
│   ├── manager_repo.rs
│   ├── league_repo.rs
│   ├── message_repo.rs
│   ├── news_repo.rs
│   ├── meta_repo.rs
│   └── objective_repo.rs
├── save_index.rs       — SaveIndex read/write/rebuild
├── save_manager.rs     — High-level orchestration (create/load/save/delete)
├── legacy.rs           — Legacy saves.db migration
└── lib.rs
```

### 5. Data Flow

**New Game:**
1. User fills form → `start_new_game` → generates world in memory → `Game` in `StateManager`
2. User selects team → `select_team` → updates `Game` in memory (NO DB write yet)
3. User explicitly saves → `save_game` → `SaveManager` persistence flow:
   - Creates `saves/<uuid>.db` if new
   - Applies migrations
   - Writes all entities from `Game` plus stats state to tables in one
     transactional persistence pass
   - Computes checksum, updates `save_index.json`

**Load Game:**
1. `get_saves` → reads `save_index.json` → returns metadata list
2. `load_game(id)` → `SaveManager::load(id)`:
   - Opens `saves/<id>.db`
   - Validates schema version
   - Reads all tables → constructs `Game`
   - Runs the upgrades and repairs of `apply_load_upgrades`, among them playing the matches the save
     missed ([Matches a Save Missed](GAME_SYSTEMS.md#matches-a-save-missed)); the save's row in the list shows
     how many of those days are played
   - When a repair changed anything, writes the game back, with the statistics of those matches in
     the same transaction
   - Sets in `StateManager`

**New Game from Existing Save DB:**
1. Copy `.db` file to new UUID
2. Open new DB, DELETE FROM session-specific tables (messages, news, standings
   results, board_objectives, scouting_assignments)
3. Reset player stats, team season_income/expenses, manager assignment
4. Reset game_meta with new save info

**Legacy Migration:**
1. On startup, check for `saves.db`
2. Open it, read all JSON blobs
3. For each: create new individual DB, write entities
4. Build `save_index.json`
5. Rename `saves.db` → `saves.db.migrated`

### 6. Definition File Validation

Current behavior (silent fallback) changes to:
- **Built-in definitions**: hardcoded in `data.rs` (unchanged)
- **Custom definition files**: if provided, MUST be valid. Missing required fields
  cause an explicit error returned to the caller.
- **Regeneration**: if shipped definition files are deleted, regenerate from hardcoded
  data with identical content.
- **Pre-populated DB**: ship a `default_world.db` that can be used as a starting
  database instead of generating from scratch.

### 7. Implementation Phases

See TODO list in active session. Follow strict TDD (Red→Green→Refactor) with atomic
commits using Conventional Commits 1.0.0.
