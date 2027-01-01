//! A new career opens on a world whose earlier matches were played (#807): whatever the club and
//! the day, every club match dated before the opening has its report.

use std::collections::HashMap;

use domain::league::{CompetitionType, Fixture, FixtureStatus, League};
use ofm_core::career::StartPhase;
use ofm_core::end_of_season::is_league_complete;
use ofm_core::game::Game;
use ofm_core::player_identity::upgrade_game_player_identities;
use ofm_core::season_awards::compute_division_season_awards;
use season_harness::driver::{RunOptions, run_seasons};
use season_harness::fingerprint::{fingerprint, first_difference};
use season_harness::invariants::{CLUB_RESTS_BETWEEN_MATCHES, Invariants};
use season_harness::worlds::WorldSpec;

/// England's leagues begin in August, and Argentina's, which it splits in two, in February and July.
const ENGLAND_AND_ARGENTINA: &[&str] = &["ENG", "AR"];
const ENGLAND_AND_BRAZIL: &[&str] = &["ENG", "BR"];

fn club_competitions(game: &Game) -> impl Iterator<Item = &League> {
    game.competitions
        .iter()
        .filter(|competition| competition.kind != CompetitionType::InternationalNation)
}

fn opening_day(game: &Game) -> String {
    game.clock.current_date.format("%Y-%m-%d").to_string()
}

fn matches_before_the_opening(game: &Game) -> Vec<(&League, &Fixture)> {
    let opening = opening_day(game);
    club_competitions(game)
        .flat_map(|competition| {
            competition
                .fixtures
                .iter()
                .map(move |fixture| (competition, fixture))
        })
        .filter(|(_, fixture)| fixture.date < opening)
        .collect()
}

/// Every club match of `game` from before its opening day was played, at least one was, and no
/// club played two of them without its rest between.
fn assert_the_past_was_played(game: &Game) {
    let missed = matches_before_the_opening(game);
    assert!(!missed.is_empty(), "the career missed no match");
    for (competition, fixture) in missed {
        assert_eq!(
            fixture.status,
            FixtureStatus::Completed,
            "{} on {}",
            competition.id,
            fixture.date
        );
        assert!(
            fixture
                .result
                .as_ref()
                .is_some_and(|result| result.report.is_some()),
            "{} on {} has no report",
            competition.id,
            fixture.date
        );
    }
    let invariants = Invariants::new(game);
    assert!(
        invariants
            .violations()
            .iter()
            .all(|violation| violation.rule != CLUB_RESTS_BETWEEN_MATCHES),
        "{}",
        invariants.report()
    );
}

/// Given a world with Argentina's season under way on 1 July
/// When a career begins at an English club, which follows none of Argentina's own competitions
/// Then Argentina's matches from before that day were played
#[test]
fn a_career_plays_the_past_of_a_summer_league_it_does_not_follow() {
    let game = WorldSpec {
        nations: ENGLAND_AND_ARGENTINA,
        ..WorldSpec::gate(1)
    }
    .build()
    .expect("the career begins");

    assert_eq!(opening_day(&game), "2033-07-01");
    assert_the_past_was_played(&game);
    assert!(
        matches_before_the_opening(&game)
            .iter()
            .any(|(competition, _)| !game.followed_competition_ids.contains(&competition.id)),
        "a competition the career does not follow was under way"
    );
}

/// Given a world with England's season under way in December
/// When a career begins at a Brazilian club, which sets the clock back to 15 December
/// Then England's matches from before that day were played
#[test]
fn a_brazilian_career_plays_the_autumn_it_missed() {
    let game = WorldSpec {
        nations: ENGLAND_AND_BRAZIL,
        user_nation: "BR",
        ..WorldSpec::gate(1)
    }
    .build()
    .expect("the career begins");

    assert_eq!(opening_day(&game), "2032-12-15");
    assert_the_past_was_played(&game);
}

/// Given a generated world whose continental cup has a club of Brazil's first division in it
/// When a career begins at a Brazilian club on 15 December, with that cup under way since October
/// Then the club has its three friendlies before the state championships open on 11 January
#[test]
fn a_brazilian_career_has_its_preseason_with_a_continental_cup_under_way() {
    let game = WorldSpec {
        nations: ENGLAND_AND_BRAZIL,
        user_nation: "BR",
        ..WorldSpec::gate(1)
    }
    .build()
    .expect("the career begins");

    let club = game.manager.team_id.as_deref().expect("a club");
    let division = competition(&game, "br-d1");
    let cup = competition(&game, "continental-champions-cup");
    assert_eq!(cup.season, 2032);
    assert!(
        cup.participant_ids
            .iter()
            .any(|entrant| division.participant_ids.contains(entrant)),
        "a club of the division is in the cup"
    );
    let friendlies: Vec<&str> = division
        .fixtures
        .iter()
        .filter(|fixture| !fixture.is_competitive())
        .filter(|fixture| fixture.home_team_id == club || fixture.away_team_id == club)
        .map(|fixture| fixture.date.as_str())
        .collect();
    assert_eq!(friendlies, ["2032-12-21", "2032-12-28", "2033-01-04"]);
}

fn competition<'a>(game: &'a Game, id: &str) -> &'a League {
    club_competitions(game)
        .find(|competition| competition.id == id)
        .unwrap_or_else(|| panic!("the world has no {id}"))
}

/// The day of the first match of `id` that is played for something.
fn first_match<'a>(game: &'a Game, id: &str) -> &'a str {
    competition(game, id)
        .fixtures
        .iter()
        .filter(|fixture| fixture.is_competitive())
        .map(|fixture| fixture.date.as_str())
        .min()
        .expect("the competition has matches")
}

fn an_argentine_career() -> Game {
    WorldSpec {
        nations: ENGLAND_AND_ARGENTINA,
        user_nation: "AR",
        ..WorldSpec::gate(1)
    }
    .build()
    .expect("the career begins")
}

/// Given a new world for 2033, whose English leagues have twenty clubs
/// When a career begins at an Argentine club, which sets the clock back to January
/// Then England's season of 2032 is under way: every match from before that day was played, and the
///      rest are still to come
#[test]
fn an_argentine_career_finds_englands_season_under_way() {
    let game = an_argentine_career();

    let opening = opening_day(&game);
    assert_eq!(opening, "2033-01-02");
    assert_the_past_was_played(&game);
    for id in ["eng-d1", "eng-d2"] {
        let league = competition(&game, id);
        assert_eq!(league.season, 2032, "{id}");
        assert_eq!(first_match(&game, id), "2032-08-01", "{id}");
        let (played, to_come): (Vec<_>, Vec<_>) = league
            .fixtures
            .iter()
            .partition(|fixture| fixture.date < opening);
        assert!(played.len() > 150, "{id} played {}", played.len());
        assert!(to_come.len() > 100, "{id} has {} to come", to_come.len());
        assert!(
            to_come
                .iter()
                .all(|fixture| fixture.status == FixtureStatus::Scheduled),
            "{id} played a match of the days to come"
        );
    }
}

/// Given the same career
/// When it begins
/// Then the Apertura still starts on 1 February 2033, with none of it played, after the club's
///      three friendlies
#[test]
fn an_argentine_career_has_its_own_season_ahead() {
    let game = an_argentine_career();

    let club = game.manager.team_id.as_deref().expect("a club");
    let apertura = competition(&game, "ar-d1-apertura");
    assert_eq!(apertura.season, 2033);
    assert_eq!(first_match(&game, "ar-d1-apertura"), "2033-02-01");
    assert!(
        apertura
            .fixtures
            .iter()
            .all(|fixture| fixture.status == FixtureStatus::Scheduled)
    );
    let friendlies: Vec<&str> = apertura
        .fixtures
        .iter()
        .filter(|fixture| !fixture.is_competitive())
        .filter(|fixture| fixture.home_team_id == club || fixture.away_team_id == club)
        .map(|fixture| fixture.date.as_str())
        .collect();
    assert_eq!(friendlies, ["2033-01-11", "2033-01-18", "2033-01-25"]);
}

/// Given the same career
/// When it is played to the end of Argentina's season, through the end of England's in spring
/// Then every invariant holds, England's season of 2032 was closed once, and each of its clubs has
///      one record of it
#[test]
fn englands_season_under_way_ends_once_in_an_argentine_career() {
    let mut game = an_argentine_career();
    let mut invariants = Invariants::new(&game);

    run_seasons(&mut game, RunOptions::seasons(1), &mut invariants)
        .unwrap_or_else(|error| panic!("{error}"));

    assert!(invariants.is_clean(), "{}", invariants.report());
    for id in ["eng-d1", "eng-d2"] {
        let closed = game
            .edition_archive
            .iter()
            .filter(|edition| edition.is_edition_of(id, 2032))
            .count();
        assert_eq!(closed, 1, "{id}");
        assert_eq!(competition(&game, id).season, 2033, "{id}");
    }
    for team in game.teams.iter().filter(|t| t.football_nation == "ENG") {
        let records = team.history.iter().filter(|r| r.season == 2032).count();
        assert_eq!(records, 1, "{}", team.id);
    }
}

/// Given a world with England and Brazil
/// When a career begins at an English club
/// Then it opens on 1 July, with both countries' seasons of 2033 ahead
#[test]
fn an_english_career_opens_as_it_always_did() {
    let game = a_career_with_england_and_brazil("ENG");

    assert_eq!(opening_day(&game), "2033-07-01");
    assert_englands_season(&game, 2033, "2033-08-01");
    assert_brazils_season_of_2033(&game);
    assert_the_past_was_played(&game);
}

/// Given the same world
/// When a career begins at a Brazilian club
/// Then it opens on 15 December, in the middle of England's season of 2032
#[test]
fn a_brazilian_career_opens_as_it_always_did() {
    let game = a_career_with_england_and_brazil("BR");

    assert_eq!(opening_day(&game), "2032-12-15");
    assert_englands_season(&game, 2032, "2032-08-01");
    assert_brazils_season_of_2033(&game);
    assert_the_past_was_played(&game);
}

fn a_career_with_england_and_brazil(user_nation: &'static str) -> Game {
    WorldSpec {
        nations: ENGLAND_AND_BRAZIL,
        user_nation,
        ..WorldSpec::gate(1)
    }
    .build()
    .expect("the career begins")
}

fn assert_englands_season(game: &Game, season: u32, first: &str) {
    assert_eq!(competition(game, "eng-d1").season, season);
    assert_eq!(first_match(game, "eng-d1"), first);
}

fn assert_brazils_season_of_2033(game: &Game) {
    assert_eq!(competition(game, "br-d1").season, 2033);
    assert_eq!(first_match(game, "br-d1"), "2033-01-28");
}

/// Given a career that opens 120 days into the season, at a club whose league began in August
/// When it begins
/// Then every match from before that day was played, the club's own too
#[test]
fn a_mid_season_career_plays_every_match_up_to_the_day_it_opens() {
    let game = WorldSpec {
        nations: ENGLAND_AND_ARGENTINA,
        start_phase: StartPhase::MidSeason,
        ..WorldSpec::gate(1)
    }
    .build()
    .expect("the career begins");

    assert_eq!(opening_day(&game), "2033-10-29");
    assert_the_past_was_played(&game);
    let club = game.manager.team_id.as_deref().expect("a club");
    let own_matches = matches_before_the_opening(&game)
        .iter()
        .filter(|(_, fixture)| fixture.home_team_id == club || fixture.away_team_id == club)
        .count();
    assert!(own_matches > 10, "{own_matches} matches of the club's own");
}

/// Given a career that opens after four months of matches and training
/// When it begins
/// Then every player has the rating any new career gives him, missed matches or none: the one at
///      his natural position
#[test]
fn the_missed_months_change_no_players_rating() {
    let spec = WorldSpec {
        nations: ENGLAND_AND_ARGENTINA,
        start_phase: StartPhase::MidSeason,
        ..WorldSpec::gate(1)
    };
    let (mut built, _) = spec.build_before_the_career().expect("the world builds");
    upgrade_game_player_identities(&mut built);

    let opened = spec.build().expect("the career begins");

    let ratings: HashMap<&str, u8> = opened
        .players
        .iter()
        .map(|player| (player.id.as_str(), player.ovr))
        .collect();
    let changed: Vec<_> = built
        .players
        .iter()
        .filter(|player| ratings.get(player.id.as_str()) != Some(&player.ovr))
        .map(|player| (&player.id, player.ovr, ratings.get(player.id.as_str())))
        .take(5)
        .collect();
    assert!(changed.is_empty(), "e.g. {changed:?}");
}

/// Given Argentina's opening tournament, over before a career begins on 29 October
/// When its awards are worked out
/// Then it has a top scorer, as a league that was played does
#[test]
fn a_league_that_ended_before_the_career_gives_its_awards() {
    let game = WorldSpec {
        nations: ENGLAND_AND_ARGENTINA,
        start_phase: StartPhase::MidSeason,
        ..WorldSpec::gate(1)
    }
    .build()
    .expect("the career begins");
    let ended = club_competitions(&game)
        .find(|competition| competition.id == "ar-d1-apertura")
        .expect("Argentina's opening tournament");
    assert!(is_league_complete(ended));

    let awards = compute_division_season_awards(&game, ended);

    assert!(!awards.golden_boot.is_empty());
}

/// Given the same seed and the same club chosen
/// When a career that missed matches begins twice
/// Then the two worlds are the same
#[test]
fn the_same_seed_and_club_open_the_same_world() {
    let open = || {
        let game = WorldSpec {
            nations: ENGLAND_AND_ARGENTINA,
            user_nation: "AR",
            start_phase: StartPhase::MidSeason,
            ..WorldSpec::gate(1)
        }
        .build()
        .expect("the career begins");
        fingerprint(&game)
    };

    let (first, second) = (open(), open());

    assert!(first == second, "{}", first_difference(&first, &second));
}
