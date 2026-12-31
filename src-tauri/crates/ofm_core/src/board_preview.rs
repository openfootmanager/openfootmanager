//! What a club's board would ask of the user, shown before the user takes the club (#1526): in a
//! job offer, and on the team-selection screen.
//!
//! The preview is the real appointment, made on a copy of the game that is then thrown away, and
//! read by the projection the manager in post reads (`board_view`). No board rule is worked out
//! here, so the preview cannot promise something else than the board then asks: the clock set back
//! to the club's season, the previous manager leaving and the contract for the matches left all
//! happen on the copy exactly as they would in the game. The random draws happen there too, and
//! cost the game nothing: each one is made from the game's seed, the day and what it is for
//! (`seed`), never from a generator that a draw moves on.
//!
//! Each function takes the copy by value: the caller cannot hand over the game itself.

use domain::stats::StatsState;
use serde::Serialize;
use ts_rs::TS;

use crate::board_view::{BoardExpectationView, board_expectation};
use crate::career::{CareerScope, begin_career};
use crate::career_stage::{CareerStage, career_stage};
use crate::game::{Game, ObjectiveType};

/// What the board would ask of the user from the day the club is theirs.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct BoardPreview {
    pub expectation: BoardExpectationView,
    /// The share of the wage budget the board would have the wages kept within, in percent: asked
    /// apart from the season's target. `None` when it would set none.
    pub wage_budget_percent: Option<u32>,
}

/// What the board of `team_id` would ask if the user took the job there today, by accepting its
/// offer or by applying. `None` when the job cannot be taken (no such club, one with a manager, the
/// user's own), or its board would set no mandate.
pub fn job_board_preview(mut copy: Game, team_id: &str) -> Option<BoardPreview> {
    let today = copy.clock.current_date.format("%Y-%m-%d").to_string();
    crate::job_offers::appoint_manager(&mut copy, team_id, &today).ok()?;
    asked_of_the_user(&copy)
}

/// What the board of `team_id` would ask if the user began the career there. `None` once the career
/// has begun, for a club that does not exist, or when its board would set no mandate.
///
/// What the player chooses to simulate is left at its default: it decides which matches are played
/// out in full, not what a board asks.
pub fn career_start_board_preview(mut copy: Game, team_id: &str) -> Option<BoardPreview> {
    if career_stage(&copy) != CareerStage::AwaitingClub {
        return None;
    }
    begin_career(
        &mut copy,
        team_id,
        CareerScope::default(),
        StatsState::default(),
    )
    .ok()?;
    asked_of_the_user(&copy)
}

/// What the board asks of the user in `game`, who has just taken a club there.
fn asked_of_the_user(game: &Game) -> Option<BoardPreview> {
    Some(BoardPreview {
        expectation: board_expectation(game)?,
        wage_budget_percent: game
            .board_objectives
            .iter()
            .find(|objective| objective.objective_type == ObjectiveType::FinancialStability)
            .map(|objective| objective.target),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board_expectations::{issue_missing_forecasts, issue_opening_mandates};
    use crate::board_view::MandateScope;
    use crate::clock::GameClock;
    use crate::job_offers::apply_job_offer_response;
    use crate::test_support::{club_in_442, game_with_user_at_user, natural_eleven};
    use crate::world::test_fixtures::{nation_team, unemployed_manager};
    use crate::world::{ensure_multi_competition_foundations, start_date_for_year};
    use chrono::{TimeZone, Utc};
    use domain::league::{FixtureStatus, MatchResult};
    use domain::message::{ActionType, InboxMessage, MessageAction, MessageContext};

    const OFFER: &str = "job_offer_b_2026-09-01";

    /// The user at club "user", which plays in no league, on 1 September 2026. Clubs "a" to "f"
    /// have no manager and a rated squad each, and their boards have set their mandates for a
    /// league that starts on 12 September; "b" has offered the user its job. "unrated" plays in
    /// that league too, with no players.
    fn offered_the_job_at_b() -> Game {
        let rated = [
            ("a", 82),
            ("b", 70),
            ("c", 68),
            ("d", 66),
            ("e", 64),
            ("f", 55),
        ];
        let teams = ["user", "a", "b", "c", "d", "e", "f", "unrated"]
            .into_iter()
            .map(club_in_442)
            .collect();
        let players = rated
            .iter()
            .flat_map(|(club, rating)| natural_eleven(&format!("{club}-p"), club, *rating))
            .collect();
        let mut game = game_with_user_at_user(teams, players);
        let ids: Vec<String> = ["a", "b", "c", "d", "e", "f", "unrated"]
            .map(String::from)
            .to_vec();
        let start = Utc.with_ymd_and_hms(2026, 9, 12, 12, 0, 0).unwrap();
        game.competitions.push(crate::schedule::generate_league(
            "Test League",
            2026,
            &ids,
            start.into(),
        ));
        issue_missing_forecasts(&mut game);
        issue_opening_mandates(&mut game);
        game.messages.push(offer_from("b"));
        game
    }

    fn offer_from(club: &str) -> InboxMessage {
        InboxMessage::new(
            OFFER.into(),
            String::new(),
            String::new(),
            String::new(),
            "2026-09-01".into(),
        )
        .with_context(MessageContext {
            team_id: Some(club.into()),
            ..Default::default()
        })
        .with_action(MessageAction {
            id: "respond".into(),
            label: String::new(),
            action_type: ActionType::Acknowledge,
            resolved: false,
            label_key: None,
        })
    }

    /// Plays every league match before `day` as a goalless draw, and moves the clock to `day`.
    fn play_until(game: &mut Game, year: i32, month: u32, day: u32) {
        let today = Utc.with_ymd_and_hms(year, month, day, 12, 0, 0).unwrap();
        let date = today.format("%Y-%m-%d").to_string();
        for fixture in &mut game.competitions[0].fixtures {
            if fixture.date.as_str() < date.as_str() {
                fixture.status = FixtureStatus::Completed;
                fixture.result = Some(MatchResult::default());
            }
        }
        game.clock.current_date = today;
    }

    /// The real door: the user answers the offer in the inbox with "accept".
    fn accept_the_offer(game: &mut Game) {
        let effect = apply_job_offer_response(game, OFFER, "respond", "accept");
        assert_eq!(
            effect.map(|effect| effect.i18n_key).as_deref(),
            Some("be.msg.jobOffer.effects.accepted")
        );
    }

    fn wage_objective(game: &Game) -> Option<u32> {
        game.board_objectives
            .iter()
            .find(|objective| objective.id == "obj_finance")
            .map(|objective| objective.target)
    }

    /// Asserts that `preview` is what the board of `game` asks of the user now in post.
    fn assert_the_board_asks_what_it_showed(preview: &BoardPreview, game: &Game) {
        assert_eq!(Some(&preview.expectation), board_expectation(game).as_ref());
        assert_eq!(preview.wage_budget_percent, wage_objective(game));
    }

    /// Given an offer from "b" before its league's first match
    /// When the user reads what its board would ask, then accepts
    /// Then the preview named a place in the league and the points that go with it over the whole
    ///      season, with the wage budget apart, and the board asks exactly that
    #[test]
    fn an_offer_before_the_season_shows_the_place_the_board_then_asks() {
        let mut game = offered_the_job_at_b();

        let preview = job_board_preview(game.clone(), "b").expect("b's board has a mandate");

        assert_eq!(preview.expectation.scope, MandateScope::FullEdition);
        assert!(preview.expectation.position_target.is_some());
        assert_eq!(preview.wage_budget_percent, Some(100));
        accept_the_offer(&mut game);
        assert_the_board_asks_what_it_showed(&preview, &game);
    }

    /// Given an offer from "b" with part of its league's season played
    /// When the user reads what its board would ask, then accepts
    /// Then the preview named points over the matches left and no place, and the board asks
    ///      exactly that
    #[test]
    fn a_mid_season_offer_shows_points_for_the_matches_left() {
        let mut game = offered_the_job_at_b();
        let season = job_board_preview(game.clone(), "b")
            .expect("b's board has a mandate")
            .expectation;
        play_until(&mut game, 2026, 10, 20);

        let preview = job_board_preview(game.clone(), "b").expect("matches are left");

        assert_eq!(preview.expectation.scope, MandateScope::MatchesLeft);
        assert_eq!(preview.expectation.position_target, None);
        assert!(
            (1..season.games).contains(&preview.expectation.games),
            "{} matches left of {}",
            preview.expectation.games,
            season.games
        );
        accept_the_offer(&mut game);
        assert_the_board_asks_what_it_showed(&preview, &game);
    }

    /// Given a manager out of work with an offer from "b"
    /// When the user reads what its board would ask, then accepts
    /// Then the board asks exactly that
    #[test]
    fn an_offer_to_a_manager_out_of_work_shows_what_the_board_then_asks() {
        let mut game = offered_the_job_at_b();
        game.manager.fire("2026-08-30");
        game.teams[0].manager_id = None;

        let preview = job_board_preview(game.clone(), "b").expect("b's board has a mandate");

        accept_the_offer(&mut game);
        assert_the_board_asks_what_it_showed(&preview, &game);
    }

    /// Given a club without a league, and one its board could not rate
    /// When the user reads what each board would ask
    /// Then there is nothing to show
    #[test]
    fn a_club_without_a_league_or_a_mandate_shows_nothing() {
        let mut game = offered_the_job_at_b();
        game.teams.push(club_in_442("no-league"));

        assert_eq!(job_board_preview(game.clone(), "no-league"), None);
        assert_eq!(job_board_preview(game, "unrated"), None);
    }

    /// Given "b", whose league has played its last match
    /// When the user reads what its board would ask
    /// Then there is nothing to show: the board sets a newcomer no target for a season that is over
    #[test]
    fn after_the_last_match_an_offer_shows_nothing() {
        let mut game = offered_the_job_at_b();
        play_until(&mut game, 2028, 1, 1);

        assert_eq!(job_board_preview(game, "b"), None);
    }

    /// Given a season under way with no mandates, as in a save from before boards set them
    /// When the user reads what the board of "b" would ask
    /// Then there is nothing to show
    #[test]
    fn a_season_from_before_the_mandates_shows_nothing() {
        let mut game = offered_the_job_at_b();
        game.board.mandates.clear();
        play_until(&mut game, 2026, 10, 20);

        assert_eq!(job_board_preview(game, "b"), None);
    }

    /// Given a club that has a manager, the user's own, and one that does not exist
    /// When the user reads what each board would ask
    /// Then there is nothing to show: none of those jobs can be taken
    #[test]
    fn a_job_that_cannot_be_taken_shows_nothing() {
        let mut game = offered_the_job_at_b();
        game.teams[1].manager_id = Some("someone-else".into());

        for club in ["a", "user", "nowhere"] {
            assert_eq!(job_board_preview(game.clone(), club), None, "{club}");
        }
    }

    /// A world built on 1 July 2032 whose boards have set their mandates, with no career begun: an
    /// English and a Brazilian league of twenty clubs each, two of them rated. England's season is
    /// ahead; Brazil's is half played.
    fn world_awaiting_a_manager() -> Game {
        let clock = GameClock::new(start_date_for_year(2032).unwrap().into());
        let mut teams = Vec::new();
        let mut players = Vec::new();
        for (country, nation) in [("eng", "ENG"), ("br", "BR")] {
            for number in 1..=20 {
                teams.push(nation_team(&format!("{country}-{number}"), nation, 400));
            }
            for (number, rating) in [(1, 72), (2, 65)] {
                let club = format!("{country}-{number}");
                players.extend(natural_eleven(&format!("{club}-p"), &club, rating));
            }
        }
        let mut game = Game::new(clock, unemployed_manager(), teams, players, vec![], vec![]);
        ensure_multi_competition_foundations(&mut game);
        issue_missing_forecasts(&mut game);
        issue_opening_mandates(&mut game);
        game
    }

    fn begin(game: &mut Game, club: &str, scope: CareerScope) {
        begin_career(game, club, scope, StatsState::default()).expect("the career begins");
    }

    /// Given a world with no career begun
    /// When the player reads what an English board would ask, then begins there; and the same for a
    ///      Brazilian club, whose season began before the clock, so the clock is set back to it
    /// Then each preview named the whole season's place and points, and the board asks exactly that
    #[test]
    fn a_career_start_shows_what_the_board_then_asks() {
        for club in ["eng-1", "br-1"] {
            let mut game = world_awaiting_a_manager();

            let preview = career_start_board_preview(game.clone(), club).expect(club);

            assert_eq!(
                preview.expectation.scope,
                MandateScope::FullEdition,
                "{club}"
            );
            assert!(preview.expectation.position_target.is_some(), "{club}");
            begin(&mut game, club, CareerScope::default());
            assert_the_board_asks_what_it_showed(&preview, &game);
        }
    }

    /// Given a world opened in mid-season with no career begun, Brazil's league half played
    /// When the player reads what a Brazilian board would ask, then begins there
    /// Then the preview named points over the matches left and no place, and the board asks exactly
    ///      that
    #[test]
    fn a_mid_season_career_start_shows_points_for_the_matches_left() {
        let mut game = world_awaiting_a_manager();
        // Later than the day the world opened on: the career opens where the clock stands.
        game.clock.advance_days(1);

        let preview = career_start_board_preview(game.clone(), "br-1").expect("matches are left");

        assert_eq!(preview.expectation.scope, MandateScope::MatchesLeft);
        assert_eq!(preview.expectation.position_target, None);
        begin(&mut game, "br-1", CareerScope::default());
        assert_the_board_asks_what_it_showed(&preview, &game);
    }

    /// Given the player asks for more regions to be simulated
    /// When the player reads what the board would ask, then begins with those regions
    /// Then the board asks what the preview, which knows nothing of them, showed
    #[test]
    fn what_the_player_simulates_does_not_change_what_the_board_asks() {
        let mut game = world_awaiting_a_manager();
        let preview = career_start_board_preview(game.clone(), "eng-1").expect("a mandate");

        let scope = CareerScope {
            regions: Some(vec![crate::world::infer_region_id("NG")]),
            competitions: Some(Vec::new()),
        };
        begin(&mut game, "eng-1", scope);

        assert_the_board_asks_what_it_showed(&preview, &game);
    }

    /// Given a club without a mandate, one that does not exist, and a career already begun
    /// When the player reads what the board would ask at the start of a career
    /// Then there is nothing to show
    #[test]
    fn a_career_start_that_cannot_be_promised_shows_nothing() {
        let game = world_awaiting_a_manager();

        assert_eq!(career_start_board_preview(game.clone(), "eng-9"), None);
        assert_eq!(career_start_board_preview(game, "nowhere"), None);
        assert_eq!(
            career_start_board_preview(offered_the_job_at_b(), "b"),
            None
        );
    }
}
