use crate::contract_wage_policy::{WagePolicyVerdict, wage_policy_verdict};
use crate::contracts::{
    ContractWarningStage, DelegatedRenewalCase, DelegatedRenewalOptions, DelegatedRenewalReport,
    DelegatedRenewalResultStatus, ERR_RENEWAL_DOES_NOT_EXTEND, RENEWAL_MINIMUM_YEARS_KEY,
    contract_warning_stage, expected_renewal_years, has_active_manager_block,
    has_let_expire_intent, minimum_renewal_years, renewal_ask, round_up_to_nearest_thousand,
    worth_on,
};
use crate::game::Game;
use domain::date::Day;
use domain::message::{
    DelegatedRenewalCaseData as DelegatedRenewalCaseMessageData, DelegatedRenewalReportData,
    InboxMessage, MessageCategory, MessageContext, MessagePriority,
};
use domain::player::{ContractRenewalState, Player, RenewalSessionOutcome, RenewalSessionStatus};
use domain::staff::StaffRole;
use std::collections::{HashMap, HashSet};

const ERR_NO_ASSISTANT_MANAGER_ASSIGNED: &str = "be.error.contracts.noAssistantManagerAssigned";

fn delegated_candidates(game: &Game, team_id: &str, player_ids: Option<Vec<String>>) -> Vec<usize> {
    let books = crate::club_books::ClubBooks::of(game);
    let selected = player_ids.map(|ids| ids.into_iter().collect::<HashSet<_>>());
    let mut candidates: Vec<_> = books
        .registered(&game.players, team_id)
        .filter(|(_, player)| player.contract_end().is_some())
        .filter(|(_, player)| match &selected {
            Some(ids) => ids.contains(&player.id),
            None => {
                !has_let_expire_intent(player)
                    && contract_warning_stage(player.contract_end(), game.clock.today()).is_some()
            }
        })
        .map(|(index, _)| index)
        .collect();
    order_candidates(game, team_id, &books, &mut candidates);
    candidates
}

fn order_candidates(
    game: &Game,
    team_id: &str,
    books: &crate::club_books::ClubBooks,
    candidates: &mut [usize],
) {
    let club = books.club(team_id);
    let seniors = crate::squad_floor::senior_counts_among(game, team_id, club);
    crate::ai_contracts::order_renewals(game, team_id, club, seniors, candidates);
}

pub fn delegate_renewals(
    game: &mut Game,
    options: DelegatedRenewalOptions,
) -> Result<DelegatedRenewalReport, String> {
    let manager_team_id = game
        .manager
        .team_id
        .clone()
        .ok_or("be.error.noTeamAssigned".to_string())?;
    let team = game
        .teams
        .iter()
        .find(|candidate| candidate.id == manager_team_id)
        .ok_or("be.error.managedTeamNotFound".to_string())?
        .clone();
    let assistant = game
        .staff
        .iter()
        .find(|staff| {
            staff.team_id.as_deref() == Some(team.id.as_str())
                && staff.role == StaffRole::AssistantManager
        })
        .ok_or(ERR_NO_ASSISTANT_MANAGER_ASSIGNED.to_string())?;
    let current_date = game.clock.today();
    let today = current_date.to_iso();
    let max_years = options.max_contract_years.max(1);
    let mut waiting = delegated_candidates(game, &team.id, options.player_ids);
    let mut report = DelegatedRenewalReport {
        success_count: 0,
        failure_count: 0,
        stalled_count: 0,
        cases: Vec::new(),
    };

    while !waiting.is_empty() {
        let player_index = waiting.remove(0);
        let player = &game.players[player_index];
        let expected_wage = renewal_ask(player, &team, current_date);
        let expected_years = expected_renewal_years(player, current_date);
        let max_wage = round_up_to_nearest_thousand(
            player
                .wage()
                .saturating_mul(100 + options.max_wage_increase_pct)
                / 100,
        );

        let mut case = DelegatedRenewalCase {
            player_id: player.id.clone(),
            player_name: player.match_name.clone(),
            status: DelegatedRenewalResultStatus::Failed,
            agreed_wage: None,
            agreed_years: None,
            note: String::new(),
            note_key: None,
            note_params: HashMap::new(),
        };

        if has_let_expire_intent(player) {
            report.failure_count += 1;
            case.note = String::new();
            case.note_key = Some("be.msg.delegatedRenewals.notes.markedLetExpire".to_string());
            report.cases.push(case);
            continue;
        }

        if has_active_manager_block(player, current_date) {
            report.failure_count += 1;
            case.note = String::new();
            case.note_key = Some("be.msg.delegatedRenewals.notes.managerBlocked".to_string());
            report.cases.push(case);
            continue;
        }

        let Some(expected_years) = expected_years else {
            report.stalled_count += 1;
            case.status = DelegatedRenewalResultStatus::Stalled;
            case.note_key = Some(ERR_RENEWAL_DOES_NOT_EXTEND.to_string());
            report.cases.push(case);
            continue;
        };
        let agreed_years = expected_years.min(max_years);

        if max_wage < expected_wage || max_years < expected_years {
            report.stalled_count += 1;
            case.status = DelegatedRenewalResultStatus::Stalled;
            case.note = String::new();
            let (key, params) = delegated_limit_note(
                player,
                current_date,
                max_years,
                expected_wage,
                expected_years,
            );
            case.note_key = Some(key.to_string());
            case.note_params = params;
            let player = &mut game.players[player_index];
            let state = player
                .morale_core
                .renewal_state
                .get_or_insert_with(ContractRenewalState::default);
            state.status = RenewalSessionStatus::Stalled;
            state.last_assistant_attempt_date = Some(today.clone());
            state.last_outcome = Some(RenewalSessionOutcome::Stalled);
            state.conversation_round = 0;
            report.cases.push(case);
            continue;
        }

        let delegation_score = assistant_delegation_score(assistant, player, current_date);

        if delegation_score >= 95 {
            let agreed_wage = expected_wage.min(max_wage);
            let player_for_policy = player.clone();
            let verdict = wage_policy_verdict(game, &team, &player_for_policy, agreed_wage);
            if !verdict.permits() {
                report.stalled_count += 1;
                case.status = DelegatedRenewalResultStatus::Stalled;
                case.note = String::new();
                case.note_key = Some("be.msg.delegatedRenewals.notes.boardWagePolicy".to_string());
                case.note_params =
                    delegated_note_params(&[("budget", team.wage_budget.to_string())]);
                let player = &mut game.players[player_index];
                let state = player
                    .morale_core
                    .renewal_state
                    .get_or_insert_with(ContractRenewalState::default);
                state.status = RenewalSessionStatus::Stalled;
                state.last_assistant_attempt_date = Some(today.clone());
                state.last_outcome = Some(RenewalSessionOutcome::Stalled);
                state.conversation_round = 0;
                report.cases.push(case);
                continue;
            }

            crate::contracts::apply_agreed_renewal(
                &mut game.players[player_index],
                &team,
                agreed_wage,
                agreed_years,
                current_date,
                crate::contracts::RenewalAgreedBy::Assistant,
            )?;
            // He may have taken the place the next one was needed for.
            let books = crate::club_books::ClubBooks::of(game);
            order_candidates(game, &team.id, &books, &mut waiting);
            let player = &game.players[player_index];

            report.success_count += 1;
            case.status = DelegatedRenewalResultStatus::Successful;
            case.agreed_wage = Some(player.wage());
            case.agreed_years = Some(agreed_years);
            case.note = String::new();
            case.note_key = Some(
                if verdict == WagePolicyVerdict::OverPolicyToKeepSquadFloor {
                    "be.msg.delegatedRenewals.notes.completedToKeepSquadFloor"
                } else {
                    "be.msg.delegatedRenewals.notes.completed"
                }
                .to_string(),
            );
            report.cases.push(case);
            continue;
        }

        if delegation_score >= 72 {
            report.stalled_count += 1;
            case.status = DelegatedRenewalResultStatus::Stalled;
            case.note = String::new();
            case.note_key = Some("be.msg.delegatedRenewals.notes.prefersManager".to_string());
            case.note_params = delegated_note_params(&[
                ("wage", expected_wage.to_string()),
                ("years", expected_years.to_string()),
            ]);
            let player = &mut game.players[player_index];
            let state = player
                .morale_core
                .renewal_state
                .get_or_insert_with(ContractRenewalState::default);
            state.status = RenewalSessionStatus::Open;
            state.last_assistant_attempt_date = Some(today.clone());
            state.last_outcome = Some(RenewalSessionOutcome::Stalled);
            state.conversation_round = 0;
            report.cases.push(case);
            continue;
        }

        report.failure_count += 1;
        case.note = String::new();
        case.note_key = Some("be.msg.delegatedRenewals.notes.relationshipBlocked".to_string());
        let player = &mut game.players[player_index];
        let state = player
            .morale_core
            .renewal_state
            .get_or_insert_with(ContractRenewalState::default);
        state.status = RenewalSessionStatus::Stalled;
        state.last_assistant_attempt_date = Some(today.clone());
        state.last_outcome = Some(RenewalSessionOutcome::RejectedByPlayer);
        state.conversation_round = 0;
        report.cases.push(case);
    }

    if !report.cases.is_empty() {
        let team_name = team.name.clone();
        // Which attempt of the day this is. The suffix used to be
        // `game.messages.len()`, which is a property of the mailbox rather than
        // of the report: delete a message and the next report reuses an id the
        // last one already had. Counting the ledger's own entries is stable,
        // because nothing removes from the ledger.
        let prefix = format!("delegated_renewals_{}_{}_", team.id, today);
        let attempt = game
            .emitted_events
            .iter()
            .filter(|key| key.starts_with(&prefix))
            .count();
        let message =
            delegated_renewal_report_message(&team.id, &team_name, &today, &report, attempt);
        crate::inbox::emit(game, message);
    }

    Ok(report)
}

/// Distinguish a term limit that cannot extend the contract from other limits.
fn delegated_limit_note(
    player: &Player,
    current_date: Day,
    max_years: u32,
    expected_wage: u32,
    expected_years: u32,
) -> (&'static str, HashMap<String, String>) {
    if let Some(minimum) = minimum_renewal_years(current_date, player.contract_end())
        && max_years < minimum
    {
        return (
            RENEWAL_MINIMUM_YEARS_KEY,
            delegated_note_params(&[("years", minimum.to_string())]),
        );
    }
    (
        "be.msg.delegatedRenewals.notes.beyondLimits",
        delegated_note_params(&[
            ("wage", expected_wage.to_string()),
            ("years", expected_years.to_string()),
        ]),
    )
}

fn assistant_delegation_score(
    assistant: &domain::staff::Staff,
    player: &Player,
    current_date: Day,
) -> i32 {
    let assistant_quality = crate::staff_rating::assistant_quality(assistant);
    let trust_bonus = i32::from(player.morale_core.manager_trust) / 3;
    let morale_bonus = i32::from(player.morale) / 2;
    let urgency_bonus = match contract_warning_stage(player.contract_end(), current_date) {
        Some(ContractWarningStage::FinalWeeks) => 18,
        Some(ContractWarningStage::ThreeMonths) => 14,
        Some(ContractWarningStage::SixMonths) => 10,
        Some(ContractWarningStage::TwelveMonths) => 6,
        None => 2,
    };
    let worth = worth_on(player, current_date);
    let importance_penalty = if worth >= 2_000_000 {
        22
    } else if worth >= 750_000 {
        10
    } else {
        0
    };
    let issue_penalty = player
        .morale_core
        .unresolved_issue
        .as_ref()
        .map(|issue| i32::from(issue.severity) / 2)
        .unwrap_or(0);

    assistant_quality + trust_bonus + morale_bonus + urgency_bonus
        - importance_penalty
        - issue_penalty
}

fn delegated_note_params(entries: &[(&str, String)]) -> HashMap<String, String> {
    entries
        .iter()
        .map(|(key, value)| ((*key).to_string(), value.clone()))
        .collect()
}

fn delegated_renewal_report_message(
    team_id: &str,
    team_name: &str,
    date: &str,
    report: &DelegatedRenewalReport,
    attempt: usize,
) -> InboxMessage {
    InboxMessage::new(
        format!("delegated_renewals_{}_{}_{}", team_id, date, attempt),
        String::new(),
        String::new(),
        String::new(),
        date.to_string(),
    )
    .with_category(MessageCategory::Contract)
    .with_priority(MessagePriority::High)
    .with_sender_role("")
    .with_i18n(
        "be.msg.delegatedRenewals.subject",
        "be.msg.delegatedRenewals.body",
        delegated_note_params(&[
            ("team", team_name.to_string()),
            ("successes", report.success_count.to_string()),
            ("stalled", report.stalled_count.to_string()),
            ("failures", report.failure_count.to_string()),
        ]),
    )
    .with_sender_i18n("be.sender.assistantManager", "be.role.assistantManager")
    .with_context(MessageContext {
        team_id: Some(team_id.to_string()),
        delegated_renewal_report: Some(DelegatedRenewalReportData {
            success_count: report.success_count,
            failure_count: report.failure_count,
            stalled_count: report.stalled_count,
            cases: report
                .cases
                .iter()
                .map(|case| DelegatedRenewalCaseMessageData {
                    player_id: case.player_id.clone(),
                    player_name: case.player_name.clone(),
                    status: match case.status {
                        DelegatedRenewalResultStatus::Successful => "successful".to_string(),
                        DelegatedRenewalResultStatus::Failed => "failed".to_string(),
                        DelegatedRenewalResultStatus::Stalled => "stalled".to_string(),
                    },
                    agreed_wage: case.agreed_wage,
                    agreed_years: case.agreed_years,
                    note_key: case.note_key.clone(),
                    note_params: case.note_params.clone(),
                })
                .collect(),
        }),
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::player::{PlayerAttributes, Position};
    use domain::staff::{Staff, StaffAttributes};

    fn users_assistant() -> Staff {
        let mut assistant = Staff::new(
            "assistant".into(),
            "A".into(),
            "Assistant".into(),
            "1985-01-01".into(),
            StaffRole::AssistantManager,
            StaffAttributes {
                coaching: 90,
                judging_ability: 90,
                judging_potential: 90,
                physiotherapy: 30,
            },
        );
        assistant.team_id = Some("user".into());
        assistant
    }

    /// Given room for one rise and equal asks from a spare forward and a third keeper,
    /// when the assistant handles both lists, then the keeper gets the rise in either order.
    #[test]
    fn the_assistant_gives_the_only_rise_to_the_keeper_in_either_order() {
        use crate::squad_planning::test_fixtures::{found, player, world};

        let mut game = world();
        game.staff.push(users_assistant());
        game.players.retain(|p| p.id != "user_Goalkeeper2");
        game.players
            .iter_mut()
            .find(|p| p.id == "user_Defender0")
            .unwrap()
            .stage_wage(84_000);
        game.players
            .push(player("forward", "user", Position::Forward, 50, 27, 6));
        game.players
            .push(player("keeper", "user", Position::Goalkeeper, 50, 27, 6));
        game.teams[0].wage_budget = 100_000;
        assert_eq!(crate::finances::calc_wages(&game, "user"), 103_000);
        let mut reversed = game.clone();
        reversed.players.reverse();

        let wages = |game: &mut Game| {
            let report = delegate_renewals(
                game,
                DelegatedRenewalOptions {
                    player_ids: None,
                    max_wage_increase_pct: 700,
                    max_contract_years: 3,
                },
            )
            .unwrap();
            assert_eq!(
                (
                    report.success_count,
                    report.stalled_count,
                    report.failure_count
                ),
                (1, 1, 0)
            );
            assert_eq!(report.cases[0].player_id, "keeper");
            assert_eq!(report.cases[0].agreed_wage, Some(8_000));
            assert_eq!(report.cases[1].player_id, "forward");
            assert_eq!(
                report.cases[1].note_key.as_deref(),
                Some("be.msg.delegatedRenewals.notes.boardWagePolicy")
            );
            (found(game, "keeper").wage(), found(game, "forward").wage())
        };
        assert_eq!(wages(&mut game), (8_000, 1_000));
        assert_eq!(wages(&mut reversed), (8_000, 1_000));
    }

    /// Given a club a keeper short of the minimum once the season ends, its best expiring keeper not
    /// open to talks, another keeper and a better forward who both want a rise, and room for one,
    /// when the assistant handles all three, then the other keeper gets the rise and the forward none.
    #[test]
    fn a_keeper_who_will_not_talk_takes_nobodys_turn() {
        use crate::squad_planning::test_fixtures::{found, player, today, world};

        let mut game = world();
        game.staff.push(users_assistant());
        game.players.retain(|p| {
            !matches!(
                p.id.as_str(),
                "user_Goalkeeper1" | "user_Goalkeeper2" | "user_Forward2" | "user_Forward3"
            )
        });
        for n in 0..5 {
            let id = format!("cover{n}");
            game.players
                .push(player(&id, "user", Position::Midfielder, 60, 26, 1_000));
        }
        for (id, position, ovr) in [
            ("silent_keeper", Position::Goalkeeper, 70),
            ("keeper", Position::Goalkeeper, 50),
            ("forward", Position::Forward, 51),
        ] {
            game.players.push(player(id, "user", position, ovr, 27, 6));
        }
        let silent = game.players.iter_mut().find(|p| p.id == "silent_keeper");
        silent.unwrap().morale_core.renewal_state = Some(ContractRenewalState {
            status: RenewalSessionStatus::Blocked,
            ..Default::default()
        });
        let ask = |id: &str| renewal_ask(found(&game, id), &game.teams[0], today());
        let (keepers_ask, forwards_ask) = (ask("keeper"), ask("forward"));
        assert!(forwards_ask >= keepers_ask);
        // The wage limit is 110% of the budget: today's bill and the forward's rise, no more.
        let one_rise = i64::from(forwards_ask) - 1_000;
        game.teams[0].wage_budget =
            (crate::finances::calc_wages(&game, "user") + one_rise) * 100 / 110 + 1;

        let report = delegate_renewals(
            &mut game,
            DelegatedRenewalOptions {
                player_ids: None,
                max_wage_increase_pct: 5_000,
                max_contract_years: 3,
            },
        )
        .unwrap();

        assert_eq!(report.success_count, 1);
        assert_eq!(found(&game, "keeper").wage(), keepers_ask);
        let forward = report.cases.iter().find(|case| case.player_id == "forward");
        assert_eq!(
            forward.unwrap().note_key.as_deref(),
            Some("be.msg.delegatedRenewals.notes.boardWagePolicy")
        );
    }

    /// Given a club one keeper and one defender short of the minimum once the season ends, with two
    /// expiring keepers better than its expiring defender, and room for both keepers' rises,
    /// when the assistant handles all three, then the best keeper and the defender get new contracts
    /// and the second keeper, no longer needed, is refused.
    #[test]
    fn a_keepers_renewal_puts_the_defender_ahead_of_the_second_keeper() {
        use crate::squad_planning::test_fixtures::{contract_end, found, player, today, world};

        let mut game = world();
        game.staff.push(users_assistant());
        game.players.retain(|p| {
            !matches!(
                p.id.as_str(),
                "user_Goalkeeper1"
                    | "user_Goalkeeper2"
                    | "user_Defender3"
                    | "user_Defender4"
                    | "user_Defender5"
            )
        });
        for n in 0..5 {
            let id = format!("cover{n}");
            game.players
                .push(player(&id, "user", Position::Midfielder, 60, 26, 1_000));
        }
        for (id, position, ovr) in [
            ("best_keeper", Position::Goalkeeper, 70),
            ("second_keeper", Position::Goalkeeper, 65),
            ("defender", Position::Defender, 50),
        ] {
            game.players.push(player(id, "user", position, ovr, 27, 6));
        }
        let ask = |id: &str| renewal_ask(found(&game, id), &game.teams[0], today());
        // The wage limit is 110% of the budget: today's bill and the two keepers' rises, no more. Taken
        // in the order they started in, both keepers fit, and the defender is kept over the limit.
        let both_keepers_rises =
            i64::from(ask("best_keeper")) + i64::from(ask("second_keeper")) - 2_000;
        game.teams[0].wage_budget =
            (crate::finances::calc_wages(&game, "user") + both_keepers_rises) * 100 / 110 + 1;
        let second_keepers_end = contract_end(&game, "second_keeper");

        let report = delegate_renewals(
            &mut game,
            DelegatedRenewalOptions {
                player_ids: None,
                max_wage_increase_pct: 5_000,
                max_contract_years: 3,
            },
        )
        .unwrap();

        let renewed: Vec<&str> = report
            .cases
            .iter()
            .filter(|case| case.agreed_wage.is_some())
            .map(|case| case.player_id.as_str())
            .collect();
        assert_eq!(renewed, ["best_keeper", "defender"]);
        assert_eq!(contract_end(&game, "second_keeper"), second_keepers_end);
        let refused = report
            .cases
            .iter()
            .find(|case| case.player_id == "second_keeper");
        assert_eq!(
            refused.unwrap().note_key.as_deref(),
            Some("be.msg.delegatedRenewals.notes.boardWagePolicy")
        );
    }

    /// Given an assistant rated 82 coaching, 76 and 74 judging (quality 77), and a player with
    ///       trust 60 (20), morale 70 (35), 75 days left (14) and a worth of 960,000 (less 10)
    /// When the assistant weighs taking the renewal on
    /// Then the score is 136: each part counted once, in its own weight
    #[test]
    fn the_delegation_score_adds_assistant_quality_trust_morale_and_urgency_less_penalties() {
        let assistant = Staff::new(
            "assistant".to_string(),
            "A".to_string(),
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
        let mut player = Player::new(
            "p".to_string(),
            "P".to_string(),
            "P".to_string(),
            "2000-01-01".to_string(),
            "England".to_string(),
            Position::Forward,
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
            },
        );
        player.morale_core.manager_trust = 60;
        player.morale = 70;
        player.ovr = 40;
        player.stage_contract_end(Some("2026-10-15".to_string()));

        let score =
            assistant_delegation_score(&assistant, &player, Day::from_ymd(2026, 8, 1).unwrap());

        assert_eq!(score, 136);
    }
}
