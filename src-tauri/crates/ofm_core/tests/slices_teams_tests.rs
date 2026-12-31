use chrono::{TimeZone, Utc};
use domain::competition_calendar::{CalendarMetadata, DivisionIdentity, SeasonCalendar};
use domain::league::{
    CompetitionFormat, CompetitionScope, CompetitionType, Fixture, FixtureStatus, League,
    StandingEntry,
};
use domain::manager::Manager;
use domain::player::{Player, PlayerAttributes, Position};
use domain::team::Team;
use ofm_core::clock::GameClock;
use ofm_core::game::{Game, PotentialRange, ScoutedPlayer};
use ofm_core::slices::teams::{
    TeamCard, TeamCardManager, TeamsDirectoryQuery, UNGROUPED_LEAGUE_ID,
    query_club_league_standing, query_directory, query_team_card,
};

fn default_attrs() -> PlayerAttributes {
    PlayerAttributes {
        pace: 60,
        stamina: 60,
        strength: 60,
        agility: 60,
        passing: 60,
        shooting: 60,
        tackling: 60,
        dribbling: 60,
        defending: 60,
        positioning: 60,
        vision: 60,
        decisions: 60,
        composure: 60,
        aggression: 50,
        teamwork: 60,
        leadership: 50,
        handling: 20,
        reflexes: 20,
        aerial: 60,
    }
}

fn make_team(id: &str, name: &str, country: &str, city: &str) -> Team {
    let short: String = name.chars().take(3).collect();
    Team::new(
        id.to_string(),
        name.to_string(),
        short,
        country.to_string(),
        city.to_string(),
        "Ground".to_string(),
        20_000,
    )
}

fn make_player(id: &str, team_id: Option<&str>, ovr: u8, value: u64) -> Player {
    let mut p = Player::new(
        id.to_string(),
        format!("{id} short"),
        format!("{id} full"),
        "2000-01-01".to_string(),
        "GB".to_string(),
        Position::Midfielder,
        default_attrs(),
    );
    p.team_id = team_id.map(String::from);
    p.ovr = ovr;
    p.market_value = value;
    p
}

/// Eleven naturals for a 4-4-2 at `team_id`, every attribute at `rating`, named `{prefix}0..10`: a
/// side that can be given a Club OVR.
fn make_eleven(prefix: &str, team_id: &str, rating: u8) -> Vec<Player> {
    ofm_core::player_rating::formation_slots("4-4-2")
        .into_iter()
        .enumerate()
        .map(|(index, position)| {
            let mut player = make_player(&format!("{prefix}{index}"), Some(team_id), rating, 1);
            player.natural_position = position;
            player.attributes = uniform_attrs(rating);
            player
        })
        .collect()
}

fn uniform_attrs(value: u8) -> PlayerAttributes {
    PlayerAttributes {
        pace: value,
        stamina: value,
        strength: value,
        agility: value,
        passing: value,
        shooting: value,
        tackling: value,
        dribbling: value,
        defending: value,
        positioning: value,
        vision: value,
        decisions: value,
        composure: value,
        aggression: value,
        teamwork: value,
        leadership: value,
        handling: value,
        reflexes: value,
        aerial: value,
    }
}

fn make_domestic_league(
    id: &str,
    name: &str,
    country: &str,
    region: Option<&str>,
    team_ids: &[&str],
) -> League {
    League {
        id: id.to_string(),
        name: name.to_string(),
        kind: CompetitionType::League,
        scope: CompetitionScope::Domestic,
        country_id: Some(country.to_string()),
        region_id: region.map(String::from),
        participant_ids: team_ids.iter().map(|s| s.to_string()).collect(),
        standings: team_ids
            .iter()
            .map(|id| StandingEntry::new(id.to_string()))
            .collect(),
        ..Default::default()
    }
}

fn make_game(teams: Vec<Team>, players: Vec<Player>, competitions: Vec<League>) -> Game {
    let clock = GameClock::new(Utc.with_ymd_and_hms(2026, 7, 1, 12, 0, 0).unwrap());
    let manager = Manager::new(
        "m".to_string(),
        "M".to_string(),
        "Gr".to_string(),
        "1980-01-01".to_string(),
        "GB".to_string(),
    );
    let mut game = Game::new(clock, manager, teams, players, vec![], vec![]);
    game.competitions = competitions;
    game
}

fn empty_query() -> TeamsDirectoryQuery {
    TeamsDirectoryQuery { search: None }
}

/// The game with the manager in charge of `club`: what the club knows decides which averages show.
fn managing(mut game: Game, club: &str) -> Game {
    game.manager.team_id = Some(club.to_string());
    game
}

/// The card the directory shows for `club_id`.
fn directory_card(game: &Game, club_id: &str) -> TeamCard {
    query_directory(game, &empty_query())
        .regions
        .into_iter()
        .flat_map(|region| region.leagues)
        .flat_map(|league| league.teams)
        .find(|card| card.team.id == club_id)
        .expect("the directory lists every club")
}

/// Two divisions: "mine" and "rival" share one, "faraway" plays in the other. Each club has a full
/// eleven: mine rated 70, rival 80, faraway 60.
fn two_divisions() -> Game {
    let teams = vec![
        make_team("mine", "Mine FC", "ENG", "A"),
        make_team("rival", "Rival FC", "ENG", "B"),
        make_team("faraway", "Faraway FC", "ENG", "C"),
    ];
    let mut players = make_eleven("m", "mine", 70);
    players.extend(make_eleven("r", "rival", 80));
    players.extend(make_eleven("f", "faraway", 60));
    let leagues = vec![
        make_domestic_league("one", "One", "ENG", Some("UEFA"), &["mine", "rival"]),
        make_domestic_league("two", "Two", "ENG", Some("UEFA"), &["faraway"]),
    ];
    make_game(teams, players, leagues)
}

/// Given the manager's club (an eleven rated 70) and a rival in his division (an eleven rated 80)
/// When the clubs directory shows their cards
/// Then each card carries its Club OVR, the rival's the higher: the club sees both squads every
///      week
#[test]
fn a_card_shows_the_club_ovr_of_the_managers_club_and_his_division_rivals() {
    let game = managing(two_divisions(), "mine");

    let mine = directory_card(&game, "mine").club_ovr;
    let rival = directory_card(&game, "rival").club_ovr;
    assert!(mine.is_some() && rival > mine, "{mine:?} against {rival:?}");
}

/// Given the manager's club with its eleven rated 70 and ten reserves rated 30
/// When the clubs directory shows its card
/// Then its Club OVR is the eleven's, unchanged by the reserves: the card shows the side the club
///      would pick, not the roster's mean
#[test]
fn reserves_do_not_drag_a_clubs_ovr_down() {
    let game = managing(two_divisions(), "mine");
    let before = directory_card(&game, "mine").club_ovr;
    let mut with_reserves = game;
    with_reserves.players.extend((0..10).map(|index| {
        let mut reserve = make_player(&format!("res{index}"), Some("mine"), 30, 1);
        reserve.attributes = uniform_attrs(30);
        reserve
    }));

    assert_eq!(directory_card(&with_reserves, "mine").club_ovr, before);
}

/// Given a club in another division, whose players the manager's club does not know
/// When the clubs directory shows its card
/// Then the card carries no Club OVR, not even one made from the players it has scouted
#[test]
fn a_card_hides_the_club_ovr_of_a_club_outside_the_managers_division() {
    let game = managing(two_divisions(), "mine");

    assert_eq!(directory_card(&game, "faraway").club_ovr, None);
}

/// Given a club in another division, every one of whose players the manager's scouts have
///       reported on
/// When the clubs directory and the team profile show its card
/// Then neither carries an average: a squad average is never made from scouted players, however
///      many there are (maintainer's ruling for L2c), so the club's card reads "–" as before
#[test]
fn scouting_a_clubs_players_never_reveals_its_average() {
    let mut game = managing(two_divisions(), "mine");
    let faraway_players: Vec<String> = game
        .players
        .iter()
        .filter(|player| player.team_id.as_deref() == Some("faraway"))
        .map(|player| player.id.clone())
        .collect();
    assert!(
        !faraway_players.is_empty(),
        "the fixture gives faraway players"
    );
    for player_id in faraway_players {
        // A full report, opinion of potential included: still no squad average.
        game.scouted_players.push(ScoutedPlayer {
            player_id,
            scouted_on: "2026-06-20".to_string(),
            attributes: default_attrs(),
            potential: Some(PotentialRange { low: 56, high: 64 }),
            scout_name: Some("Ann Scout".to_string()),
        });
    }

    assert_eq!(directory_card(&game, "faraway").club_ovr, None);
    assert_eq!(
        query_team_card(&game, "faraway").and_then(|card| card.club_ovr),
        None
    );
}

/// Given a manager without a club
/// When the clubs directory shows its cards
/// Then no card carries an average rating: no division is his
#[test]
fn an_unemployed_manager_sees_no_clubs_average() {
    let game = two_divisions();

    for club in ["mine", "rival", "faraway"] {
        assert_eq!(directory_card(&game, club).club_ovr, None, "{club}");
    }
}

/// Given a club managed by one of the AI managers
/// When its card is projected, in the directory and on its own
/// Then the card names him
#[test]
fn a_card_names_the_clubs_manager() {
    let mut game = managing(two_divisions(), "mine");
    let mut boss = Manager::new(
        "boss".to_string(),
        "Ada".to_string(),
        "Boss".to_string(),
        "1970-01-01".to_string(),
        "ENG".to_string(),
    );
    boss.team_id = Some("rival".to_string());
    let name = boss.display_name.clone();
    game.managers.push(boss);
    game.teams
        .iter_mut()
        .find(|team| team.id == "rival")
        .unwrap()
        .manager_id = Some("boss".to_string());

    let expected = Some(TeamCardManager {
        id: "boss".to_string(),
        name,
    });
    assert_eq!(directory_card(&game, "rival").manager, expected);
    assert_eq!(query_team_card(&game, "rival").unwrap().manager, expected);
}

/// Given a club with no manager
/// When its card is projected
/// Then it names nobody
#[test]
fn a_vacant_clubs_card_names_no_manager() {
    let game = managing(two_divisions(), "mine");

    assert_eq!(directory_card(&game, "faraway").manager, None);
}

/// The game with the user in charge of `club` as its listed manager too.
fn the_user_manages(club: &str) -> Game {
    let mut game = managing(two_divisions(), club);
    let user_id = game.manager.id.clone();
    game.teams
        .iter_mut()
        .find(|team| team.id == club)
        .unwrap()
        .manager_id = Some(user_id);
    game
}

/// Given the user's own club, and the user not in the managers list (only the game's manager)
/// When its card is projected
/// Then it names him: the lookup falls back on the game's manager
#[test]
fn the_users_club_card_names_the_user() {
    let mut game = the_user_manages("mine");
    let user_id = game.manager.id.clone();
    game.managers.retain(|manager| manager.id != user_id);

    let manager = directory_card(&game, "mine").manager.unwrap();

    assert_eq!(manager.id, user_id);
    assert_eq!(manager.name, game.manager.display_name);
}

/// Given the user's own club, and the managers list holding a copy of him that lags behind
/// When its card is projected
/// Then it names him as the live record has him, not as the copy does
#[test]
fn the_users_card_reads_his_live_record_not_the_listed_copy() {
    let mut game = the_user_manages("mine");
    let user_id = game.manager.id.clone();
    game.managers
        .iter_mut()
        .find(|manager| manager.id == user_id)
        .expect("Game::new lists the user")
        .display_name = "Stale Copy".to_string();

    let manager = directory_card(&game, "mine").manager.unwrap();

    assert_eq!(manager.name, game.manager.display_name);
    assert_ne!(manager.name, "Stale Copy");
    assert_eq!(
        query_team_card(&game, "mine")
            .unwrap()
            .manager
            .unwrap()
            .name,
        manager.name
    );
}

/// Given the manager's club, a division rival and a club in another division
/// When the team profile asks for one club's card
/// Then it gets the same card the directory shows, average included or withheld alike, and an id
///      no club has gets none
#[test]
fn a_team_card_is_the_directory_card_for_that_club() {
    let game = managing(two_divisions(), "mine");

    for club in ["mine", "rival", "faraway"] {
        assert_eq!(
            query_team_card(&game, club),
            Some(directory_card(&game, club)),
            "{club}"
        );
    }
    assert_eq!(query_team_card(&game, "nobody"), None);
}

#[test]
fn directory_groups_teams_under_their_domestic_league_and_region() {
    let teams = vec![
        make_team("eng1", "Alpha FC", "ENG", "London"),
        make_team("eng2", "Beta FC", "ENG", "Liverpool"),
    ];
    let league = make_domestic_league("epl", "Premier", "ENG", Some("UEFA"), &["eng1", "eng2"]);
    let game = make_game(teams, vec![], vec![league]);

    let dir = query_directory(&game, &empty_query());

    assert_eq!(dir.regions.len(), 1);
    let region = &dir.regions[0];
    assert_eq!(region.id, "UEFA");
    assert_eq!(region.team_count, 2);
    assert_eq!(region.leagues.len(), 1);
    let league = &region.leagues[0];
    assert_eq!(league.id, "epl");
    assert_eq!(league.name, "Premier");
    assert_eq!(league.teams.len(), 2);
}

/// Given a closing split-season division
/// When its teams directory entry is serialized
/// Then the tier and phase metadata remain available to display-name formatting.
#[test]
fn directory_preserves_division_display_metadata() {
    let team = make_team("arg1", "Alpha FC", "ARG", "Buenos Aires");
    let mut league = make_domestic_league("arg-tier-3", "Argentina League", "ARG", None, &["arg1"]);
    league.name_key = Some("tournaments.competitions.tierDivision".to_string());
    league.calendar = Some(CalendarMetadata {
        season: SeasonCalendar {
            division: Some(DivisionIdentity {
                family_id: "arg-league".to_string(),
                tier: 3,
                phase: domain::competition_calendar::SeasonPhase::Closing,
            }),
            ..Default::default()
        },
        ..Default::default()
    });
    let game = make_game(vec![team], vec![], vec![league]);

    let dir = query_directory(&game, &empty_query());

    let league = &dir.regions[0].leagues[0];
    assert_eq!(league.division_tier, Some(3));
    assert_eq!(league.division_phase.as_deref(), Some("closing"));
    let serialized = serde_json::to_value(league).unwrap();
    assert_eq!(serialized["division_tier"], 3);
    assert_eq!(serialized["division_phase"], "closing");
}

#[test]
fn cards_include_roster_stats_and_league_position() {
    let team = make_team("t1", "Alpha FC", "ENG", "London");
    let league = make_domestic_league("epl", "Premier", "ENG", Some("UEFA"), &["t1"]);
    let players = vec![
        make_player("p1", Some("t1"), 80, 1_000_000),
        make_player("p2", Some("t1"), 70, 500_000),
    ];
    // The manager's own club, so the club may see its average.
    let game = managing(make_game(vec![team], players, vec![league]), "t1");

    let dir = query_directory(&game, &empty_query());

    let card = &dir.regions[0].leagues[0].teams[0];
    assert_eq!(card.roster_size, 2);
    // Two players cannot field a side: no Club OVR.
    assert_eq!(card.club_ovr, None);
    assert_eq!(card.total_value, 1_500_000);
    assert_eq!(card.league_pos, 1);
    let standing = card.standing.as_ref().expect("standing");
    assert_eq!(standing.points, 0);
}

#[test]
fn card_projection_denormalizes_team_fields_needed_by_renderer() {
    let mut team = make_team("t1", "Alpha FC", "ENG", "London");
    team.colors.primary = "#ff0000".to_string();
    team.colors.secondary = "#ffffff".to_string();
    team.founded_year = 1898;
    team.reputation = 750;
    let league = make_domestic_league("epl", "Premier", "ENG", Some("UEFA"), &["t1"]);
    let game = make_game(vec![team], vec![], vec![league]);

    let dir = query_directory(&game, &empty_query());
    let card_team = &dir.regions[0].leagues[0].teams[0].team;

    assert_eq!(card_team.id, "t1");
    assert_eq!(card_team.name, "Alpha FC");
    assert_eq!(card_team.city, "London");
    assert_eq!(card_team.country, "ENG");
    assert_eq!(card_team.colors.primary, "#ff0000");
    assert_eq!(card_team.colors.secondary, "#ffffff");
    assert_eq!(card_team.founded_year, 1898);
    assert_eq!(card_team.reputation, 750);
}

#[test]
fn teams_without_a_league_go_into_ungrouped_bucket() {
    let team = make_team("orphan", "Wandering FC", "ENG", "Nowhere");
    let game = make_game(vec![team], vec![], vec![]);

    let dir = query_directory(&game, &empty_query());

    assert_eq!(dir.regions.len(), 1);
    let region = &dir.regions[0];
    assert_eq!(region.leagues.len(), 1);
    let league = &region.leagues[0];
    assert_eq!(league.id, UNGROUPED_LEAGUE_ID);
    assert_eq!(league.name, "");
    assert_eq!(league.teams.len(), 1);
}

#[test]
fn domestic_filter_excludes_continental_and_cup_competitions() {
    let team = make_team("t1", "Alpha FC", "ENG", "London");
    let mut continental = make_domestic_league("ucl", "Champions", "ENG", Some("UEFA"), &["t1"]);
    continental.scope = CompetitionScope::Continental;
    let mut cup = make_domestic_league("fac", "Cup", "ENG", Some("UEFA"), &["t1"]);
    cup.kind = CompetitionType::Cup;
    let game = make_game(vec![team], vec![], vec![continental, cup]);

    let dir = query_directory(&game, &empty_query());

    let league = &dir.regions[0].leagues[0];
    assert_eq!(league.id, UNGROUPED_LEAGUE_ID);
}

#[test]
fn legacy_game_league_is_used_when_competitions_is_empty() {
    let team = make_team("t1", "Alpha FC", "ENG", "London");
    let legacy = make_domestic_league("legacy", "Legacy", "ENG", Some("UEFA"), &["t1"]);
    let mut game = make_game(vec![team], vec![], vec![]);
    game.league = Some(legacy);

    let dir = query_directory(&game, &empty_query());

    let league = &dir.regions[0].leagues[0];
    assert_eq!(league.id, "legacy");
    assert_eq!(league.name, "Legacy");
}

#[test]
fn league_position_uses_sorted_standings() {
    let teams = vec![
        make_team("t1", "First FC", "ENG", "A"),
        make_team("t2", "Second FC", "ENG", "B"),
        make_team("t3", "Third FC", "ENG", "C"),
    ];
    let mut league =
        make_domestic_league("epl", "Premier", "ENG", Some("UEFA"), &["t1", "t2", "t3"]);
    league.standings[0].points = 5;
    league.standings[1].points = 9;
    league.standings[2].points = 7;
    let game = make_game(teams, vec![], vec![league]);

    let dir = query_directory(&game, &empty_query());
    let cards = &dir.regions[0].leagues[0].teams;

    assert_eq!(cards[0].team.id, "t2");
    assert_eq!(cards[0].league_pos, 1);
    assert_eq!(cards[1].team.id, "t3");
    assert_eq!(cards[1].league_pos, 2);
    assert_eq!(cards[2].team.id, "t1");
    assert_eq!(cards[2].league_pos, 3);
}

/// Given clubs whose better goal totals compete with points and goal difference,
/// when the directory ranks them, then points, goal difference and goals scored decide in turn.
#[test]
fn directory_positions_follow_points_then_goal_difference_then_goals_scored() {
    let ids = ["low", "scorers", "defence", "leaders"];
    let teams = ids.iter().map(|id| make_team(id, id, "ENG", "A")).collect();
    let mut league = make_domestic_league("epl", "Premier", "ENG", Some("UEFA"), &ids);
    let records = [(6, 4, 1), (6, 6, 3), (6, 5, 1), (7, 3, 1)];
    for (entry, (points, scored, conceded)) in league.standings.iter_mut().zip(records) {
        entry.points = points;
        entry.goals_for = scored;
        entry.goals_against = conceded;
    }
    let game = make_game(teams, vec![], vec![league]);

    let directory = query_directory(&game, &empty_query());
    let positions: Vec<_> = directory.regions[0].leagues[0]
        .teams
        .iter()
        .map(|card| {
            (
                card.team.id.as_str(),
                card.league_pos,
                card.standing.as_ref().unwrap().goals_for,
            )
        })
        .collect();

    assert_eq!(
        positions,
        [
            ("leaders", 1, 3),
            ("defence", 2, 5),
            ("scorers", 3, 6),
            ("low", 4, 4),
        ]
    );
}

/// Given clubs level on every table criterion, when their cards are read,
/// then their positions keep the table's original order even if the clubs are listed differently.
#[test]
fn team_cards_keep_table_order_for_exact_ties() {
    let ids = ["alpha", "mid", "zulu"];
    let teams = ids.iter().map(|id| make_team(id, id, "ENG", "A")).collect();
    let table = ["zulu", "alpha", "mid"];
    let league = make_domestic_league("epl", "Premier", "ENG", Some("UEFA"), &table);
    let game = make_game(teams, vec![], vec![league]);

    let positions = ids.map(|id| query_team_card(&game, id).unwrap().league_pos);

    assert_eq!(positions, [2, 3, 1]);
}

#[test]
fn leagues_within_region_sort_with_ungrouped_last() {
    let teams = vec![
        make_team("z1", "Zulu FC", "ENG", "Z"),
        make_team("a1", "Alpha FC", "ENG", "A"),
        make_team("o1", "Orphan FC", "ENG", "O"),
    ];
    let alpha_league = make_domestic_league("a", "Alpha League", "ENG", Some("europe"), &["a1"]);
    let zulu_league = make_domestic_league("z", "Zulu League", "ENG", Some("europe"), &["z1"]);
    let game = make_game(teams, vec![], vec![alpha_league, zulu_league]);

    let dir = query_directory(&game, &empty_query());
    let leagues = &dir.regions[0].leagues;

    assert_eq!(leagues[0].id, "a");
    assert_eq!(leagues[1].id, "z");
    assert_eq!(leagues[2].id, UNGROUPED_LEAGUE_ID);
}

#[test]
fn search_filters_team_name_case_insensitively() {
    let teams = vec![
        make_team("t1", "Alpha FC", "ENG", "London"),
        make_team("t2", "Beta FC", "ENG", "Liverpool"),
    ];
    let league = make_domestic_league("epl", "Premier", "ENG", Some("UEFA"), &["t1", "t2"]);
    let game = make_game(teams, vec![], vec![league]);

    let mut q = empty_query();
    q.search = Some("ALPHA".to_string());
    let dir = query_directory(&game, &q);

    let league = &dir.regions[0].leagues[0];
    assert_eq!(league.teams.len(), 1);
    assert_eq!(league.teams[0].team.id, "t1");
    assert_eq!(dir.regions[0].team_count, 1);
}

#[test]
fn search_ignores_case_for_every_letter_in_a_club_or_city() {
    let teams = vec![
        make_team("t1", "Çaykur Rizespor", "TUR", "Rize"),
        make_team("t2", "Aalesund FK", "NOR", "Ålesund"),
    ];
    let league = make_domestic_league("l", "League", "TUR", Some("UEFA"), &["t1", "t2"]);
    let game = make_game(teams, vec![], vec![league]);
    let found = |text: &str| {
        let mut q = empty_query();
        q.search = Some(text.to_string());
        let dir = query_directory(&game, &q);
        dir.regions
            .iter()
            .flat_map(|region| &region.leagues)
            .flat_map(|league| &league.teams)
            .map(|card| card.team.id.clone())
            .collect::<Vec<_>>()
    };

    assert_eq!(found("çaykur"), vec!["t1"]);
    assert_eq!(found("ÇAYKUR"), vec!["t1"]);
    assert_eq!(found("ålesund"), vec!["t2"]);
    assert_eq!(found("ÅLESUND"), vec!["t2"]);
}

#[test]
fn search_filters_team_city_case_insensitively() {
    let teams = vec![
        make_team("t1", "Alpha FC", "ENG", "London"),
        make_team("t2", "Beta FC", "ENG", "Liverpool"),
    ];
    let league = make_domestic_league("epl", "Premier", "ENG", Some("UEFA"), &["t1", "t2"]);
    let game = make_game(teams, vec![], vec![league]);

    let mut q = empty_query();
    q.search = Some("liver".to_string());
    let dir = query_directory(&game, &q);

    let league = &dir.regions[0].leagues[0];
    assert_eq!(league.teams.len(), 1);
    assert_eq!(league.teams[0].team.id, "t2");
}

#[test]
fn search_drops_empty_leagues_and_regions() {
    let teams = vec![
        make_team("t1", "Alpha FC", "ENG", "London"),
        make_team("t2", "Beta FC", "ENG", "Liverpool"),
    ];
    let league = make_domestic_league("epl", "Premier", "ENG", Some("UEFA"), &["t1", "t2"]);
    let game = make_game(teams, vec![], vec![league]);

    let mut q = empty_query();
    q.search = Some("NOMATCH".to_string());
    let dir = query_directory(&game, &q);

    assert!(dir.regions.is_empty());
}

/// Given club "a" with an eleven rated 60 worth 1 each, and club "b" with an eleven rated 90 worth
///       100 each
/// When the clubs directory shows their cards
/// Then each card counts only its own players: a's Club OVR is what it is with b's players gone,
///      and each roster size and value is its own
#[test]
fn roster_stats_use_only_team_members() {
    let team_a = make_team("a", "Alpha FC", "ENG", "A");
    let team_b = make_team("b", "Beta FC", "ENG", "B");
    let alone = make_eleven("ap", "a", 60);
    let mut players = alone.clone();
    players.extend(make_eleven("bp", "b", 90).into_iter().map(|mut player| {
        player.market_value = 100;
        player
    }));
    let league = make_domestic_league("epl", "Premier", "ENG", Some("UEFA"), &["a", "b"]);
    // The manager runs "a", so both squads are his division's and both ratings show.
    let game = managing(
        make_game(
            vec![team_a.clone(), team_b.clone()],
            players,
            vec![league.clone()],
        ),
        "a",
    );
    let only_a = managing(make_game(vec![team_a, team_b], alone, vec![league]), "a");

    let card_a = directory_card(&game, "a");
    let card_b = directory_card(&game, "b");

    assert_eq!(card_a.roster_size, 11);
    assert_eq!(card_a.total_value, 11);
    assert!(card_a.club_ovr.is_some());
    assert_eq!(card_a.club_ovr, directory_card(&only_a, "a").club_ovr);

    assert_eq!(card_b.roster_size, 11);
    assert_eq!(card_b.total_value, 1_100);
    assert_eq!(card_b.total_value_to, None);
    assert!(card_b.club_ovr > card_a.club_ovr);
}

fn with_points(mut league: League, points: &[(&str, u32)]) -> League {
    for (team_id, pts) in points {
        league
            .standings
            .iter_mut()
            .find(|entry| entry.team_id == *team_id)
            .expect("a club in the table")
            .points = *pts;
    }
    league
}

/// The two orders a pair of competitions can be stored in. A tie resolved by storage order
/// passes in one of them and fails in the other, so a test that tries both cannot be rescued
/// by where its expected answer happens to sit.
fn in_both_orders(first: League, second: League) -> [Vec<League>; 2] {
    [vec![first.clone(), second.clone()], vec![second, first]]
}

fn completed_on(date: &str) -> Fixture {
    Fixture {
        date: date.to_string(),
        status: FixtureStatus::Completed,
        ..Default::default()
    }
}

/// Given the manager's club in one division and another club in a second division
/// When the other club's league standing is asked for
/// Then it is its own division's position and standing
#[test]
fn a_club_in_another_division_gets_its_own_divisions_position() {
    let teams = vec![
        make_team("t1", "One FC", "ENG", "A"),
        make_team("t8", "Eight FC", "ENG", "B"),
        make_team("t9", "Nine FC", "ENG", "C"),
    ];
    let top = make_domestic_league("div1", "Division 1", "ENG", None, &["t1"]);
    let second = with_points(
        make_domestic_league("div2", "Division 2", "ENG", None, &["t8", "t9"]),
        &[("t8", 6), ("t9", 3)],
    );
    let game = make_game(teams, vec![], vec![top, second]);

    let standing = query_club_league_standing(&game, "t9").expect("t9 is in a league");

    assert_eq!(standing.competition_id, "div2");
    assert_eq!(standing.league_pos, 2);
    assert_eq!(standing.standing.points, 3);
}

/// Given a split season whose Apertura finished with the club 3rd and whose Clausura is in play
/// with the club 1st
/// When its league standing is asked for
/// Then the Clausura counts, because it is the table the year is now on
#[test]
fn in_a_split_season_the_half_in_play_counts() {
    let teams = vec![
        make_team("a", "A FC", "ARG", "A"),
        make_team("b", "B FC", "ARG", "B"),
        make_team("c", "C FC", "ARG", "C"),
    ];
    let mut apertura = with_points(
        make_domestic_league("apertura", "Apertura", "ARG", None, &["a", "b", "c"]),
        &[("a", 10), ("b", 20), ("c", 30)],
    );
    apertura.priority = 1;
    apertura.fixtures = vec![completed_on("2026-11-30")];
    let mut clausura = with_points(
        make_domestic_league("clausura", "Clausura", "ARG", None, &["a", "b", "c"]),
        &[("a", 9), ("b", 6), ("c", 3)],
    );
    clausura.priority = 2;
    clausura.fixtures = vec![completed_on("2027-03-15")];
    let game = make_game(teams, vec![], vec![apertura, clausura]);

    let standing = query_club_league_standing(&game, "a").expect("a is in a league");

    assert_eq!(standing.competition_id, "clausura");
    assert_eq!(standing.league_pos, 1);
}

/// Given a split season whose two halves last played on the same day, stored in either order
/// When a club's league standing is asked for
/// Then the half that ranks higher (the lower priority number) counts
#[test]
fn halves_that_last_played_together_resolve_to_the_higher_ranked() {
    let teams = vec![
        make_team("a", "A FC", "ARG", "A"),
        make_team("b", "B FC", "ARG", "B"),
    ];
    let mut apertura = with_points(
        make_domestic_league("apertura", "Apertura", "ARG", None, &["a", "b"]),
        &[("a", 1), ("b", 2)],
    );
    apertura.priority = 1;
    apertura.fixtures = vec![completed_on("2027-03-15")];
    let mut clausura = with_points(
        make_domestic_league("clausura", "Clausura", "ARG", None, &["a", "b"]),
        &[("a", 2), ("b", 1)],
    );
    clausura.priority = 2;
    clausura.fixtures = vec![completed_on("2027-03-15")];

    for competitions in in_both_orders(apertura, clausura) {
        let game = make_game(teams.clone(), vec![], competitions);

        let standing = query_club_league_standing(&game, "a").expect("a is in a league");

        assert_eq!(standing.competition_id, "apertura");
    }
}

/// Given a club that is only in a knockout cup
/// When its league standing is asked for
/// Then it has none
#[test]
fn a_club_only_in_a_cup_has_no_league_standing() {
    let teams = vec![
        make_team("t1", "One FC", "ENG", "A"),
        make_team("t5", "Five FC", "ENG", "B"),
    ];
    let league = make_domestic_league("div1", "Division 1", "ENG", None, &["t1"]);
    let mut cup = make_domestic_league("cup", "Cup", "ENG", None, &["t1", "t5"]);
    cup.kind = CompetitionType::Cup;
    cup.rules.format = CompetitionFormat::Knockout;
    let game = make_game(teams, vec![], vec![league, cup]);

    assert!(query_club_league_standing(&game, "t5").is_none());
}

/// Given a club that is in no competition
/// When its league standing is asked for
/// Then it has none
#[test]
fn a_club_in_no_competition_has_no_league_standing() {
    let teams = vec![make_team("t1", "One FC", "ENG", "A")];
    let game = make_game(
        teams,
        vec![],
        vec![make_domestic_league(
            "div1",
            "Division 1",
            "ENG",
            None,
            &["t1"],
        )],
    );

    assert!(query_club_league_standing(&game, "t404").is_none());
}

/// Given a club in both a cup and a league, stored in either order
/// When its league standing is asked for
/// Then the league table is used
#[test]
fn a_club_in_a_cup_and_a_league_gets_the_league() {
    let teams = vec![make_team("t1", "One FC", "ENG", "A")];
    let mut cup = make_domestic_league("cup", "Cup", "ENG", None, &["t1"]);
    cup.kind = CompetitionType::Cup;
    cup.rules.format = CompetitionFormat::Knockout;
    let league = make_domestic_league("div1", "Division 1", "ENG", None, &["t1"]);

    for competitions in in_both_orders(cup, league) {
        let game = make_game(teams.clone(), vec![], competitions);

        let standing = query_club_league_standing(&game, "t1").expect("in a league");

        assert_eq!(standing.competition_id, "div1");
    }
}

/// Given a club whose last five results were a win, a draw, two wins and a loss (the loss last)
/// When its directory card is built
/// Then the card carries that form, oldest first as the club keeps it, for the card's form dots.
///      A result is public: no knowledge rule hides another club's form.
#[test]
fn a_card_carries_the_clubs_last_five_results() {
    let mut team = make_team("t1", "Alpha FC", "ENG", "London");
    team.form = ["W", "D", "W", "W", "L"].map(String::from).to_vec();
    let rival = make_team("t2", "Beta FC", "ENG", "Leeds");
    let league = make_domestic_league("epl", "Premier", "ENG", Some("UEFA"), &["t1", "t2"]);
    // The manager runs the other club: the form shows for a rival as for his own.
    let game = managing(make_game(vec![team, rival], vec![], vec![league]), "t2");

    assert_eq!(
        directory_card(&game, "t1").form,
        vec!["W", "D", "W", "W", "L"]
    );
    assert!(directory_card(&game, "t2").form.is_empty());
}

/// Given two worlds that differ only in what one stranger is worth, within one range
/// When the card of his club, whose squad the manager does not know, is shown
/// Then its total is the same: an exact total would tell the value, and through it the rating
#[test]
fn a_card_for_an_unknown_squad_does_not_tell_its_exact_worth() {
    let total = |value: u64| {
        let teams = vec![
            make_team("a", "Alpha FC", "ENG", "A"),
            make_team("c", "Gamma FC", "ESP", "C"),
        ];
        let leagues = vec![
            make_domestic_league("epl", "Premier", "ENG", Some("UEFA"), &["a"]),
            make_domestic_league("liga", "Liga", "ESP", Some("UEFA"), &["c"]),
        ];
        let players = vec![make_player("p", Some("c"), 80, value)];
        let game = managing(make_game(teams, players, leagues), "a");
        let card = directory_card(&game, "c");
        (card.total_value, card.total_value_to)
    };

    assert_eq!(total(2_380_517), total(2_100_000));
}

/// Given a club outside the manager's division with players worth 2,380,517 and 600,000, and a
///       scout's report on the second
/// When its card is shown
/// Then the total is a range from 2,600,000 to 3,600,000: 2 to 3 million and the figure he knows
#[test]
fn a_partly_known_squads_total_is_a_range_around_what_is_known() {
    let teams = vec![
        make_team("a", "Alpha FC", "ENG", "A"),
        make_team("c", "Gamma FC", "ESP", "C"),
    ];
    let leagues = vec![
        make_domestic_league("epl", "Premier", "ENG", Some("UEFA"), &["a"]),
        make_domestic_league("liga", "Liga", "ESP", Some("UEFA"), &["c"]),
    ];
    let known = make_player("known", Some("c"), 60, 600_000);
    let report = ScoutedPlayer {
        player_id: known.id.clone(),
        scouted_on: "2026-07-01".to_string(),
        attributes: known.attributes.clone(),
        potential: None,
        scout_name: None,
    };
    let players = vec![make_player("p", Some("c"), 80, 2_380_517), known];
    let mut game = managing(make_game(teams, players, leagues), "a");
    game.scouted_players.push(report);

    let card = directory_card(&game, "c");

    assert_eq!(card.total_value, 2_600_000);
    assert_eq!(card.total_value_to, Some(3_600_000));
}
