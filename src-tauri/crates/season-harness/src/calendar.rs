//! The generated calendar: the one question a rollover or a world build has to answer, and the
//! reload a save goes through between seasons.

use std::collections::BTreeMap;

use chrono::NaiveDate;
use domain::league::{FixtureCompetition, FixtureStatus};
use ofm_core::calendar_booking::too_close;
use ofm_core::game::Game;

/// Pairs of a club's matches still to be played that sit closer than the minimum rest.
pub fn unplayed_clashes(game: &Game) -> Vec<String> {
    let today = game.clock.current_date.date_naive();
    let mut by_club: BTreeMap<&str, Vec<(NaiveDate, &str, &str)>> = BTreeMap::new();
    for competition in &game.competitions {
        for fixture in &competition.fixtures {
            if fixture.competition == FixtureCompetition::InternationalNation
                || fixture.status != FixtureStatus::Scheduled
            {
                continue;
            }
            let Ok(date) = NaiveDate::parse_from_str(&fixture.date, "%Y-%m-%d") else {
                continue;
            };
            if date < today {
                continue;
            }
            for club in [&fixture.home_team_id, &fixture.away_team_id] {
                by_club
                    .entry(club)
                    .or_default()
                    .push((date, &competition.id, &fixture.id));
            }
        }
    }
    let mut clashes = Vec::new();
    for (club, mut rows) in by_club {
        rows.sort();
        for pair in rows.windows(2) {
            if too_close(pair[0].0.into(), pair[1].0.into()) {
                clashes.push(format!(
                    "{club}: {} {} and {} {}",
                    pair[0].1, pair[0].0, pair[1].1, pair[1].0
                ));
            }
        }
    }
    clashes
}

/// The game as a save and a load return it. It goes through the truthful form
/// (`ofm_core::wire::truthful_value`): the game's own serializer is a reader's copy, which writes
/// every player's potential as 0, and a game reloaded from that would develop every player wrongly.
pub fn reloaded(game: &Game) -> Game {
    let saved = ofm_core::wire::truthful_value(game).expect("a game serialises");
    let mut loaded: Game = serde_json::from_value(saved).expect("a saved game loads");
    // SQL keeps these outside the wire payload. Restoring only the date
    // would lose purchases made later on rollover day.
    loaded.cash_journal = game.cash_journal.clone();
    loaded.last_season_rollover_journal_len = game.last_season_rollover_journal_len;
    loaded.world_year = game.world_year.clone();
    // The save keeps these outside player JSON: his stints, with an outstanding retirement review,
    // whether he is protected from leaving, and the day he waits from.
    for (player, original) in loaded.players.iter_mut().zip(&game.players) {
        assert_eq!(player.id, original.id);
        player.season_stints.clone_from(&original.season_stints);
        player.protected_from_leaving = original.protected_from_leaving;
        player.free_since.clone_from(&original.free_since);
    }
    loaded
}
