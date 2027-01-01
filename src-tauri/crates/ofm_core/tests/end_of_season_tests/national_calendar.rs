//! National windows, World Cup qualifying and the World Cup, as a season end leaves them.

use super::*;

/// Given a completed national friendly before a neutral-season rollover,
/// When the new calendar is scheduled, then the old result stays intact and five future windows
/// are added exactly once.
#[test]
fn process_end_of_season_keeps_history_and_adds_future_national_windows() {
    use domain::national_team::NationalTeam;

    let mut game = make_completed_season_game();
    // A neutral season so the windows host friendlies: 2027/28 neither stages
    // a World Cup nor hosts any part of the two-season qualifying campaign.
    game.clock = GameClock::new(Utc.with_ymd_and_hms(2027, 5, 20, 12, 0, 0).unwrap());

    let mut nt_a = NationalTeam::new("nt-a".into(), "A".into(), "AAA".into(), None);
    nt_a.squad_player_ids = vec!["p1".into()];
    nt_a.fixtures.push(Fixture {
        postponement: None,
        id: "old-friendly".into(),
        competition_id: "international-friendlies".into(),
        matchday: 1,
        date: "2026-09-09".into(),
        home_team_id: "nt-a".into(),
        away_team_id: "nt-b".into(),
        competition: FixtureCompetition::InternationalNation,
        status: FixtureStatus::Completed,
        result: Some(MatchResult {
            home_goals: 3,
            away_goals: 1,
            ..Default::default()
        }),
    });
    let mut nt_b = NationalTeam::new("nt-b".into(), "B".into(), "BBB".into(), None);
    nt_b.squad_player_ids = vec!["p2".into()];
    game.national_teams = vec![nt_a, nt_b];

    process_end_of_season(&mut game);

    let fixtures: Vec<&Fixture> = game
        .national_teams
        .iter()
        .flat_map(|team| team.fixtures.iter())
        .collect();

    assert_eq!(
        fixtures.len(),
        6,
        "one historical match and five future windows"
    );
    let old: Vec<_> = fixtures
        .iter()
        .filter(|fixture| fixture.id == "old-friendly")
        .collect();
    assert_eq!(old.len(), 1);
    assert_eq!(old[0].status, FixtureStatus::Completed);
    assert_eq!(old[0].date, "2026-09-09");
    let result = old[0].result.as_ref().unwrap();
    assert_eq!((result.home_goals, result.away_goals), (3, 1));
    let future: Vec<_> = fixtures
        .iter()
        .filter(|fixture| fixture.id != "old-friendly")
        .collect();
    assert_eq!(future.len(), 5);
    assert!(
        future
            .iter()
            .all(|fixture| fixture.status == FixtureStatus::Scheduled && fixture.result.is_none())
    );
    assert!(
        future
            .iter()
            .all(|fixture| fixture.date.as_str() > "2027-06-01")
    );
}

#[test]
fn rollover_before_a_world_cup_hosts_qualifying_then_stages_the_cup_from_it() {
    // Spring 2025 rolls into the 2025/26 season, which leads into the 2026 cup.
    let mut game = make_two_division_game("team1");
    game.clock = GameClock::new(Utc.with_ymd_and_hms(2025, 5, 20, 12, 0, 0).unwrap());

    process_end_of_season(&mut game);

    let qualifying = game
        .competitions
        .iter()
        .find(|c| ofm_core::world_cup::is_world_cup_qualifying(c))
        .expect("the pre-cup season hosts qualifying");
    assert!(!qualifying.groups.is_empty());
    // The tournament itself isn't staged yet.
    assert!(
        !game.competitions.iter().any(|c| {
            ofm_core::world_cup::is_world_cup_competition(c)
                && !ofm_core::world_cup::is_world_cup_qualifying(c)
        }),
        "the World Cup waits until the cup summer"
    );
    // No preseason friendlies clash with the qualifying windows.
    let window_dates: Vec<String> = qualifying.fixtures.iter().map(|f| f.date.clone()).collect();
    assert!(
        game.competitions
            .iter()
            .filter(|c| !ofm_core::world_cup::is_world_cup_qualifying(c))
            .flat_map(|c| c.fixtures.iter())
            .all(|f| !window_dates.contains(&f.date)),
        "club fixtures stay off the qualifying window dates"
    );
}

#[test]
fn rollover_stages_a_world_cup_in_cup_years_and_retires_it_afterwards() {
    // make_two_division_game's clock sits in May 2026 — a World Cup summer.
    let mut game = make_two_division_game("team1");

    process_end_of_season(&mut game);

    let cup = game
        .competitions
        .iter()
        .find(|c| ofm_core::world_cup::is_world_cup_competition(c))
        .expect("a 2026 rollover stages the World Cup");
    assert_eq!(cup.name, "World Cup 2026");
    assert_eq!(
        cup.participant_ids.len(),
        48,
        "the 2026 format fields 48 nations"
    );
    assert_eq!(cup.groups.len(), 12);
    assert!(
        !is_season_complete(&game),
        "the freshly regenerated club season is open and the tournament never \
         counts toward season completion"
    );
    // Clubs play no preseason friendlies while the World Cup runs.
    assert!(
        game.competitions
            .iter()
            .flat_map(|c| c.fixtures.iter())
            .all(|f| f.competition != FixtureCompetition::Friendly),
        "no club friendlies may be scheduled during a World Cup summer"
    );

    // The next rollover (summer 2027 — not a cup year) retires the tournament
    // instead of regenerating it, and stages no new one.
    // Finish the intervening club season: an unfinished division is retained,
    // and its old opener must not receive a second, now-past preseason.
    for competition in game
        .competitions
        .iter_mut()
        .filter(|c| c.kind == CompetitionType::League && c.scope == CompetitionScope::Domestic)
    {
        for fixture in &mut competition.fixtures {
            fixture.status = FixtureStatus::Completed;
            fixture.result = Some(MatchResult {
                home_goals: 1,
                away_goals: 0,
                ..Default::default()
            });
        }
    }
    game.clock = GameClock::new(Utc.with_ymd_and_hms(2027, 5, 20, 12, 0, 0).unwrap());
    process_end_of_season(&mut game);
    assert!(
        game.competitions
            .iter()
            .all(|c| !ofm_core::world_cup::is_world_cup_competition(c)),
        "last cycle's World Cup must be retired at the next rollover"
    );
    // Ordinary summers bring the preseason friendlies back.
    assert!(
        game.competitions
            .iter()
            .flat_map(|c| c.fixtures.iter())
            .any(|f| f.competition == FixtureCompetition::Friendly),
        "non-cup summers schedule preseason friendlies as before"
    );
}

#[test]
fn a_two_season_qualifying_campaign_survives_the_rollover_and_feeds_the_cup() {
    // Spring 2024 rolls into 2024/25 — two summers before the 2026 cup — so
    // the full home-and-away qualifying campaign gets under way.
    let mut game = make_two_division_game("team1");
    game.clock = GameClock::new(Utc.with_ymd_and_hms(2024, 5, 20, 12, 0, 0).unwrap());
    process_end_of_season(&mut game);

    let (qualifying_id, first_season_days) = {
        let qualifying = game
            .competitions
            .iter()
            .find(|c| ofm_core::world_cup::is_world_cup_qualifying(c))
            .expect("the campaign starts two seasons out");
        assert_eq!(qualifying.season, 2026);
        let windows = ofm_core::national_team::international_window_dates(
            Utc.with_ymd_and_hms(2024, 8, 1, 0, 0, 0)
                .unwrap()
                .date_naive()
                .into(),
        );
        (
            qualifying.id.clone(),
            ofm_core::national_team::international_window_span_dates(&windows),
        )
    };

    // Play the first season's share of the campaign only up to the club
    // season's end in May: the rollover outruns the June 2025 window.
    for date in first_season_days
        .iter()
        .filter(|date| date.as_str() < "2025-06-01")
    {
        ofm_core::world_cup::process_world_cup_fixtures_due(&mut game, date);
    }
    let played_midway = game
        .competitions
        .iter()
        .find(|c| c.id == qualifying_id)
        .unwrap()
        .fixtures
        .iter()
        .filter(|f| f.status == FixtureStatus::Completed)
        .count();
    assert!(played_midway > 0, "the campaign's first half is played");

    // The intermediate rollover (summer 2025) carries the campaign over
    // instead of retiring it: same competition, results intact, and its
    // remaining fixtures re-anchored onto the new season's windows.
    game.clock = GameClock::new(Utc.with_ymd_and_hms(2025, 5, 20, 12, 0, 0).unwrap());
    process_end_of_season(&mut game);
    let second_season_days = {
        let qualifying = game
            .competitions
            .iter()
            .find(|c| ofm_core::world_cup::is_world_cup_qualifying(c))
            .expect("an in-progress campaign survives the rollover");
        assert_eq!(qualifying.id, qualifying_id, "the same edition continues");
        let played_after = qualifying
            .fixtures
            .iter()
            .filter(|f| f.status == FixtureStatus::Completed)
            .count();
        assert!(
            played_after > played_midway,
            "played results carry over and the outrun June window is settled"
        );
        let windows = ofm_core::national_team::international_window_dates(
            Utc.with_ymd_and_hms(2025, 8, 1, 0, 0, 0)
                .unwrap()
                .date_naive()
                .into(),
        );
        let window_days: std::collections::HashSet<String> =
            ofm_core::national_team::international_window_span_dates(&windows)
                .into_iter()
                .collect();
        assert!(
            qualifying
                .fixtures
                .iter()
                .filter(|f| f.status == FixtureStatus::Scheduled)
                .all(|f| window_days.contains(&f.date)),
            "the campaign's second half sits on the new season's windows"
        );
        ofm_core::national_team::international_window_span_dates(&windows)
    };

    // Play the campaign through the March window only: the club season ends in
    // mid-May, *before* the playoff's June dates — the realistic flow.
    for date in second_season_days
        .iter()
        .filter(|date| date.as_str() < "2026-06-01")
    {
        ofm_core::world_cup::process_world_cup_fixtures_due(&mut game, date);
    }
    assert!(
        game.competitions
            .iter()
            .any(ofm_core::world_cup::is_world_cup_playoff),
        "the finished groups stage the June playoff"
    );

    // The cup-summer rollover settles the still-scheduled June playoff, then
    // derives the 48-team field from the finished campaign and retires both
    // the campaign and its playoff.
    game.clock = GameClock::new(Utc.with_ymd_and_hms(2026, 5, 20, 12, 0, 0).unwrap());
    process_end_of_season(&mut game);
    assert!(
        game.news.iter().any(|a| a.id == "world_cup_playoff_2026"),
        "the playoff bracket was played out, not dropped"
    );
    let cup = game
        .competitions
        .iter()
        .find(|c| ofm_core::world_cup::is_world_cup_competition(c))
        .expect("the cup summer stages the finals");
    assert_eq!(cup.participant_ids.len(), 48, "a full qualified field");
    assert!(
        !game
            .competitions
            .iter()
            .any(|c| ofm_core::world_cup::is_world_cup_qualifying(c)
                || ofm_core::world_cup::is_world_cup_playoff(c)),
        "the finished campaign and playoff are retired with the rollover"
    );
}
