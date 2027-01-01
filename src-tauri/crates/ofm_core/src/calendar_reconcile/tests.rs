use super::*;
use crate::calendar_booking::too_close;
use domain::league::{CompetitionFormat, FixtureCompetition as Kind, KnockoutRoundState};

fn day(y: i32, m: u32, d: u32) -> Day {
    Day::from_ymd(y, m, d).unwrap()
}

fn march(d: u32) -> Day {
    day(2033, 3, d)
}

fn text(date: Day) -> String {
    date.to_iso()
}

fn fx(competition: &str, id: &str, date: Day, home: &str, away: &str, kind: Kind) -> Fixture {
    Fixture {
        id: id.into(),
        competition_id: competition.into(),
        matchday: 1,
        date: text(date),
        home_team_id: home.into(),
        away_team_id: away.into(),
        competition: kind,
        ..Default::default()
    }
}

fn competition(id: &str, priority: u32, fixtures: Vec<Fixture>) -> League {
    let mut league = League::new(id.into(), id.into(), 2033, &[]);
    league.priority = priority;
    league.fixtures = fixtures;
    league
}

/// A knockout cup whose rounds are given as fixture lists; round `i` is complete when `completed[i]`.
fn knockout(id: &str, priority: u32, rounds: Vec<Vec<Fixture>>, completed: &[bool]) -> League {
    let mut cup = competition(id, priority, rounds.iter().flatten().cloned().collect());
    cup.rules.format = CompetitionFormat::Knockout;
    cup.rules.knockout_round_gap_days = 3;
    cup.rules.knockout_matches_per_day = 4;
    cup.knockout_rounds = rounds
        .iter()
        .enumerate()
        .map(|(index, fixtures)| KnockoutRoundState {
            id: format!("{id}-round-{index}"),
            fixture_ids: fixtures.iter().map(|f| f.id.clone()).collect(),
            completed: completed.get(index).copied().unwrap_or(false),
            ..Default::default()
        })
        .collect();
    cup.participant_ids = rounds[0]
        .iter()
        .flat_map(|f| [f.home_team_id.clone(), f.away_team_id.clone()])
        .collect();
    cup
}

fn none() -> BTreeSet<Day> {
    BTreeSet::new()
}

fn today() -> Day {
    day(2033, 2, 1)
}

fn run(world: &mut [League]) -> Plan {
    reconcile(world, &none(), today(), true).unwrap()
}

fn date_of(world: &[League], competition: &str, fixture: &str) -> Day {
    let found = world
        .iter()
        .find(|c| c.id == competition)
        .and_then(|c| c.fixtures.iter().find(|f| f.id == fixture))
        .unwrap_or_else(|| panic!("{competition}/{fixture} is missing"));
    Day::parse_lenient(&found.date).unwrap()
}

/// Every pair of fixtures of one club that sit closer than the rest window.
fn clashes(world: &[League]) -> Vec<(String, String, String)> {
    let mut rows: Vec<(&str, Day, &str)> = Vec::new();
    for fixture in world.iter().flat_map(|c| &c.fixtures) {
        if fixture.competition == Kind::InternationalNation {
            continue;
        }
        let date = Day::parse_lenient(&fixture.date).unwrap();
        rows.push((&fixture.home_team_id, date, &fixture.id));
        rows.push((&fixture.away_team_id, date, &fixture.id));
    }
    rows.sort();
    let mut found = Vec::new();
    for (i, a) in rows.iter().enumerate() {
        for b in &rows[i + 1..] {
            if a.0 != b.0 {
                break;
            }
            if too_close(a.1, b.1) {
                found.push((a.0.to_string(), a.2.to_string(), b.2.to_string()));
            }
        }
    }
    found
}

/// Given a cup tie and a league match of one club on the same day, when the calendar is
/// reconciled, then the league match moves to the first day three days clear of the cup tie.
#[test]
fn a_league_match_moves_to_the_earliest_day_free_for_both_clubs() {
    let mut world = vec![
        competition(
            "cup",
            1,
            vec![fx("cup", "c1", march(8), "a", "b", Kind::Cup)],
        ),
        competition(
            "league",
            2,
            vec![fx("league", "l1", march(8), "a", "c", Kind::League)],
        ),
    ];
    let plan = run(&mut world);
    assert_eq!(date_of(&world, "league", "l1"), march(11));
    assert_eq!(date_of(&world, "cup", "c1"), march(8));
    assert_eq!(plan.moves.len(), 1);
    assert_eq!(plan.moves[0].reason, RescheduleReason::CupTie);
}

/// Given a league round where only one match clashes, when reconciled, then only that match moves.
#[test]
fn only_the_clashing_match_moves() {
    let mut world = vec![
        competition(
            "cup",
            1,
            vec![fx("cup", "c1", march(8), "a", "b", Kind::Cup)],
        ),
        competition(
            "league",
            2,
            vec![
                fx("league", "l1", march(8), "a", "c", Kind::League),
                fx("league", "l2", march(8), "d", "e", Kind::League),
            ],
        ),
    ];
    run(&mut world);
    assert_eq!(date_of(&world, "league", "l2"), march(8));
}

/// Given a cup tie and a league match that clash, when reconciled, then the cup tie never moves for the league.
#[test]
fn a_cup_tie_never_moves_for_a_league_fixture() {
    let mut world = vec![
        competition(
            "league",
            1,
            vec![fx("league", "l1", march(8), "a", "c", Kind::League)],
        ),
        competition(
            "cup",
            2,
            vec![fx("cup", "c1", march(8), "a", "b", Kind::Cup)],
        ),
    ];
    run(&mut world);
    assert_eq!(date_of(&world, "cup", "c1"), march(8));
    assert_ne!(date_of(&world, "league", "l1"), march(8));
}

/// Given a continental tie and a domestic cup tie that clash, when reconciled, then the cup tie yields.
#[test]
fn a_domestic_cup_yields_to_a_continental_competition() {
    let mut world = vec![
        competition(
            "cup",
            1,
            vec![fx("cup", "c1", march(8), "a", "b", Kind::Cup)],
        ),
        competition(
            "euro",
            9,
            vec![fx("euro", "e1", march(8), "a", "z", Kind::ContinentalClub)],
        ),
    ];
    let plan = run(&mut world);
    assert_eq!(date_of(&world, "euro", "e1"), march(8));
    assert_eq!(date_of(&world, "cup", "c1"), march(11));
    assert_eq!(plan.moves[0].reason, RescheduleReason::ContinentalTie);
}

/// Given two cups colliding on a club, when reconciled, then the cup with the larger priority number yields.
#[test]
fn the_lower_priority_cup_moves_when_two_cups_collide() {
    let mut world = vec![
        competition(
            "a-cup-low",
            5,
            vec![fx("a-cup-low", "x", march(8), "a", "b", Kind::Cup)],
        ),
        competition(
            "z-cup-high",
            1,
            vec![fx("z-cup-high", "y", march(8), "a", "c", Kind::Cup)],
        ),
    ];
    run(&mut world);
    assert_eq!(date_of(&world, "z-cup-high", "y"), march(8));
    assert_eq!(date_of(&world, "a-cup-low", "x"), march(11));
}

/// Given a national league and a state championship colliding, when reconciled, then the larger priority number yields.
#[test]
fn the_state_championship_with_the_larger_priority_yields() {
    let mut world = vec![
        competition(
            "a-state",
            7,
            vec![fx("a-state", "s1", march(8), "a", "b", Kind::League)],
        ),
        competition(
            "z-serie-a",
            1,
            vec![fx("z-serie-a", "n1", march(8), "a", "c", Kind::League)],
        ),
    ];
    run(&mut world);
    assert_eq!(date_of(&world, "z-serie-a", "n1"), march(8));
    assert_eq!(date_of(&world, "a-state", "s1"), march(11));
}

/// Given a friendly clashing with a league match, when reconciled, then the friendly is dropped and the league match stays.
#[test]
fn a_friendly_yields_to_every_competitive_fixture() {
    let mut world = vec![competition(
        "league",
        1,
        vec![
            fx("league", "l1", march(8), "a", "c", Kind::League),
            fx("league", "f1", march(9), "a", "d", Kind::Friendly),
        ],
    )];
    let plan = run(&mut world);
    assert_eq!(date_of(&world, "league", "l1"), march(8));
    assert!(world[0].fixtures.iter().all(|f| f.id != "f1"));
    assert_eq!(
        plan.dropped_friendlies,
        vec![("league".to_string(), "f1".to_string())]
    );
}

/// Given a played fixture and a scheduled one that clash, when reconciled, then the played one never moves.
#[test]
fn a_played_or_live_fixture_never_moves() {
    for status in [FixtureStatus::Completed, FixtureStatus::InProgress] {
        let mut played = fx("league", "l1", march(8), "a", "c", Kind::League);
        played.status = status;
        let mut world = vec![
            competition("league", 2, vec![played]),
            competition(
                "cup",
                1,
                vec![fx("cup", "c1", march(9), "a", "b", Kind::Cup)],
            ),
        ];
        run(&mut world);
        assert_eq!(date_of(&world, "league", "l1"), march(8));
        assert_eq!(date_of(&world, "cup", "c1"), march(11));
    }
}

/// Given a fixture dated today, when reconciled, then it does not move; one dated tomorrow can.
#[test]
fn a_fixture_dated_today_never_moves() {
    let mut world = vec![
        competition(
            "cup",
            1,
            vec![fx("cup", "c1", today(), "a", "b", Kind::Cup)],
        ),
        competition(
            "league",
            2,
            vec![fx("league", "l1", today(), "a", "c", Kind::League)],
        ),
    ];
    run(&mut world);
    assert_eq!(date_of(&world, "league", "l1"), today());
}

/// Given a blackout over a league match, when reconciled, then it moves off it with the window as the reason.
#[test]
fn a_league_match_moves_off_an_international_window() {
    let mut world = vec![competition(
        "league",
        1,
        vec![fx("league", "l1", march(8), "a", "c", Kind::League)],
    )];
    let blackout: BTreeSet<_> = (8..=10).map(march).collect();
    let plan = reconcile(&mut world, &blackout, today(), true).unwrap();
    assert_eq!(date_of(&world, "league", "l1"), march(11));
    assert_eq!(plan.moves[0].reason, RescheduleReason::InternationalWindow);
}

/// Given national-team fixtures that share ids with no club, when reconciled, then they neither move nor block club fixtures.
#[test]
fn national_team_fixtures_are_ignored() {
    let mut world = vec![
        competition(
            "wc",
            9,
            vec![fx(
                "wc",
                "w1",
                march(8),
                "a",
                "z",
                Kind::InternationalNation,
            )],
        ),
        competition(
            "league",
            1,
            vec![fx("league", "l1", march(8), "a", "c", Kind::League)],
        ),
    ];
    let plan = run(&mut world);
    assert!(plan.moves.is_empty());
}

/// Given a postponed league match that lands after the league's last round, when reconciled, then it is allowed to.
#[test]
fn a_postponed_match_may_land_after_the_last_round() {
    let mut world = vec![
        competition(
            "league",
            2,
            vec![
                fx("league", "l1", march(1), "a", "b", Kind::League),
                fx("league", "l2", march(8), "a", "b", Kind::League),
            ],
        ),
        competition(
            "cup",
            1,
            vec![fx("cup", "c1", march(7), "a", "z", Kind::Cup)],
        ),
    ];
    run(&mut world);
    assert!(date_of(&world, "league", "l2") > march(8));
}

/// Given a final round of three matches with one clash, when reconciled, then that match moves alone.
#[test]
fn a_final_round_match_that_clashes_moves_alone() {
    let mut world = vec![
        competition(
            "cup",
            1,
            vec![fx("cup", "c1", march(8), "a", "z", Kind::Cup)],
        ),
        competition(
            "league",
            2,
            vec![
                fx("league", "l1", march(8), "a", "b", Kind::League),
                fx("league", "l2", march(8), "c", "d", Kind::League),
                fx("league", "l3", march(8), "e", "f", Kind::League),
            ],
        ),
    ];
    run(&mut world);
    assert_eq!(date_of(&world, "league", "l2"), march(8));
    assert_eq!(date_of(&world, "league", "l3"), march(8));
    assert_ne!(date_of(&world, "league", "l1"), march(8));
}

/// Given a cup draw nobody follows that clashes with a followed league fixture, when reconciled, then the league fixture moves.
#[test]
fn an_unfollowed_cup_draw_displaces_a_followed_league_fixture() {
    let mut world = vec![
        competition(
            "league-followed",
            1,
            vec![fx(
                "league-followed",
                "l1",
                march(8),
                "a",
                "b",
                Kind::League,
            )],
        ),
        competition(
            "cup-unfollowed",
            0,
            vec![fx("cup-unfollowed", "c1", march(9), "a", "z", Kind::Cup)],
        ),
    ];
    run(&mut world);
    assert_eq!(date_of(&world, "cup-unfollowed", "c1"), march(9));
    assert!(!too_close(
        date_of(&world, "league-followed", "l1"),
        march(9)
    ));
}

/// Given a knockout whose next round is still to be drawn, when a league match must move, then it
/// never lands on the dates that round could claim for the clubs still in it.
#[test]
fn a_shadow_date_is_never_a_displacement_target() {
    // Round 1 (two ties, unplayed) is on Mar 1; the next round is predicted for Mar 4 (gap 3).
    let cup = knockout(
        "cup",
        1,
        vec![vec![
            fx("cup", "c1", march(1), "a", "b", Kind::Cup),
            fx("cup", "c2", march(1), "c", "d", Kind::Cup),
        ]],
        &[],
    );
    let league = competition(
        "league",
        2,
        vec![fx("league", "l1", march(2), "a", "x", Kind::League)],
    );
    let mut world = vec![cup, league];
    run(&mut world);
    // Mar 4 is the first firm-legal day for a, but the next cup round may claim it, so the league
    // match goes three days clear of that shadow.
    assert_eq!(date_of(&world, "league", "l1"), march(7));
}

/// Given a cup whose first knockout round is drawn, as a straight knockout and as a group stage
/// whose bracket now exists, and a league match that has to move off that round's eve
/// When the calendar is reconciled
/// Then in both cups the league match stays clear of the date the next round could claim
#[test]
fn a_drawn_bracket_keeps_its_next_round_clear_whatever_the_cups_format() {
    for format in [
        CompetitionFormat::Knockout,
        CompetitionFormat::GroupAndKnockout,
    ] {
        let mut cup = knockout(
            "cup",
            1,
            vec![vec![
                fx("cup", "c1", march(1), "a", "b", Kind::Cup),
                fx("cup", "c2", march(1), "c", "d", Kind::Cup),
            ]],
            &[],
        );
        cup.rules.format = format.clone();
        let league = competition(
            "league",
            2,
            vec![fx("league", "l1", march(2), "a", "x", Kind::League)],
        );
        let mut world = vec![cup, league];

        run(&mut world);

        assert_eq!(
            date_of(&world, "league", "l1"),
            march(7),
            "{format:?}: the league match took the date the next round may claim"
        );
    }
}

/// Given a league match that already sits on a day a cup draw could claim but clashes with nothing firm,
/// when reconciled, then it stays: shadows constrain targets only.
#[test]
fn a_shadow_alone_never_moves_a_fixture() {
    let cup = knockout(
        "cup",
        1,
        vec![vec![
            fx("cup", "c1", march(1), "a", "b", Kind::Cup),
            fx("cup", "c2", march(1), "c", "d", Kind::Cup),
        ]],
        &[],
    );
    let league = competition(
        "league",
        2,
        vec![fx("league", "l1", march(5), "a", "x", Kind::League)],
    );
    let mut world = vec![cup, league];
    let plan = run(&mut world);
    assert!(plan.moves.is_empty());
}

/// Given a cup in its semifinals, when a league match of a surviving club and one of an eliminated club
/// both have to move, then only the survivor keeps clear of the dates the final could claim.
#[test]
fn an_eliminated_club_frees_its_shadow_dates() {
    let quarterfinals = vec![
        fx("cup", "q1", day(2033, 2, 20), "a", "b", Kind::Cup),
        fx("cup", "q2", day(2033, 2, 20), "c", "d", Kind::Cup),
        fx("cup", "q3", day(2033, 2, 20), "e", "f", Kind::Cup),
        fx("cup", "q4", day(2033, 2, 20), "g", "h", Kind::Cup),
    ];
    let semifinals = vec![
        fx("cup", "s1", march(1), "a", "c", Kind::Cup),
        fx("cup", "s2", march(1), "e", "g", Kind::Cup),
    ];
    let mut cup = knockout("cup", 1, vec![quarterfinals, semifinals], &[true, false]);
    for fixture in cup.fixtures.iter_mut().filter(|f| f.id.starts_with('q')) {
        fixture.status = FixtureStatus::Completed;
    }
    // The final would be predicted for Mar 4 (gap 3), but a continental tie of the surviving club
    // "a" on Mar 4 is another cup-layer date involving a finalist, so the final is predicted for
    // Mar 7 for a, c, e and g. Both league matches clash on Mar 4 with that tie: the survivor's
    // and the eliminated club's, which is its opponent.
    let euro = competition(
        "euro",
        9,
        vec![fx("euro", "e1", march(4), "b", "a", Kind::ContinentalClub)],
    );
    let league = competition(
        "league",
        2,
        vec![
            fx("league", "survivor", march(4), "a", "x", Kind::League),
            fx("league", "eliminated", march(4), "b", "y", Kind::League),
        ],
    );
    let mut world = vec![cup, euro, league];
    run(&mut world);
    assert_eq!(date_of(&world, "league", "eliminated"), march(7));
    assert_eq!(date_of(&world, "league", "survivor"), march(10));
}

/// Given the same world twice, when reconciled, then the second sweep moves nothing.
#[test]
fn the_sweep_changes_nothing_on_a_clean_calendar() {
    let mut world = vec![
        competition(
            "cup",
            1,
            vec![fx("cup", "c1", march(8), "a", "b", Kind::Cup)],
        ),
        competition(
            "league",
            2,
            vec![fx("league", "l1", march(8), "a", "c", Kind::League)],
        ),
    ];
    assert!(!run(&mut world).moves.is_empty());
    let settled = serde_json::to_value(&world).unwrap();
    assert!(run(&mut world).moves.is_empty());
    assert_eq!(serde_json::to_value(&world).unwrap(), settled);
    assert!(clashes(&world).is_empty());
}

/// Given the competitions in any order, when reconciled, then the result is identical.
#[test]
fn the_result_does_not_depend_on_input_order() {
    let build = || {
        vec![
            competition(
                "league",
                3,
                vec![fx("league", "l1", march(8), "a", "c", Kind::League)],
            ),
            competition(
                "cup",
                1,
                vec![fx("cup", "c1", march(8), "a", "b", Kind::Cup)],
            ),
            competition(
                "euro",
                0,
                vec![fx("euro", "e1", march(9), "a", "z", Kind::ContinentalClub)],
            ),
        ]
    };
    let mut forward = build();
    let mut reversed = build();
    reversed.reverse();
    run(&mut forward);
    run(&mut reversed);
    reversed.reverse();
    assert_eq!(
        serde_json::to_value(&forward).unwrap(),
        serde_json::to_value(&reversed).unwrap()
    );
}

/// Given moves are applied, then every move goes forward and nothing already settled changes.
#[test]
fn moves_are_forward_only() {
    let mut world = vec![
        competition(
            "cup",
            1,
            vec![fx("cup", "c1", march(8), "a", "b", Kind::Cup)],
        ),
        competition(
            "league",
            2,
            vec![fx("league", "l1", march(9), "a", "c", Kind::League)],
        ),
    ];
    let plan = run(&mut world);
    assert!(plan.moves.iter().all(|m| m.to > m.from));
}

/// Given a calendar with no legal day inside the search cap, when reconciled, then it fails loudly instead of hanging.
#[test]
fn a_search_past_the_cap_fails_loudly_instead_of_hanging() {
    let mut world = vec![
        competition(
            "cup",
            1,
            vec![fx("cup", "c1", march(8), "a", "b", Kind::Cup)],
        ),
        competition(
            "league",
            2,
            vec![fx("league", "l1", march(8), "a", "c", Kind::League)],
        ),
    ];
    let blackout: BTreeSet<_> = (0..=800)
        .map(|d| march(1).add_days(d))
        .filter(|d| *d != march(8))
        .collect();
    let error = reconcile(&mut world, &blackout, today(), true).unwrap_err();
    assert!(matches!(error, ReconcileError::SearchCapExceeded { .. }));
}

/// Given an unpadded date without a clash, when the calendar settles, then the saved text stays intact.
#[test]
fn an_unchanged_fixture_keeps_its_unpadded_date() {
    let mut fixture = fx("league", "l1", march(8), "a", "c", Kind::League);
    fixture.date = "2033-3-8".into();
    let mut world = vec![competition("league", 1, vec![fixture])];
    assert!(run(&mut world).moves.is_empty());
    assert_eq!(world[0].fixtures[0].date, "2033-3-8");
}

/// Given a fixture with an unreadable date, when reconciled, then it fails instead of guessing.
#[test]
fn an_unreadable_date_is_an_error_not_a_guess() {
    let mut bad = fx("league", "l1", march(8), "a", "c", Kind::League);
    bad.date = "soon".into();
    let mut world = vec![competition("league", 1, vec![bad])];
    assert!(matches!(
        reconcile(&mut world, &none(), today(), true),
        Err(ReconcileError::UnreadableDate { .. })
    ));
}

/// Given moves are applied for a published calendar, then the original date and reason are recorded once;
/// generation passes false and records nothing.
#[test]
fn postponements_are_recorded_only_when_asked_and_keep_the_first_date() {
    let build = || {
        vec![
            competition(
                "cup",
                1,
                vec![fx("cup", "c1", march(8), "a", "b", Kind::Cup)],
            ),
            competition(
                "league",
                2,
                vec![fx("league", "l1", march(8), "a", "c", Kind::League)],
            ),
        ]
    };
    let mut quiet = build();
    reconcile(&mut quiet, &none(), today(), false).unwrap();
    assert!(quiet[1].fixtures[0].postponement.is_none());

    let mut published = build();
    reconcile(&mut published, &none(), today(), true).unwrap();
    let first = published[1].fixtures[0].postponement.clone().unwrap();
    assert_eq!(first.original_date, "2033-03-08");
    // A later cup draw moves it again; the first original date is kept.
    published.push(competition(
        "late",
        0,
        vec![fx("late", "x", march(11), "a", "q", Kind::ContinentalClub)],
    ));
    reconcile(&mut published, &none(), today(), true).unwrap();
    assert_eq!(
        published[1].fixtures[0]
            .postponement
            .as_ref()
            .unwrap()
            .original_date,
        "2033-03-08"
    );
    assert!(published[1].fixtures[0].date > text(march(11)));
}

/// Given a feeding round pushed past its successor's date by an international window, when reconciled,
/// then the successor moves to after the last match that feeds it.
#[test]
fn a_seeded_round_is_never_dated_before_its_feeding_round() {
    let round_one = vec![
        fx("cup", "c1", march(9), "a", "b", Kind::Cup),
        fx("cup", "c2", march(9), "c", "d", Kind::Cup),
    ];
    let round_two = vec![fx("cup", "c3", march(10), "e", "f", Kind::Cup)];
    let mut world = vec![knockout("cup", 1, vec![round_one, round_two], &[])];
    let blackout: BTreeSet<_> = (9..=11).map(march).collect();
    reconcile(&mut world, &blackout, today(), true).unwrap();
    assert_eq!(date_of(&world, "cup", "c1"), march(12));
    assert!(date_of(&world, "cup", "c3") > date_of(&world, "cup", "c1"));
}

/// Given round two authored before round one, when reconciled, then round two is moved to after
/// the last match of round one.
#[test]
fn a_successor_authored_before_its_feeders_is_moved_after_them() {
    let round_one = vec![
        fx("cup", "c1", march(12), "a", "b", Kind::Cup),
        fx("cup", "c2", march(12), "c", "d", Kind::Cup),
    ];
    let round_two = vec![fx("cup", "c3", march(10), "e", "f", Kind::Cup)];
    let mut world = vec![knockout("cup", 1, vec![round_one, round_two], &[])];
    let plan = run(&mut world);
    assert_eq!(date_of(&world, "cup", "c1"), march(12));
    assert!(date_of(&world, "cup", "c3") > march(12));
    assert_eq!(plan.moves.len(), 1);
}

/// Given a cup with a round still to be drawn and many unrelated cups playing nearby dates, when a
/// league match of a club in the first cup is displaced, then the unrelated cups do not push the
/// first cup's predicted round away: the match avoids the predicted date.
#[test]
fn unrelated_cups_do_not_hide_a_cups_predicted_round() {
    let aug = |d: u32| day(2033, 8, d);
    let ties = vec![
        fx("cup", "t1", aug(1), "a", "b", Kind::Cup),
        fx("cup", "t2", aug(1), "c", "d", Kind::Cup),
    ];
    let mut world = vec![
        knockout("cup", 1, vec![ties], &[]),
        competition(
            "league",
            9,
            vec![fx("league", "l1", aug(2), "a", "z", Kind::League)],
        ),
    ];
    for index in 0..19u32 {
        let id = format!("other-{index}");
        let fixture = fx(
            &id,
            "o1",
            aug(2 + index),
            &format!("p{index}"),
            &format!("q{index}"),
            Kind::Cup,
        );
        world.push(knockout(&id, 2, vec![vec![fixture]], &[]));
    }
    run(&mut world);
    assert_eq!(date_of(&world, "league", "l1"), aug(7));
}

/// Given a tie of a friendly cup that clashes with a league match, when reconciled, then the tie is
/// moved, not dropped: the next round of its bracket names the winner.
#[test]
fn a_clashing_friendly_cup_tie_moves_instead_of_being_dropped() {
    let tie = fx("fc", "t1", march(10), "a", "b", Kind::FriendlyCup);
    let mut world = vec![
        knockout("fc", 5, vec![vec![tie]], &[]),
        competition(
            "league",
            1,
            vec![fx("league", "l1", march(10), "a", "z", Kind::League)],
        ),
    ];
    let plan = run(&mut world);
    assert!(plan.dropped_friendlies.is_empty());
    assert!(date_of(&world, "fc", "t1") > march(10));
    assert_eq!(date_of(&world, "league", "l1"), march(10));
}

/// Given a friendly outside any knockout bracket that clashes with a league match, when reconciled, then it is still dropped.
#[test]
fn a_clashing_one_off_friendly_is_still_dropped() {
    let mut world = vec![competition(
        "league",
        1,
        vec![
            fx("league", "l1", march(10), "a", "z", Kind::League),
            fx("league", "f1", march(10), "a", "y", Kind::Friendly),
        ],
    )];
    let plan = run(&mut world);
    assert_eq!(plan.dropped_friendlies.len(), 1);
}

/// Given a cup whose round gap is seven days and a feeder moved to a later day, when reconciled,
/// then the successor is dated the gap after the feeder, not one day after.
#[test]
fn a_successor_waits_the_cups_round_gap_after_its_feeder() {
    let round_one = vec![fx("cup", "c1", march(10), "a", "b", Kind::Cup)];
    let round_two = vec![fx("cup", "c2", march(11), "c", "d", Kind::Cup)];
    let mut cup = knockout("cup", 1, vec![round_one, round_two], &[]);
    cup.rules.knockout_round_gap_days = 7;
    let mut world = vec![cup];
    run(&mut world);
    assert_eq!(date_of(&world, "cup", "c1"), march(10));
    assert_eq!(date_of(&world, "cup", "c2"), march(17));
}

/// Given six entrants whose first round has two byes and the next round four clubs, when shadows
/// are booked one match a day, then the final's shadow lands where the four-club round leaves it.
#[test]
fn byes_are_not_halved_with_the_players_when_predicting_rounds() {
    let ties = vec![
        fx("cup", "c1", march(10), "a", "b", Kind::Cup),
        fx("cup", "c2", march(10), "c", "d", Kind::Cup),
    ];
    let mut cup = knockout("cup", 1, vec![ties], &[]);
    cup.rules.knockout_matches_per_day = 1;
    cup.knockout_rounds[0].bye_team_ids = vec!["e".into(), "f".into()];
    let settled: HashMap<(&str, &str), Day> = cup
        .fixtures
        .iter()
        .map(|f| (("cup", f.id.as_str()), march(10)))
        .collect();
    let mut occupancy = Occupancy::default();

    shadows::book_cup_shadows(
        &mut occupancy,
        &cup,
        &settled,
        &none(),
        &none(),
        Layer::DomesticCup,
    );

    // Round two: four clubs, two ties, one a day: 13 and 14 March. The final follows on 17 March,
    // so its shadow blocks 19 March. Halving the byes too would put it on 16 March.
    assert!(!occupancy.is_free_of_shadows("e", march(19)));
}

/// Given eight entrants whose quarterfinals (two ties, one match a day) take 13 and 14 March
/// When shadows are booked
/// Then the final is predicted for 17 March, the round gap after the quarterfinals' last day:
///      19 March is within its rest window and 20 March is not
#[test]
fn a_predicted_round_follows_the_last_day_of_the_round_before_it() {
    let ties = vec![
        fx("cup", "c1", march(10), "a", "b", Kind::Cup),
        fx("cup", "c2", march(10), "c", "d", Kind::Cup),
        fx("cup", "c3", march(10), "e", "f", Kind::Cup),
        fx("cup", "c4", march(10), "g", "h", Kind::Cup),
    ];
    let mut cup = knockout("cup", 1, vec![ties], &[]);
    cup.rules.knockout_matches_per_day = 1;
    let settled: HashMap<(&str, &str), Day> = cup
        .fixtures
        .iter()
        .map(|f| (("cup", f.id.as_str()), march(10)))
        .collect();
    let mut occupancy = Occupancy::default();

    shadows::book_cup_shadows(
        &mut occupancy,
        &cup,
        &settled,
        &none(),
        &none(),
        Layer::DomesticCup,
    );

    assert!(!occupancy.is_free_of_shadows("a", march(19)));
    assert!(
        occupancy.is_free_of_shadows("a", march(20)),
        "the final was predicted after 17 March"
    );
}

/// Given a friendly-cup tie that has to move off a domestic cup tie of the same club, and the
/// domestic cup's next round predicted for the first day the tie could go to
/// When the calendar is reconciled
/// Then the friendly-cup tie, like a league match, stays clear of that predicted round
#[test]
fn a_moved_friendly_keeps_clear_of_a_cups_predicted_round() {
    let cup = knockout(
        "cup",
        1,
        vec![vec![
            fx("cup", "c1", march(1), "a", "b", Kind::Cup),
            fx("cup", "c2", march(1), "c", "d", Kind::Cup),
        ]],
        &[],
    );
    let friendly_cup = knockout(
        "fc",
        5,
        vec![vec![fx("fc", "t1", march(2), "a", "x", Kind::FriendlyCup)]],
        &[],
    );
    let mut world = vec![cup, friendly_cup];

    run(&mut world);

    // 4 March is the first day three clear of a's tie on the 1st, but the cup's next round may
    // claim it, so the friendly goes three days clear of that shadow.
    assert_eq!(date_of(&world, "fc", "t1"), march(7));
}

/// Given clubs of a cup who also play another cup, a league and the cup itself
/// When the dates that may push the cup's predicted rounds are gathered
/// Then only the other cup's tie counts: a league match and the cup's own ties do not
#[test]
fn only_another_cups_ties_push_a_cups_predicted_round() {
    let cup = knockout(
        "cup",
        1,
        vec![vec![fx("cup", "c1", march(1), "a", "b", Kind::Cup)]],
        &[],
    );
    let other_cup = knockout(
        "other",
        2,
        vec![vec![fx("other", "o1", march(5), "a", "y", Kind::Cup)]],
        &[],
    );
    let league = competition(
        "league",
        3,
        vec![fx("league", "l1", march(3), "b", "z", Kind::League)],
    );
    let world = [cup, other_cup, league];
    let items: Vec<Item> = world
        .iter()
        .map(|competition| {
            let fixture = &competition.fixtures[0];
            let date = Day::parse_lenient(&fixture.date).unwrap();
            Item {
                competition,
                fixture,
                date,
                layer: Layer::of(&fixture.competition),
                movable: true,
                round: 0,
                settle_on: date,
            }
        })
        .collect();
    let settled: HashMap<(&str, &str), Day> =
        items.iter().map(|item| (item.key(), item.date)).collect();

    let dates = cup_dates_outside(&settled, &items, "cup", &["a", "b"]);

    assert_eq!(dates, BTreeSet::from([march(5)]));
}

/// Given a knockout cup whose final has been played
/// When the clubs still alive in it are asked for
/// Then there are none: a finished cup claims no more dates
#[test]
fn a_cup_whose_final_is_played_has_no_one_left_to_shadow() {
    let mut cup = knockout(
        "cup",
        1,
        vec![
            vec![
                fx("cup", "s1", march(1), "a", "b", Kind::Cup),
                fx("cup", "s2", march(1), "c", "d", Kind::Cup),
            ],
            vec![fx("cup", "f1", march(4), "a", "c", Kind::Cup)],
        ],
        &[true, true],
    );
    for fixture in &mut cup.fixtures {
        fixture.status = FixtureStatus::Completed;
    }

    assert!(shadows::alive_clubs(&cup).is_empty());
}

/// Given a knockout cup whose first-round ties are scheduled but whose bracket has no round
/// state yet (a hand-authored or older cup), and a league match that has to move off a tie's eve
/// When the calendar is reconciled
/// Then every entrant is still in the cup, so the league match stays clear of its next round
#[test]
fn an_undrawn_knockout_cup_still_keeps_its_next_round_clear() {
    let mut cup = competition(
        "cup",
        1,
        vec![
            fx("cup", "c1", march(1), "a", "b", Kind::Cup),
            fx("cup", "c2", march(1), "c", "d", Kind::Cup),
        ],
    );
    cup.rules.format = CompetitionFormat::Knockout;
    cup.rules.knockout_round_gap_days = 3;
    cup.rules.knockout_matches_per_day = 4;
    cup.participant_ids = ["a", "b", "c", "d"].map(String::from).to_vec();
    let league = competition(
        "league",
        2,
        vec![fx("league", "l1", march(2), "a", "x", Kind::League)],
    );
    let mut world = vec![cup, league];

    run(&mut world);

    // 4 March is the first day three clear of a's tie, but the next round may claim it.
    assert_eq!(date_of(&world, "league", "l1"), march(7));
}

/// Given a cup with its quarterfinals played on 20 February and its semifinals on 1 March, a played
/// league match, and a semifinalist's league match the day after its quarterfinal
/// When the calendar is reconciled
/// Then the final is predicted from the semifinals, so nothing claims 23 February and the league
///      match moves there, the first day three clear of the quarterfinal
#[test]
fn a_cups_rounds_are_predicted_from_its_settled_dates() {
    let quarterfinals = vec![
        fx("cup", "q1", day(2033, 2, 20), "a", "b", Kind::Cup),
        fx("cup", "q2", day(2033, 2, 20), "c", "d", Kind::Cup),
        fx("cup", "q3", day(2033, 2, 20), "e", "f", Kind::Cup),
        fx("cup", "q4", day(2033, 2, 20), "g", "h", Kind::Cup),
    ];
    let semifinals = vec![
        fx("cup", "s1", march(1), "a", "c", Kind::Cup),
        fx("cup", "s2", march(1), "e", "g", Kind::Cup),
    ];
    let mut cup = knockout("cup", 1, vec![quarterfinals, semifinals], &[true, false]);
    for fixture in cup.fixtures.iter_mut().filter(|f| f.id.starts_with('q')) {
        fixture.status = FixtureStatus::Completed;
    }
    let mut played = fx("league", "l0", day(2033, 2, 10), "y", "z", Kind::League);
    played.status = FixtureStatus::Completed;
    let league = competition(
        "league",
        2,
        vec![
            played,
            fx("league", "l1", day(2033, 2, 21), "a", "x", Kind::League),
        ],
    );
    let mut world = vec![cup, league];

    run(&mut world);

    assert_eq!(date_of(&world, "league", "l1"), day(2033, 2, 23));
}

/// Given a world with a clash and a long played history, when the plan is made, then it is exactly
/// the plan of the world without the history: history beyond the rest window is not looked at,
/// which is what keeps the daily sweep cheap.
#[test]
fn old_history_does_not_change_the_plan() {
    let clash = || {
        vec![
            competition(
                "league",
                1,
                vec![fx("league", "l1", march(10), "a", "z", Kind::League)],
            ),
            competition(
                "cup",
                2,
                vec![fx("cup", "t1", march(10), "a", "b", Kind::Cup)],
            ),
        ]
    };
    let mut with_history = clash();
    for index in 0..2_000u32 {
        let mut played = fx(
            "league",
            &format!("old-{index}"),
            day(2032, 1, 1).add_days(i64::from(index % 300)),
            "a",
            "z",
            Kind::League,
        );
        played.status = FixtureStatus::Completed;
        with_history[0].fixtures.push(played);
    }

    let lean = plan(&clash(), &none(), today()).unwrap();
    let full = plan(&with_history, &none(), today()).unwrap();

    assert_eq!(lean.moves, full.moves);
    assert!(!lean.moves.is_empty(), "the world has a clash to plan for");
}

/// Given a settle for a calendar whose first day still to be played is 10 March, and a match dated
/// 10 March on a blackout date,
/// When the calendar is settled,
/// Then that match moves: the first day still to be played is not yet played.
#[test]
fn a_match_dated_the_first_day_still_to_be_played_may_move() {
    let mut world = vec![competition(
        "league",
        1,
        vec![fx("league", "l1", march(10), "a", "z", Kind::League)],
    )];
    let blackout = BTreeSet::from([march(10)]);

    let moved = settle_calendar(&mut world, &[], &blackout, march(10), |_| true);

    assert_eq!(moved.len(), 1);
    assert!(date_of(&world, "league", "l1") > march(10));
}

/// Given a world with a long played history, when its items are collected, then the history is
/// not among them: that is the whole saving of the daily sweep, so it is counted, not timed.
#[test]
fn collecting_items_skips_history_beyond_the_rest_window() {
    let mut competitions = vec![competition(
        "league",
        1,
        vec![fx("league", "l1", march(10), "a", "z", Kind::League)],
    )];
    for index in 0..300u32 {
        let mut played = fx(
            "league",
            &format!("old-{index}"),
            day(2032, 1, 1).add_days(i64::from(index)),
            "a",
            "z",
            Kind::League,
        );
        played.status = FixtureStatus::Completed;
        competitions[0].fixtures.push(played);
    }
    // One played fixture each side of the window's edge, and one on the day itself.
    for (id, date) in [("edge", day(2033, 1, 29)), ("inside", day(2033, 1, 31))] {
        let mut played = fx("league", id, date, "a", "z", Kind::League);
        played.status = FixtureStatus::Completed;
        competitions[0].fixtures.push(played);
    }

    let rounds = round_index(&competitions);
    let items = collect_items(&competitions, &rounds, day(2033, 2, 1)).unwrap();

    let ids: Vec<&str> = items.iter().map(|item| item.fixture.id.as_str()).collect();
    assert!(
        ids.contains(&"l1") && ids.contains(&"inside") && ids.contains(&"edge"),
        "{ids:?}"
    );
    assert!(ids.len() <= 3, "history was collected: {} items", ids.len());
}

/// Given a cup whose round gap is thirty days and a feeding match played long before today, with
/// its successor still scheduled inside that gap,
/// When the plan is made,
/// Then the successor waits out the gap: a played match of a bracket is never dropped as history.
#[test]
fn a_played_feeder_long_ago_still_holds_back_its_successor() {
    let mut feeder = fx("cup", "c1", day(2033, 1, 10), "a", "b", Kind::Cup);
    feeder.status = FixtureStatus::Completed;
    let successor = fx("cup", "c2", day(2033, 2, 5), "c", "d", Kind::Cup);
    let mut cup = knockout(
        "cup",
        1,
        vec![vec![feeder], vec![successor]],
        &[true, false],
    );
    cup.rules.knockout_round_gap_days = 30;
    let mut world = vec![cup];

    run(&mut world);

    assert_eq!(date_of(&world, "cup", "c2"), day(2033, 2, 9));
}
