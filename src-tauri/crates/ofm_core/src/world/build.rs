//! Turning loaded world data into a playable `Game`: the authored competition definitions
//! resolved, the squad floor restored. Competitions get their calendar and nothing more: the matches
//! of a season already under way are played when the career begins
//! ([`begin_career`](crate::career::begin_career)).
//!
//! The Tauri layer and the season harness both build their games here, so a world a player starts
//! and a world a test plays are assembled by the same code.

use domain::league::League;
use domain::manager::Manager;
use domain::stats::StatsState;

use crate::clock::GameClock;
use crate::game::Game;
use crate::generator::{ReputationBasis, WorldData, WorldDataKind};
use crate::turn::missed_days::Progress;

/// How much past a new world is given: the seasons before `start_year`, the last of which are played
/// (`give_the_world_a_past`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PastHistory {
    pub start_year: i32,
    pub depth_years: u32,
}

/// [`build_game_from_world_data`] for a world that came from somewhere (a package or a world
/// file) rather than from the generator: first made ready for a career to open in it, as every
/// imported world is. Staff the author left out are generated, the staff market is refilled and
/// opening cash is floored, aged against the year the clock opens in.
///
/// The one place that preparation is called from, so a package the app starts a career in and a
/// package a test plays are built alike. A generated world goes to [`build_game_from_world_data`].
pub fn build_game_from_imported_world(
    clock: GameClock,
    manager: Manager,
    history: PastHistory,
    world: WorldData,
    reputation_basis: ReputationBasis<'_>,
) -> (Game, StatsState) {
    build_game_from_imported_world_with_progress(
        clock,
        manager,
        history,
        world,
        reputation_basis,
        &mut |_| {},
    )
}

/// [`build_game_from_imported_world`], telling `on_progress` of each day played of the world's past.
pub fn build_game_from_imported_world_with_progress(
    clock: GameClock,
    manager: Manager,
    history: PastHistory,
    mut world: WorldData,
    reputation_basis: ReputationBasis<'_>,
    on_progress: &mut (dyn FnMut(Progress) + Send),
) -> (Game, StatsState) {
    let opening_year = u32::try_from(clock.start_date.day().year())
        .unwrap_or_else(|_| crate::generator::default_opening_year());
    crate::generator::normalize_imported_world_for_career_start(&mut world, opening_year);
    build_game_from_world_data_with_progress(
        clock,
        manager,
        history,
        world,
        reputation_basis,
        on_progress,
    )
}

/// Builds the game for `world`, resolving its competition definitions with clubs ranked by
/// `reputation_basis`.
pub fn build_game_from_world_data(
    clock: GameClock,
    manager: Manager,
    history: PastHistory,
    world: WorldData,
    reputation_basis: ReputationBasis<'_>,
) -> (Game, StatsState) {
    build_game_from_world_data_with_progress(
        clock,
        manager,
        history,
        world,
        reputation_basis,
        &mut |_| {},
    )
}

/// [`build_game_from_world_data`], telling `on_progress` of each day played of the world's past.
pub fn build_game_from_world_data_with_progress(
    clock: GameClock,
    manager: Manager,
    history: PastHistory,
    world: WorldData,
    reputation_basis: ReputationBasis<'_>,
    on_progress: &mut (dyn FnMut(Progress) + Send),
) -> (Game, StatsState) {
    let starts_a_season = world.metadata.kind == WorldDataKind::RosterBaseline;
    let (mut game, stats) = assemble_world(clock, manager, world, reputation_basis);
    // Squad repair needs to know which clubs play today.
    crate::squad_floor::repair_squads_on_load(&mut game);
    if starts_a_season {
        // Whatever past the world is given, so that the game that follows does not depend on it.
        crate::world::seating::seat_managers(&mut game);
        // Last: the past is played by the leagues, squads and managers that are there.
        crate::history::give_the_world_a_past(
            &mut game,
            history.start_year,
            history.depth_years,
            on_progress,
        );
    }
    // An export can carry stint ids that this board will issue again, so the managers already in
    // post get fresh ones. The reconcile comes after, so that the stints opened here are held to
    // "never after today" too.
    crate::board_state::forget_career_stint_ids(&mut game);
    crate::board_state::open_missing_stints(&mut game);
    crate::board_state::reconcile_open_stints(&mut game);
    crate::board_expectations::issue_missing_forecasts(&mut game);
    crate::board_expectations::issue_opening_mandates(&mut game);
    (game, stats)
}

fn assemble_world(
    clock: GameClock,
    manager: Manager,
    world: WorldData,
    reputation_basis: ReputationBasis<'_>,
) -> (Game, StatsState) {
    let defined_competitions: Vec<League> = world
        .competition_definitions
        .as_ref()
        .map(|file| {
            crate::generator::resolve_definitions_ranked(
                file,
                &world,
                reputation_basis,
                crate::world::preseason_league_year(&clock),
                clock.start_date.day(),
            )
        })
        .unwrap_or_default();

    let mut game = Game::new(
        clock,
        manager,
        world.teams,
        world.players,
        world.staff,
        vec![],
    );
    // A career begun by this build owns no browser library of tactics; unmarked, it would copy in
    // the library of another career begun the same year (same manager id and start date).
    game.legacy_tactics_imported = true;
    game.seed = world
        .generation_seed
        .unwrap_or_else(crate::seed::fresh_seed);
    // In place before the caller seats a roster-baseline world's managers: a new one must not take
    // the id of someone in the archive. An exported world is seeded later, in bootstrap, which also
    // asks the archive whether a club has had a manager.
    game.retired_managers = world.retired_managers;
    game.retired_players = world.retired_players;
    // A world exported before retirees had an archive still carries them among its players. Every
    // route from a world to a game goes through here, so this is where they leave the roster:
    // after the world's own archive is in (one it already holds is not archived twice), and before
    // the squad floor, the national squads or the awards can take them for live players.
    crate::retirees::archive_legacy_retirees(&mut game);
    if game
        .staff
        .iter()
        .any(|staff_member| staff_member.team_id.is_none())
    {
        game.available_staff_market_last_activity_date = Some(game.clock.today().to_iso());
    }
    crate::generator::repair_opening_youth_academies(&mut game);

    // Authored definitions take precedence over both the snapshot's stored
    // competitions and the auto-built foundations.
    game.competitions = if defined_competitions.is_empty() {
        world.competitions
    } else {
        defined_competitions
    };

    // Managers, rivalries and awards an author wrote, or the ones an exported world lived.
    game.managers.extend(
        world
            .managers
            .into_iter()
            .filter(|existing_manager| existing_manager.id != game.manager.id),
    );
    game.world_history = world.world_history;
    game.extra_translations = world.extra_translations;
    match world.metadata.kind {
        WorldDataKind::HistoricalSnapshot => {
            game.national_teams = world.national_teams;
            game.followed_region_ids = world.default_followed_regions;
            game.followed_competition_ids = world.default_followed_competitions;
            game.league = world.league;
            game.promote_legacy_league();
            game.news = world.news;
            crate::world::foundations::ensure_snapshot_foundations(&mut game);
            crate::season_context::refresh_game_context(&mut game);
            (game, world.stats)
        }
        WorldDataKind::RosterBaseline => {
            super::foundations::ensure_roster_foundations(
                &mut game,
                &world.default_followed_regions,
                &world.default_followed_competitions,
            );
            (game, StatsState::default())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::career::{CareerScope, begin_career};
    use crate::generator::{DefinitionSources, WorldGenConfig, generate_world_data_seeded_with};
    use crate::world::start_date_for_year;
    use domain::date::Day;

    fn manager() -> Manager {
        Manager::new(
            "mgr".to_string(),
            "Alex".to_string(),
            "Manager".to_string(),
            "1980-01-01".to_string(),
            "England".to_string(),
        )
    }

    fn competition<'a>(game: &'a Game, id: &str) -> &'a League {
        game.competition_by_id(id)
            .unwrap_or_else(|| panic!("missing {id}"))
    }

    fn package_game(year: i32, regions: &[&str], competitions: &[&str]) -> Game {
        use crate::generator::{
            WorldPackage, authored_reputations, build_world_from_package_seeded,
        };
        use serde_json::json;

        let mut package = WorldPackage::default();
        package.meta = Some(
            serde_json::from_value(json!({
                "id": "package-a", "name": "Package A", "version": "1.0.0", "license": "CC0-1.0",
                "defaultFollowedRegions": regions,
                "defaultFollowedCompetitions": competitions
            }))
            .unwrap(),
        );
        for (id, country, region) in [
            ("home", "ENG", "europe"),
            ("east", "JP", "asia"),
            ("west", "KR", "asia"),
            ("south", "NG", "africa"),
        ] {
            let clubs = [format!("{id}-a"), format!("{id}-b")];
            for club in &clubs {
                package.teams.push(
                    serde_json::from_value(json!({
                        "id": club, "name": club, "country": country, "city": club,
                        "colors": {"primary": "#112233", "secondary": "#ffffff"}
                    }))
                    .unwrap(),
                );
            }
            package.competitions.push(
                serde_json::from_value(json!({
                    "id": id, "name": id, "type": "League", "scope": "Domestic",
                    "countryId": country, "regionId": region, "format": {"kind": "LeagueTable"},
                    "participants": {"explicit": clubs}
                }))
                .unwrap(),
            );
        }
        package.competitions.push(
            serde_json::from_value(json!({
                "id": "cup", "name": "Cup A", "type": "Cup", "scope": "Domestic",
                "countryId": "ENG", "regionId": "europe", "format": {"kind": "Knockout"},
                "participants": {"explicit": ["home-a", "home-b"]}
            }))
            .unwrap(),
        );
        package.competitions.push(
            serde_json::from_value(json!({
                "id": "absent", "name": "Cup B", "type": "Cup", "scope": "Domestic",
                "countryId": "BR", "regionId": "south-america", "format": {"kind": "Knockout"},
                "participants": {"selector": {"kind": "allInCountry", "country": "BR"}}
            }))
            .unwrap(),
        );
        let errors = crate::generator::validate_package(&package);
        assert!(errors.is_empty(), "{errors:?}");
        let world = build_world_from_package_seeded(
            7,
            &package,
            Some(u32::try_from(year).unwrap()),
            &DefinitionSources::embedded_only(),
        )
        .unwrap();
        build_game_from_imported_world(
            GameClock::new(start_date_for_year(year).unwrap()),
            manager(),
            PastHistory {
                start_year: year,
                depth_years: 0,
            },
            world,
            ReputationBasis::Authored(&authored_reputations(&package)),
        )
        .0
    }

    fn choose_home(mut game: Game, scope: CareerScope) -> Game {
        begin_career(&mut game, "home-a", scope, StatsState::default()).unwrap();
        game
    }

    fn assert_following(game: &Game, regions: &[&str], competitions: &[&str]) {
        assert_eq!(game.followed_region_ids, regions);
        let mut ids = game.followed_competition_ids.clone();
        ids.sort();
        assert_eq!(ids, competitions);
        for league in &game.competitions {
            assert_eq!(
                game.follows_competition(league),
                competitions.contains(&league.id.as_str()),
                "{}",
                league.id
            );
        }
    }

    /// Given one suggested league, when a club elsewhere is chosen, then only that league,
    /// the club's league and cup and their regions are followed.
    #[test]
    fn a_suggested_league_joins_the_clubs_own_competitions() {
        let game = package_game(2031, &[], &["east"]);
        assert_following(&game, &["asia"], &["east"]);
        let game = choose_home(game, CareerScope::default());
        assert_following(&game, &["asia", "europe"], &["cup", "east", "home"]);
    }

    /// Given no suggestions, when a club is chosen, then every competition stays followed.
    #[test]
    fn a_package_without_suggestions_follows_everything() {
        let game = package_game(2031, &[], &[]);
        let regions = ["africa", "asia", "europe"];
        let competitions = ["cup", "east", "home", "south", "west"];
        assert_following(&game, &regions, &competitions);
        assert_following(
            &choose_home(game, CareerScope::default()),
            &regions,
            &competitions,
        );
    }

    /// Given only a region, when a club is chosen, then both leagues there join the club's own.
    #[test]
    fn a_suggested_region_includes_its_leagues() {
        let game = package_game(2031, &["asia"], &[]);
        assert_following(&game, &["asia"], &["east", "west"]);
        let game = choose_home(game, CareerScope::default());
        assert_following(&game, &["asia", "europe"], &["cup", "east", "home", "west"]);
    }

    /// Given a region and a league elsewhere, when a club is chosen, then the league brings
    /// its region without adding either region's other leagues.
    #[test]
    fn an_explicit_league_list_limits_which_leagues_are_followed() {
        let game = package_game(2031, &["africa", "south-america"], &["east", "absent"]);
        assert_following(&game, &["africa", "asia"], &["east"]);
        let game = choose_home(game, CareerScope::default());
        assert_following(
            &game,
            &["africa", "asia", "europe"],
            &["cup", "east", "home"],
        );
    }

    /// Given only the ids of a skipped cup and its region, when a club is chosen, then both lists count as empty.
    #[test]
    fn unknown_suggestions_leave_everything_followed() {
        let game = package_game(2031, &["south-america"], &["absent"]);
        let game = choose_home(game, CareerScope::default());
        assert_following(
            &game,
            &["africa", "asia", "europe"],
            &["cup", "east", "home", "south", "west"],
        );
    }

    /// Given a cup with no entrants, when a club is chosen, then the valid region still applies.
    #[test]
    fn an_unknown_league_does_not_cancel_a_region_suggestion() {
        let game = package_game(2031, &["asia"], &["absent"]);
        let game = choose_home(game, CareerScope::default());
        assert_following(&game, &["asia", "europe"], &["cup", "east", "home", "west"]);
    }

    /// Given a region with no competitions, when a club is chosen, then the named league remains visible.
    #[test]
    fn an_unknown_region_does_not_hide_a_suggested_league() {
        let game = package_game(2031, &["south-america"], &["east"]);
        let game = choose_home(game, CareerScope::default());
        assert_following(&game, &["asia", "europe"], &["cup", "east", "home"]);
    }

    /// Given a suggested league, when the player picks another, then their choice replaces it.
    #[test]
    fn the_players_picks_replace_the_suggestions() {
        let game = package_game(2031, &["asia"], &["east"]);
        let game = choose_home(
            game,
            CareerScope {
                regions: Some(vec!["africa".into()]),
                competitions: Some(vec!["south".into()]),
            },
        );
        assert_following(&game, &["africa", "europe"], &["cup", "home", "south"]);
    }

    /// Given a world that places the club in its own region, when the club is chosen,
    /// then the career follows that region without adding the usual one for its country.
    #[test]
    fn the_clubs_region_comes_from_the_world() {
        let mut game = package_game(2031, &[], &["east"]);
        for id in ["home", "cup"] {
            game.competition_by_id_mut(id).unwrap().region_id = Some("north".into());
        }
        let game = choose_home(game, CareerScope::default());
        assert_following(&game, &["asia", "north"], &["cup", "east", "home"]);
    }

    /// Given a continental cup with a separate required region, when it is chosen,
    /// then both regions are followed even with the home region already on.
    #[test]
    fn a_continental_cup_needs_its_own_region_as_well_as_its_feeders() {
        let mut game = package_game(2031, &[], &["east"]);
        let cup = game.competition_by_id_mut("cup").unwrap();
        cup.scope = domain::league::CompetitionScope::Continental;
        cup.country_id = None;
        cup.region_id = Some("africa".into());
        cup.required_region_ids = vec!["asia".into()];
        let game = choose_home(
            game,
            CareerScope {
                regions: Some(vec!["europe".into()]),
                competitions: Some(vec![]),
            },
        );
        assert_following(&game, &["africa", "asia", "europe"], &["cup", "home"]);
    }

    /// Given a suggestion, when the player clears both lists, then only the club's own remain.
    #[test]
    fn clearing_the_boxes_does_not_restore_suggestions() {
        let game = package_game(2031, &["asia"], &["east"]);
        let game = choose_home(
            game,
            CareerScope {
                regions: Some(vec![]),
                competitions: Some(vec![]),
            },
        );
        assert_following(&game, &["europe"], &["cup", "home"]);
    }

    /// Given a World Cup summer, when a club is chosen, then the published cup stays followed.
    #[test]
    fn the_world_cup_joins_a_packages_suggestions() {
        let game = choose_home(package_game(2030, &[], &["east"]), CareerScope::default());
        let cup = game
            .competitions
            .iter()
            .find(|c| crate::world_cup::is_world_cup_competition(c))
            .unwrap();
        assert!(game.follows_competition(cup));
        assert!(game.follows_competition(competition(&game, "east")));
        assert!(!game.follows_competition(competition(&game, "west")));
    }

    /// Given a career following one other league, when the club joins a later continental cup,
    /// then that cup and its region join the existing choices.
    #[test]
    fn a_later_cup_still_follows_the_club() {
        let mut game = choose_home(package_game(2031, &[], &["east"]), CareerScope::default());
        let mut cup = competition(&game, "cup").clone();
        cup.id = "later".into();
        cup.scope = domain::league::CompetitionScope::Continental;
        cup.country_id = None;
        cup.region_id = Some("africa".into());
        game.competitions.push(cup);
        crate::end_of_season::refresh_user_competition_scope(&mut game);
        assert_following(
            &game,
            &["asia", "europe", "africa"],
            &["cup", "east", "home", "later"],
        );
    }

    /// Given the same world with matches due, when one manager follows more leagues,
    /// then all dates, results and tables agree, including a league only one follows.
    #[test]
    fn following_more_leagues_changes_no_match_table_or_date() {
        let mut world = package_game(2031, &[], &["east"]);
        world.clock.advance_days(60);
        let limited = choose_home(world.clone(), CareerScope::default());
        let all = choose_home(
            world,
            CareerScope {
                regions: Some(vec![]),
                competitions: Some(
                    ["home", "cup", "east", "west", "south"]
                        .map(String::from)
                        .to_vec(),
                ),
            },
        );
        let west = competition(&limited, "west");
        assert!(!limited.follows_competition(west));
        assert!(all.follows_competition(competition(&all, "west")));
        assert!(west.standings.iter().any(|row| row.played > 0));
        assert_eq!(limited.clock.now(), all.clock.now());
        assert_eq!(limited.competitions.len(), all.competitions.len());
        for league in &limited.competitions {
            let other = competition(&all, &league.id);
            assert_eq!(
                serde_json::to_value(&league.fixtures).unwrap(),
                serde_json::to_value(&other.fixtures).unwrap()
            );
            assert_eq!(
                serde_json::to_value(&league.standings).unwrap(),
                serde_json::to_value(&other.standings).unwrap()
            );
        }
    }

    /// Given a package that asks for three meetings in an Argentine or Colombian Apertura,
    /// When the imported world becomes a game,
    /// Then its calendar and every pair of clubs keep all three meetings.
    #[test]
    fn a_package_keeps_its_own_number_of_meetings_in_a_half_season() {
        use crate::generator::{
            WorldPackage, authored_reputations, build_world_from_package_seeded,
        };
        use serde_json::json;

        for country in ["AR", "CO"] {
            let mut package = WorldPackage::default();
            for club in ["a", "b", "c", "d"] {
                package.teams.push(
                    serde_json::from_value(json!({
                        "id": club, "name": club, "country": country, "city": club,
                        "colors": {"primary": "#112233", "secondary": "#ffffff"}
                    }))
                    .unwrap(),
                );
            }
            let id = format!("{}-d1-apertura", country.to_lowercase());
            package.competitions.push(
                serde_json::from_value(json!({
                    "id": id, "name": "Apertura", "type": "League", "scope": "Domestic",
                    "countryId": country, "format": {"kind": "LeagueTable", "legs": 3},
                    "participants": {"explicit": ["a", "b", "c", "d"]},
                    "seasonStartMonth": 2, "seasonStartDay": 1,
                    "calendar": {"division": {"familyId": "league", "tier": 1, "phase": "opening"},
                                 "windowEnd": {"month": 6, "day": 30}}
                }))
                .unwrap(),
            );
            let world = build_world_from_package_seeded(
                5,
                &package,
                Some(2033),
                &DefinitionSources::embedded_only(),
            )
            .unwrap();
            let (game, _) = build_game_from_imported_world(
                GameClock::new(start_date_for_year(2033).unwrap()),
                manager(),
                PastHistory {
                    start_year: 2033,
                    depth_years: 0,
                },
                world,
                ReputationBasis::Authored(&authored_reputations(&package)),
            );

            let half = competition(&game, &id);
            assert_eq!(crate::schedule::league_table_legs(half), 3);
            assert_meetings(half, 4, 3);
        }
    }

    fn assert_meetings(table: &League, clubs: usize, meetings: usize) {
        let mut pairs = std::collections::BTreeMap::new();
        let members: std::collections::BTreeSet<_> = table.participant_ids.iter().collect();
        assert_eq!(members.len(), clubs);
        for fixture in table
            .fixtures
            .iter()
            .filter(|f| f.counts_for_league_standings())
        {
            let mut pair = [&fixture.home_team_id, &fixture.away_team_id];
            pair.sort();
            assert_ne!(pair[0], pair[1]);
            assert!(pair.iter().all(|club| members.contains(club)));
            *pairs.entry(pair).or_insert(0usize) += 1;
        }
        assert_eq!(pairs.len(), clubs * (clubs - 1) / 2, "{}", table.id);
        for (pair, count) in pairs {
            assert_eq!(count, meetings, "{} {pair:?}", table.id);
        }
    }

    fn split_world(country: &str, year: i32, clubs: usize) -> Game {
        let sources = DefinitionSources::embedded_only();
        let mut config = WorldGenConfig::standard_from(&sources);
        // Colombia has a calendar but no shipped club pool. Portugal supplies the
        // other region needed for the continental cup to draw a field.
        config
            .nations
            .retain(|nation| matches!(nation.code.as_str(), "AR" | "PT"));
        let south = config
            .nations
            .iter_mut()
            .find(|nation| nation.code == "AR")
            .unwrap();
        south.code = country.into();
        config.opening_year = Some(year as u32);
        config.clubs_per_division = clubs;
        let world = generate_world_data_seeded_with(5, &config, &sources);
        let (game, _) = build_game_from_world_data(
            GameClock::new(start_date_for_year(year).unwrap()),
            manager(),
            PastHistory {
                start_year: year,
                depth_years: 0,
            },
            world,
            ReputationBasis::Stored,
        );
        game
    }

    fn halves<'a>(game: &'a Game, country: &str) -> [&'a League; 2] {
        let code = country.to_lowercase();
        ["apertura", "clausura"].map(|phase| competition(game, &format!("{code}-d1-{phase}")))
    }

    /// Given a new Argentine or Colombian division,
    /// When the world builds its two league tables,
    /// Then every pair plays once in each half and each table has 19 rounds.
    #[test]
    fn every_pair_meets_once_in_each_generated_half() {
        for country in ["AR", "CO"] {
            let game = split_world(country, 2033, 20);
            for half in halves(&game, country) {
                assert_meetings(half, 20, 1);
                assert_eq!(crate::schedule::league_table_legs(half), 1);
                assert!(crate::end_of_season::has_full_schedule(half));
                assert_eq!(half.fixtures.iter().map(|f| f.matchday).max(), Some(19));
            }
            assert_meetings(competition(&game, "pt-d1"), 20, 2);
        }
    }

    fn assert_windows(game: &Game, country: &str, year: i32) {
        let date = |y, m, d| Day::from_ymd(y, m, d).unwrap();
        let [opening, closing] = halves(game, country);
        let dates = |half: &League, first: Day, last: Day| {
            let end = half.calendar.as_ref().unwrap().season.window_end.unwrap();
            assert_eq!((end.month, end.day), (last.month() as u8, last.day() as u8));
            assert_eq!(
                (half.season_start_month, half.season_start_day),
                (first.month() as u8, first.day() as u8)
            );
            let mut played = Vec::new();
            for fixture in half
                .fixtures
                .iter()
                .filter(|f| f.counts_for_league_standings())
            {
                let day = Day::parse_lenient(&fixture.date).unwrap();
                assert!(
                    (first..=last).contains(&day),
                    "{} on {day} outside {first} to {last}",
                    half.id
                );
                played.push(day);
            }
            played
        };
        let early = dates(opening, date(year, 2, 1), date(year, 6, 30));
        let late = dates(closing, date(year, 7, 1), date(year + 1, 1, 31));
        assert!(early.iter().max().unwrap() < late.iter().min().unwrap());
    }

    fn check_local_start(game: &mut Game, country: &str, year: i32) {
        let club = crate::world::strongest_club(&game.teams, country)
            .unwrap()
            .to_owned();
        crate::career::date_opening_contracts(game, Some(&club));
        assert_eq!(game.clock.today().month(), 1);
        for id in [
            format!("{}-cup", country.to_lowercase()),
            "continental-champions-cup".into(),
        ] {
            let cup = competition(game, &id);
            assert!(cup.participant_ids.contains(&club));
            assert!(!cup.fixtures.is_empty());
        }
        let today = game.clock.today();
        let blackout = crate::national_team::international_blackout_around(game, today);
        assert!(!blackout.is_empty());
        for half in halves(game, country) {
            for fixture in half
                .fixtures
                .iter()
                .filter(|f| f.counts_for_league_standings())
            {
                let day = Day::parse_strict(&fixture.date).unwrap();
                assert!(!blackout.contains(&day), "{} on {day:?}", half.id);
            }
        }
        assert_windows(game, country, year);
    }

    /// Given both cups and international dates in a new Argentine or Colombian world,
    /// When the calendar is settled at world creation and again for a local career,
    /// Then each half stays within its own dates, including in a World Cup summer.
    #[test]
    fn the_generated_halves_finish_inside_their_separate_windows() {
        for country in ["AR", "CO"] {
            for year in [2033, 2034] {
                let mut game = split_world(country, year, 20);
                assert_windows(&game, country, year);
                if year == 2034 {
                    assert!(
                        game.competitions
                            .iter()
                            .any(crate::world_cup::is_world_cup_finals)
                    );
                }
                check_local_start(&mut game, country, year);
            }
        }
    }

    /// Given a division with a bye each round or the largest tail folded into a division,
    /// When the generator schedules both halves,
    /// Then the bye costs a round and every game still fits in its half.
    #[test]
    fn odd_divisions_fit_their_bye_rounds_inside_both_windows() {
        for (country, clubs) in [("AR", 21), ("CO", 29)] {
            let mut game = split_world(country, 2033, clubs);
            for half in halves(&game, country) {
                assert_meetings(half, clubs, 1);
                assert_eq!(
                    half.fixtures.iter().map(|f| f.matchday).max(),
                    Some(clubs as u32)
                );
            }
            assert_windows(&game, country, 2033);
            check_local_start(&mut game, country, 2033);
        }
    }

    /// Given a split season where gate money goes to the home club,
    /// When both halves are scheduled,
    /// Then every club hosts nine or ten games per half and every visitor hosts the return.
    #[test]
    fn the_two_halves_share_home_matches_evenly() {
        for country in ["AR", "CO"] {
            let game = split_world(country, 2033, 20);
            let [opening, closing] = halves(&game, country);
            for half in [opening, closing] {
                for club in &half.participant_ids {
                    let homes = half
                        .fixtures
                        .iter()
                        .filter(|f| f.counts_for_league_standings() && &f.home_team_id == club)
                        .count();
                    assert!(
                        (9..=10).contains(&homes),
                        "{club} hosts {homes} in {}",
                        half.id
                    );
                }
            }
            for first in opening
                .fixtures
                .iter()
                .filter(|f| f.counts_for_league_standings())
            {
                assert!(
                    closing
                        .fixtures
                        .iter()
                        .any(|f| f.counts_for_league_standings()
                            && f.home_team_id == first.away_team_id
                            && f.away_team_id == first.home_team_id)
                );
            }
        }
    }

    /// Given a world generated from a seed,
    /// When a game is built from it,
    /// Then the game carries the seed, every club and player, a competition structure, and the
    ///      past seasons it was asked for.
    #[test]
    fn a_seeded_world_becomes_a_game_with_its_seed_competitions_and_history() {
        let sources = DefinitionSources::embedded_only();
        let world = generate_world_data_seeded_with(5, &WorldGenConfig::compact(), &sources);
        let (clubs, players) = (world.teams.len(), world.players.len());
        let clock = GameClock::new(start_date_for_year(2033).unwrap());
        let history = PastHistory {
            start_year: 2033,
            depth_years: 2,
        };

        let (game, _) =
            build_game_from_world_data(clock, manager(), history, world, ReputationBasis::Stored);

        assert_eq!(game.seed, 5);
        assert_eq!(game.teams.len(), clubs);
        assert!(game.players.len() >= players);
        assert!(!game.competitions.is_empty());
        assert!(game.teams.iter().all(|team| team.history.len() == 2));
    }

    /// Given a world file without results whose first club has a row for 2032 and an old, mild rival
    /// When a game is built from it for 2033 with two past seasons
    /// Then its league has that row alone for 2032, and the rivalry is as the file has it
    #[test]
    fn a_world_file_keeps_the_past_its_author_wrote() {
        let sources = DefinitionSources::embedded_only();
        let mut world = generate_world_data_seeded_with(5, &WorldGenConfig::compact(), &sources);
        let (club, rival) = (world.teams[0].id.clone(), world.teams[1].id.clone());
        let authored = domain::team::TeamSeasonRecord {
            season: 2032,
            league_position: 1,
            played: 6,
            won: 6,
            drawn: 0,
            lost: 0,
            goals_for: 30,
            goals_against: 0,
            competition_id: String::new(),
        };
        world.teams[0].history.push(authored.clone());
        world
            .world_history
            .upsert_rivalry(club.clone(), rival, 10, Some(1950));
        let rivalry = world.world_history.rivalries[0].clone();
        let clock = GameClock::new(start_date_for_year(2033).unwrap());
        let history = PastHistory {
            start_year: 2033,
            depth_years: 2,
        };

        let (game, _) =
            build_game_from_world_data(clock, manager(), history, world, ReputationBasis::Stored);

        let league = game
            .competitions
            .iter()
            .filter(|competition| crate::world::ladder::is_ladder_table(competition))
            .map(crate::slices::teams::league_member_ids)
            .find(|clubs| clubs.contains(&club.as_str()))
            .expect("the club's league");
        let rows_of_2032: Vec<_> = game
            .teams
            .iter()
            .filter(|team| league.contains(&team.id.as_str()))
            .flat_map(|team| &team.history)
            .filter(|row| row.season == 2032)
            .collect();
        assert_eq!(rows_of_2032, vec![&authored]);
        assert!(game.world_history.rivalries.contains(&rivalry));
    }

    /// Given a generated world that is given no past
    /// When a game is built from it
    /// Then every club has a manager all the same, so a past changes nothing about who is in post
    #[test]
    fn a_world_with_no_past_has_a_manager_at_every_club() {
        let game = split_world("AR", 2033, 4);

        for team in &game.teams {
            let in_post = game
                .managers
                .iter()
                .find(|manager| Some(&manager.id) == team.manager_id.as_ref())
                .unwrap_or_else(|| panic!("{} has no manager", team.id));
            assert_eq!(in_post.team_id.as_deref(), Some(team.id.as_str()));
        }
    }

    /// Given a world file without results that puts its own manager at the first club, and leaves the
    ///       club's side of it out
    /// When a game is built from it
    /// Then that manager has the club, not an invented one
    #[test]
    fn a_world_file_keeps_its_own_managers() {
        let sources = DefinitionSources::embedded_only();
        let mut world = generate_world_data_seeded_with(5, &WorldGenConfig::compact(), &sources);
        let club = world.teams[0].id.clone();
        let mut authored = Manager::new(
            "authored".into(),
            "Sam".into(),
            "Author".into(),
            "1970-01-01".into(),
            "England".into(),
        );
        authored.hire(club.clone());
        world.managers.push(authored);
        let clock = GameClock::new(start_date_for_year(2033).unwrap());
        let history = PastHistory {
            start_year: 2033,
            depth_years: 0,
        };

        let (game, _) =
            build_game_from_world_data(clock, manager(), history, world, ReputationBasis::Stored);

        let at_the_club: Vec<&str> = game
            .managers
            .iter()
            .filter(|manager| manager.team_id.as_deref() == Some(club.as_str()))
            .map(|manager| manager.id.as_str())
            .collect();
        assert_eq!(at_the_club, vec!["authored"]);
        assert_eq!(game.teams[0].manager_id.as_deref(), Some("authored"));
    }

    /// Given a saved world (a historical snapshot) whose first club has had its manager since
    ///       1 July 2024
    /// When a game is built from it
    /// Then the board has his stint at that club from that day, named by his career entry
    #[test]
    fn a_world_built_with_a_manager_in_post_gives_the_board_his_stint() {
        let sources = DefinitionSources::embedded_only();
        let mut world = generate_world_data_seeded_with(5, &WorldGenConfig::compact(), &sources);
        world.metadata.kind = crate::generator::WorldDataKind::HistoricalSnapshot;
        world.competition_definitions = None;
        let club_id = world.teams[0].id.clone();
        let mut in_post = Manager::new(
            "snapshot-mgr".into(),
            "Sam".into(),
            "Snap".into(),
            "1970-01-01".into(),
            "England".into(),
        );
        in_post.hire(club_id.clone());
        in_post
            .career_history
            .push(domain::manager::ManagerCareerEntry::open(
                club_id.clone(),
                world.teams[0].name.clone(),
                "2024-07-01".into(),
            ));
        world.teams[0].manager_id = Some(in_post.id.clone());
        world.managers.push(in_post);
        let clock = GameClock::new(start_date_for_year(2026).unwrap());
        let history = PastHistory {
            start_year: 2026,
            depth_years: 0,
        };

        let (game, _) =
            build_game_from_world_data(clock, manager(), history, world, ReputationBasis::Stored);

        let stint = game
            .board
            .stints
            .iter()
            .find(|stint| stint.manager_id == "snapshot-mgr" && stint.club_id == club_id)
            .expect("a stint for the manager in post");
        assert_eq!(stint.started_on, "2024-07-01");
        let entry = game
            .managers
            .iter()
            .find(|m| m.id == "snapshot-mgr")
            .and_then(|m| m.current_stint(&club_id))
            .expect("his career entry there");
        assert_eq!(entry.stint_id, Some(stint.id));
    }

    /// Given a saved world (a historical snapshot) whose first club's manager is in post with no
    ///       career entry to say since when
    /// When a game is built from it
    /// Then his stint is past the dismissal grace: the world opened with him in charge, and the
    ///      grace is for an appointment
    #[test]
    fn a_world_built_with_an_incumbent_and_no_career_entry_has_him_past_the_grace() {
        let sources = DefinitionSources::embedded_only();
        let mut world = generate_world_data_seeded_with(5, &WorldGenConfig::compact(), &sources);
        world.metadata.kind = crate::generator::WorldDataKind::HistoricalSnapshot;
        world.competition_definitions = None;
        let club_id = world.teams[0].id.clone();
        let mut in_post = Manager::new(
            "undated-mgr".into(),
            "Un".into(),
            "Dated".into(),
            "1970-01-01".into(),
            "England".into(),
        );
        in_post.hire(club_id.clone());
        in_post.career_history.clear();
        world.teams[0].manager_id = Some(in_post.id.clone());
        world.managers.push(in_post);
        let clock = GameClock::new(start_date_for_year(2026).unwrap());
        let history = PastHistory {
            start_year: 2026,
            depth_years: 0,
        };

        let (game, _) =
            build_game_from_world_data(clock, manager(), history, world, ReputationBasis::Stored);

        let stint = game
            .board
            .stints
            .iter()
            .find(|stint| stint.manager_id == "undated-mgr" && stint.club_id == club_id)
            .expect("a stint for the manager in post");
        assert_eq!(stint.league_matches_judged, None);
    }

    /// Given a saved world whose first club's manager has a spell dated 1 March 2027, after the
    ///       day the game opens on (1 July 2026), and no stint
    /// When a game is built from it
    /// Then his stint starts no later than the day the game opens on
    #[test]
    fn a_world_built_with_a_spell_dated_ahead_starts_no_stint_after_today() {
        let sources = DefinitionSources::embedded_only();
        let mut world = generate_world_data_seeded_with(5, &WorldGenConfig::compact(), &sources);
        world.metadata.kind = crate::generator::WorldDataKind::HistoricalSnapshot;
        world.competition_definitions = None;
        let club_id = world.teams[0].id.clone();
        let mut in_post = Manager::new(
            "early-mgr".into(),
            "Ear".into(),
            "Ly".into(),
            "1970-01-01".into(),
            "England".into(),
        );
        in_post.hire(club_id.clone());
        in_post
            .career_history
            .push(domain::manager::ManagerCareerEntry::open(
                club_id.clone(),
                club_id.clone(),
                "2027-03-01".into(),
            ));
        world.teams[0].manager_id = Some(in_post.id.clone());
        world.managers.push(in_post);
        let clock = GameClock::new(start_date_for_year(2026).unwrap());
        let history = PastHistory {
            start_year: 2026,
            depth_years: 0,
        };

        let (game, _) =
            build_game_from_world_data(clock, manager(), history, world, ReputationBasis::Stored);

        let today = game.clock.today().to_iso();
        let stint = game
            .board
            .stints
            .iter()
            .find(|stint| stint.manager_id == "early-mgr")
            .expect("his stint");
        assert!(
            stint.started_on <= today,
            "starts {} after {today}",
            stint.started_on
        );
    }

    /// Given a world exported from a career, whose records still name that career's stints: the
    ///       user's closed spell, the in-post manager's closed spell elsewhere and open spell,
    ///       and a retired manager's spell
    /// When a game is built from it, with a board whose ids start again at 1
    /// Then every stint a career entry names is that manager's stint at that club, open while
    ///      the spell is: no entry names a stint of the old board
    #[test]
    fn a_built_world_names_no_stint_of_another_careers_board() {
        use domain::manager::ManagerCareerEntry;
        let named = |club: &str, start: &str, end: Option<&str>, stint_id: u64| {
            let mut entry = ManagerCareerEntry::open(club.into(), club.into(), start.into());
            entry.end_date = end.map(str::to_string);
            entry.stint_id = Some(stint_id);
            entry
        };
        let sources = DefinitionSources::embedded_only();
        let mut world = generate_world_data_seeded_with(5, &WorldGenConfig::compact(), &sources);
        world.metadata.kind = crate::generator::WorldDataKind::HistoricalSnapshot;
        world.competition_definitions = None;
        let club_id = world.teams[0].id.clone();
        let mut in_post = Manager::new(
            "exported-mgr".into(),
            "Exa".into(),
            "Ported".into(),
            "1970-01-01".into(),
            "England".into(),
        );
        in_post.hire(club_id.clone());
        in_post.career_history = vec![
            named("elsewhere", "2020-07-01", Some("2023-05-30"), 1),
            named(&club_id, "2024-07-01", None, 9),
        ];
        world.teams[0].manager_id = Some(in_post.id.clone());
        world.managers.push(in_post);
        let mut retired = Manager::new(
            "retired-mgr".into(),
            "Ret".into(),
            "Ired".into(),
            "1950-01-01".into(),
            "England".into(),
        );
        retired.career_history = vec![named("faraway", "2010-07-01", Some("2019-05-30"), 2)];
        world.retired_managers.push(retired);
        let mut user = manager();
        user.career_history = vec![named("old-club", "2021-07-01", Some("2022-05-30"), 3)];
        let clock = GameClock::new(start_date_for_year(2026).unwrap());
        let history = PastHistory {
            start_year: 2026,
            depth_years: 0,
        };

        let (game, _) =
            build_game_from_world_data(clock, user, history, world, ReputationBasis::Stored);

        let records = std::iter::once(&game.manager)
            .chain(&game.managers)
            .chain(&game.retired_managers);
        for record in records {
            for entry in &record.career_history {
                let Some(stint_id) = entry.stint_id else {
                    continue;
                };
                let stint = game.board.stints.iter().find(|stint| stint.id == stint_id);
                assert!(
                    stint.is_some_and(|stint| stint.manager_id == record.id
                        && stint.club_id == entry.team_id
                        && stint.ended_on.is_none() == entry.end_date.is_none()),
                    "{} at {} names stint {stint_id}, which is not his spell there",
                    record.id,
                    entry.team_id
                );
            }
        }
    }

    /// Given a resumed World Cup summer snapshot whose published club match clashes with a
    /// window, when the world is built, then its move is marked and the manager is informed.
    #[test]
    fn a_resumed_snapshot_marks_a_match_moved_by_world_cup_setup() {
        let sources = DefinitionSources::embedded_only();
        let mut world = generate_world_data_seeded_with(5, &WorldGenConfig::compact(), &sources);
        world.metadata.kind = crate::generator::WorldDataKind::HistoricalSnapshot;
        world.competition_definitions = None;
        let home = world.teams[0].id.clone();
        let away = world.teams[1].id.clone();
        let mut league =
            domain::league::League::new("published".into(), "Published".into(), 2026, &[]);
        league.fixtures.push(domain::league::Fixture {
            id: "published-match".into(),
            competition_id: league.id.clone(),
            date: "2026-09-09".into(),
            home_team_id: home.clone(),
            away_team_id: away,
            competition: domain::league::FixtureCompetition::League,
            ..Default::default()
        });
        world.competitions = vec![league];
        let mut manager = manager();
        manager.hire(home);
        let clock = GameClock::new(start_date_for_year(2026).unwrap());
        let history = PastHistory {
            start_year: 2026,
            depth_years: 0,
        };

        let (game, _) =
            build_game_from_world_data(clock, manager, history, world, ReputationBasis::Stored);

        let fixture = game
            .competitions
            .iter()
            .flat_map(|c| &c.fixtures)
            .find(|f| f.id == "published-match")
            .expect("the published match survives");
        assert_ne!(fixture.date, "2026-09-09");
        assert_eq!(
            fixture
                .postponement
                .as_ref()
                .map(|p| p.original_date.as_str()),
            Some("2026-09-09")
        );
        assert_eq!(
            game.messages
                .iter()
                .filter(|m| m.subject_key.as_deref() == Some("be.msg.matchesMoved.subject"))
                .count(),
            1
        );
    }

    /// Given a saved world that already carries its past seasons (a historical snapshot),
    /// When a game is built from it with a history depth (the default a new career asks for),
    /// Then every club keeps exactly the history it was stored with: only a new world is given a
    ///      generated past, and an old save is never rewritten.
    #[test]
    fn a_world_that_already_has_a_past_keeps_it() {
        let sources = DefinitionSources::embedded_only();
        let mut world = generate_world_data_seeded_with(5, &WorldGenConfig::compact(), &sources);
        world.metadata.kind = crate::generator::WorldDataKind::HistoricalSnapshot;
        for (index, team) in world.teams.iter_mut().enumerate() {
            team.history = vec![domain::team::TeamSeasonRecord {
                season: 2031,
                league_position: (index % 7 + 1) as u32,
                played: 38,
                won: 10 + index as u32 % 5,
                drawn: 8,
                lost: 20 - index as u32 % 5,
                goals_for: 40 + index as u32,
                goals_against: 50,
                competition_id: String::new(),
            }];
        }
        let stored: Vec<String> = world
            .teams
            .iter()
            .map(|team| format!("{:?}", team.history))
            .collect();
        let clock = GameClock::new(start_date_for_year(2033).unwrap());
        let history = PastHistory {
            start_year: 2033,
            depth_years: 12,
        };

        let (game, _) =
            build_game_from_world_data(clock, manager(), history, world, ReputationBasis::Stored);

        let kept: Vec<String> = game
            .teams
            .iter()
            .map(|team| format!("{:?}", team.history))
            .collect();
        assert_eq!(kept, stored);
    }

    /// Given any world, generated or imported
    /// When a career is built from it
    /// Then the career is marked as having imported the browser tactics already: a career begun by
    ///      this build cannot own a browser library, and an unmarked one would copy in the library
    ///      of another career begun the same year (same manager id and start date).
    #[test]
    fn a_career_built_from_a_world_never_imports_browser_tactics() {
        let sources = DefinitionSources::embedded_only();
        let clock = GameClock::new(start_date_for_year(2033).unwrap());
        let history = PastHistory {
            start_year: 2033,
            depth_years: 0,
        };
        for imported in [false, true] {
            let world = generate_world_data_seeded_with(5, &WorldGenConfig::compact(), &sources);
            let (game, _) = if imported {
                build_game_from_imported_world(
                    clock.clone(),
                    manager(),
                    history,
                    world,
                    ReputationBasis::Stored,
                )
            } else {
                build_game_from_world_data(
                    clock.clone(),
                    manager(),
                    history,
                    world,
                    ReputationBasis::Stored,
                )
            };

            assert!(game.legacy_tactics_imported, "imported world: {imported}");
        }
    }

    /// Given a world that carries archived managers and retired players
    /// When a game is built from it
    /// Then the game holds both archives, so an imported career remembers a club's past managers.
    #[test]
    fn a_world_s_archives_become_the_games_archives() {
        let sources = DefinitionSources::embedded_only();
        let mut world = generate_world_data_seeded_with(5, &WorldGenConfig::compact(), &sources);
        let mut retired_manager = manager();
        retired_manager.id = "retired-boss".to_string();
        world.retired_managers.push(retired_manager);
        let mut veteran = world.players[0].clone();
        veteran.id = "retired-veteran".to_string();
        world
            .retired_players
            .push(domain::retired_player::RetiredPlayer::from_player(
                &veteran,
                "2030-06-30",
                2030,
            ));
        let clock = GameClock::new(start_date_for_year(2033).unwrap());
        let history = PastHistory {
            start_year: 2033,
            depth_years: 0,
        };

        let (game, _) =
            build_game_from_world_data(clock, manager(), history, world, ReputationBasis::Stored);

        assert_eq!(game.retired_managers.len(), 1);
        assert_eq!(game.retired_managers[0].id, "retired-boss");
        assert_eq!(game.retired_players.len(), 1);
        assert_eq!(game.retired_players[0].id, "retired-veteran");
    }

    /// Given a world exported before retirees had an archive, with a player flagged as retired
    ///       still in its players,
    /// When a game is built from it,
    /// Then the retiree is in the archive and on no roster: no squad, free-agent pool or
    ///      national selection sees him as live.
    #[test]
    fn a_retiree_in_an_older_exported_world_is_archived_as_the_game_is_built() {
        let sources = DefinitionSources::embedded_only();
        let mut world = generate_world_data_seeded_with(5, &WorldGenConfig::compact(), &sources);
        let retiree_id = world.players[0].id.clone();
        world.players[0].retired = true;
        let clock = GameClock::new(start_date_for_year(2033).unwrap());
        let history = PastHistory {
            start_year: 2033,
            depth_years: 0,
        };

        let (game, _) =
            build_game_from_world_data(clock, manager(), history, world, ReputationBasis::Stored);

        assert!(game.players.iter().all(|player| !player.retired));
        assert!(game.players.iter().all(|player| player.id != retiree_id));
        assert!(
            game.retired_players
                .iter()
                .any(|record| record.id == retiree_id),
            "the retiree is in no archive"
        );
    }

    /// Given a world whose archive already holds a player who is also still flagged retired among
    ///       its players,
    /// When a game is built from it,
    /// Then he is on no roster and in the archive exactly once, with the record the world brought.
    #[test]
    fn a_retiree_the_world_already_archived_is_not_archived_twice() {
        let sources = DefinitionSources::embedded_only();
        let mut world = generate_world_data_seeded_with(5, &WorldGenConfig::compact(), &sources);
        let retiree_id = world.players[0].id.clone();
        world.players[0].retired = true;
        world
            .retired_players
            .push(domain::retired_player::RetiredPlayer::from_player(
                &world.players[0],
                "2030-06-30",
                2030,
            ));
        let clock = GameClock::new(start_date_for_year(2033).unwrap());
        let history = PastHistory {
            start_year: 2033,
            depth_years: 0,
        };

        let (game, _) =
            build_game_from_world_data(clock, manager(), history, world, ReputationBasis::Stored);

        assert!(game.players.iter().all(|player| player.id != retiree_id));
        let records: Vec<_> = game
            .retired_players
            .iter()
            .filter(|record| record.id == retiree_id)
            .collect();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].retired_on, "2030-06-30");
    }

    /// Given an imported world whose author gave no staff and whose clubs have no cash,
    /// When a game is built from it as an imported world and, separately, as a generated one,
    /// Then the imported game has a backroom for every club and cash for its wage bill; the
    ///      generated build is left as the world was.
    #[test]
    fn an_imported_world_is_prepared_for_a_career_and_a_generated_one_is_not() {
        let sources = DefinitionSources::embedded_only();
        let mut world = generate_world_data_seeded_with(5, &WorldGenConfig::compact(), &sources);
        world.staff.clear();
        for team in &mut world.teams {
            team.finance = 0;
        }
        let build = |imported: bool| {
            let clock = GameClock::new(start_date_for_year(2033).unwrap());
            let history = PastHistory {
                start_year: 2033,
                depth_years: 0,
            };
            if imported {
                build_game_from_imported_world(
                    clock,
                    manager(),
                    history,
                    world.clone(),
                    ReputationBasis::Stored,
                )
                .0
            } else {
                build_game_from_world_data(
                    clock,
                    manager(),
                    history,
                    world.clone(),
                    ReputationBasis::Stored,
                )
                .0
            }
        };

        let imported = build(true);
        let generated = build(false);

        let employed = |game: &Game| game.staff.iter().filter(|s| s.team_id.is_some()).count();
        assert!(
            employed(&imported) >= imported.teams.len() * 4,
            "every club has a backroom"
        );
        assert_eq!(employed(&generated), 0);
        let cash = |game: &Game| game.teams.iter().map(|team| team.finance).sum::<i64>();
        assert!(cash(&imported) > cash(&generated));
    }
}
