//! The calendars of seasons played before a career (#809), in worlds whose clubs have as many matches
//! as a player's: full divisions, a national cup and a continental one.

use domain::league::CompetitionType;
use ofm_core::calendar_booking::MIN_GAP_DAYS;
use ofm_core::game::Game;
use ofm_core::history::play_on_a_copy;
use season_harness::calendar::closest_matches;
use season_harness::worlds::WorldSpec;

fn world_and_its_last_season(spec: &WorldSpec) -> (Game, Game) {
    let world = spec.build_as_the_app_does().expect("the world builds");
    let played = play_on_a_copy(&world, spec.start_year - 1);
    (world, played)
}

/// Given England's two divisions, Portugal's one, Argentina's split season and the cups around them
/// When their last season is played
/// Then no club has two matches within three days, those of the cup rounds drawn on the way included
#[test]
fn no_club_plays_twice_in_three_days_in_a_past_season() {
    let (_, played) = world_and_its_last_season(&WorldSpec::gate(1));

    let closest = closest_matches(&played);

    assert!(closest >= Some(MIN_GAP_DAYS), "{closest:?} days apart");
}

/// Given England's clubs and Brazil's, some of which have a state championship, a national cup, a
///       continental cup and a league in one season
/// When their last season is played
/// Then no club has two matches within three days
#[test]
fn a_brazilian_club_in_the_continental_cup_rests_between_its_matches() {
    let spec = WorldSpec {
        nations: &["ENG", "BR"],
        ..WorldSpec::gate(1)
    };
    let (world, played) = world_and_its_last_season(&spec);
    let is_brazilian = |club: &String| {
        let team = world.teams.iter().find(|team| &team.id == club);
        team.is_some_and(|team| team.football_nation == "BR")
    };
    let mut continental = played
        .competitions
        .iter()
        .filter(|competition| competition.kind == CompetitionType::ContinentalClub);
    assert!(
        continental.any(|cup| cup.participant_ids.iter().any(is_brazilian)),
        "a Brazilian club is in the continental cup"
    );

    let closest = closest_matches(&played);

    assert!(closest >= Some(MIN_GAP_DAYS), "{closest:?} days apart");
}
