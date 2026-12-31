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
//! A job's preview says what is asked but not why, when the manager does not know the club's squad:
//! the reasons begin with how the squad rates, which only its own club and its division know
//! (`player_knowledge`). A career's start keeps them, since the club-choice screen rates every squad
//! (`slices::team_selection`).
//!
//! One thing is left out at a career's start: the matches the career missed are counted as played,
//! without the match engine and without a score, since playing half a season takes seconds. The
//! board asks the same either way: it counts the matches left, and rates the squads by attributes,
//! which a missed day never moves. Where it might not (a cup round still to draw, a club of the
//! league that could sign a player at a kick-off), there is no preview
//! (`career::begin_career_without_playing`).
//!
//! Each function takes the copy by value: the caller cannot hand over the game itself.

use serde::Serialize;
use ts_rs::TS;

use crate::board_view::{BoardExpectationView, board_expectation};
use crate::career::begin_career_without_playing;
use crate::career_stage::{CareerStage, career_stage};
use crate::game::{Game, ObjectiveType};
use crate::player_knowledge::KnowledgeView;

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
/// user's own, or one that made no offer and would turn an application down unread), or its board
/// would set no mandate. It gives no reasons for a club whose squad the manager does not know.
pub fn job_board_preview(mut copy: Game, team_id: &str) -> Option<BoardPreview> {
    if !crate::job_offers::job_is_open_to_the_manager(&copy, team_id) {
        return None;
    }
    // Asked before the appointment, which would make the squad the manager's own.
    let knows_the_squad = KnowledgeView::of(&copy).knows_squad_at(team_id);
    let today = copy.clock.current_date.format("%Y-%m-%d").to_string();
    crate::job_offers::appoint_manager(&mut copy, team_id, &today).ok()?;
    let mut preview = asked_of_the_user(&copy)?;
    if !knows_the_squad {
        // All of them: they add up to the points asked, so the others would give the squad's away.
        preview.expectation.basis = None;
    }
    Some(preview)
}

/// Empties the news and the match events of `copy`, the bulk of a late season, which no preview
/// reads: for a caller that asks about several clubs and hands each preview a copy of its own. A
/// report stays where it is without its events, since the board tells by it how a score came about.
pub fn drop_what_no_preview_reads(copy: &mut Game) {
    copy.news = Vec::new();
    let reports = copy
        .competitions
        .iter_mut()
        .chain(&mut copy.league)
        .flat_map(|competition| &mut competition.fixtures)
        .filter_map(|fixture| fixture.result.as_mut()?.report.as_mut());
    for report in reports {
        report.events = Vec::new();
    }
}

/// What the board of `team_id` would ask if the user began the career there. `None` once the career
/// has begun, for a club that does not exist, when its board would set no mandate, or when the
/// matches the career missed could still change it: a cup round among them moves a league match, or
/// a kick-off signs a player for a club that came short.
///
/// What the player chooses to simulate is left at its default: it decides what the career follows,
/// not what a board asks.
pub fn career_start_board_preview(mut copy: Game, team_id: &str) -> Option<BoardPreview> {
    if career_stage(&copy) != CareerStage::AwaitingClub {
        return None;
    }
    begin_career_without_playing(&mut copy, team_id)?;
    let mut preview = asked_of_the_user(&copy)?;
    if preview.expectation.in_play {
        // The table of a league under way is made by matches this copy did not play.
        preview.expectation.progress.place = None;
    }
    Some(preview)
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
    use crate::career::{CareerScope, begin_career};
    use crate::clock::GameClock;
    use crate::job_offers::apply_job_offer_response;
    use crate::test_support::{club_in_442, game_with_user_at_user, natural_eleven};
    use crate::world::test_fixtures::{nation_team, unemployed_manager};
    use crate::world::{ensure_multi_competition_foundations, start_date_for_year};
    use chrono::{TimeZone, Utc};
    use domain::league::{
        CompactMatchEvent, CompactMatchReport, CompetitionScope, CompetitionType, FixtureStatus,
        MatchResult,
    };
    use domain::message::{ActionType, InboxMessage, MessageAction, MessageContext};
    use domain::news::{NewsArticle, NewsCategory};
    use domain::player::Position;
    use domain::stats::StatsState;

    const OFFER: &str = "job_offer_b_2026-09-01";

    /// The user at club "user", which plays in no league, on 1 September 2026. It is smaller than
    /// every other, so any of them would consider the user's application. Clubs "a" to "f"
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
        game.teams[0].reputation = 400;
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

    /// Asserts that `preview` is what the board of `game` asks of the user now in post, all but its
    /// reasons: the user did not know the squad before taking the job.
    fn assert_the_board_asks_what_it_showed(preview: &BoardPreview, game: &Game) {
        let mut asked = board_expectation(game).expect("the board asks something");
        asked.basis = None;
        assert_eq!(preview.expectation, asked);
        assert_eq!(preview.wage_budget_percent, wage_objective(game));
    }

    /// Given an offer from "b", in a league the user's club does not play in
    /// When the user reads what its board would ask, then accepts
    /// Then the preview gave no reasons, and the board gives them once the squad is the user's
    #[test]
    fn an_offer_from_an_unknown_squads_club_gives_no_reasons() {
        let mut game = offered_the_job_at_b();

        let preview = job_board_preview(game.clone(), "b").expect("b's board has a mandate");

        assert_eq!(preview.expectation.basis, None);
        accept_the_offer(&mut game);
        let asked = board_expectation(&game).expect("the board asks something");
        assert!(asked.basis.is_some());
    }

    /// Given a manager out of work, who knows no squad, with an offer from "b"
    /// When the user reads what its board would ask
    /// Then the preview gives no reasons
    #[test]
    fn an_offer_to_a_manager_out_of_work_gives_no_reasons() {
        let mut game = offered_the_job_at_b();
        game.manager.fire("2026-08-30");
        game.teams[0].manager_id = None;

        let preview = job_board_preview(game, "b").expect("b's board has a mandate");

        assert_eq!(preview.expectation.basis, None);
    }

    /// Given a user in charge of "a", with an offer from "b", a rival in its division
    /// When the user reads what its board would ask, then accepts
    /// Then the preview gave the reasons too, and the board asks exactly that
    #[test]
    fn an_offer_from_a_rival_gives_the_reasons() {
        let mut game = offered_the_job_at_b();
        crate::job_offers::appoint_manager(&mut game, "a", "2026-09-01").expect("a has no manager");

        let preview = job_board_preview(game.clone(), "b").expect("b's board has a mandate");

        assert!(preview.expectation.basis.is_some());
        accept_the_offer(&mut game);
        assert_eq!(Some(preview.expectation), board_expectation(&game));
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

    /// Given a season under way with match reports and news, and an offer from "b"
    /// When its preview is read from a copy without what no preview reads
    /// Then the copy has no news and no match events, but every report, and the preview is the same
    #[test]
    fn a_copy_without_news_and_match_events_gives_the_same_preview() {
        let mut game = offered_the_job_at_b();
        play_until(&mut game, 2026, 10, 20);
        for result in game.competitions[0]
            .fixtures
            .iter_mut()
            .filter_map(|fixture| fixture.result.as_mut())
        {
            result.report = Some(CompactMatchReport {
                events: vec![CompactMatchEvent {
                    minute: 10,
                    event_type: "Goal".into(),
                    side: "Home".into(),
                    player_id: None,
                    secondary_player_id: None,
                }],
                ..CompactMatchReport::default()
            });
        }
        game.news.push(NewsArticle::new(
            "news".into(),
            String::new(),
            String::new(),
            String::new(),
            "2026-10-01".into(),
            NewsCategory::LeagueRoundup,
        ));
        let mut light = game.clone();

        drop_what_no_preview_reads(&mut light);

        assert!(light.news.is_empty());
        let mut reports = light.competitions[0]
            .fixtures
            .iter()
            .filter_map(|fixture| fixture.result.as_ref())
            .map(|result| result.report.as_ref())
            .peekable();
        assert!(reports.peek().is_some());
        assert!(reports.all(|report| report.is_some_and(|report| report.events.is_empty())));
        let preview = job_board_preview(light, "b");
        assert!(preview.is_some());
        assert_eq!(preview, job_board_preview(game, "b"));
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

    /// Given a club without a league
    /// When the user reads what its board would ask
    /// Then there is nothing to show
    #[test]
    fn a_club_without_a_league_shows_nothing() {
        let mut game = offered_the_job_at_b();
        game.teams.push(club_in_442("no-league"));

        assert_eq!(job_board_preview(game, "no-league"), None);
    }

    /// Given a club its board could not rate
    /// When the user reads what that board would ask
    /// Then there is nothing to show
    #[test]
    fn a_club_without_a_mandate_shows_nothing() {
        assert_eq!(job_board_preview(offered_the_job_at_b(), "unrated"), None);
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

    /// Given a club that has a manager
    /// When the user reads what its board would ask
    /// Then there is nothing to show: that job cannot be taken
    #[test]
    fn a_club_that_has_a_manager_shows_nothing() {
        let mut game = offered_the_job_at_b();
        game.teams[1].manager_id = Some("someone-else".into());

        assert_eq!(job_board_preview(game, "a"), None);
    }

    /// Given a user in charge of a club
    /// When the user reads what that club's board would ask of a new manager
    /// Then there is nothing to show: the user has that job
    #[test]
    fn the_users_own_club_shows_nothing() {
        assert_eq!(job_board_preview(offered_the_job_at_b(), "user"), None);
    }

    /// Given no club called "nowhere"
    /// When the user reads what its board would ask
    /// Then there is nothing to show
    #[test]
    fn a_job_at_an_unknown_club_shows_nothing() {
        assert_eq!(job_board_preview(offered_the_job_at_b(), "nowhere"), None);
    }

    /// That game with the user's own club bigger than any other, so none would consider the user's
    /// application.
    fn at_a_bigger_club() -> Game {
        let mut game = offered_the_job_at_b();
        game.teams[0].reputation = 900;
        game
    }

    /// Given a user at a bigger club than "b", which has made no offer
    /// When the user reads what its board would ask
    /// Then there is nothing to show: "b" would turn the application down unread
    #[test]
    fn a_smaller_club_that_made_no_offer_shows_nothing() {
        let mut game = at_a_bigger_club();
        game.messages.clear();

        assert_eq!(job_board_preview(game, "b"), None);
    }

    /// Given a user at a bigger club than "b", with an offer from "b" still to be answered
    /// When the user reads what its board would ask
    /// Then it is shown: the offer can be accepted
    #[test]
    fn a_smaller_club_with_an_open_offer_shows_what_its_board_would_ask() {
        assert!(job_board_preview(at_a_bigger_club(), "b").is_some());
    }

    /// Given a user at a bigger club than "b", who has declined its offer
    /// When the user reads what its board would ask
    /// Then there is nothing to show
    #[test]
    fn a_smaller_club_whose_offer_was_declined_shows_nothing() {
        let mut game = at_a_bigger_club();
        apply_job_offer_response(&mut game, OFFER, "respond", "decline");

        assert_eq!(job_board_preview(game, "b"), None);
    }

    /// Given a user at a smaller club than "b", which has made no offer
    /// When the user reads what its board would ask
    /// Then it is shown: "b" would consider the application
    #[test]
    fn a_bigger_club_without_an_offer_shows_what_its_board_would_ask() {
        let mut game = offered_the_job_at_b();
        game.messages.clear();

        assert!(job_board_preview(game, "b").is_some());
    }

    /// A world built on 1 July 2032 whose boards have set their mandates, with no career begun: an
    /// English and a Brazilian league of twenty clubs each. Eight of each come with an eleven and
    /// the rest with nobody, as a package can, and the build fills them from the free agents. No
    /// match has been played: Brazil's season began before the clock.
    fn world_awaiting_a_manager() -> Game {
        let clock = GameClock::new(start_date_for_year(2032).unwrap().into());
        let mut teams = Vec::new();
        let mut players = Vec::new();
        for (country, nation) in [("eng", "ENG"), ("br", "BR")] {
            for number in 1..=20 {
                teams.push(nation_team(&format!("{country}-{number}"), nation, 400));
            }
            for (number, rating) in (1..).zip([72, 65, 64, 62, 61, 60, 58, 55]) {
                let club = format!("{country}-{number}");
                players.extend(natural_eleven(&format!("{club}-p"), &club, rating));
            }
        }
        let mut game = Game::new(clock, unemployed_manager(), teams, players, vec![], vec![]);
        // The last steps of every world build, in its order (`world::build`).
        ensure_multi_competition_foundations(&mut game);
        crate::squad_floor::repair_squads_on_load(&mut game);
        issue_missing_forecasts(&mut game);
        issue_opening_mandates(&mut game);
        game
    }

    /// That world with its leagues alone, so no cup has a round to draw, opened `days` after
    /// 1 July.
    fn leagues_opened_after(days: i64) -> Game {
        let mut game = world_awaiting_a_manager();
        game.competitions
            .retain(|competition| competition.kind == CompetitionType::League);
        game.clock.advance_days(days);
        game
    }

    /// Those leagues opened in mid-season, on 29 October: part of England's matches are dated
    /// before the clock, and all of Brazil's, whose season ends in the middle of that month.
    fn world_opened_in_mid_season() -> Game {
        leagues_opened_after(crate::career::MID_SEASON_DAYS)
    }

    fn begin(game: &mut Game, club: &str, scope: CareerScope) {
        begin_career(game, club, scope, StatsState::default()).expect("the career begins");
    }

    /// The matches of `country`'s league that the match engine played.
    fn league_matches_played(game: &Game, country: &str) -> usize {
        let club = format!("{country}-1");
        game.competitions
            .iter()
            .filter(|competition| competition.kind == CompetitionType::League)
            .filter(|league| Game::club_takes_part_in(league, &club))
            .flat_map(|league| &league.fixtures)
            .filter_map(|fixture| fixture.result.as_ref())
            .filter(|result| result.report.is_some())
            .count()
    }

    /// Asserts that `preview` is what the board asks once the career has begun, all but the club's
    /// place in a table the preview could not know.
    fn assert_the_board_asks_what_the_start_showed(preview: &BoardPreview, game: &Game) {
        let mut asked = board_expectation(game).expect("the board asks something");
        if asked.in_play {
            assert_eq!(preview.expectation.progress.place, None);
            asked.progress.place = None;
        }
        assert_eq!(preview.expectation, asked);
        assert_eq!(preview.wage_budget_percent, wage_objective(game));
    }

    /// Given a world on 1 July with Brazil's league half gone and England's still ahead
    /// When the player reads what an English board would ask, then begins there and Brazil's missed
    ///      matches are played
    /// Then the preview named the whole season's place and points, and the board asks exactly that
    #[test]
    fn an_english_start_while_brazil_is_half_played_shows_what_the_board_then_asks() {
        let mut game = world_awaiting_a_manager();

        let preview = career_start_board_preview(game.clone(), "eng-1").expect("a mandate");

        assert_eq!(preview.expectation.scope, MandateScope::FullEdition);
        assert!(preview.expectation.position_target.is_some());
        begin(&mut game, "eng-1", CareerScope::default());
        assert!(league_matches_played(&game, "br") > 0);
        assert_the_board_asks_what_the_start_showed(&preview, &game);
    }

    /// Given the same world
    /// When the player reads what a Brazilian board would ask, then begins there: the clock goes
    ///      back to before that club's season, when England's is half gone
    /// Then the preview named the whole season's place and points, and the board asks exactly that
    #[test]
    fn a_brazilian_start_in_july_shows_what_the_board_then_asks() {
        let mut game = world_awaiting_a_manager();
        let july = game.clock.current_date;

        let preview = career_start_board_preview(game.clone(), "br-1").expect("a mandate");

        assert_eq!(preview.expectation.scope, MandateScope::FullEdition);
        assert!(preview.expectation.position_target.is_some());
        begin(&mut game, "br-1", CareerScope::default());
        assert!(game.clock.current_date < july);
        assert!(league_matches_played(&game, "eng") > 0);
        assert_the_board_asks_what_the_start_showed(&preview, &game);
    }

    /// A world that holds results, on 1 July: Brazil's matches played until the end of May, and
    /// those of June never.
    fn world_with_june_unplayed() -> Game {
        let mut game = leagues_opened_after(0);
        for fixture in game
            .competitions
            .iter_mut()
            .flat_map(|league| &mut league.fixtures)
            .filter(|fixture| fixture.date.as_str() < "2032-06-01")
        {
            fixture.status = FixtureStatus::Completed;
            fixture.result = Some(MatchResult::default());
        }
        game
    }

    /// Given a world with June's matches unplayed in Brazil, whose clubs are all a keeper short, and
    ///       one keeper free to sign
    /// When the player reads what the board of a Brazilian club would ask, then begins there
    /// Then there is nothing to show: a kick-off of June signs the keeper for one of the clubs its
    ///      board rates
    #[test]
    fn a_rival_that_could_sign_at_a_missed_kick_off_hides_the_preview() {
        let mut game = world_with_june_unplayed();
        let keeper = game
            .players
            .iter()
            .position(|player| {
                player.team_id.as_deref() == Some("br-2") && player.position == Position::Goalkeeper
            })
            .expect("a keeper");
        game.players[keeper].team_id = None;

        assert_eq!(career_start_board_preview(game.clone(), "br-1"), None);

        let keeper_id = game.players[keeper].id.clone();
        begin(&mut game, "br-1", CareerScope::default());
        let signed_him = game
            .players
            .iter()
            .find(|player| player.id == keeper_id)
            .and_then(|player| player.team_id.as_deref());
        assert!(signed_him.is_some_and(|club| club.starts_with("br-")));
    }

    /// Given a world opened in mid-season, England's league half gone
    /// When the player reads what an English board would ask, then begins there and the missed
    ///      matches are played
    /// Then the preview named points over the matches left, no place to reach and no place in the
    ///      table, and the board asks exactly that
    #[test]
    fn a_mid_season_start_shows_points_for_the_matches_left() {
        let mut game = world_opened_in_mid_season();

        let preview = career_start_board_preview(game.clone(), "eng-1").expect("matches are left");

        assert_eq!(preview.expectation.scope, MandateScope::MatchesLeft);
        assert_eq!(preview.expectation.position_target, None);
        assert!((1..38).contains(&preview.expectation.games));
        begin(&mut game, "eng-1", CareerScope::default());
        assert!(league_matches_played(&game, "eng") > 0);
        assert_the_board_asks_what_the_start_showed(&preview, &game);
    }

    /// Given the same world, where Brazil's season is over
    /// When the player reads what a Brazilian board would ask, then begins there
    /// Then there is nothing to show, and the board asks nothing
    #[test]
    fn a_start_after_the_leagues_last_match_shows_nothing() {
        let mut game = world_opened_in_mid_season();

        assert_eq!(career_start_board_preview(game.clone(), "br-1"), None);
        begin(&mut game, "br-1", CareerScope::default());
        assert_eq!(board_expectation(&game), None);
    }

    /// Given a world exported from a career on 1 July, with Brazil's matches played until the end
    ///       of May and those of June never played
    /// When the player reads what a Brazilian board would ask, then begins there: the clock stays
    ///      on 1 July, and only June's matches are played
    /// Then the preview named points over the matches left and no place, and the board asks
    ///      exactly that
    #[test]
    fn a_world_that_holds_results_shows_what_the_board_then_asks() {
        let mut game = world_with_june_unplayed();
        let july = game.clock.current_date;

        let preview = career_start_board_preview(game.clone(), "br-1").expect("matches are left");

        assert_eq!(preview.expectation.scope, MandateScope::MatchesLeft);
        assert_eq!(preview.expectation.position_target, None);
        assert!((1..38).contains(&preview.expectation.games));
        begin(&mut game, "br-1", CareerScope::default());
        assert_eq!(game.clock.current_date, july);
        assert!(league_matches_played(&game, "br") > 0);
        assert_the_board_asks_what_the_start_showed(&preview, &game);
    }

    /// Given an imported world opened in mid-season, whose missed matches have dates without the
    ///       leading zeros, such as `2032-8-1`
    /// When the player reads what an English board would ask, then begins there
    /// Then the matches already missed are not among those the board counts, in either
    #[test]
    fn a_missed_match_with_an_unpadded_date_is_not_one_of_those_left() {
        let mut game = world_opened_in_mid_season();
        let padded = career_start_board_preview(game.clone(), "eng-1").expect("matches are left");
        let opening = game.clock.today();
        let mut rewritten = 0;
        for fixture in game
            .competitions
            .iter_mut()
            .flat_map(|league| &mut league.fixtures)
        {
            let day = domain::date::Day::parse_strict(&fixture.date).expect("a generated date");
            if day < opening {
                fixture.date = format!("{}-{}-{}", day.year(), day.month(), day.day());
                rewritten += 1;
            }
        }
        assert!(rewritten > 0);

        let preview = career_start_board_preview(game.clone(), "eng-1").expect("matches are left");

        assert_eq!(preview.expectation.games, padded.expectation.games);
        begin(&mut game, "eng-1", CareerScope::default());
        assert_the_board_asks_what_the_start_showed(&preview, &game);
    }

    /// A cup of the English clubs up to `clubs`, whose first round was due a month before the
    /// opening.
    fn add_a_missed_cup_round(game: &mut Game, clubs: usize) {
        let clubs: Vec<String> = (1..=clubs).map(|number| format!("eng-{number}")).collect();
        let first_round = game.clock.now().add_days(-30);
        game.competitions
            .push(crate::schedule::generate_knockout_cup(
                "Cup",
                2032,
                &clubs,
                first_round,
                CompetitionType::Cup,
                CompetitionScope::Domestic,
            ));
    }

    /// Given a world opened on 14 September with England's league under way, and a cup of two
    ///       English clubs whose only round, the final, is over before the opening
    /// When the player reads what the board of a finalist would ask, then begins there
    /// Then there is a preview, since a final draws no other round, and the board asks exactly that
    #[test]
    fn a_cup_final_among_the_missed_matches_hides_nothing() {
        let mut game = leagues_opened_after(75);
        add_a_missed_cup_round(&mut game, 2);

        let preview = career_start_board_preview(game.clone(), "eng-1").expect("matches are left");

        begin(&mut game, "eng-1", CareerScope::default());
        assert_the_board_asks_what_the_start_showed(&preview, &game);
    }

    /// Given a world opened on 14 September, with England's league and Brazil's both under way, and
    ///       then a cup of four English clubs whose first round is over before the opening, so its
    ///       next one is drawn on the missed days
    /// When the player reads what the boards of a club in the cup, of another in its league and of
    ///      a Brazilian club would ask, then begins in Brazil
    /// Then the two English clubs, which had a preview without the cup, show nothing: that draw may
    ///      move a league match of theirs past the opening. The Brazilian club still has one, and
    ///      its board asks exactly that
    #[test]
    fn a_cup_draw_among_the_missed_matches_shows_nothing_for_its_leagues_clubs() {
        let mut game = leagues_opened_after(75);
        for club in ["eng-1", "eng-5", "br-1"] {
            assert!(
                career_start_board_preview(game.clone(), club).is_some(),
                "{club}"
            );
        }
        add_a_missed_cup_round(&mut game, 4);

        for club in ["eng-1", "eng-5"] {
            assert_eq!(
                career_start_board_preview(game.clone(), club),
                None,
                "{club}"
            );
        }
        let preview = career_start_board_preview(game.clone(), "br-1").expect("matches are left");
        begin(&mut game, "br-1", CareerScope::default());
        assert_the_board_asks_what_the_start_showed(&preview, &game);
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

        assert_the_board_asks_what_the_start_showed(&preview, &game);
    }

    /// Given a world awaiting a manager, with a club without a league
    /// When the player reads what its board would ask at the start of a career
    /// Then there is nothing to show
    #[test]
    fn a_start_at_a_club_without_a_league_shows_nothing() {
        let mut game = world_awaiting_a_manager();
        game.teams.push(nation_team("no-league", "ENG", 400));

        assert_eq!(career_start_board_preview(game, "no-league"), None);
    }

    /// Given a world awaiting a manager, with no club called "nowhere"
    /// When the player reads what its board would ask at the start of a career
    /// Then there is nothing to show
    #[test]
    fn a_start_at_an_unknown_club_shows_nothing() {
        assert_eq!(
            career_start_board_preview(world_awaiting_a_manager(), "nowhere"),
            None
        );
    }

    /// Given a career already begun
    /// When the player reads what a board would ask at the start of a career
    /// Then there is nothing to show
    #[test]
    fn a_career_already_begun_shows_no_career_start() {
        assert_eq!(
            career_start_board_preview(offered_the_job_at_b(), "b"),
            None
        );
    }
}
