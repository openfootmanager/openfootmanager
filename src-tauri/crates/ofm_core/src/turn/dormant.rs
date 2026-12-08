//! Tiered simulation: competitions outside the player's active scope are
//! "dormant" and resolved by scoreline only — no minute-by-minute events,
//! player match stats, morale, stamina, or news. This keeps the wider world
//! moving cheaply while the player's region is simulated in full.

use std::collections::HashMap;

use crate::game::Game;
use domain::league::{ExpectedPoints, FixtureStatus, League};

/// Plays today's fixtures of every competition outside the active scope by scoreline, and has
/// the boards of both sides of each league match judge it as an engine-played one is judged: by
/// what each side took against what it was expected to take at kick-off (#1509). The expectation
/// is frozen before the match is settled, from the clubs as they can line up today and the
/// scoreline model.
pub(super) fn play_dormant_tier(game: &mut Game, today: &str) {
    let dormant_competitions = super::dormant_competition_indices_due_today(game, today);
    if dormant_competitions.is_empty() {
        return;
    }
    // Found once for the whole dormant tier, for every club playing in it today: a scoreline
    // moves no player.
    let clubs_playing: Vec<String> = dormant_competitions
        .iter()
        .flat_map(|&index| due_today(&game.competitions[index], today))
        .flat_map(|fixture| [fixture.home_team_id.clone(), fixture.away_team_id.clone()])
        .collect();
    // Every club's players, grouped once for both the scorelines and the boards' expectations.
    let (strengths, expected) = {
        let squads = crate::match_day_eligibility::players_by_club(&game.players);
        let strengths = crate::catchup::club_strengths_among(
            game,
            clubs_playing.iter().map(String::as_str),
            &squads,
        );
        let expected = kick_off_expectations(game, &dormant_competitions, today, &squads);
        (strengths, expected)
    };
    let mut board_steps = crate::board_judgement::BoardSteps::default();
    for &competition_index in &dormant_competitions {
        board_steps.extend(simulate_dormant_competition_day(
            &mut game.competitions[competition_index],
            game.seed,
            &strengths,
            today,
            |fixture_id| {
                expected
                    .get(&(competition_index, fixture_id.to_string()))
                    .cloned()
            },
        ));
    }
    board_steps.apply(game);
}

fn due_today<'a>(
    competition: &'a League,
    today: &'a str,
) -> impl Iterator<Item = &'a domain::league::Fixture> {
    competition
        .fixtures
        .iter()
        .filter(move |fixture| fixture.date == today && fixture.status == FixtureStatus::Scheduled)
}

/// What each side of every league fixture due today in `competitions` is expected to take, keyed
/// by the competition's index and the fixture's id. A fixture that does not count for the table,
/// or a side that cannot field eleven, has none.
fn kick_off_expectations(
    game: &Game,
    competitions: &[usize],
    today: &str,
    squads: &HashMap<&str, Vec<&domain::player::Player>>,
) -> HashMap<(usize, String), ExpectedPoints> {
    let squad = |club: &str| squads.get(club).map_or(&[][..], Vec::as_slice);
    let mut expected = HashMap::new();
    for &competition_index in competitions {
        let league = &game.competitions[competition_index];
        for fixture in due_today(league, today) {
            let sides = (squad(&fixture.home_team_id), squad(&fixture.away_team_id));
            if let Some(points) =
                crate::board_judgement::expected_for_fixture(game, league, fixture, sides)
            {
                expected.insert((competition_index, fixture.id.clone()), points);
            }
        }
    }
    expected
}

/// Resolve every fixture due `today` in the dormant `competition` with a scoreline-only model:
/// update the fixture result and league standings, and advance any group/knockout progression —
/// but skip the expensive per-player post-match work that the full engine path does.
/// `strengths` holds every club playing today, as `catchup::club_strengths` finds them; a club
/// missing from it is rated neutral.
/// `expected_at_kick_off` gives what each side of a fixture, by its id, was expected to take at
/// kick-off; the result keeps it. Returns how the boards the day's results are judged for move,
/// in the order the fixtures were settled, for the caller to apply.
pub(super) fn simulate_dormant_competition_day(
    competition: &mut League,
    seed: u64,
    strengths: &HashMap<String, f64>,
    today: &str,
    expected_at_kick_off: impl Fn(&str) -> Option<ExpectedPoints>,
) -> crate::board_judgement::BoardSteps {
    let mut board_steps = crate::board_judgement::BoardSteps::default();
    let due: Vec<usize> = competition
        .fixtures
        .iter()
        .enumerate()
        .filter(|(_, fixture)| fixture.date == today && fixture.status == FixtureStatus::Scheduled)
        .map(|(index, _)| index)
        .collect();

    for fixture_index in due {
        // A stream per fixture, keyed by the competition and the two clubs: fixtures are not
        // played in any order a save is bound to keep.
        let fixture = &competition.fixtures[fixture_index];
        let tag = format!(
            "dormant/{}/{}/{}",
            competition.id, fixture.home_team_id, fixture.away_team_id
        );
        let mut rng = crate::seed::rng_for_seed(seed, &tag, today);
        let expected = expected_at_kick_off(&fixture.id);
        if let Some(steps) = crate::catchup::resolve_fixture_with_strengths(
            competition,
            fixture_index,
            |team_id| crate::catchup::strength_in(strengths, team_id),
            expected,
            &mut rng,
        ) {
            board_steps.extend(steps);
        }
    }
    board_steps
}

#[cfg(test)]
mod judged_tests {
    use super::play_dormant_tier;
    use crate::board_expectations::match_expected_points;
    use crate::club_rating::{Availability, club_ovr};
    use crate::game::Game;
    use crate::test_support::{club_in_442, game_with_user_at_user, natural_eleven};
    use chrono::{TimeZone, Utc};
    use domain::board::Settlement;
    use domain::league::{ExpectedPoints, FixtureStatus};
    use domain::manager::Manager;

    /// The user at "user", outside the league; AI managers in charge of "a" (rated 80) and "b"
    /// (rated 50), each on an open stint with the board at 50. Their league is outside the
    /// career's active scope, its double round robin unplayed.
    fn dormant_league_of_two_ai_clubs() -> Game {
        let teams = ["user", "a", "b"].into_iter().map(club_in_442).collect();
        let players = [("a", 80), ("b", 50)]
            .into_iter()
            .flat_map(|(club, rating)| natural_eleven(&format!("{club}-p"), club, rating))
            .collect();
        let mut game = game_with_user_at_user(teams, players);
        for club in ["a", "b"] {
            let mut manager = Manager::new(
                format!("{club}-manager"),
                "AI".into(),
                "Manager".into(),
                "1975-01-01".into(),
                "England".into(),
            );
            manager.hire(club.to_string());
            manager.satisfaction = 50;
            game.managers.push(manager);
            if let Some(team) = game.teams.iter_mut().find(|team| team.id == club) {
                team.manager_id = Some(format!("{club}-manager"));
            }
            crate::board_state::open_stint(
                &mut game,
                &format!("{club}-manager"),
                club,
                "2026-07-01",
            );
        }
        let start = Utc.with_ymd_and_hms(2026, 9, 12, 12, 0, 0).unwrap();
        game.competitions.push(crate::schedule::generate_league(
            "Dormant League",
            2026,
            &["a".to_string(), "b".to_string()],
            start,
        ));
        game.active_competition_ids = vec!["another-competition".to_string()];
        game
    }

    fn satisfaction_of(game: &Game, manager_id: &str) -> u8 {
        game.managers
            .iter()
            .find(|manager| manager.id == manager_id)
            .map(|manager| manager.satisfaction)
            .expect("the manager")
    }

    fn league_points(scored: u8, conceded: u8) -> f64 {
        f64::from(domain::league::league_points(scored, conceded))
    }

    /// Given a league outside the career's active scope, between two AI clubs 30 Club OVR points
    ///       apart, each with a manager on an open stint and the board at 50
    /// When the dormant tier plays its first match day
    /// Then the result keeps what each side was expected to take at kick-off by the scoreline
    ///      model, not the match engine's, and each board moves by its side's points against that
    ///      expectation, as an engine-played match moves it (at this gap no result leaves either
    ///      board where it was)
    #[test]
    fn a_dormant_league_match_is_judged_against_the_scoreline_expectation_it_kicked_off_with() {
        let mut game = dormant_league_of_two_ai_clubs();
        let first = game.competitions[0]
            .fixtures
            .iter()
            .min_by(|left, right| left.date.cmp(&right.date))
            .expect("a fixture")
            .clone();
        let ovr = |club: &str| club_ovr(&game, club, Availability::Today).expect("rated");
        let (home_ovr, away_ovr) = (ovr(&first.home_team_id), ovr(&first.away_team_id));
        let stint = |club: &str| {
            crate::board_state::open_stint_id(&game.board, &format!("{club}-manager"), club)
        };
        let (home, away) = match_expected_points(home_ovr, away_ovr, Settlement::Scoreline);
        let engine = match_expected_points(home_ovr, away_ovr, Settlement::MatchEngine);
        assert!(
            (home - engine.0).abs() > 0.1,
            "the two sets must differ here"
        );
        let expected = ExpectedPoints {
            home,
            away,
            home_stint: stint(&first.home_team_id),
            away_stint: stint(&first.away_team_id),
        };

        play_dormant_tier(&mut game, &first.date);

        let played = game.competitions[0]
            .fixtures
            .iter()
            .find(|fixture| fixture.id == first.id)
            .expect("the fixture");
        assert_eq!(played.status, FixtureStatus::Completed);
        let result = played.result.as_ref().expect("a result");
        assert_eq!(result.expected_points.as_ref(), Some(&expected));
        let (home_goals, away_goals) = (result.home_goals, result.away_goals);
        let moved = |taken: f64, expected: f64| {
            (50.0 + (1.25 * (taken - expected)).round()).clamp(0.0, 100.0) as u8
        };
        let home_after = moved(league_points(home_goals, away_goals), home);
        let away_after = moved(league_points(away_goals, home_goals), away);
        assert_ne!((home_after, away_after), (50, 50));
        assert_eq!(
            (
                satisfaction_of(&game, &format!("{}-manager", first.home_team_id)),
                satisfaction_of(&game, &format!("{}-manager", first.away_team_id)),
            ),
            (home_after, away_after),
            "{home_goals}-{away_goals}"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::simulate_dormant_competition_day;
    use crate::clock::GameClock;
    use crate::game::Game;
    use chrono::{TimeZone, Utc};
    use domain::league::{
        Fixture, FixtureCompetition, FixtureStatus, KnockoutRoundState, League, StandingEntry,
    };
    use domain::manager::Manager;
    use domain::player::{Player, PlayerAttributes, Position};
    use domain::team::Team;

    fn make_team(id: &str) -> Team {
        Team::new(
            id.to_string(),
            format!("{id} FC"),
            id.to_uppercase(),
            "England".to_string(),
            "Town".to_string(),
            "Ground".to_string(),
            20_000,
        )
    }

    fn make_dormant_game(today: &str) -> Game {
        let clock = GameClock::new(Utc.with_ymd_and_hms(2030, 8, 10, 12, 0, 0).unwrap());
        let manager = Manager::new(
            "mgr".to_string(),
            "A".to_string(),
            "B".to_string(),
            "1980-01-01".to_string(),
            "England".to_string(),
        );
        let mut game = Game::new(
            clock,
            manager,
            vec![make_team("home"), make_team("away")],
            vec![],
            vec![],
            vec![],
        );
        game.competitions = vec![League {
            id: "dormant-league".to_string(),
            name: "Dormant League".to_string(),
            season: 2030,
            fixtures: vec![Fixture {
                postponement: None,
                id: "fix-1".to_string(),
                competition_id: "dormant-league".to_string(),
                matchday: 1,
                date: today.to_string(),
                home_team_id: "home".to_string(),
                away_team_id: "away".to_string(),
                competition: FixtureCompetition::League,
                status: FixtureStatus::Scheduled,
                result: None,
            }],
            standings: vec![
                StandingEntry::new("home".to_string()),
                StandingEntry::new("away".to_string()),
            ],
            ..League::default()
        }];
        game
    }

    fn play_day(game: &mut Game, today: &str) {
        let strengths =
            crate::catchup::club_strengths(game, game.teams.iter().map(|team| team.id.as_str()));
        simulate_dormant_competition_day(
            &mut game.competitions[0],
            game.seed,
            &strengths,
            today,
            |_| None,
        );
    }

    fn player(id: &str, team_id: &str, ovr: u8) -> Player {
        let level = 60;
        let mut player = Player::new(
            id.to_string(),
            id.to_string(),
            id.to_string(),
            "2000-01-01".to_string(),
            "England".to_string(),
            Position::Midfielder,
            PlayerAttributes {
                pace: level,
                stamina: level,
                strength: level,
                agility: level,
                passing: level,
                shooting: level,
                tackling: level,
                dribbling: level,
                defending: level,
                positioning: level,
                vision: level,
                decisions: level,
                composure: level,
                aggression: level,
                teamwork: level,
                leadership: level,
                handling: level,
                reflexes: level,
                aerial: level,
            },
        );
        player.team_id = Some(team_id.to_string());
        player.ovr = ovr;
        player
    }

    /// Two fixtures on one dormant day: a strong home side against a weak one that has a player
    /// on loan from it, and a club with nobody on its books against a mid-table side.
    fn two_fixture_dormant_game(today: &str) -> Game {
        let mut game = make_dormant_game(today);
        game.teams.push(make_team("empty"));
        game.teams.push(make_team("middle"));
        for i in 0..14 {
            game.players.push(player(&format!("home{i}"), "home", 80));
            game.players
                .push(player(&format!("middle{i}"), "middle", 65));
        }
        for i in 0..6 {
            game.players.push(player(&format!("away{i}"), "away", 45));
        }
        let mut loanee = player("loanee", "away", 90);
        loanee.active_loan = Some(domain::player::ActiveLoan {
            parent_team_id: "home".to_string(),
            loan_team_id: "away".to_string(),
            start_date: "2030-07-01".to_string(),
            end_date: "2031-06-30".to_string(),
            wage_contribution_pct: 100,
            buy_option_fee: None,
            loan_start_minutes: 0,
            loan_start_appearances: 0,
            development_reported_minutes: 0,
            development_reported_appearances: 0,
        });
        game.players.push(loanee);
        let competition = &mut game.competitions[0];
        let mut second = competition.fixtures[0].clone();
        second.id = "fix-2".to_string();
        second.home_team_id = "empty".to_string();
        second.away_team_id = "middle".to_string();
        competition.fixtures.push(second);
        competition
            .standings
            .push(StandingEntry::new("empty".to_string()));
        competition
            .standings
            .push(StandingEntry::new("middle".to_string()));
        game
    }

    /// Given a dormant day whose clubs have players (one of them on loan) and one club with nobody
    /// on its books, when the day is played from strengths found once for the day, then every
    /// fixture and table entry is what rating each club afresh for its fixture gives, seed after
    /// seed.
    #[test]
    fn a_dormant_day_from_strengths_found_once_settles_as_rating_each_fixture_does() {
        let today = "2030-08-10";
        for seed in 0..40 {
            let mut grouped = two_fixture_dormant_game(today);
            grouped.seed = seed;
            let mut scanned = grouped.clone();

            play_day(&mut grouped, today);
            for fixture_index in 0..2 {
                let fixture = &scanned.competitions[0].fixtures[fixture_index];
                let tag = format!(
                    "dormant/{}/{}/{}",
                    scanned.competitions[0].id, fixture.home_team_id, fixture.away_team_id
                );
                let mut rng = scanned.rng_for(&tag, today);
                let rated = scanned.clone();
                let _ = crate::catchup::resolve_fixture_with_strengths(
                    &mut scanned.competitions[0],
                    fixture_index,
                    |team_id| crate::catchup::club_strength(&rated, team_id, None),
                    None,
                    &mut rng,
                );
            }

            assert_eq!(
                format!("{:?}", grouped.competitions[0].fixtures),
                format!("{:?}", scanned.competitions[0].fixtures),
                "seed {seed}"
            );
            assert_eq!(
                format!("{:?}", grouped.competitions[0].standings),
                format!("{:?}", scanned.competitions[0].standings),
                "seed {seed}"
            );
        }
    }

    #[test]
    fn dormant_competition_day_plays_due_fixtures_and_updates_standings() {
        let today = "2030-08-10";
        let mut game = make_dormant_game(today);

        play_day(&mut game, today);

        let competition = &game.competitions[0];
        let fixture = &competition.fixtures[0];
        assert_eq!(fixture.status, FixtureStatus::Completed);
        let result = fixture
            .result
            .as_ref()
            .expect("fixture should have a result");
        // Cheap path: scoreline only, no per-minute report.
        assert!(result.report.is_none());
        assert!(result.home_scorers.is_empty());

        // Both clubs recorded exactly one played match in the standings.
        let total_played: u32 = competition.standings.iter().map(|entry| entry.played).sum();
        assert_eq!(total_played, 2);
    }

    #[test]
    fn dormant_knockout_draw_is_settled_by_shootout() {
        // Regression: a level knockout tie used to persist with no shootout
        // score, so advance_knockout_competition_round always sent the home
        // side through. Scan seeds until the scoreline model produces a draw
        // and assert the shootout decided it.
        let today = "2030-08-10";
        let mut saw_draw = false;
        for seed in 0..500 {
            let mut game = make_dormant_game(today);
            let competition = &mut game.competitions[0];
            competition.fixtures[0].competition = FixtureCompetition::Cup;
            competition.knockout_rounds = vec![KnockoutRoundState {
                id: "round-1".to_string(),
                name: "Final".to_string(),
                fixture_ids: vec!["fix-1".to_string()],
                bye_team_ids: Vec::new(),
                completed: false,
            }];
            game.seed = seed;

            play_day(&mut game, today);

            let result = game.competitions[0].fixtures[0]
                .result
                .as_ref()
                .expect("fixture should have a result");
            if result.home_goals == result.away_goals {
                saw_draw = true;
                let home_pens = result.home_penalties.expect("level knockout needs pens");
                let away_pens = result.away_penalties.expect("level knockout needs pens");
                assert_ne!(
                    home_pens, away_pens,
                    "shootout must have a winner (seed {seed})"
                );
                break;
            }
            assert!(
                result.home_penalties.is_none() && result.away_penalties.is_none(),
                "decisive results must not carry a shootout (seed {seed})"
            );
        }
        assert!(
            saw_draw,
            "expected at least one drawn knockout in 500 seeds"
        );
    }

    #[test]
    fn dormant_competition_day_ignores_fixtures_on_other_dates() {
        let mut game = make_dormant_game("2030-08-10");

        play_day(&mut game, "2030-08-11");

        assert_eq!(
            game.competitions[0].fixtures[0].status,
            FixtureStatus::Scheduled
        );
    }
}
