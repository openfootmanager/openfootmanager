#[path = "contracts_tests/extension_terms.rs"]
mod extension_terms;
#[path = "contracts_tests/renewal_feedback.rs"]
mod renewal_feedback;
#[path = "contracts_tests/renewal_terms.rs"]
mod renewal_terms;

use domain::date::Day;
use domain::manager::Manager;
use domain::player::{
    ActiveLoan, ContractExitIntent, ContractRenewalState, Player, PlayerAttributes, Position,
    RenewalSessionStatus,
};
use domain::season::TransferWindowStatus;
use domain::staff::{Staff, StaffAttributes, StaffRole};
use domain::team::{FinancialTransactionKind, Team};
use ofm_core::clock::GameClock;
use ofm_core::contracts::{
    ContractWarningStage, DelegatedRenewalOptions, DelegatedRenewalResultStatus, RenewalDecision,
    RenewalOffer, clear_contract_exit_intent, contract_warning_stages, delegate_renewals,
    evaluate_renewal_offer, free_agent_expected_wage, free_agent_opening_offer,
    has_let_expire_intent, offer_free_agent_contract, preview_contract_termination,
    project_free_agent_contract_impact, project_renewal_financial_impact, propose_renewal,
    set_contract_exit_intent, terminate_contract_now,
};
use ofm_core::finances::calc_wages;
use ofm_core::game::{Game, ScoutedPlayer};
use ofm_core::player_knowledge::VisibleExpectedWage;
use proptest::prelude::*;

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
        aggression: 60,
        teamwork: 60,
        leadership: 60,
        handling: 30,
        reflexes: 30,
        aerial: 60,
    }
}

fn make_player() -> Player {
    let mut player = Player::new(
        "player-1".to_string(),
        "J. Smith".to_string(),
        "John Smith".to_string(),
        "2000-01-01".to_string(),
        "England".to_string(),
        Position::Forward,
        default_attrs(),
    );
    player.team_id = Some("team-1".to_string());
    player.stage_contract_end(Some("2026-10-15".to_string()));
    player.stage_wage(12_000);
    player.morale = 75;
    player.market_value = 350_000;
    // Rated 67: what a 26-year-old of that rating asks is the 14,000 these tests were written
    // around (his worth is 2,693,400, a wage of 13,467, +5% under 28, to the nearest 500).
    player.ovr = 67;
    player
}

fn make_player_with(id: &str, wage: u32, contract_end: &str) -> Player {
    let mut player = make_player();
    player.id = id.to_string();
    player.match_name = id.to_string();
    player.full_name = format!("Player {}", id);
    player.stage_wage(wage);
    player.stage_contract_end(Some(contract_end.to_string()));
    player
}

fn make_player_with_position(id: &str, position: Position) -> Player {
    let mut player = make_player_with(id, 12_000, "2026-10-15");
    player.position = position.clone();
    player.natural_position = position;
    player
}

fn make_team() -> Team {
    let mut team = Team::new(
        "team-1".to_string(),
        "Alpha FC".to_string(),
        "ALP".to_string(),
        "England".to_string(),
        "London".to_string(),
        "Alpha Ground".to_string(),
        30_000,
    );
    team.manager_id = Some("manager-1".to_string());
    team.reputation = 50;
    team.wage_budget = 50_000;
    team
}

fn make_assistant_manager() -> Staff {
    let mut staff = Staff::new(
        "staff-1".to_string(),
        "Alex".to_string(),
        "Assistant".to_string(),
        "1985-01-01".to_string(),
        StaffRole::AssistantManager,
        StaffAttributes {
            coaching: 82,
            judging_ability: 76,
            judging_potential: 74,
            physiotherapy: 30,
        },
    );
    staff.team_id = Some("team-1".to_string());
    staff
}

fn make_game() -> Game {
    let clock = GameClock::new(Day::from_ymd(2026, 8, 1).unwrap().noon());
    let mut manager = Manager::new(
        "manager-1".to_string(),
        "Jane".to_string(),
        "Doe".to_string(),
        "1980-01-01".to_string(),
        "England".to_string(),
    );
    manager.hire("team-1".to_string());

    Game::new(
        clock,
        manager,
        vec![make_team()],
        vec![make_player()],
        vec![],
        vec![],
    )
}

/// A sound squad of fifteen seniors on no wage around player-1, so the club
/// can let any one of its players go without falling below the squad floor —
/// for tests about the wage policy or a termination itself, which the floor
/// would otherwise overrule. No wage, so the bill is unchanged.
fn give_squad_depth(game: &mut Game) {
    for ((group, _), count) in ofm_core::squad_floor::MIN_PLAYERS_PER_GROUP
        .into_iter()
        .zip([2, 5, 5, 3])
    {
        for index in 0..count {
            let id = format!("depth-{group:?}-{index}");
            let mut player = make_player_with(&id, 0, "2030-06-30");
            player.position = group.clone();
            player.natural_position = group.clone();
            game.players.push(player);
        }
    }
}

/// A club past its wage cap (budget 50,000) whose `keepers` keepers all earn 48,000 on contracts
/// that end this season (on no other keeper), with a sound squad of every other position on no wage
/// and long contracts, and the user as its manager.
fn club_whose_keepers_all_expire(keepers: usize) -> Game {
    let mut game = make_game();
    game.teams[0].wage_budget = 50_000;
    game.players.clear();
    for index in 0..keepers {
        let mut keeper = make_player_with(&format!("gk-{index}"), 48_000, "2026-10-15");
        keeper.position = Position::Goalkeeper;
        keeper.natural_position = Position::Goalkeeper;
        game.players.push(keeper);
    }
    for ((group, _), count) in ofm_core::squad_floor::MIN_PLAYERS_PER_GROUP
        .into_iter()
        .zip([0, 5, 5, 3])
    {
        for index in 0..count {
            let mut player = make_player_with(&format!("depth-{group:?}-{index}"), 0, "2030-06-30");
            player.position = group.clone();
            player.natural_position = group.clone();
            game.players.push(player);
        }
    }
    game
}

fn make_squad_game() -> Game {
    let mut game = make_game();
    game.players = vec![
        make_player_with_position("gk-1", Position::Goalkeeper),
        make_player_with_position("player-1", Position::Forward),
        make_player_with_position("player-2", Position::Forward),
        make_player_with_position("player-3", Position::Defender),
        make_player_with_position("player-4", Position::Defender),
        make_player_with_position("player-5", Position::Defender),
        make_player_with_position("player-6", Position::Defender),
        make_player_with_position("player-7", Position::Midfielder),
        make_player_with_position("player-8", Position::Midfielder),
        make_player_with_position("player-9", Position::Midfielder),
        make_player_with_position("player-10", Position::Midfielder),
        make_player_with_position("player-11", Position::Forward),
    ];
    game.teams[0].starting_xi_ids = game
        .players
        .iter()
        .take(11)
        .map(|player| player.id.clone())
        .collect();
    game
}

fn make_free_agent() -> Player {
    let mut player = make_player();
    player.id = "free-agent-1".to_string();
    player.match_name = "F. Agent".to_string();
    player.full_name = "Free Agent".to_string();
    player.team_id = None;
    player.stage_contract_end(None);
    player.stage_wage(0);
    player.market_value = 600_000;
    // Rated 35: a 26-year-old worth 735,000, who asks 4,000 (a wage of 3,675, +5% under 28).
    player.ovr = 35;
    player
}

fn make_free_agent_game() -> Game {
    let mut game = make_game();
    game.players = vec![make_free_agent()];
    game.season_context.transfer_window.status = TransferWindowStatus::Open;
    game
}

/// Given a three-year renewal accepted by the user in August 2026
/// When the signing completes through its public entry point
/// Then its contract ends on 30 June 2029.
#[test]
fn accepted_offer_updates_wage_and_term_correctly() {
    let mut game = make_game();

    let outcome = propose_renewal(
        &mut game,
        "player-1",
        RenewalOffer {
            weekly_wage: 15_000,
            contract_years: 3,
        },
    )
    .expect("renewal should succeed");

    assert!(matches!(outcome.decision, RenewalDecision::Accepted));
    assert!(outcome.feedback.is_some());
    let player = game.players.iter().find(|p| p.id == "player-1").unwrap();
    assert_eq!(player.wage(), 15_000);
    assert_eq!(player.contract_end(), Some("2029-06-30"));
}

/// `RenewalOffer.weekly_wage`, `player.wage` and the finance wage bill are one unit: weekly.
/// The projection the renewal screen shows must be the bill finance then charges.
#[test]
fn accepted_renewal_wage_is_the_weekly_figure_finance_charges() {
    let mut game = make_game();
    let bill_before = calc_wages(&game, "team-1");
    let projection = project_renewal_financial_impact(&game, "player-1", 15_000)
        .expect("projection should succeed");

    propose_renewal(
        &mut game,
        "player-1",
        RenewalOffer {
            weekly_wage: 15_000,
            contract_years: 3,
        },
    )
    .expect("renewal should succeed");

    let bill_after = calc_wages(&game, "team-1");
    assert_eq!(bill_after - bill_before, 15_000 - 12_000);
    assert_eq!(projection.current_weekly_wage_spend, bill_before);
    assert_eq!(projection.projected_weekly_wage_spend, bill_after);
}

#[test]
fn let_expire_intent_persists_and_can_be_cleared() {
    let mut game = make_game();

    set_contract_exit_intent(&mut game, "player-1", Some("manager_choice".to_string()))
        .expect("exit intent should be set");

    let player = game.players.iter().find(|p| p.id == "player-1").unwrap();
    assert!(has_let_expire_intent(player));
    let state = player.morale_core.renewal_state.as_ref().unwrap();
    assert_eq!(state.status, RenewalSessionStatus::Blocked);
    assert!(matches!(
        state.exit_intent,
        Some(ContractExitIntent::LetExpire { .. })
    ));

    clear_contract_exit_intent(&mut game, "player-1").expect("exit intent should clear");

    let player = game.players.iter().find(|p| p.id == "player-1").unwrap();
    assert!(!has_let_expire_intent(player));
    assert_eq!(
        player.morale_core.renewal_state.as_ref().unwrap().status,
        RenewalSessionStatus::Idle
    );
}

#[test]
fn borrowed_player_contract_actions_are_not_owned_by_borrowing_club() {
    let mut game = make_game();
    game.players[0].team_id = Some("team-1".to_string());
    game.players[0].active_loan = Some(ActiveLoan {
        parent_team_id: "team-2".to_string(),
        loan_team_id: "team-1".to_string(),
        start_date: "2026-08-01".to_string(),
        end_date: "2027-01-01".to_string(),
        wage_contribution_pct: 75,
        buy_option_fee: None,
        previous_seasons_minutes: 0,
        previous_seasons_appearances: 0,
        loan_start_minutes: 0,
        loan_start_appearances: 0,
        development_reported_minutes: 0,
        development_reported_appearances: 0,
    });

    let renewal_error = propose_renewal(
        &mut game,
        "player-1",
        RenewalOffer {
            weekly_wage: 15_000,
            contract_years: 3,
        },
    )
    .expect_err("borrowing club should not be able to renew parent-club contract");
    assert_eq!(renewal_error, "be.error.contracts.playerNotOwnedByClub");

    let exit_error = set_contract_exit_intent(&mut game, "player-1", None)
        .expect_err("borrowing club should not be able to set contract exit intent");
    assert_eq!(exit_error, "be.error.contracts.playerNotOwnedByClub");

    let projection_error = project_renewal_financial_impact(&game, "player-1", 15_000)
        .expect_err("borrowing club should not be able to project parent-club renewal finances");
    assert_eq!(projection_error, "be.error.contracts.playerNotOwnedByClub");

    let termination_error = preview_contract_termination(&game, "player-1")
        .expect_err("borrowing club should not be able to terminate parent-club contract");
    assert_eq!(termination_error, "be.error.contracts.playerNotOwnedByClub");
}

#[test]
fn loaned_out_player_termination_is_blocked_until_loan_ends() {
    let mut game = make_game();
    game.players[0].team_id = Some("team-2".to_string());
    game.players[0].active_loan = Some(ActiveLoan {
        parent_team_id: "team-1".to_string(),
        loan_team_id: "team-2".to_string(),
        start_date: "2026-08-01".to_string(),
        end_date: "2027-01-01".to_string(),
        wage_contribution_pct: 75,
        buy_option_fee: None,
        previous_seasons_minutes: 0,
        previous_seasons_appearances: 0,
        loan_start_minutes: 0,
        loan_start_appearances: 0,
        development_reported_minutes: 0,
        development_reported_appearances: 0,
    });

    let projection = project_renewal_financial_impact(&game, "player-1", 15_000)
        .expect("parent club should still own renewal financial projections");
    assert_eq!(projection.current_annual_wage_bill, 3_000);
    assert_eq!(projection.projected_annual_wage_bill, 3_750);
    assert_eq!(projection.current_weekly_wage_spend, 3_000);
    assert_eq!(projection.projected_weekly_wage_spend, 3_750);

    let error = preview_contract_termination(&game, "player-1")
        .expect_err("active loans should block contract termination");

    assert_eq!(error, "be.error.contracts.playerOnActiveLoan");
}

#[test]
fn termination_preview_reports_severance_and_squad_safety() {
    let game = make_squad_game();

    let preview = preview_contract_termination(&game, "player-1").expect("preview");

    assert_eq!(preview.player_id, "player-1");
    assert_eq!(preview.severance_cost, 132_000);
    assert!(preview.squad_safety.can_field_matchday_squad);
    assert_eq!(preview.squad_safety.projected_roster_size, 11);
}

#[test]
fn terminate_contract_now_releases_player_and_charges_severance() {
    let mut game = make_squad_game();
    give_squad_depth(&mut game);
    let original_finance = game.teams[0].finance;

    let result = terminate_contract_now(&mut game, "player-1").expect("termination succeeds");

    assert_eq!(result.severance_cost, 132_000);
    let player = game.players.iter().find(|p| p.id == "player-1").unwrap();
    assert_eq!(player.team_id, None);
    assert_eq!(player.contract_end(), None);
    assert_eq!(player.wage(), 0);
    assert!(
        !game.teams[0]
            .starting_xi_ids
            .contains(&"player-1".to_string())
    );
    assert_eq!(game.teams[0].finance, original_finance - 132_000);
    assert_eq!(game.teams[0].season_expenses, 132_000);
    assert_eq!(
        game.teams[0].financial_ledger.last().unwrap().description,
        "be.msg.contractTerminated.ledgerDescription?player=player-1"
    );
    assert_eq!(
        game.teams[0].financial_ledger.last().unwrap().kind,
        FinancialTransactionKind::ContractTermination
    );
    let message = game
        .messages
        .iter()
        .find(|message| message.id == "contract_terminated_player-1_2026-08-01_1")
        .expect("termination should create an inbox message");
    assert_eq!(
        message.subject_key.as_deref(),
        Some("be.msg.contractTerminated.subject")
    );
    assert_eq!(
        message.body_key.as_deref(),
        Some("be.msg.contractTerminated.body")
    );
    assert_eq!(
        message.sender_key.as_deref(),
        Some("be.sender.assistantManager")
    );
    assert_eq!(
        message.sender_role_key.as_deref(),
        Some("be.role.assistantManager")
    );
    assert!(message.subject.is_empty());
    assert!(message.body.is_empty());
    assert!(message.sender.is_empty());
    assert!(message.sender_role.is_empty());
    assert_eq!(
        message.i18n_params.get("player"),
        Some(&"player-1".to_string())
    );
    assert_eq!(
        message.i18n_params.get("team"),
        Some(&"Alpha FC".to_string())
    );
    assert_eq!(
        message.i18n_params.get("severance"),
        Some(&"132000".to_string())
    );
}

/// Given a player with 9 appearances, 2 goals and 1 assist released by his club mid-season
/// When the release is made
/// Then the releasing club's stint holds those 9, 2 and 1.
#[test]
fn terminate_contract_now_closes_the_stint_at_the_releasing_club() {
    let mut game = make_squad_game();
    give_squad_depth(&mut game);
    let club = game.teams[0].id.clone();
    let player = game
        .players
        .iter_mut()
        .find(|p| p.id == "player-1")
        .unwrap();
    player.stats.appearances = 9;
    player.stats.goals = 2;
    player.stats.assists = 1;

    terminate_contract_now(&mut game, "player-1").expect("termination succeeds");

    let player = game.players.iter().find(|p| p.id == "player-1").unwrap();
    assert_eq!(player.season_stints.closed.len(), 1);
    assert_eq!(player.season_stints.closed[0].team_id, club);
    assert_eq!(player.season_stints.closed[0].tally.appearances, 9);
    assert_eq!(player.season_stints.closed[0].tally.goals, 2);
    assert_eq!(player.season_stints.closed[0].tally.assists, 1);
}

#[test]
fn terminate_contract_now_blocks_when_goalkeeper_would_be_lost() {
    let mut game = make_squad_game();
    let original_finance = game.teams[0].finance;

    let error = terminate_contract_now(&mut game, "gk-1").expect_err("termination should fail");

    assert_eq!(
        error,
        "be.error.contracts.terminationWouldLeaveMatchdaySquadShort"
    );
    let player = game.players.iter().find(|p| p.id == "gk-1").unwrap();
    assert_eq!(player.team_id.as_deref(), Some("team-1"));
    assert_eq!(game.teams[0].finance, original_finance);
}

/// Eleven fit players would still take the field without him, so the matchday
/// check lets it through; the club would be down to three defenders, which the
/// squad floor does not.
#[test]
fn terminate_contract_now_blocks_when_the_squad_would_fall_below_the_floor() {
    let mut game = make_squad_game();
    let original_finance = game.teams[0].finance;

    let error = terminate_contract_now(&mut game, "player-3").expect_err("termination should fail");

    assert_eq!(
        error,
        "be.error.squadFloor.wouldLeaveShort?group=common.positionGroups.Defender"
    );
    let player = game.players.iter().find(|p| p.id == "player-3").unwrap();
    assert_eq!(player.team_id.as_deref(), Some("team-1"));
    assert_eq!(game.teams[0].finance, original_finance);
}

/// Given a club that releasing a defender would leave below the squad floor
/// When the release is previewed
/// Then the preview names the floor's refusal, and `terminate_contract_now`
///      refuses with that same text, so the screen can disable Terminate up
///      front instead of offering it and failing afterwards (#1398)
#[test]
fn preview_contract_termination_carries_the_squad_floor_refusal_the_release_would_get() {
    let mut game = make_squad_game();

    let preview = preview_contract_termination(&game, "player-3").expect("preview");
    let refusal = terminate_contract_now(&mut game, "player-3").expect_err("termination fails");

    assert_eq!(
        preview.squad_floor_refusal.as_deref(),
        Some("be.error.squadFloor.wouldLeaveShort?group=common.positionGroups.Defender")
    );
    assert_eq!(preview.squad_floor_refusal, Some(refusal));
}

/// Given a club of seventeen seniors, so that releasing a forward leaves sixteen (the floor is
///       fifteen) and three forwards (the floor for the group is two)
/// When the release is previewed
/// Then the preview carries no floor refusal
#[test]
fn preview_contract_termination_has_no_floor_refusal_when_the_release_keeps_the_floor() {
    let mut game = make_squad_game();
    game.players.extend([
        make_player_with_position("gk-2", Position::Goalkeeper),
        make_player_with_position("player-12", Position::Defender),
        make_player_with_position("player-13", Position::Midfielder),
        make_player_with_position("player-14", Position::Forward),
        make_player_with_position("player-15", Position::Midfielder),
    ]);

    let preview = preview_contract_termination(&game, "player-1").expect("preview");

    assert_eq!(preview.squad_floor_refusal, None);
}

#[test]
fn rejected_offer_leaves_state_unchanged() {
    let mut game = make_game();
    let original_wage = game.players[0].wage();
    let original_end = game.players[0].contract_end().map(str::to_string);

    let outcome = propose_renewal(
        &mut game,
        "player-1",
        RenewalOffer {
            weekly_wage: 9_500,
            contract_years: 1,
        },
    )
    .expect("renewal should return a decision");

    assert!(matches!(outcome.decision, RenewalDecision::Rejected));
    assert_eq!(game.players[0].wage(), original_wage);
    assert_eq!(
        game.players[0].contract_end().map(str::to_string),
        original_end
    );
}

#[test]
fn insulting_offer_blocks_further_renewal_talks_temporarily() {
    let mut game = make_game();

    let outcome = propose_renewal(
        &mut game,
        "player-1",
        RenewalOffer {
            weekly_wage: 7_000,
            contract_years: 1,
        },
    )
    .expect("renewal should return a decision");

    assert!(matches!(outcome.decision, RenewalDecision::Rejected));
    assert_eq!(outcome.session_status, RenewalSessionStatus::Blocked);
    assert!(outcome.is_terminal);

    let renewal_state = game.players[0]
        .morale_core
        .renewal_state
        .as_ref()
        .expect("renewal state should be stored");
    assert_eq!(renewal_state.status, RenewalSessionStatus::Blocked);
    assert_eq!(
        renewal_state.last_outcome,
        Some(domain::player::RenewalSessionOutcome::BlockedByManager)
    );
    assert_eq!(
        renewal_state.manager_blocked_until.as_deref(),
        Some("2026-08-31")
    );
}

#[test]
fn counter_offer_returns_understandable_feedback() {
    let mut game = make_game();

    let outcome = propose_renewal(
        &mut game,
        "player-1",
        RenewalOffer {
            weekly_wage: 13_000,
            contract_years: 2,
        },
    )
    .expect("renewal should return a counter offer");

    assert!(matches!(outcome.decision, RenewalDecision::CounterOffer));
    assert_eq!(outcome.suggested_wage, Some(14_000));
    assert_eq!(outcome.suggested_years, Some(3));
    let feedback = outcome.feedback.expect("feedback should be present");
    assert_eq!(feedback.round, 1);
    assert!(feedback.tension > 0);
}

#[test]
fn renewal_offer_rejects_contracts_longer_than_five_years() {
    let mut game = make_game();

    let outcome = propose_renewal(
        &mut game,
        "player-1",
        RenewalOffer {
            weekly_wage: 15_000,
            contract_years: 6,
        },
    )
    .expect("renewal should return a rejection");

    assert!(matches!(outcome.decision, RenewalDecision::Rejected));
    assert_eq!(outcome.session_status, RenewalSessionStatus::Stalled);
    assert!(!outcome.is_terminal);
    assert_eq!(game.players[0].contract_end(), Some("2026-10-15"));
}

#[test]
fn high_value_star_expects_more_than_fringe_player() {
    let current_date = Day::from_ymd(2026, 8, 1).unwrap();
    let team = make_team();

    let mut star = make_player();
    star.stage_contract_end(Some("2028-08-01".to_string()));
    star.market_value = 2_500_000;
    // Rated 70 at 26: worth 2,940,000, so he asks 19,000, more than the 14,000 offered but not so
    // much more that the offer insults him (under 65% of his ask, 12,350).
    star.ovr = 70;
    star.attributes.pace = 88;
    star.attributes.shooting = 90;
    star.attributes.dribbling = 87;

    let mut fringe = make_player();
    fringe.stage_contract_end(Some("2028-08-01".to_string()));
    fringe.market_value = 80_000;
    fringe.ovr = 35;
    fringe.attributes.pace = 50;
    fringe.attributes.shooting = 48;
    fringe.attributes.dribbling = 49;

    let offer = RenewalOffer {
        weekly_wage: 14_000,
        contract_years: 3,
    };

    let star_outcome = evaluate_renewal_offer(&star, &team, current_date, &offer);
    let fringe_outcome = evaluate_renewal_offer(&fringe, &team, current_date, &offer);

    assert!(matches!(fringe_outcome.decision, RenewalDecision::Accepted));
    assert!(matches!(
        star_outcome.decision,
        RenewalDecision::CounterOffer
    ));
    assert!(star_outcome.suggested_wage > fringe_outcome.suggested_wage);
}

/// Given a free agent accepting the manager's offer in August 2026
/// When the signing completes through its public entry point
/// Then its contract ends on 30 June 2029.
#[test]
fn free_agent_offer_accepts_and_assigns_player_to_manager_team() {
    let mut game = make_free_agent_game();

    let outcome = offer_free_agent_contract(
        &mut game,
        "free-agent-1",
        RenewalOffer {
            weekly_wage: 4_000,
            contract_years: 3,
        },
    )
    .expect("free-agent offer should resolve");

    assert!(matches!(outcome.decision, RenewalDecision::Accepted));
    let player = game
        .players
        .iter()
        .find(|player| player.id == "free-agent-1")
        .unwrap();
    assert_eq!(player.team_id.as_deref(), Some("team-1"));
    assert_eq!(player.wage(), 4_000);
    assert_eq!(player.contract_end(), Some("2029-06-30"));
    let message = game
        .messages
        .iter()
        .find(|message| message.id == "free_agent_signed_free-agent-1")
        .expect("free-agent signing should create an inbox message");
    assert_eq!(
        message.subject_key.as_deref(),
        Some("be.msg.freeAgentSigned.subject")
    );
    assert_eq!(
        message.body_key.as_deref(),
        Some("be.msg.freeAgentSigned.body")
    );
    assert_eq!(
        message.sender_key.as_deref(),
        Some("be.sender.assistantManager")
    );
    assert_eq!(
        message.sender_role_key.as_deref(),
        Some("be.role.assistantManager")
    );
    assert!(message.subject.is_empty());
    assert!(message.body.is_empty());
    assert!(message.sender.is_empty());
    assert!(message.sender_role.is_empty());
    assert_eq!(
        message.i18n_params.get("player"),
        Some(&"Free Agent".to_string())
    );
    assert_eq!(
        message.i18n_params.get("team"),
        Some(&"Alpha FC".to_string())
    );
    assert_eq!(message.i18n_params.get("years"), Some(&"3".to_string()));
}

#[test]
fn free_agent_offer_returns_counter_when_terms_are_close_but_short() {
    let mut game = make_free_agent_game();

    let outcome = offer_free_agent_contract(
        &mut game,
        "free-agent-1",
        RenewalOffer {
            weekly_wage: 3_500,
            contract_years: 2,
        },
    )
    .expect("free-agent offer should resolve");

    assert!(matches!(outcome.decision, RenewalDecision::CounterOffer));
    assert_eq!(outcome.suggested_wage, Some(4_000));
    assert_eq!(outcome.suggested_years, Some(3));
    assert_eq!(game.players[0].team_id, None);
}

#[test]
fn free_agent_offer_rejects_lowball_terms() {
    let mut game = make_free_agent_game();

    let outcome = offer_free_agent_contract(
        &mut game,
        "free-agent-1",
        RenewalOffer {
            weekly_wage: 1_000,
            contract_years: 1,
        },
    )
    .expect("free-agent offer should resolve");

    assert!(matches!(outcome.decision, RenewalDecision::Rejected));
    assert_eq!(outcome.session_status, RenewalSessionStatus::Blocked);
    assert!(outcome.is_terminal);
    assert_eq!(game.players[0].team_id, None);
    assert_eq!(game.players[0].wage(), 0);
    let renewal_state = game.players[0]
        .morale_core
        .renewal_state
        .as_ref()
        .expect("free agent should remember the lowball");
    assert_eq!(renewal_state.status, RenewalSessionStatus::Blocked);
    assert_eq!(
        renewal_state.manager_blocked_until.as_deref(),
        Some("2026-08-31")
    );
}

#[test]
fn free_agent_can_be_signed_when_transfer_window_is_closed() {
    let mut game = make_free_agent_game();
    game.season_context.transfer_window.status = TransferWindowStatus::Closed;

    let outcome = offer_free_agent_contract(
        &mut game,
        "free-agent-1",
        RenewalOffer {
            weekly_wage: 4_000,
            contract_years: 3,
        },
    )
    .expect("free agents should be signable outside the transfer window");

    assert!(matches!(outcome.decision, RenewalDecision::Accepted));
    assert_eq!(game.players[0].team_id.as_deref(), Some("team-1"));
}

#[test]
fn free_agent_can_be_signed_on_deadline_day() {
    let mut game = make_free_agent_game();
    game.season_context.transfer_window.status = TransferWindowStatus::DeadlineDay;

    let outcome = offer_free_agent_contract(
        &mut game,
        "free-agent-1",
        RenewalOffer {
            weekly_wage: 4_000,
            contract_years: 3,
        },
    )
    .expect("free agents should be signable on deadline day");

    assert!(matches!(outcome.decision, RenewalDecision::Accepted));
    assert_eq!(game.players[0].team_id.as_deref(), Some("team-1"));
}

#[test]
fn free_agent_offer_rejects_contracts_longer_than_five_years() {
    let mut game = make_free_agent_game();

    let outcome = offer_free_agent_contract(
        &mut game,
        "free-agent-1",
        RenewalOffer {
            weekly_wage: 4_000,
            contract_years: 6,
        },
    )
    .expect("free-agent offer should resolve");

    assert!(matches!(outcome.decision, RenewalDecision::Rejected));
    assert_eq!(game.players[0].team_id, None);
    assert_eq!(game.players[0].contract_end(), None);
}

/// Given a 26-year-old free agent rated 45 (worth 1,215,000, a wage of 6,075), content (morale 75),
///       with no contract left, and a manager at a club of reputation 50
/// When the manager, whose scout has a current report on him, opens contract talks with him
/// Then the opening offer is the wage he expects from that club: his 6,075 raised for his age, his
///      worth (6,075 x 1.05 for his age, 6,379, to the nearest 500: 6,500), for the three years a
///      player his age expects
#[test]
fn a_free_agents_opening_offer_is_the_wage_he_expects_from_the_managers_club() {
    let mut game = make_free_agent_game();
    game.players[0].market_value = 1_210_000;
    game.players[0].ovr = 45;
    scout_the_free_agent(&mut game, "2026-07-20");

    let offer = free_agent_opening_offer(&game, "free-agent-1").expect("opening offer");

    assert_eq!(
        offer,
        RenewalOffer {
            weekly_wage: 6_500,
            contract_years: 3,
        }
    );
}

/// A scout's report on the free agent, dated `scouted_on`.
fn scout_the_free_agent(game: &mut Game, scouted_on: &str) {
    let player = &mut game.players[0];
    ofm_core::player_rating::move_attributes_to(
        &mut player.attributes,
        &player.natural_position,
        player.ovr,
    );
    // A step in the attributes can skip a rating, especially below 45.
    ofm_core::player_rating::refresh_player_derived(player, game.clock.today());
    game.scouted_players.push(ScoutedPlayer {
        player_id: player.id.clone(),
        scouted_on: scouted_on.to_string(),
        attributes: player.attributes.clone(),
        potential: None,
        scout_name: None,
    });
}

/// A free agent of 26 rated 45, content, who asks 6,500 of the manager's club; his worth of
/// 1,215,000 falls between 1,000,000 and 1,500,000, and the asks at those two are 5,500 and 8,000.
fn free_agent_asking_6500() -> Game {
    let mut game = make_free_agent_game();
    game.players[0].ovr = 45;
    game.players[0].market_value = 1_215_000;
    game
}

/// Given a free agent who asks 6,500, whom no scout has reported on
/// When the manager opens contract talks with him
/// Then the club can tell only that he asks between 5,500 and 8,000, and the offer opens at 6,750,
///      the middle
#[test]
fn a_strangers_opening_offer_is_the_middle_of_the_range_he_asks_in() {
    let game = free_agent_asking_6500();

    let expected = free_agent_expected_wage(&game, "free-agent-1").expect("a range");
    let offer = free_agent_opening_offer(&game, "free-agent-1").expect("opening offer");

    assert_eq!(
        expected,
        VisibleExpectedWage {
            from: 5_500,
            to: Some(8_000)
        }
    );
    assert_eq!((offer.weekly_wage, offer.contract_years), (6_750, 3));
}

/// Given a free agent who asks 6,500, and a current scout report on him
/// When the club asks what he expects
/// Then it is exactly 6,500
#[test]
fn a_current_report_tells_exactly_what_a_free_agent_asks() {
    let mut game = free_agent_asking_6500();
    game.last_season_rollover_on = Some("2026-06-30".to_string());
    scout_the_free_agent(&mut game, "2026-07-20");

    let expected = free_agent_expected_wage(&game, "free-agent-1").expect("a figure");

    assert_eq!(
        expected,
        VisibleExpectedWage {
            from: 6_500,
            to: None
        }
    );
}

/// Given a free agent who asks 6,500 and never comes down, half a year without a club, and a current
///       report on him
/// When the club asks what he expects
/// Then it is exactly 6,500: a club that has seen him is not told he may have come down
#[test]
fn a_current_report_tells_that_a_waiting_free_agent_holds_to_his_ask() {
    let mut game = free_agent_asking_6500();
    game.players[0].potential = 60;
    game.players[0].free_since = Some("2026-02-01".to_string());
    game.last_season_rollover_on = Some("2026-06-30".to_string());
    scout_the_free_agent(&mut game, "2026-07-20");

    let expected = free_agent_expected_wage(&game, "free-agent-1").expect("a figure");

    assert_eq!(
        expected,
        VisibleExpectedWage {
            from: 6_500,
            to: None
        }
    );
}

/// Given an unscouted free agent who asks 6,500 and never comes down, half a year without a club, so
///       that the range he shows starts at 2,500
/// When the manager offers 3,500, inside that range and under 65% of his ask
/// Then he takes it as an insult: only the offer the game suggests is safe from that
#[test]
fn an_offer_low_in_a_wide_range_can_insult() {
    let mut game = free_agent_asking_6500();
    game.players[0].potential = 60;
    game.players[0].free_since = Some("2026-02-01".to_string());
    let range = free_agent_expected_wage(&game, "free-agent-1").expect("a range");
    assert_eq!(range.from, 2_500);

    let offer = RenewalOffer {
        weekly_wage: 3_500,
        contract_years: 3,
    };
    let outcome = offer_free_agent_contract(&mut game, "free-agent-1", offer).expect("an answer");

    assert_eq!(outcome.session_status, RenewalSessionStatus::Blocked);
}

/// Given the same free agent with a potential of 80, half a year without a club, and a current report
/// When the club asks what he expects
/// Then it is one figure under 6,500: he tells a club that has seen him what he has come down to
#[test]
fn a_current_report_tells_what_a_waiting_free_agent_has_come_down_to() {
    let mut game = free_agent_asking_6500();
    game.players[0].potential = 80;
    game.players[0].free_since = Some("2026-02-01".to_string());
    game.last_season_rollover_on = Some("2026-06-30".to_string());
    scout_the_free_agent(&mut game, "2026-07-20");

    let expected = free_agent_expected_wage(&game, "free-agent-1").expect("a figure");

    assert_eq!(expected.to, None);
    assert!(expected.from < 6_500, "{expected:?}");
}

/// Given a free agent who asks 6,500, and a report from before the last season ended
/// When the club asks what he expects
/// Then it is the range of a player nobody scouted: an old report counts as none
#[test]
fn an_out_of_date_report_leaves_what_a_free_agent_asks_a_range() {
    let mut game = free_agent_asking_6500();
    game.last_season_rollover_on = Some("2026-06-30".to_string());
    scout_the_free_agent(&mut game, "2026-05-20");

    let expected = free_agent_expected_wage(&game, "free-agent-1").expect("a range");

    assert_eq!(
        expected,
        VisibleExpectedWage {
            from: 5_500,
            to: Some(8_000)
        }
    );
}

/// Given an unscouted free agent who asks 6,500, whose author valued him at 40,000,000 against the
///       1,215,000 his rating and age are worth
/// When the club asks what he expects
/// Then it is still 5,500 to 8,000, which holds his 6,500: the range follows his worth, as his ask
///      does, where one built on the author's value would start at 157,500
#[test]
fn an_authored_value_leaves_the_expected_range_around_what_he_asks() {
    let mut game = free_agent_asking_6500();
    game.players[0].market_value = 40_000_000;

    let expected = free_agent_expected_wage(&game, "free-agent-1").expect("a range");

    assert_eq!(
        expected,
        VisibleExpectedWage {
            from: 5_500,
            to: Some(8_000)
        }
    );
}

/// Given an unscouted free agent who asks 6,500
/// When the manager offers 6,000, inside the range the club was shown but under his ask
/// Then he counters with his own 6,500: the range changes what is shown and not what he wants
#[test]
fn a_range_does_not_change_what_the_free_agent_wants() {
    let mut game = free_agent_asking_6500();

    let outcome = offer_free_agent_contract(
        &mut game,
        "free-agent-1",
        RenewalOffer {
            weekly_wage: 6_000,
            contract_years: 3,
        },
    )
    .expect("an answer");

    assert_eq!(outcome.decision, RenewalDecision::CounterOffer);
    assert_eq!(outcome.suggested_wage, Some(6_500));
}

/// A free agent whose demands stack: young, rated 58 (worth 2,018,400), unhappy, out of contract,
/// and approached by a small club. His reference wage is 11,000; what he expects there is 12,000
/// (10,092, +5% for his age, +10% for his morale, +5% for the club: 12,238), so anything under
/// 7,800 (65% of that) insults him.
fn demanding_free_agent_game() -> Game {
    let mut game = make_free_agent_game();
    game.players[0].market_value = 2_000_000;
    game.players[0].ovr = 58;
    game.players[0].morale = 50;
    game.teams[0].reputation = 39;
    game
}

/// Given a free agent who expects 12,000 a week from the manager's club, and is insulted below
///       7,800 (the maintainer's ruling, 29 Oct 2026: the opener is what he expects, never under
///       the insult floor)
/// When the manager, whose scout has a current report on him, opens contract talks with him
/// Then the opening offer is the 12,000 he expects, not his 11,000 reference wage
#[test]
fn a_free_agents_opening_offer_is_never_below_the_wage_that_would_insult_him() {
    let mut game = demanding_free_agent_game();
    scout_the_free_agent(&mut game, "2026-07-20");

    let offer = free_agent_opening_offer(&game, "free-agent-1").expect("opening offer");

    assert_eq!(offer.weekly_wage, 12_000);
}

/// Given the same demanding free agent
/// When the manager sends the opening offer as it stands
/// Then the player does not break off talks at the insult
#[test]
fn sending_the_opening_offer_does_not_block_talks() {
    let mut game = demanding_free_agent_game();
    let offer = free_agent_opening_offer(&game, "free-agent-1").expect("opening offer");

    let outcome = offer_free_agent_contract(&mut game, "free-agent-1", offer).expect("an answer");

    assert_ne!(outcome.session_status, RenewalSessionStatus::Blocked);
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, failure_persistence: None, ..ProptestConfig::default() })]

    /// Given a free agent with no report or one that still matches his rating,
    /// when the manager sends the opening offer as it stands,
    /// then the player never breaks off talks over the wage.
    #[test]
    fn the_opening_offer_does_not_insult_an_unknown_or_unchanged_free_agent(
        birth_year in 1986..=2010_i32,
        morale in 0..=100_u8,
        ovr in 0..=100_u8,
        club_reputation in 0..=1000_u32,
        scouted in any::<bool>(),
    ) {
        let mut game = make_free_agent_game();
        game.players[0].date_of_birth = format!("{birth_year}-03-15");
        game.players[0].morale = morale;
        game.players[0].ovr = ovr;
        game.teams[0].reputation = club_reputation;
        if scouted {
            scout_the_free_agent(&mut game, "2026-07-20");
        }
        let offer = free_agent_opening_offer(&game, "free-agent-1").expect("opening offer");

        match offer_free_agent_contract(&mut game, "free-agent-1", offer) {
            Ok(outcome) => prop_assert_ne!(outcome.session_status, RenewalSessionStatus::Blocked),
            Err(error) => prop_assert!(
                error.starts_with("be.error.contracts.boardWagePolicy"),
                "only the board's wage policy may refuse the opening offer, not: {error}"
            ),
        }
    }
}

/// Given a 34-year-old free agent valued at 50,000, whose value is worth less than the floor wage
/// When the manager opens contract talks with him
/// Then the opening offer is the 500 floor, for one year
#[test]
fn an_old_cheap_free_agents_opening_offer_is_the_floor_wage_for_one_year() {
    let mut game = make_free_agent_game();
    game.players[0].market_value = 50_000;
    game.players[0].ovr = 20;
    game.players[0].date_of_birth = "1992-01-01".to_string();

    let offer = free_agent_opening_offer(&game, "free-agent-1").expect("opening offer");

    assert_eq!(
        offer,
        RenewalOffer {
            weekly_wage: 500,
            contract_years: 1,
        }
    );
}

/// Given a player under contract at a club
/// When an opening free-agent offer is asked for him
/// Then there is none: he is not a free agent
#[test]
fn a_player_at_a_club_has_no_free_agent_opening_offer() {
    let game = make_game();

    let error = free_agent_opening_offer(&game, "player-1").expect_err("not a free agent");

    assert_eq!(error, "be.error.contracts.playerNotFreeAgent");
}

/// Given a retired player without a club
/// When an opening free-agent offer is asked for him
/// Then there is none: a retired player signs for nobody
#[test]
fn a_retired_player_has_no_free_agent_opening_offer() {
    let mut game = make_free_agent_game();
    game.players[0].retired = true;

    let error = free_agent_opening_offer(&game, "free-agent-1").expect_err("retired");

    assert_eq!(error, "be.error.contracts.playerNotFreeAgent");
}

/// Given no player with the id asked for
/// When an opening free-agent offer is asked for
/// Then the player is reported not found
#[test]
fn an_unknown_player_has_no_free_agent_opening_offer() {
    let game = make_free_agent_game();

    let error = free_agent_opening_offer(&game, "nobody").expect_err("unknown player");

    assert_eq!(error, "be.error.playerNotFound");
}

#[test]
fn free_agent_projection_uses_manager_team_wage_context() {
    let game = make_free_agent_game();

    let projection =
        project_free_agent_contract_impact(&game, "free-agent-1", 4_000).expect("projection");

    assert_eq!(projection.current_annual_wage_bill, 0);
    assert_eq!(projection.projected_annual_wage_bill, 4_000);
    assert!(projection.policy_allows);
}

#[test]
fn low_morale_player_becomes_harder_to_renew_than_content_player() {
    let current_date = Day::from_ymd(2026, 8, 1).unwrap();
    let team = make_team();

    let mut content_player = make_player();
    content_player.stage_contract_end(Some("2028-08-01".to_string()));
    content_player.morale = 85;

    let mut unhappy_player = make_player();
    unhappy_player.stage_contract_end(Some("2028-08-01".to_string()));
    unhappy_player.morale = 35;

    // The content player asks 14,000, the unhappy one 15,500 (+10% for his morale).
    let offer = RenewalOffer {
        weekly_wage: 14_000,
        contract_years: 3,
    };

    let content_outcome = evaluate_renewal_offer(&content_player, &team, current_date, &offer);
    let unhappy_outcome = evaluate_renewal_offer(&unhappy_player, &team, current_date, &offer);

    assert!(matches!(
        content_outcome.decision,
        RenewalDecision::Accepted
    ));
    assert!(matches!(
        unhappy_outcome.decision,
        RenewalDecision::CounterOffer
    ));
}

/// Given a player with 731 days left on his contract and the same player with 61
/// When each is offered 14,000, what he asks
/// Then both accept: the end of a contract adds nothing to an ask (the maintainer's choice, #1535)
#[test]
fn a_shorter_remaining_term_does_not_raise_renewal_demands() {
    let current_date = Day::from_ymd(2026, 8, 1).unwrap();
    let team = make_team();

    let mut secure_player = make_player();
    secure_player.stage_contract_end(Some("2028-08-01".to_string()));

    let mut expiring_player = make_player();
    expiring_player.stage_contract_end(Some("2026-10-01".to_string()));

    let offer = RenewalOffer {
        weekly_wage: 14_000,
        contract_years: 3,
    };

    let secure_outcome = evaluate_renewal_offer(&secure_player, &team, current_date, &offer);
    let expiring_outcome = evaluate_renewal_offer(&expiring_player, &team, current_date, &offer);

    assert!(matches!(secure_outcome.decision, RenewalDecision::Accepted));
    assert!(matches!(
        expiring_outcome.decision,
        RenewalDecision::Accepted
    ));
}

#[test]
fn low_manager_trust_player_can_refuse_manual_renewal_even_at_fair_terms() {
    let mut game = make_game();
    game.players[0].morale_core.manager_trust = 18;

    let outcome = propose_renewal(
        &mut game,
        "player-1",
        RenewalOffer {
            weekly_wage: 15_000,
            contract_years: 3,
        },
    )
    .expect("renewal should produce an outcome");

    assert!(matches!(outcome.decision, RenewalDecision::Rejected));
}

#[test]
fn manager_block_prevents_manual_renewal_until_it_expires() {
    let mut game = make_game();
    game.players[0].morale_core.renewal_state = Some(ContractRenewalState {
        status: RenewalSessionStatus::Blocked,
        manager_blocked_until: Some("2026-09-01".to_string()),
        last_attempt_date: None,
        last_assistant_attempt_date: None,
        last_outcome: None,
        conversation_round: 0,
        exit_intent: None,
    });

    let outcome = propose_renewal(
        &mut game,
        "player-1",
        RenewalOffer {
            weekly_wage: 16_000,
            contract_years: 3,
        },
    )
    .expect("renewal should produce an outcome");

    assert!(matches!(outcome.decision, RenewalDecision::Rejected));
    assert_eq!(outcome.session_status, RenewalSessionStatus::Blocked);
    assert!(outcome.is_terminal);
}

#[test]
fn stale_manual_renewal_talks_cool_off_and_restart_from_round_one() {
    let mut game = make_game();
    game.players[0].morale_core.renewal_state = Some(ContractRenewalState {
        status: RenewalSessionStatus::Open,
        manager_blocked_until: None,
        last_attempt_date: Some("2026-08-10".to_string()),
        last_assistant_attempt_date: None,
        last_outcome: None,
        conversation_round: 3,
        exit_intent: None,
    });
    game.clock = GameClock::new(Day::from_ymd(2026, 8, 26).unwrap().noon());

    let outcome = propose_renewal(
        &mut game,
        "player-1",
        RenewalOffer {
            weekly_wage: 13_000,
            contract_years: 2,
        },
    )
    .expect("renewal should produce an outcome");

    assert!(outcome.cooled_off);
    let feedback = outcome.feedback.expect("feedback should be present");
    assert_eq!(feedback.round, 1);

    let renewal_state = game.players[0]
        .morale_core
        .renewal_state
        .as_ref()
        .expect("renewal state should be stored");
    assert_eq!(renewal_state.conversation_round, 1);
    assert_eq!(
        renewal_state.last_attempt_date.as_deref(),
        Some("2026-08-26")
    );
}

/// Given low manager trust and an assistant who can agree a routine deal
/// When the assistant completes the renewal
/// Then the three-year contract ends on 30 June 2029.
#[test]
fn assistant_can_complete_routine_delegate_renewal_even_when_manager_trust_is_low() {
    let mut game = make_game();
    game.staff.push(make_assistant_manager());
    game.players[0].morale_core.manager_trust = 24;
    game.players[0].morale = 74;

    let report = delegate_renewals(
        &mut game,
        DelegatedRenewalOptions {
            player_ids: Some(vec!["player-1".to_string()]),
            max_wage_increase_pct: 35,
            max_contract_years: 3,
        },
    )
    .expect("assistant delegation should return a report");

    assert_eq!(report.success_count, 1);
    assert_eq!(report.failure_count, 0);
    assert_eq!(report.stalled_count, 0);
    assert_eq!(report.cases.len(), 1);
    assert_eq!(report.cases[0].player_id, "player-1");
    assert_eq!(
        report.cases[0].status,
        DelegatedRenewalResultStatus::Successful
    );

    let player = game
        .players
        .iter()
        .find(|player| player.id == "player-1")
        .unwrap();
    assert_eq!(player.contract_end(), Some("2029-06-30"));
    assert_eq!(
        player.contract_start(),
        Some("2026-08-01"),
        "a delegated renewal is still an agreement signed today"
    );
    assert!(player.wage() >= 14_000);
    // The one renewal writer, told the assistant agreed it: the session says so,
    // and the manager's own talks are left as they were.
    let session = player.morale_core.renewal_state.as_ref().unwrap();
    assert_eq!(
        session.last_outcome,
        Some(domain::player::RenewalSessionOutcome::AcceptedByAssistant)
    );
    assert_eq!(
        session.last_assistant_attempt_date.as_deref(),
        Some("2026-08-01")
    );
    assert_eq!(session.last_attempt_date, None, "the manager never talked");
    assert_eq!(session.conversation_round, 0);

    let report_message = game
        .messages
        .iter()
        .find(|message| message.id.starts_with("delegated_renewals_"))
        .expect("assistant delegation should create an inbox report");
    assert_eq!(
        report_message.subject_key.as_deref(),
        Some("be.msg.delegatedRenewals.subject")
    );
    assert_eq!(
        report_message.body_key.as_deref(),
        Some("be.msg.delegatedRenewals.body")
    );
    assert_eq!(
        report_message.sender_key.as_deref(),
        Some("be.sender.assistantManager")
    );
    assert!(report_message.subject.is_empty());
    assert!(report_message.body.is_empty());
    assert!(report_message.sender.is_empty());
    assert!(report_message.sender_role.is_empty());
    let structured_report = report_message
        .context
        .delegated_renewal_report
        .as_ref()
        .expect("assistant report should carry structured i18n-safe case data");
    assert_eq!(structured_report.success_count, 1);
    assert_eq!(structured_report.cases.len(), 1);
    assert_eq!(structured_report.cases[0].status, "successful");
    assert_eq!(
        structured_report.cases[0].note_key.as_deref(),
        Some("be.msg.delegatedRenewals.notes.completed")
    );
}

/// The same offer the test below has refused, but player-1 is the club's only
/// forward: without him it would be below the squad floor, so the board lets
/// the wage policy go — and the manager is told that is why.
#[test]
fn renewal_over_the_wage_policy_goes_through_when_the_squad_would_fall_below_the_floor() {
    let mut game = make_game();
    game.teams[0].wage_budget = 200_000;

    let outcome = propose_renewal(
        &mut game,
        "player-1",
        RenewalOffer {
            weekly_wage: 250_000,
            contract_years: 3,
        },
    )
    .expect("the floor overrules the wage policy");

    assert_eq!(outcome.decision, RenewalDecision::Accepted);
    assert_eq!(
        outcome
            .feedback
            .as_ref()
            .and_then(|feedback| feedback.detail_key.as_deref()),
        Some("playerProfile.renewalFeedbackAcceptedToKeepSquadFloorDetail")
    );
    assert_eq!(game.players[0].wage(), 250_000);
}

/// A renewal inside the policy is not described as a waiver.
#[test]
fn renewal_within_the_wage_policy_is_not_described_as_a_waiver() {
    let mut game = make_game();

    let outcome = propose_renewal(
        &mut game,
        "player-1",
        RenewalOffer {
            weekly_wage: 15_000,
            contract_years: 3,
        },
    )
    .expect("an ordinary renewal");

    assert_eq!(outcome.decision, RenewalDecision::Accepted);
    assert_ne!(
        outcome
            .feedback
            .as_ref()
            .and_then(|feedback| feedback.detail_key.as_deref()),
        Some("playerProfile.renewalFeedbackAcceptedToKeepSquadFloorDetail")
    );
}

#[test]
fn renewal_is_blocked_when_offer_pushes_healthy_club_far_over_soft_cap() {
    let mut game = make_game();
    game.teams[0].wage_budget = 200_000;
    give_squad_depth(&mut game);

    let err = propose_renewal(
        &mut game,
        "player-1",
        RenewalOffer {
            weekly_wage: 250_000,
            contract_years: 3,
        },
    )
    .expect_err("renewal should be blocked by wage policy");

    assert_eq!(err, "be.error.contracts.boardWagePolicy?budget=200000");
}

/// Given a club whose bill of 88,000 is past its 110% cap (budget 50,000)
/// When the manager renews a player at 70,000, 22,000 more than the 48,000 he earns
/// Then the board refuses it: a club past its cap has no allowance for a rise, small or not
#[test]
fn renewal_that_raises_the_bill_of_a_club_past_its_cap_is_refused() {
    let mut game = make_game();
    game.teams[0].wage_budget = 50_000;
    game.players[0].stage_wage(48_000);
    game.players
        .push(make_player_with("player-2", 40_000, "2027-06-30"));
    give_squad_depth(&mut game);

    let err = propose_renewal(
        &mut game,
        "player-1",
        RenewalOffer {
            weekly_wage: 70_000,
            contract_years: 3,
        },
    )
    .expect_err("a rise past the cap is refused");

    assert_eq!(err, "be.error.contracts.boardWagePolicy?budget=50000");
}

/// Given the same club past its cap
/// When the manager renews the player at the 48,000 he already earns, for the three years he expects
/// Then the board allows it and he accepts: keeping him on what he costs does not raise the bill
#[test]
fn renewal_at_the_wage_a_club_past_its_cap_already_pays_is_allowed() {
    let mut game = make_game();
    game.teams[0].wage_budget = 50_000;
    game.players[0].stage_wage(48_000);
    game.players
        .push(make_player_with("player-2", 40_000, "2027-06-30"));
    // With the squad at the floor in his group the board would waive its policy to keep him, and
    // this test would pass whatever the policy said.
    give_squad_depth(&mut game);

    let outcome = propose_renewal(
        &mut game,
        "player-1",
        RenewalOffer {
            weekly_wage: 48_000,
            contract_years: 3,
        },
    )
    .expect("the board allows the renewal");

    assert!(matches!(outcome.decision, RenewalDecision::Accepted));
}

/// Given the user's club past its cap whose four keepers' contracts all end this season
/// When the manager renews one on a raise
/// Then the board allows it: with the other three leaving, the club would be short of keepers
#[test]
fn a_renewal_over_the_cap_is_allowed_when_the_keepers_who_stay_are_fewer_than_the_floor() {
    let mut game = club_whose_keepers_all_expire(4);

    let outcome = propose_renewal(
        &mut game,
        "gk-0",
        RenewalOffer {
            weekly_wage: 120_000,
            contract_years: 3,
        },
    )
    .expect("the board allows the renewal");

    assert!(matches!(outcome.decision, RenewalDecision::Accepted));
    let keeper = game.players.iter().find(|p| p.id == "gk-0").unwrap();
    assert_eq!(
        (keeper.wage(), keeper.contract_end()),
        (120_000, Some("2029-06-30"))
    );
}

/// Given the same club with two more keepers on long contracts
/// When the manager renews one of the expiring keepers on the same raise
/// Then the board holds its policy: the keepers who stay already meet the floor
#[test]
fn a_renewal_over_the_cap_is_refused_when_the_keepers_who_stay_meet_the_floor() {
    let mut game = club_whose_keepers_all_expire(4);
    for index in 0..2 {
        let mut stays = make_player_with(&format!("staying-gk-{index}"), 0, "2030-06-30");
        stays.position = Position::Goalkeeper;
        stays.natural_position = Position::Goalkeeper;
        game.players.push(stays);
    }

    let err = propose_renewal(
        &mut game,
        "gk-0",
        RenewalOffer {
            weekly_wage: 120_000,
            contract_years: 3,
        },
    )
    .expect_err("the board holds its policy");

    assert!(
        err.starts_with("be.error.contracts.boardWagePolicy"),
        "{err}"
    );
    let keeper = game.players.iter().find(|p| p.id == "gk-0").unwrap();
    assert_eq!(
        (keeper.wage(), keeper.contract_end()),
        (48_000, Some("2026-10-15")),
        "a refused renewal leaves the contract as it was"
    );
}

/// Given the user's club past its cap whose two keepers' contracts both end this season
/// When the manager signs a free-agent keeper
/// Then the board allows it: without him the club has no keeper next season
#[test]
fn a_free_agent_keeper_is_allowed_over_the_cap_when_the_keepers_who_stay_are_fewer_than_the_floor()
{
    let mut game = club_whose_keepers_all_expire(2);
    let mut keeper = make_free_agent();
    keeper.position = Position::Goalkeeper;
    keeper.natural_position = Position::Goalkeeper;
    game.players.push(keeper);
    game.season_context.transfer_window.status = TransferWindowStatus::Open;

    let outcome = offer_free_agent_contract(
        &mut game,
        "free-agent-1",
        RenewalOffer {
            weekly_wage: 4_000,
            contract_years: 3,
        },
    )
    .expect("the board allows the signing");

    assert!(matches!(outcome.decision, RenewalDecision::Accepted));
    let keeper = game
        .players
        .iter()
        .find(|p| p.id == "free-agent-1")
        .unwrap();
    assert_eq!(keeper.team_id.as_deref(), Some("team-1"));
}

/// Given the same club with two keepers on long contracts
/// When the manager signs a free-agent keeper on the same terms
/// Then the board holds its policy: the keepers who stay already meet the floor
#[test]
fn a_free_agent_keeper_is_refused_over_the_cap_when_the_keepers_who_stay_meet_the_floor() {
    let mut game = club_whose_keepers_all_expire(2);
    for index in 0..2 {
        let mut stays = make_player_with(&format!("staying-gk-{index}"), 0, "2030-06-30");
        stays.position = Position::Goalkeeper;
        stays.natural_position = Position::Goalkeeper;
        game.players.push(stays);
    }
    let mut keeper = make_free_agent();
    keeper.position = Position::Goalkeeper;
    keeper.natural_position = Position::Goalkeeper;
    game.players.push(keeper);
    game.season_context.transfer_window.status = TransferWindowStatus::Open;

    let err = offer_free_agent_contract(
        &mut game,
        "free-agent-1",
        RenewalOffer {
            weekly_wage: 4_000,
            contract_years: 3,
        },
    )
    .expect_err("the board holds its policy");

    assert!(
        err.starts_with("be.error.contracts.boardWagePolicy"),
        "{err}"
    );
    let keeper = game
        .players
        .iter()
        .find(|p| p.id == "free-agent-1")
        .unwrap();
    assert_eq!(
        (
            keeper.team_id.as_deref(),
            keeper.wage(),
            keeper.contract_end()
        ),
        (None, 0, None),
        "a refused signing leaves him a free agent with no contract"
    );
}

#[test]
fn renewal_blocks_large_worsening_for_legacy_over_budget_saves() {
    let mut game = make_game();
    game.teams[0].wage_budget = 50_000;
    game.players[0].stage_wage(48_000);
    game.players
        .push(make_player_with("player-2", 40_000, "2027-06-30"));
    give_squad_depth(&mut game);

    let err = propose_renewal(
        &mut game,
        "player-1",
        RenewalOffer {
            weekly_wage: 120_000,
            contract_years: 3,
        },
    )
    .expect_err("large worsening should still be blocked");

    assert_eq!(err, "be.error.contracts.boardWagePolicy?budget=50000");
}

// ---------------------------------------------------------------------------
// A contract is an interval: every writer of `contract_end` owns `contract_start`
// too, and the two that clear one must clear both. A start left behind on a
// released player reads as an agreement that never ended.
// ---------------------------------------------------------------------------

/// Given a player renewing an existing contract in August 2026
/// When the manager agrees a three-year deal
/// Then it starts today and ends on 30 June 2029.
#[test]
fn an_accepted_renewal_dates_the_new_agreement_from_today() {
    let mut game = make_game();

    ofm_core::contracts::propose_renewal(
        &mut game,
        "player-1",
        RenewalOffer {
            weekly_wage: 15_000,
            contract_years: 3,
        },
    )
    .expect("renewal should succeed");

    let player = game.players.iter().find(|p| p.id == "player-1").unwrap();
    assert_eq!(
        player.contract_start(),
        Some("2026-08-01"),
        "a renewal signed today starts today, not whenever the old deal began"
    );
    assert_eq!(player.contract_end(), Some("2029-06-30"));
}

#[test]
fn signing_a_free_agent_dates_the_agreement_from_today() {
    let mut game = make_free_agent_game();

    let outcome = offer_free_agent_contract(
        &mut game,
        "free-agent-1",
        RenewalOffer {
            weekly_wage: 4_000,
            contract_years: 3,
        },
    )
    .expect("free agent signing should succeed");

    // Asserted, not assumed: a counter-offer is also `Ok`, so without this the
    // test passes while nothing was ever signed and the dates were never written.
    assert!(
        matches!(outcome.decision, RenewalDecision::Accepted),
        "the offer must actually be accepted for there to be an agreement to date"
    );

    let player = game
        .players
        .iter()
        .find(|p| p.id == "free-agent-1")
        .unwrap();
    assert_eq!(
        player.contract_start(),
        Some("2026-08-01"),
        "a free agent's first day at the club is the day they signed"
    );
}

#[test]
fn releasing_a_player_at_expiry_clears_both_contract_dates() {
    let mut game = make_game();
    {
        let player = game
            .players
            .iter_mut()
            .find(|p| p.id == "player-1")
            .unwrap();
        player.stage_contract_start(Some("2023-07-01".to_string()));
        player.stage_contract_end(Some("2026-06-30".to_string()));
    }

    ofm_core::contracts::process_contract_expiries(&mut game);

    let player = game.players.iter().find(|p| p.id == "player-1").unwrap();
    assert_eq!(
        player.team_id, None,
        "an expired contract releases the player"
    );
    assert_eq!(
        player.contract_start(),
        None,
        "a released player has no agreement, so neither date survives"
    );
    assert_eq!(player.contract_end(), None);
}

// ---------------------------------------------------------------------------
// The contract ledger: every route that changes a contract leaves a record.
//
// Each of these fails on a tree where the route still edits the wage and dates
// without writing history, which is how a renewal used to disappear.
// ---------------------------------------------------------------------------

use domain::contract_ledger::{ContractRecord, ContractSource, ReleaseReason};
use domain::player::{PlayerMovementEntry, PlayerMovementKind};

fn last_entry(player: &Player) -> &PlayerMovementEntry {
    player
        .movement_history
        .last()
        .expect("the route should have written a ledger entry")
}

fn recorded(entry: &PlayerMovementEntry) -> &ContractRecord {
    entry
        .contract
        .as_ref()
        .expect("the entry should carry the contract it made")
}

/// Given a renewal recorded in the ledger in August 2026
/// When the signing completes through its public entry point
/// Then its contract ends on 30 June 2029.
#[test]
fn a_renewal_by_the_user_appends_a_renewal_entry() {
    let mut game = make_game();
    let before = game.players[0].movement_history.len();

    propose_renewal(
        &mut game,
        "player-1",
        RenewalOffer {
            weekly_wage: 15_000,
            contract_years: 3,
        },
    )
    .expect("renewal should succeed");

    let player = &game.players[0];
    assert_eq!(player.movement_history.len(), before + 1);
    let entry = last_entry(player);
    assert_eq!(entry.kind, PlayerMovementKind::Renewal);
    assert_eq!(entry.to_team_id.as_deref(), Some("team-1"));
    let record = recorded(entry);
    assert_eq!(record.source, ContractSource::Renewal);
    assert_eq!(record.start.as_deref(), Some("2026-08-01"));
    assert_eq!(record.end.as_deref(), Some("2029-06-30"));
    assert_eq!(record.weekly_wage, 15_000);
    assert_eq!(player.wage(), 15_000, "the current contract is the new one");
}

#[test]
fn a_rejected_renewal_appends_nothing() {
    let mut game = make_game();
    let before = game.players[0].movement_history.len();

    let outcome = propose_renewal(
        &mut game,
        "player-1",
        RenewalOffer {
            weekly_wage: 9_500,
            contract_years: 1,
        },
    )
    .expect("renewal should return a decision");

    assert!(matches!(outcome.decision, RenewalDecision::Rejected));
    assert_eq!(game.players[0].movement_history.len(), before);
}

/// Given an assistant agreeing a three-year renewal in August 2026
/// When the signing completes through its public entry point
/// Then its contract ends on 30 June 2029.
#[test]
fn a_delegated_renewal_appends_one_renewal_entry() {
    let mut game = make_game();
    game.staff.push(make_assistant_manager());
    game.players[0].morale_core.manager_trust = 24;
    game.players[0].morale = 74;
    let before = game.players[0].movement_history.len();

    delegate_renewals(
        &mut game,
        DelegatedRenewalOptions {
            player_ids: Some(vec!["player-1".to_string()]),
            max_wage_increase_pct: 35,
            max_contract_years: 3,
        },
    )
    .expect("assistant delegation should return a report");

    let player = &game.players[0];
    assert_eq!(player.movement_history.len(), before + 1);
    let entry = last_entry(player);
    assert_eq!(entry.kind, PlayerMovementKind::Renewal);
    let record = recorded(entry);
    assert_eq!(record.source, ContractSource::Renewal);
    assert_eq!(record.start.as_deref(), Some("2026-08-01"));
    assert_eq!(record.end.as_deref(), Some("2029-06-30"));
    assert_eq!(record.weekly_wage, player.wage());
}

/// Given a free agent accepting a three-year contract in August 2026
/// When the signing completes through its public entry point
/// Then its contract ends on 30 June 2029.
#[test]
fn a_free_agent_signing_appends_a_free_agent_contract() {
    let mut game = make_free_agent_game();

    let outcome = offer_free_agent_contract(
        &mut game,
        "free-agent-1",
        RenewalOffer {
            weekly_wage: 4_000,
            contract_years: 3,
        },
    )
    .expect("free agent signing should succeed");
    assert!(matches!(outcome.decision, RenewalDecision::Accepted));

    let player = &game.players[0];
    let entry = last_entry(player);
    assert_eq!(entry.kind, PlayerMovementKind::FreeAgentSigning);
    assert_eq!(entry.to_team_id.as_deref(), Some("team-1"));
    let record = recorded(entry);
    assert_eq!(record.source, ContractSource::FreeAgent);
    assert_eq!(record.start.as_deref(), Some("2026-08-01"));
    assert_eq!(record.end.as_deref(), Some("2029-06-30"));
    assert_eq!(record.weekly_wage, 4_000);
}

#[test]
fn a_rejected_free_agent_offer_appends_nothing() {
    let mut game = make_free_agent_game();

    let outcome = offer_free_agent_contract(
        &mut game,
        "free-agent-1",
        RenewalOffer {
            weekly_wage: 1_000,
            contract_years: 3,
        },
    )
    .expect("a lowball offer still returns a decision");

    assert!(!matches!(outcome.decision, RenewalDecision::Accepted));
    assert!(game.players[0].movement_history.is_empty());
}

#[test]
fn a_renewal_of_a_loaned_player_by_the_borrower_is_refused_and_writes_nothing() {
    let mut game = make_game();
    game.players[0].active_loan = Some(ActiveLoan {
        parent_team_id: "team-2".to_string(),
        loan_team_id: "team-1".to_string(),
        start_date: "2026-08-01".to_string(),
        end_date: "2027-01-01".to_string(),
        wage_contribution_pct: 75,
        buy_option_fee: None,
        previous_seasons_minutes: 0,
        previous_seasons_appearances: 0,
        loan_start_minutes: 0,
        loan_start_appearances: 0,
        development_reported_minutes: 0,
        development_reported_appearances: 0,
    });
    let before = game.players[0].movement_history.len();

    let refused = propose_renewal(
        &mut game,
        "player-1",
        RenewalOffer {
            weekly_wage: 15_000,
            contract_years: 3,
        },
    );

    assert!(refused.is_err());
    assert_eq!(game.players[0].movement_history.len(), before);
}

#[test]
fn expiry_appends_released_with_the_reason_expired() {
    let mut game = make_game();
    game.players[0].stage_contract_end(Some("2026-06-30".to_string()));

    ofm_core::contracts::process_contract_expiries(&mut game);

    let player = &game.players[0];
    let entry = last_entry(player);
    assert_eq!(entry.kind, PlayerMovementKind::Released);
    assert_eq!(entry.release_reason, Some(ReleaseReason::Expired));
    assert_eq!(entry.from_team_id.as_deref(), Some("team-1"));
    assert_eq!(player.wage(), 0);
    assert_eq!(player.contract_end(), None);
}

#[test]
fn expiry_is_idempotent_on_the_same_day() {
    let mut game = make_game();
    game.players[0].stage_contract_end(Some("2026-06-30".to_string()));

    ofm_core::contracts::process_contract_expiries(&mut game);
    let after_first = game.players[0].movement_history.len();
    ofm_core::contracts::process_contract_expiries(&mut game);

    assert_eq!(game.players[0].movement_history.len(), after_first);
    assert_eq!(
        game.players[0]
            .movement_history
            .iter()
            .filter(|entry| entry.kind == PlayerMovementKind::Released)
            .count(),
        1
    );
}

#[test]
fn manager_termination_appends_released_with_the_reason_terminated() {
    let mut game = make_squad_game();
    give_squad_depth(&mut game);

    terminate_contract_now(&mut game, "player-1").expect("termination succeeds");

    let player = game.players.iter().find(|p| p.id == "player-1").unwrap();
    let entry = last_entry(player);
    assert_eq!(entry.kind, PlayerMovementKind::Released);
    assert_eq!(entry.release_reason, Some(ReleaseReason::Terminated));
    assert_eq!(player.wage(), 0);
}

#[test]
fn a_renewal_of_a_loaned_out_player_by_the_parent_belongs_to_the_parent() {
    // The user's club (team-1) has him out on loan at team-2: still its contract.
    let mut game = make_game();
    game.players[0].team_id = Some("team-2".to_string());
    game.players[0].active_loan = Some(ActiveLoan {
        parent_team_id: "team-1".to_string(),
        loan_team_id: "team-2".to_string(),
        start_date: "2026-08-01".to_string(),
        end_date: "2027-01-01".to_string(),
        wage_contribution_pct: 75,
        buy_option_fee: None,
        previous_seasons_minutes: 0,
        previous_seasons_appearances: 0,
        loan_start_minutes: 0,
        loan_start_appearances: 0,
        development_reported_minutes: 0,
        development_reported_appearances: 0,
    });

    propose_renewal(
        &mut game,
        "player-1",
        RenewalOffer {
            weekly_wage: 15_000,
            contract_years: 3,
        },
    )
    .expect("the parent club may renew a player it has loaned out");

    let player = &game.players[0];
    let entry = last_entry(player);
    assert_eq!(entry.kind, PlayerMovementKind::Renewal);
    assert_eq!(
        entry.to_team_id.as_deref(),
        Some("team-1"),
        "the parent's contract"
    );
    assert_eq!(
        player.team_id.as_deref(),
        Some("team-2"),
        "he is still out on loan"
    );
}

#[test]
fn a_contract_that_runs_out_during_a_loan_releases_him_from_the_parent() {
    let mut game = make_game();
    game.players[0].team_id = Some("team-2".to_string());
    game.players[0].stage_contract_end(Some("2026-06-30".to_string()));
    game.players[0].active_loan = Some(ActiveLoan {
        parent_team_id: "team-1".to_string(),
        loan_team_id: "team-2".to_string(),
        start_date: "2026-01-01".to_string(),
        end_date: "2027-01-01".to_string(),
        wage_contribution_pct: 75,
        buy_option_fee: None,
        previous_seasons_minutes: 0,
        previous_seasons_appearances: 0,
        loan_start_minutes: 0,
        loan_start_appearances: 0,
        development_reported_minutes: 0,
        development_reported_appearances: 0,
    });

    ofm_core::contracts::process_contract_expiries(&mut game);

    let entry = last_entry(&game.players[0]);
    assert_eq!(entry.kind, PlayerMovementKind::Released);
    assert_eq!(
        entry.from_team_id.as_deref(),
        Some("team-1"),
        "named for the parent club"
    );
    assert!(game.players[0].active_loan.is_none());
}

#[test]
fn a_retired_player_cannot_be_signed_and_nothing_is_written() {
    let mut game = make_free_agent_game();
    game.players[0].retired = true;

    let refused = offer_free_agent_contract(
        &mut game,
        "free-agent-1",
        RenewalOffer {
            weekly_wage: 4_000,
            contract_years: 3,
        },
    );

    assert!(refused.is_err());
    assert!(game.players[0].movement_history.is_empty());
}

/// Given players whose contracts end 400, 365, 181, 180, 90, 30 and 0 days from the game date (1 Aug
///       2026), one already expired, and a player id the game does not have
/// When the warning stages are asked for
/// Then each carries the stage the daily warnings use (a year, six months, three months, the final
///      weeks), a contract beyond a year or already over has none, and the unknown id is left out
#[test]
fn the_warning_stages_are_the_ones_the_daily_warnings_use() {
    let mut game = make_game();
    let ends = [
        ("far", "2027-09-05"),
        ("year", "2027-08-01"),
        ("just-over-six", "2027-01-29"),
        ("six", "2027-01-28"),
        ("three", "2026-10-30"),
        ("final", "2026-08-31"),
        ("today", "2026-08-01"),
        ("expired", "2026-07-27"),
    ];
    game.players = ends
        .iter()
        .map(|(id, end)| make_player_with(id, 1_000, end))
        .collect();
    let mut ids: Vec<String> = ends.iter().map(|(id, _)| id.to_string()).collect();
    ids.push("nobody".to_string());

    let stages = contract_warning_stages(&game, &ids);

    let stage = |id: &str| stages.get(id).copied();
    assert_eq!(stage("far"), Some(None));
    assert_eq!(
        stage("year"),
        Some(Some(ContractWarningStage::TwelveMonths))
    );
    assert_eq!(
        stage("just-over-six"),
        Some(Some(ContractWarningStage::TwelveMonths))
    );
    assert_eq!(stage("six"), Some(Some(ContractWarningStage::SixMonths)));
    assert_eq!(
        stage("three"),
        Some(Some(ContractWarningStage::ThreeMonths))
    );
    assert_eq!(stage("final"), Some(Some(ContractWarningStage::FinalWeeks)));
    assert_eq!(stage("today"), Some(None));
    assert_eq!(stage("expired"), Some(None));
    assert_eq!(stage("nobody"), None);
}

// ---------------------------------------------------------------------------
// Who hears about an expired contract.
//
// The release runs for every club's players, so the message has to be decided
// per player: a manager is told about their own squad, never about the rest of
// the world.
// ---------------------------------------------------------------------------

fn make_rival_team() -> Team {
    let mut team = make_team();
    team.id = "team-2".to_string();
    team.name = "Beta United".to_string();
    team.short_name = "BET".to_string();
    team.manager_id = None;
    team
}

fn expiry_messages(game: &Game) -> Vec<&domain::message::InboxMessage> {
    game.messages
        .iter()
        .filter(|message| message.id.starts_with("contract_expired_"))
        .collect()
}

/// Given an AI club whose player's contract has run out,
/// when the day's expiries are processed,
/// then the player is released and the user's inbox stays empty.
#[test]
fn an_ai_clubs_expired_contract_sends_the_user_nothing() {
    let mut game = make_game();
    game.teams.push(make_rival_team());
    let mut rival_player = make_player_with("rival-1", 5_000, "2026-06-30");
    rival_player.team_id = Some("team-2".to_string());
    game.players = vec![rival_player];

    ofm_core::contracts::process_contract_expiries(&mut game);

    assert_eq!(
        game.players[0].team_id, None,
        "the AI club still releases the player"
    );
    assert!(
        expiry_messages(&game).is_empty(),
        "another club's expiry is not the user's mail"
    );
}

/// Given one of the user's players whose contract has run out,
/// when the day's expiries are processed twice,
/// then one message names the day it happened and the ledger records it.
#[test]
fn the_users_expired_contract_is_sent_once_through_the_ledger() {
    let mut game = make_game();
    game.players[0].stage_contract_end(Some("2026-06-30".to_string()));

    ofm_core::contracts::process_contract_expiries(&mut game);
    ofm_core::contracts::process_contract_expiries(&mut game);

    let sent = expiry_messages(&game);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].id, "contract_expired_player-1_2026-08-01_1");
    assert_eq!(
        sent[0].i18n_params.get("team").map(String::as_str),
        Some("Alpha FC")
    );
    assert!(
        game.emitted_events
            .contains("contract_expired_player-1_2026-08-01_1"),
        "the send is recorded in the ledger, not only in the mailbox"
    );
}

/// Given a player on loan at the user's club from an AI club,
/// when the parent contract runs out,
/// then the user is told, because the player leaves the user's squad.
#[test]
fn a_loanee_whose_parent_contract_expires_is_reported_to_the_borrower() {
    let mut game = make_game();
    game.teams.push(make_rival_team());
    let mut loanee = make_player_with("loanee-1", 5_000, "2026-06-30");
    loanee.team_id = Some("team-1".to_string());
    loanee.active_loan = Some(ActiveLoan {
        parent_team_id: "team-2".to_string(),
        loan_team_id: "team-1".to_string(),
        start_date: "2026-01-01".to_string(),
        end_date: "2026-12-31".to_string(),
        wage_contribution_pct: 100,
        buy_option_fee: None,
        previous_seasons_minutes: 0,
        previous_seasons_appearances: 0,
        loan_start_minutes: 0,
        loan_start_appearances: 0,
        development_reported_minutes: 0,
        development_reported_appearances: 0,
    });
    game.players = vec![loanee];

    ofm_core::contracts::process_contract_expiries(&mut game);

    assert_eq!(game.players[0].team_id, None);
    assert_eq!(expiry_messages(&game).len(), 1);
}

/// Given a player released at expiry who later re-signs and runs out again,
/// when the second expiry is processed on a later day,
/// then the user is told again: the ledger key names the release, not the player.
#[test]
fn a_player_who_expires_again_after_re_signing_is_reported_again() {
    let mut game = make_game();
    game.players[0].stage_contract_end(Some("2026-06-30".to_string()));
    ofm_core::contracts::process_contract_expiries(&mut game);

    game.players[0].team_id = Some("team-1".to_string());
    game.players[0].stage_contract_end(Some("2027-06-30".to_string()));
    game.clock = GameClock::new(Day::from_ymd(2027, 7, 1).unwrap().noon());
    ofm_core::contracts::process_contract_expiries(&mut game);

    let ids: Vec<&str> = expiry_messages(&game)
        .iter()
        .map(|message| message.id.as_str())
        .collect();
    assert_eq!(
        ids,
        vec![
            "contract_expired_player-1_2026-08-01_1",
            "contract_expired_player-1_2027-07-01_2"
        ]
    );
}

/// Given the user terminates a contract,
/// when the release is recorded,
/// then the message goes through the ledger under a key naming that release.
#[test]
fn a_terminated_contract_is_sent_through_the_ledger() {
    let mut game = make_squad_game();
    give_squad_depth(&mut game);

    terminate_contract_now(&mut game, "player-1").expect("termination succeeds");

    assert!(
        game.emitted_events
            .contains("contract_terminated_player-1_2026-08-01_1")
    );
    assert!(
        game.messages
            .iter()
            .any(|message| message.id == "contract_terminated_player-1_2026-08-01_1")
    );
}

/// Given the user terminates a player, re-signs them and terminates them again the same day,
/// when the second release is recorded,
/// then the user is told about both: the key names the release, not the day.
#[test]
fn a_second_termination_on_the_same_day_is_reported_too() {
    let mut game = make_squad_game();
    give_squad_depth(&mut game);
    terminate_contract_now(&mut game, "player-1").expect("first termination succeeds");

    let player = game
        .players
        .iter_mut()
        .find(|player| player.id == "player-1")
        .unwrap();
    player.team_id = Some("team-1".to_string());
    player.stage_contract_end(Some("2026-10-15".to_string()));
    player.stage_wage(12_000);
    terminate_contract_now(&mut game, "player-1").expect("second termination succeeds");

    let terminated: Vec<&str> = game
        .messages
        .iter()
        .filter(|message| message.id.starts_with("contract_terminated_player-1_"))
        .map(|message| message.id.as_str())
        .collect();
    assert_eq!(
        terminated,
        vec![
            "contract_terminated_player-1_2026-08-01_1",
            "contract_terminated_player-1_2026-08-01_2"
        ]
    );
}

// --- Delegated renewals outside the routine success -------------------------------------------

fn delegate(
    game: &mut Game,
    player_ids: Option<Vec<String>>,
    max_wage_increase_pct: u32,
) -> Result<ofm_core::contracts::DelegatedRenewalReport, String> {
    delegate_renewals(
        game,
        DelegatedRenewalOptions {
            player_ids,
            max_wage_increase_pct,
            max_contract_years: 3,
        },
    )
}

fn only_player_1() -> Option<Vec<String>> {
    Some(vec!["player-1".to_string()])
}

fn assistant_rated(level: u8) -> Staff {
    let mut assistant = make_assistant_manager();
    assistant.attributes.coaching = level;
    assistant.attributes.judging_ability = level;
    assistant.attributes.judging_potential = level;
    assistant
}

/// The counts (success, stalled, failure) and the one case's status and note.
fn sole_case(
    report: &ofm_core::contracts::DelegatedRenewalReport,
) -> (u32, u32, u32, DelegatedRenewalResultStatus, Option<&str>) {
    assert_eq!(report.cases.len(), 1, "one player, one case");
    let case = &report.cases[0];
    (
        report.success_count,
        report.stalled_count,
        report.failure_count,
        case.status.clone(),
        case.note_key.as_deref(),
    )
}

/// Given team-1's assistant, and a team-2 player whose contract also ends within the year
/// When the manager delegates every renewal due
/// Then only team-1's player-1 is handled; the other club's player is left as he was
#[test]
fn the_assistant_only_renews_his_own_clubs_players() {
    let mut game = make_game();
    game.staff.push(make_assistant_manager());
    let mut theirs = make_player_with("theirs", 12_000, "2026-10-15");
    theirs.team_id = Some("team-2".to_string());
    game.players.push(theirs);

    let report = delegate(&mut game, None, 35).expect("a report");

    let handled: Vec<&str> = report
        .cases
        .iter()
        .map(|case| case.player_id.as_str())
        .collect();
    assert_eq!(handled, vec!["player-1"]);
    let theirs = game.players.iter().find(|p| p.id == "theirs").unwrap();
    assert_eq!(
        (theirs.wage(), theirs.contract_end()),
        (12_000, Some("2026-10-15"))
    );
}

/// Given team-1 has a coach but no assistant manager, and team-2 has an assistant manager
/// When the manager delegates player-1's renewal
/// Then it is refused: only the club's own assistant manager can take it on
#[test]
fn delegation_needs_the_clubs_own_assistant_manager() {
    let mut game = make_game();
    let mut coach = make_assistant_manager();
    coach.id = "coach".to_string();
    coach.role = StaffRole::Coach;
    let mut elsewhere = make_assistant_manager();
    elsewhere.id = "elsewhere".to_string();
    elsewhere.team_id = Some("team-2".to_string());
    game.staff = vec![coach, elsewhere];

    let result = delegate(&mut game, only_player_1(), 35);

    assert_eq!(
        result.err().as_deref(),
        Some("be.error.contracts.noAssistantManagerAssigned")
    );
}

/// Given player-1 wants 14,000 a week, on 12,000, and the assistant may not raise his wage at all
/// When the manager delegates his renewal
/// Then it stalls beyond the assistant's limits, counted once
#[test]
fn a_renewal_beyond_the_assistants_limits_is_reported_as_stalled() {
    let mut game = make_game();
    game.staff.push(make_assistant_manager());

    let report = delegate(&mut game, only_player_1(), 0).expect("a report");

    assert_eq!(
        sole_case(&report),
        (
            0,
            1,
            0,
            DelegatedRenewalResultStatus::Stalled,
            Some("be.msg.delegatedRenewals.notes.beyondLimits")
        )
    );
}

/// Given a club whose wage bill (player-1's 12,000) is exactly its budget, with squad depth to
///       spare, and an assistant the player would sign for at 14,000
/// When the manager delegates player-1's renewal
/// Then it stalls on the board's wage policy, counted once: 14,000 is past the 13,200 the
///      board allows a club within its budget
#[test]
fn a_renewal_the_board_will_not_fund_is_stalled_by_the_wage_policy() {
    let mut game = make_game();
    game.staff.push(make_assistant_manager());
    give_squad_depth(&mut game);
    game.teams[0].wage_budget = 12_000;

    let report = delegate(&mut game, only_player_1(), 35).expect("a report");

    assert_eq!(
        sole_case(&report),
        (
            0,
            1,
            0,
            DelegatedRenewalResultStatus::Stalled,
            Some("be.msg.delegatedRenewals.notes.boardWagePolicy")
        )
    );
    assert_eq!(
        (game.players[0].wage(), game.players[0].contract_end()),
        (12_000, Some("2026-10-15")),
        "a stalled renewal leaves the contract as it was"
    );
}

/// Given an assistant rated 42 throughout, so player-1, worth 2,693,400, scores him 87
///       (42 + 16 + 37 + 14 - 22)
/// When the manager delegates player-1's renewal
/// Then the player would rather talk to the manager: the case stalls and talks stay open
#[test]
fn a_player_the_assistant_scores_between_72_and_94_is_left_for_the_manager() {
    let mut game = make_game();
    game.staff.push(assistant_rated(42));

    let report = delegate(&mut game, only_player_1(), 35).expect("a report");

    assert_eq!(
        sole_case(&report),
        (
            0,
            1,
            0,
            DelegatedRenewalResultStatus::Stalled,
            Some("be.msg.delegatedRenewals.notes.prefersManager")
        )
    );
    assert_eq!(
        game.players[0]
            .morale_core
            .renewal_state
            .as_ref()
            .map(|state| state.status.clone()),
        Some(RenewalSessionStatus::Open)
    );
}

/// Given an assistant rated 10 throughout, and player-1 with no trust in the manager and morale
///       20, so he scores the assistant 12
/// When the manager delegates his renewal
/// Then the player refuses: the case fails over the relationship, counted once
#[test]
fn a_player_the_assistant_scores_below_72_refuses_him() {
    let mut game = make_game();
    game.staff.push(assistant_rated(10));
    game.players[0].morale_core.manager_trust = 0;
    game.players[0].morale = 20;

    let report = delegate(&mut game, only_player_1(), 35).expect("a report");

    assert_eq!(
        sole_case(&report),
        (
            0,
            0,
            1,
            DelegatedRenewalResultStatus::Failed,
            Some("be.msg.delegatedRenewals.notes.relationshipBlocked")
        )
    );
}

/// Given a one-year renewal signed on 29 june 2026
/// When the manager agrees the renewal
/// Then it ends on 30 June 2027 and is recorded as the current contract.
#[test]
fn a_one_year_renewal_on_29_june_ends_on_30_june_next_year() {
    let mut game = make_game();
    game.players[0].date_of_birth = "1990-01-01".to_string();
    game.clock.current_date = Day::from_ymd(2026, 6, 29).unwrap().noon();
    let outcome = propose_renewal(
        &mut game,
        "player-1",
        RenewalOffer {
            weekly_wage: 30_000,
            contract_years: 1,
        },
    )
    .expect("the offer resolves");
    assert_eq!(outcome.decision, RenewalDecision::Accepted);
    assert_eq!(game.players[0].contract_end(), Some("2027-06-30"));
}

/// Given a one-year renewal signed on 30 june 2026
/// When the manager agrees the renewal
/// Then it ends on 30 June 2027 and is recorded as the current contract.
#[test]
fn a_one_year_renewal_on_30_june_ends_on_30_june_next_year() {
    let mut game = make_game();
    game.players[0].date_of_birth = "1990-01-01".to_string();
    game.clock.current_date = Day::from_ymd(2026, 6, 30).unwrap().noon();
    let outcome = propose_renewal(
        &mut game,
        "player-1",
        RenewalOffer {
            weekly_wage: 30_000,
            contract_years: 1,
        },
    )
    .expect("the offer resolves");
    assert_eq!(outcome.decision, RenewalDecision::Accepted);
    assert_eq!(game.players[0].contract_end(), Some("2027-06-30"));
}

/// Given a one-year renewal signed on 1 july 2026
/// When the manager agrees the renewal
/// Then it ends on 30 June 2027 and is recorded as the current contract.
#[test]
fn a_one_year_renewal_on_1_july_ends_on_30_june_next_year() {
    let mut game = make_game();
    game.players[0].date_of_birth = "1990-01-01".to_string();
    game.clock.current_date = Day::from_ymd(2026, 7, 1).unwrap().noon();
    let outcome = propose_renewal(
        &mut game,
        "player-1",
        RenewalOffer {
            weekly_wage: 30_000,
            contract_years: 1,
        },
    )
    .expect("the offer resolves");
    assert_eq!(outcome.decision, RenewalDecision::Accepted);
    assert_eq!(game.players[0].contract_end(), Some("2027-06-30"));
}

/// Given a one-year renewal signed on 31 december 2026
/// When the manager agrees the renewal
/// Then it ends on 30 June 2027 and is recorded as the current contract.
#[test]
fn a_one_year_renewal_on_31_december_ends_on_30_june_next_year() {
    let mut game = make_game();
    game.players[0].date_of_birth = "1990-01-01".to_string();
    game.clock.current_date = Day::from_ymd(2026, 12, 31).unwrap().noon();
    let outcome = propose_renewal(
        &mut game,
        "player-1",
        RenewalOffer {
            weekly_wage: 30_000,
            contract_years: 1,
        },
    )
    .expect("the offer resolves");
    assert_eq!(outcome.decision, RenewalDecision::Accepted);
    assert_eq!(game.players[0].contract_end(), Some("2027-06-30"));
}

/// Given a one-year renewal signed on 1 january 2026
/// When the manager agrees the renewal
/// Then it ends on 30 June 2027 and is recorded as the current contract.
#[test]
fn a_one_year_renewal_on_1_january_ends_on_30_june_next_year() {
    let mut game = make_game();
    game.players[0].date_of_birth = "1990-01-01".to_string();
    game.clock.current_date = Day::from_ymd(2026, 1, 1).unwrap().noon();
    let outcome = propose_renewal(
        &mut game,
        "player-1",
        RenewalOffer {
            weekly_wage: 30_000,
            contract_years: 1,
        },
    )
    .expect("the offer resolves");
    assert_eq!(outcome.decision, RenewalDecision::Accepted);
    assert_eq!(game.players[0].contract_end(), Some("2027-06-30"));
}
