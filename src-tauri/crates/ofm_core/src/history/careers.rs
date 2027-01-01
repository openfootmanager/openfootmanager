use super::deterministic_u32;
use super::tables::PastTable;
use crate::game::Game;
use domain::player::{CareerEntry, Player, PlayerSeasonStats, Position};
use std::collections::HashMap;

fn synthesize_player_season(
    player: &Player,
    matches_played: u32,
    season: u32,
) -> PlayerSeasonStats {
    let draw = |what: &str, modulo: u32| {
        deterministic_u32(&format!("{}/{season}/{what}", player.id), modulo)
    };
    let missed_matches = draw("missed", 8);
    let appearances = matches_played
        .saturating_sub(missed_matches)
        .max(8)
        .min(matches_played);
    let minutes_played = appearances.saturating_mul(90);
    let group_position = player.position.to_group_position();

    let (goals, assists, clean_sheets, shots, passes_completed, tackles_won, interceptions) =
        match group_position {
            Position::Goalkeeper => {
                let clean_sheets = appearances / 3 + draw("clean_sheets", 4);
                (
                    0,
                    0,
                    clean_sheets,
                    0,
                    appearances.saturating_mul(18),
                    appearances / 2,
                    appearances,
                )
            }
            Position::Defender => {
                let clean_sheets = appearances / 4 + draw("clean_sheets", 3);
                (
                    appearances / 12 + draw("goals", 3),
                    appearances / 10 + draw("assists", 3),
                    clean_sheets,
                    appearances.saturating_mul(1),
                    appearances.saturating_mul(26),
                    appearances.saturating_mul(3),
                    appearances.saturating_mul(2),
                )
            }
            Position::Midfielder => (
                appearances / 6 + draw("goals", 5),
                appearances / 5 + draw("assists", 4),
                0,
                appearances.saturating_mul(2),
                appearances.saturating_mul(32),
                appearances.saturating_mul(2),
                appearances.saturating_mul(2),
            ),
            Position::Forward => (
                appearances / 3 + draw("goals", 8),
                appearances / 7 + draw("assists", 3),
                0,
                appearances.saturating_mul(3),
                appearances.saturating_mul(18),
                appearances,
                appearances / 2,
            ),
            _ => unreachable!(),
        };

    let shots_on_target = shots.saturating_sub(shots / 3);
    let passes_attempted = passes_completed.saturating_add(appearances.saturating_mul(4));
    let fouls_committed = draw("fouls", appearances.max(1));

    // The draws are made for a season of ordinary length. The bounds only matter in a very short one.
    PlayerSeasonStats {
        appearances,
        goals: goals.min(shots_on_target),
        assists,
        clean_sheets: clean_sheets.min(appearances),
        yellow_cards: draw("yellow", 5).min(appearances),
        red_cards: draw("red", 2).min(appearances),
        // Historical counts are synthesized, but no match ratings were recorded.
        avg_rating: 0.0,
        rated_appearances: 0,
        minutes_played,
        shots,
        shots_on_target,
        passes_completed,
        passes_attempted,
        tackles_won,
        interceptions,
        fouls_committed,
    }
}

/// Youngest age at which a generated career season is recorded.
const MIN_SENIOR_CAREER_AGE: i32 = 18;

/// Adds the season to the career of every player but those whose careers arrived with the world
/// (`players_with_an_authored_career`). They get no statistics either, so no award of the season is
/// theirs.
pub(super) fn upsert_player_career(game: &mut Game, season: u32, tables: &[PastTable]) {
    let authored = &game.world_history.players_with_an_authored_career;
    let played_by_team: HashMap<&str, u32> = tables
        .iter()
        .flat_map(|table| {
            table
                .standings
                .iter()
                .map(move |standing| (standing.team_id.as_str(), table.matches_in_season))
        })
        .collect();
    let team_names: HashMap<&str, &str> = game
        .teams
        .iter()
        .map(|team| (team.id.as_str(), team.name.as_str()))
        .collect();

    for player in game.players.iter_mut() {
        if authored.contains(&player.id) {
            continue;
        }
        let Some(team_id) = player.team_id.as_deref() else {
            continue;
        };
        let Some(matches_played) = played_by_team.get(team_id).copied() else {
            continue;
        };
        // No youth teams yet, so a career starts with the season a player is a senior at
        // kick-off. `opening_player_age` measures on 1 July, the date seasons start here.
        if crate::generator::opening_player_age(&player.date_of_birth, season as i32)
            .is_some_and(|age| age < MIN_SENIOR_CAREER_AGE)
        {
            continue;
        }

        player.stats = synthesize_player_season(player, matches_played, season);
        // Seasons are generated oldest first, so each goes at the end.
        player.career.push(CareerEntry {
            season,
            team_id: team_id.to_string(),
            team_name: team_names
                .get(team_id)
                .copied()
                .unwrap_or_default()
                .to_string(),
            appearances: player.stats.appearances,
            goals: player.stats.goals,
            assists: player.stats.assists,
            // The synthesized season's minutes and rating. Its rating and potential at the end
            // stay unrecorded: the past is generated, and the player's ratings today are not
            // what they were then.
            minutes: Some(player.stats.minutes_played),
            average_rating: (player.stats.rated_appearances > 0).then_some(player.stats.avg_rating),
            ..Default::default()
        });
    }
}

pub(super) fn reset_player_stats(game: &mut Game) {
    for player in &mut game.players {
        player.reset_season_totals();
        player.league_stats_by_competition.clear();
    }
}

#[cfg(test)]
mod tests {
    use crate::game::Game;
    use crate::history::generate_past_world_history;
    use crate::history::tests::{make_game, make_player};
    use domain::player::{CareerEntry, Position};

    fn career_seasons(game: &Game, player_id: &str) -> Vec<u32> {
        game.players
            .iter()
            .find(|player| player.id == player_id)
            .expect("player")
            .career
            .iter()
            .map(|entry| entry.season)
            .collect()
    }

    /// Given a world whose past is generated
    /// When a player's generated seasons are read
    /// Then each records the synthesized minutes (90 a game) and no rating or potential: the past
    ///      is generated, not remembered
    #[test]
    fn a_generated_season_records_its_minutes_and_no_snapshot() {
        let mut game = make_game();

        generate_past_world_history(&mut game, 2032, 3);

        let seasons = &game.players[0].career;
        assert!(!seasons.is_empty(), "a generated career");
        for season in seasons {
            assert_eq!(season.minutes, Some(season.appearances * 90), "{season:?}");
            assert!(season.appearances > 0);
            assert_eq!((season.ovr, season.potential), (None, None));
        }
    }

    #[test]
    fn generated_career_starts_in_the_season_a_player_turns_eighteen() {
        let mut game = make_game();
        // 21 at the 2032 start: senior from 2029, so 2029-2031 of a 12-season backfill.
        game.players[0].date_of_birth = "2011-03-15".to_string();

        generate_past_world_history(&mut game, 2032, 12);

        assert_eq!(career_seasons(&game, "player-1"), vec![2029, 2030, 2031]);
    }

    /// Given a player who is 16 as the season of 2031 starts, with no career on record, and arrives
    ///       with statistics of 38 matches and 999 goals
    /// When that season is generated
    /// Then it isn't in his career and none of its awards is his
    #[test]
    fn underage_imported_stats_cannot_win_first_backfilled_season_awards() {
        let mut game = make_game();
        let player = &mut game.players[0];
        player.date_of_birth = "2015-03-15".to_string(); // 16 at the 2031 season start.
        player.stats.appearances = 38;
        player.stats.goals = 999;

        generate_past_world_history(&mut game, 2032, 1);

        let first_season_awards = game
            .world_history
            .season_awards
            .iter()
            .find(|awards| awards.season == 2031)
            .expect("first backfilled season awards");
        for winner in [
            &first_season_awards.golden_boot,
            &first_season_awards.most_appearances,
        ] {
            assert_ne!(winner.as_ref().expect("a winner").player_id, "player-1");
        }
        assert_eq!(career_seasons(&game, "player-1"), Vec::<u32>::new());
    }

    /// Given a player who arrives with a career, one season of it among those to come
    /// When past seasons are generated
    /// Then his career is as it was, and no award of a past season is his
    #[test]
    fn an_authored_career_is_kept_and_wins_no_past_award() {
        let mut game = make_game();
        let player = &mut game.players[0];
        player.position = Position::Striker;
        let id = player.id.clone();
        let authored = vec![CareerEntry {
            season: 2030,
            team_id: "abroad".to_string(),
            team_name: "Abroad".to_string(),
            appearances: 38,
            goals: 60,
            ..Default::default()
        }];
        player.career = authored.clone();

        generate_past_world_history(&mut game, 2032, 3);

        assert_eq!(game.players[0].career, authored);
        for awards in &game.world_history.season_awards {
            for winner in [&awards.golden_boot, &awards.most_appearances] {
                assert_ne!(winner.as_ref().expect("a winner").player_id, id);
            }
        }
    }

    #[test]
    fn a_birthday_on_the_season_start_counts_across_a_leap_year() {
        let mut game = make_game();
        // Born 1 July of a leap year: 18 on 1 July 2022 exactly. Day-of-year arithmetic
        // compares ordinal 183 (2004) with 182 (2022) and wrongly calls him 17.
        game.players[0].date_of_birth = "2004-07-01".to_string();
        // One day younger: still 17 when the 2022 season starts.
        game.players[1].date_of_birth = "2004-07-02".to_string();

        generate_past_world_history(&mut game, 2024, 3);

        assert_eq!(career_seasons(&game, "player-1"), vec![2022, 2023]);
        assert_eq!(career_seasons(&game, "player-2"), vec![2023]);
    }

    /// Given a striker of a club that played 38 matches in 2031
    /// When his season is generated
    /// Then his numbers are the ones written here: a new toolchain does not change a world's past
    #[test]
    fn a_generated_player_season_is_pinned_to_its_numbers() {
        let player = make_player("team-1", 0, Position::Striker, 80);

        let stats = super::synthesize_player_season(&player, 38, 2031);

        assert_eq!((stats.appearances, stats.goals, stats.assists), (32, 12, 4));
    }

    /// Given a club whose league has only six matches in a season
    /// When its players' past season is generated
    /// Then none of them played more than those six
    #[test]
    fn nobody_plays_more_matches_than_his_club() {
        for index in 0..4 {
            let player = make_player("team-1", index, Position::CentralMidfielder, 70);

            let stats = super::synthesize_player_season(&player, 6, 2031);

            assert_eq!(stats.appearances, 6, "{}", player.id);
        }
    }

    /// Given a league of two clubs, who meet twice a season
    /// When a past season of its keepers and strikers is generated
    /// Then no keeper has more clean sheets than matches, and no striker more goals than shots on target
    #[test]
    fn a_season_of_two_matches_has_no_impossible_figures() {
        for index in 0..20 {
            let keeper = make_player("team-1", index, Position::Goalkeeper, 70);
            let striker = make_player("team-1", index, Position::Striker, 70);

            let sheets = super::synthesize_player_season(&keeper, 2, 2031).clean_sheets;
            let season = super::synthesize_player_season(&striker, 2, 2031);

            assert!(sheets <= 2, "{}: {sheets} clean sheets", keeper.id);
            assert!(
                season.goals <= season.shots_on_target,
                "{}: {} goals from {}",
                striker.id,
                season.goals,
                season.shots_on_target
            );
        }
    }

    /// Given generated history for every position group, when stats are synthesized,
    /// then no match rating is invented.
    #[test]
    fn synthesized_player_seasons_are_unrated_in_every_position_group() {
        for position in [
            Position::Goalkeeper,
            Position::Defender,
            Position::Midfielder,
            Position::Forward,
        ] {
            let player = make_player("team-1", 0, position, 80);
            let stats = super::synthesize_player_season(&player, 38, 2031);
            assert_eq!(stats.avg_rating, 0.0);
            assert!(stats.appearances > 0);
        }
    }
}
