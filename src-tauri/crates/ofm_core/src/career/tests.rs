//! Story: choosing a club starts a career the same way, whichever door the player
//! came through.
//!
//! The app and an agent playing over MCP both choose a club, and both have to
//! arrive at the same world: the clock on the day that club's season opens, every
//! contract dated against that day, the simulation following the club, the manager
//! in charge. Each scenario below is one route through that, written
//! Given / When / Then, and is named after what it guarantees.

use domain::player::Position;
use domain::stats::StatsState;

use super::{CareerScope, begin_career, date_opening_contracts, resume_career};
use crate::clock::GameClock;
use crate::game::Game;
use crate::world::test_fixtures::{nation_team, player_at, unemployed_manager};
use crate::world::{ensure_multi_competition_foundations, infer_region_id, start_date_for_year};

/// A world that exists but has no manager in any club: two English clubs and two
/// Brazilian ones, three players each under contract until 30 June 2033. It opens
/// on 1 July 2032, which is before Brazil's season and after England's.
fn world_awaiting_a_manager() -> Game {
    let clock = GameClock::new(
        start_date_for_year(2032)
            .expect("a valid start year")
            .into(),
    );
    let teams = vec![
        nation_team("eng-a", "ENG", 500),
        nation_team("eng-b", "ENG", 400),
        nation_team("br-a", "BR", 500),
        nation_team("br-b", "BR", 400),
    ];
    let players = teams
        .iter()
        .flat_map(|team| {
            (0..3).map(move |index| {
                player_at(&format!("{}-p{index}", team.id), &team.id, "2033-06-30")
            })
        })
        .collect();
    Game::new(clock, unemployed_manager(), teams, players, vec![], vec![])
}

fn begin(game: &mut Game, club: &str) -> Result<StatsState, String> {
    begin_career(game, club, CareerScope::default(), StatsState::default())
}

/// Everyone under contract with a club has been given a start, and none of those
/// starts falls after the day the career opens on. (Foundations also mint
/// national-team fillers, who belong to no club and rightly have neither.)
fn assert_contracts_started_by_the_opening_date(game: &Game) {
    let opening = game.clock.current_date.date_naive().to_string();
    for player in game
        .players
        .iter()
        .filter(|player| player.team_id.is_some() && player.contract_end().is_some())
    {
        let start = player
            .contract_start()
            .unwrap_or_else(|| panic!("{} was given no contract start", player.id));
        assert!(
            start <= opening.as_str(),
            "{} starts {start}, after the career opens on {opening}",
            player.id
        );
    }
}

fn competitions_only_of(game: &Game, country_prefix: &str) -> Vec<String> {
    game.competitions
        .iter()
        .filter(|competition| {
            !competition.participant_ids.is_empty()
                && competition
                    .participant_ids
                    .iter()
                    .all(|club| club.starts_with(country_prefix))
        })
        .map(|competition| competition.id.clone())
        .collect()
}

// ── Scenario: the clock ─────────────────────────────────────────────────────

/// Given a club whose season starts after the game's clock,
/// When the career begins,
/// Then the clock is left where it was and every contract starts on or before it.
#[test]
fn an_english_career_opens_on_the_clock_it_was_given() {
    let mut game = world_awaiting_a_manager();
    let opened = game.clock.current_date;

    begin(&mut game, "eng-a").expect("the career begins");

    assert_eq!(game.clock.current_date, opened);
    assert_eq!(game.clock.start_date, opened);
    assert_contracts_started_by_the_opening_date(&game);
}

/// Given a world with an English and a Brazilian club,
/// When a career begins at either,
/// Then the world's yearly work follows that club's country, and no season has ended yet.
#[test]
fn the_worlds_year_follows_the_country_a_career_begins_in() {
    for club in ["eng-a", "br-a"] {
        let mut game = world_awaiting_a_manager();

        begin(&mut game, club).expect("the career begins");

        let country = crate::end_of_season::club_league_table(&game, club)
            .and_then(|league| league.country_id.clone());
        assert!(country.is_some());
        assert_eq!(
            game.world_year,
            crate::end_of_season::WorldYear {
                decided_by: country,
                counts_from: Some(game.clock.today().to_iso()),
                known: true,
                ..Default::default()
            }
        );
    }
}

/// Given a Brazilian club, whose season began before the game's clock,
/// When the career begins,
/// Then the clock is set back to the day that club's season opens, and the
/// contracts are dated against that day rather than the one the world was built on.
#[test]
fn a_brazilian_career_opens_on_the_start_of_its_clubs_season() {
    let mut game = world_awaiting_a_manager();

    begin(&mut game, "br-a").expect("the career begins");

    assert_eq!(
        game.clock.current_date.date_naive().to_string(),
        "2031-12-15"
    );
    assert_eq!(game.clock.start_date, game.clock.current_date);
    assert_contracts_started_by_the_opening_date(&game);
}

/// Given a world with a free agent nobody ever released, in which nations short of players are
/// given free agents of their own
/// When a career begins in England, or in Brazil, whose season opens half a year earlier
/// Then every free agent has been without a club since the day the career opens
#[test]
fn every_free_agent_waits_from_the_day_the_career_opens() {
    for club in ["eng-a", "br-a"] {
        let mut game = world_awaiting_a_manager();
        let mut agent = player_at("free", "eng-a", "2033-06-30");
        agent.stage_contract_end(None);
        agent.team_id = None;
        // The last anyone would sign: a match already missed can top a thin club up.
        agent.ovr = 1;
        game.players.push(agent);

        begin(&mut game, club).expect("the career begins");

        let opened = game.clock.current_date.date_naive().to_string();
        let free: Vec<_> = game
            .players
            .iter()
            .filter(|player| player.team_id.is_none())
            .collect();
        assert!(free.iter().any(|player| player.id == "free"));
        for player in free {
            assert_eq!(
                player.without_a_club_since(),
                Some(opened.as_str()),
                "{club}"
            );
        }
    }
}

/// Given a club whose season began before the clock, and a career that opens
/// mid-season rather than at the start,
/// When the career begins,
/// Then the clock is not pulled back to the start of the club's season.
#[test]
fn a_career_that_opens_mid_season_is_not_pulled_back_to_its_clubs_season_start() {
    let mut game = world_awaiting_a_manager();
    let opened = game.clock.start_date;
    game.clock.advance_days(120);
    let midseason = game.clock.current_date;

    begin(&mut game, "br-a").expect("the career begins");

    assert_eq!(game.clock.current_date, midseason, "the clock was moved");
    assert_eq!(
        game.clock.start_date, opened,
        "the game's start date was moved"
    );
}

/// #650's wiring test, moved with the code it guards and unchanged in what it asks.
///
/// A Brazilian career opens on 15 December of the year *before* the clock's, so
/// aligning the clock to that club moves it back by half a year. Every contract
/// has to be dated against the date the career actually opens on, and each club's
/// anchor has to have been read before the move: Brazil's is worked out from the
/// clock's year, so reading it afterwards lands a year too early.
#[test]
fn opening_a_brazilian_career_dates_no_contract_after_the_opening_date() {
    let mut game = world_awaiting_a_manager();
    ensure_multi_competition_foundations(&mut game);

    date_opening_contracts(&mut game, Some("br-a"));

    let opening = game.clock.current_date.date_naive();
    assert_eq!(
        opening.to_string(),
        "2031-12-15",
        "the clock should have been aligned to the Brazilian club's season"
    );
    let brazilian_start = game
        .players
        .iter()
        .find(|player| player.id == "br-a-p0")
        .and_then(|player| player.contract_start().map(str::to_string));
    assert_eq!(
        brazilian_start.as_deref(),
        Some("2031-12-15"),
        "the anchor was read after the clock moved, a year too early"
    );
    // The ledger says the same thing the start does: one initial contract, dated the
    // opening day, starting on his club's anchor.
    let brazilian = game.players.iter().find(|p| p.id == "br-a-p0").unwrap();
    let initial: Vec<_> = brazilian
        .movement_history
        .iter()
        .filter(|entry| entry.kind == domain::player::PlayerMovementKind::InitialContract)
        .collect();
    assert_eq!(initial.len(), 1);
    assert_eq!(initial[0].date, "2031-12-15");
    assert_eq!(
        initial[0]
            .contract
            .as_ref()
            .and_then(|c| c.start.as_deref()),
        Some("2031-12-15")
    );
    assert_contracts_started_by_the_opening_date(&game);
}

// ── Scenario: the manager ───────────────────────────────────────────────────

/// Given a club with its own manager,
/// When the player chooses it,
/// Then the player is in charge of that club and nobody else's.
#[test]
fn the_player_takes_charge_of_the_chosen_club_and_of_no_other() {
    let mut game = world_awaiting_a_manager();

    begin(&mut game, "eng-a").expect("the career begins");

    let user = game.manager.id.clone();
    assert_eq!(game.manager.team_id.as_deref(), Some("eng-a"));
    let club = |id: &str| game.teams.iter().find(|team| team.id == id).expect(id);
    assert_eq!(club("eng-a").manager_id.as_deref(), Some(user.as_str()));
    for rival in ["eng-b", "br-a", "br-b"] {
        assert_ne!(
            club(rival).manager_id.as_deref(),
            Some(user.as_str()),
            "{rival} must keep its own manager"
        );
    }
    assert!(
        game.messages
            .iter()
            .any(|message| message.id == "job_welcome_eng-a_2032-07-01"),
        "the board greets the new manager in the inbox"
    );
}

// ── Scenario: the simulation follows the club ───────────────────────────────

/// Given clubs in two countries,
/// When the player chooses an English one and asks for nothing in particular,
/// Then England is followed and Brazil's own domestic competitions are not.
///
/// Brazil's *region* is on all the same: the continental cup both countries
/// qualify for requires it, and `resolve_simulation_scope` switches on whatever a
/// competition in scope requires. What stays out is what only Brazil plays in.
#[test]
fn the_simulation_scope_follows_the_chosen_club() {
    let mut game = world_awaiting_a_manager();

    begin(&mut game, "eng-a").expect("the career begins");

    assert!(game.followed_region_ids.contains(&infer_region_id("ENG")));
    let brazilian = competitions_only_of(&game, "br-");
    assert!(
        !brazilian.is_empty(),
        "the world has Brazilian competitions"
    );
    for id in brazilian {
        assert!(
            !game.followed_competition_ids.contains(&id),
            "{id} should not be followed"
        );
    }
    let english = competitions_only_of(&game, "eng-");
    assert!(!english.is_empty(), "the world has English competitions");
    for id in english {
        assert!(
            game.followed_competition_ids.contains(&id),
            "{id} should be followed"
        );
    }
}

/// Given the player asks for a region to be simulated that nothing else switches on,
/// When they choose an English club,
/// Then that region is simulated as well as the club's own.
#[test]
fn a_region_the_player_asked_for_is_kept_alongside_the_clubs_own() {
    // A region with no club in this world. Any region that has clubs is already on:
    // the continental cup they all qualify for requires it, so asking for one
    // could not show whether the request was honoured.
    let asked_for = infer_region_id("NG");

    // The world has to be able to tell the two outcomes apart: without the
    // request, the region is off.
    let mut without = world_awaiting_a_manager();
    begin(&mut without, "eng-a").expect("the career begins");
    assert!(
        !without.followed_region_ids.contains(&asked_for),
        "{asked_for} is on anyway, so this scenario would prove nothing"
    );

    let mut game = world_awaiting_a_manager();
    let scope = CareerScope {
        regions: Some(vec![asked_for.clone()]),
        competitions: None,
    };
    begin_career(&mut game, "eng-a", scope, StatsState::default()).expect("the career begins");

    assert!(game.followed_region_ids.contains(&asked_for));
    assert!(game.followed_region_ids.contains(&infer_region_id("ENG")));
}

// ── Scenario: the players ───────────────────────────────────────────────────

/// Given players who start with the generic positions a generated world gives them,
/// When the career begins,
/// Then every outfield position is granular straight away, rather than only after
/// the first save and reload.
#[test]
fn every_position_is_granular_as_soon_as_the_career_starts() {
    let mut game = world_awaiting_a_manager();
    assert!(
        game.players
            .iter()
            .all(|player| player.natural_position.is_legacy_bucket()),
        "the players start with generic positions"
    );

    begin(&mut game, "eng-a").expect("the career begins");

    // A keeper's own position is the generic one. A club this small signs some for its missed days.
    for player in game.players.iter().filter(|player| {
        player.team_id.is_some() && player.position.to_group_position() != Position::Goalkeeper
    }) {
        assert!(
            !player.natural_position.is_legacy_bucket(),
            "{} still has a generic position",
            player.id
        );
    }
}

// ── Scenario: a club that is not there ──────────────────────────────────────

/// Given a club that does not exist,
/// When the player chooses it,
/// Then the career is refused with the translation key for it, and nothing in the
/// game has changed — not the clock, not the competitions, not the contracts.
#[test]
fn choosing_a_club_that_does_not_exist_is_refused_and_changes_nothing() {
    let mut game = world_awaiting_a_manager();
    let before = serde_json::to_string(&game).expect("the game serialises");

    let refusal = begin(&mut game, "nowhere-fc").expect_err("there is no such club");

    assert_eq!(refusal, "be.error.teamNotFound");
    assert_eq!(
        serde_json::to_string(&game).expect("the game serialises"),
        before,
        "a refused career must leave the game exactly as it was"
    );
}

// ── Scenario: the board after the clock is set back ─────────────────────────

/// The world awaiting a manager, its two Brazilian clubs each with a full eleven (so the board
/// rates them), its competitions built on the provisional date, 1 July 2032.
fn brazilian_world_with_rated_clubs() -> Game {
    let mut game = world_awaiting_a_manager();
    for club in ["br-a", "br-b"] {
        game.players.extend(crate::test_support::natural_eleven(
            &format!("{club}-xi"),
            club,
            65,
        ));
    }
    ensure_multi_competition_foundations(&mut game);
    game
}

/// Given a world whose board was never opened (no forecasts, no mandates), as a game put together
///       from a world without the world build's last steps holds it
/// When a career opens at eng-a
/// Then the board has set both English clubs their mandates for the edition before the first day
///      is played: the career's opening is the board's opening too
#[test]
fn a_career_opening_sets_the_boards_mandates() {
    let mut game = world_awaiting_a_manager();
    for club in ["eng-a", "eng-b"] {
        game.players.extend(crate::test_support::natural_eleven(
            &format!("{club}-xi"),
            club,
            65,
        ));
    }
    assert!(game.board.mandates.is_empty());

    begin(&mut game, "eng-a").expect("the career opens");

    for club in ["eng-a", "eng-b"] {
        assert!(
            game.board
                .mandates
                .iter()
                .any(|mandate| mandate.club_id == club
                    && mandate.kind == domain::board::MandateKind::FullEdition),
            "{club} has its mandate"
        );
    }
}

/// Given a Brazilian club whose AI manager's board stint opened on the provisional date,
///       1 July 2032
/// When a career at the other Brazilian club opens, setting the clock back to 15 December 2031
/// Then no stint starts after the day the career opens, so none can end before it starts
#[test]
fn a_brazilian_career_starts_no_board_stint_after_its_opening_day() {
    let mut game = brazilian_world_with_rated_clubs();
    let mut ai = crate::world::test_fixtures::unemployed_manager();
    ai.id = "ai-br-b".into();
    ai.hire("br-b".into());
    ai.career_history
        .push(domain::manager::ManagerCareerEntry::open(
            "br-b".into(),
            "br-b".into(),
            "2032-07-01".into(),
        ));
    game.managers.push(ai);
    game.teams
        .iter_mut()
        .find(|team| team.id == "br-b")
        .expect("br-b")
        .manager_id = Some("ai-br-b".into());
    crate::board_state::open_stint(&mut game, "ai-br-b", "br-b", "2032-07-01");

    date_opening_contracts(&mut game, Some("br-a"));

    let opening = game.clock.current_date.date_naive().to_string();
    assert_eq!(opening, "2031-12-15");
    let stint = game
        .board
        .stints
        .iter()
        .find(|stint| stint.manager_id == "ai-br-b")
        .expect("the AI manager's stint");
    assert!(stint.started_on <= opening, "starts {}", stint.started_on);
}

/// Given the board's forecasts issued on the provisional date, 1 July 2032, months after Brazil's
///       edition was due to begin
/// When a Brazilian career opens and sets the clock back to 15 December 2031, regenerating
///      that edition unplayed under the same id and season
/// Then the edition's forecasts are issued again on the opening day, for a season not started
#[test]
fn a_brazilian_career_reissues_the_forecasts_of_its_rewound_season() {
    let mut game = brazilian_world_with_rated_clubs();
    crate::board_expectations::issue_missing_forecasts(&mut game);

    date_opening_contracts(&mut game, Some("br-a"));

    let forecast = game
        .board
        .forecasts
        .iter()
        .find(|forecast| forecast.club_id == "br-a")
        .expect("a forecast for br-a");
    assert_eq!(forecast.issued_on, "2031-12-15");
    assert!(!forecast.partial);
    assert_eq!(
        game.board
            .forecasts
            .iter()
            .filter(|forecast| forecast.club_id == "br-a")
            .count(),
        1
    );
}

/// Given a fresh world built on 1 July 2032 whose twenty-club Brazilian league began months before
///       and goes on for months after
/// When the player looks at a Brazilian club, then opens a career there (the clock set back to
///      15 December 2031 and the edition rebuilt unplayed)
/// Then the club showed what its board asks before the career opened, and the board then asks the
///      same place of the new manager
#[test]
fn a_brazilian_club_shows_its_board_mandate_before_and_after_the_career_opens() {
    let mut game = world_awaiting_a_manager();
    // Two Brazilian clubs play their whole edition in January; twenty play into the autumn.
    for index in 3..=20 {
        game.teams
            .push(nation_team(&format!("br-{index}"), "BR", 300));
    }
    for club in ["br-a", "br-b"] {
        game.players.extend(crate::test_support::natural_eleven(
            &format!("{club}-xi"),
            club,
            65,
        ));
    }
    ensure_multi_competition_foundations(&mut game);
    crate::board_expectations::issue_missing_forecasts(&mut game);
    crate::board_expectations::issue_opening_mandates(&mut game);
    let league = game
        .competitions
        .iter()
        .find(|league| league.id == "br-d1")
        .expect("Brazil's top flight");
    let on_or_after_the_opening =
        |fixture: &domain::league::Fixture| fixture.date.as_str() >= "2032-07-01";
    assert!(
        league.fixtures.iter().any(on_or_after_the_opening)
            && !league.fixtures.iter().all(on_or_after_the_opening),
        "the edition is under way on the world's opening day"
    );
    // Staged, so a failure names the step that lost the mandate.
    assert!(
        game.board
            .forecasts
            .iter()
            .any(|forecast| forecast.club_id == "br-a"),
        "br-a has a forecast"
    );
    let mandate = game
        .board
        .mandates
        .iter()
        .find(|mandate| mandate.club_id == "br-a")
        .expect("br-a has a mandate");
    assert!(
        mandate.position_target.is_some(),
        "br-a is asked for a place"
    );
    let preview = crate::slices::team_selection::query_team_selection(&game)
        .clubs
        .into_iter()
        .find(|club| club.team_id == "br-a")
        .and_then(|club| club.opening_expectation)
        .expect("br-a shows what its board asks");

    begin_career(
        &mut game,
        "br-a",
        CareerScope::default(),
        StatsState::default(),
    )
    .expect("the career opens");
    crate::board_objectives::generate_objectives(&mut game);

    let place = game
        .board_objectives
        .iter()
        .find(|objective| objective.objective_type == crate::game::ObjectiveType::LeaguePosition)
        .map(|objective| objective.target);
    assert_eq!(place, preview.target_position);
}

// ── Scenario: values on the opening day ─────────────────────────────────────

/// A world that opens on 1 July 2032, whose first player is rated 60 and stored at 3,840,000: what
/// the formula gives someone rated 80.
fn world_with_a_stale_value() -> Game {
    let mut game = world_awaiting_a_manager();
    game.players[0].ovr = 60;
    game.players[0].market_value = 3_840_000;
    game
}

/// Given a world that opens on 1 July, with a player whose value is not what he is worth that day
/// When a career begins in it
/// Then he is valued at what he is worth: nobody can bid the old price before the first Continue
#[test]
fn a_career_that_begins_on_an_update_day_begins_with_new_values() {
    let mut game = world_with_a_stale_value();
    let id = game.players[0].id.clone();

    begin(&mut game, "eng-a").expect("the career begins");

    let player = game.players.iter().find(|player| player.id == id).unwrap();
    let worth = crate::contracts::worth_on(player, game.clock.today());
    assert_ne!(worth, 3_840_000);
    assert_eq!(player.market_value, worth);
}

/// Given an exported world of 1 July, with a player whose value is not what he is worth that day
/// When the career goes on in it
/// Then he is valued at what he is worth
#[test]
fn a_career_that_goes_on_on_an_update_day_does_so_with_new_values() {
    let mut game = world_with_a_stale_value();
    game.manager.hire(game.teams[0].id.clone());
    game.teams[0].manager_id = Some(game.manager.id.clone());
    let id = game.players[0].id.clone();

    resume_career(&mut game, StatsState::default());

    let player = game.players.iter().find(|player| player.id == id).unwrap();
    let worth = crate::contracts::worth_on(player, game.clock.today());
    assert_ne!(worth, 3_840_000);
    assert_eq!(player.market_value, worth);
}

/// The world of 1 July, its first player left without a rating or a value, as a world file may.
fn world_with_an_unrated_player() -> Game {
    let mut game = world_awaiting_a_manager();
    game.players[0].ovr = 0;
    game.players[0].market_value = 0;
    game
}

/// Given a world file of 1 July that gives a player neither a rating nor a value
/// When a career begins in it
/// Then he is rated, and valued at what he is worth: nobody can have him for nothing
#[test]
fn a_player_without_a_rating_is_valued_as_a_career_begins() {
    let mut game = world_with_an_unrated_player();
    let id = game.players[0].id.clone();

    begin(&mut game, "eng-a").expect("the career begins");

    let player = game.players.iter().find(|player| player.id == id).unwrap();
    assert!(player.market_value > 0);
    let worth = crate::contracts::worth_on(player, game.clock.today());
    assert_eq!(player.market_value, worth);
}

/// Given an exported world of 1 July that gives a player neither a rating nor a value
/// When the career goes on in it
/// Then he is rated, and valued at what he is worth
#[test]
fn a_player_without_a_rating_is_valued_as_a_career_goes_on() {
    let mut game = world_with_an_unrated_player();
    game.manager.hire(game.teams[0].id.clone());
    game.teams[0].manager_id = Some(game.manager.id.clone());
    let id = game.players[0].id.clone();

    resume_career(&mut game, StatsState::default());

    let player = game.players.iter().find(|player| player.id == id).unwrap();
    assert!(player.market_value > 0);
    let worth = crate::contracts::worth_on(player, game.clock.today());
    assert_eq!(player.market_value, worth);
}

// ── Scenario: an author's prices ────────────────────────────────────────────

/// Given a player an author priced, 24 on the day the world was built and still 23 on the day the
///       Brazilian season opens
/// When a Brazilian career begins
/// Then his price is noted against what he is worth at 23, with the rating he opens the career on
#[test]
fn an_authors_price_is_measured_from_the_day_the_career_opens() {
    let mut game = world_awaiting_a_manager();
    let id = game.players[0].id.clone();
    game.players[0].date_of_birth = "2008-03-01".to_string();
    game.players[0].ovr = 60;
    game.players[0].market_value = 9_000_000;
    game.players[0].authored_value = Some(domain::player::AuthoredValue {
        value: 9_000_000,
        worth_at_start: 0,
    });

    begin(&mut game, "br-a").expect("the career begins");

    let player = game.players.iter().find(|player| player.id == id).unwrap();
    let worth = crate::contracts::player_worth(u32::from(player.ovr), 23);
    assert!(worth > 0);
    assert_eq!(
        player.authored_value,
        Some(domain::player::AuthoredValue {
            value: 9_000_000,
            worth_at_start: worth,
        })
    );
}

/// Given an exported world whose manager has a club, and a player an author priced, 23 that day
/// When the career goes on in it
/// Then his price is noted against what he is worth at 23
#[test]
fn an_authors_price_is_noted_when_an_exported_career_goes_on() {
    let mut game = world_awaiting_a_manager();
    game.manager.hire(game.teams[0].id.clone());
    game.teams[0].manager_id = Some(game.manager.id.clone());
    let id = game.players[0].id.clone();
    let born = game.clock.today().year() - 23;
    game.players[0].date_of_birth = format!("{born}-01-01");
    game.players[0].ovr = 60;
    game.players[0].market_value = 9_000_000;

    resume_career(&mut game, StatsState::default());

    let player = game.players.iter().find(|player| player.id == id).unwrap();
    assert_eq!(
        player.authored_value,
        Some(domain::player::AuthoredValue {
            value: 9_000_000,
            worth_at_start: crate::contracts::player_worth(u32::from(player.ovr), 23),
        })
    );
}

/// Given a world exported from a career in Brazil, which does not say when its yearly work ran
/// When the career goes on in it
/// Then the yearly work follows Brazil, and no season has ended yet
#[test]
fn the_worlds_year_follows_the_country_an_exported_career_goes_on_in() {
    let mut game = world_awaiting_a_manager();
    begin(&mut game, "br-a").expect("the career begins");
    let opened = std::mem::take(&mut game.world_year);
    assert_eq!(opened.decided_by.as_deref(), Some("BR"));

    resume_career(&mut game, StatsState::default());

    assert_eq!(game.world_year, opened);
}

/// Given an exported world with a fast defender an author priced, stored without a rating or an
///       exact position
/// When the career goes on in it
/// Then he is a full-back, and his price is measured from what a full-back of his is worth: the
///      first reload, which would settle both, must not move it
#[test]
fn an_authors_price_is_measured_from_the_position_a_defender_really_plays() {
    let mut game = world_awaiting_a_manager();
    game.manager.hire(game.teams[0].id.clone());
    game.teams[0].manager_id = Some(game.manager.id.clone());
    let defender = &mut game.players[0];
    defender.position = Position::Defender;
    defender.natural_position = Position::Defender;
    defender.attributes.pace = 90;
    defender.attributes.stamina = 90;
    defender.ovr = 0;
    defender.market_value = 9_000_000;
    let id = defender.id.clone();

    resume_career(&mut game, StatsState::default());

    let today = game.clock.today();
    let player = game.players.iter_mut().find(|p| p.id == id).unwrap();
    assert!(!player.natural_position.is_legacy_bucket());
    crate::player_rating::refresh_player_derived(player, today);
    assert_eq!(
        player
            .authored_value
            .map(|authored| authored.worth_at_start),
        Some(crate::contracts::worth_on(player, today))
    );
}
