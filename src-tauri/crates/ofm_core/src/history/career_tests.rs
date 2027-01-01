//! What a past may change in the career that follows: the list below, and nothing else.

use super::*;
use crate::career::{CareerScope, MID_SEASON_DAYS, StartPhase, begin_career};
use crate::clock::GameClock;
use crate::end_of_season::advance_to_next_season;
use crate::generator::{
    DefinitionSources, ReputationBasis, WorldData, WorldGenConfig, generate_world_data_seeded_with,
};
use crate::slices::teams::league_member_ids;
use crate::world::build::{PastHistory, build_game_from_world_data_with_progress};
use crate::world::ladder::is_ladder_table;
use crate::world::start_date_for_year;
use domain::board::MandateKind;
use domain::date::Day;
use domain::league::{CompetitionType, FixtureStatus, MatchResult};
use domain::manager::{Manager, ManagerCareerEntry};
use domain::player::{CareerEntry, Player};
use serde_json::Value;
use std::collections::BTreeSet;

pub(super) const START_YEAR: i32 = 2033;

/// Twenty clubs: a league of eight in England and in Brazil, and one of four in Argentina, whose
/// season is split in two halves.
pub(super) fn small_world() -> WorldData {
    small_world_of(4)
}

/// The same leagues, with `clubs` clubs in Argentina's and twice as many in the others.
pub(super) fn small_world_of(clubs: usize) -> WorldData {
    let sources = DefinitionSources::embedded_only();
    let mut config = WorldGenConfig::standard_from(&sources);
    config
        .nations
        .retain(|nation| matches!(nation.code.as_str(), "ENG" | "BR" | "AR"));
    config.clubs_per_division = clubs;
    config.opening_year = Some(START_YEAR as u32);
    generate_world_data_seeded_with(5, &config, &sources)
}

/// A world with one league in each of `countries`, of so many clubs. A multiple of four, up to twenty.
fn world_of(countries: &[(&str, usize)]) -> WorldData {
    let sources = DefinitionSources::embedded_only();
    let mut config = WorldGenConfig::standard_from(&sources);
    config.clubs_per_division = 4;
    config.nations = countries
        .iter()
        .map(|&(code, clubs)| {
            // Not every country has a pool of clubs: one that has none borrows Argentina's.
            let pool = |wanted: &str| config.nations.iter().find(|nation| nation.code == wanted);
            let mut nation = pool(code).or_else(|| pool("AR")).expect("a pool").clone();
            nation.code = code.to_string();
            nation.tiers = clubs / config.clubs_per_division;
            nation
        })
        .collect();
    config.opening_year = Some(START_YEAR as u32);
    generate_world_data_seeded_with(5, &config, &sources)
}

/// `world` with `past_seasons` seasons behind it, and no club chosen yet.
pub(super) fn built(world: WorldData, past_seasons: u32, phase: StartPhase) -> Game {
    built_with_progress(world, past_seasons, phase, &mut |_| {})
}

fn built_with_progress(
    world: WorldData,
    past_seasons: u32,
    phase: StartPhase,
    on_progress: &mut (dyn FnMut(Progress) + Send),
) -> Game {
    let mut clock = GameClock::new(
        start_date_for_year(START_YEAR)
            .expect("a valid start year")
            .into(),
    );
    if phase == StartPhase::MidSeason {
        clock.advance_days(MID_SEASON_DAYS);
    }
    let user = Manager::new(
        "mgr".to_string(),
        "Alex".to_string(),
        "Manager".to_string(),
        "1980-01-01".to_string(),
        "England".to_string(),
    );
    let history = PastHistory {
        start_year: START_YEAR,
        depth_years: past_seasons,
    };
    let basis = ReputationBasis::Stored;
    build_game_from_world_data_with_progress(clock, user, history, world, basis, on_progress).0
}

pub(super) fn club_of(game: &Game, nation: &str) -> String {
    crate::world::strongest_club(&game.teams, nation)
        .map(str::to_string)
        .unwrap_or_else(|| panic!("no club of {nation}"))
}

fn begun(mut game: Game, club: &str) -> Game {
    begin_career(&mut game, club, CareerScope::default(), Default::default())
        .expect("the career begins");
    game
}

/// Takes out everything a past leaves in a game. This list is what the two games below may differ
/// by: a field a past newly reaches fails them until it is added here on purpose.
fn take_the_past_out(game: &mut Game) {
    for team in &mut game.teams {
        team.history.clear();
    }
    for player in &mut game.players {
        player.career.clear();
        // Not the past's doing: an offer's id is drawn from the operating system.
        for offer in &mut player.loan_offers {
            offer.id.clear();
        }
        for offer in &mut player.transfer_offers {
            offer.id.clear();
        }
    }
    let managers = game
        .managers
        .iter_mut()
        .chain(&mut game.retired_managers)
        .chain([&mut game.manager]);
    for manager in managers {
        manager.career_stats = Default::default();
        for spell in &mut manager.career_history {
            *spell = ManagerCareerEntry {
                team_id: spell.team_id.clone(),
                team_name: spell.team_name.clone(),
                end_date: spell.end_date.clone(),
                stint_id: spell.stint_id,
                start_date: String::new(),
                matches: 0,
                wins: 0,
                draws: 0,
                losses: 0,
                best_league_position: None,
            };
        }
    }
    game.world_history.rivalries.clear();
    game.world_history.season_awards.clear();
    game.world_history.first_played_season = None;
    // A manager with a past has been at his club since it began, so his board's grace is over.
    let today = game.clock.today().to_iso();
    for stint in &mut game.board.stints {
        stint.started_on = today.clone();
        stint.league_matches_judged = None;
    }
    // The board asks more of a club that has won, so its opening mandates are issued again without
    // the titles. The player's objectives, and the letter that sets them out, are his mandate's.
    game.board
        .mandates
        .retain(|mandate| mandate.kind != MandateKind::Remaining);
    game.board_objectives.clear();
    game.messages
        .retain(|message| !message.id.starts_with("board_objectives_"));
    crate::board_expectations::reissue_open_forecasts(game);
}

/// The whole game as data, with the parts its own JSON leaves out.
pub(super) fn everything_in(game: &Game) -> Value {
    serde_json::json!({
        "game": crate::wire::truthful_value(game).expect("the game is data"),
        "board": game.board,
        "editions": game.edition_archive,
        "retiredPlayers": game.retired_players,
        "retiredManagers": game.retired_managers,
    })
}

/// Where the two values differ, as `path: one / other`.
fn differences(one: &Value, other: &Value, path: &str, found: &mut Vec<String>) {
    match (one, other) {
        (Value::Object(left), Value::Object(right)) => {
            let keys: BTreeSet<&String> = left.keys().chain(right.keys()).collect();
            for key in keys {
                differences(
                    left.get(key).unwrap_or(&Value::Null),
                    right.get(key).unwrap_or(&Value::Null),
                    &format!("{path}.{key}"),
                    found,
                );
            }
        }
        (Value::Array(left), Value::Array(right)) if left.len() == right.len() => {
            for (index, (left, right)) in left.iter().zip(right).enumerate() {
                differences(left, right, &format!("{path}[{index}]"), found);
            }
        }
        _ if one == other => {}
        (Value::Array(left), Value::Array(right)) => {
            found.push(format!("{path}: {} / {} entries", left.len(), right.len()));
        }
        _ => found.push(format!("{path}: {one} / {other}")),
    }
}

/// Begins the same career at `nation`'s strongest club in one world built with three past seasons and
/// built with none, and holds the two games to be equal but for the past.
fn assert_a_past_changes_only_the_past(nation: &str, phase: StartPhase) {
    let world = small_world();
    let with = built(world.clone(), 3, phase);
    let without = built(world, 0, phase);
    let club = club_of(&without, nation);
    let mut with = begun(with, &club);
    let mut without = begun(without, &club);
    assert!(
        with.teams.iter().any(|team| !team.history.is_empty()),
        "the first world has a past"
    );

    take_the_past_out(&mut with);
    take_the_past_out(&mut without);

    let mut found = Vec::new();
    differences(
        &everything_in(&with),
        &everything_in(&without),
        "",
        &mut found,
    );
    assert!(
        found.is_empty(),
        "{} differences, the first of them: {:#?}",
        found.len(),
        &found[..found.len().min(10)]
    );
}

/// Given one world built with three past seasons and with none
/// When a career begins at an English club on 1 July
/// Then the two games are equal but for the past, though Argentina's and Brazil's matches since the
///      winter have been played by then
#[test]
fn a_past_changes_nothing_else_in_a_european_start() {
    assert_a_past_changes_only_the_past("ENG", StartPhase::SeasonStart);
}

/// Given one world built with three past seasons and with none
/// When a career begins at a Brazilian club, which sets the clock back to 15 December
/// Then the two games are equal but for the past
#[test]
fn a_past_changes_nothing_else_in_a_brazilian_start() {
    assert_a_past_changes_only_the_past("BR", StartPhase::SeasonStart);
}

/// Given one world built with three past seasons and with none
/// When a career begins at an Argentine club, which sets the clock back to the start of January
/// Then the two games are equal but for the past
#[test]
fn a_past_changes_nothing_else_in_an_argentine_start() {
    assert_a_past_changes_only_the_past("AR", StartPhase::SeasonStart);
}

/// Given one world built with three past seasons and with none
/// When a career begins at an English club in the middle of its season
/// Then the two games are equal but for the past
#[test]
fn a_past_changes_nothing_else_in_a_mid_season_start() {
    assert_a_past_changes_only_the_past("ENG", StartPhase::MidSeason);
}

/// Given a world that is to have twelve seasons behind it in 2033
/// When it is built
/// Then every club has a record of each of the twelve, and the players' seasons and every league's
///      awards are those of the last three alone
#[test]
fn only_the_last_three_of_twelve_seasons_have_players_and_awards() {
    let game = built(small_world(), 12, StartPhase::SeasonStart);

    for team in &game.teams {
        let seasons: Vec<u32> = team.history.iter().map(|record| record.season).collect();
        assert_eq!(seasons, Vec::from_iter(2021..=2032), "{}", team.id);
    }
    assert_eq!(seasons_of_players(&game, |_| true), BTreeSet::from(PLAYED));
    for league in game.competitions.iter().filter(|c| is_ladder_table(c)) {
        let awarded: BTreeSet<u32> = game
            .world_history
            .season_awards
            .iter()
            .filter(|awards| awards.competition_id.as_ref() == Some(&league.id))
            .map(|awards| awards.season)
            .collect();
        assert_eq!(awarded, BTreeSet::from(PLAYED), "{}", league.id);
    }
}

/// The seasons before a career of 2033 that are played.
const PLAYED: [u32; 3] = [2030, 2031, 2032];

/// The seasons in the careers of the players `chosen`.
fn seasons_of_players(game: &Game, chosen: impl Fn(&Player) -> bool) -> BTreeSet<u32> {
    game.players
        .iter()
        .filter(|player| chosen(player))
        .flat_map(|player| &player.career)
        .map(|entry| entry.season)
        .collect()
}

/// Given a world that is to have no season behind it
/// When it is built
/// Then it has no past at all, and nothing was played that anybody would wait for
#[test]
fn a_world_without_a_past_plays_nothing() {
    let mut heard = Vec::new();

    let game = built_with_progress(small_world(), 0, StartPhase::SeasonStart, &mut |progress| {
        heard.push(progress)
    });

    assert!(heard.is_empty(), "{heard:?}");
    assert!(game.teams.iter().all(|team| team.history.is_empty()));
    assert_eq!(seasons_of_players(&game, |_| true), BTreeSet::new());
    assert!(game.world_history.season_awards.is_empty());
}

/// Given a world that is to have three seasons behind it
/// When it is built
/// Then the days played never fall, out of one number of days, and end on it
#[test]
fn the_days_of_the_past_are_counted_to_their_end() {
    let mut heard = Vec::new();

    built_with_progress(small_world(), 3, StartPhase::SeasonStart, &mut |progress| {
        heard.push(progress)
    });

    let last = *heard.last().expect("the past was played");
    assert_eq!(last.days_played, last.days);
    assert!(heard.iter().all(|progress| progress.days == last.days));
    assert!(
        heard
            .windows(2)
            .all(|pair| pair[0].days_played <= pair[1].days_played)
    );
}

/// Given a world with three played seasons
/// When a career begins at a Brazilian club, in the middle of England's season of 2032
/// Then an English club's players have the two seasons that are over, a Brazilian's all three, and
///      the world still knows 2030 as the first season it played
#[test]
fn a_brazilian_start_leaves_europes_players_two_played_seasons() {
    let game = built(small_world(), 3, StartPhase::SeasonStart);
    let brazilian = club_of(&game, "BR");
    let in_england = players_at(&game, &club_of(&game, "ENG"));
    let in_brazil = players_at(&game, &brazilian);

    let game = begun(game, &brazilian);

    assert_eq!(
        seasons_of_players(&game, |player| in_england.contains(&player.id)),
        BTreeSet::from([2030, 2031])
    );
    assert_eq!(
        seasons_of_players(&game, |player| in_brazil.contains(&player.id)),
        BTreeSet::from(PLAYED)
    );
    assert_eq!(game.world_history.first_played_season, Some(2030));
}

/// Given a world with three past seasons
/// When a career begins at a Brazilian club, in the middle of England's season of 2032
/// Then no club has a record, and no league awards, of a season its league is still playing
#[test]
fn a_brazilian_start_remembers_no_season_still_being_played() {
    let game = built(small_world(), 3, StartPhase::SeasonStart);
    let club = club_of(&game, "BR");

    let game = begun(game, &club);

    assert_eq!(last_season_of(&game, &club_of(&game, "ENG")), Some(2031));
    assert_eq!(last_season_of(&game, &club), Some(2032));
    assert_no_open_season_is_remembered(&game);
}

/// Given a world of twenty clubs with three past seasons, sixteen of them in an English league that
///       goes on until the end of February
/// When a career begins at an Argentine club, in the middle of England's season of 2032
/// Then an English club's last finished season is 2031, and its players have two of the three
///      seasons played; the Argentine club has all three
#[test]
fn an_argentine_start_leaves_europe_two_played_seasons() {
    let game = built(
        world_of(&[("ENG", 16), ("AR", 4)]),
        3,
        StartPhase::SeasonStart,
    );
    let (english, argentine) = (club_of(&game, "ENG"), club_of(&game, "AR"));
    let in_england = players_at(&game, &english);
    let in_argentina = players_at(&game, &argentine);

    let game = begun(game, &argentine);

    assert_eq!(last_season_of(&game, &english), Some(2031));
    assert_eq!(last_season_of(&game, &argentine), Some(2032));
    assert_eq!(
        seasons_of_players(&game, |player| in_england.contains(&player.id)),
        BTreeSet::from([2030, 2031])
    );
    assert_eq!(
        seasons_of_players(&game, |player| in_argentina.contains(&player.id)),
        BTreeSet::from(PLAYED)
    );
    assert_no_open_season_is_remembered(&game);
}

/// Given an Argentine career with two past seasons, in a world where the top two of each country's
///       last finished season, Argentina's of 2032 and England's of 2031, are less known than every
///       other club but the winners of the national cups, which count as runners-up
/// When the next continental cup is drawn before either country finishes a season
/// Then its four places go to those top twos
#[test]
fn an_argentine_career_draws_its_first_continental_cup_from_the_season_before_it() {
    let mut game = built(
        world_of(&[("ENG", 16), ("AR", 8)]),
        0,
        StartPhase::SeasonStart,
    );
    generate_past_tables(&mut game, START_YEAR, 2);
    let argentine = club_of(&game, "AR");
    let mut game = begun(game, &argentine);
    let cup_winners: BTreeSet<String> = game
        .competitions
        .iter()
        .filter(|competition| competition.kind == CompetitionType::Cup)
        .filter_map(crate::world_cup::world_cup_champion)
        .collect();
    let mut top_twos = BTreeSet::new();
    for team in &mut game.teams {
        let last = team.history.last().expect("a past");
        let last_finished = if team.football_nation == "AR" {
            2032
        } else {
            2031
        };
        assert_eq!(last.season, last_finished, "{}", team.id);
        team.reputation = if last.league_position <= 2 {
            top_twos.insert(team.id.clone());
            100
        } else if cup_winners.contains(&team.id) {
            50
        } else {
            900
        };
    }
    assert_eq!(top_twos.len(), 4);
    let cup = game
        .competition_by_id("continental-champions-cup")
        .expect("the world has a continental cup");
    assert_eq!(cup.participant_ids.len(), 4);

    let field = crate::end_of_season::field_from_last_finished(&game, cup);

    assert_eq!(BTreeSet::from_iter(field), top_twos);
}

/// Given a world with England's league of twenty and Uruguay's, which opens on 1 March
/// When a career begins at a Uruguayan club
/// Then it opens on 30 January with the club's season of 2033 ahead, and in the middle of England's
///      of 2032: every match from before that day was played, and the rest are still to come
#[test]
fn a_march_league_opens_a_career_in_the_middle_of_englands_season() {
    let game = built(
        world_of(&[("ENG", 20), ("UY", 4)]),
        0,
        StartPhase::SeasonStart,
    );
    let club = club_of(&game, "UY");

    let game = begun(game, &club);

    let opening = game.clock.today().to_iso();
    assert_eq!(opening, "2033-01-30");
    let league_of = |country: &str| {
        game.competitions
            .iter()
            .find(|league| is_ladder_table(league) && league.country_id.as_deref() == Some(country))
            .expect("the country has a league")
    };
    let (english, own) = (league_of("ENG"), league_of("UY"));
    assert_eq!((english.season, own.season), (2032, 2033));
    let first_match = own.fixtures.iter().filter(|f| f.is_competitive());
    assert_eq!(
        first_match.map(|fixture| fixture.date.as_str()).min(),
        Some("2033-03-01")
    );
    let (past, to_come): (Vec<_>, Vec<_>) = english
        .fixtures
        .iter()
        .partition(|fixture| fixture.date < opening);
    assert!(!past.is_empty() && !to_come.is_empty());
    for fixture in past {
        assert_eq!(fixture.status, FixtureStatus::Completed, "{}", fixture.date);
    }
    for fixture in to_come {
        assert_eq!(fixture.status, FixtureStatus::Scheduled, "{}", fixture.date);
    }
}

fn players_at(game: &Game, club: &str) -> BTreeSet<String> {
    game.players
        .iter()
        .filter(|player| player.team_id.as_deref() == Some(club))
        .map(|player| player.id.clone())
        .collect()
}

fn last_season_of(game: &Game, club: &str) -> Option<u32> {
    let team = game.teams.iter().find(|team| team.id == club)?;
    team.history.last().map(|record| record.season)
}

/// No club has a record, and no league awards, of a season its league is still playing.
fn assert_no_open_season_is_remembered(game: &Game) {
    for league in game
        .competitions
        .iter()
        .filter(|competition| is_ladder_table(competition))
    {
        for club in league_member_ids(league) {
            let last = last_season_of(game, club).expect("a past");
            assert!(last < league.season, "{club} of {}: {last}", league.id);
        }
        assert!(
            game.world_history
                .season_awards
                .iter()
                .filter(|awards| awards
                    .competition_id
                    .as_ref()
                    .is_none_or(|id| *id == league.id))
                .all(|awards| awards.season < league.season),
            "{}",
            league.id
        );
    }
}

/// Gives every match of Brazil's leagues a score, and sets the clock to the day after the last.
fn play_out_brazils_leagues(game: &mut Game) {
    let mut last_match_day = String::new();
    for league in game
        .competitions
        .iter_mut()
        .filter(|league| is_ladder_table(league) && league.country_id.as_deref() == Some("BR"))
    {
        for fixture in &mut league.fixtures {
            fixture.status = FixtureStatus::Completed;
            fixture.result = Some(MatchResult {
                home_goals: 1,
                away_goals: 0,
                ..Default::default()
            });
            last_match_day = last_match_day.max(fixture.date.clone());
        }
    }
    let last_match_day = Day::parse_lenient(&last_match_day).expect("Brazil has matches");
    game.clock.current_date = last_match_day.add_days(1).midnight().into();
}

/// Given a world whose author wrote an English player's seasons up to 2032, with minutes, and a
///       career that begins at a Brazilian club, in the middle of England's season of 2032
/// When the first season's end has been processed
/// Then he has the author's seasons exactly as written and one new row, of 2033: none comes twice
#[test]
fn an_authored_career_gets_no_season_twice_after_a_brazilian_start() {
    let mut world = small_world();
    let club = crate::world::strongest_club(&world.teams, "ENG")
        .map(str::to_string)
        .expect("an English club");
    // His club's best player of 22 to 29: he is neither loaned out nor due to retire.
    let player = world
        .players
        .iter_mut()
        .filter(|player| player.team_id.as_ref() == Some(&club))
        .filter(|player| ("2003-07-01".."2011-07-01").contains(&player.date_of_birth.as_str()))
        .max_by_key(|player| player.ovr)
        .expect("a player in his prime");
    let id = player.id.clone();
    let authored: Vec<CareerEntry> = (2030..=2032)
        .map(|season| CareerEntry {
            season,
            team_id: club.clone(),
            team_name: "As the author wrote it".to_string(),
            appearances: 20,
            minutes: Some(1650),
            ..Default::default()
        })
        .collect();
    player.career = authored.clone();
    let game = built(world, 3, StartPhase::SeasonStart);
    let players_club = club_of(&game, "BR");
    let mut game = begun(game, &players_club);
    let player = game.players.iter_mut().find(|player| player.id == id);
    let stats = &mut player.expect("he is still playing").stats;
    stats.appearances += 10;
    stats.minutes_played += 900;
    play_out_brazils_leagues(&mut game);

    advance_to_next_season(&mut game).expect("the player's season is over");

    let player = game.players.iter().find(|player| player.id == id);
    let career = &player.expect("he is still playing").career;
    let seasons: Vec<u32> = career.iter().map(|entry| entry.season).collect();
    assert_eq!(seasons, vec![2030, 2031, 2032, 2033]);
    assert_eq!(career[..3], authored[..]);
}

/// Given a world with three past seasons, whose clubs all have a manager
/// When the player takes an English club
/// Then the manager who made way has left it with those three seasons on his record
#[test]
fn the_previous_manager_of_the_players_club_keeps_his_record() {
    let game = built(small_world(), 3, StartPhase::SeasonStart);
    let club = club_of(&game, "ENG");
    let team = game.teams.iter().find(|team| team.id == club);
    let previous = team
        .and_then(|team| team.manager_id.clone())
        .expect("the club has a manager");

    let game = begun(game, &club);

    let team = game.teams.iter().find(|team| team.id == club);
    let played: u32 = team
        .expect("the club")
        .history
        .iter()
        .map(|record| record.played)
        .sum();
    let manager = game.manager_by_id(&previous).expect("he is still known");
    assert_eq!(manager.team_id, None);
    assert_eq!(manager.career_stats.matches_managed, played);
    let spells: Vec<(&str, bool, u32)> = manager
        .career_history
        .iter()
        .map(|spell| {
            (
                spell.start_date.as_str(),
                spell.end_date.is_some(),
                spell.matches,
            )
        })
        .collect();
    assert_eq!(spells, vec![("2030-07-01", true, played)]);
}

/// Given a world with no past, whose managers were seated on 1 July
/// When a career begins at a Brazilian club, which sets the clock back to 15 December
/// Then no manager took charge after the day the career opens
#[test]
fn no_manager_takes_charge_after_a_brazilian_start_opens() {
    let game = built(small_world(), 0, StartPhase::SeasonStart);
    let club = club_of(&game, "BR");

    let game = begun(game, &club);

    let opening = game.clock.today().to_iso();
    for spell in game
        .managers
        .iter()
        .flat_map(|manager| &manager.career_history)
    {
        assert!(spell.start_date <= opening, "{spell:?}");
    }
}

/// Given a world with three past seasons and a manager its author puts at an English club from
///       1 February 2033, after the day a Brazilian season opens
/// When a career begins at a Brazilian club, which sets the clock back to 15 December
/// Then his spell is as the author dated it, with none of those seasons in it
#[test]
fn an_authored_spell_is_not_moved_by_a_brazilian_start() {
    let mut world = small_world();
    let club = world
        .teams
        .iter()
        .find(|team| team.football_nation == "ENG")
        .map(|team| team.id.clone())
        .expect("an English club");
    let mut authored = Manager::new(
        "authored".to_string(),
        "Sam".to_string(),
        "Author".to_string(),
        "1970-01-01".to_string(),
        "England".to_string(),
    );
    authored.hire(club.clone());
    authored.career_history.push(ManagerCareerEntry::open(
        club.clone(),
        club,
        "2033-02-01".to_string(),
    ));
    world.managers.push(authored);
    let game = built(world, 3, StartPhase::SeasonStart);
    let players_club = club_of(&game, "BR");

    let game = begun(game, &players_club);

    let authored = game.manager_by_id("authored").expect("he is at his club");
    let spells: Vec<(&str, u32)> = authored
        .career_history
        .iter()
        .map(|spell| (spell.start_date.as_str(), spell.matches))
        .collect();
    assert_eq!(spells, vec![("2033-02-01", 0)]);
}

/// Given a world with three past seasons
/// When a career begins at an English club in the middle of its season
/// Then the player alone answers for only the matches left: every other manager was there before the
///      season began
#[test]
fn only_the_player_takes_over_in_the_middle_of_a_season() {
    let game = built(small_world(), 3, StartPhase::MidSeason);
    let club = club_of(&game, "ENG");

    let game = begun(game, &club);

    let contracts: Vec<&str> = game
        .board
        .mandates
        .iter()
        .filter(|mandate| mandate.kind == MandateKind::Remaining)
        .map(|mandate| mandate.club_id.as_str())
        .collect();
    assert_eq!(contracts, vec![club.as_str()]);
}
