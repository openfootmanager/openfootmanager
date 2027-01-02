//! The two clubs the renewal and planning tests play with.

use domain::date::Day;
use domain::manager::Manager;
use domain::player::{Player, Position, SquadRole};
use domain::team::Team;

use crate::clock::GameClock;
use crate::game::Game;
use crate::leaving_the_game::FREE_AGENTS_KEPT_PER_CLUB;
use crate::test_support::uniform_attributes;

pub(crate) const TODAY: (i32, u32, u32) = (2026, 8, 3);

pub(crate) fn today() -> Day {
    Day::from_ymd(TODAY.0, TODAY.1, TODAY.2).unwrap()
}

pub(crate) fn player(
    id: &str,
    team_id: &str,
    position: Position,
    ovr: u8,
    age: i32,
    days_left: i64,
) -> Player {
    let born = format!("{}-01-01", TODAY.0 - age);
    let mut player = Player::new(
        id.to_string(),
        id.to_string(),
        id.to_string(),
        born,
        "England".to_string(),
        position,
        uniform_attributes(ovr),
    );
    player.team_id = Some(team_id.to_string());
    player.ovr = ovr;
    player.stage_wage(1_000);
    player.stage_contract_end(Some(today().add_days(days_left).to_iso()));
    player
}

pub(crate) fn free_agent(id: &str, position: Position, ovr: u8) -> Player {
    let mut agent = player(id, "ai", position, ovr, 27, 1_000);
    agent.team_id = None;
    agent.stage_contract_end(None);
    agent.stage_wage(0);
    agent
}

/// An academy player with these ratings: his own and his potential.
pub(crate) fn academy(
    id: &str,
    team_id: &str,
    position: Position,
    (ovr, potential): (u8, u8),
    age: i32,
) -> Player {
    let mut youngster = player(id, team_id, position, ovr, age, 1_000);
    youngster.squad_role = SquadRole::Youth;
    youngster.potential = potential;
    youngster
}

/// `player`, `years` old since the first of January.
pub(crate) fn aged(years: i32, mut player: Player) -> Player {
    player.date_of_birth = format!("{}-01-01", TODAY.0 - years);
    player
}

/// `agent`, who lost his club `days` before today.
pub(crate) fn waiting_for(days: i64, mut agent: Player) -> Player {
    agent.free_since = Some(today().add_days(-days).to_iso());
    agent
}

/// Adds as many free agents as the market keeps for its clubs, so that anyone else who has waited too
/// long can retire. They are marked as a package's, so they never leave for waiting themselves.
pub(crate) fn fill_the_market(game: &mut Game) {
    for n in 0..game.teams.len() * FREE_AGENTS_KEPT_PER_CLUB {
        let mut spare = free_agent(&format!("spare{n}"), Position::Midfielder, 40);
        spare.protected_from_leaving = true;
        game.players.push(spare);
    }
}

/// Has `player`'s club agree to sell him to `buyer` when the window opens.
pub(crate) fn agree_a_sale(player: &mut Player, buyer: &str) {
    let offer = serde_json::from_value(serde_json::json!({
        "id": "agreed_sale", "from_team_id": buyer, "fee": 100_000, "wage_offered": 1_000,
        "status": "PendingRegistration", "date": "2026-08-01"
    }));
    player.transfer_offers.push(offer.unwrap());
}

/// Sends `player` on loan to `borrower` until `ends_on`.
pub(crate) fn lend(player: &mut Player, borrower: &str, ends_on: Day) {
    let lender = player.team_id.replace(borrower.to_string());
    let loan = serde_json::from_value(serde_json::json!({
        "parent_team_id": lender, "loan_team_id": borrower, "start_date": "2026-08-01",
        "end_date": ends_on.to_iso(), "wage_contribution_pct": 100
    }));
    player.active_loan = Some(loan.unwrap());
}

/// Has `player`'s club agree to lend him to `borrower`, until `ends_on`, when the window opens.
pub(crate) fn agree_a_loan(player: &mut Player, borrower: &str, ends_on: Day) {
    let offer = serde_json::from_value(serde_json::json!({
        "id": "agreed_loan", "from_team_id": borrower, "parent_team_id": player.team_id,
        "start_date": "2026-08-01", "end_date": ends_on.to_iso(), "wage_contribution_pct": 100,
        "status": "PendingRegistration", "date": "2026-08-01"
    }));
    player.loan_offers.push(offer.unwrap());
}

fn team(id: &str) -> Team {
    let mut team = Team::new(
        id.to_string(),
        id.to_string(),
        id.to_uppercase(),
        "England".to_string(),
        "London".to_string(),
        "Ground".to_string(),
        20_000,
    );
    team.wage_budget = 10_000_000;
    team
}

/// Two clubs of nineteen — one over the planning target, and a senior over
/// the planning margin in every group, so nobody is needed for depth unless
/// a test says so — every contract long, rated 60, aged 26.
pub(crate) fn world() -> Game {
    let clock = GameClock::new(today().noon());
    let mut manager = Manager::new(
        "mgr".to_string(),
        "Test".to_string(),
        "Manager".to_string(),
        "1980-01-01".to_string(),
        "England".to_string(),
    );
    manager.hire("user".to_string());
    let players = ["user", "ai"].into_iter().flat_map(squad).collect();
    Game::new(
        clock,
        manager,
        vec![team("user"), team("ai")],
        players,
        vec![],
        vec![],
    )
}

/// Nineteen seniors of `club`, rated 60, aged 26, with long contracts.
fn squad(club: &str) -> Vec<Player> {
    let mut players = Vec::new();
    for (group, count) in [
        (Position::Goalkeeper, 3),
        (Position::Defender, 6),
        (Position::Midfielder, 6),
        (Position::Forward, 4),
    ] {
        for i in 0..count {
            players.push(player(
                &format!("{club}_{group:?}{i}"),
                club,
                group.clone(),
                60,
                26,
                1_000,
            ));
        }
    }
    players
}

pub(crate) fn review_day() -> u32 {
    crate::ai_tactics::review_weekday("ai")
}

/// Another AI club, with the same squad as "ai", that reviews on the same day.
pub(crate) fn add_club_reviewing_with_ai(game: &mut Game) -> String {
    let id = (0..)
        .map(|n| format!("ai{n}"))
        .find(|id| {
            crate::ai_tactics::review_weekday(id) == review_day()
                && game.teams.iter().all(|team| &team.id != id)
        })
        .unwrap();
    game.teams.push(team(&id));
    game.players.extend(squad(&id));
    id
}

/// An AI club of nineteen, with this reputation: "ai" and the user's club have 500.
pub(crate) fn add_club_of_reputation(game: &mut Game, id: &str, reputation: u32) {
    let mut club = team(id);
    club.reputation = reputation;
    game.teams.push(club);
    game.players.extend(squad(id));
}

pub(crate) fn found<'a>(game: &'a Game, id: &str) -> &'a Player {
    game.players.iter().find(|p| p.id == id).unwrap()
}

/// "ai" and a second club that reviews on the same day, each with only `keepers` senior keepers, and
/// one free keeper both can afford.
pub(crate) fn two_clubs_with_keepers(keepers: usize) -> Game {
    let mut game = world();
    let other = add_club_reviewing_with_ai(&mut game);
    for club in ["ai", other.as_str()] {
        for surplus in keepers..3 {
            let id = format!("{club}_Goalkeeper{surplus}");
            game.players.retain(|player| player.id != id);
        }
    }
    game.players
        .push(free_agent("free_keeper", Position::Goalkeeper, 70));
    game
}

/// How many days apart the days are on which clubs take their turns.
pub(crate) const DAILY: i64 = 1;
pub(crate) const WEEKLY: i64 = 7;

/// The club that signs "free_keeper" if `step` is played today and on nineteen later days, each
/// time from the same squads.
pub(crate) fn signings_on_20_days(
    game: &Game,
    days_apart: i64,
    step: fn(&mut Game),
) -> Vec<String> {
    (0..20)
        .map(|turn| {
            let mut day = game.clone();
            day.clock.advance_days(turn * days_apart);
            step(&mut day);
            let keeper = day.players.iter().find(|p| p.id == "free_keeper").unwrap();
            keeper.team_id.clone().expect("a club signs him")
        })
        .collect()
}

pub(crate) fn assert_list_order_changes_no_signing(
    game: &Game,
    days_apart: i64,
    step: fn(&mut Game),
) {
    let mut reordered = game.clone();
    reordered.teams.reverse();
    assert_eq!(
        signings_on_20_days(game, days_apart, step),
        signings_on_20_days(&reordered, days_apart, step)
    );
}

pub(crate) fn assert_replaying_repeats_the_signings(
    game: &Game,
    days_apart: i64,
    step: fn(&mut Game),
) {
    assert_eq!(
        signings_on_20_days(game, days_apart, step),
        signings_on_20_days(game, days_apart, step)
    );
}

pub(crate) fn assert_each_club_signs_him_some_day(
    game: &Game,
    days_apart: i64,
    step: fn(&mut Game),
) {
    let signings = signings_on_20_days(game, days_apart, step);
    // The user's club comes first, then the two of `two_clubs_with_keepers`.
    for club in &game.teams[1..3] {
        assert!(signings.contains(&club.id), "{} never", club.id);
    }
}

pub(crate) fn contract_end(game: &Game, id: &str) -> String {
    game.players
        .iter()
        .find(|p| p.id == id)
        .unwrap()
        .contract_end()
        .unwrap()
        .to_string()
}
