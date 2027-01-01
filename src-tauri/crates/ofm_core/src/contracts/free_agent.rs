//! Signing free agents: the offer talks open on, the affordability projection, the
//! signing flow that puts a contract-less player on the manager's books, and the
//! announcement message.

use super::*;
use crate::player_knowledge::VisibleExpectedWage;

pub fn project_free_agent_contract_impact(
    game: &Game,
    player_id: &str,
    offered_wage: u32,
) -> Result<RenewalFinancialProjection, String> {
    let team = managed_team(game)?;
    let player = free_agent(game, player_id)?;

    Ok(project_contract_offer_financial_impact(
        game,
        team,
        player,
        offered_wage,
    ))
}

/// What a free agent would ask of the manager's club, as far as the club can tell: a range until it
/// holds a current scout report on him.
pub fn free_agent_expected_wage(
    game: &Game,
    player_id: &str,
) -> Result<VisibleExpectedWage, String> {
    let team = managed_team(game)?;
    let player = free_agent(game, player_id)?;
    Ok(visible_expected_wage(game, player, team))
}

/// The terms the manager's first offer to a free agent starts from: the wage he expects as far as
/// the club can tell, or the middle of a range ([`opening_wage`]), for the years a player his age
/// expects. A player who improved since the report can ask for more, but [`offer_free_agent_contract`] never takes this
/// wage as an insult.
pub fn free_agent_opening_offer(game: &Game, player_id: &str) -> Result<RenewalOffer, String> {
    let team = managed_team(game)?;
    let player = free_agent(game, player_id)?;
    let today = game.clock.today();
    Ok(RenewalOffer {
        weekly_wage: opening_wage(game, player, team),
        contract_years: expected_contract_years(player, today),
    })
}

fn free_agent<'game>(game: &'game Game, player_id: &str) -> Result<&'game Player, String> {
    free_agent_index(game, player_id).map(|index| &game.players[index])
}

/// Where the free agent sits in `game.players`: an index, so the signing can change him.
fn free_agent_index(game: &Game, player_id: &str) -> Result<usize, String> {
    let index = game
        .players
        .iter()
        .position(|candidate| candidate.id == player_id)
        .ok_or(ERR_PLAYER_NOT_FOUND.to_string())?;

    let player = &game.players[index];
    if player.retired || player.team_id.is_some() {
        return Err(ERR_PLAYER_NOT_FREE_AGENT.to_string());
    }

    Ok(index)
}

pub fn offer_free_agent_contract(
    game: &mut Game,
    player_id: &str,
    offer: RenewalOffer,
) -> Result<RenewalOutcome, String> {
    let team = managed_team(game)?.clone();
    let player_index = free_agent_index(game, player_id)?;

    let current_date = game.clock.today();
    let cooled_off = cool_stale_renewal_session(&mut game.players[player_index], current_date);
    let today = current_date.to_iso();
    let player = &game.players[player_index];
    let round = next_renewal_round(player, Some(today.as_str()));
    let expected_wage = expected_wage(player, &team, current_date);
    let expected_years = expected_contract_years(player, current_date);
    let reference_wage = reference_player_wage(player, current_date);
    let minimum_wage = minimum_acceptable_wage(reference_wage).min(expected_wage);
    // The first offer the game itself suggests must not end the talks (the maintainer's ruling, 29 Oct
    // 2026), however much more than his report he asks today.
    let suggested_wage = opening_wage(game, player, &team);
    let is_insulting = offer.weekly_wage < suggested_wage
        && is_insulting_wage_offer(expected_wage, offer.weekly_wage);

    let reject = |player: &Player, status: RenewalSessionStatus| {
        let terminal = status == RenewalSessionStatus::Blocked;
        let feedback = build_renewal_feedback(
            player,
            current_date,
            RenewalDecision::Rejected,
            status.clone(),
            round,
            expected_wage,
            false,
        );
        renewal_outcome(
            RenewalDecision::Rejected,
            None,
            None,
            status,
            terminal,
            cooled_off,
            Some(feedback),
        )
    };
    if offer.contract_years == 0 || offer.contract_years > MAX_CONTRACT_YEARS {
        return Ok(reject(player, RenewalSessionStatus::Stalled));
    }

    if is_insulting {
        let player = &mut game.players[player_index];
        block_free_agent_talks(player, current_date, round);
        return Ok(reject(player, RenewalSessionStatus::Blocked));
    }

    if offer.weekly_wage < minimum_wage {
        return Ok(reject(player, RenewalSessionStatus::Stalled));
    }

    if offer.weekly_wage >= expected_wage && offer.contract_years >= expected_years {
        return accept_free_agent_offer(
            game,
            player_index,
            &team,
            offer,
            round,
            expected_wage,
            cooled_off,
        );
    }

    let player = &mut game.players[player_index];
    let state = player
        .morale_core
        .renewal_state
        .get_or_insert_with(ContractRenewalState::default);
    state.last_attempt_date = Some(today);
    state.conversation_round = round;
    state.status = RenewalSessionStatus::Open;
    state.manager_blocked_until = None;
    state.last_outcome = Some(RenewalSessionOutcome::Stalled);

    Ok(renewal_outcome(
        RenewalDecision::CounterOffer,
        Some(expected_wage),
        Some(expected_years),
        RenewalSessionStatus::Open,
        false,
        cooled_off,
        Some(build_renewal_feedback(
            player,
            current_date,
            RenewalDecision::CounterOffer,
            RenewalSessionStatus::Open,
            round,
            expected_wage,
            false,
        )),
    ))
}

fn block_free_agent_talks(player: &mut Player, current_date: Day, round: u8) {
    let state = player
        .morale_core
        .renewal_state
        .get_or_insert_with(ContractRenewalState::default);
    state.last_attempt_date = Some(current_date.to_iso());
    state.conversation_round = round;
    state.status = RenewalSessionStatus::Blocked;
    state.manager_blocked_until = renewal_blocked_until(current_date).map(Day::to_iso);
    state.last_outcome = Some(RenewalSessionOutcome::BlockedByManager);
}

fn accept_free_agent_offer(
    game: &mut Game,
    player_index: usize,
    team: &Team,
    offer: RenewalOffer,
    round: u8,
    expected_wage: u32,
    cooled_off: bool,
) -> Result<RenewalOutcome, String> {
    let current_date = game.clock.today();
    let verdict = wage_policy_verdict(game, team, &game.players[player_index], offer.weekly_wage);
    if !verdict.permits() {
        return Err(renewal_wage_policy_error_message(team));
    }

    let shirt = crate::roster::resolve_jersey_for(game, &game.players[player_index], team);
    sign_free_agent(
        game,
        player_index,
        team,
        offer.weekly_wage,
        offer.contract_years,
        current_date,
        shirt,
    )?;
    let player = &mut game.players[player_index];
    // The board waived the cap for a first-team place. The next offer must count him.
    if verdict == WagePolicyVerdict::OverPolicyToKeepSquadFloor
        || crate::leaving_the_game::has_outgrown_the_academy(player, current_date)
    {
        player.squad_role = domain::player::SquadRole::Senior;
    }

    game.messages.push(free_agent_signed_message(
        &player.id,
        &player.full_name,
        &team.name,
        offer.contract_years,
        &current_date.to_iso(),
    ));

    Ok(renewal_outcome(
        RenewalDecision::Accepted,
        None,
        None,
        RenewalSessionStatus::Agreed,
        true,
        cooled_off,
        Some(with_wage_policy_waiver(
            build_renewal_feedback(
                player,
                current_date,
                RenewalDecision::Accepted,
                RenewalSessionStatus::Agreed,
                round,
                expected_wage,
                false,
            ),
            verdict,
        )),
    ))
}

pub(crate) fn free_agent_signed_message(
    player_id: &str,
    player_name: &str,
    team_name: &str,
    contract_years: u32,
    date: &str,
) -> InboxMessage {
    let mut i18n_params = std::collections::HashMap::new();
    i18n_params.insert("player".to_string(), player_name.to_string());
    i18n_params.insert("team".to_string(), team_name.to_string());
    i18n_params.insert("years".to_string(), contract_years.to_string());

    InboxMessage::new(
        format!("free_agent_signed_{}", player_id),
        String::new(),
        String::new(),
        String::new(),
        date.to_string(),
    )
    .with_category(MessageCategory::Contract)
    .with_priority(MessagePriority::Urgent)
    .with_sender_role("")
    .with_i18n(
        "be.msg.freeAgentSigned.subject",
        "be.msg.freeAgentSigned.body",
        i18n_params,
    )
    .with_sender_i18n("be.sender.assistantManager", "be.role.assistantManager")
}

/// Sign a free agent to `team` on the given terms: the club, the contract, a
/// shirt number, the movement record and the morale of a player who has found
/// a club. The one way a free agent joins a club — the player's own offer and
/// the squad-floor top-up both come through here, so a signing means the same
/// thing whoever makes it. Whether the deal should happen at all (the wage
/// policy, the player's demands) and which shirt is free are the caller's
/// questions, not this one's.
pub(crate) fn sign_free_agent(
    game: &mut Game,
    player_index: usize,
    team: &Team,
    weekly_wage: u32,
    contract_years: u32,
    current_date: Day,
    jersey_number: Option<u8>,
) -> Result<(), String> {
    let new_contract_end = contract_end_after(current_date, contract_years)
        .ok_or(ERR_UNABLE_TO_CALCULATE_CONTRACT_END_DATE.to_string())?;

    let player = &mut game.players[player_index];
    player.team_id = Some(team.id.clone());
    player.jersey_number = jersey_number;
    player.transfer_listed = false;
    player.loan_listed = false;
    player.transfer_offers.clear();
    record_movement(
        player,
        contract_entry(
            PlayerMovementKind::FreeAgentSigning,
            current_date,
            team,
            contract_record(
                current_date,
                new_contract_end,
                weekly_wage,
                ContractSource::FreeAgent,
            ),
        ),
    );
    if matches!(
        player
            .morale_core
            .unresolved_issue
            .as_ref()
            .map(|issue| &issue.category),
        Some(domain::player::PlayerIssueCategory::Contract)
    ) {
        player.morale_core.unresolved_issue = None;
    }
    player.morale_core.renewal_state = None;
    player.morale = (i16::from(player.morale) + 6).clamp(0, 100) as u8;
    player.morale_core.manager_trust = player.morale_core.manager_trust.max(55);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{
        club_in_442, game_with_user_at_user, rated_player, uniform_attributes,
    };
    use domain::player::Position;

    fn released_keeper(id: &str, age: i32) -> Player {
        use crate::squad_planning::test_fixtures::{aged, free_agent};
        let mut keeper = aged(age, free_agent(id, Position::Goalkeeper, 50));
        keeper.squad_role = domain::player::SquadRole::Youth;
        keeper
    }

    fn keeper_offer() -> RenewalOffer {
        RenewalOffer {
            weekly_wage: 20_000,
            contract_years: 3,
        }
    }

    /// Given a released keeper who has turned 22,
    /// when the manager signs him within budget, then he counts as a senior.
    #[test]
    fn a_keeper_who_has_outgrown_the_academy_joins_as_a_senior() {
        let mut game = crate::squad_planning::test_fixtures::world();
        game.players.push(released_keeper("keeper", 22));

        let outcome = offer_free_agent_contract(&mut game, "keeper", keeper_offer()).unwrap();

        assert_eq!(outcome.decision, RenewalDecision::Accepted);
        assert_eq!(crate::squad_floor::senior_counts(&game, "user")[0], 4);
    }

    /// Given a released keeper on his 21st birthday,
    /// when the manager signs him for three years, then he joins the senior squad immediately.
    #[test]
    fn a_keeper_signed_on_his_21st_birthday_joins_as_a_senior() {
        use crate::squad_planning::test_fixtures::{found, world};
        let mut game = world();
        let mut keeper = released_keeper("keeper", 21);
        keeper.date_of_birth = "2005-08-03".into();
        game.players.push(keeper);

        let outcome = offer_free_agent_contract(&mut game, "keeper", keeper_offer()).unwrap();

        assert_eq!(outcome.decision, RenewalDecision::Accepted);
        let signed = found(&game, "keeper");
        assert_eq!(signed.contract_end(), Some("2029-06-30"));
        assert_eq!(signed.squad_role, domain::player::SquadRole::Senior);
    }

    /// Given an 18-year-old released from an academy,
    /// when the manager signs him within budget, then he stays in the academy.
    #[test]
    fn an_18_year_old_signed_within_budget_stays_in_the_academy() {
        use crate::squad_planning::test_fixtures::{found, world};
        let mut game = world();
        game.players.push(released_keeper("keeper", 18));

        let outcome = offer_free_agent_contract(&mut game, "keeper", keeper_offer()).unwrap();

        assert_eq!(outcome.decision, RenewalDecision::Accepted);
        let signed = found(&game, "keeper");
        assert_eq!(signed.team_id.as_deref(), Some("user"));
        assert_eq!(signed.squad_role, domain::player::SquadRole::Youth);
    }

    /// Given one keeper staying past June and no wage room,
    /// when a released 18-year-old signs under the waiver, then the next over-budget offer fails.
    #[test]
    fn a_keeper_signed_to_meet_the_minimum_uses_up_the_waiver() {
        use crate::squad_planning::test_fixtures::{found, world};
        let mut game = world();
        game.players
            .retain(|p| p.id != "user_Goalkeeper1" && p.id != "user_Goalkeeper2");
        game.teams[0].wage_budget = 1_000;
        game.players.push(released_keeper("first", 18));
        game.players.push(released_keeper("second", 18));

        let first = offer_free_agent_contract(&mut game, "first", keeper_offer()).unwrap();
        assert_eq!(first.decision, RenewalDecision::Accepted);
        let second = offer_free_agent_contract(&mut game, "second", keeper_offer());

        assert_eq!(
            second.unwrap_err(),
            renewal_wage_policy_error_message(&game.teams[0])
        );
        assert_eq!(
            found(&game, "first").squad_role,
            domain::player::SquadRole::Senior
        );
        assert_eq!(found(&game, "second").team_id, None);
    }

    fn free_agent_scouted_at(reported: u8, now: u8) -> Game {
        let mut club = club_in_442("user");
        club.reputation = 50;
        let mut target = rated_player("target", "former", Position::Striker, now);
        target.team_id = None;
        target.date_of_birth = "2000-01-01".into();
        let mut game = game_with_user_at_user(vec![club], vec![target]);
        game.scouted_players.push(crate::game::ScoutedPlayer {
            player_id: "target".into(),
            scouted_on: "2026-08-01".into(),
            attributes: uniform_attributes(reported),
            potential: None,
            scout_name: None,
        });
        game
    }

    /// Given a free agent rated 74 when scouted and 76 today
    /// When the manager sends the opening offer
    /// Then he counters the request in the report with his own
    #[test]
    fn an_improved_free_agent_counters_the_opening_offer_at_his_own_rating() {
        let mut game = free_agent_scouted_at(74, 76);

        let offer = free_agent_opening_offer(&game, "target").unwrap();
        assert_eq!(offer.weekly_wage, 17_000);
        let reply = offer_free_agent_contract(&mut game, "target", offer).unwrap();

        assert_eq!(reply.decision, RenewalDecision::CounterOffer);
        assert_eq!(reply.suggested_wage, Some(18_000));
    }

    /// Given a free agent who improved from 60 to 70 since the report, more than a season brings
    /// When the manager sends the opening offer
    /// Then he may turn it down, but he is not insulted: the manager can offer again at once
    #[test]
    fn a_free_agent_who_improved_by_ten_is_not_insulted_by_the_opening_offer() {
        let mut game = free_agent_scouted_at(60, 70);

        let offer = free_agent_opening_offer(&game, "target").unwrap();
        let reply = offer_free_agent_contract(&mut game, "target", offer).unwrap();

        assert_ne!(reply.session_status, RenewalSessionStatus::Blocked);
        let talks = game.players[0].morale_core.renewal_state.as_ref();
        assert!(talks.is_none_or(|talks| talks.manager_blocked_until.is_none()));
    }

    /// Given a low-rated free agent who asks for far more than his report says, as the wages of such
    ///       players are rounded to a few steps
    /// When the manager sends the opening offer, or a little less than it
    /// Then the opening offer keeps the talks open, and the lower one is the insult it is to him
    #[test]
    fn only_an_offer_under_the_opening_one_can_insult_a_free_agent() {
        let mut game = free_agent_scouted_at(21, 24);
        game.players[0].date_of_birth = "2005-01-01".into();
        game.players[0].morale = 75;
        let opening = free_agent_opening_offer(&game, "target").unwrap();
        let ask = expected_wage(&game.players[0], &game.teams[0], game.clock.today());
        assert!(is_insulting_wage_offer(ask, opening.weekly_wage));
        let status_after = |weekly_wage: u32| {
            let offer = RenewalOffer {
                weekly_wage,
                contract_years: opening.contract_years,
            };
            offer_free_agent_contract(&mut game.clone(), "target", offer)
                .unwrap()
                .session_status
        };

        assert_eq!(
            status_after(opening.weekly_wage),
            RenewalSessionStatus::Stalled
        );
        assert_eq!(
            status_after(opening.weekly_wage - 1),
            RenewalSessionStatus::Blocked
        );
    }
}
