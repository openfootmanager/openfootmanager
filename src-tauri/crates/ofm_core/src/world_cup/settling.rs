//! Playing out a qualifying campaign at a season end that comes before its last days.

use super::{
    is_world_cup_playoff, is_world_cup_qualifying, process_world_cup_fixtures_due,
    process_world_cup_fixtures_due_with_history, qualified_field_from_game,
};
use crate::game::Game;
use domain::date::Day;
use domain::league::FixtureStatus;
use domain::player::{Injury, Player};
use std::collections::BTreeSet;

/// What a national match changes in a player.
pub(super) struct PlayerState {
    condition: u8,
    fitness: u8,
    morale: u8,
    injury: Option<Injury>,
}

fn states_of(players: &[Player]) -> Vec<PlayerState> {
    players
        .iter()
        .map(|player| PlayerState {
            condition: player.condition,
            fitness: player.fitness,
            morale: player.morale,
            injury: player.injury.clone(),
        })
        .collect()
}

fn put_back(players: &mut [Player], states: Vec<PlayerState>) {
    for (player, state) in players.iter_mut().zip(states) {
        player.condition = state.condition;
        player.fitness = state.fitness;
        player.morale = state.morale;
        player.injury = state.injury;
    }
}

/// Keeps in `before_their_day` the players as they are now when `date` is the first after today.
fn keep_players_before(date: &str, game: &Game, before_their_day: &mut Option<Vec<PlayerState>>) {
    let today = game.clock.today();
    if before_their_day.is_none() && Day::parse_lenient(date).is_some_and(|day| day > today) {
        *before_their_day = Some(states_of(&game.players));
    }
}

/// Plays the fixtures of a campaign's first half still scheduled at the season end in its middle:
/// those dated before `next_window`, the new season's first. Dragged into that season, they would
/// double-book nations on its opening window. As in [`field_of_outstanding_qualifying`], those whose
/// day has not come leave no mark on the players once all are played.
pub(super) fn settle_first_half(
    game: &mut Game,
    next_window: &str,
    published: &BTreeSet<(String, String)>,
) {
    let mut dates: Vec<String> = game
        .competitions
        .iter()
        .filter(|competition| is_world_cup_qualifying(competition))
        .flat_map(|competition| competition.fixtures.iter())
        .filter(|fixture| {
            fixture.status == FixtureStatus::Scheduled && fixture.date.as_str() < next_window
        })
        .map(|fixture| fixture.date.clone())
        .collect();
    dates.sort();
    dates.dedup();
    let mut before_their_day = None;
    for date in dates {
        keep_players_before(&date, game, &mut before_their_day);
        process_world_cup_fixtures_due_with_history(game, &date, Some(published));
    }
    if let Some(states) = before_their_day {
        put_back(&mut game.players, states);
    }
}

/// The qualified field (nation codes) of a campaign played out today, or `None` without one.
///
/// Matches whose day has not come leave no mark on the players, who have yet to play them. They
/// carry their wear from one of these matches to the next all the same, and lose it only once the
/// field is known: an injury changes who is fielded next, and with it the field a save gives.
pub(crate) fn field_of_outstanding_qualifying(
    game: &mut Game,
    field_size: usize,
    host_code: Option<&str>,
) -> Option<Vec<String>> {
    let before_their_day = settle_outstanding_qualifying(game);
    // A playoff with no bracket of its own has no day either, and is played here.
    let states = before_their_day.unwrap_or_else(|| states_of(&game.players));
    let field = qualified_field_from_game(game, field_size, host_code);
    put_back(&mut game.players, states);
    field
}

/// Fast-forward every World Cup qualifying and playoff fixture still scheduled
/// when the cup-summer rollover arrives. Club seasons can finish in mid-May,
/// before the campaign's June dates play out, and the finals field must be
/// derived from a *finished* campaign. So the outstanding international dates
/// are settled here, through the ordinary fixture processor (results, group
/// tables, the playoff bracket, rankings, and news all land as if those days
/// had been played), rather than dropped with the retired competitions.
///
/// Runs to a fixpoint because settling can itself add fixtures: completing the
/// groups stages the playoff, and completing its preliminaries seeds the
/// finals.
///
/// Returns the players as they were before the first match dated after today, if there was one.
pub(super) fn settle_outstanding_qualifying(game: &mut Game) -> Option<Vec<PlayerState>> {
    let mut before_their_day = None;
    // Each pass drains one generation of fixtures (the groups, then the
    // playoff preliminaries its completion stages, then the finals), so four
    // passes always reach quiescence; the bound is just a hard stop.
    for _ in 0..4 {
        let mut dates: Vec<String> = game
            .competitions
            .iter()
            .filter(|competition| {
                is_world_cup_qualifying(competition) || is_world_cup_playoff(competition)
            })
            .flat_map(|competition| competition.fixtures.iter())
            .filter(|fixture| fixture.status == FixtureStatus::Scheduled)
            .map(|fixture| fixture.date.clone())
            .collect();
        if dates.is_empty() {
            break;
        }
        dates.sort();
        dates.dedup();
        for date in dates {
            keep_players_before(&date, game, &mut before_their_day);
            process_world_cup_fixtures_due(game, &date);
        }
    }
    before_their_day
}
