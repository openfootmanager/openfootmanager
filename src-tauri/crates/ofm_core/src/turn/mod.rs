mod calendar_sweep;
pub(crate) mod cup_renewal;
mod cup_round_summary;
mod forfeit;
mod match_injuries;
pub(crate) mod matchday_lookups;
pub mod missed_days;
mod news;
mod post_match;
mod round_summary;
pub(crate) mod squad;

use crate::board_objectives;
use crate::game::Game;
use crate::live_match_manager;
use crate::player_events;
use crate::random_events;
use crate::scouting;
use crate::training::{self, TrainingScope};
use crate::transfers;
use chrono::Datelike;
use domain::league::FixtureStatus;
use domain::stats::StatsState;
use log::{debug, info};
use matchday_lookups::SquadsAtKickOff;

// Re-export public items
pub use cup_round_summary::{CupRoundSummary, CupTieResult, build_cup_round_summaries};
pub(crate) use forfeit::{has_enough_to_start, settle_by_forfeit};
pub(crate) use match_injuries::MatchInjuries;
pub use news::generate_matchday_news;
#[cfg(test)]
pub(crate) use news::generate_weekly_rumours_for_test;
pub use post_match::{apply_match_report, apply_played_match_with_capture};
pub use round_summary::{
    NotableUpset, RoundResultSummary, RoundSummary, StandingDelta, TopScorerDelta,
    build_round_summary,
};
pub use squad::domain_to_engine_play_style;
pub(crate) use squad::refill_saved_slots;

/// Progress injury recovery by one day for the injured players of the clubs in `scope`.
/// Players with 1 day remaining are cleared (fully recovered).
fn progress_injury_recovery(game: &mut Game, scope: TrainingScope<'_>) {
    for player in game
        .players
        .iter_mut()
        .filter(|player| scope.covers(player.team_id.as_deref()))
    {
        if let Some(mut injury) = player.injury.take()
            && injury.days_remaining > 1
        {
            injury.days_remaining -= 1;
            player.injury = Some(injury);
        }
    }
}

fn competition_indices_due_today(game: &Game, today: &str) -> Vec<usize> {
    if !game.competitions.is_empty() {
        return game
            .competitions
            .iter()
            .enumerate()
            // National-team tournaments are simulated by the national-team
            // engine, never the club match engine.
            .filter(|(_, competition)| {
                competition.kind != domain::league::CompetitionType::InternationalNation
            })
            .filter(|(_, competition)| {
                competition.fixtures.iter().any(|fixture| {
                    fixture.date == today && fixture.status == FixtureStatus::Scheduled
                })
            })
            .map(|(index, _)| index)
            .collect();
    }

    if game.league.as_ref().is_some_and(|league| {
        league
            .fixtures
            .iter()
            .any(|fixture| fixture.date == today && fixture.status == FixtureStatus::Scheduled)
    }) {
        vec![0]
    } else {
        Vec::new()
    }
}

/// Plays every club match scheduled `today`, between `squads` made ready for it or left as they are.
fn play_club_matches_due<F>(
    game: &mut Game,
    today: &str,
    squads: SquadsAtKickOff,
    on_capture: &mut F,
) where
    F: FnMut(StatsState),
{
    let due = competition_indices_due_today(game, today);
    if !due.is_empty() {
        info!("[turn] {}: matchday in {} competition(s)", today, due.len());
        play_competitions_due(game, &due, today, squads, on_capture);
    }
}

/// Plays today's matches of every competition in `due`.
fn play_competitions_due<F>(
    game: &mut Game,
    due: &[usize],
    today: &str,
    squads: SquadsAtKickOff,
    on_capture: &mut F,
) where
    F: FnMut(StatsState),
{
    // The mirror repeats a competition that is about to be played from its own place. It is written
    // again once, when the sweep is over: nothing reads it in between.
    if !game.competitions.is_empty() {
        game.league = None;
    }
    // What a match asks of the whole world is asked once for the day; the lookups are told when a
    // match changed what they hold.
    let mut lookups = matchday_lookups::MatchdayLookups::with_squads(game, squads);
    for &competition_index in due {
        simulate_competition_day_with_capture(
            game,
            competition_index,
            today,
            &mut lookups,
            on_capture,
        );
    }
    game.sync_legacy_league();
}

fn simulate_competition_day_with_capture<F>(
    game: &mut Game,
    competition_index: usize,
    today: &str,
    lookups: &mut matchday_lookups::MatchdayLookups,
    on_capture: &mut F,
) where
    F: FnMut(StatsState),
{
    if competition_index >= game.competitions.len() {
        simulate_matchday_with_capture(game, today, lookups, on_capture);
        return;
    }

    // Simulation reads the competition out of the legacy `game.league` slot, so it is moved there
    // rather than cloned: a `League` owns its fixtures, standings, transfer log and tournament
    // state. Until it is put back it is in `game.league` alone, and its place in
    // `game.competitions` holds an empty default. Whatever reads the whole world's fixtures during
    // a match must therefore read both, as `squad::clubs_with_a_match_soon` and
    // `MatchdayLookups` do; `game.competitions` alone misses this competition's next round.
    //
    // The move goes away once simulation takes the competition directly, or
    // once the legacy slot does; until then the borrow checker will not let it
    // be a borrow, because simulation needs the rest of `game` mutably too.
    game.league = Some(std::mem::take(&mut game.competitions[competition_index]));
    simulate_matchday_with_capture(game, today, lookups, on_capture);
    // Unconditional on purpose. The competition is only in `game.league`, so skipping the restore
    // would leave its place holding `League::default()` and lose its fixtures, standings, transfer
    // log and tournament state, silently and permanently. Nothing on this path clears
    // `game.league`, so this cannot fire; if it ever does, failing loudly beats emptying a
    // competition.
    let updated_competition = game
        .league
        .take()
        .expect("simulate_matchday must leave the competition in the legacy slot");
    game.competitions[competition_index] = updated_competition;
}

/// A day at the training ground, for every club that is not playing.
///
/// Lives here rather than inline because a day has two entry points and both owe
/// the world the same one. `finish_live_match_day` used to run no training at
/// all, so on the day the player watched their own fixture, nobody in the game
/// recovered — the eighteen clubs with nothing on included.
fn run_training_ground(game: &mut Game) {
    let weekday_num = game.clock.current_date.weekday().num_days_from_monday();
    train_clubs(game, TrainingScope::WHOLE_WORLD);
    training::check_squad_fitness_warnings(game);
    // Not a session, and deliberately not skipped for the clubs playing today:
    // a league plays whole rounds on one date, so a club whose review day landed
    // on its matchday would never review at all. It runs after the day's matches,
    // so their results are part of the form it reads.
    crate::ai_tactics::apply_ai_tactical_reviews(game, weekday_num);
}

/// The day's session, or rest, at the clubs of `scope` with no match today: the computer's clubs
/// choose their settings for it, then every one of them trains.
fn train_clubs(game: &mut Game, scope: TrainingScope<'_>) {
    let weekday_num = game.clock.current_date.weekday().num_days_from_monday();
    let squads = crate::ai_training::plan_training(game, weekday_num, scope);
    training::process_training_with_squads(game, weekday_num, squads);
}

/// Everything both endings of a day do, in the order they both did it.
///
/// `process_day` and `finish_live_match_day` were two hand-maintained copies of this sequence,
/// and the live one had drifted: it never simulated the other competitions due that day, the
/// internationals or the World Cup. Because a fixture is only ever due on an exact date match,
/// everything it skipped was skipped permanently. Sharing the tail means a step can no longer be in
/// one ending and not the other.
fn process_day_common(game: &mut Game, today: &str) {
    // AI clubs decide on their running-down contracts first, so a renewal made
    // on the day a contract ends lands before the expiry that would release him.
    let weekday_num = game.clock.current_date.weekday().num_days_from_monday();
    crate::ai_contracts::apply_ai_contract_decisions(game, weekday_num);
    crate::contracts::process_contract_expiries(game);

    // Weekly financial processing (wages, matchday income, warnings)
    crate::finances::process_weekly_finances(game);
    // After the day's matches, so a Monday's results are in before the week fades.
    crate::morale::settle_morale_weekly(game, TrainingScope::WHOLE_WORLD);

    // The board's forecasts and the mandates set from them, then the user's objectives, which
    // read the mandate. No dice.
    crate::board_expectations::issue_missing_forecasts(game);
    crate::board_expectations::rescore_forecasts_on_changed_settlement(game);
    crate::board_expectations::issue_missing_mandates(game);
    board_objectives::generate_objectives(game);
    board_objectives::update_objective_progress(game);
    // After the day's matches and before the board decides on its managers: an edition completed
    // today is reviewed against its mandate first (#1514).
    crate::board_judgement::review_completed_editions(game);

    // Player conversations, random events, and scouting
    player_events::check_player_events(game);
    progress_injury_recovery(game, TrainingScope::WHOLE_WORLD);
    random_events::check_random_events(game);
    // After the day's recovery, so an injury picked up today keeps all of its days.
    training::roll_training_injuries(game);
    scouting::process_scouting(game);
    transfers::process_pending_transfer_registrations(game);
    transfers::process_pending_loan_registrations(game);
    transfers::generate_incoming_transfer_offers(game);
    // After every step above that can take a player away from a club — expiry,
    // registrations and the AI market — and the loan returns that opened the day.
    crate::squad_planning::apply_ai_squad_planning(game, weekday_num);
    crate::squad_planning::look_for_free_agents(game, weekday_num);
    crate::squad_floor::keep_squads_at_the_floor(game);
    // Before the market's upkeep, which refills a role the clubs have hired down.
    crate::ai_staff_hiring::apply_ai_staff_hiring(game, weekday_num);
    crate::generator::process_available_staff_market(game);

    news::generate_weekly_digest_news(game, today);
    news::generate_pre_match_messages(game, today);

    crate::firing::check_manager_firing(game);
    crate::ai_hiring::process_vacant_ai_clubs(game);
    crate::ai_manager_appointments::appoint_permanent_managers(game);
    crate::job_offers::check_job_offers(game);
    crate::last_academy_season::announce_last_seasons(game);
    crate::inbox_archive::archive_on_the_first_of_the_month(game);
    // After the boards' review of a season that ended today, which reads its final table.
    crate::end_of_season::close_finished_countries(game);
    // Last: a year of growth and the retirements come after everything the day still asks of the
    // players it began with.
    crate::end_of_season::turn_on_the_anniversary(game);
    crate::end_of_season::draw_overdue_finals(game);
}

/// Marks the start of a day, before any match of it is played: notes which knockout fixtures the
/// player has been shown, so a round drawn later in the day, by the player's own result or any
/// other, is known to be new. Safe to call again the same day. Every way of playing a day that
/// applies results before it finishes the day calls this first.
pub fn begin_day(game: &mut Game) {
    calendar_sweep::begin_day(game);
    set_the_boards_expectations_before_the_days_matches(game);
}

/// The board's forecasts and mandates for an edition that opens today, set before its first match:
/// once a match is played the edition is under way, and one under way without mandates keeps none
/// (an old save's season keeps its objectives). The day's tail runs the same steps again for what
/// the day changed (an appointment, a newly rated club); neither issues anything twice. No dice.
fn set_the_boards_expectations_before_the_days_matches(game: &mut Game) {
    crate::board_expectations::issue_missing_forecasts(game);
    crate::board_expectations::issue_missing_mandates(game);
}

/// The football that happens today outside the fixture the player was watching.
///
/// Every competition still holding a scheduled fixture for `today`, followed by the player or not,
/// then national-team football. Safe to call after the player's own match has been applied: a fixture
/// already `Completed` is no longer due, so nothing is played twice.
fn simulate_the_rest_of_the_world<F>(game: &mut Game, today: &str, on_capture: &mut F)
where
    F: FnMut(StatsState),
{
    let shown_fixtures = calendar_sweep::take_shown_at_day_start(game, today);
    if let Ok(day) = chrono::NaiveDate::parse_from_str(today, "%Y-%m-%d") {
        crate::national_team::settle_tournaments(game, day.into());
        crate::national_team::settle_for_replay(game, day.into());
    }
    calendar_sweep::prepare_calendar(game, today, &shown_fixtures);
    play_club_matches_due(game, today, SquadsAtKickOff::MadeReady, on_capture);

    // National-team football: window friendlies and every national tournament.
    // Both self-filter by date, so they are no-ops on other days.
    crate::national_team::process_national_team_fixtures_due(game, today);
    crate::national_tournament::process_fixtures_due(game, today);
    if let Some(tomorrow) = game.clock.current_date.date_naive().succ_opt() {
        crate::national_team::settle_friendlies(game, tomorrow.into());
    }

    // A cup whose last tie was played today starts its next edition, so the sweep below settles
    // the new ties too.
    cup_renewal::renew_finished_cups(game, today);

    // Last, so a round drawn or a postponement caused by today's results is settled before the
    // next day's fixtures are looked up.
    calendar_sweep::reconcile_calendar(game, today, &shown_fixtures);
}

/// Moves the clock to the next day. Players are valued anew as an update day begins, so nobody can
/// bid or buy on it at the old price: not the user or an agent before the day is played, and not
/// the loans that end that morning.
fn enter_next_day(game: &mut Game) {
    game.clock.advance_days(1);
    crate::contracts::refresh_market_values_on_update_day(game);
}

/// Process a single day advance.
pub fn process_day(game: &mut Game) {
    process_day_with_capture(game, &mut |_| {});
}

pub fn process_day_with_capture<F>(game: &mut Game, on_capture: &mut F)
where
    F: FnMut(StatsState),
{
    let today = game.clock.current_date.format("%Y-%m-%d").to_string();
    set_the_boards_expectations_before_the_days_matches(game);
    settle_the_new_days_loans(game);

    simulate_the_rest_of_the_world(game, &today, on_capture);

    // Unconditional, and after the matches: a fixture somewhere in the world says
    // nothing about whether *this* club trains. `run_training_ground` skips only
    // the clubs actually playing today.
    run_training_ground(game);

    process_day_common(game, &today);

    debug!("[turn] process_day {}: complete, advancing clock", today);
    enter_next_day(game);
    crate::season_context::refresh_game_context(game);
    settle_the_new_days_loans(game);
}

/// Makes the loan reports due on the day that has just arrived and ends the loans whose last day it
/// is, so every screen and match of the day has the player at his own club, and a report counts
/// only the football before today. After the season context, which says whether the window is open
/// for a buy option. Loading a career calls it too, for a save from before loans ended on arrival,
/// and so does opening one, for a loan the world file still has running.
/// Calling it again the same day changes nothing.
pub fn settle_the_new_days_loans(game: &mut Game) {
    transfers::process_loan_development_reports(game);
    transfers::process_loan_returns(game);
}

/// Complete the day after the player's own match has been played and applied.
///
/// This runs *instead of* [`process_day`], not after it, so everything a day does has to happen
/// here too — including the football the player was not watching.
pub fn finish_live_match_day(game: &mut Game) {
    finish_live_match_day_with_capture(game, &mut |_| {});
}

/// [`finish_live_match_day`], keeping the stats produced by the matches it simulates.
pub fn finish_live_match_day_with_capture<F>(game: &mut Game, on_capture: &mut F)
where
    F: FnMut(StatsState),
{
    let today = game.clock.current_date.format("%Y-%m-%d").to_string();
    info!("[turn] finish_live_match_day: {}", today);
    generate_matchday_news(game, &today);

    // The rest of the world had a day too. The player's own fixture is already settled, so it is
    // no longer due and is not played twice; everything else due today would otherwise be
    // stranded, because a fixture is only ever due on an exact date match.
    simulate_the_rest_of_the_world(game, &today, on_capture);

    // The user's fixture is over; the rest of the world still had a day, and the
    // clubs that were not in it still had a session or a rest day.
    run_training_ground(game);

    process_day_common(game, &today);

    enter_next_day(game);
    game.sync_legacy_league();
    crate::season_context::refresh_game_context(game);
    settle_the_new_days_loans(game);
}

#[cfg(test)]
#[allow(clippy::items_after_test_module)]
mod tests {
    use super::finish_live_match_day;
    use crate::clock::GameClock;
    use crate::game::Game;
    use chrono::{TimeZone, Utc};
    use domain::date::Day;
    use domain::manager::Manager;
    use domain::player::{Player, PlayerAttributes, Position};
    use domain::staff::{Staff, StaffAttributes, StaffRole};
    use domain::team::Team;

    /// Two rated clubs, "a" and "b", in one league whose double round robin is scheduled and
    /// unplayed, with no forecast or mandate, as an old save from before the board set them has;
    /// the clock on the edition's first match day.
    fn an_old_save_on_the_editions_opening_day() -> Game {
        use crate::test_support::{club_in_442, game_with_user_at_user, natural_eleven};
        let clubs = ["a", "b"];
        let teams = std::iter::once("user")
            .chain(clubs)
            .map(club_in_442)
            .collect();
        let players = clubs
            .iter()
            .flat_map(|id| natural_eleven(&format!("{id}-p"), id, 65))
            .collect();
        let mut game = game_with_user_at_user(teams, players);
        let ids: Vec<String> = clubs.iter().map(|id| (*id).to_string()).collect();
        let start = Utc.with_ymd_and_hms(2026, 9, 12, 12, 0, 0).unwrap();
        let league = crate::schedule::generate_league("Test League", 2026, &ids, start.into());
        let opening_day = league
            .fixtures
            .iter()
            .map(|fixture| fixture.date[..10].to_string())
            .min()
            .expect("a scheduled edition");
        game.competitions.push(league);
        let opening = chrono::NaiveDate::parse_from_str(&opening_day, "%Y-%m-%d").unwrap();
        game.clock = GameClock::new(opening.and_hms_opt(12, 0, 0).unwrap().and_utc());
        assert!(game.board.forecasts.is_empty() && game.board.mandates.is_empty());
        game
    }

    fn full_edition_mandate_clubs(game: &Game) -> Vec<&str> {
        let mut clubs: Vec<&str> = game
            .board
            .mandates
            .iter()
            .filter(|mandate| mandate.kind == domain::board::MandateKind::FullEdition)
            .map(|mandate| mandate.club_id.as_str())
            .collect();
        clubs.sort_unstable();
        clubs
    }

    /// Given an old save with no mandates, loaded on its league edition's first match day
    /// When the day is played
    /// Then each club gets its mandate for the edition: the board sets them before the day's
    ///      matches, not after, when the edition is under way and a save's season keeps the
    ///      objectives it had
    #[test]
    fn an_edition_opening_today_gets_its_mandates_before_its_matches() {
        let mut game = an_old_save_on_the_editions_opening_day();

        super::process_day(&mut game);

        assert!(
            game.competitions[0]
                .fixtures
                .iter()
                .any(|fixture| fixture.result.is_some()),
            "the opening day was played"
        );
        assert_eq!(full_edition_mandate_clubs(&game), vec!["a", "b"]);
    }

    /// Given the user in charge of "a" since July, in a two-club league whose opening day was
    ///       played and whose last match is today
    /// When the last day is played
    /// Then the board reviews the completed edition against the mandate it set: the user's stint
    ///      records one review of it (#1514)
    #[test]
    fn the_day_an_edition_completes_the_board_reviews_it() {
        let mut game = an_old_save_on_the_editions_opening_day();
        game.manager.hire("a".to_string());
        let user_id = game.manager.id.clone();
        crate::board_state::open_stint(&mut game, &user_id, "a", "2026-07-01");
        super::process_day(&mut game);
        let last_day = game.competitions[0]
            .fixtures
            .iter()
            .map(|fixture| fixture.date[..10].to_string())
            .max()
            .expect("a scheduled edition");
        let last = chrono::NaiveDate::parse_from_str(&last_day, "%Y-%m-%d").unwrap();
        game.clock = GameClock::new(last.and_hms_opt(12, 0, 0).unwrap().and_utc());
        assert!(game.board.stints[0].reviews.is_empty());

        super::process_day(&mut game);

        assert!(crate::end_of_season::is_league_complete(
            &game.competitions[0]
        ));
        let reviews = &game.board.stints[0].reviews;
        assert_eq!(reviews.len(), 1, "{reviews:?}");
        assert_eq!(reviews[0].competition_id, game.competitions[0].id);
    }

    /// Given the same old save, its opening day begun by a route that plays the user's match first
    ///       (live, spectator, delegated)
    /// When the day is begun
    /// Then the mandates are set there, before that match is applied
    #[test]
    fn beginning_the_editions_opening_day_sets_its_mandates() {
        let mut game = an_old_save_on_the_editions_opening_day();

        super::begin_day(&mut game);

        assert_eq!(full_edition_mandate_clubs(&game), vec!["a", "b"]);
    }

    /// Given a domestic league whose fixtures are scheduled and whose two clubs can each field
    /// eleven
    /// When a day is processed
    /// Then the board holds a shadow forecast for each club of that edition
    #[test]
    fn a_day_issues_the_boards_forecasts_for_a_scheduled_league() {
        use crate::test_support::{club_in_442, game_with_user_at_user, natural_eleven};
        let clubs = ["a", "b"];
        let teams = std::iter::once("user")
            .chain(clubs)
            .map(club_in_442)
            .collect();
        let players = clubs
            .iter()
            .flat_map(|id| natural_eleven(&format!("{id}-p"), id, 65))
            .collect();
        let mut game = game_with_user_at_user(teams, players);
        let ids: Vec<String> = clubs.iter().map(|id| (*id).to_string()).collect();
        let start = Utc.with_ymd_and_hms(2026, 9, 12, 12, 0, 0).unwrap();
        game.competitions.push(crate::schedule::generate_league(
            "Test League",
            2026,
            &ids,
            start.into(),
        ));

        super::process_day(&mut game);

        let mut forecast_clubs: Vec<&str> = game
            .board
            .forecasts
            .iter()
            .map(|forecast| forecast.club_id.as_str())
            .collect();
        forecast_clubs.sort_unstable();
        assert_eq!(forecast_clubs, clubs);
    }

    /// Given a save from when leagues the player did not follow were settled by scoreline: his
    ///       forecasts for one are scored for that, and its mandates are set
    /// When two days pass
    /// Then the first scores them for the match engine, the second leaves them, and no mandate moves
    #[test]
    fn an_old_saves_scoreline_forecasts_change_once_and_its_mandates_do_not() {
        use crate::test_support::{club_in_442, game_with_user_at_user, natural_eleven};
        use domain::board::Settlement;
        let clubs = [("c", 70), ("d", 60)];
        let teams = std::iter::once("user")
            .chain(clubs.iter().map(|(id, _)| *id))
            .map(club_in_442)
            .collect();
        let players = clubs
            .iter()
            .flat_map(|(id, rating)| natural_eleven(&format!("{id}-p"), id, *rating))
            .collect();
        let mut game = game_with_user_at_user(teams, players);
        let start = Utc.with_ymd_and_hms(2026, 9, 12, 12, 0, 0).unwrap();
        let ids: Vec<String> = clubs.iter().map(|(id, _)| (*id).to_string()).collect();
        game.competitions.push(crate::schedule::generate_league(
            "Second Division",
            2026,
            &ids,
            start.into(),
        ));
        game.followed_competition_ids = vec!["first-division".to_string()];
        super::process_day(&mut game);
        let by_engine = game.board.forecasts.clone();
        let mandates = game.board.mandates.clone();
        assert!(!by_engine.is_empty() && !mandates.is_empty());
        for forecast in &mut game.board.forecasts {
            forecast.settlement = Some(Settlement::Scoreline);
            forecast.ovr_points = 1.0;
        }

        super::process_day(&mut game);
        let after_one_day = game.board.forecasts.clone();
        super::process_day(&mut game);

        for (rescored, original) in after_one_day.iter().zip(&by_engine) {
            assert_eq!(rescored.settlement, Some(Settlement::MatchEngine));
            assert!((rescored.ovr_points - original.ovr_points).abs() < 1e-9);
        }
        assert_eq!(game.board.forecasts, after_one_day);
        assert_eq!(game.board.mandates, mandates);
    }

    /// Given a club a player short of a side on the day its league's forecasts are issued
    /// When it is whole again (a signing, or the squad floor's top-up) and the next day passes
    /// Then that club has its forecast too
    #[test]
    fn a_club_short_of_a_side_on_the_day_its_league_is_forecast_gets_its_forecast_once_whole() {
        use crate::test_support::{club_in_442, game_with_user_at_user, natural_eleven};
        let clubs = ["a", "b", "c"];
        let teams = std::iter::once("user")
            .chain(clubs)
            .map(club_in_442)
            .collect();
        let players = clubs
            .iter()
            .flat_map(|id| {
                let squad = natural_eleven(&format!("{id}-p"), id, 65);
                let fielded = if *id == "c" { 10 } else { 11 };
                squad.into_iter().take(fielded)
            })
            .collect();
        let mut game = game_with_user_at_user(teams, players);
        let ids: Vec<String> = clubs.iter().map(|id| (*id).to_string()).collect();
        let start = Utc.with_ymd_and_hms(2026, 9, 12, 12, 0, 0).unwrap();
        game.competitions.push(crate::schedule::generate_league(
            "Test League",
            2026,
            &ids,
            start.into(),
        ));

        super::process_day(&mut game);
        let short_on_the_day = game.board.forecasts.iter().all(|f| f.club_id != "c");
        game.players.extend(natural_eleven("c-p", "c", 65).pop());
        super::process_day(&mut game);

        assert!(short_on_the_day, "c was a player short on the first day");
        let mut forecast_clubs: Vec<&str> = game
            .board
            .forecasts
            .iter()
            .map(|forecast| forecast.club_id.as_str())
            .collect();
        forecast_clubs.sort_unstable();
        assert_eq!(forecast_clubs, clubs);
    }

    /// A player at the user's club, stored at a value of 1, after `finish` ends the day before
    /// `date`; and what he is worth on `date`.
    fn value_and_worth_on_entering(date: Day, finish: impl Fn(&mut Game)) -> (u64, u64) {
        use crate::test_support::{club_in_442, game_with_user_at_user, rated_player};
        let mut player = rated_player("p", "user", Position::Striker, 80);
        player.market_value = 1;
        let mut game = game_with_user_at_user(vec![club_in_442("user")], vec![player]);
        game.clock.current_date = date.previous_day().unwrap().noon().into();

        finish(&mut game);

        assert_eq!(game.clock.today(), date);

        let player = game.players.iter().find(|player| player.id == "p").unwrap();
        (
            player.market_value,
            crate::contracts::worth_on(player, date),
        )
    }

    fn day(year: i32, month: u32, day: u32) -> Day {
        Day::from_ymd(year, month, day).unwrap()
    }

    /// Given a player stored at a value of 1 on 30 June
    /// When the day is simulated
    /// Then 1 July begins with him valued at what he is worth
    #[test]
    fn values_are_updated_as_1_july_begins() {
        let (value, worth) = value_and_worth_on_entering(day(2026, 7, 1), super::process_day);

        assert_eq!(value, worth);
    }

    /// Given a player stored at a value of 1 on 31 December
    /// When the day is simulated
    /// Then 1 January begins with him valued at what he is worth
    #[test]
    fn values_are_updated_as_1_january_begins() {
        let (value, worth) = value_and_worth_on_entering(day(2027, 1, 1), super::process_day);

        assert_eq!(value, worth);
    }

    /// Given a player stored at a value of 1 on 31 December
    /// When the day ends with the user's live match instead of being simulated
    /// Then 1 January begins with him valued at what he is worth all the same
    #[test]
    fn values_are_updated_after_a_day_that_ends_with_a_live_match() {
        let (value, worth) = value_and_worth_on_entering(day(2027, 1, 1), finish_live_match_day);

        assert_eq!(value, worth);
    }

    /// Given a player stored at a value of 1 on the days beside each update day and on the first of
    ///       another month
    /// When each day begins
    /// Then his value is left alone: he is valued on 1 January and 1 July, not as he trains
    #[test]
    fn values_are_left_alone_on_any_other_day() {
        let others = [
            day(2026, 6, 30),
            day(2026, 7, 2),
            day(2026, 8, 1),
            day(2026, 12, 31),
            day(2027, 1, 2),
        ];

        let values = others.map(|date| value_and_worth_on_entering(date, super::process_day).0);

        assert_eq!(values, [1; 5]);
    }

    /// Given an injured player at each of two clubs and one without a club
    /// When a day's recovery is for the first club alone, and then for the whole world
    /// Then only the first club's player gains the first day, and all three gain the second
    #[test]
    fn a_day_of_recovery_is_for_the_clubs_in_scope() {
        use crate::test_support::{club_in_442, game_with_user_at_user, rated_player};
        use crate::training::TrainingScope;
        let mut players: Vec<Player> = ["a", "b", "nobody"]
            .iter()
            .map(|club| rated_player(club, club, Position::Midfielder, 65))
            .collect();
        players[2].team_id = None;
        for player in &mut players {
            player.injury = Some(domain::player::Injury {
                name: "common.injuries.calfStrain".into(),
                days_remaining: 10,
            });
        }
        let mut game = game_with_user_at_user(vec![club_in_442("a"), club_in_442("b")], players);
        let days_left = |game: &Game| -> Vec<Option<u32>> {
            game.players
                .iter()
                .map(|player| player.injury.as_ref().map(|injury| injury.days_remaining))
                .collect()
        };
        let first_club = std::collections::HashSet::from(["a".to_string()]);

        super::progress_injury_recovery(
            &mut game,
            TrainingScope {
                clubs: Some(&first_club),
                raises_attributes: false,
            },
        );
        assert_eq!(days_left(&game), [Some(9), Some(10), Some(10)]);

        super::progress_injury_recovery(&mut game, TrainingScope::WHOLE_WORLD);
        assert_eq!(days_left(&game), [Some(8), Some(9), Some(9)]);
    }

    fn make_team() -> Team {
        let mut team = Team::new(
            "team1".to_string(),
            "Test FC".to_string(),
            "TST".to_string(),
            "England".to_string(),
            "London".to_string(),
            "Stadium".to_string(),
            40_000,
        );
        team.finance = 5_000_000;
        team.wage_budget = 2_000_000;
        team
    }

    fn make_player() -> Player {
        let attrs = PlayerAttributes {
            pace: 65,
            stamina: 65,
            strength: 65,
            agility: 65,
            passing: 65,
            shooting: 65,
            tackling: 65,
            dribbling: 65,
            defending: 65,
            positioning: 65,
            vision: 65,
            decisions: 65,
            composure: 65,
            aggression: 50,
            teamwork: 65,
            leadership: 50,
            handling: 20,
            reflexes: 30,
            aerial: 60,
        };
        let mut player = Player::new(
            "player1".to_string(),
            "Player".to_string(),
            "Test Player".to_string(),
            "1995-01-01".to_string(),
            "GB".to_string(),
            Position::Midfielder,
            attrs,
        );
        player.team_id = Some("team1".to_string());
        player.stage_wage(1_000);
        player
    }

    fn make_staff() -> Staff {
        let mut staff = Staff::new(
            "staff1".to_string(),
            "Staff".to_string(),
            "Coach".to_string(),
            "1980-01-01".to_string(),
            StaffRole::Coach,
            StaffAttributes {
                coaching: 70,
                judging_ability: 50,
                judging_potential: 50,
                physiotherapy: 30,
            },
        );
        staff.team_id = Some("team1".to_string());
        staff.nationality = "GB".to_string();
        staff.wage = 200;
        staff
    }

    const LOANEE: &str = "b-p9";

    /// Lends one of "b"'s players to `borrower` until `days_ahead` days from today.
    fn lend(game: &mut Game, player_id: &str, borrower: &str, days_ahead: u64) {
        let end = game.clock.current_date.date_naive() + chrono::Days::new(days_ahead);
        let loanee = game
            .players
            .iter_mut()
            .find(|player| player.id == player_id)
            .expect("one of b's eleven");
        loanee.team_id = Some(borrower.to_string());
        loanee.active_loan = Some(domain::player::ActiveLoan {
            parent_team_id: "b".to_string(),
            loan_team_id: borrower.to_string(),
            start_date: "2026-07-01".to_string(),
            end_date: end.format("%Y-%m-%d").to_string(),
            wage_contribution_pct: 100,
            buy_option_fee: None,
            loan_start_minutes: 0,
            loan_start_appearances: 0,
            development_reported_minutes: 0,
            development_reported_appearances: 0,
        });
    }

    fn with_a_loan_ending(days_ahead: u64) -> Game {
        let mut game = an_old_save_on_the_editions_opening_day();
        lend(&mut game, LOANEE, "a", days_ahead);
        game
    }

    fn club_of_the_loanee(game: &Game) -> Option<&str> {
        game.players
            .iter()
            .find(|player| player.id == LOANEE)
            .and_then(|player| player.team_id.as_deref())
    }

    /// Given a player on loan until tomorrow
    /// When today is played and the clock reaches tomorrow
    /// Then he is already back at his club, so every screen and match of that day has him there.
    #[test]
    fn a_loan_is_over_as_soon_as_its_last_day_arrives() {
        let mut game = with_a_loan_ending(1);

        super::process_day(&mut game);

        assert_eq!(club_of_the_loanee(&game), Some("b"));
    }

    /// Given a player on loan until tomorrow, and a day whose match the manager played live
    /// When the rest of that day is finished
    /// Then he is back at his club on arriving at tomorrow.
    #[test]
    fn a_loan_is_over_on_arriving_from_a_live_match_day() {
        let mut game = with_a_loan_ending(1);

        finish_live_match_day(&mut game);

        assert_eq!(club_of_the_loanee(&game), Some("b"));
    }

    /// Given a loan ending in two days
    /// When today is played
    /// Then the player is still with the borrower.
    #[test]
    fn a_loan_ending_after_tomorrow_is_left_running() {
        let mut game = with_a_loan_ending(2);

        super::process_day(&mut game);

        assert_eq!(club_of_the_loanee(&game), Some("a"));
    }

    /// Given a loan ending tomorrow
    /// When that day is reached and then played
    /// Then the player has returned once.
    #[test]
    fn a_loan_returns_once() {
        let mut game = with_a_loan_ending(1);

        super::process_day(&mut game);
        super::process_day(&mut game);

        let returns = game
            .players
            .iter()
            .find(|player| player.id == LOANEE)
            .expect("the player exists")
            .movement_history
            .iter()
            .filter(|entry| entry.kind == domain::player::PlayerMovementKind::LoanReturn)
            .count();
        assert_eq!(returns, 1);
    }

    /// The user's club with a borrowed goalkeeper in its saved eleven until tomorrow, and its own
    /// goalkeeper in reserve.
    fn with_a_borrowed_keeper_in_the_saved_eleven() -> Game {
        let mut game = an_old_save_on_the_editions_opening_day();
        game.players
            .extend(crate::test_support::natural_eleven("user-p", "user", 65));
        lend(&mut game, "b-p0", "user", 1);
        let users_club = game.teams.iter_mut().find(|team| team.id == "user");
        users_club.expect("the user's club").starting_xi_ids = std::iter::once("b-p0".to_string())
            .chain((1..11).map(|slot| format!("user-p{slot}")))
            .collect();
        game
    }

    fn assert_the_reserve_keeper_took_the_empty_slot(game: &Game) {
        let users_club = game.teams.iter().find(|team| team.id == "user");
        let expected: Vec<String> = (0..11).map(|slot| format!("user-p{slot}")).collect();
        assert_eq!(
            users_club.expect("the user's club").starting_xi_ids,
            expected
        );
    }

    /// Given a borrowed goalkeeper in the user's saved eleven whose loan ends tomorrow
    /// When today is played
    /// Then the reserve goalkeeper has his slot and the other ten keep theirs.
    #[test]
    fn a_starter_going_back_leaves_the_other_ten_in_their_slots() {
        let mut game = with_a_borrowed_keeper_in_the_saved_eleven();

        super::process_day(&mut game);

        assert_the_reserve_keeper_took_the_empty_slot(&game);
    }

    /// Given a borrowed centre-back in the user's saved eleven whose loan ends tomorrow, three other
    ///       starters injured, and a reserve for each of the four
    /// When today is played
    /// Then the reserve defender has the slot, not the reserve goalkeeper.
    #[test]
    fn a_starter_going_back_gives_his_slot_to_a_player_of_his_line() {
        let mut game = an_old_save_on_the_editions_opening_day();
        let squad = crate::test_support::squad_of_fifteen("user");
        game.players
            .extend(squad.into_iter().filter(|player| player.id != "user-xi2"));
        for injured in ["user-xi0", "user-xi6", "user-xi9"] {
            let player = game.players.iter_mut().find(|p| p.id == injured).unwrap();
            player.injury = Some(domain::player::Injury {
                name: "common.injuries.calfStrain".to_string(),
                days_remaining: 30,
            });
        }
        lend(&mut game, "b-p2", "user", 1);
        let eleven_with = |centre_back: &str| -> Vec<String> {
            (0..11)
                .map(|slot| match slot {
                    2 => centre_back.to_string(),
                    _ => format!("user-xi{slot}"),
                })
                .collect()
        };
        let users_club = game.teams.iter_mut().find(|team| team.id == "user");
        users_club.unwrap().starting_xi_ids = eleven_with("b-p2");

        super::process_day(&mut game);

        let users_club = game.teams.iter().find(|team| team.id == "user");
        assert_eq!(
            users_club.unwrap().starting_xi_ids,
            eleven_with("user-spare1")
        );
    }

    /// Given the same, on a day whose match the manager played live
    /// When the rest of that day is finished
    /// Then the reserve goalkeeper has his slot and the other ten keep theirs.
    #[test]
    fn a_starter_going_back_after_a_live_match_leaves_the_other_ten_in_their_slots() {
        let mut game = with_a_borrowed_keeper_in_the_saved_eleven();

        finish_live_match_day(&mut game);

        assert_the_reserve_keeper_took_the_empty_slot(&game);
    }

    #[test]
    fn finish_live_match_day_runs_weekly_finances_on_monday() {
        let clock = GameClock::new(Utc.with_ymd_and_hms(2025, 6, 16, 12, 0, 0).unwrap());
        let mut manager = Manager::new(
            "mgr1".to_string(),
            "Test".to_string(),
            "Manager".to_string(),
            "1980-01-01".to_string(),
            "England".to_string(),
        );
        manager.hire("team1".to_string());

        let mut game = Game::new(
            clock,
            manager,
            vec![make_team()],
            vec![make_player()],
            vec![make_staff()],
            vec![],
        );
        let initial_finance = game.teams[0].finance;

        finish_live_match_day(&mut game);

        let standing =
            crate::finances::commercial::weekly_commercial(game.teams[0].reputation, None).total();
        assert_eq!(game.teams[0].finance, initial_finance - 1_200 + standing);
    }

    /// Given a cup tie today, a club with a bye to the round after it, and that round due in four
    ///       days
    /// When the tie is played, before the day's other competitions
    /// Then the day's lookups know the club plays again soon, so its league match later today
    ///      picks its side for that
    #[test]
    fn a_cup_round_drawn_today_counts_for_the_days_later_competitions() {
        use crate::test_support::{club_in_442, game_with_user_at_user, natural_eleven};
        use domain::league::{
            CompetitionFormat, Fixture, FixtureCompetition, KnockoutRoundState, League,
        };
        let clubs = ["a", "b", "c"];
        let teams = std::iter::once("user")
            .chain(clubs)
            .map(club_in_442)
            .collect();
        let players = clubs
            .iter()
            .flat_map(|id| natural_eleven(&format!("{id}-p"), id, 65))
            .collect();
        let mut game = game_with_user_at_user(teams, players);
        let today = game.clock.current_date.format("%Y-%m-%d").to_string();
        let mut cup = League::new(
            "cup".to_string(),
            "Cup".to_string(),
            2026,
            &clubs.map(String::from),
        );
        cup.rules.format = CompetitionFormat::Knockout;
        cup.rules.knockout_round_gap_days = 4;
        cup.fixtures = vec![Fixture {
            id: "tie".to_string(),
            competition_id: "cup".to_string(),
            date: today.clone(),
            home_team_id: "a".to_string(),
            away_team_id: "b".to_string(),
            competition: FixtureCompetition::Cup,
            ..Fixture::default()
        }];
        cup.knockout_rounds = vec![KnockoutRoundState {
            id: "cup-round-1".to_string(),
            fixture_ids: vec!["tie".to_string()],
            bye_team_ids: vec!["c".to_string()],
            ..KnockoutRoundState::default()
        }];
        game.competitions.push(cup);
        let mut lookups = super::matchday_lookups::MatchdayLookups::of(&game);
        assert!(
            !lookups.is_congested("c"),
            "the next round is not drawn yet"
        );

        super::simulate_competition_day_with_capture(
            &mut game,
            0,
            &today,
            &mut lookups,
            &mut |_| {},
        );

        assert_eq!(game.competitions[0].fixtures.len(), 2, "the next round");
        assert!(lookups.is_congested("c"));
    }

    /// Given a fixture that cannot be played live and no competition in the
    /// legacy slot to settle it in, when the match is simulated, then the day
    /// goes on: the forfeit that exists so a day always finishes does not
    /// itself panic.
    #[test]
    fn a_fixture_with_no_competition_to_settle_it_in_does_not_stop_the_day() {
        let clock = GameClock::new(Utc.with_ymd_and_hms(2025, 6, 16, 12, 0, 0).unwrap());
        let manager = Manager::new(
            "mgr1".to_string(),
            "Test".to_string(),
            "Manager".to_string(),
            "1980-01-01".to_string(),
            "England".to_string(),
        );
        let mut game = Game::new(clock, manager, vec![make_team()], vec![], vec![], vec![]);
        assert!(game.league.is_none());

        super::simulate_single_match_with_capture(&mut game, 0, None, &mut |_| {});

        assert!(game.league.is_none());
    }
}

// ---------------------------------------------------------------------------
// Matchday simulation using the engine crate
// ---------------------------------------------------------------------------

fn simulate_matchday_with_capture<F>(
    game: &mut Game,
    today: &str,
    lookups: &mut matchday_lookups::MatchdayLookups,
    on_capture: &mut F,
) where
    F: FnMut(StatsState),
{
    info!("[turn] simulate_matchday: {}", today);
    play_scheduled_matches(game, today, None, lookups, on_capture);
    generate_matchday_news(game, today);
}

/// Simulate all scheduled matches for `today`, optionally skipping one fixture
/// (the user's live match). Called by both process_day and advance_time_with_mode.
pub fn simulate_other_matches(game: &mut Game, today: &str, skip_fixture: Option<usize>) {
    simulate_other_matches_with_capture(game, today, skip_fixture, &mut |_| {});
}

pub fn simulate_other_matches_with_capture<F>(
    game: &mut Game,
    today: &str,
    skip_fixture: Option<usize>,
    on_capture: &mut F,
) where
    F: FnMut(StatsState),
{
    let mut lookups = matchday_lookups::MatchdayLookups::of(game);
    play_scheduled_matches(game, today, skip_fixture, &mut lookups, on_capture);
}

/// The matches scheduled `today` in the competition in the legacy slot, but for `skip_fixture`.
fn play_scheduled_matches<F>(
    game: &mut Game,
    today: &str,
    skip_fixture: Option<usize>,
    lookups: &mut matchday_lookups::MatchdayLookups,
    on_capture: &mut F,
) where
    F: FnMut(StatsState),
{
    let fixture_indices: Vec<usize> = game.league.as_ref().map_or(vec![], |league| {
        league
            .fixtures
            .iter()
            .enumerate()
            .filter(|(i, f)| {
                f.date == today
                    && f.status == FixtureStatus::Scheduled
                    && (skip_fixture != Some(*i))
            })
            .map(|(i, _)| i)
            .collect()
    });

    for idx in fixture_indices {
        simulate_single_match_with_capture(game, idx, Some(&mut *lookups), on_capture);
        lookups.after_match_applied(game);
    }
}

fn simulate_single_match_with_capture<F>(
    game: &mut Game,
    idx: usize,
    mut lookups: Option<&mut matchday_lookups::MatchdayLookups>,
    on_capture: &mut F,
) where
    F: FnMut(StatsState),
{
    // One match path. Every club fixture is played by the engine the player
    // watches: eleven starters, a real bench, and a manager on both touchlines
    // reading the game at the same checkpoints. It used to be
    // `engine::simulate_with_rng`, a one-shot with no command loop — so no substitution
    // and no tactical change was possible in any match but the player's own.
    // Extra time, and the engine's own shootout, follow the one knockout
    // predicate inside `play_unwatched_fixture`.
    match live_match_manager::play_unwatched_fixture_with(game, idx, lookups.as_deref_mut()) {
        Ok(played) => post_match::apply_match_report_in(
            game,
            idx,
            (&played.home_team_id, &played.away_team_id),
            &played.report,
            played.expected_points.clone(),
            lookups.as_deref(),
            on_capture,
        ),
        Err(error) => {
            log::error!("[turn] fixture {idx} could not be played ({error})");
            settle_by_forfeit(game, idx);
        }
    }
}
