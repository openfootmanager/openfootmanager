//! When the world's yearly work last ran, and when the season's figures began.
//!
//! Players growing and retiring, the academies' intake and the rest of the yearly work happen to
//! the whole world at once, on a season end the user's league decides. The two are not the same
//! day for good: a manager who moves abroad has a season end on another calendar. So the day of
//! the yearly work (`Game::last_season_rollover_on`) and the day of the last season end
//! ([`WorldYear::last_rollover_on`]) are kept apart.

use serde::{Deserialize, Serialize};

use super::{club_league_table, rollover_division, season_tables};
use crate::game::Game;
use domain::league::League;
use domain::player::CareerEntry;

/// The yearly work's record. Persistence is `game_meta.world_year_json`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorldYear {
    /// The country whose season end ran the yearly work last, empty for a league of no country.
    /// `None` when it ran on its anniversary.
    pub decided_by: Option<String>,
    /// The season the yearly work last ran under. No two runs share one.
    pub season: Option<u32>,
    /// The day of the last season end (ISO date): the season's figures count from it.
    pub last_rollover_on: Option<String>,
    /// What the career rows written at that season end carry as the day they began.
    pub rollover_before_on: Option<String>,
    /// The season those rows carry.
    pub last_rollover_season: Option<u32>,
    /// Whether the record has been started. Without it, every season end runs the yearly work.
    pub known: bool,
}

/// The day the season's figures began counting: the last season end.
pub fn last_rollover_on(game: &Game) -> Option<&str> {
    let year = &game.world_year;
    if year.known {
        year.last_rollover_on.as_deref()
    } else {
        // Before the record is started, both happened on one day.
        game.last_season_rollover_on.as_deref()
    }
}

/// The country whose season end is the user's, empty for a league of no country.
pub(super) fn deciding_country(game: &Game) -> Option<String> {
    let tables = season_tables(game);
    let table = tables.first().copied().or_else(|| rollover_division(game));
    table.map(country_of)
}

fn country_of(table: &League) -> String {
    table.country_id.clone().unwrap_or_default()
}

/// Starts the record of a career that opens now.
pub(crate) fn open_world_year(game: &mut Game) {
    game.world_year = WorldYear {
        decided_by: deciding_country(game),
        // A world taken from another save can bring the day its figures began.
        last_rollover_on: game.last_season_rollover_on.clone(),
        known: true,
        ..WorldYear::default()
    };
}

/// Records a season end that wrote its career rows under `season`.
pub(super) fn note_rollover(game: &mut Game, season: u32) {
    let before = last_rollover_on(game).map(str::to_string);
    let today = game.clock.today().to_iso();
    let year = &mut game.world_year;
    year.rollover_before_on = before;
    year.last_rollover_on = Some(today);
    year.last_rollover_season = Some(season);
    year.known = true;
}

/// Records a run of the yearly work under `season`.
pub(super) fn note_yearly_run(game: &mut Game, season: u32, decided_by: Option<String>) {
    game.world_year.season = Some(season);
    game.world_year.decided_by = decided_by;
}

/// Works the record out for a save from before it was kept, from what the save does hold. The same
/// save always gives the same record, so nothing has to be written back for it.
///
/// The country that decided the last run is that of the club the manager had on the day. A manager
/// who has moved since is then told apart from one who stayed.
pub fn backfill_world_year(game: &mut Game) {
    let last_run = game.last_season_rollover_on.clone();
    let year = &game.world_year;
    // A manager out of work has no known season end until the next job tells which league's it was.
    let learned_since =
        year.decided_by.is_some() && year.last_rollover_on.is_none() && last_run.is_some();
    if year.known && !learned_since {
        return;
    }
    let club = club_held_before(game, last_run.as_deref());
    let decided_by = club
        .and_then(|club| club_league_table(game, club))
        .map(country_of)
        .or_else(|| deciding_country(game));
    let season = last_run
        .as_deref()
        .and_then(|day| club.and_then(|club| season_finished_by(game, club, day)));
    let last_rows = last_run.as_deref().and_then(|_| newest_career_row(game));
    game.world_year = WorldYear {
        decided_by,
        season,
        rollover_before_on: last_rows.and_then(|row| row.season_began_on.clone()),
        last_rollover_season: last_rows.map(|row| row.season),
        last_rollover_on: last_run,
        known: true,
    };
}

/// The club the manager had when `day` came, or his first one when no day is given.
fn club_held_before<'a>(game: &'a Game, day: Option<&str>) -> Option<&'a str> {
    let spells = &game.manager.career_history;
    let first = || spells.iter().min_by(|a, b| a.start_date.cmp(&b.start_date));
    // A club taken on the day itself was taken after the season ended.
    let held = day.and_then(|day| {
        spells
            .iter()
            .filter(|spell| spell.start_date.as_str() < day)
            .max_by(|a, b| a.start_date.cmp(&b.start_date))
    });
    held.or_else(first)
        .map(|spell| spell.team_id.as_str())
        .or(game.manager.team_id.as_deref())
}

/// The season of the last league edition `club` had finished by `day`.
fn season_finished_by(game: &Game, club: &str, day: &str) -> Option<u32> {
    let is_ladder = |id: &str| {
        game.competition_by_id(id)
            .is_some_and(crate::world::ladder::is_ladder_table)
    };
    game.edition_archive
        .iter()
        .filter(|edition| {
            edition.completed_on.as_str() <= day && is_ladder(&edition.competition_id)
        })
        .filter(|edition| edition.participant_ids.iter().any(|id| id == club))
        .max_by(|a, b| a.completed_on.cmp(&b.completed_on))
        .map(|edition| edition.season)
}

/// A row of the last season end: the newest day a row says its season began on, and among rows
/// that say none, as before the first season end, the latest season.
fn newest_career_row(game: &Game) -> Option<&CareerEntry> {
    let stamp = |row: &&CareerEntry| (row.season_began_on.clone(), row.season);
    game.players
        .iter()
        .flat_map(|player| &player.career)
        .max_by_key(stamp)
}
