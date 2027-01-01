//! When the season ends for a manager between clubs, and which league decides it.

use super::*;
use ofm_core::end_of_season::season_tables;
use ofm_core::season_context::derive_season_context;
use ofm_core::world_cup::{
    is_world_cup_qualifying, process_world_cup_fixtures_due, schedule_world_cup_qualifying,
};

fn add_qualifying(game: &mut Game) {
    game.seed = 17;
    game.clock = GameClock::new(Utc.with_ymd_and_hms(2025, 6, 2, 12, 0, 0).unwrap());
    let windows = ofm_core::national_team::international_window_dates(
        domain::date::Day::from_ymd(2024, 8, 1).unwrap(),
    );
    schedule_world_cup_qualifying(game, 2026, &windows);
    for date in ofm_core::national_team::international_window_span_dates(&windows) {
        if date.as_str() < "2025-06-01" {
            process_world_cup_fixtures_due(game, &date);
        }
    }
    let campaign = game
        .competitions
        .iter()
        .find(|c| is_world_cup_qualifying(c))
        .unwrap();
    assert_eq!(campaign.rules.format, CompetitionFormat::LeagueTable);
    assert!(
        campaign
            .fixtures
            .iter()
            .any(|f| f.status == FixtureStatus::Completed)
    );
    assert!(
        campaign
            .fixtures
            .iter()
            .any(|f| f.status == FixtureStatus::Scheduled)
    );
    assert!(
        campaign
            .fixtures
            .iter()
            .all(|f| !f.counts_for_league_standings())
    );
}

fn add_return_match(division: &mut League) {
    division.fixtures.push(Fixture {
        id: "return".into(),
        competition_id: division.id.clone(),
        home_team_id: "team4".into(),
        away_team_id: "team3".into(),
        matchday: 2,
        date: "2026-12-05".into(),
        status: FixtureStatus::Scheduled,
        ..Default::default()
    });
}

fn move_second_division_to_brazil(game: &mut Game) {
    let division = &mut game.competitions[1];
    division.id = "br-1".into();
    division.name = "Brazil First Division".into();
    division.country_id = Some("BR".into());
    division.season_start_month = 1;
    division.fixtures[0].competition_id = division.id.clone();
    division.fixtures[0].date = "2026-01-10".into();
    add_return_match(division);
}

fn rank_brazil_first(game: &mut Game) {
    for league in &mut game.competitions {
        league.priority = u32::from(league.id != "br-1");
    }
}

fn managing_a_club_outside_the_leagues() -> Game {
    let mut game = never_employed();
    game.teams.push(make_team("team9", "Ninth FC"));
    game.manager.hire("team9".into());
    game
}

/// Given a club outside the leagues and World Cup qualifying listed first,
/// when England finishes, then its season can roll over while qualifying continues.
#[test]
fn a_manager_outside_the_leagues_can_end_the_season_during_qualifying() {
    let mut game = managing_a_club_outside_the_leagues();
    add_qualifying(&mut game);
    game.competitions.rotate_right(1);
    game.sync_legacy_league();
    assert!(is_world_cup_qualifying(&game.competitions[0]));

    let tables = season_tables(&game);
    assert_eq!(tables.len(), 1);
    assert_eq!(tables[0].id, "eng-1");
    assert!(is_season_complete(&game));
    assert!(derive_season_context(&game).season_complete);
    let summary = advance_to_next_season(&mut game).unwrap();
    assert_eq!(summary.season, 1);
    assert!(summary.league_name.is_empty());
}

/// Given a club outside the leagues and Brazil ranked first,
/// when England finishes, then Brazil's remaining match keeps the season open.
#[test]
fn a_manager_outside_the_leagues_waits_for_the_first_league() {
    let mut game = managing_a_club_outside_the_leagues();
    move_second_division_to_brazil(&mut game);
    rank_brazil_first(&mut game);

    let tables = season_tables(&game);
    assert_eq!(tables.len(), 1);
    assert_eq!(tables[0].id, "br-1");
    assert!(!is_season_complete(&game));
    assert!(!derive_season_context(&game).season_complete);
}

/// Given a Brazilian club listed only in the standings of an older save,
/// when England finishes first, then the manager still waits for Brazil.
#[test]
fn a_club_listed_only_in_standings_keeps_its_own_calendar() {
    let mut game = make_two_division_game("team4");
    move_second_division_to_brazil(&mut game);
    game.competitions[1].participant_ids.clear();

    assert_eq!(season_tables(&game)[0].id, "br-1");
    assert!(!is_season_complete(&game));
    assert!(!derive_season_context(&game).season_complete);
}

/// Given no club history and a finished first division,
/// when the second division still has a match, then the season waits for it too.
#[test]
fn the_fallback_league_waits_for_its_countrys_other_divisions() {
    let mut game = never_employed();
    add_return_match(&mut game.competitions[1]);

    let tables = season_tables(&game);
    assert_eq!(tables.len(), 1);
    assert_eq!(tables[0].id, "eng-1");
    assert!(!is_season_complete(&game));
    assert!(!derive_season_context(&game).season_complete);
    game.competitions[1].fixtures[1] = make_completed_fixture("return", "team4", "team3", 1, 0);
    assert!(is_season_complete(&game));
}

/// Given a manager sacked during the second division season and World Cup qualifying under way,
/// when his last club finishes its single round robin, then he can start the next season.
#[test]
fn a_sacked_manager_starts_the_next_season_during_world_cup_qualifying() {
    let mut game = sacked_from("team4");
    game.competitions[1].calendar = Some(CalendarMetadata {
        league_legs: Some(1),
        ..Default::default()
    });
    add_qualifying(&mut game);
    assert_eq!(season_tables(&game)[0].id, "eng-2");

    assert!(is_season_complete(&game));
    assert!(derive_season_context(&game).season_complete);
    let summary = advance_to_next_season(&mut game).unwrap();
    assert_eq!(summary.competition_id, "eng-2");
    let renewed = game.competition_by_id("eng-2").unwrap();
    assert!(renewed.season > summary.season);
    assert!(
        renewed
            .fixtures
            .iter()
            .any(|f| f.counts_for_league_standings()
                && f.status == FixtureStatus::Scheduled
                && f.date.as_str() > "2025-06-02")
    );
    assert!(game.competitions.iter().any(is_world_cup_qualifying));
    assert!(!game.season_context.season_complete);
    assert!(game.manager.team_id.is_none());
}

/// Given a manager sacked from the first division, when the second still has a match,
/// then he waits for it even though his own fixture count has reached zero.
#[test]
fn a_sacked_manager_waits_for_the_other_division_of_his_last_country() {
    let mut game = sacked_from("team1");
    add_return_match(&mut game.competitions[1]);

    assert!(!is_season_complete(&game));
    assert!(!derive_season_context(&game).season_complete);
    let tables = season_tables(&game);
    assert_eq!(tables.len(), 1);
    assert_eq!(tables[0].id, "eng-1");
    game.competitions[1].fixtures[1] = make_completed_fixture("return", "team4", "team3", 1, 0);
    assert!(is_season_complete(&game));
}

/// Given a sacked manager whose English season is over, when he takes a job in Brazil,
/// then his new league decides the season as soon as he signs.
#[test]
fn a_new_job_changes_the_season_at_once() {
    let mut game = sacked_from("team1");
    move_second_division_to_brazil(&mut game);
    assert!(is_season_complete(&game));

    ofm_core::job_offers::hire_manager(&mut game, "team4", "2026-05-20").unwrap();

    assert!(!game.season_context.season_complete);
    assert!(!is_season_complete(&game));
    assert_eq!(season_tables(&game)[0].id, "br-1");
    game.competitions[1].fixtures[1] = make_completed_fixture("return", "team4", "team3", 1, 0);
    assert!(is_season_complete(&game));
}

/// Given a Brazilian league halfway through its season, when a sacked manager ends
/// the English season, then Brazil keeps its edition, results, fixtures and table.
#[test]
fn ending_the_season_between_jobs_preserves_a_foreign_league_in_play() {
    let mut game = sacked_from("team1");
    move_second_division_to_brazil(&mut game);
    let before = game.competition_by_id("br-1").unwrap().clone();

    advance_to_next_season(&mut game).unwrap();

    let after = game.competition_by_id("br-1").unwrap();
    assert_eq!(after.season, before.season);
    assert_eq!(
        serde_json::json!(after.fixtures),
        serde_json::json!(before.fixtures)
    );
    assert_eq!(
        serde_json::json!(after.standings),
        serde_json::json!(before.standings)
    );
}

/// Given a sacked manager whose last club has played only one of two legs,
/// when the return fixture is missing, then the same full schedule is required as before.
#[test]
fn a_sacked_manager_still_needs_the_full_schedule_of_his_last_club() {
    let game = sacked_from("team4");

    assert!(!is_season_complete(&game));
    assert!(!derive_season_context(&game).season_complete);
    assert_eq!(season_tables(&game)[0].id, "eng-2");
}

fn closing_table(game: &Game) -> League {
    let mut closing = game.competitions[0].clone();
    closing.id = "closing".into();
    closing.standings = closing
        .participant_ids
        .iter()
        .cloned()
        .map(StandingEntry::new)
        .collect();
    for fixture in &mut closing.fixtures {
        fixture.competition_id = closing.id.clone();
    }
    closing
}

/// Given a sacked manager whose last club finished the opening half,
/// when the closing half is scheduled, then both halves count and the season stays open.
#[test]
fn a_sacked_manager_waits_for_the_closing_half_of_a_split_season() {
    let mut game = sacked_from("team1");
    let mut closing = closing_table(&game);
    for (fixture, date) in closing
        .fixtures
        .iter_mut()
        .zip(["2026-07-01", "2026-07-08"])
    {
        fixture.date = date.into();
        fixture.status = FixtureStatus::Scheduled;
        fixture.result = None;
    }
    game.competitions.push(closing);

    let tables = season_tables(&game);
    assert_eq!(
        tables.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
        ["eng-1", "closing"]
    );
    assert!(!is_season_complete(&game));
    assert!(!derive_season_context(&game).season_complete);
}

/// Given a split season whose second table holds only a later friendly,
/// when the first table finishes, then the review and the count both use that first table.
#[test]
fn a_friendly_cannot_hide_the_last_clubs_finished_table() {
    let mut game = sacked_from("team1");
    let mut closing = closing_table(&game);
    closing.fixtures.truncate(1);
    closing.fixtures[0].competition = FixtureCompetition::Friendly;
    closing.fixtures[0].date = "2025-06-10".into();
    game.competitions.push(closing);

    let tables = season_tables(&game);
    assert_eq!(tables.len(), 1);
    assert_eq!(tables[0].id, "eng-1");
    assert_eq!(
        ofm_core::end_of_season::user_division(&game).unwrap().id,
        "eng-1"
    );
    assert!(derive_season_context(&game).season_complete);
}

/// Given no job history and qualifying listed ahead of England and Brazil,
/// when England finishes first, then Home offers rollover without naming a club league.
#[test]
fn a_manager_who_never_had_a_club_can_end_the_first_league_season() {
    let mut game = never_employed();
    move_second_division_to_brazil(&mut game);
    game.competitions[1].fixtures[0].date = "2025-01-10".into();
    game.competitions[1].fixtures[1].date = "2025-12-05".into();
    add_qualifying(&mut game);
    game.competitions.rotate_right(1);
    game.sync_legacy_league();
    assert!(is_world_cup_qualifying(&game.competitions[0]));

    let tables = season_tables(&game);
    assert_eq!(tables.len(), 1);
    assert_eq!(tables[0].id, "eng-1");
    assert!(is_season_complete(&game));
    assert!(derive_season_context(&game).season_complete);
    let summary = advance_to_next_season(&mut game).unwrap();
    assert_eq!(summary.season, 1);
    assert!(summary.league_name.is_empty());
    assert!(!game.season_context.season_complete);
}

/// Given no job history and Brazil halfway through its season when England's ends,
/// when the manager starts the next season and Brazil then finishes,
/// then England still sets the calendar and the world does not roll over a second time.
#[test]
fn a_league_abroad_cannot_end_the_world_season_a_second_time() {
    let mut game = never_employed();
    move_second_division_to_brazil(&mut game);
    advance_to_next_season(&mut game).unwrap();
    assert_eq!(season_tables(&game)[0].id, "eng-1");

    let brazil = game
        .competitions
        .iter_mut()
        .find(|competition| competition.id == "br-1")
        .unwrap();
    brazil.fixtures[1] = make_completed_fixture("return", "team4", "team3", 1, 0);

    assert_eq!(season_tables(&game)[0].id, "eng-1");
    assert!(!is_season_complete(&game));
    assert!(advance_to_next_season(&mut game).is_err());
}

/// Given a sacked manager whose former club left the league, when the first league
/// finishes with another country still playing, then he can end the season too.
#[test]
fn a_manager_whose_last_club_left_the_league_can_end_the_world_season() {
    let mut game = sacked_from("team4");
    move_second_division_to_brazil(&mut game);
    let brazil = &mut game.competitions[1];
    brazil.participant_ids[1] = "replacement".into();
    brazil.standings[1].team_id = "replacement".into();
    brazil.fixtures[0].away_team_id = "replacement".into();
    brazil.fixtures[1].home_team_id = "replacement".into();
    game.teams.push(make_team("replacement", "Replacement FC"));

    assert!(ofm_core::end_of_season::user_division(&game).is_none());
    assert_eq!(season_tables(&game).len(), 1);
    assert_eq!(season_tables(&game)[0].id, "eng-1");
    assert!(is_season_complete(&game));
    assert!(derive_season_context(&game).season_complete);
}

/// Given no former club and an unfinished league ranked first, when a later league ends,
/// then the manager still waits for the first league's last match.
#[test]
fn a_later_league_cannot_end_the_first_leagues_season() {
    let mut game = never_employed();
    move_second_division_to_brazil(&mut game);
    rank_brazil_first(&mut game);

    assert!(!is_season_complete(&game));
    assert!(!derive_season_context(&game).season_complete);
    let tables = season_tables(&game);
    assert_eq!(tables.len(), 1);
    assert_eq!(tables[0].id, "br-1");
}

/// Given a first table whose opening matches never took place, when another league
/// finishes, then the unplayed table cannot hold the season open.
#[test]
fn a_league_that_never_started_does_not_block_the_world_season() {
    let mut game = never_employed();
    let idle = &mut game.competitions[0];
    for entry in &mut idle.standings {
        *entry = StandingEntry::new(entry.team_id.clone());
    }
    for fixture in &mut idle.fixtures {
        fixture.status = FixtureStatus::Scheduled;
        fixture.result = None;
    }

    assert_eq!(season_tables(&game)[0].id, "eng-2");
    assert!(is_season_complete(&game));
    assert!(derive_season_context(&game).season_complete);
}

/// Given a former club with no fixtures, when the other division finishes,
/// then the manager can end the season despite the empty schedule.
#[test]
fn an_empty_schedule_at_the_last_club_cannot_strand_a_manager() {
    let mut game = sacked_from("team4");
    game.competitions[1].fixtures.clear();
    game.competitions[1].season = 99;

    assert_eq!(season_tables(&game)[0].id, "eng-1");
    assert!(derive_season_context(&game).season_complete);
    let summary = advance_to_next_season(&mut game).unwrap();
    assert_eq!(summary.season, 1);
    assert!(summary.league_name.is_empty());
}

/// Given only a completed cup and a stale league in the mirror, when a manager
/// without a club checks the season, then there is no league season to advance.
#[test]
fn a_cup_alone_does_not_make_a_league_season() {
    let mut game = never_employed();
    game.competitions.truncate(1);
    let cup = &mut game.competitions[0];
    cup.kind = CompetitionType::Cup;
    cup.rules.format = CompetitionFormat::Knockout;
    for fixture in &mut cup.fixtures {
        fixture.competition = FixtureCompetition::Cup;
    }

    assert!(season_tables(&game).is_empty());
    assert!(!derive_season_context(&game).season_complete);
    assert_eq!(
        advance_to_next_season(&mut game).unwrap_err(),
        "be.error.seasonNotComplete"
    );
}

/// Given a legacy save without a club history, when its only league finishes,
/// then Home offers the same rollover that the command accepts.
#[test]
fn a_manager_without_a_club_can_end_a_legacy_season_from_home() {
    let mut game = never_employed();
    game.competitions.clear();

    assert!(is_season_complete(&game));
    assert!(derive_season_context(&game).season_complete);
    assert_eq!(season_tables(&game)[0].id, "eng-1");
}
