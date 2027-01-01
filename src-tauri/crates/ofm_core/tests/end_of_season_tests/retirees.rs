use super::*;

// ---------------------------------------------------------------------------
// Retiree conversion and pool replenishment
// ---------------------------------------------------------------------------

fn make_retired_player(id: &str) -> domain::player::Player {
    use domain::player::{CareerEntry, PlayerAttributes, Position};
    let attrs = PlayerAttributes {
        pace: 55,
        stamina: 55,
        strength: 55,
        agility: 55,
        passing: 70,
        shooting: 60,
        tackling: 65,
        dribbling: 60,
        defending: 65,
        positioning: 72,
        vision: 74,
        decisions: 70,
        composure: 65,
        aggression: 50,
        teamwork: 68,
        leadership: 60,
        handling: 20,
        reflexes: 20,
        aerial: 55,
    };
    let mut p = domain::player::Player::new(
        id.to_string(),
        format!("{} Ret", id),
        format!("Full {}", id),
        "1988-01-01".to_string(),
        "ENG".to_string(),
        Position::Midfielder,
        attrs,
    );
    p.team_id = None;
    p.retired = true;
    p.career.push(CareerEntry {
        season: 1,
        team_id: "team1".to_string(),
        team_name: "Test FC".to_string(),
        appearances: 30,
        goals: 5,
        assists: 8,
        ..Default::default()
    });
    p
}

#[test]
fn retired_player_creates_manager_candidate_with_deterministic_id() {
    let mut game = make_completed_season_game();
    game.players.push(make_retired_player("retiree1"));

    process_end_of_season(&mut game);

    let mgr_id = "mgr_retired_retiree1";
    assert!(
        game.managers.iter().any(|m| m.id == mgr_id),
        "unemployed manager with id '{}' should exist after season end",
        mgr_id
    );
}

/// Given two retirees of one ability, one with the three seasons a new world records and one with twelve
/// When the season ends
/// Then both start managing with the same reputation: the record is short because the world is new
#[test]
fn a_short_record_does_not_lower_a_retirees_standing() {
    let mut game = make_completed_season_game();
    for (id, seasons) in [("recent", 3), ("long", 12)] {
        let mut player = make_retired_player(id);
        let season = player.career[0].clone();
        player.career = (1..=seasons)
            .map(|year| domain::player::CareerEntry {
                season: year,
                ..season.clone()
            })
            .collect();
        game.players.push(player);
    }

    process_end_of_season(&mut game);

    let standing = |id: &str| {
        let id = format!("mgr_retired_{id}");
        let manager = game.managers.iter().find(|manager| manager.id == id);
        manager.expect("he is on the market").reputation
    };
    assert_eq!(standing("recent"), standing("long"));
}

#[test]
fn retired_player_creates_scout_candidate_with_deterministic_id() {
    let mut game = make_completed_season_game();
    game.players.push(make_retired_player("retiree2"));

    process_end_of_season(&mut game);

    let scout_id = "staff_retired_scout_retiree2";
    assert!(
        game.staff.iter().any(|s| s.id == scout_id
            && matches!(s.role, domain::staff::StaffRole::Scout)
            && s.team_id.is_none()),
        "unattached scout '{}' should exist after season end",
        scout_id
    );
}

/// Given a retired player converted to an unattached scout, when the season
/// ends, then he is paid the closed scout formula at unattached reputation.
#[test]
fn retired_player_scout_receives_the_closed_weekly_wage() {
    let mut game = make_completed_season_game();
    game.players.push(make_retired_player("retiree_wage"));

    process_end_of_season(&mut game);

    let scout = game
        .staff
        .iter()
        .find(|s| s.id == "staff_retired_scout_retiree_wage")
        .expect("retired scout");
    // Season-end aging can move the player's attributes before archival, so the
    // closed scout formula is applied to the judging scores actually stored on
    // the unattached scout, at unattached reputation 500.
    let judging = scout
        .attributes
        .judging_ability
        .max(scout.attributes.judging_potential);
    assert_eq!(scout.wage, 1_000 + u32::from(judging) * 20 + 500 * 2);
    assert_ne!(scout.wage, 0);
}

#[test]
fn retiree_conversion_is_idempotent() {
    let mut game = make_completed_season_game();
    game.players.push(make_retired_player("idem1"));

    process_end_of_season(&mut game);
    // Build a fresh completed-season state and re-trigger (simulates second season)
    // Manually reset enough state so process_end_of_season can run again
    if let Some(league) = &mut game.league {
        // Mark new season fixtures as completed for the guard check
        for f in league.fixtures.iter_mut() {
            f.status = domain::league::FixtureStatus::Completed;
            f.result = Some(domain::league::MatchResult {
                home_goals: 1,
                away_goals: 0,
                home_scorers: vec![],
                away_scorers: vec![],
                report: None,
                home_penalties: None,
                away_penalties: None,
                expected_points: None,
                unplayed: None,
            });
        }
    }
    process_end_of_season(&mut game);

    let mgr_count = game
        .managers
        .iter()
        .filter(|m| m.id == "mgr_retired_idem1")
        .count();
    assert_eq!(
        mgr_count, 1,
        "duplicate manager must not be created on second call"
    );

    let scout_count = game
        .staff
        .iter()
        .filter(|s| s.id == "staff_retired_scout_idem1")
        .count();
    assert_eq!(
        scout_count, 1,
        "duplicate scout must not be created on second call"
    );
}

/// Given one player who retired this season and one archived seasons ago, both with careers,
/// When the season ends
/// Then only this season's retiree becomes a manager and a scout candidate.
#[test]
fn only_this_seasons_retirees_become_candidates() {
    let mut game = make_completed_season_game();
    game.players.push(make_retired_player("recent"));
    let long_ago = make_retired_player("longago");
    game.retired_players
        .push(domain::retired_player::RetiredPlayer::from_player(
            &long_ago,
            "2001-06-30",
            2001,
        ));

    process_end_of_season(&mut game);

    assert!(game.managers.iter().any(|m| m.id == "mgr_retired_recent"));
    assert!(
        game.staff
            .iter()
            .any(|s| s.id == "staff_retired_scout_recent")
    );
    assert!(game.managers.iter().all(|m| m.id != "mgr_retired_longago"));
    assert!(
        game.staff
            .iter()
            .all(|s| s.id != "staff_retired_scout_longago")
    );
}

/// Given a retired player whose manager conversion has since retired into the archive
/// When the season ends again
/// Then the conversion does not create the manager a second time.
#[test]
fn an_archived_retiree_manager_is_not_converted_again() {
    let mut game = make_completed_season_game();
    game.players.push(make_retired_player("archived1"));
    let mut archived = domain::manager::Manager::new(
        "mgr_retired_archived1".to_string(),
        "Old".to_string(),
        "Boss".to_string(),
        "1950-01-01".to_string(),
        "England".to_string(),
    );
    archived.reputation = 500;
    game.retired_managers.push(archived);

    process_end_of_season(&mut game);

    let records = game
        .retired_managers
        .iter()
        .filter(|m| m.id == "mgr_retired_archived1")
        .count();
    assert_eq!(records, 1, "the retiree was converted a second time");
    assert!(
        game.managers
            .iter()
            .all(|m| m.id != "mgr_retired_archived1")
    );
}

/// Given an unemployed manager past retirement age
/// When the season ends
/// Then he leaves the active pool for the archive, and the market is topped back up.
#[test]
fn an_unemployed_manager_past_retirement_age_leaves_the_pool_at_season_end() {
    let mut game = make_completed_season_game();
    let mut veteran = domain::manager::Manager::new(
        "veteran".to_string(),
        "Old".to_string(),
        "Boss".to_string(),
        "1900-01-01".to_string(),
        "England".to_string(),
    );
    veteran.reputation = 900;
    game.managers.push(veteran);

    process_end_of_season(&mut game);

    assert!(game.managers.iter().all(|m| m.id != "veteran"));
    assert!(game.retired_managers.iter().any(|m| m.id == "veteran"));
}

/// Given a player who retires with no season on record, as a reserve of a new world or anyone in a world
///       without a past can
/// When the season ends
/// Then he is on the market like any other retiree: nobody retires before 33, so he had a career
#[test]
fn a_retiree_without_a_recorded_season_is_converted() {
    let mut game = make_completed_season_game();
    let mut player = make_retired_player("unrecorded");
    player.career.clear();
    game.players.push(player);

    process_end_of_season(&mut game);

    assert!(
        game.managers
            .iter()
            .any(|manager| manager.id == "mgr_retired_unrecorded")
    );
}

#[test]
fn manager_pool_is_topped_up_to_floor_after_season() {
    let mut game = make_completed_season_game();
    let team_count = game.teams.len(); // 2 teams → floor = 4

    process_end_of_season(&mut game);

    let user_mgr_id = game.manager.id.clone();
    let unemployed = game
        .managers
        .iter()
        .filter(|m| m.id != user_mgr_id && m.team_id.is_none())
        .count();
    assert!(
        unemployed >= team_count * 2,
        "unemployed manager pool ({}) should be >= floor ({})",
        unemployed,
        team_count * 2
    );
}

/// Given a completed season whose every club already has a scout, and one scout on the market
///       (a club without one would hire him at the season's end: `ai_staff_hiring`)
/// When the season end runs
/// Then the market's scouts are the same people before and after, except for retired players it
///      turned into scouts: the scout stays (it is not wiped) and no floor of scouts is added (the
///      old two-per-club floor is gone: the scouts are the standing market's, kept at their size
///      by its daily upkeep).
#[test]
fn the_season_end_leaves_the_markets_scouts_and_brings_in_none_of_its_own() {
    let mut game = make_completed_season_game();
    let mut scout = domain::staff::Staff::new(
        "market-scout".to_string(),
        "Mark".to_string(),
        "Scout".to_string(),
        "1980-01-01".to_string(),
        domain::staff::StaffRole::Scout,
        domain::staff::StaffAttributes {
            coaching: 30,
            judging_ability: 60,
            judging_potential: 60,
            physiotherapy: 20,
        },
    );
    scout.nationality = "ENG".to_string();
    game.staff.push(scout);
    for team in game.teams.clone() {
        let mut clubs_scout = domain::staff::Staff::new(
            format!("club-scout-{}", team.id),
            "Club".to_string(),
            "Scout".to_string(),
            "1980-01-01".to_string(),
            domain::staff::StaffRole::Scout,
            domain::staff::StaffAttributes {
                coaching: 30,
                judging_ability: 60,
                judging_potential: 60,
                physiotherapy: 20,
            },
        );
        clubs_scout.team_id = Some(team.id);
        game.staff.push(clubs_scout);
    }
    let market_scouts = |game: &Game| -> Vec<String> {
        let mut ids: Vec<String> = game
            .staff
            .iter()
            .filter(|s| s.team_id.is_none() && matches!(s.role, domain::staff::StaffRole::Scout))
            .filter(|s| {
                !s.id
                    .starts_with(ofm_core::end_of_season::RETIRED_PLAYER_SCOUT_ID_PREFIX)
            })
            .map(|s| s.id.clone())
            .collect();
        ids.sort();
        ids
    };
    assert_eq!(market_scouts(&game), vec!["market-scout".to_string()]);

    process_end_of_season(&mut game);

    assert_eq!(market_scouts(&game), vec!["market-scout".to_string()]);
}
