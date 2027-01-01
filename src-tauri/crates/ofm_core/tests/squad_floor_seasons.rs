//! A club never runs out of players — proven over seasons, not asserted.
//!
//! These play whole seasons of seeded generated worlds through the real day
//! (`turn::process_day`), with the world's yearly work between them —
//! aging, retirements, every club's youth intake and every AI club rebuilding —
//! and check that ordinary squad management keeps every AI club at the squad
//! floor without the emergency top-up ever firing, and that the world's
//! population holds steady rather than draining.
//!
//! The world is generated from the seed, and the save is given the same seed, so
//! the draws that go through `Game::rng_for` (the youth intake among them) differ
//! from one seed to the next. A run is still not repeatable: generation mints
//! club and player ids with `Uuid::new_v4`, and `rng_for` streams are keyed on
//! them, and parts of the day still draw from ambient randomness. So the proof is
//! a property: it must hold on every seed, on every run of it.

use domain::date::Day;
use domain::manager::Manager;
use domain::player::{Player, Position, SquadRole};
use ofm_core::clock::GameClock;
use ofm_core::game::Game;
use ofm_core::generator::{
    DefinitionSources, WorldGenConfig, generate_world_data_seeded_with,
    repair_opening_youth_academies,
};
use ofm_core::squad_floor::{squad_shortfall, stays_past};
use ofm_core::turn;
use std::collections::HashSet;

const SEEDS: [u64; 3] = [7, 19, 42];
/// Seasons the proof plays: long enough for the academies the generator
/// seeded to have graduated, and the free-agent pool it opened with to have
/// turned over, so that what is left is the intake's doing. Without an intake
/// the world drained by the ninth season.
const SEASONS: u32 = 12;

/// A seeded compact world, the player managing its first club, starting at the
/// season's opening, its clubs playing a league.
fn seeded_world(seed: u64) -> Game {
    let world = generate_world_data_seeded_with(
        seed,
        &WorldGenConfig::compact(),
        &DefinitionSources::embedded_only(),
    );
    let start = Day::from_ymd(2026, 7, 1).unwrap().midnight();
    let mut manager = Manager::new(
        "floor-mgr".to_string(),
        "Floor".to_string(),
        "Manager".to_string(),
        "1980-01-01".to_string(),
        "England".to_string(),
    );
    manager.hire(world.teams[0].id.clone());
    let team_ids: Vec<String> = world.teams.iter().map(|team| team.id.clone()).collect();
    let mut game = Game::new(
        GameClock::new(start),
        manager,
        world.teams,
        world.players,
        world.staff,
        vec![],
    );
    // The save's seed as well as the world's: without it every world would share
    // seed 0, and every draw through `Game::rng_for` the one stream.
    game.seed = seed;
    game.available_staff_market_last_activity_date = Some(start.day().to_iso());
    repair_opening_youth_academies(&mut game);
    game.league = Some(ofm_core::schedule::generate_league(
        "Floor League",
        2026,
        &team_ids,
        start,
    ));
    ofm_core::without_a_club::note_who_is_free(&mut game);
    ofm_core::season_context::refresh_game_context(&mut game);
    game
}

fn ai_clubs(game: &Game) -> Vec<String> {
    game.teams
        .iter()
        .map(|team| team.id.clone())
        .filter(|id| Some(id) != game.manager.team_id.as_ref())
        .collect()
}

/// The world's population at one season's end.
#[derive(Debug)]
struct Census {
    /// Players who have not retired, wherever they are.
    active: usize,
    /// Of those, the ones with no club.
    free_agents: usize,
    /// Senior players at each AI club.
    ai_seniors: Vec<usize>,
    /// Of those, the ones still there once the season's contracts have run out on 30 June. Whoever
    /// replaces a player signs before he leaves, so for a few weeks a club holds them both.
    ai_seniors_staying: Vec<usize>,
    /// Clubs that took no youngster into their academy at this season's end, the
    /// player's club among them.
    without_recruits: Vec<String>,
}

/// The senior players at each AI club that `counts` says to count.
fn seniors_at_each_ai_club(game: &Game, counts: impl Fn(&Player) -> bool) -> Vec<usize> {
    ai_clubs(game)
        .iter()
        .map(|club| {
            game.players
                .iter()
                .filter(|p| !p.retired && p.squad_role == SquadRole::Senior)
                .filter(|p| p.team_id.as_deref() == Some(club.as_str()) && counts(p))
                .count()
        })
        .collect()
}

/// The census at a season's end, `before` being the players there before its
/// turnover ran on `season_end`, and `contracts_end` the day its contracts run out.
fn census(game: &Game, before: &HashSet<String>, season_end: &str, contracts_end: Day) -> Census {
    let active: Vec<_> = game.players.iter().filter(|p| !p.retired).collect();
    let took_someone = |club: &str| {
        game.players.iter().any(|p| {
            !before.contains(&p.id)
                && p.squad_role == SquadRole::Youth
                && p.contract_club_id() == Some(club)
                && p.contract_start() == Some(season_end)
        })
    };
    Census {
        without_recruits: game
            .teams
            .iter()
            .map(|team| team.id.clone())
            .filter(|club| !took_someone(club))
            .collect(),
        active: active.len(),
        free_agents: active.iter().filter(|p| p.team_id.is_none()).count(),
        ai_seniors: seniors_at_each_ai_club(game, |_| true),
        ai_seniors_staying: seniors_at_each_ai_club(game, |p| stays_past(p, contracts_end)),
    }
}

/// Play `years` seasons — every day, then the world's yearly work —
/// and fail on the first AI club found below the floor at a season's end.
/// Returns the census at each season's end.
fn play_seasons(game: &mut Game, years: u32, label: &str) -> Vec<Census> {
    let mut censuses: Vec<Census> = Vec::new();
    for year in 0..years {
        for _ in 0..365 {
            turn::process_day(game);
        }
        let today = game.clock.today();
        let before: HashSet<String> = game.players.iter().map(|p| p.id.clone()).collect();
        ofm_core::end_of_season::run_the_worlds_year(
            game,
            today,
            2026 + year,
            ofm_core::end_of_season::RunAt::SeasonEnd,
        );
        for club in ai_clubs(game) {
            assert!(
                squad_shortfall(game, &club).is_empty(),
                "{label}: {club} below the floor after season {year}: {:?}",
                squad_shortfall(game, &club)
            );
        }
        // Not "the coming 30 June": the first season here ends on 1 July, and a year of contracts
        // would count as about to end.
        let contracts_end = Day::from_ymd(2027 + year as i32, 6, 30).unwrap();
        censuses.push(census(game, &before, &today.to_iso(), contracts_end));
    }
    censuses
}

fn ai_emergencies(game: &Game) -> Vec<&ofm_core::squad_floor::SquadFloorTopUp> {
    let ai = ai_clubs(game);
    game.squad_floor_top_ups
        .iter()
        .filter(|top_up| ai.contains(&top_up.team_id))
        .collect()
}

fn academy_players(game: &Game, team_id: &str, group: Position) -> usize {
    game.players
        .iter()
        .filter(|p| p.team_id.as_deref() == Some(team_id))
        .filter(|p| p.squad_role == SquadRole::Youth)
        .filter(|p| p.position.to_group_position() == group)
        .count()
}

// --- World supply ------------------------------------------------------------

/// Given a generated world, every club has two senior keepers and an academy
/// keeper, and no two of a club's players share a shirt number.
#[test]
fn a_generated_club_opens_with_an_academy_keeper() {
    let game = seeded_world(SEEDS[0]);
    for team in &game.teams {
        let senior_keepers = game
            .players
            .iter()
            .filter(|p| p.team_id.as_deref() == Some(team.id.as_str()))
            .filter(|p| p.squad_role == SquadRole::Senior)
            .filter(|p| p.position.to_group_position() == Position::Goalkeeper)
            .count();
        assert!(
            senior_keepers >= 2,
            "{} has {senior_keepers} senior keepers",
            team.id
        );
        assert!(
            academy_players(&game, &team.id, Position::Goalkeeper) >= 1,
            "{} has no academy keeper",
            team.id
        );
        let mut numbers: Vec<u8> = game
            .players
            .iter()
            .filter(|p| p.team_id.as_deref() == Some(team.id.as_str()))
            .filter_map(|p| p.jersey_number)
            .collect();
        let count = numbers.len();
        numbers.sort_unstable();
        numbers.dedup();
        assert_eq!(numbers.len(), count, "{} has a shirt number twice", team.id);
    }
}

/// Given a generated world of N clubs, it opens with free agents in every
/// position group, keepers included, in proportion to N: no club, no
/// contract, no wage, not retired.
#[test]
fn a_generated_world_opens_with_a_free_agent_pool_keepers_included() {
    let game = seeded_world(SEEDS[0]);
    let clubs = game.teams.len();
    for group in [
        Position::Goalkeeper,
        Position::Defender,
        Position::Midfielder,
        Position::Forward,
    ] {
        let pool: Vec<_> = game
            .players
            .iter()
            .filter(|p| p.team_id.is_none() && p.position.to_group_position() == group)
            .collect();
        assert_eq!(pool.len(), clubs, "{group:?} free agents");
        for agent in pool {
            assert!(!agent.retired);
            assert_eq!(agent.contract_end(), None);
            assert_eq!(agent.wage(), 0);
        }
    }
}

/// Given the generated free agents, when the twelve-season career opens,
/// then each starts waiting on the first day and has waited a week seven days later.
#[test]
fn opening_free_agents_wait_from_the_first_day() {
    let mut game = seeded_world(SEEDS[0]);
    game.clock.advance_days(7);
    let free: Vec<_> = game
        .players
        .iter()
        .filter(|p| p.team_id.is_none())
        .collect();

    assert!(!free.is_empty());
    assert!(
        free.iter()
            .all(|p| p.without_a_club_since() == Some("2026-07-01"))
    );
    assert!(
        free.iter()
            .all(|p| ofm_core::without_a_club::days_without_a_club(p, game.clock.today()) == 7)
    );
}

/// Given the same seed twice, the free-agent pools match in position, age and
/// rating.
#[test]
fn a_seeded_world_opens_with_the_same_pool() {
    let pool = |game: &Game| {
        let mut agents: Vec<(String, String, u8)> = game
            .players
            .iter()
            .filter(|p| p.team_id.is_none())
            .map(|p| (format!("{:?}", p.position), p.date_of_birth.clone(), p.ovr))
            .collect();
        agents.sort();
        agents
    };
    assert_eq!(pool(&seeded_world(SEEDS[1])), pool(&seeded_world(SEEDS[1])));
}

/// Given an AI club's seniors on 1 June, one of them with a contract until 30 June and the others with
///       a year more or two,
/// when the census is taken, then all count among its seniors, and all but the first among those staying.
#[test]
fn a_contract_about_to_end_counts_for_the_floor_and_not_for_the_upper_limit() {
    let mut game = seeded_world(SEEDS[0]);
    game.clock.advance_days(335);
    let club = ai_clubs(&game)[0].clone();
    let mut ends = ["2027-06-30", "2028-06-30"].into_iter();
    let mut seniors = 0;
    for player in &mut game.players {
        if player.team_id.as_deref() == Some(club.as_str())
            && player.squad_role == SquadRole::Senior
        {
            player.stage_contract_end(Some(ends.next().unwrap_or("2029-06-30").to_string()));
            seniors += 1;
        }
    }

    let contracts_end = Day::from_ymd(2027, 6, 30).unwrap();
    let census = census(&game, &HashSet::new(), "2027-06-01", contracts_end);

    assert_eq!(census.ai_seniors[0], seniors);
    assert_eq!(census.ai_seniors_staying[0], seniors - 1);
}

// --- Seasons -----------------------------------------------------------------

/// Given seeded generated worlds, when twelve seasons are played — every day,
/// then the season end's retirements, intake and rebuild — then no AI club is ever
/// found below the floor at a season's end, and the emergency top-up never
/// fires: on every seed, on both runs of it.
#[test]
fn ai_clubs_stay_at_the_floor_for_seasons_without_an_emergency_top_up() {
    for seed in SEEDS {
        for run in 0..2 {
            let label = format!("seed {seed}, run {run}");
            let mut game = seeded_world(seed);
            play_seasons(&mut game, SEASONS, &label);
            assert!(
                ai_emergencies(&game).is_empty(),
                "{label}: emergency top-ups fired: {:?}",
                ai_emergencies(&game)
            );
        }
    }
}

/// Given a world where one AI club has no academy at all, when twelve seasons
/// are played, it keeps to the floor — from the free-agent market until its
/// intake comes through — without an emergency.
#[test]
fn a_club_with_an_empty_academy_keeps_its_floor_through_the_market() {
    let mut game = seeded_world(SEEDS[2]);
    let club = ai_clubs(&game)[0].clone();
    game.players.retain(|p| {
        !(p.team_id.as_deref() == Some(club.as_str()) && p.squad_role == SquadRole::Youth)
    });

    play_seasons(&mut game, SEASONS, "empty academy");

    assert!(
        !game
            .squad_floor_top_ups
            .iter()
            .any(|top_up| top_up.team_id == club),
        "the club with no academy needed an emergency top-up"
    );
}

/// Given a world with no free agents and no academies anywhere, when a season
/// is played, every day still finishes: clubs that cannot be filled play with
/// who they have, and nobody is created for them — the only newcomers are the
/// season end's youth intake, into the academies.
#[test]
fn a_world_with_no_free_agents_and_no_academies_still_finishes_every_day() {
    let mut game = seeded_world(SEEDS[0]);
    game.players
        .retain(|p| p.team_id.is_some() && p.squad_role == SquadRole::Senior);

    for _ in 0..365 {
        turn::process_day(&mut game);
    }
    let before: std::collections::HashSet<String> =
        game.players.iter().map(|p| p.id.clone()).collect();
    // Every academy is empty, so every club takes the intake an empty academy
    // plans for.
    let intake: usize = game
        .teams
        .iter()
        .map(|_| {
            ofm_core::youth_intake::plan_for(std::iter::empty())
                .groups
                .len()
        })
        .sum();
    let today = game.clock.today();
    ofm_core::end_of_season::run_the_worlds_year(
        &mut game,
        today,
        2026,
        ofm_core::end_of_season::RunAt::SeasonEnd,
    );
    for _ in 0..30 {
        turn::process_day(&mut game);
    }

    let newcomers: Vec<_> = game
        .players
        .iter()
        .filter(|p| !before.contains(&p.id))
        .collect();
    assert_eq!(
        newcomers.len(),
        intake,
        "a player was created beyond the intake"
    );
    let season_end = today.to_iso();
    for newcomer in newcomers {
        assert!(
            newcomer.contract_start() == Some(season_end.as_str()) && newcomer.team_id.is_some(),
            "{} was created, and not by the season end's intake",
            newcomer.id
        );
    }
}

/// Given seeded generated worlds, when twelve seasons are played, then the
/// world's population holds steady rather than draining: the number of active
/// players stays within a band of where it started, the free-agent market is
/// never emptied nor flooded, and every AI club's senior squad stays between
/// the floor and a squad a club could actually pick from. The players whose
/// contracts are about to end count for the floor and not for the upper limit
/// (the maintainer's ruling, 1 Jan 2027, #1535).
///
/// The bands are measured, not chosen. Over twelve seeds of this world the active players ran from
/// 432 at the opening to about 480 by the sixth season and 415 by the twelfth, and every AI club kept
/// 18 seniors or more. Without the intake the same world had lost half its players by the eleventh
/// season.
///
/// Free agents may fall to half of one per club because a world of sixteen clubs runs lower than the
/// real one. It opens with four a club, where the world of 440 opens with more than eight: there the
/// national teams are filled up with players who have no club. The fewest measured in twelve seasons
/// were 14 here (0.9 a club) and 974 there (2.2 a club), which `settled_distribution` in the season
/// harness watches.
#[test]
fn the_worlds_population_stays_stable_over_twelve_seasons() {
    for seed in SEEDS {
        let mut game = seeded_world(seed);
        let clubs = game.teams.len();
        let start = game.players.iter().filter(|p| !p.retired).count();
        let label = format!("seed {seed}");
        let censuses = play_seasons(&mut game, SEASONS, &label);
        for (year, census) in censuses.iter().enumerate() {
            println!("{label}, season {year}: {census:?}");
            assert!(
                census.active * 10 >= start * 9 && census.active * 10 <= start * 14,
                "{label}: {} active players after season {year}, from {start}",
                census.active
            );
            assert!(
                census.free_agents * 2 >= clubs && census.free_agents <= clubs * 12,
                "{label}: {} free agents after season {year}, for {clubs} clubs",
                census.free_agents
            );
            for &seniors in &census.ai_seniors {
                assert!(
                    seniors >= ofm_core::squad_floor::MIN_SENIOR_PLAYERS,
                    "{label}: an AI club holds {seniors} seniors after season {year}"
                );
            }
            for &staying in &census.ai_seniors_staying {
                assert!(
                    staying <= 30,
                    "{label}: an AI club holds {staying} seniors after season {year}, without those \
                     whose contracts are about to end"
                );
            }
        }
        assert!(
            ai_emergencies(&game).is_empty(),
            "{label}: emergency top-ups fired: {:?}",
            ai_emergencies(&game)
        );
    }
}

/// Given seeded generated worlds, when twelve seasons are played, then every club,
/// the player's included, takes at least one youngster into its academy at every
/// season's end. A club can always sign its recruits on the youth minimum, so its
/// wage limit never costs it an intake (the maintainer's ruling, 29 Dec 2026, #1694).
#[test]
fn every_club_takes_a_youngster_every_season() {
    for seed in SEEDS {
        let mut game = seeded_world(seed);
        let label = format!("seed {seed}");
        for (year, census) in play_seasons(&mut game, SEASONS, &label).iter().enumerate() {
            assert_eq!(
                census.without_recruits,
                Vec::<String>::new(),
                "{label}: clubs that took no youngster after season {year}"
            );
        }
    }
}
