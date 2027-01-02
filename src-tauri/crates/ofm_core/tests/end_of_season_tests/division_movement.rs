//! Clubs going up and down between divisions at the end of a season, and what the user is told of it.

use super::*;

#[test]
fn relegated_user_receives_a_relegation_message() {
    let mut game = make_two_division_game("team2");

    process_end_of_season(&mut game);

    // Named by the edition the user's new division was renewed to, not by last season plus one.
    let renewed_season = ofm_core::end_of_season::club_league_table(&game, "team2")
        .expect("the user still has a division")
        .season;
    let msg = game
        .messages
        .iter()
        .find(|m| m.id == format!("relegation_{renewed_season}"))
        .expect("relegated user must be told");
    assert_eq!(
        msg.subject_key.as_deref(),
        Some("be.msg.relegation.subject")
    );
    assert_eq!(msg.body_key.as_deref(), Some("be.msg.relegation.body"));
    assert_eq!(
        msg.i18n_params.get("division"),
        Some(&"ENG Second Division".to_string())
    );
    assert!(
        !game.messages.iter().any(|m| m.id.starts_with("promotion_")),
        "a relegated user must not also be congratulated"
    );
}

#[test]
fn promoted_user_receives_a_promotion_message() {
    let mut game = make_two_division_game("team3");

    process_end_of_season(&mut game);

    let renewed_season = ofm_core::end_of_season::club_league_table(&game, "team3")
        .expect("the user still has a division")
        .season;
    let msg = game
        .messages
        .iter()
        .find(|m| m.id == format!("promotion_{renewed_season}"))
        .expect("promoted user must be told");
    assert_eq!(msg.subject_key.as_deref(), Some("be.msg.promotion.subject"));
    assert_eq!(
        msg.i18n_params.get("division"),
        Some(&"ENG First Division".to_string())
    );
}

/// Given the first division champions
/// When the season rolls over and the champions stay in that division
/// Then their manager receives neither a promotion nor a relegation letter
#[test]
fn user_staying_in_their_division_gets_no_movement_message() {
    let mut game = make_two_division_game("team1");

    process_end_of_season(&mut game);

    assert!(
        !game
            .messages
            .iter()
            .any(|m| m.id.starts_with("promotion_") || m.id.starts_with("relegation_")),
        "the champion stays up and gets no movement message"
    );
}

#[test]
fn process_end_of_season_promotes_and_relegates_between_divisions() {
    let mut game = make_completed_season_game();
    game.teams.push(make_team("team3", "Third FC"));
    game.teams.push(make_team("team4", "Fourth FC"));

    let div1 = League {
        id: "eng-1".to_string(),
        name: "ENG First Division".to_string(),
        country_id: Some("ENG".to_string()),
        priority: 0,
        season: 1,
        participant_ids: vec!["team1".to_string(), "team2".to_string()],
        fixtures: vec![
            make_completed_fixture("d1f1", "team1", "team2", 2, 0),
            make_completed_fixture("d1f2", "team2", "team1", 0, 1),
        ],
        standings: vec![
            make_standing("team1", 2, 0, 0, 3, 0), // champion
            make_standing("team2", 0, 0, 2, 0, 3), // relegated
        ],
        ..Default::default()
    };
    let div2 = League {
        id: "eng-2".to_string(),
        name: "ENG Second Division".to_string(),
        country_id: Some("ENG".to_string()),
        priority: 1,
        season: 1,
        participant_ids: vec!["team3".to_string(), "team4".to_string()],
        fixtures: vec![make_completed_fixture("d2f1", "team3", "team4", 3, 0)],
        standings: vec![
            make_standing("team3", 1, 0, 0, 3, 0), // promoted
            make_standing("team4", 0, 0, 1, 0, 3),
        ],
        ..Default::default()
    };
    game.league = Some(div1.clone());
    game.competitions = vec![div1, div2];

    process_end_of_season(&mut game);

    let new_div1 = game.competitions.iter().find(|c| c.id == "eng-1").unwrap();
    let new_div2 = game.competitions.iter().find(|c| c.id == "eng-2").unwrap();

    // Two-club divisions -> one up / one down: team2 relegated, team3 promoted.
    assert!(new_div1.participant_ids.contains(&"team3".to_string()));
    assert!(!new_div1.participant_ids.contains(&"team2".to_string()));
    assert!(new_div2.participant_ids.contains(&"team2".to_string()));
    assert!(!new_div2.participant_ids.contains(&"team3".to_string()));

    // Fixtures regenerated for the new season (calendar year, not sequential).
    assert_eq!(new_div1.season, 2026);
    assert!(
        new_div1
            .fixtures
            .iter()
            .any(|f| f.status == FixtureStatus::Scheduled)
    );
}

/// Every first division berths its top finishers into the same continental cup,
/// which is what `create_game` builds. Those leagues qualify *for* the cup; they
/// do not feed clubs *into* it, so a shared continental target must not take
/// them out of their own domestic ladder the way sibling regional groups are
/// taken out of it. Two countries, because one feeder is never a sibling and so
/// a single-country world hides the bug entirely.
#[test]
fn a_shared_continental_berth_does_not_detach_first_divisions_from_their_ladder() {
    let mut game = make_completed_season_game();
    for id in [
        "eng1", "eng2", "eng3", "eng4", "esp1", "esp2", "esp3", "esp4",
    ] {
        game.teams.push(make_club(id, &id[..3].to_uppercase(), 100));
    }

    let continental_berth = || Berth {
        target: "ccc".to_string(),
        rule: BerthRule::PositionRange { from: 1, to: 2 },
        fallback_to: None,
    };
    let tier = |id: &str, country: &str, priority: u32, clubs: [&str; 2]| {
        let mut division = first_division(id, country, "europe", &clubs);
        division.priority = priority;
        division.fixtures = vec![make_completed_fixture(
            &format!("{id}-f1"),
            clubs[0],
            clubs[1],
            2,
            0,
        )];
        division
    };

    let mut eng_d1 = tier("eng-d1", "ENG", 0, ["eng1", "eng2"]);
    eng_d1.berths = vec![continental_berth()];
    let eng_d2 = tier("eng-d2", "ENG", 1, ["eng3", "eng4"]);
    let mut esp_d1 = tier("esp-d1", "ES", 2, ["esp1", "esp2"]);
    esp_d1.berths = vec![continental_berth()];
    let esp_d2 = tier("esp-d2", "ES", 3, ["esp3", "esp4"]);

    // Group-and-knockout, as `create_game` builds it: the cup is not a league
    // table, so it can never be a promotion destination.
    let mut cup = continental_cup("ccc", "europe", 4);
    cup.rules.format = CompetitionFormat::GroupAndKnockout;

    game.league = Some(eng_d1.clone());
    game.competitions = vec![eng_d1, eng_d2, esp_d1, esp_d2, cup];

    process_end_of_season(&mut game);

    let by_id = |id: &str| game.competitions.iter().find(|c| c.id == id).expect(id);
    // Both countries, so the fix cannot be a one-off that happens to spare
    // whichever league sorts first.
    for prefix in ["eng", "esp"] {
        let d1 = &by_id(&format!("{prefix}-d1")).participant_ids;
        let d2 = &by_id(&format!("{prefix}-d2")).participant_ids;
        assert!(
            d2.contains(&format!("{prefix}2")),
            "{prefix}2 finished bottom of the top flight and should be relegated: \
             d1={d1:?} d2={d2:?}"
        );
        assert!(
            d1.contains(&format!("{prefix}3")),
            "{prefix}3 won the second division and should be promoted: d1={d1:?} d2={d2:?}"
        );
    }

    // Qualification still resolves in the same rollover — narrowing the sibling
    // rule must not cost the cup its field.
    let field = &by_id("ccc").participant_ids;
    assert!(
        field.contains(&"eng1".to_string()) && field.contains(&"esp1".to_string()),
        "both champions should have qualified for the continental cup: {field:?}"
    );
}

/// Two sibling regional groups feeding one Central League through PositionRange
/// berths. Goes through `process_end_of_season` so deleting the resolve/apply
/// call sites in `regenerate_competitions_for_new_season` fails this test.
#[test]
fn process_end_of_season_merges_regional_groups_into_a_berth_fed_central() {
    use std::collections::HashSet;

    let mut game = make_completed_season_game();
    game.manager.hire("c1".to_string());
    for id in [
        "c1", "c2", "c3", "c4", "c5", "c6", "c7", "c8", "n1", "n2", "n3", "n4", "s1", "s2", "s3",
        "s4", "i1", "i2", "d1", "d2",
    ] {
        if !game.teams.iter().any(|team| team.id == id) {
            game.teams.push(make_team(id, &format!("{id} FC")));
        }
    }

    let standing = |id: &str, points: u32| {
        let mut entry = make_standing(id, 1, 0, 0, 1, 0);
        entry.points = points;
        entry.played = 1;
        entry
    };
    let finished_table = |id: &str, priority: u32, rows: &[(&str, u32)], berths: Vec<Berth>| {
        let ids: Vec<String> = rows.iter().map(|(club, _)| club.to_string()).collect();
        League {
            id: id.to_string(),
            name: id.to_string(),
            country_id: Some("BR".to_string()),
            priority,
            season: 1,
            participant_ids: ids.clone(),
            standings: rows
                .iter()
                .map(|(club, points)| standing(club, *points))
                .collect(),
            berths,
            ..Default::default()
        }
    };
    let place_berth = |target: &str, from: u32, to: u32| Berth {
        target: target.to_string(),
        rule: BerthRule::PositionRange { from, to },
        fallback_to: None,
    };

    let central = finished_table(
        "central",
        0,
        &[
            ("c1", 80),
            ("c2", 70),
            ("c3", 60),
            ("c4", 50),
            ("c5", 40),
            ("c6", 30),
            ("c7", 20),
            ("c8", 10),
        ],
        vec![],
    );
    let north = finished_table(
        "north",
        1,
        &[("n1", 40), ("n2", 30), ("n3", 20), ("n4", 10)],
        vec![place_berth("central", 1, 2)],
    );
    let south = finished_table(
        "south",
        1,
        &[("s1", 40), ("s2", 30), ("s3", 20), ("s4", 10)],
        vec![place_berth("central", 1, 2)],
    );
    // A plain pair below the groups, so the linear ladder has real work to do
    // in the same rollover as the berth merge. Without it neither pass can
    // observe the other and the two could run in either order.
    let interior = finished_table("interior", 2, &[("i1", 20), ("i2", 10)], vec![]);
    let deep = finished_table("deep", 3, &[("d1", 20), ("d2", 10)], vec![]);
    game.league = Some(central.clone());
    game.competitions = vec![central, north, south, interior, deep];

    process_end_of_season(&mut game);

    let by_id = |id: &str| game.competitions.iter().find(|c| c.id == id).expect(id);
    let central_ids = &by_id("central").participant_ids;
    assert_eq!(
        central_ids.len(),
        8,
        "Central League keeps its authored size: {central_ids:?}"
    );
    let central_set: HashSet<&str> = central_ids.iter().map(String::as_str).collect();
    assert!(
        ["n1", "n2", "s1", "s2"]
            .iter()
            .all(|club| central_set.contains(club)),
        "regional place-getters must be promoted through process_end_of_season: {central_ids:?}"
    );
    assert!(
        ["c5", "c6", "c7", "c8"]
            .iter()
            .all(|club| !central_set.contains(club)),
        "Central dropouts must leave: {central_ids:?}"
    );

    let north_set: HashSet<&str> = by_id("north")
        .participant_ids
        .iter()
        .map(String::as_str)
        .collect();
    let south_set: HashSet<&str> = by_id("south")
        .participant_ids
        .iter()
        .map(String::as_str)
        .collect();
    assert!(!north_set.contains("n1") && !north_set.contains("n2"));
    assert!(!south_set.contains("s1") && !south_set.contains("s2"));
    assert!(
        central_set.is_disjoint(&north_set)
            && central_set.is_disjoint(&south_set)
            && north_set.is_disjoint(&south_set),
        "a club must not appear in two tables after the berth merge: central={central_set:?} north={north_set:?} south={south_set:?}"
    );
    let dropouts: HashSet<&str> = north_set
        .union(&south_set)
        .copied()
        .filter(|id| id.starts_with('c'))
        .collect();
    assert_eq!(dropouts, HashSet::from(["c5", "c6", "c7", "c8"]));

    assert!(
        by_id("central")
            .fixtures
            .iter()
            .any(|fixture| fixture.status == FixtureStatus::Scheduled),
        "rollover must regenerate Central fixtures after the berth merge"
    );
    assert!(
        by_id("north")
            .fixtures
            .iter()
            .any(|fixture| fixture.status == FixtureStatus::Scheduled)
            && by_id("south")
                .fixtures
                .iter()
                .any(|fixture| fixture.status == FixtureStatus::Scheduled),
        "feeders must also receive a new schedule"
    );

    // The berth-fed groups leave the ladder, but the plain pair below them
    // still swaps in the very same rollover.
    let interior_set: HashSet<&str> = by_id("interior")
        .participant_ids
        .iter()
        .map(String::as_str)
        .collect();
    let deep_set: HashSet<&str> = by_id("deep")
        .participant_ids
        .iter()
        .map(String::as_str)
        .collect();
    assert_eq!(
        interior_set,
        HashSet::from(["i1", "d1"]),
        "the tier below the groups still promotes: {:?}",
        by_id("interior").participant_ids
    );
    assert_eq!(
        deep_set,
        HashSet::from(["d2", "i2"]),
        "the tier below the groups still relegates: {:?}",
        by_id("deep").participant_ids
    );
}

/// A feeder that both sends clubs up through berths and swaps with the tier
/// below is touched by both rollover passes. Pins their order and their
/// agreement: run through `process_end_of_season` so reordering the calls in
/// `end_of_season/mod.rs`, or reading the frozen table instead of the live
/// roster, leaves a club registered with two competitions.
#[test]
fn process_end_of_season_never_leaves_a_club_in_two_leagues() {
    use std::collections::HashSet;

    let mut game = make_completed_season_game();
    game.manager.hire("c1".to_string());
    for id in ["c1", "c2", "c3", "c4", "m1", "m2", "l1", "l2"] {
        if !game.teams.iter().any(|team| team.id == id) {
            game.teams.push(make_team(id, &format!("{id} FC")));
        }
    }

    let table = |id: &str, priority: u32, rows: &[(&str, u32)], berths: Vec<Berth>| {
        let ids: Vec<String> = rows.iter().map(|(club, _)| club.to_string()).collect();
        League {
            id: id.to_string(),
            name: id.to_string(),
            country_id: Some("BR".to_string()),
            priority,
            season: 1,
            participant_ids: ids,
            standings: rows
                .iter()
                .map(|(club, points)| {
                    let mut entry = make_standing(club, 1, 0, 0, 1, 0);
                    entry.points = *points;
                    entry.played = 1;
                    entry
                })
                .collect(),
            berths,
            ..Default::default()
        }
    };

    let central = table(
        "central",
        0,
        &[("c1", 40), ("c2", 30), ("c3", 20), ("c4", 10)],
        vec![],
    );
    let mid = table(
        "mid",
        1,
        &[("m1", 20), ("m2", 10)],
        vec![Berth {
            target: "central".to_string(),
            rule: BerthRule::PositionRange { from: 1, to: 2 },
            fallback_to: None,
        }],
    );
    let low = table("low", 2, &[("l1", 20), ("l2", 10)], vec![]);
    game.league = Some(central.clone());
    game.competitions = vec![central, mid, low];

    process_end_of_season(&mut game);

    let by_id = |id: &str| game.competitions.iter().find(|c| c.id == id).expect(id);
    let roster = |id: &str| -> HashSet<&str> {
        by_id(id)
            .participant_ids
            .iter()
            .map(String::as_str)
            .collect()
    };
    let (central_set, mid_set, low_set) = (roster("central"), roster("mid"), roster("low"));

    assert!(
        central_set.is_disjoint(&mid_set)
            && central_set.is_disjoint(&low_set)
            && mid_set.is_disjoint(&low_set),
        "a club must play for exactly one league: central={:?} mid={:?} low={:?}",
        by_id("central").participant_ids,
        by_id("mid").participant_ids,
        by_id("low").participant_ids
    );
    for (id, size) in [("central", 4), ("mid", 2), ("low", 2)] {
        assert_eq!(
            by_id(id).participant_ids.len(),
            size,
            "{id} keeps its authored size: {:?}",
            by_id(id).participant_ids
        );
    }
    assert!(
        low_set.contains("m2"),
        "the ladder relegated m2, so the berth merge must not also promote it: {:?}",
        by_id("low").participant_ids
    );
    assert!(
        central_set.contains("m1"),
        "the place-getter still registered with mid is promoted: {:?}",
        by_id("central").participant_ids
    );
}
