use super::evaluate_transfer_market;
use crate::clock::GameClock;
use crate::game::Game;
use chrono::{NaiveDate, TimeZone, Utc};
use domain::manager::Manager;
use domain::player::{
    LoanOfferStatus, Player, PlayerAttributes, PlayerMovementKind, Position, TransferOfferStatus,
};
use domain::season::TransferWindowStatus;
use domain::team::Team;

pub(super) fn make_team(id: &str, name: &str, reputation: u32) -> Team {
    let mut team = Team::new(
        id.to_string(),
        name.to_string(),
        name[..3].to_string(),
        "England".to_string(),
        "Testville".to_string(),
        format!("{} Ground", name),
        25_000,
    );
    team.reputation = reputation;
    team.finance = 5_000_000;
    team.transfer_budget = 5_000_000;
    team.wage_budget = 2_000_000;
    team
}

pub(super) fn sample_attributes() -> PlayerAttributes {
    PlayerAttributes {
        pace: 68,
        stamina: 66,
        strength: 64,
        agility: 67,
        passing: 65,
        shooting: 72,
        tackling: 38,
        dribbling: 69,
        defending: 35,
        positioning: 66,
        vision: 63,
        decisions: 61,
        composure: 62,
        aggression: 48,
        teamwork: 58,
        leadership: 44,
        handling: 12,
        reflexes: 14,
        aerial: 40,
    }
}

pub(super) fn make_game() -> Game {
    let clock = GameClock::new(Utc.with_ymd_and_hms(2026, 1, 12, 12, 0, 0).unwrap());
    let mut manager = Manager::new(
        "mgr-user".to_string(),
        "Alex".to_string(),
        "Boss".to_string(),
        "1980-01-01".to_string(),
        "England".to_string(),
    );
    manager.hire("team1".to_string());

    let mut player = Player::new(
        "player-award".to_string(),
        "Golden".to_string(),
        "Golden Boot".to_string(),
        "1998-04-01".to_string(),
        "England".to_string(),
        Position::Forward,
        sample_attributes(),
    );
    player.team_id = Some("team1".to_string());
    player.market_value = 600_000;
    player.stage_wage(18_000);
    player.morale = 58;
    player.stage_contract_end(Some("2027-06-30".to_string()));
    player.stats.appearances = 6;
    player.stats.goals = 19;

    let mut game = Game::new(
        clock,
        manager,
        vec![
            make_team("team1", "Alpha FC", 620),
            make_team("team2", "Beta FC", 690),
        ],
        vec![player],
        vec![],
        vec![],
    );
    game.season_context.transfer_window.status = TransferWindowStatus::Open;
    game
}

#[test]
fn evaluate_transfer_market_targets_award_leaderboard_user_player() {
    let mut game = make_game();

    evaluate_transfer_market(&mut game);

    let player = game
        .players
        .iter()
        .find(|player| player.id == "player-award")
        .expect("award leaderboard player should exist");

    assert!(
        player.transfer_offers.iter().any(|offer| {
            offer.from_team_id == "team2" && offer.status == TransferOfferStatus::Pending
        }),
        "Award-leaderboard players should attract AI bids even when their base transfer-interest score is otherwise too low"
    );
    assert!(
        game.messages
            .iter()
            .any(|message| { message.context.player_id.as_deref() == Some("player-award") }),
        "The incoming bid should surface through the usual inbox flow"
    );
}

/// Given two clubs able to buy the user's standout player, one in a league the player does not follow
/// When the transfer market runs on two days
/// Then both bid for him
#[test]
fn a_club_the_player_does_not_follow_shops_the_market_too() {
    use domain::league::{League, StandingEntry};

    let mut game = make_game();
    game.teams.push(make_team("team3", "Gamma FC", 700));
    let league = |id: &str, clubs: &[&str]| League {
        id: id.to_string(),
        standings: clubs
            .iter()
            .map(|club| StandingEntry::new((*club).to_string()))
            .collect(),
        ..Default::default()
    };
    game.competitions = vec![
        league("followed-league", &["team1", "team3"]),
        league("unfollowed-league", &["team2"]),
    ];
    game.active_competition_ids = vec!["followed-league".to_string()];

    evaluate_transfer_market(&mut game);
    // One new bid a day for one player: the second club gets its turn on the next.
    game.clock.current_date += chrono::Duration::days(1);
    evaluate_transfer_market(&mut game);

    let player = game
        .players
        .iter()
        .find(|player| player.id == "player-award")
        .expect("award leaderboard player should exist");
    for club in ["team3", "team2"] {
        assert!(
            player
                .transfer_offers
                .iter()
                .any(|offer| offer.from_team_id == club),
            "{club} did not bid"
        );
    }
}

// Shared fixtures for the acceptance routes, with enough depth to permit a departure.
pub(super) fn acceptance_game(owner: &str, deferred: bool) -> Game {
    let mut game = make_game();
    game.players[0].team_id = Some(owner.to_string());
    game.players[0].loan_listed = true;
    for (position, count) in [
        (Position::Goalkeeper, 3),
        (Position::Defender, 5),
        (Position::Midfielder, 5),
        (Position::Forward, 3),
    ] {
        for index in 0..count {
            let mut player = Player::new(
                format!("depth-{position:?}-{index}"),
                "Depth".into(),
                "Player".into(),
                "1998-01-01".into(),
                "England".into(),
                position.clone(),
                sample_attributes(),
            );
            player.team_id = Some(owner.to_string());
            game.players.push(player);
        }
    }
    if deferred {
        game.season_context.transfer_window.status = TransferWindowStatus::Closed;
        game.season_context.transfer_window.opens_on = Some("2026-07-02".into());
    }
    game
}

pub(super) fn incoming_transfer(game: &mut Game) -> String {
    super::bids::upsert_transfer_offer(
        &mut game.players[0],
        "team2",
        600_000,
        TransferOfferStatus::Pending,
        "2026-01-12",
        None,
        1,
        None,
        None,
    )
    .id
    .clone()
}

pub(super) fn incoming_loan(game: &mut Game) -> String {
    super::loans::upsert_loan_offer(
        &mut game.players[0],
        "team2",
        "team1",
        "2026-01-12",
        "2026-12-20",
        60,
        Some(600_000),
        domain::player::LoanOfferStatus::Pending,
        "2026-01-12",
    )
}

pub(super) fn assert_acceptance_notice<'a>(
    game: &'a Game,
    key: &str,
    start: &str,
) -> &'a domain::message::InboxMessage {
    assert_eq!(game.messages.len(), 1, "one notice for the agreed deal");
    let message = &game.messages[0];
    assert_eq!(message.body_key.as_deref(), Some(key));
    assert_eq!(message.context.player_id.as_deref(), Some("player-award"));
    assert_eq!(message.context.team_id.as_deref(), Some("team1"));
    assert_eq!(
        message.i18n_params.get("player").map(String::as_str),
        Some("Golden Boot")
    );
    if !start.is_empty() {
        assert_eq!(
            message.i18n_params.get("start").map(String::as_str),
            Some(start)
        );
    }
    assert_eq!(message.category, domain::message::MessageCategory::Transfer);
    assert_eq!(
        message.sender_key.as_deref(),
        Some("be.sender.transferCommittee")
    );
    assert_eq!(
        message.sender_role_key.as_deref(),
        Some("be.role.directorOfFootball")
    );
    assert!(game.emitted_events.contains(&message.id));
    message
}

fn squad_player(id: &str, club: &str, position: Position, wage: u32) -> Player {
    let mut player = Player::new(
        id.to_string(),
        id.to_string(),
        id.to_string(),
        "1998-04-01".to_string(),
        "England".to_string(),
        position,
        sample_attributes(),
    );
    player.team_id = Some(club.to_string());
    player.stage_wage(wage);
    player.stage_contract_end(Some("2028-06-30".to_string()));
    player.market_value = 100_000;
    player
}

/// A senior squad that can spare one forward: two keepers, five defenders, five midfielders and
/// three forwards, each on a token wage.
pub(super) fn full_squad(club: &str) -> Vec<Player> {
    [
        (Position::Goalkeeper, 2),
        (Position::Defender, 5),
        (Position::Midfielder, 5),
        (Position::Forward, 3),
    ]
    .into_iter()
    .flat_map(|(position, count)| (0..count).map(move |index| (position.clone(), index)))
    .map(|(position, index)| {
        squad_player(&format!("{club}-{position:?}{index}"), club, position, 100)
    })
    .collect()
}

/// A forward on the transfer list with a contract about to end: the AI clubs go for him.
pub(super) fn bargain(id: &str, club: &str, wage: u32) -> Player {
    let mut player = squad_player(id, club, Position::Forward, wage);
    player.transfer_listed = true;
    player.stage_contract_end(Some("2026-02-20".to_string()));
    player.market_value = 1_200_000;
    player
}

/// Given buyer "b" signs club "a"'s expensive bargain first, and "a" is then over its wage budget
/// only if its bill is still the one from before the sale, When the sweep reaches "a", Then "a"
/// signs "c"'s bargain: the bill it is held to is the one after the sale. A bill left from before
/// the sweep would refuse him.
#[test]
fn a_club_that_just_sold_is_held_to_the_wage_bill_it_has_after_the_sale() {
    let mut game = make_game();
    // Beta must buy before Atlas checks its wage bill on 12 January.
    game.seed = 7;
    game.players.clear();
    game.teams = vec![
        make_team("team1", "Alpha FC", 700),
        make_team("b", "Beta FC", 700),
        make_team("a", "Atlas FC", 700),
        make_team("c", "Cobra FC", 700),
    ];
    game.teams[2].wage_budget = 50_000;
    for club in ["b", "c"] {
        game.teams
            .iter_mut()
            .find(|t| t.id == club)
            .unwrap()
            .wage_budget = 50_000_000;
    }
    for club in ["b", "a", "c"] {
        game.players.extend(full_squad(club));
    }
    game.players.push(bargain("sold-by-a", "a", 80_000));
    game.players.push(bargain("sold-by-c", "c", 20_000));

    evaluate_transfer_market(&mut game);

    let club_of = |id: &str| {
        game.players
            .iter()
            .find(|player| player.id == id)
            .and_then(|player| player.team_id.clone())
    };
    assert_eq!(
        club_of("sold-by-a").as_deref(),
        Some("b"),
        "the first sale did not happen"
    );
    assert_eq!(club_of("sold-by-c").as_deref(), Some("a"));
}

/// Given a buyer whose wage bill leaves room for a modest player but not for the dearest one,
/// and two bargains at one club, the dearer listed first and so the top-scored,
/// When the sweep reaches the buyer,
/// Then it signs the modest one: the board's refusal of the dear one is seen when the buyer picks,
///      not after it has spent its one approach on him. Read as an empty bill, the dear one
///      would pass that check, be picked, and be refused at the signing.
#[test]
fn a_buyer_moves_on_from_a_target_its_board_would_refuse() {
    let mut game = make_game();
    game.players.clear();
    game.teams = vec![
        make_team("team1", "Alpha FC", 700),
        make_team("a", "Atlas FC", 700),
        make_team("c", "Cobra FC", 700),
    ];
    for club in ["a", "c"] {
        game.players.extend(full_squad(club));
    }
    let mut dear = bargain("dear", "c", 20_000);
    dear.market_value = 3_000_000;
    dear.ovr = 80;
    let mut modest = bargain("modest", "c", 20_000);
    modest.ovr = 50;
    let wage_for_a = |game: &Game, player: &Player| {
        i64::from(
            super::execution::buyers_standard_terms(game, player, "a", 0)
                .expect("the buyer can be given a standard contract")
                .1,
        )
    };
    let (dear_wage, modest_wage) = (wage_for_a(&game, &dear), wage_for_a(&game, &modest));
    assert!(
        dear_wage > modest_wage,
        "the dear target must cost more to pay"
    );

    // The budget puts the soft cap (110%) just above the dear wage, so on an empty bill he passes;
    // the bill is then set so exactly the modest wage still fits under the cap and the dear one
    // does not.
    let budget = dear_wage * 100 / 110 + 1;
    let cap = budget * 110 / 100;
    let bill = cap - modest_wage;
    assert!(
        bill <= budget && bill + dear_wage > cap,
        "the numbers must separate the two"
    );
    game.teams[1].wage_budget = budget;
    game.teams[1].transfer_budget = 50_000_000;
    game.teams[1].finance = 50_000_000;
    let squad_bill = crate::finances::calc_wages(&game, "a");
    let anchor_wage = u32::try_from(bill - squad_bill)
        .expect("the squad alone must not already cost more than the bill the test sets");
    game.players.push(squad_player(
        "anchor",
        "a",
        Position::Midfielder,
        anchor_wage,
    ));
    game.players.push(dear);
    game.players.push(modest);
    assert_eq!(crate::finances::calc_wages(&game, "a"), bill);

    evaluate_transfer_market(&mut game);

    let club_of = |id: &str| {
        game.players
            .iter()
            .find(|player| player.id == id)
            .and_then(|player| player.team_id.clone())
    };
    assert_eq!(club_of("dear").as_deref(), Some("c"));
    assert_eq!(club_of("modest").as_deref(), Some("a"));
}

/// Club "a"'s listed bargain, with an open bid and an open loan request from `bidder`, after the
/// day's market in which club "b" buys him.
fn market_sale_with_open_talks_from(bidder: &str) -> Game {
    let mut game = make_game();
    // Beta must buy before Cobra can win the player it may already be bidding for.
    game.seed = 7;
    game.players.clear();
    game.teams = vec![
        make_team("team1", "Alpha FC", 700),
        make_team("b", "Beta FC", 700),
        make_team("a", "Atlas FC", 700),
        make_team("c", "Cobra FC", 700),
    ];
    game.teams[1].wage_budget = 50_000_000;
    for club in ["b", "a"] {
        game.players.extend(full_squad(club));
    }
    let mut wanted = bargain("wanted", "a", 20_000);
    wanted.transfer_offers.push(
        serde_json::from_value(serde_json::json!({
            "id": "user-bid", "from_team_id": bidder, "fee": 900_000,
            "wage_offered": 0, "status": "Pending", "date": "2026-01-10"
        }))
        .unwrap(),
    );
    wanted.loan_offers.push(
        serde_json::from_value(serde_json::json!({
            "id": "user-loan", "from_team_id": bidder, "parent_team_id": "a",
            "start_date": "2026-01-12", "end_date": "2026-06-30",
            "wage_contribution_pct": 50, "status": "Pending", "date": "2026-01-10"
        }))
        .unwrap(),
    );
    game.players.push(wanted);

    evaluate_transfer_market(&mut game);
    game
}

fn talks_closed_letters(game: &Game) -> Vec<&domain::message::InboxMessage> {
    game.messages
        .iter()
        .filter(|message| {
            message.subject_key.as_deref() == Some("be.msg.talksClosedBySale.subject")
        })
        .collect()
}

/// Given the user still negotiating with club "a" for its listed bargain, a bid and a loan request
///      both open, When club "b" buys him in the day's market,
/// Then both are withdrawn that day, as when the user's own deals complete: left open, the talks
///      went on with "a" over a player now at "b" (#1251).
#[test]
fn a_sale_in_the_market_closes_the_other_open_talks_on_the_player() {
    let game = market_sale_with_open_talks_from("team1");

    let wanted = game.players.iter().find(|p| p.id == "wanted").unwrap();
    assert_eq!(
        wanted.team_id.as_deref(),
        Some("b"),
        "the sale did not happen"
    );
    let user_bid = wanted
        .transfer_offers
        .iter()
        .find(|o| o.id == "user-bid")
        .unwrap();
    assert_eq!(user_bid.status, TransferOfferStatus::Withdrawn);
    assert_eq!(user_bid.closed_on.as_deref(), Some("2026-01-12"));
    let user_loan = wanted
        .loan_offers
        .iter()
        .find(|o| o.id == "user-loan")
        .unwrap();
    assert_eq!(user_loan.status, LoanOfferStatus::Withdrawn);
    assert_eq!(user_loan.closed_on.as_deref(), Some("2026-01-12"));
}

/// Given the same: the user's bid and loan request with "a" are open, When "b" buys the player,
/// Then the user gets one letter for the sale, naming the player, the buying club and its fee:
///      the talks used to vanish from the transfer screens without a word (#1256).
#[test]
fn the_user_is_told_once_when_another_clubs_purchase_ends_their_talks() {
    let game = market_sale_with_open_talks_from("team1");

    let letters = talks_closed_letters(&game);
    assert_eq!(
        letters.len(),
        1,
        "one letter for the sale, not one per approach"
    );
    let wanted = game.players.iter().find(|p| p.id == "wanted").unwrap();
    let fee = wanted
        .movement_history
        .iter()
        .find(|entry| entry.kind == PlayerMovementKind::PermanentTransfer)
        .and_then(|entry| entry.fee)
        .expect("the sale records its fee");
    assert_eq!(letters[0].i18n_params["player"], wanted.full_name);
    assert_eq!(letters[0].i18n_params["buyer"], "Beta FC");
    assert_eq!(letters[0].i18n_params["fee"], fee.to_string());
    assert_eq!(letters[0].context.player_id.as_deref(), Some("wanted"));
    // The card is the club that signed him, not the user's own.
    assert_eq!(letters[0].context.team_id.as_deref(), Some("b"));
    assert_eq!(letters[0].context.team_name.as_deref(), Some("Beta FC"));
}

/// Given the open talks are another AI club's ("c"), When "b" buys the player,
/// Then they are withdrawn and the user is told nothing: they were not the user's.
#[test]
fn another_clubs_talks_ended_by_a_purchase_send_the_user_no_letter() {
    let game = market_sale_with_open_talks_from("c");

    let wanted = game.players.iter().find(|p| p.id == "wanted").unwrap();
    assert_eq!(
        wanted.team_id.as_deref(),
        Some("b"),
        "the sale did not happen"
    );
    assert_eq!(
        wanted.transfer_offers[0].status,
        TransferOfferStatus::Withdrawn
    );
    assert!(talks_closed_letters(&game).is_empty());
}

/// A forward at "owner" with no contract end, so only morale, playing time, the clubs'
/// reputations and the list decide how open he is to a move.
fn mover(morale: u8, appearances: u32) -> Player {
    let mut player = squad_player("mover", "owner", Position::Forward, 100);
    player.stage_contract_end(None);
    player.morale = morale;
    player.stats.appearances = appearances;
    player
}

fn openness_towards(player: &Player, buyer_reputation: u32) -> i32 {
    super::player_move_openness_score(
        NaiveDate::from_ymd_opt(2026, 8, 1).unwrap(),
        player,
        &make_team("owner", "Owner FC", 500),
        &make_team("buyer", "Buyer FC", buyer_reputation),
    )
}

/// Given an unlisted player with ten appearances, on morale 50 and with no contract end, and a
///       buyer 100 above his club in reputation
/// When his openness to the move is scored
/// Then it is 25: 10 for middling morale and 15 for the step up, each counted once.
#[test]
fn a_middling_morale_and_a_step_up_make_a_player_somewhat_open_to_a_move() {
    assert_eq!(openness_towards(&mover(50, 10), 600), 25);
}

/// Given a contented player (morale 70) with one appearance, and a buyer of his club's standing
/// When his openness to the move is scored
/// Then it is 15, all of it for the lack of playing time.
#[test]
fn a_player_without_games_is_open_to_a_move_for_that_alone() {
    assert_eq!(openness_towards(&mover(70, 1), 500), 15);
}

/// Given a contented regular starter (morale 70, ten appearances), and a buyer 250 above his
///       club in reputation
/// When his openness to the move is scored
/// Then it is 25, all of it for the big step up.
#[test]
fn a_big_step_up_makes_a_contented_player_open_to_a_move() {
    assert_eq!(openness_towards(&mover(70, 10), 750), 25);
}

/// Given an unlisted fringe player valued 1,000,000 on a long contract, contented, with no
///       games (15) and a buyer 250 above his club in reputation (25): openness exactly 40
/// When his club sets its asking price
/// Then it is 1,100,000: the 120% an unlisted player costs, less a tenth for his openness.
#[test]
fn an_open_player_lowers_the_asking_price_by_a_tenth() {
    let mut player = mover(70, 0);
    player.stage_contract_end(Some("2028-06-30".to_string()));
    player.market_value = 1_000_000;
    assert_eq!(openness_towards(&player, 750), 40);

    let asking = super::minimum_acceptable_fee(
        NaiveDate::from_ymd_opt(2026, 8, 1).unwrap(),
        &player,
        &make_team("owner", "Owner FC", 500),
        &make_team("buyer", "Buyer FC", 750),
    );

    assert_eq!(asking, 1_100_000);
}

/// Given a fringe player, when morale rises past 40, then the seller's discount ends.
#[test]
fn the_seller_discounts_a_player_at_forty() {
    let mut game = make_game();
    let player = &mut game.players[0];
    let fees = [40, 41].map(|morale| {
        player.morale = morale;
        super::minimum_acceptable_fee(
            game.clock.current_date.date_naive(),
            player,
            &game.teams[0],
            &game.teams[1],
        )
    });
    assert_eq!(fees, [690_000, 720_000]);
}

/// Given a buying club, when morale crosses 45, then the incoming bid discount ends.
#[test]
fn the_buyer_discounts_a_player_through_forty_five() {
    let mut game = make_game();
    let player = &mut game.players[0];
    let fees = [45, 46].map(|morale| {
        player.morale = morale;
        super::suggested_incoming_fee(game.clock.current_date.date_naive(), player)
    });
    assert_eq!(fees, [570_000, 600_000]);
}

/// Given a listed loan, when morale rises past 55, then interest loses five points.
#[test]
fn loan_interest_is_higher_through_fifty_five() {
    let mut game = make_game();
    let player = &mut game.players[0];
    player.loan_listed = true;
    let [lower, higher] = [55, 56].map(|morale| {
        player.morale = morale;
        super::incoming_loan_interest_score(player, super::LoanOutlook::Established)
    });
    assert_eq!(lower, higher + 5);
}
