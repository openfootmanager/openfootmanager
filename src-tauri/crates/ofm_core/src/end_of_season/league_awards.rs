use chrono::{Months, NaiveDate};
use domain::world_history::DepartedContender;
use std::collections::HashSet;

use crate::game::Game;
use crate::season_awards::final_season_awards;

/// Keeps the award winners of every league whose season the rollover ends, each under its own
/// season. Called before players age, retire and have their league stats cleared, which the awards
/// are read from. A league still being played keeps its stats and is recorded at the rollover that
/// ends it.
///
/// Both halves of a split season are leagues here, each with its own awards: this is not the list
/// prize money is paid from, which counts such a division once.
pub(super) fn record_finished_leagues(game: &mut Game, closing: &HashSet<String>) {
    let records: Vec<_> = game
        .competitions_in_play()
        .iter()
        .filter(|competition| crate::world::ladder::is_ladder_table(competition))
        .filter(|league| closing.contains(&league.id))
        .map(|league| {
            final_season_awards(game, league).winners(league.season, Some(league.id.clone()))
        })
        .collect();
    for record in records {
        game.world_history.record_season_awards(record);
    }
    forget_departed_contenders(game, closing);
}

/// Drops those who left while a league was being played once it has no more use for them: it has
/// just been recorded, has gone on to another season, or a year has passed and it never finished.
fn forget_departed_contenders(game: &mut Game, closing: &HashSet<String>) {
    let still_in_play: HashSet<(String, u32)> = game
        .competitions_in_play()
        .iter()
        .filter(|competition| !closing.contains(&competition.id))
        .map(|competition| (competition.id.clone(), competition.season))
        .collect();
    let today = game.clock.current_date.date_naive();
    let left_within_a_year = |contender: &DepartedContender| {
        NaiveDate::parse_from_str(&contender.left_on, "%Y-%m-%d")
            .ok()
            .and_then(|left_on| left_on.checked_add_months(Months::new(12)))
            .is_some_and(|expiry| today < expiry)
    };
    game.world_history.departed_contenders.retain(|contender| {
        still_in_play.contains(&(contender.competition_id.clone(), contender.season))
            && left_within_a_year(contender)
    });
}

#[cfg(test)]
mod date_tests {
    use super::{DepartedContender, HashSet, forget_departed_contenders};
    use crate::schedule::generate_league;
    use crate::test_support::game_with_user_at_user;
    use domain::player::Position;

    fn check_anniversary(departure: &str, eve: &str) {
        let mut game = game_with_user_at_user(vec![], vec![]);
        game.clock.current_date = format!("{eve}T00:00:00Z").parse().unwrap();
        let league = generate_league(
            "League",
            2024,
            &["user".into(), "away".into()],
            game.clock.get_date(),
        );
        game.world_history
            .departed_contenders
            .push(DepartedContender {
                competition_id: league.id.clone(),
                season: league.season,
                player_id: "retired".into(),
                player_name: "Pat".into(),
                date_of_birth: "1985-02-03".into(),
                position: Position::Striker,
                team_id: Some("user".into()),
                former_team_ids: vec![],
                stats: Default::default(),
                left_on: departure.into(),
                players_ahead: 0,
            });
        game.competitions.push(league);
        forget_departed_contenders(&mut game, &HashSet::new());
        assert_eq!(game.world_history.departed_contenders.len(), 1);
        game.clock.advance_days(1);
        forget_departed_contenders(&mut game, &HashSet::new());
        assert!(game.world_history.departed_contenders.is_empty());
    }

    /// Given a leap day departure from an unfinished league, when checked twelve
    /// months later, then expiry clamps to 28 February.
    #[test]
    fn a_leap_day_departure_expires_at_the_end_of_the_next_february() {
        check_anniversary("2024-02-29", "2025-02-27");
    }

    /// Given a departure before a leap year, when day 365 arrives, then a player
    /// who left on 31 March still counts until the following 31 March.
    #[test]
    fn a_march_departure_can_count_for_more_than_365_days() {
        check_anniversary("2023-03-31", "2024-03-30");
    }
}
