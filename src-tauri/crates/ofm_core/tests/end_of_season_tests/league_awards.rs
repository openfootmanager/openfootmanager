use super::*;
use domain::league::UnplayedReason;
use domain::player::{PlayerMovementEntry, PlayerMovementKind};
use domain::world_history::HistoricalSeasonAwardsRecord;
use ofm_core::season_awards::compute_division_season_awards;

/// A striker of `team_id` with these goals in `competition_id` over 20 rated matches.
fn scorer(id: &str, team_id: &str, competition_id: &str, goals: u32, rating: f32) -> Player {
    let mut player = make_player(id, id, team_id, Position::Forward);
    player.stats = PlayerSeasonStats {
        appearances: 20,
        goals,
        avg_rating: rating,
        rated_appearances: 20,
        minutes_played: 1800,
        ..PlayerSeasonStats::default()
    };
    player
        .league_stats_by_competition
        .insert(competition_id.into(), player.stats.clone());
    player
}

pub(super) fn recorded<'a>(
    game: &'a Game,
    competition_id: &str,
    season: u32,
) -> &'a HistoricalSeasonAwardsRecord {
    game.world_history
        .league_season_awards(competition_id, season)
        .unwrap_or_else(|| panic!("no awards for {competition_id} in season {season}"))
}

pub(super) fn top_scorer(record: &HistoricalSeasonAwardsRecord) -> (&str, f64) {
    let winner = record.golden_boot.as_ref().expect("a top scorer");
    (winner.player_id.as_str(), winner.value)
}

/// Given the user's division and another that finished the same season, each with its own scorers
/// When the season rolls over
/// Then both leagues' winners are recorded, each from its own players.
#[test]
fn a_league_the_user_is_not_in_records_its_own_winners() {
    let mut game = make_two_division_game("team1");
    game.players.push(scorer("p3", "team3", "eng-2", 30, 8.0));

    process_end_of_season(&mut game);

    assert_eq!(top_scorer(recorded(&game, "eng-1", 1)), ("p1", 20.0));
    let second = recorded(&game, "eng-2", 1);
    assert_eq!(top_scorer(second), ("p3", 30.0));
    assert_eq!(second.player_of_year.as_ref().unwrap().player_id, "p3");
}

/// Given a league with one match of its season settled by scoreline, and another played in full
/// When the season rolls over
/// Then the first keeps its manager award and has no player award, and the second has its scorer.
#[test]
fn a_league_with_a_match_settled_by_scoreline_has_no_player_awards() {
    let mut game = make_two_division_game("team1");
    game.sync_user_manager_record();
    game.players.push(scorer("p3", "team3", "eng-2", 30, 8.0));
    let result = game.competitions[0].fixtures[0].result.as_mut().unwrap();
    result.report = None;

    process_end_of_season(&mut game);

    let first = recorded(&game, "eng-1", 1);
    assert!(first.manager_of_season.is_some());
    assert_eq!(
        [
            &first.golden_boot,
            &first.assist_king,
            &first.player_of_year,
            &first.clean_sheet_king,
            &first.most_appearances,
            &first.young_player,
        ],
        [&None; 6]
    );
    assert_eq!(top_scorer(recorded(&game, "eng-2", 1)), ("p3", 30.0));
}

/// Given the user's league over, with one match of its season settled by scoreline
/// When the season rolls over
/// Then the season-end screen has the record's winners: a manager and no player. No news article
///      names a top scorer.
#[test]
fn the_season_end_screen_names_no_player_the_record_does_not() {
    let mut game = make_two_division_game("team1");
    game.sync_user_manager_record();
    let result = game.competitions[0].fixtures[0].result.as_mut().unwrap();
    result.report = None;

    let summary = process_end_of_season(&mut game);

    let record = recorded(&game, "eng-1", 1);
    assert!(record.manager_of_season.is_some());
    assert_eq!(
        &summary.season_awards.winners(1, Some("eng-1".into())),
        record
    );
    assert_eq!(summary.golden_boot_player, "");
    assert!(
        !game
            .news
            .iter()
            .any(|article| article.id.starts_with("season_awards_"))
    );
}

/// The user's league over, its first match given a score for `reason` and not played, and the season
/// rolled over: the top scorer on record, and the one the season-end screen names.
fn top_scorers_with_a_match_unplayed(reason: UnplayedReason) -> (Option<String>, String) {
    let mut game = make_two_division_game("team1");
    let result = game.competitions[0].fixtures[0].result.as_mut().unwrap();
    result.report = None;
    result.unplayed = Some(reason);

    let summary = process_end_of_season(&mut game);

    let on_record = recorded(&game, "eng-1", 1).golden_boot.as_ref();
    (
        on_record.map(|winner| winner.player_name.clone()),
        summary.golden_boot_player,
    )
}

/// Given the user's league over, with one match missed on its day and settled on a load
/// When the season rolls over
/// Then its top scorer is on record, and the season-end screen names the same one.
#[test]
fn a_match_missed_on_its_day_costs_the_users_league_no_award() {
    let (on_record, on_screen) = top_scorers_with_a_match_unplayed(UnplayedReason::MissedDay);

    assert!(!on_screen.is_empty());
    assert_eq!(on_record, Some(on_screen));
}

/// The user's league over, both its matches unplayed for `reason`, the second on `matchday`, and the
/// season rolled over: the top scorer on record, and the one the season-end screen names.
fn top_scorers_with_two_matches_unplayed(
    reason: UnplayedReason,
    matchday: u32,
) -> (Option<String>, String) {
    let mut game = make_two_division_game("team1");
    game.competitions[0].fixtures[1].matchday = matchday;
    for fixture in &mut game.competitions[0].fixtures {
        let result = fixture.result.as_mut().unwrap();
        result.report = None;
        result.unplayed = Some(reason);
    }

    let summary = process_end_of_season(&mut game);

    let on_record = recorded(&game, "eng-1", 1).golden_boot.as_ref();
    (
        on_record.map(|winner| winner.player_name.clone()),
        summary.golden_boot_player,
    )
}

/// Given the user's league over, with two matches of one matchday missed
/// When the season rolls over
/// Then its top scorer is on record, and the season-end screen names the same one.
#[test]
fn a_missed_matchday_costs_the_users_league_no_award() {
    let (on_record, on_screen) =
        top_scorers_with_two_matches_unplayed(UnplayedReason::MissedDay, 1);

    assert!(!on_screen.is_empty());
    assert_eq!(on_record, Some(on_screen));
}

/// Given the user's league over, with matches of two matchdays missed
/// When the season rolls over
/// Then no top scorer is on record or on the season-end screen.
#[test]
fn matches_missed_on_two_matchdays_leave_the_users_league_without_a_top_scorer() {
    let top_scorers = top_scorers_with_two_matches_unplayed(UnplayedReason::MissedDay, 2);

    assert_eq!(top_scorers, (None, String::new()));
}

/// Given the user's league over, with matches of two matchdays a side could not be fielded for
/// When the season rolls over
/// Then its top scorer is on record, and the season-end screen names the same one: only matches
///      missed on their day are limited.
#[test]
fn sides_that_could_not_be_fielded_on_two_matchdays_cost_the_users_league_no_award() {
    let (on_record, on_screen) =
        top_scorers_with_two_matches_unplayed(UnplayedReason::NoSideToField, 2);

    assert!(!on_screen.is_empty());
    assert_eq!(on_record, Some(on_screen));
}

/// Given the user's league over, with one match a side could not be fielded for
/// When the season rolls over
/// Then its top scorer is on record, and the season-end screen names the same one.
#[test]
fn a_match_a_side_could_not_be_fielded_for_costs_the_users_league_no_award() {
    let (on_record, on_screen) = top_scorers_with_a_match_unplayed(UnplayedReason::NoSideToField);

    assert!(!on_screen.is_empty());
    assert_eq!(on_record, Some(on_screen));
}

/// Given the user's league over, with a match given a score because it fell before the career
/// When the season rolls over
/// Then no top scorer is on record or on the season-end screen.
#[test]
fn a_match_from_before_the_career_leaves_the_users_league_without_a_top_scorer() {
    let top_scorers = top_scorers_with_a_match_unplayed(UnplayedReason::BeforeTheCareer);

    assert_eq!(top_scorers, (None, String::new()));
}

/// Given a player with 4 league goals and 26 in all, the rest scored in a cup, and a rival with 9
///      league goals
/// When the season rolls over
/// Then the league's top scorer is the rival: the cup goals don't count.
#[test]
fn a_leagues_awards_count_only_its_own_matches() {
    let mut game = make_two_division_game("team1");
    let mut cup_star = scorer("cup-star", "team3", "eng-2", 4, 7.0);
    cup_star.stats.goals = 26;
    game.players.push(cup_star);
    game.players
        .push(scorer("league-star", "team4", "eng-2", 9, 7.0));

    process_end_of_season(&mut game);

    assert_eq!(
        top_scorer(recorded(&game, "eng-2", 1)),
        ("league-star", 9.0)
    );
}

/// Given a foreign league on another season number that finished before the user's rollover
/// When the user's season rolls over
/// Then its awards are kept under its own season, not the user's.
#[test]
fn a_foreign_leagues_awards_are_kept_under_its_own_season() {
    let mut game = make_two_division_game("team1");
    let mut foreign = game.competitions[1].clone();
    foreign.id = "bra-1".into();
    foreign.country_id = Some("BR".into());
    foreign.season = 7;
    foreign.participant_ids = vec!["bra-a".into(), "bra-b".into()];
    foreign.standings = vec![
        make_standing("bra-a", 1, 0, 0, 3, 0),
        make_standing("bra-b", 0, 0, 1, 0, 3),
    ];
    foreign.fixtures = vec![make_completed_fixture("b1", "bra-a", "bra-b", 3, 0)];
    game.teams
        .extend([make_club("bra-a", "BR", 500), make_club("bra-b", "BR", 500)]);
    game.players
        .push(scorer("bra-star", "bra-a", "bra-1", 11, 7.4));
    game.competitions.push(foreign);

    process_end_of_season(&mut game);

    assert_eq!(top_scorer(recorded(&game, "bra-1", 7)), ("bra-star", 11.0));
    assert_eq!(game.world_history.league_season_awards("bra-1", 1), None);
}

/// Given a country whose season is split into two leagues between the same clubs
/// When the season rolls over
/// Then each half has its own winners, though prize money counts the division once.
#[test]
fn both_halves_of_a_split_season_record_their_winners() {
    let mut game = make_two_division_game("team1");
    let mut closing = game.competitions[1].clone();
    closing.id = "eng-2-closing".into();
    for fixture in &mut closing.fixtures {
        fixture.id = format!("closing-{}", fixture.id);
        fixture.date = "2025-12-01".into();
    }
    game.competitions.push(closing);
    game.players
        .push(scorer("opening-star", "team3", "eng-2", 12, 7.0));
    game.players
        .push(scorer("closing-star", "team4", "eng-2-closing", 8, 7.0));

    process_end_of_season(&mut game);

    assert_eq!(
        top_scorer(recorded(&game, "eng-2", 1)),
        ("opening-star", 12.0)
    );
    assert_eq!(
        top_scorer(recorded(&game, "eng-2-closing", 1)),
        ("closing-star", 8.0)
    );
}

/// The two English divisions, finished, and a Brazilian league with a match still to play.
fn game_with_a_league_still_being_played() -> Game {
    let mut game = make_two_division_game("team1");
    game.teams
        .extend([make_club("bra-a", "BR", 500), make_club("bra-b", "BR", 500)]);
    let mut foreign = first_division("bra-1", "BR", "south-america", &["bra-a", "bra-b"]);
    let mut to_come = make_completed_fixture("to-come", "bra-b", "bra-a", 0, 0);
    to_come.status = FixtureStatus::Scheduled;
    to_come.result = None;
    to_come.date = "2026-08-01".into();
    foreign.fixtures = vec![
        make_completed_fixture("past", "bra-a", "bra-b", 2, 0),
        to_come,
    ];
    game.competitions.push(foreign);
    game
}

pub(super) fn spring() -> Game {
    let mut game = game_with_a_league_still_being_played();
    game.seed = 57;
    game.competitions[2].season = 2026;
    game.competitions[2].fixtures[1].date = "2026-08-15".into();
    game.competitions[2].fixtures[0].date = "2026-02-01".into();
    game.competitions[2].season_start_month = 2;
    game.competitions[2].season_start_day = 1;
    for fixture in &mut game.competitions[2].fixtures {
        fixture.competition_id = "bra-1".into();
    }
    game
}

pub(super) fn advance_in_may(game: &mut Game, year: i32) {
    game.clock.current_date = Day::from_ymd(year, 5, 20).unwrap().noon();
    play_out(game, "eng-1");
    play_out(game, "eng-2");
    advance_to_next_season(game).unwrap();
}

pub(super) fn play_out(game: &mut Game, competition_id: &str) {
    let league = game
        .competitions
        .iter_mut()
        .find(|competition| competition.id == competition_id)
        .unwrap();
    for fixture in &mut league.fixtures {
        fixture.status = FixtureStatus::Completed;
        // A report, as a match that was played has: a result without one costs the league its awards.
        fixture.result.get_or_insert_with(|| MatchResult {
            report: Some(Default::default()),
            ..MatchResult::default()
        });
    }
}

// A free agent still retires on the global date. His old league needs his figures until it ends.
pub(super) fn released_scorer(id: &str, goals: u32) -> Player {
    let mut released = veteran(id, "bra-a", "bra-1", goals);
    released
        .record_movement(PlayerMovementEntry {
            from_team_id: Some("bra-a".into()),
            ..PlayerMovementEntry::new("2026-05-01", PlayerMovementKind::Released)
        })
        .unwrap();
    released.team_id = None;
    released
}

pub(super) fn veteran(id: &str, team_id: &str, competition_id: &str, goals: u32) -> Player {
    let mut player = scorer(id, team_id, competition_id, goals, 7.0);
    player.date_of_birth = "1980-01-01".into();
    player
}

pub(super) fn assert_retired(game: &Game, id: &str) {
    assert!(game.players.iter().all(|player| player.id != id));
    assert!(game.retired_players.iter().any(|player| player.id == id));
}

/// Given another country's league with a match still to play when the user's season ends
/// When the user's season rolls over, and that league finishes before the next rollover
/// Then nothing is recorded for it at the first, and its whole season is at the second.
#[test]
fn a_league_still_being_played_is_recorded_when_it_finishes() {
    let mut game = game_with_a_league_still_being_played();
    game.players
        .push(scorer("bra-star", "bra-a", "bra-1", 11, 7.4));

    process_end_of_season(&mut game);
    assert_eq!(game.world_history.league_season_awards("bra-1", 1), None);

    play_out(&mut game, "bra-1");
    process_end_of_season(&mut game);

    assert_eq!(top_scorer(recorded(&game, "bra-1", 1)), ("bra-star", 11.0));
}

/// Given a veteran leading a league that is still being played, ahead of a younger scorer
/// When the user's rollover retires him, and the league then finishes
/// Then he is its top scorer, with his name and the club he played for, though he is no longer
///      among the players.
#[test]
fn a_top_scorer_retired_before_his_league_ends_still_wins() {
    let mut game = game_with_a_league_still_being_played();
    game.players.push(released_scorer("veteran", 30));
    game.players
        .push(scorer("runner-up", "bra-b", "bra-1", 11, 6.8));

    process_end_of_season(&mut game);
    assert_retired(&game, "veteran");
    play_out(&mut game, "bra-1");
    process_end_of_season(&mut game);

    let record = recorded(&game, "bra-1", 1);
    let winner = record.golden_boot.as_ref().unwrap();
    assert_eq!(top_scorer(record), ("veteran", 30.0));
    assert_eq!(winner.player_name, "veteran");
    assert_eq!(winner.team_id, "bra-a");
    assert_eq!(winner.team_name, club_name(&game, "bra-a"));
    assert_eq!(record.player_of_year.as_ref().unwrap().player_id, "veteran");
}

/// Has his season in `competition_id` say which club he last played for in it, as a match counted
/// for it does.
fn last_played_for(player: &mut Player, competition_id: &str, club: &str) {
    let league_stats = player.league_stats_by_competition.get_mut(competition_id);
    league_stats.expect("his league season").last_club_id = Some(club.into());
}

/// A scorer who played for bra-a, passed through bra-b without playing there, then was released.
fn scorer_released_after_intermediate_club(id: &str) -> Player {
    let mut player = scorer(id, "bra-a", "bra-1", 30, 7.0);
    last_played_for(&mut player, "bra-1", "bra-a");
    player
        .record_movement(PlayerMovementEntry {
            from_team_id: Some("bra-a".into()),
            to_team_id: Some("bra-b".into()),
            ..PlayerMovementEntry::new("2026-04-01", PlayerMovementKind::PermanentTransfer)
        })
        .unwrap();
    player.team_id = Some("bra-b".into());
    player
        .record_movement(PlayerMovementEntry {
            from_team_id: Some("bra-b".into()),
            ..PlayerMovementEntry::new("2026-05-01", PlayerMovementKind::Released)
        })
        .unwrap();
    player.team_id = None;
    player
}

fn sign_abroad(player: &mut Player) {
    player
        .record_movement(PlayerMovementEntry {
            to_team_id: Some("team1".into()),
            ..PlayerMovementEntry::new("2026-05-02", PlayerMovementKind::FreeAgentSigning)
        })
        .unwrap();
    player.team_id = Some("team1".into());
}

/// Given an active leading scorer released with no current club,
/// when the division finishes and its awards are recorded,
/// then he is still a free agent on the Golden Boot record.
#[test]
fn an_active_released_top_scorer_is_recorded_as_a_free_agent() {
    let mut game = game_with_a_league_still_being_played();
    let mut released = scorer_released_after_intermediate_club("released-active");
    released.date_of_birth = "2005-01-01".into();
    game.players.push(released);
    play_out(&mut game, "bra-1");
    process_end_of_season(&mut game);

    let winner = recorded(&game, "bra-1", 1).golden_boot.as_ref().unwrap();
    assert_eq!(
        (winner.player_id.as_str(), winner.value),
        ("released-active", 30.0)
    );
    assert_eq!(
        (winner.team_id.as_str(), winner.team_name.as_str()),
        ("", "")
    );
    assert!(
        game.players
            .iter()
            .any(|player| player.id == "released-active")
    );
}

/// Given a leading scorer who moved abroad after never playing for the intermediate club,
/// when the user's season resets and his former division finishes later,
/// then the retained league record still credits the club he played for.
#[test]
fn a_scorers_former_club_survives_a_rollover_while_his_division_is_still_playing() {
    let mut game = game_with_a_league_still_being_played();
    let mut moved = scorer_released_after_intermediate_club("moved-active");
    moved.date_of_birth = "2005-01-01".into();
    sign_abroad(&mut moved);
    game.players.push(moved);
    process_end_of_season(&mut game);
    let player = game
        .players
        .iter()
        .find(|player| player.id == "moved-active")
        .unwrap();
    assert_eq!(player.stats.appearances, 0);
    assert!(player.season_stints.closed.is_empty());
    play_out(&mut game, "bra-1");
    process_end_of_season(&mut game);

    let winner = recorded(&game, "bra-1", 1).golden_boot.as_ref().unwrap();
    assert_eq!(
        (winner.player_id.as_str(), winner.value),
        ("moved-active", 30.0)
    );
    assert_eq!(winner.team_id, "bra-a");
    assert_eq!(winner.team_name, club_name(&game, "bra-a"));
}

/// Given a leading scorer who retired after moving abroad through an intermediate club,
/// when his former division finishes after retirement,
/// then his archived award credits the club where he played.
#[test]
fn a_retired_scorer_who_never_played_for_the_intermediate_club_keeps_his_playing_club() {
    let mut game = game_with_a_league_still_being_played();
    let mut moved = scorer_released_after_intermediate_club("moved-retired");
    moved.date_of_birth = "1980-01-01".into();
    sign_abroad(&mut moved);
    game.players.push(moved);
    process_end_of_season(&mut game);
    assert_retired(&game, "moved-retired");
    play_out(&mut game, "bra-1");
    process_end_of_season(&mut game);

    let winner = recorded(&game, "bra-1", 1).golden_boot.as_ref().unwrap();
    assert_eq!(
        (winner.player_id.as_str(), winner.value),
        ("moved-retired", 30.0)
    );
    assert_eq!(winner.team_id, "bra-a");
    assert_eq!(winner.team_name, club_name(&game, "bra-a"));
}

/// Given a released leading scorer who never played for the intermediate club,
/// when he retires without another contract and the division finishes,
/// then his archived award credits the club where he played.
#[test]
fn a_released_retired_scorer_is_not_credited_to_the_intermediate_club() {
    let mut game = game_with_a_league_still_being_played();
    let mut released = scorer_released_after_intermediate_club("released-retired");
    released.date_of_birth = "1980-01-01".into();
    game.players.push(released);
    process_end_of_season(&mut game);
    assert_retired(&game, "released-retired");
    play_out(&mut game, "bra-1");
    process_end_of_season(&mut game);

    let winner = recorded(&game, "bra-1", 1).golden_boot.as_ref().unwrap();
    assert_eq!(
        (winner.player_id.as_str(), winner.value),
        ("released-retired", 30.0)
    );
    assert_eq!(winner.team_id, "bra-a");
    assert_eq!(winner.team_name, club_name(&game, "bra-a"));
}

/// Given a veteran who moved abroad before retiring midway through his former league's season,
/// when that league finishes after he has retired,
/// then its recorded top scorer names the club where he played in that league.
#[test]
fn a_retired_scorer_who_moved_abroad_is_credited_to_his_former_club() {
    let mut game = game_with_a_league_still_being_played();
    let mut moved = veteran("moved", "team1", "bra-1", 30);
    moved
        .record_movement(PlayerMovementEntry {
            from_team_id: Some("bra-a".into()),
            to_team_id: Some("team1".into()),
            ..PlayerMovementEntry::new("2026-04-01", PlayerMovementKind::PermanentTransfer)
        })
        .unwrap();
    game.players.push(moved);

    process_end_of_season(&mut game);
    assert_retired(&game, "moved");
    play_out(&mut game, "bra-1");
    process_end_of_season(&mut game);

    let winner = recorded(&game, "bra-1", 1).golden_boot.as_ref().unwrap();
    assert_eq!(winner.player_id, "moved");
    assert_eq!(winner.value, 30.0);
    assert_eq!(winner.team_id, "bra-a");
    assert_eq!(winner.team_name, club_name(&game, "bra-a"));
}

/// The top scorer of a league still being played, who was at bra-a when the user's season ended, and
/// then left for a club abroad through bra-b, where he did not play. `arrived` is the day he came to
/// bra-a, when it was during that season.
fn top_scorer_gone_abroad_since_the_rollover(arrived: Option<&str>) -> Game {
    let mut game = game_with_a_league_still_being_played();
    let mut star = scorer("star", "bra-a", "bra-1", 30, 7.0);
    last_played_for(&mut star, "bra-1", "bra-a");
    star.season_stints.since = arrived.map(str::to_string);
    game.players.push(star);
    process_end_of_season(&mut game);

    let star = game.players.iter_mut().find(|p| p.id == "star").unwrap();
    for (day, from, to) in [
        ("2026-06-01", "bra-a", "bra-b"),
        ("2026-06-02", "bra-b", "team1"),
    ] {
        star.record_movement(PlayerMovementEntry {
            from_team_id: Some(from.into()),
            to_team_id: Some(to.into()),
            ..PlayerMovementEntry::new(day, PlayerMovementKind::PermanentTransfer)
        })
        .unwrap();
        star.team_id = Some(to.into());
    }
    game
}

/// Given a top scorer whose figures the user's season end has closed, in a career row without a day
/// When he goes abroad through a club of his league he never plays for, and the league then finishes
/// Then his award names the club he played for in it.
#[test]
fn a_scorer_who_leaves_after_the_rollover_is_credited_to_the_club_he_played_for() {
    let mut game = top_scorer_gone_abroad_since_the_rollover(None);

    play_out(&mut game, "bra-1");
    process_end_of_season(&mut game);

    let winner = recorded(&game, "bra-1", 1).golden_boot.as_ref().unwrap();
    assert_eq!((winner.player_id.as_str(), winner.value), ("star", 30.0));
    assert_eq!(winner.team_id, "bra-a");
    assert_eq!(winner.team_name, club_name(&game, "bra-a"));
}

/// Given a top scorer who came to his club during the season and has gone abroad since the rollover
/// When the manager takes a job in a league that is on another season number
/// Then the league's awards still name the club he played for, as they did before.
#[test]
fn the_managers_next_job_does_not_change_the_club_a_scorer_is_credited_to() {
    let mut game = top_scorer_gone_abroad_since_the_rollover(Some("2026-01-10"));
    let season_of = |id: &str| {
        let mut leagues = game.competitions.iter();
        leagues.find(|league| league.id == id).unwrap().season
    };
    assert_ne!(season_of("eng-1"), season_of("bra-1"));

    for job in ["team1", "bra-b"] {
        game.manager.team_id = Some(job.into());
        let mut leagues = game.competitions.iter();
        let league = leagues.find(|league| league.id == "bra-1").unwrap();
        let awards = compute_division_season_awards(&game, league);
        let winner = &awards.golden_boot[0];
        assert_eq!(
            (winner.player_id.as_str(), winner.team_id.as_str()),
            ("star", "bra-a"),
            "with the manager at {job}"
        );
    }
}

fn club_name(game: &Game, id: &str) -> String {
    let club = game.teams.iter().find(|team| team.id == id);
    club.expect("the club").name.clone()
}

pub(super) fn brazilian_loan(end: &str) -> domain::player::ActiveLoan {
    domain::player::ActiveLoan {
        parent_team_id: "team3".into(),
        loan_team_id: "bra-a".into(),
        start_date: "2026-01-10".into(),
        end_date: end.into(),
        wage_contribution_pct: 100,
        buy_option_fee: None,
        previous_seasons_minutes: 0,
        previous_seasons_appearances: 0,
        loan_start_minutes: 0,
        loan_start_appearances: 0,
        development_reported_minutes: 0,
        development_reported_appearances: 0,
    }
}

/// Given a veteran on loan at a club whose league is still being played
/// When his owner's season ends and then the borrower's finishes
/// Then his award names the club that had borrowed him, where he played, not his own.
#[test]
fn a_retired_loanees_award_names_the_club_he_played_for() {
    let mut game = spring();
    let mut loanee = veteran("loanee", "bra-a", "bra-1", 30);
    loanee.active_loan = Some(brazilian_loan("2027-12-31"));
    game.players.push(loanee);

    advance_to_next_season(&mut game).unwrap();
    let playing = game.players.iter().find(|p| p.id == "loanee").unwrap();
    assert_eq!(playing.team_id.as_deref(), Some("bra-a"));
    assert_eq!(playing.contract_club_id(), Some("team3"));
    play_out(&mut game, "bra-1");
    advance_in_may(&mut game, 2027);
    assert_retired(&game, "loanee");
    let winner = recorded(&game, "bra-1", 2026).golden_boot.clone().unwrap();
    assert_eq!(
        (winner.player_id.as_str(), winner.team_id.as_str()),
        ("loanee", "bra-a")
    );
}

/// Given a loanee who already waited once, when he retires with his new league
/// still running, then the eventual top scorer award names the borrowing club.
#[test]
fn a_loanee_who_retires_before_the_final_wins_for_the_borrowing_club() {
    let mut game = spring();
    let mut loanee = veteran("loanee", "bra-a", "bra-1", 30);
    loanee.season_stints.retirement_deferred = true;
    loanee.active_loan = Some(brazilian_loan("2026-12-31"));
    assert_eq!(loanee.contract_club_id(), Some("team3"));
    game.players.push(loanee);
    game.players
        .push(scorer("runner-up", "bra-b", "bra-1", 12, 7.0));

    advance_to_next_season(&mut game).unwrap();
    assert_retired(&game, "loanee");
    let contender = game
        .world_history
        .departed_contenders
        .iter()
        .find(|c| c.player_id == "loanee" && c.competition_id == "bra-1")
        .expect("the unfinished league must keep its leading scorer");
    assert_eq!(contender.team_id.as_deref(), Some("bra-a"));

    play_out(&mut game, "bra-1");
    advance_in_may(&mut game, 2027);
    let record = recorded(&game, "bra-1", 2026);
    assert_eq!(top_scorer(record), ("loanee", 30.0));
    let winner = record.golden_boot.as_ref().unwrap();
    assert_eq!(winner.team_id, "bra-a");
    assert_eq!(winner.team_name, club_name(&game, "bra-a"));
}

/// Given one veteran in a league that finished and one released by a league still being played
/// When the rollover retires both, and the second league then finishes
/// Then only the second is kept for his league's awards, and no one is once they are recorded.
#[test]
fn a_retiree_is_kept_only_until_his_league_is_recorded() {
    let mut game = game_with_a_league_still_being_played();
    game.players.push(veteran("done", "team3", "eng-2", 30));
    game.players.push(released_scorer("waiting", 30));

    process_end_of_season(&mut game);
    assert_retired(&game, "done");
    let kept: Vec<&str> = game
        .world_history
        .departed_contenders
        .iter()
        .map(|contender| contender.player_id.as_str())
        .collect();
    assert_eq!(kept, ["waiting"]);

    play_out(&mut game, "bra-1");
    process_end_of_season(&mut game);
    assert_eq!(top_scorer(recorded(&game, "bra-1", 1)), ("waiting", 30.0));
    assert!(game.world_history.departed_contenders.is_empty());
}

/// The record of a league that finishes after the user's rollover, its scorers level on 20 goals and
/// 20 appearances and in the roster in this order, behind a player who retires without having played
/// in it. The veteran has `assists` and retires at that rollover.
fn record_of_a_tie(roster: [&str; 2], assists: u32) -> HistoricalSeasonAwardsRecord {
    let mut game = game_with_a_league_still_being_played();
    let mut idle = released_scorer("idle", 0);
    idle.league_stats_by_competition.clear();
    game.players.insert(0, idle);
    for (index, id) in roster.into_iter().enumerate() {
        let player = match id {
            "veteran" => {
                let mut veteran = released_scorer(id, 20);
                let in_the_league = veteran.league_stats_by_competition.get_mut("bra-1");
                in_the_league.expect("his stats").assists = assists;
                veteran
            }
            _ => scorer(id, "bra-b", "bra-1", 20, 7.0),
        };
        game.players.insert(index + 1, player);
    }

    process_end_of_season(&mut game);
    assert_retired(&game, "idle");
    assert_retired(&game, "veteran");
    play_out(&mut game, "bra-1");
    process_end_of_season(&mut game);

    recorded(&game, "bra-1", 1).clone()
}

fn most_appearances(record: &HistoricalSeasonAwardsRecord) -> &str {
    let winner = record.most_appearances.as_ref();
    &winner.expect("a player with the most").player_id
}

/// Given a veteran level with another on appearances and ahead of him in the roster, which settles
///       that tie
/// When he retires before their league ends
/// Then he still wins it.
#[test]
fn retiring_does_not_cost_a_player_a_tie_he_was_winning() {
    let record = record_of_a_tie(["veteran", "rival"], 0);

    assert_eq!(most_appearances(&record), "veteran");
}

/// Given a veteran level with another on appearances and behind him in the roster, which settles
///       that tie
/// When he retires before their league ends
/// Then the other still wins it.
#[test]
fn retiring_does_not_win_a_player_a_tie_he_was_losing() {
    let record = record_of_a_tie(["rival", "veteran"], 0);

    assert_eq!(most_appearances(&record), "rival");
}

/// Given a veteran level on goals with a rival whose name sorts first, and the two in the roster in
///       either order
/// When he retires before their league ends, with an assist more or with none
/// Then the assist makes him its top scorer, and without one the rival is: neither his leaving nor
///      the roster has a say
#[test]
fn a_retiree_level_on_goals_is_ranked_by_his_assists() {
    for roster in [["veteran", "rival"], ["rival", "veteran"]] {
        let with_an_assist = record_of_a_tie(roster, 1);
        let with_none = record_of_a_tie(roster, 0);

        assert_eq!(top_scorer(&with_an_assist), ("veteran", 20.0));
        assert_eq!(top_scorer(&with_none), ("rival", 20.0));
    }
}

/// Given a veteran released by his club while its league is still being played, its top scorer
/// When he retires without a club, and the league then finishes
/// Then his award names the club he scored for.
#[test]
fn a_top_scorer_released_before_he_retired_is_credited_to_the_club_he_left() {
    let mut game = game_with_a_league_still_being_played();
    let released = released_scorer("released", 30);
    game.players.push(released);

    process_end_of_season(&mut game);
    assert_retired(&game, "released");
    play_out(&mut game, "bra-1");
    process_end_of_season(&mut game);

    let winner = recorded(&game, "bra-1", 1).golden_boot.clone().unwrap();
    assert_eq!(winner.player_id, "released");
    assert_eq!(winner.team_id, "bra-a");
    assert_eq!(winner.team_name, club_name(&game, "bra-a"));
}

/// Given a retiree kept for a league that never finishes
/// When the user's seasons go on rolling over
/// Then he is still kept within a year of leaving, and no longer after it.
#[test]
fn a_retiree_of_a_league_that_never_finishes_is_kept_for_a_year() {
    let mut game = game_with_a_league_still_being_played();
    game.players.push(released_scorer("waiting", 30));
    process_end_of_season(&mut game);
    let left_on = game.world_history.departed_contenders[0].left_on.clone();
    let left_on = Day::parse_lenient(&left_on).unwrap();
    let mut kept_after = |days: i64| {
        let days_so_far = game.clock.today().days_since(left_on);
        game.clock.advance_days(days - days_so_far);
        process_end_of_season(&mut game);
        game.world_history.departed_contenders.len()
    };

    assert_eq!(kept_after(360), 1);
    assert_eq!(kept_after(366), 0);
}

/// Given a retiree kept for a league's season that was never finished
/// When the league has gone on to another season
/// Then he is dropped, and not counted in the season he took no part in.
#[test]
fn a_retiree_is_not_kept_for_his_leagues_next_season() {
    let mut game = game_with_a_league_still_being_played();
    game.players.push(released_scorer("veteran", 30));
    process_end_of_season(&mut game);
    assert_eq!(game.world_history.departed_contenders.len(), 1);

    let league = game
        .competitions
        .iter_mut()
        .find(|competition| competition.id == "bra-1")
        .unwrap();
    league.season += 1;
    play_out(&mut game, "bra-1");
    process_end_of_season(&mut game);

    assert_eq!(recorded(&game, "bra-1", 2).golden_boot, None);
    assert!(game.world_history.departed_contenders.is_empty());
}

/// Given two leagues still being played, one of them led by a veteran the rollover retires
/// When both finish
/// Then the other league's top scorer is its own, not the retiree, who never played in it.
#[test]
fn a_retiree_wins_nothing_in_a_league_he_did_not_play_in() {
    let mut game = game_with_a_league_still_being_played();
    let mut other = game
        .competitions
        .iter()
        .find(|competition| competition.id == "bra-1")
        .unwrap()
        .clone();
    other.id = "arg-1".into();
    other.country_id = Some("AR".into());
    other.participant_ids = vec!["arg-a".into(), "arg-b".into()];
    for entry in &mut other.standings {
        entry.team_id = entry.team_id.replace("bra", "arg");
    }
    for fixture in &mut other.fixtures {
        fixture.id = format!("arg-{}", fixture.id);
        fixture.home_team_id = fixture.home_team_id.replace("bra", "arg");
        fixture.away_team_id = fixture.away_team_id.replace("bra", "arg");
    }
    game.competitions.push(other);
    game.teams
        .extend([make_club("arg-a", "AR", 500), make_club("arg-b", "AR", 500)]);
    game.players.push(released_scorer("veteran", 30));
    game.players
        .push(scorer("arg-star", "arg-a", "arg-1", 11, 7.4));

    process_end_of_season(&mut game);
    assert_retired(&game, "veteran");
    play_out(&mut game, "bra-1");
    play_out(&mut game, "arg-1");
    process_end_of_season(&mut game);

    assert_eq!(top_scorer(recorded(&game, "arg-1", 1)), ("arg-star", 11.0));
    assert_eq!(top_scorer(recorded(&game, "bra-1", 1)), ("veteran", 30.0));
}

/// Given a player who moved between divisions mid-season: 10 goals in the first, 6 in the second
/// When the season rolls over
/// Then he counts in the second for his 6 there, not his 16 in all.
#[test]
fn a_players_matches_in_a_league_are_counted_once() {
    let mut game = make_two_division_game("team1");
    let mut mover = scorer("mover", "team3", "eng-2", 6, 7.0);
    mover.league_stats_by_competition.insert(
        "eng-1".into(),
        PlayerSeasonStats {
            appearances: 10,
            goals: 10,
            ..PlayerSeasonStats::default()
        },
    );
    mover.stats.goals = 16;
    game.players.push(mover);

    process_end_of_season(&mut game);

    assert_eq!(top_scorer(recorded(&game, "eng-2", 1)), ("mover", 6.0));
    assert_eq!(top_scorer(recorded(&game, "eng-1", 1)), ("p1", 20.0));
}
