//! Read both payloads before the real rollover, then follow every club into its new edition.
#[path = "shared_feeder_tests.rs"]
mod shared_feeders;

use super::test_support::*;
use crate::end_of_season::regenerate_competitions_for_new_season;
use crate::game::Game;
use crate::slices::competitions::{CompetitionsQuery, query_competitions};
use domain::date::Day;
use domain::league::{BerthRule, CompetitionFormat, CompetitionScope, CompetitionType, League};
use serde_json::{Value, json};

fn table(id: &str, priority: u32, size: u32) -> League {
    let clubs: Vec<String> = (1..=size).map(|place| format!("{id}-{place}")).collect();
    let rows: Vec<_> = clubs
        .iter()
        .zip((1..=size).rev())
        .map(|(club, points)| (club.as_str(), points))
        .collect();
    let mut league = division(id, priority, "BR", &rows);
    // The stored rows are not in finishing order.
    league.standings.reverse();
    league
}

fn world(competitions: Vec<League>) -> Game {
    let mut game = empty_game();
    game.competitions = competitions;
    game
}

fn read_zones(game: &Game) -> Vec<Value> {
    let payload = serde_json::to_value(game).unwrap();
    let slice = serde_json::to_value(query_competitions(
        game,
        &Default::default(),
        &CompetitionsQuery {},
    ))
    .unwrap();
    assert_eq!(payload["competitions"], slice["competitions"]);
    let rows = payload["competitions"].as_array().unwrap();
    assert_eq!(rows.len(), game.competitions.len());
    rows.iter().map(|row| row["zones"].clone()).collect()
}

fn renew(game: &mut Game) {
    renew_in_year(game, 2027);
}

fn renew_in_year(game: &mut Game, year: i32) {
    game.clock.current_date = Day::from_ymd(year, 5, 20).unwrap().noon();
    let anchor = Day::from_ymd(year, 8, 1).unwrap().noon();
    regenerate_competitions_for_new_season(game, year as u32, anchor);
}

fn check(game: Game, expected_departures: usize) -> Game {
    check_in_year(game, expected_departures, 2027)
}

// Compare registrations, not the position formula. In the tied fixture the
// declared destination distinguishes promotion from the return journey.
fn check_in_year(mut game: Game, expected_departures: usize, year: i32) -> Game {
    let zones = read_zones(&game);
    let before = game.competitions.clone();
    renew_in_year(&mut game, year);

    let mut departures = 0;
    for (league, shown) in before.iter().zip(zones) {
        let next = game
            .competitions
            .iter()
            .find(|other| other.id == league.id)
            .unwrap();
        let mut promotion = Vec::new();
        let mut relegation = Vec::new();
        for (index, row) in league.sorted_standings().iter().enumerate() {
            let club = &row.team_id;
            if !league.participant_ids.contains(club) || next.participant_ids.contains(club) {
                continue;
            }
            let destination = game
                .competitions
                .iter()
                .find(|other| {
                    other.scope == CompetitionScope::Domestic
                        && other.participant_ids.contains(club)
                        && before
                            .iter()
                            .any(|old| old.id == other.id && !old.participant_ids.contains(club))
                })
                .expect("a departing club must arrive somewhere");
            let forward_berth = league
                .berths
                .iter()
                .any(|berth| berth.target == destination.id);
            if destination.priority < league.priority
                || (destination.priority == league.priority && forward_berth)
            {
                promotion.push(index + 1);
            } else {
                relegation.push(index + 1);
            }
            departures += 1;
        }
        assert_eq!(
            shown,
            json!({"promotion": promotion, "relegation": relegation}),
            "{}",
            league.id
        );
    }
    assert_eq!(
        departures, expected_departures,
        "check the fixture actually exchanged clubs"
    );
    game
}

/// Given three ordinary tiers, when both boundaries swap, then the middle shows both directions.
#[test]
fn the_middle_division_shows_both_swaps() {
    check(
        world(vec![
            table("a", 0, 10),
            table("b", 1, 10),
            table("c", 2, 10),
        ]),
        8,
    );
}

/// Given unequal divisions, when they swap, then the smaller one limits both bands.
#[test]
fn unequal_divisions_exchange_the_same_number() {
    check(world(vec![table("a", 0, 20), table("b", 1, 6)]), 2);
}

/// Given two tiny divisions, when they swap, then one club leaves each.
#[test]
fn tiny_divisions_still_swap() {
    check(world(vec![table("a", 0, 2), table("b", 1, 2)]), 2);
}

/// Given a gap in the priorities, when the ladder swaps, then it still joins its neighbours.
#[test]
fn a_numeric_gap_keeps_neighbours() {
    check(world(vec![table("a", 0, 20), table("b", 2, 20)]), 8);
}

/// Given a standalone league, when it renews, then it has no movement.
#[test]
fn a_lone_league_keeps_every_club() {
    check(world(vec![table("a", 0, 4)]), 0);
}

/// Given another country's league, when both renew, then neither feeds the other.
#[test]
fn another_country_is_not_a_neighbour() {
    let mut foreign = table("foreign", 1, 4);
    foreign.country_id = Some("ENG".into());
    check(world(vec![table("a", 0, 4), foreign]), 0);
}

/// Given a knockout league, when the country renews, then no table swaps with the bracket.
#[test]
fn a_knockout_is_not_a_tier() {
    let mut other = table("b", 1, 4);
    other.rules.format = CompetitionFormat::Knockout;
    check(world(vec![table("a", 0, 4), other]), 0);
}

/// Given a regional table, when the country renews, then it stays off the ladder.
#[test]
fn a_regional_table_is_not_a_tier() {
    let mut other = table("b", 1, 4);
    other.scope = CompetitionScope::Regional;
    check(world(vec![table("a", 0, 4), other]), 0);
}

/// Given a domestic cup played as a table, when it renews, then it exchanges nobody.
#[test]
fn a_cup_table_is_not_a_tier() {
    let mut other = table("b", 1, 4);
    other.kind = CompetitionType::Cup;
    check(world(vec![table("a", 0, 4), other]), 0);
}

/// Given equal priorities above a lower tier, when the season ends, then the entire run waits.
#[test]
fn ordinary_peers_stop_the_run() {
    check(
        world(vec![table("a", 0, 4), table("b", 0, 4), table("c", 1, 4)]),
        0,
    );
}

/// Given two halves over the same clubs, when they renew, then neither shows movement.
#[test]
fn split_seasons_keep_their_clubs() {
    let first = table("opening", 0, 4);
    let mut second = first.clone();
    second.id = "closing".into();
    second.priority = 1;
    check(world(vec![first, second]), 0);
}

/// Given a partial overlap, when the season ends, then even an uninvolved tier stays put.
#[test]
fn an_overlap_below_stops_the_country() {
    let mut third = table("c", 2, 4);
    third.participant_ids[0] = "b-2".into();
    third.standings[3].team_id = "b-2".into();
    check(world(vec![table("a", 0, 4), table("b", 1, 4), third]), 0);
}

/// Given separated berths and a lower neighbour, when both routes run, then the holes stay clear.
#[test]
fn a_sole_feeder_sends_exact_places_and_still_swaps_below() {
    let mut feeder = table("middle", 1, 8);
    feeder.berths = vec![position_berth("top", 2, 3), position_berth("top", 5, 5)];
    let renewed = check(
        world(vec![table("top", 0, 8), feeder, table("bottom", 2, 8)]),
        8,
    );
    assert_eq!(
        &renewed.competitions[0].participant_ids[5..],
        ["middle-2", "middle-3", "middle-5"]
    );
}

/// Given a berth for last place, when the ladder already moved it, then only relegation shows.
#[test]
fn a_ladder_departure_cannot_take_a_berth() {
    let mut feeder = table("middle", 1, 4);
    feeder.berths = vec![position_berth("top", 4, 4)];
    check(
        world(vec![table("top", 0, 4), feeder, table("bottom", 2, 4)]),
        2,
    );
}

/// Given two sibling feeders, when they renew, then both send clubs and neither swaps below.
#[test]
fn siblings_only_exchange_through_berths() {
    let mut game = two_region_central_pyramid();
    game.competitions[2].priority = 2;
    game.competitions.push(table("below", 3, 4));
    check(game, 8);
}

/// Given too many berth winners, when places run out, then only accepted winners are marked.
#[test]
fn oversubscribed_berths_stop_at_the_available_places() {
    check(four_region_oversubscribed_pyramid(), 8);
}

/// Given a tier tied with a target, when a feeder promotes, then the peer and top stay put.
#[test]
fn a_peer_of_a_berth_target_has_no_automatic_movement() {
    let mut feeder = table("feeder", 2, 4);
    feeder.berths = vec![position_berth("target", 1, 1)];
    let renewed = check(
        world(vec![
            table("top", 0, 4),
            table("target", 1, 4),
            table("peer", 1, 4),
            feeder,
        ]),
        2,
    );
    assert!(
        renewed.competitions[1]
            .participant_ids
            .iter()
            .any(|club| club == "feeder-1")
    );
    assert_eq!(
        renewed.competitions[2].participant_ids,
        table("peer", 1, 4).participant_ids
    );
}

/// Given a missing primary and a domestic fallback, when the ladder runs, then only its swap shows.
#[test]
fn a_fallback_does_not_make_a_domestic_berth() {
    let mut lower = table("lower", 1, 4);
    let mut berth = position_berth("absent", 2, 3);
    berth.fallback_to = Some("top".into());
    lower.berths.push(berth);
    check(world(vec![table("top", 0, 4), lower]), 2);
}

/// Given a cup-winner berth, when the ladder runs, then its target still swaps normally.
#[test]
fn a_cup_winner_adds_no_league_place() {
    let mut cup = crate::competition_test_support::cup(4);
    assert!(crate::world_cup::world_cup_champion(&cup).is_some());
    let mut berth = position_berth("top", 1, 1);
    berth.rule = BerthRule::CupWinner;
    cup.berths.push(berth);
    check(
        world(vec![table("top", 0, 4), table("lower", 1, 4), cup]),
        2,
    );
}

/// Given play-off places beside automatic promotion, when the season ends, then only the latter moves.
#[test]
fn a_playoff_range_is_not_automatic_promotion() {
    let mut lower = table("lower", 1, 6);
    let mut berth = position_berth("top", 2, 5);
    berth.rule = BerthRule::PlayoffWinner { from: 2, to: 5 };
    lower.berths.push(berth);
    check(world(vec![table("top", 0, 6), lower]), 2);
}

/// Given shared continental qualification, when the ladder runs, then the leagues remain neighbours.
#[test]
fn continental_qualification_adds_no_domestic_places() {
    let mut top = table("top", 0, 4);
    let mut lower = table("lower", 1, 4);
    for league in [&mut top, &mut lower] {
        league.berths.push(position_berth("cup", 1, 2));
    }
    let mut cup = table("cup", 2, 4);
    cup.scope = CompetitionScope::Continental;
    cup.kind = CompetitionType::ContinentalClub;
    cup.rules.format = CompetitionFormat::Knockout;
    cup.participant_ids.clear();
    check(world(vec![top, lower, cup]), 2);
}

/// Given unplayed tables, when the screens read them, then they preview the same eventual exchanges.
#[test]
fn live_tables_show_places_before_the_last_match() {
    let mut game = two_region_central_pyramid();
    game.competitions.push(table("below", 2, 4));
    game.competitions.push(table("last", 3, 4));
    let finished = read_zones(&game);
    for league in &mut game.competitions {
        for row in &mut league.standings {
            row.played = 0;
        }
    }
    assert_eq!(read_zones(&game), finished);
    assert_eq!(finished[1]["promotion"], json!([1, 2]));
    assert_eq!(finished[3]["relegation"], json!([4]));
    for league in &mut game.competitions {
        for row in &mut league.standings {
            row.played = 1;
        }
    }
    check(game, 10);
}

/// Given a reader's projection, when it is read back, then no supplied zones enter the stored league.
#[test]
fn zones_are_recomputed_and_never_stored_on_a_league() {
    let game = two_region_central_pyramid();
    let stored = crate::wire::truthful_value(&game).unwrap();
    assert!(stored["competitions"][1].get("zones").is_none());
    let mut payload = serde_json::to_value(&game).unwrap();
    payload["competitions"][1]["zones"] = json!({"promotion":[4],"relegation":[]});
    let restored: Game = serde_json::from_value(payload).unwrap();
    assert!(
        serde_json::to_value(&restored.competitions[1])
            .unwrap()
            .get("zones")
            .is_none()
    );
    assert_eq!(read_zones(&restored)[1]["promotion"], json!([1, 2]));
}

/// Given a berth-fed league, when the board sets its survival line, then it counts actual dropouts.
#[test]
fn the_board_counts_the_same_relegated_clubs() {
    let game = two_region_central_pyramid();
    let down = crate::board_expectations::RelegationPlaces::new(&game.competitions)
        .of(&game.competitions[0]);
    let original = game.competitions[0].participant_ids.clone();
    let renewed = check(game, 8);
    let remaining = &renewed.competitions[0].participant_ids;
    assert_eq!(
        down as usize,
        original
            .iter()
            .filter(|club| !remaining.contains(club))
            .count()
    );
}

fn downward_berth() -> Game {
    let mut top = table("eng-1", 0, 20);
    top.berths.push(position_berth("eng-2", 17, 20));
    world(vec![top, table("eng-2", 1, 20)])
}

/// Given a berth into the lower tier, when four clubs exchange, then the top flight marks them down.
#[test]
fn a_berth_into_a_lower_division_relegates_its_winners() {
    let game = downward_berth();
    let zones = read_zones(&game);
    assert_eq!(zones[0]["relegation"], json!([17, 18, 19, 20]));
    assert_eq!(zones[1]["promotion"], json!([17, 18, 19, 20]));
    check(game, 8);
}

/// Given a downward berth, when the board counts relegations, then only the top tier loses four.
#[test]
fn the_board_counts_downward_berths_as_relegations() {
    let game = downward_berth();
    let down = crate::board_expectations::RelegationPlaces::new(&game.competitions);
    assert_eq!(down.of(&game.competitions[0]), 4);
    assert_eq!(down.of(&game.competitions[1]), 0);
}

/// Given a last place that goes up, when the club above it goes down, then the board asks for neither.
#[test]
fn the_board_never_asks_for_a_relegated_place_above_a_promoted_one() {
    let mut middle = table("middle", 1, 10);
    middle.berths.push(position_berth("top", 10, 10));
    let mut lower = table("lower", 2, 10);
    lower.berths.push(position_berth("middle", 1, 1));
    let game = world(vec![table("top", 0, 10), middle, lower]);
    let zones = read_zones(&game);
    assert_eq!(zones[1], json!({"promotion": [10], "relegation": [9]}));
    let down = crate::board_expectations::RelegationPlaces::new(&game.competitions);
    assert_eq!(down.of(&game.competitions[1]), 2);
}

/// Given a managed club in 17th, when its berth sends it down, then the board announces relegation.
#[test]
fn the_board_announces_relegation_after_a_downward_berth() {
    let mut game = downward_berth();
    game.manager.hire("eng-1-17".to_string());
    renew(&mut game);
    assert_eq!(
        crate::end_of_season::user_division(&game).unwrap().id,
        "eng-2"
    );
    crate::end_of_season::notify_user_division_change(
        &mut game,
        Some(("eng-1".into(), 0)),
        "2027-07-01",
    );
    let notices: Vec<_> = game
        .messages
        .iter()
        .filter(|message| {
            message.id.starts_with("promotion_") || message.id.starts_with("relegation_")
        })
        .map(|message| (message.subject_key.as_deref(), message.body_key.as_deref()))
        .collect();
    assert_eq!(
        notices,
        [(
            Some("be.msg.relegation.subject"),
            Some("be.msg.relegation.body")
        )]
    );
}

/// Given feeders above and below, when both send a club, then each return trip follows its destination.
#[test]
fn displaced_clubs_can_move_both_ways_from_one_table() {
    let mut upper = table("upper", 0, 4);
    let mut lower = table("lower", 2, 4);
    upper.berths.push(position_berth("middle", 4, 4));
    lower.berths.push(position_berth("middle", 1, 1));
    let game = world(vec![lower, table("middle", 1, 4), upper]);
    let zones = read_zones(&game);
    assert_eq!(zones[1], json!({"promotion": [3], "relegation": [4]}));
    check(game, 4);
}

/// Given a berth between peers, when clubs exchange, then the winner goes up and the dropout down.
#[test]
fn a_direct_berth_between_equal_ranks_has_a_direction() {
    let mut feeder = table("feeder", 1, 4);
    feeder.berths.push(position_berth("target", 2, 2));
    check(world(vec![table("target", 1, 4), feeder]), 2);
}

/// Given a place offered to two targets, when the season ends, then only the better target drops a club.
#[test]
fn a_club_taking_the_higher_berth_displaces_only_one_club() {
    let mut feeder = table("feeder", 2, 4);
    feeder.berths = vec![position_berth("second", 2, 2), position_berth("top", 2, 2)];
    let renewed = check(
        world(vec![table("second", 1, 4), table("top", 0, 4), feeder]),
        2,
    );
    assert_eq!(
        renewed.competitions[1]
            .participant_ids
            .last()
            .map(String::as_str),
        Some("feeder-2")
    );
}

/// Given a stale first row, when the ladder promotes the registered winner, then the second row is marked.
#[test]
fn unregistered_finishers_leave_gaps_in_the_marks() {
    let mut lower = table("lower", 1, 5);
    lower.participant_ids.remove(0);
    check(world(vec![table("top", 0, 4), lower]), 2);
}

/// Given a middle table with one finisher, when that club goes up, then nobody can go down from it.
#[test]
fn a_short_table_cannot_send_the_same_club_both_ways() {
    let mut middle = table("middle", 1, 10);
    middle.standings.truncate(1);
    check(
        world(vec![table("top", 0, 10), middle, table("lower", 2, 10)]),
        2,
    );
}

/// Given a repeated last row, when two winners arrive, then two distinct clubs return to the feeder.
#[test]
fn a_repeated_last_place_keeps_every_club_in_the_exchange() {
    let mut target = table("top", 0, 4);
    // The fixture stores rows in reverse finishing order.
    target.standings.push(target.standings[0].clone());
    let mut feeder = table("lower", 1, 4);
    feeder.berths.push(position_berth("top", 1, 2));
    let mut game = world(vec![target, feeder]);
    let zones = read_zones(&game);
    renew(&mut game);

    assert_eq!(
        game.competitions[0].participant_ids,
        ["top-1", "top-2", "lower-1", "lower-2"]
    );
    assert_eq!(
        game.competitions[1].participant_ids,
        ["lower-3", "lower-4", "top-3", "top-4"]
    );
    assert_eq!(zones[0]["relegation"], json!([3, 4]));
    assert_eq!(zones[1]["promotion"], json!([1, 2]));
}

const ORDERS: [[usize; 3]; 6] = [
    [0, 1, 2],
    [0, 2, 1],
    [1, 0, 2],
    [1, 2, 0],
    [2, 0, 1],
    [2, 1, 0],
];

fn in_order(divisions: &[League; 3], order: [usize; 3]) -> Game {
    world(order.map(|index| divisions[index].clone()).into())
}

fn chain(top_id: &str, middle_priority: u32) -> [League; 3] {
    let mut top = table("a", 0, 4);
    // Keep the club labels fixed while testing priorities against conflicting ids and names.
    top.id = top_id.into();
    top.name = "Zulu".into();
    let mut middle = table("b", middle_priority, 4);
    middle.name = "Alpha".into();
    middle.berths.push(position_berth(top_id, 1, 3));
    let mut bottom = table("c", 2, 4);
    bottom.berths.push(position_berth("b", 1, 2));
    [top, middle, bottom]
}

fn participants<'a>(game: &'a Game, id: &str) -> &'a [String] {
    &game.competition_by_id(id).unwrap().participant_ids
}

fn check_chain(top_id: &str, middle_priority: u32) {
    let divisions = chain(top_id, middle_priority);
    for order in ORDERS {
        let renewed = check(in_order(&divisions, order), 8);
        assert_eq!(
            participants(&renewed, top_id),
            ["a-1", "b-1", "b-2", "b-3"],
            "{order:?}"
        );
        assert_eq!(
            participants(&renewed, "b"),
            ["a-2", "a-3", "a-4", "c-1"],
            "{order:?}"
        );
        assert_eq!(
            participants(&renewed, "c"),
            ["c-2", "c-3", "c-4", "b-4"],
            "{order:?}"
        );
    }
}

/// Given B feeds A and C feeds B, when the season ends in any listing order,
/// then the live places and renewed rosters give A first claim even with a later id.
#[test]
fn every_order_promotes_three_from_the_middle_and_one_from_the_bottom() {
    check_chain("z", 1);
}

/// Given A and B share a priority but their names sort the other way,
/// when the chain settles in any order, then the promotion link gives A first claim.
#[test]
fn a_tied_chain_ignores_the_divisions_names() {
    check_chain("a", 0);
}

/// Given twelve clubs in three linked divisions, when any ordering rolls over,
/// then all twelve remain registered exactly once and every division keeps four.
#[test]
fn no_club_is_lost_from_a_chain_in_any_order() {
    use crate::world::ladder::{division_sizes, ladder_violations};

    let divisions = chain("z", 1);
    for order in ORDERS {
        let mut game = in_order(&divisions, order);
        game.teams = divisions
            .iter()
            .flat_map(|league| &league.participant_ids)
            .map(|club| filler_club(club, "BR", 500))
            .collect();
        let sizes = division_sizes(&game);
        renew(&mut game);
        assert!(
            participants(&game, "z").iter().any(|club| club == "b-1"),
            "{order:?}"
        );
        let violations = ladder_violations(&game, &sizes);
        assert!(violations.is_empty(), "{order:?}: {violations:?}");
    }
}

/// Given equal-ranked feeders sharing three places, when the fourth winner misses out,
/// then the earlier id takes two places and receives the first two displaced clubs.
#[test]
fn equal_feeders_receive_displaced_clubs_in_the_order_they_send_winners() {
    let mut east = table("east", 1, 4);
    east.name = "Zulu".into();
    east.berths.push(position_berth("top", 1, 2));
    let mut west = table("west", 1, 4);
    west.name = "Alpha".into();
    west.berths.push(position_berth("top", 1, 2));
    let divisions = [table("top", 0, 3), east, west];
    for order in ORDERS {
        let renewed = check(in_order(&divisions, order), 6);
        assert_eq!(
            participants(&renewed, "top"),
            ["east-1", "east-2", "west-1"]
        );
        assert_eq!(
            participants(&renewed, "east"),
            ["east-3", "east-4", "top-1", "top-2"]
        );
        assert_eq!(
            participants(&renewed, "west"),
            ["west-2", "west-3", "west-4", "top-3"]
        );
    }
}

/// Given another table also nominates the feeder's runner-up for a lesser target,
/// when only two places are available, then the feeder's own berth order decides both.
#[test]
fn an_earlier_mention_on_another_table_cannot_jump_the_queue() {
    let mut feeder = table("feeder", 2, 4);
    feeder.berths = vec![position_berth("top", 3, 3), position_berth("top", 1, 2)];
    let mut other = division("other", 3, "BR", &[("feeder-2", 10), ("other-2", 0)]);
    other.berths.push(position_berth("second", 1, 2));
    let mut divisions = vec![other, feeder, table("top", 0, 2), table("second", 1, 4)];
    for _ in 0..2 {
        let game = check(world(divisions.clone()), 6);
        assert_eq!(participants(&game, "top"), ["feeder-3", "feeder-1"]);
        assert_eq!(participants(&game, "other"), ["feeder-2", "second-4"]);
        assert_eq!(
            participants(&game, "feeder"),
            ["feeder-2", "feeder-4", "top-1", "top-2"]
        );
        divisions.reverse();
    }
}

/// Given a generated two-tier country and another region sharing a continental cup that was all
/// English last season, when the season ends, then only last and first swap, and the top two of
/// each region's league qualify.
#[test]
fn generated_divisions_keep_their_ladder_exchange() {
    let mut game = empty_game();
    game.seed = 1729;
    game.teams = (1..=8)
        .map(|i| filler_club(&format!("club-{i}"), "ENG", 900 - i))
        .chain((1..=4).map(|i| filler_club(&format!("jp-{i}"), "JP", 500 - i)))
        .collect();
    game.competitions = crate::world::foundations::build_foundation_competitions(&game, 4);
    let cup = "continental-champions-cup";
    assert_eq!(
        participants(&game, cup),
        ["club-1", "club-2", "jp-1", "jp-2"]
    );
    let edition = game.competition_by_id_mut(cup).unwrap();
    edition.participant_ids = (1..=4).map(|i| format!("club-{i}")).collect();
    // The rollover only reseeds cups with no ties left to play.
    edition.fixtures.clear();
    for league in &mut game.competitions {
        if crate::world::ladder::is_ladder_table(league) {
            league.fixtures.clear();
            for (row, points) in league.standings.iter_mut().zip([9, 6, 3, 0]) {
                row.played = 3;
                row.points = points;
            }
        }
    }
    let renewed = check(game, 2);
    assert_eq!(
        participants(&renewed, cup),
        ["club-1", "club-2", "jp-1", "jp-2"]
    );
    assert_eq!(
        participants(&renewed, "eng-d1"),
        ["club-1", "club-2", "club-3", "club-5"]
    );
    assert_eq!(
        participants(&renewed, "eng-d2"),
        ["club-6", "club-7", "club-8", "club-4"]
    );
}

fn english_chain(priorities: [u32; 3]) -> [League; 3] {
    let premier = table("premier", priorities[0], 4);
    let mut championship = table("championship", priorities[1], 4);
    championship.berths.push(position_berth("premier", 1, 3));
    let mut third = table("league-one", priorities[2], 4);
    third.berths.push(position_berth("championship", 1, 2));
    [premier, championship, third]
}

/// Given three tied divisions with the top flight last by id, when any listing rolls over,
/// then third in the Championship goes up and only fourth goes down.
#[test]
fn first_place_links_settle_the_top_of_a_tied_chain_first() {
    let divisions = english_chain([1, 1, 1]);
    for order in ORDERS {
        let game = check(in_order(&divisions, order), 8);
        assert_eq!(
            participants(&game, "premier"),
            [
                "premier-1",
                "championship-1",
                "championship-2",
                "championship-3"
            ]
        );
        assert_eq!(
            participants(&game, "championship"),
            ["premier-2", "premier-3", "premier-4", "league-one-1"]
        );
        assert_eq!(
            participants(&game, "league-one"),
            [
                "league-one-2",
                "league-one-3",
                "league-one-4",
                "championship-4"
            ]
        );
    }
}

/// Given reciprocal promotion and relegation places at equal priority, when either listing
/// rolls over, then exactly three clubs swap and the relegated manager hears the same verdict.
#[test]
fn reciprocal_berths_exchange_the_top_three_for_the_bottom_three_once() {
    let mut premier = table("premier", 1, 20);
    premier.berths.push(position_berth("championship", 18, 20));
    let mut lower = table("championship", 1, 20);
    lower.berths.push(position_berth("premier", 1, 3));
    for divisions in [
        vec![premier.clone(), lower.clone()],
        vec![lower.clone(), premier.clone()],
    ] {
        let mut game = world(divisions);
        game.manager.hire("premier-18".into());
        for (league, shown) in game.competitions.iter().zip(read_zones(&game)) {
            let expected = if league.id == "premier" {
                json!({"promotion":[], "relegation":[18,19,20]})
            } else {
                json!({"promotion":[1,2,3], "relegation":[]})
            };
            assert_eq!(shown, expected);
        }
        renew(&mut game);
        assert_eq!(
            participants(&game, "premier"),
            [&premier.participant_ids[..17], &lower.participant_ids[..3]].concat()
        );
        assert_eq!(
            participants(&game, "championship"),
            [&lower.participant_ids[3..], &premier.participant_ids[17..]].concat()
        );
        crate::end_of_season::notify_user_division_change(
            &mut game,
            Some(("premier".into(), 1)),
            "2027-07-01",
        );
        assert!(
            game.messages
                .iter()
                .any(|message| message.id.starts_with("relegation_"))
        );
    }
}

/// Given only a bottom-place link between tied targets, when another feeder offers its
/// champion to both, then the higher division gets it despite its later id.
#[test]
fn bottom_places_rank_the_source_above_the_destination() {
    let mut top = table("premier", 1, 4);
    top.berths.push(position_berth("championship", 4, 4));
    let mut feeder = table("third", 2, 4);
    feeder.berths = vec![
        position_berth("championship", 1, 1),
        position_berth("premier", 1, 1),
    ];
    let divisions = [top, table("championship", 1, 4), feeder];
    for order in ORDERS {
        let game = check(in_order(&divisions, order), 2);
        assert_eq!(
            participants(&game, "premier"),
            ["premier-1", "premier-2", "premier-3", "third-1"]
        );
    }
}

/// Given a cycle of first-place links, when the season ends in any listing order,
/// then ids settle A before B before C even though C claims A's winners.
#[test]
fn contradictory_links_fall_back_to_id_inside_the_loop() {
    let mut divisions = [table("a", 1, 4), table("b", 1, 4), table("c", 1, 4)];
    for (league, target) in divisions.iter_mut().zip(["c", "a", "b"]) {
        league.berths.push(position_berth(target, 1, 3));
    }
    for order in ORDERS {
        let mut game = in_order(&divisions, order);
        let expected = [
            json!({"promotion":[], "relegation":[1,2,3,4]}),
            json!({"promotion":[1,2,3], "relegation":[4]}),
            json!({"promotion":[1,4], "relegation":[]}),
        ];
        for (shown, index) in read_zones(&game).iter().zip(order) {
            assert_eq!(shown, &expected[index]);
        }
        renew(&mut game);
        assert_eq!(participants(&game, "a"), ["b-1", "b-2", "b-3", "c-4"]);
        assert_eq!(participants(&game, "b"), ["a-2", "a-3", "a-4", "c-1"]);
        assert_eq!(participants(&game, "c"), ["c-2", "c-3", "b-4", "a-1"]);
    }
}

/// Given two divisions that each send their winner to the other, and a third that feeds one of
/// them and has the lowest id, when the divisions are ordered, then both still rank above it.
#[test]
fn a_feeder_ranks_below_a_loop_of_divisions_whatever_its_id() {
    let mut divisions = [table("a", 1, 4), table("b", 1, 4), table("c", 1, 4)];
    for (league, target) in divisions.iter_mut().zip(["b", "c", "b"]) {
        league.berths.push(position_berth(target, 1, 1));
    }
    for order in ORDERS {
        let game = in_order(&divisions, order);
        let ranked: Vec<&str> = crate::world::ladder::division_order(&game.competitions)
            .into_iter()
            .map(|(_, league)| league.id.as_str())
            .collect();
        assert_eq!(ranked, ["b", "c", "a"]);
    }
}

/// Given an explicit priority that contradicts a first-place link, when any listing rolls over,
/// then the higher-ranked Championship takes both entrants before sending its remaining pair.
#[test]
fn distinct_priorities_override_the_places_named_by_a_berth() {
    let divisions = english_chain([1, 0, 2]);
    for order in ORDERS {
        let game = check(in_order(&divisions, order), 8);
        assert_eq!(
            participants(&game, "premier"),
            ["premier-1", "premier-2", "championship-1", "championship-2"]
        );
        assert_eq!(
            participants(&game, "championship"),
            ["league-one-1", "league-one-2", "premier-3", "premier-4"]
        );
    }
}

/// Given a sole relegation berth between tied divisions, when the table previews the exchange,
/// then the outgoing bottom finishers are marked down and the displaced clubs up.
#[test]
fn a_bottom_range_between_tied_divisions_marks_relegation() {
    let mut game = downward_berth();
    game.competitions[1].priority = 0;
    let zones = read_zones(&game);
    assert_eq!(
        zones[0],
        json!({"promotion":[], "relegation":[17,18,19,20]})
    );
    assert_eq!(
        zones[1],
        json!({"promotion":[17,18,19,20], "relegation":[]})
    );
}

/// Given two tied divisions offering each other second place, when the table previews
/// both exchanges, then the id tie-break gives the two directions opposite marks.
#[test]
fn reciprocal_middle_places_cannot_promote_both_divisions() {
    let mut a = table("a", 1, 4);
    let mut b = table("b", 1, 4);
    a.berths.push(position_berth("b", 2, 2));
    b.berths.push(position_berth("a", 2, 2));
    let zones = read_zones(&world(vec![b, a]));
    assert_eq!(zones[0], json!({"promotion":[2,4], "relegation":[]}));
    assert_eq!(zones[1], json!({"promotion":[], "relegation":[2,4]}));
}

/// Given a regional table feeding a tied domestic division, when the places are shown,
/// then the regional champion goes up even if the feeder id comes first.
#[test]
fn a_regional_feeder_promotes_its_champion_to_a_tied_division() {
    let mut regional = table("east", 1, 4);
    regional.scope = CompetitionScope::Regional;
    regional.berths.push(position_berth("national", 1, 1));
    let zones = read_zones(&world(vec![regional, table("national", 1, 4)]));
    assert_eq!(zones[0], json!({"promotion":[1], "relegation":[]}));
    assert_eq!(zones[1], json!({"promotion":[], "relegation":[4]}));
}

/// Given two halves with the same priority and finish date, when listed either way,
/// then the club summary follows the same half as the season payout.
#[test]
fn simultaneous_halves_use_the_same_table_for_summary_and_prizes() {
    use crate::end_of_season::{club_league_table, ladder_rungs};
    use domain::league::{Fixture, FixtureStatus};

    let mut first = table("a", 1, 4);
    first.fixtures.push(Fixture {
        date: "2026-05-01".into(),
        status: FixtureStatus::Completed,
        ..Default::default()
    });
    let mut second = first.clone();
    second.id = "b".into();
    for competitions in [vec![first.clone(), second.clone()], vec![second, first]] {
        let game = world(competitions);
        let rungs = ladder_rungs(&game);
        assert_eq!(rungs.len(), 1);
        assert_eq!(rungs[0].1.id, "a");
        assert_eq!(club_league_table(&game, "a-1").unwrap().id, "a");
    }
}

/// Given 18 clubs and a berth for 17th through 20th, when the tied divisions exchange clubs,
/// then Premier keeps the top tier and its last two finishers go down.
#[test]
fn a_range_past_last_place_still_relegates_the_bottom_clubs() {
    let mut premier = table("premier", 1, 18);
    premier.berths.push(position_berth("championship", 17, 20));
    let mut game = world(vec![table("championship", 1, 18), premier]);
    assert_eq!(crate::end_of_season::ladder_tiers(&game)["premier"], 0);
    assert_eq!(
        read_zones(&game)[1],
        json!({"promotion":[], "relegation":[17,18]})
    );
    renew(&mut game);
    assert_eq!(
        &participants(&game, "championship")[16..],
        ["premier-17", "premier-18"]
    );
}

/// Given a berth starting after the last club, when the tied divisions are ranked,
/// then the empty range gives neither division precedence over the other.
#[test]
fn a_range_entirely_beyond_the_table_leaves_the_id_tie_break_in_place() {
    for (id, target) in [("zulu", "alpha"), ("alpha", "zulu")] {
        let mut source = table(id, 1, 4);
        source.berths.push(position_berth(target, 5, 6));
        let game = world(vec![source, table(target, 1, 4)]);
        assert_eq!(crate::end_of_season::ladder_tiers(&game)["alpha"], 0);
        check(game, 0);
    }
}

/// Given Alpha sends only its runner-up to a tied division with a later id,
/// when the season ends, then the runner-up joins the top tier.
#[test]
fn a_lone_middle_place_ranks_the_destination_above_the_feeder() {
    let mut alpha = table("alpha", 1, 4);
    alpha.berths.push(position_berth("zulu", 2, 2));
    let game = check(world(vec![alpha, table("zulu", 1, 4)]), 2);
    assert_eq!(crate::end_of_season::ladder_tiers(&game)["zulu"], 0);
    assert_eq!(
        participants(&game, "zulu"),
        ["zulu-1", "zulu-2", "zulu-3", "alpha-2"]
    );
}

/// Given tied pairs with first, last, overlong, middle or reciprocal berths,
/// when either club moves, then the board's notice agrees with the tiers used for prizes.
#[test]
fn the_board_announces_the_direction_of_the_move_between_tiers() {
    use crate::end_of_season::{ladder_tiers, notify_user_division_change, user_division};

    for (from, to, reverse, higher) in [
        (1, 1, None, "zulu"),
        (4, 4, None, "alpha"),
        (4, 6, None, "alpha"),
        (2, 2, None, "zulu"),
        (1, 1, Some(4), "zulu"),
        (2, 2, Some(2), "alpha"),
        (1, 1, Some(2), "zulu"),
        (1, 4, None, "zulu"),
    ] {
        let mut alpha = table("alpha", 1, 4);
        alpha.berths.push(position_berth("zulu", from, to));
        let mut zulu = table("zulu", 1, 4);
        if let Some(place) = reverse {
            zulu.berths.push(position_berth("alpha", place, place));
        }
        for (old, club) in [
            ("alpha", format!("alpha-{from}")),
            ("zulu", "zulu-4".into()),
        ] {
            let mut game = world(vec![zulu.clone(), alpha.clone()]);
            game.manager.hire(club.clone());
            let tiers = ladder_tiers(&game);
            let before = tiers[old];
            assert_eq!(tiers[higher], 0, "{from}-{to}, reverse {reverse:?}");
            renew(&mut game);
            let new = user_division(&game).unwrap();
            assert_ne!(new.id, old, "{club}");
            let after = ladder_tiers(&game)[new.id.as_str()];
            let expected = if after < before {
                "be.msg.promotion.subject"
            } else {
                "be.msg.relegation.subject"
            };
            notify_user_division_change(&mut game, Some((old.into(), 1)), "2027-07-01");
            let notices: Vec<_> = game
                .messages
                .iter()
                .filter(|message| {
                    message.id.starts_with("promotion_") || message.id.starts_with("relegation_")
                })
                .map(|message| message.subject_key.as_deref())
                .collect();
            assert_eq!(
                notices,
                [Some(expected)],
                "{club}, {from}-{to}, reverse {reverse:?}"
            );
        }
    }
}
