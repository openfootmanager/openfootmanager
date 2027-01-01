use super::*;

fn three(id: &str, priority: u32, [first, second, third]: [&str; 3]) -> League {
    division(id, priority, "BR", &[(first, 9), (second, 6), (third, 0)])
}

fn feeders(first: [&str; 3], second: [&str; 3]) -> [League; 3] {
    let mut north = three("north", 1, first);
    let mut south = three("south", 2, second);
    for source in [&mut north, &mut south] {
        source.berths.push(position_berth("central", 1, 1));
    }
    [three("central", 0, ["p", "q", "r"]), north, south]
}

// The two standings need not rank a departing club in the same place.
fn expect_exchange(divisions: [League; 3], rosters: [[&str; 3]; 3], places: [&[usize]; 3]) {
    for order in ORDERS {
        let mut game = in_order(&divisions, order);
        for (index, marks) in order.into_iter().zip(read_zones(&game)) {
            let expected = if index == 0 {
                json!({"promotion": [], "relegation": places[index]})
            } else {
                json!({"promotion": places[index], "relegation": []})
            };
            assert_eq!(marks, expected, "{} {order:?}", divisions[index].id);
        }
        renew(&mut game);
        for (division, clubs) in divisions.iter().zip(rosters) {
            assert_eq!(
                participants(&game, &division.id),
                clubs,
                "{} {order:?}",
                division.id
            );
        }
    }
}

/// Given an old target also awards a place to itself, when a real feeder sends a winner,
/// then the target exchanges just once and never adds the winner twice.
#[test]
fn a_legacy_self_target_cannot_double_an_arrival() {
    let mut divisions = feeders(["a", "b", "c"], ["d", "e", "f"]);
    divisions[0].berths.push(position_berth("central", 1, 1));
    divisions[2].berths.clear();
    divisions[2].country_id = Some("ENG".into());
    expect_exchange(
        divisions,
        [["p", "q", "a"], ["b", "c", "r"], ["d", "e", "f"]],
        [&[3], &[1], &[]],
    );
}

/// Given tied halves with an internal berth and two lower divisions,
/// when only the second division awards a real place, then both halves take its
/// winner and the third division has no automatic exchange with the second.
#[test]
fn tied_halves_leave_only_declared_exchanges_in_the_country() {
    let opening = three("opening", 0, ["p", "q", "r"]);
    let mut closing = three("closing", 0, ["r", "p", "q"]);
    closing.berths.push(position_berth("opening", 1, 1));
    let mut second = three("second", 1, ["x", "y", "z"]);
    second.berths.push(position_berth("opening", 1, 1));
    let third = three("third", 2, ["a", "b", "c"]);

    let renewed = check(world(vec![opening, closing, second, third]), 3);
    for half in ["opening", "closing"] {
        assert_eq!(participants(&renewed, half), ["p", "q", "x"]);
    }
    assert_eq!(participants(&renewed, "second"), ["y", "z", "r"]);
    assert_eq!(participants(&renewed, "third"), ["a", "b", "c"]);
}

/// Given both tied halves offer x a place and have different last clubs,
/// when closing also awards a place into opening, then closing still sorts
/// first by id and sends r down, just as it did without the internal berth.
#[test]
fn an_internal_berth_cannot_change_which_half_decides_the_return() {
    let opening = three("opening", 0, ["r", "p", "q"]);
    let closing = three("closing", 0, ["p", "q", "r"]);
    let mut lower = three("lower", 1, ["x", "y", "z"]);
    for half in ["opening", "closing"] {
        lower.berths.push(position_berth(half, 1, 1));
    }
    let mut leagues = [opening, closing, lower];
    for linked in [false, true] {
        if linked {
            leagues[1].berths.push(position_berth("opening", 1, 1));
        }
        for order in ORDERS {
            let renewed = check(in_order(&leagues, order), 3);
            assert_eq!(participants(&renewed, "lower"), ["y", "z", "r"]);
            for half in ["opening", "closing"] {
                assert_eq!(participants(&renewed, half), ["p", "q", "x"]);
            }
        }
    }
}

fn assert_one_external_feeder(from: &str, to: &str) {
    let mut opening = three("opening", 0, ["p", "q", "r"]);
    let mut closing = three("closing", 1, ["r", "p", "q"]);
    let mut lower = three("lower", 2, ["x", "y", "z"]);
    lower.berths.push(position_berth("opening", 1, 1));
    for half in [&mut opening, &mut closing] {
        if half.id == from {
            half.berths.push(position_berth(to, 1, 1));
        }
    }
    let leagues = [opening, closing, lower];
    for order in ORDERS {
        let game = in_order(&leagues, order);
        let places = crate::board_expectations::RelegationPlaces::new(&game.competitions);
        for id in ["opening", "closing"] {
            assert_eq!(places.of(game.competition_by_id(id).unwrap()), 1);
        }
        let renewed = check(game, 3);
        for id in ["opening", "closing"] {
            assert_eq!(
                participants(&renewed, id),
                ["p", "q", "x"],
                "{id} {order:?}"
            );
        }
        assert_eq!(participants(&renewed, "lower"), ["y", "z", "r"]);
    }
}

/// Given opening also feeds closing, when lower sends x to opening,
/// then each half takes x exactly once and only r goes down.
#[test]
fn opening_cannot_take_a_winner_twice_by_feeding_closing() {
    assert_one_external_feeder("opening", "closing");
}

/// Given closing also feeds opening, when lower sends x to opening,
/// then closing cannot block the return and both halves stay the same size.
#[test]
fn closing_cannot_block_the_return_by_feeding_opening() {
    assert_one_external_feeder("closing", "opening");
}

/// Given the winner has an internal offer and a real downward berth,
/// when the internal target ranks higher, then only the external place counts.
#[test]
fn a_place_in_the_other_half_cannot_claim_a_club_first() {
    let mut opening = three("opening", 0, ["p", "q", "r"]);
    opening.berths.push(position_berth("closing", 1, 1));
    opening.berths.push(position_berth("lower", 1, 1));
    let closing = three("closing", 1, ["r", "p", "q"]);
    let lower = three("lower", 2, ["x", "y", "z"]);
    let renewed = check(world(vec![opening, closing, lower]), 3);
    assert_eq!(participants(&renewed, "opening"), ["q", "r", "z"]);
    assert_eq!(participants(&renewed, "closing"), ["r", "q", "z"]);
    assert_eq!(participants(&renewed, "lower"), ["x", "y", "p"]);
}

/// Given a lower league and another half both name opening, when ladder levels are read,
/// then lower is the sole real feeder and keeps its own level.
#[test]
fn the_other_half_cannot_raise_the_lower_leagues_level() {
    use crate::world::ladder::{LadderTable, ladder_levels};
    let opening = three("opening", 0, ["p", "q", "r"]);
    let mut closing = three("closing", 1, ["r", "p", "q"]);
    let mut lower = three("lower", 2, ["x", "y", "z"]);
    for league in [&mut closing, &mut lower] {
        league.berths.push(position_berth("opening", 1, 1));
    }
    let levels = ladder_levels(&[&opening, &closing, &lower].map(LadderTable::from));
    assert_eq!(levels["lower"], 2);
}

/// Given independent regional winners, when both go up, then each group gets one club back.
#[test]
fn disjoint_feeders_receive_their_own_relegated_club() {
    expect_exchange(
        feeders(["a", "b", "c"], ["d", "e", "f"]),
        [["p", "a", "d"], ["b", "c", "q"], ["e", "f", "r"]],
        [&[2, 3], &[1], &[1]],
    );
}

/// Given one club wins both halves, when places are settled,
/// then only that club goes up and both halves take the same last club back.
#[test]
fn a_double_champion_does_not_pass_a_place_to_the_runner_up() {
    expect_exchange(
        feeders(["x", "a", "b"], ["x", "b", "a"]),
        [["p", "q", "x"], ["a", "b", "r"], ["b", "a", "r"]],
        [&[3], &[1], &[1]],
    );
}

/// Given different champions, when the year ends, then both clubs leave both halves.
#[test]
fn each_champion_is_marked_at_its_own_finish_in_each_half() {
    expect_exchange(
        feeders(["x", "a", "b"], ["a", "b", "x"]),
        [["p", "x", "a"], ["b", "q", "r"], ["b", "q", "r"]],
        [&[2, 3], &[1, 2], &[1, 3]],
    );
}

/// Given only the second half has a place, when its champion goes up,
/// then it leaves the first half too and the first champion stays.
#[test]
fn a_single_declared_place_changes_both_halves() {
    let mut divisions = feeders(["x", "a", "b"], ["a", "b", "x"]);
    divisions[1].berths.clear();
    expect_exchange(
        divisions,
        [["p", "q", "a"], ["x", "b", "r"], ["b", "x", "r"]],
        [&[3], &[2], &[1]],
    );
}

/// Given overlapping top-two ranges, when one club qualifies twice,
/// then the three distinct qualifiers take all three places in division order.
#[test]
fn every_distinct_place_getter_leaves_both_rosters() {
    let mut divisions = feeders(["x", "a", "b"], ["b", "x", "a"]);
    for source in &mut divisions[1..] {
        source.berths = vec![position_berth("central", 1, 2)];
    }
    expect_exchange(
        divisions,
        [["x", "a", "b"], ["p", "q", "r"], ["p", "q", "r"]],
        [&[1, 2, 3], &[1, 2, 3], &[1, 2, 3]],
    );
}

/// Given another feeder ranked between the halves, when the three winners go up,
/// then each return follows its winner and both halves record the same two replacements.
#[test]
fn a_split_division_keeps_its_returns_around_another_feeder() {
    let [central, north, mut south] = feeders(["x", "a", "b"], ["a", "b", "x"]);
    south.priority = 3;
    let mut east = three("east", 2, ["d", "e", "f"]);
    east.berths.push(position_berth("central", 1, 1));
    let mut leagues = vec![central, north, east, south];
    for _ in 0..2 {
        let renewed = check(world(leagues.clone()), 8);
        assert_eq!(participants(&renewed, "central"), ["x", "d", "a"]);
        assert_eq!(participants(&renewed, "north"), ["b", "p", "r"]);
        assert_eq!(participants(&renewed, "south"), ["b", "p", "r"]);
        assert_eq!(participants(&renewed, "east"), ["e", "f", "q"]);
        leagues.reverse();
    }
}

/// Given a regional feeder shares both domestic halves' field and only one half awards a place,
/// when their winners differ, then both winners leave all three tables.
#[test]
fn a_half_without_berths_shares_every_return_to_its_division() {
    let [central, mut regional, closing] = feeders(["x", "a", "b"], ["a", "b", "x"]);
    regional.scope = CompetitionScope::Regional;
    let opening = three("opening", 3, ["b", "x", "a"]);
    let renewed = check(world(vec![opening, regional, closing, central]), 8);
    assert_eq!(participants(&renewed, "central"), ["p", "x", "a"]);
    for id in ["opening", "north", "south"] {
        assert_eq!(participants(&renewed, id), ["b", "q", "r"]);
    }
}

fn two_targets(other: [&str; 3]) -> Vec<League> {
    let [central, north, mut south] = feeders(["x", "a", "b"], ["x", "c", "d"]);
    south.berths = vec![position_berth("other", 1, 1)];
    vec![central, north, three("other", 0, other), south]
}

/// Given partially overlapping groups feeding opposite halves of one division,
/// when the shared club wins both, then neither half takes it and all places stay unmarked.
#[test]
fn both_receiving_halves_refuse_the_same_overlapping_groups() {
    let mut leagues = two_targets(["r", "p", "q"]);
    for _ in 0..2 {
        let renewed = check(world(leagues.clone()), 0);
        for league in &leagues {
            assert_eq!(participants(&renewed, &league.id), league.participant_ids);
        }
        leagues.reverse();
    }
}

/// Given two independent destinations offering the same winner a place,
/// when the higher ranked one takes it, then the other registration stays untouched.
#[test]
fn unrelated_targets_only_take_a_winner_from_the_successful_feeder() {
    let mut leagues = two_targets(["s", "t", "u"]);
    for _ in 0..2 {
        let renewed = check(world(leagues.clone()), 2);
        assert_eq!(participants(&renewed, "central"), ["p", "q", "x"]);
        assert_eq!(participants(&renewed, "north"), ["a", "b", "r"]);
        assert_eq!(participants(&renewed, "other"), ["s", "t", "u"]);
        assert_eq!(participants(&renewed, "south"), ["x", "c", "d"]);
        leagues.reverse();
    }
}

/// Given disjoint groups naming different halves, when each supplies a winner,
/// then each named table supplies its own last finisher and both rosters stay aligned.
#[test]
fn disjoint_siblings_can_feed_different_halves() {
    let mut leagues = two_targets(["r", "p", "q"]);
    let mut south = three("south", 2, ["z", "c", "d"]);
    south.berths.push(position_berth("other", 1, 1));
    leagues[3] = south;
    let renewed = check(world(leagues), 6);
    for half in ["central", "other"] {
        assert_eq!(participants(&renewed, half), ["p", "x", "z"]);
    }
    assert_eq!(participants(&renewed, "north"), ["a", "b", "r"]);
    assert_eq!(participants(&renewed, "south"), ["c", "d", "q"]);
}

/// Given two groups in one country feeding halves abroad, when the ladder runs,
/// then it cannot exchange clubs between the groups before their declared places settle.
#[test]
fn feeders_to_two_foreign_halves_leave_the_automatic_ladder_together() {
    let mut leagues = two_targets(["r", "p", "q"]);
    leagues[0].country_id = Some("ARG".into());
    leagues[2].country_id = Some("ARG".into());
    leagues[3] = three("south", 2, ["z", "c", "d"]);
    leagues[3].berths.push(position_berth("other", 1, 1));
    let renewed = check(world(leagues), 6);
    assert_eq!(participants(&renewed, "north"), ["a", "b", "r"]);
    assert_eq!(participants(&renewed, "south"), ["c", "d", "q"]);
}

/// Given a berth naming one half of the receiving division, when its last club goes down,
/// then both tables replace that club even though it won the other half.
#[test]
fn a_receiving_division_keeps_both_halves_together() {
    let mut lower = three("lower", 2, ["a", "b", "c"]);
    lower.berths.push(position_berth("closing", 1, 1));
    let divisions = [
        three("opening", 0, ["r", "p", "q"]),
        three("closing", 1, ["p", "q", "r"]),
        lower,
    ];
    for order in ORDERS {
        let renewed = check(in_order(&divisions, order), 3);
        for half in ["opening", "closing"] {
            assert_eq!(participants(&renewed, half), ["p", "q", "a"]);
        }
        assert_eq!(participants(&renewed, "lower"), ["b", "c", "r"]);
    }
}

fn unchanged(divisions: [League; 3]) {
    for order in ORDERS {
        let renewed = check(in_order(&divisions, order), 0);
        for division in &divisions {
            assert_eq!(
                participants(&renewed, &division.id),
                division.participant_ids,
                "{order:?}"
            );
        }
    }
}

fn finish_next_season(game: &mut Game, finishes: [(&str, [&str; 3]); 4]) {
    for (id, clubs) in finishes {
        let league = game
            .competitions
            .iter_mut()
            .find(|league| league.id == id)
            .unwrap();
        assert_eq!(league.season, 2027);
        assert_eq!(league.standings.len(), clubs.len());
        for fixture in &mut league.fixtures {
            fixture.status = domain::league::FixtureStatus::Completed;
        }
        for (club, points) in clubs.into_iter().zip([9, 6, 3]) {
            let row = league
                .standings
                .iter_mut()
                .find(|row| row.team_id == club)
                .unwrap();
            row.played = 4;
            row.points = points;
        }
    }
    game.competitions.reverse();
}

fn assert_fields(game: &Game, season: u32, fields: [(&str, [&str; 3]); 4]) {
    for (id, clubs) in fields {
        let league = game.competition_by_id(id).unwrap();
        assert_eq!(league.season, season, "{id}");
        assert_eq!(league.participant_ids, clubs, "{id} in {season}");
        assert_eq!(league.standings.len(), clubs.len(), "{id} in {season}");
    }
}

/// Given each lower half sends its champion to its own upper half,
/// when the upper halves share a last club in year two, then each returns
/// a distinct club and all four tables keep their three registrations.
#[test]
fn two_split_divisions_exchange_both_champions_for_two_seasons() {
    let mut spring = three("spring", 2, ["x", "y", "z"]);
    let mut autumn = three("autumn", 3, ["y", "z", "x"]);
    spring.berths.push(position_berth("opening", 1, 1));
    autumn.berths.push(position_berth("closing", 1, 1));
    let mut game = check(
        world(vec![
            autumn,
            three("closing", 1, ["r", "p", "q"]),
            spring,
            three("opening", 0, ["p", "q", "r"]),
        ]),
        8,
    );
    assert_fields(
        &game,
        2027,
        [
            ("opening", ["p", "x", "y"]),
            ("closing", ["p", "x", "y"]),
            ("spring", ["z", "r", "q"]),
            ("autumn", ["z", "r", "q"]),
        ],
    );
    finish_next_season(
        &mut game,
        [
            ("opening", ["y", "p", "x"]),
            ("closing", ["p", "y", "x"]),
            ("spring", ["q", "z", "r"]),
            ("autumn", ["r", "z", "q"]),
        ],
    );
    let game = check_in_year(game, 8, 2028);
    assert_fields(
        &game,
        2028,
        [
            ("opening", ["p", "q", "r"]),
            ("closing", ["p", "q", "r"]),
            ("spring", ["z", "x", "y"]),
            ("autumn", ["z", "x", "y"]),
        ],
    );
}

/// Given a split middle division sends two champions up and one club down,
/// when a second season follows with new winners, then both middle tables
/// keep the same clubs and neither sends a promoted club down as well.
#[test]
fn a_split_middle_division_settles_both_boundaries_for_two_seasons() {
    let mut opening = three("opening", 1, ["x", "y", "z"]);
    let mut closing = three("closing", 2, ["y", "z", "x"]);
    for half in [&mut opening, &mut closing] {
        half.berths.push(position_berth("top", 1, 1));
    }
    let mut lower = three("lower", 3, ["a", "b", "c"]);
    lower.berths.push(position_berth("closing", 1, 1));
    let mut game = check(
        world(vec![
            lower,
            closing,
            opening,
            three("top", 0, ["p", "q", "r"]),
        ]),
        9,
    );
    assert_fields(
        &game,
        2027,
        [
            ("top", ["p", "x", "y"]),
            ("lower", ["b", "c", "z"]),
            ("opening", ["q", "r", "a"]),
            ("closing", ["q", "r", "a"]),
        ],
    );
    finish_next_season(
        &mut game,
        [
            ("top", ["x", "y", "p"]),
            ("lower", ["z", "b", "c"]),
            ("opening", ["a", "q", "r"]),
            ("closing", ["r", "q", "a"]),
        ],
    );
    let game = check_in_year(game, 9, 2028);
    assert_fields(
        &game,
        2028,
        [
            ("top", ["x", "a", "r"]),
            ("lower", ["b", "c", "q"]),
            ("opening", ["y", "p", "z"]),
            ("closing", ["y", "p", "z"]),
        ],
    );
}

// The ladder also warns about overlap. Capture only the domestic pass on this test thread.
fn domestic_warnings(action: impl FnOnce()) -> Vec<String> {
    thread_local! {
        static MESSAGES: std::cell::RefCell<Option<Vec<String>>> = const { std::cell::RefCell::new(None) };
    }
    struct Capture;
    impl log::Log for Capture {
        fn enabled(&self, metadata: &log::Metadata<'_>) -> bool {
            metadata.level() == log::Level::Warn && metadata.target().ends_with("berths::domestic")
        }
        fn log(&self, record: &log::Record<'_>) {
            if self.enabled(record.metadata()) {
                MESSAGES.with_borrow_mut(|messages| {
                    if let Some(lines) = messages {
                        lines.push(record.args().to_string());
                    }
                });
            }
        }
        fn flush(&self) {}
    }
    static INSTALL: std::sync::Once = std::sync::Once::new();
    INSTALL.call_once(|| {
        log::set_logger(&Capture).unwrap();
        log::set_max_level(log::LevelFilter::Warn);
    });
    MESSAGES.set(Some(Vec::new()));
    action();
    MESSAGES.take().unwrap()
}

fn move_all_clubs(leagues: &mut [League]) {
    let closing = leagues.iter().map(|league| league.id.clone()).collect();
    super::super::move_clubs(leagues, &closing);
}

/// The clubs of each league after those named in `closing` have closed.
fn rosters_after(leagues: &[League], closing: &[&str]) -> Vec<Vec<String>> {
    let mut leagues = leagues.to_vec();
    let closing = closing.iter().map(|id| id.to_string()).collect();
    super::super::move_clubs(&mut leagues, &closing);
    leagues
        .into_iter()
        .map(|league| league.participant_ids)
        .collect()
}

fn feeder(id: &str, priority: u32, country: &str, clubs: [&str; 2], target: &str) -> League {
    let mut league = division(id, priority, country, &[(clubs[0], 9), (clubs[1], 0)]);
    league.berths.push(position_berth(target, 1, 1));
    league
}

/// Given an English league whose winner goes up into a Brazilian one, and another Brazilian
///       division still playing
/// When the English league closes alone, and when all three do
/// Then no club changes league the first time, and the two change places the second.
#[test]
fn an_exchange_with_a_country_still_playing_moves_neither_club() {
    let leagues = [
        feeder("north", 1, "ENG", ["a", "b"], "central"),
        division("central", 0, "BR", &[("c", 9), ("d", 0)]),
        division("lower", 2, "BR", &[("e", 9), ("f", 0)]),
    ];

    assert_eq!(
        rosters_after(&leagues, &["north"]),
        [["a", "b"], ["c", "d"], ["e", "f"]]
    );
    assert_eq!(
        rosters_after(&leagues, &["north", "central", "lower"]),
        [["b", "d"], ["c", "a"], ["e", "f"]]
    );
}

/// Given an English league that feeds a French one, which feeds a Brazilian one, and another
///       Brazilian division still playing
/// When England and France close
/// Then no club of the three countries changes league.
#[test]
fn an_exchange_waits_for_a_country_two_links_away() {
    let leagues = [
        feeder("north", 2, "ENG", ["a", "b"], "middle"),
        feeder("middle", 1, "FRA", ["c", "d"], "central"),
        division("central", 0, "BR", &[("e", 9), ("f", 0)]),
        division("lower", 3, "BR", &[("g", 9), ("h", 0)]),
    ];

    assert_eq!(
        rosters_after(&leagues, &["north", "middle"]),
        [["a", "b"], ["c", "d"], ["e", "f"], ["g", "h"]]
    );
    let all = ["north", "middle", "central", "lower"];
    assert_ne!(rosters_after(&leagues, &all)[0], ["a", "b"]);
}

/// Given halves that drifted apart in an old save, when two seasons finish,
/// then each refusal names the leagues and neither roster is repaired.
#[test]
fn drifted_halves_warn_at_every_rollover() {
    let mut leagues = feeders(["a", "b", "q"], ["x", "b", "r"]);
    leagues[0] = three("central", 0, ["p", "s", "t"]);
    for (league, name) in
        leagues
            .iter_mut()
            .zip(["National League", "Opening League", "Closing League"])
    {
        league.name = name.into();
    }
    for _ in 0..2 {
        let warnings = domestic_warnings(|| move_all_clubs(&mut leagues));
        assert_eq!(warnings.len(), 1);
        for league in &leagues {
            assert!(warnings[0].contains(&league.name));
        }
        assert_eq!(leagues[0].participant_ids, ["p", "s", "t"]);
        assert_eq!(leagues[1].participant_ids, ["a", "b", "q"]);
        assert_eq!(leagues[2].participant_ids, ["x", "b", "r"]);
        for league in &mut leagues {
            league.season += 1;
        }
    }
}

/// Given conflicting feeders, when only the live tables are read,
/// then no end-of-season warning is logged.
#[test]
fn a_preview_does_not_log_a_refusal() {
    let game = world(feeders(["x", "a", "b"], ["x", "c", "d"]).to_vec());
    assert!(
        domestic_warnings(|| {
            read_zones(&game);
        })
        .is_empty()
    );
}

/// Given a bottom club is already in a feeder, when its return is refused,
/// then the warning identifies the blocked exchange and its cause.
#[test]
fn a_blocked_return_names_the_leagues() {
    let mut leagues = feeders(["a", "b", "c"], ["d", "r", "f"]);
    let warnings = domestic_warnings(|| move_all_clubs(&mut leagues));
    assert_eq!(warnings.len(), 1);
    for detail in ["central", "north", "south", "return"] {
        assert!(warnings[0].contains(detail));
    }
}

/// Given conflicting registrations in an old career, when the shared club wins twice,
/// then neither sibling releases it and there are no movement marks.
#[test]
fn a_double_winner_cannot_shrink_a_partially_overlapping_feeder() {
    unchanged(feeders(["x", "a", "b"], ["x", "c", "d"]));
}

/// Given a shared club wins only one group, when the season ends,
/// then it cannot also end up in the target.
#[test]
fn a_single_win_cannot_promote_a_partially_shared_club() {
    unchanged(feeders(["x", "a", "b"], ["c", "x", "d"]));
}

/// Given the shared club misses both places, when the groups finish,
/// then the invalid exchange is still withheld.
#[test]
fn a_non_qualifying_club_still_makes_the_groups_overlap() {
    unchanged(feeders(["a", "x", "b"], ["c", "x", "d"]));
}

/// Given the bottom club is already in its receiving group, when both winners qualify,
/// then neither swap starts and the club has only one row in that group.
#[test]
fn a_return_trip_cannot_register_a_club_twice() {
    unchanged(feeders(["a", "b", "c"], ["d", "r", "f"]));
}

/// Given the same registrations but the shared club finishes first in the target,
/// when the two other clubs return, then the exchange can settle safely.
#[test]
fn a_shared_club_outside_the_returns_does_not_block_the_exchange() {
    let mut leagues = feeders(["a", "b", "c"], ["d", "r", "f"]);
    leagues[0] = three("central", 0, ["r", "p", "q"]);
    expect_exchange(
        leagues,
        [["r", "a", "d"], ["b", "c", "p"], ["r", "f", "q"]],
        [&[2, 3], &[1], &[1]],
    );
}

/// Given the last club also plays in the other group, when it would move to its sibling,
/// then no exchange creates a partial overlap for next season.
#[test]
fn a_return_trip_cannot_put_a_club_in_both_groups() {
    unchanged(feeders(["a", "r", "b"], ["d", "e", "f"]));
}

/// Given a legacy roster contains two copies of the winner, when both copies would leave,
/// then the exchange waits instead of filling two vacancies with one club.
#[test]
fn a_doubled_registration_cannot_shrink_the_feeder() {
    let mut divisions = feeders(["a", "b", "c"], ["d", "e", "f"]);
    divisions[1].participant_ids.push("a".into());
    unchanged(divisions);
}

/// Given a cup played as a table with all the same clubs, when their league promotes,
/// then only the league registers the returning club.
#[test]
fn a_cup_with_the_same_field_is_not_a_second_half() {
    let mut divisions = feeders(["a", "b", "c"], ["a", "b", "c"]);
    divisions[2].kind = CompetitionType::Cup;
    divisions[2].berths.clear();
    expect_exchange(
        divisions,
        [["p", "q", "a"], ["b", "c", "r"], ["a", "b", "c"]],
        [&[3], &[1], &[]],
    );
}

/// Given the phase without berths is still playing, when the other finishes,
/// then the rollover cannot split their rosters.
#[test]
fn a_passive_half_must_also_finish_before_the_exchange() {
    let mut divisions = feeders(["x", "a", "b"], ["b", "a", "x"]);
    divisions[2].berths.clear();
    for row in &mut divisions[2].standings {
        row.played = 0;
    }
    let mut game = world(divisions.to_vec());
    renew(&mut game);
    for division in &divisions {
        assert_eq!(participants(&game, &division.id), division.participant_ids);
    }
}

fn generated_halves() -> Game {
    let mut game = empty_game();
    game.seed = 1736;
    game.teams = ["AR", "CO", "ENG"]
        .into_iter()
        .flat_map(|country| {
            (1..=4).map(move |i| filler_club(&format!("{country}-{i}"), country, 900 - i))
        })
        .collect();
    game.competitions = crate::world::foundations::build_foundation_competitions(&game, 4);
    for league in &mut game.competitions {
        if crate::world::ladder::is_ladder_table(league) {
            league.fixtures.clear();
            for (row, points) in league.standings.iter_mut().zip([9, 6, 3, 0]) {
                row.played = 3;
                row.points = points;
            }
        }
    }
    game
}

/// Given the generated Argentine and Colombian seasons, when both halves renew,
/// then all four keep their clubs and only the closing tables offer continental places.
#[test]
fn generated_halves_renew_without_domestic_movement() {
    let renewed = check(generated_halves(), 0);
    for country in ["AR", "CO"] {
        let clubs = [1, 2, 3, 4].map(|i| format!("{country}-{i}"));
        for phase in ["apertura", "clausura"] {
            let id = format!("{}-d1-{phase}", country.to_lowercase());
            let league = renewed.competition_by_id(&id).unwrap();
            assert_eq!(league.participant_ids, clubs);
            assert!(league.standings.iter().all(|row| row.played == 0));
            assert_eq!(league.berths.len(), usize::from(phase == "clausura"));
            for berth in &league.berths {
                assert_eq!(berth.target, "continental-champions-cup");
            }
        }
    }
}

fn split_league_with_moves() -> Game {
    let mut lower = three("lower", 2, ["a", "b", "c"]);
    lower.berths.push(position_berth("closing", 1, 1));
    world(vec![
        three("closing", 1, ["p", "q", "r"]),
        lower,
        three("opening", 0, ["r", "p", "q"]),
    ])
}

fn division_notices(game: &mut Game, club: &str, before: &str, after: &str) -> Vec<String> {
    use crate::end_of_season::{rollover_division, user_division};
    use domain::league::{Fixture, FixtureStatus};
    game.manager.hire(club.into());
    for league in &mut game.competitions {
        if !crate::world::ladder::is_ladder_table(league)
            || !league.participant_ids.iter().any(|id| id == club)
        {
            continue;
        }
        let closing = league.id == "closing" || league.id == "ar-d1-clausura";
        league.fixtures.push(Fixture {
            competition_id: league.id.clone(),
            home_team_id: club.to_owned(),
            away_team_id: league
                .participant_ids
                .iter()
                .find(|id| id.as_str() != club)
                .unwrap()
                .clone(),
            date: if closing { "2026-12-01" } else { "2026-06-01" }.into(),
            status: FixtureStatus::Completed,
            ..Default::default()
        });
    }
    assert_eq!(rollover_division(game).unwrap().id, before);
    game.clock.current_date = Day::from_ymd(2026, 12, 2).unwrap().noon().into();
    let closing = crate::end_of_season::closing_at_rollover(game);
    crate::end_of_season::renew_and_notify(
        game,
        &closing,
        Day::from_ymd(2027, 1, 1).unwrap().noon(),
        "2026-12-01",
    );
    assert_eq!(user_division(game).unwrap().id, after);
    game.messages
        .iter()
        .filter(|message| {
            message.id.starts_with("promotion_") || message.id.starts_with("relegation_")
        })
        .map(|message| message.subject_key.clone().unwrap())
        .collect()
}

/// Given a mid-table Argentine club, when the Clausura gives way to the next Apertura,
/// then the board sends no division-change notice.
#[test]
fn staying_in_the_argentine_top_flight_is_not_news() {
    let mut game = generated_halves();
    for id in ["ar-d1-apertura", "ar-d1-clausura"] {
        assert_eq!(
            game.competition_by_id(id).unwrap().sorted_standings()[1].team_id,
            "AR-2"
        );
    }
    assert!(division_notices(&mut game, "AR-2", "ar-d1-clausura", "ar-d1-apertura").is_empty());
}

/// Given a split top flight replacing r with a, when q stays in both halves,
/// then the changed field does not cause a promotion notice.
#[test]
fn staying_up_while_neighbours_change_is_not_news() {
    let mut game = split_league_with_moves();
    assert!(division_notices(&mut game, "q", "closing", "opening").is_empty());
    assert_eq!(participants(&game, "opening"), ["p", "q", "a"]);
}

/// Given the lower champion earns a place in a split division, when both halves renew,
/// then the board announces promotion exactly once.
#[test]
fn promotion_into_two_halves_gets_one_notice() {
    let mut game = split_league_with_moves();
    assert_eq!(
        division_notices(&mut game, "a", "lower", "opening"),
        ["be.msg.promotion.subject"]
    );
}

/// Given the opening winner finishes last in the closing table, when both halves release it,
/// then the board announces relegation exactly once.
#[test]
fn relegation_out_of_two_halves_gets_one_notice() {
    let mut game = split_league_with_moves();
    assert_eq!(
        division_notices(&mut game, "r", "closing", "lower"),
        ["be.msg.relegation.subject"]
    );
}
