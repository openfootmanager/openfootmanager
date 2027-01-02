//! Starting a career: putting the player's manager in charge of a club.
//!
//! Whatever door the player comes through — the app, or an agent playing over
//! MCP — choosing a club is the same sequence of game rules, so it lives here,
//! once, and the callers are thin adapters over it.

mod bootstrap;
mod missed_days;
#[cfg(test)]
mod tests;

use domain::league::FixtureStatus;
use domain::stats::StatsState;

use crate::catchup::is_national_team_competition;
use crate::contracts::{
    club_season_anchors, record_opening_contracts, refresh_market_values_on_update_day,
    remember_authored_values,
};
use crate::game::Game;
use crate::player_identity::{rate_unrated_players, upgrade_game_player_identities};
use crate::turn::missed_days::{Mode, Progress};
use crate::turn::settle_the_new_days_loans;
use crate::world::{
    ensure_multi_competition_foundations, rebuild_competitions_for_management_date,
    resolve_simulation_scope, team_season_anchor,
};

use bootstrap::takeover_club;
use missed_days::play_missed_days;
pub(crate) use missed_days::settle_calendar_from;

/// How long after the season's start a [`StartPhase::MidSeason`] career opens.
pub const MID_SEASON_DAYS: i64 = 120;

/// Where in its season a career opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartPhase {
    SeasonStart,
    MidSeason,
}

impl StartPhase {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "seasonStart" => Some(Self::SeasonStart),
            "midSeason" => Some(Self::MidSeason),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::SeasonStart => "seasonStart",
            Self::MidSeason => "midSeason",
        }
    }
}

pub fn start_phase_for_game(game: &Game) -> StartPhase {
    if game.clock.current_date > game.clock.start_date {
        StartPhase::MidSeason
    } else {
        StartPhase::SeasonStart
    }
}

/// Whether a club match has already been played in this world, as in one exported from a career.
/// The worlds the game builds, and those of a package, hold only a calendar.
fn holds_results(game: &Game) -> bool {
    game.competitions_in_play()
        .iter()
        .filter(|competition| !is_national_team_competition(competition))
        .flat_map(|competition| &competition.fixtures)
        .any(|fixture| fixture.status == FixtureStatus::Completed)
}

/// When the player picks `SeasonStart` for a southern-hemisphere (or other
/// non-August-start) club, align the game clock to that club's actual season-start
/// date and rebuild competitions from that anchor, so the player arrives at the
/// beginning of their season, not in July.
///
/// A world that holds results stays on its own date: going back would play its matches again, and
/// count them twice in the statistics it came with.
fn align_clock_to_club_season(game: &mut Game, team_id: &str) {
    if !holds_results(game)
        && start_phase_for_game(game) == StartPhase::SeasonStart
        && let Some(actual_start) = team_season_anchor(game, team_id)
        && actual_start < game.clock.now()
    {
        game.clock.current_date = actual_start;
        game.clock.start_date = actual_start;
        rebuild_competitions_for_management_date(game, actual_start.day());
        game.national_teams.clear();
        // Noted on the date the world was built on, which is after the one the career opens on.
        for player in &mut game.players {
            player.free_since = None;
        }
        ensure_multi_competition_foundations(game);
        // The spells and stints opened on the date the world was built on would start after the
        // career opens.
        crate::ai_hiring::date_appointments_by_today(game);
        crate::board_state::reconcile_open_stints(game);
    }
}

/// Settle the date a career opens on, then give every contract that has no start the
/// day it began, measured against that date.
///
/// `align_clock_to` is the club whose season the clock is pulled back to, for the
/// paths that do that. The order is the point and lives here so it is written once:
/// every club's season anchor is read *first*, because Brazil's is worked out from
/// the clock's year and reading it after the clock has moved lands a year early;
/// the clock is then moved; and starts are stamped last, against the date the career
/// really opens on, so none can land after it.
pub(crate) fn date_opening_contracts(game: &mut Game, align_clock_to: Option<&str>) {
    let club_anchors = club_season_anchors(game);
    if let Some(team_id) = align_clock_to {
        align_clock_to_club_season(game, team_id);
    }
    record_opening_contracts(game, &club_anchors);
}

/// The first payday pays the home matches of the week behind it, which can reach back before the day
/// the career opens. No money moves for those: a club's cash is what it has on the opening day.
fn pay_gates_from_the_opening(game: &mut Game) {
    if game.gate_settled_from.is_none() {
        game.gate_settled_from = Some(game.clock.today().to_iso());
    }
}

/// What the player asked to follow, on top of the chosen club's own
/// region and competitions. Omitting both lists accepts the world's choices.
#[derive(Debug, Clone, Default)]
pub struct CareerScope {
    pub regions: Option<Vec<String>>,
    pub competitions: Option<Vec<String>>,
}

/// Put the player's manager in charge of `team_id` and open the career.
///
/// This is the one way a club is chosen. The app and an agent playing over MCP
/// both call it, so the world they arrive at cannot differ by the door they came
/// through. In order:
///
/// 1. a club that does not exist is refused, before anything has moved, so an
///    error leaves the game as it was;
/// 2. the pyramid is built if the world has none;
/// 3. the date the career opens on is settled, and every contract dated against it
///    ([`date_opening_contracts`] — it reads each club's season anchor *before* the
///    clock moves, which is the reason this ordering is written once);
/// 4. what the career follows is resolved for the club and what was asked for;
/// 5. a vacant club that never had a manager gets one, and the club matches dated before the
///    opening are played ([`play_missed_days`]), the chosen club's by its own manager. In a world
///    that already holds results its players have lived those days, so only the matches are played;
/// 6. the clubs' managers are given the seasons the world was built with
///    (`history::credit_managers_with_the_past`), and the player takes the club
///    ([`take_charge_of_club`]);
/// 7. player positions are made granular, so they are right now rather than after
///    the first save and reload, players without a rating get theirs, and an author's prices are
///    then noted against what the players are worth ([`settle_opening_values`]);
/// 8. the loans that end on the opening day end, and the loan reports due on it are made
///    ([`settle_the_new_days_loans`]): no day has arrived to do it. After the ratings, which a buy
///    option and the player's eleven go by, and before the board looks at the squad;
/// 9. the world's yearly work is set to follow the club's country
///    ([`crate::end_of_season::WorldYear`]).
///
/// `game` is changed in place; on an error after step 1 it may be partly changed,
/// so callers pass a copy and keep the original until this returns `Ok`.
pub fn begin_career(
    game: &mut Game,
    team_id: &str,
    scope: CareerScope,
    stats_state: StatsState,
) -> Result<StatsState, String> {
    begin_career_with_progress(game, team_id, scope, stats_state, &mut |_| {})
}

/// [`begin_career`], telling `on_progress` of each missed day as it is played. It is never told
/// anything when the career missed no match.
pub fn begin_career_with_progress(
    game: &mut Game,
    team_id: &str,
    scope: CareerScope,
    stats_state: StatsState,
    on_progress: &mut impl FnMut(Progress),
) -> Result<StatsState, String> {
    begin_career_spending_missed_days(game, team_id, scope, stats_state, |game, stats_state| {
        let mode = if holds_results(game) {
            Mode::MatchesOnly
        } else {
            Mode::CareerStart
        };
        play_missed_days(game, stats_state, mode, on_progress)
    })
}

/// Begins the career on a copy of the game that is only asked what the board of `team_id` wants
/// (`board_preview`), by the steps of [`begin_career`] with no match played
/// ([`missed_days::count_missed_days_as_played`]). `None` when no career can begin there, or when
/// what the board would ask may turn on the missed matches themselves.
pub(crate) fn begin_career_without_playing(game: &mut Game, team_id: &str) -> Option<()> {
    let mut board_is_certain = true;
    begin_career_spending_missed_days(
        game,
        team_id,
        CareerScope::default(),
        StatsState::default(),
        |game, stats_state| {
            board_is_certain = missed_days::count_missed_days_as_played(game, team_id);
            stats_state
        },
    )
    .ok()?;
    board_is_certain.then_some(())
}

/// The one ordering of a career's start, whatever is done with the days it missed: see
/// [`begin_career`].
fn begin_career_spending_missed_days(
    game: &mut Game,
    team_id: &str,
    scope: CareerScope,
    stats_state: StatsState,
    spend_missed_days: impl FnOnce(&mut Game, StatsState) -> StatsState,
) -> Result<StatsState, String> {
    if !game.teams.iter().any(|team| team.id == team_id) {
        return Err("be.error.teamNotFound".to_string());
    }

    // Use the choices shown before the clock moves and the club calendar can be rebuilt.
    // A submitted list, even an empty one, replaces the suggestions.
    let scope = if scope.regions.is_none() && scope.competitions.is_none() {
        CareerScope {
            regions: Some(game.followed_region_ids.clone()),
            competitions: Some(game.followed_competition_ids.clone()),
        }
    } else {
        scope
    };
    ensure_multi_competition_foundations(game);
    date_opening_contracts(game, Some(team_id));
    let opening = game.clock.current_date;
    pay_gates_from_the_opening(game);
    crate::without_a_club::note_who_is_free(game);

    let (regions, competitions) =
        resolve_simulation_scope(game, team_id, scope.regions, scope.competitions)?;
    game.followed_region_ids = regions;
    game.followed_competition_ids = competitions;

    crate::ai_hiring::seed_ai_managers(game);
    let stats_state = spend_missed_days(game, stats_state);
    crate::history::credit_managers_with_the_past(game);
    let stats_state = take_charge_of_club(game, team_id, stats_state)?;

    // Contract starts were stamped against `opening`. The clock may move on from
    // it, never back: a start stamped against a later date could land after it.
    debug_assert!(
        game.clock.current_date >= opening,
        "the career start moved the clock back after contracts were dated"
    );

    settle_opening_values(game);
    settle_the_new_days_loans(game);
    // The career's opening is the board's: a game put together from a world without the world
    // build's last steps (the season harness's) has no forecast or mandate yet, and an edition
    // already under way would otherwise never get one. After a world build this issues only the
    // player's contract for the matches left of such an edition.
    crate::board_expectations::issue_missing_forecasts(game);
    crate::board_expectations::issue_opening_mandates(game);
    crate::end_of_season::open_world_year(game);
    Ok(stats_state)
}

/// Opens an exported world for the manager who already has a career in it, at a club or out of work.
///
/// No club is chosen, so [`begin_career`] has no part in it: the clock stays where the world put it,
/// and its players are as of that day, so only the matches left unplayed before it are played.
pub fn resume_career(game: &mut Game, stats_state: StatsState) -> StatsState {
    date_opening_contracts(game, None);
    pay_gates_from_the_opening(game);
    crate::without_a_club::note_who_is_free(game);
    crate::ai_hiring::seed_ai_managers(game);
    let stats_state = play_missed_days(game, stats_state, Mode::MatchesOnly, &mut |_| {});
    crate::history::credit_managers_with_the_past(game);
    settle_opening_values(game);
    crate::season_context::refresh_game_context(game);
    settle_the_new_days_loans(game);
    crate::transfers::seed_opening_ai_loan_market(game);
    crate::end_of_season::open_world_year(game);
    stats_state
}

/// Settles what the players are worth as the career opens. Positions come first, then the ratings a
/// world file left out: a position decides a rating, and a rating a worth.
fn settle_opening_values(game: &mut Game) {
    upgrade_game_player_identities(game);
    rate_unrated_players(game);
    remember_authored_values(game);
    // A world prices its players by their year of birth, and a career mostly opens on 1 July.
    refresh_market_values_on_update_day(game);
}

/// The manager takes the club, and the club becomes the player's blank slate.
fn take_charge_of_club(
    game: &mut Game,
    team_id: &str,
    stats_state: StatsState,
) -> Result<StatsState, String> {
    let stats_state = takeover_club(game, team_id, stats_state)?;

    // World generation has already equipped every club for AI management.
    // At career selection the chosen club becomes the player's blank slate;
    // rivals keep the identity the generator gave them.
    if let Some(team) = game.teams.iter_mut().find(|team| team.id == team_id) {
        team.tactics_phase = domain::team::TacticsPhaseSettings::default();
        team.player_roles.clear();
    }

    crate::transfers::seed_opening_ai_loan_market(game);
    Ok(stats_state)
}
