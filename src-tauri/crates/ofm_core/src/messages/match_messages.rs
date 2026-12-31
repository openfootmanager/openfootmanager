use super::{action, params};
use domain::message::*;
use rand::RngExt;
use std::cmp::Ordering;

pub fn pre_match_message(
    fixture_id: &str,
    opponent_name: &str,
    opponent_id: &str,
    is_home: bool,
    matchday: u32,
    match_date: &str,
    date: &str,
) -> InboxMessage {
    let mut rng = crate::seed::rng_from_key(&format!(
        "message/pre-match/{opponent_id}/{matchday}/{match_date}"
    ));
    let idx = rng.random_range(0..2);
    let venue_short = if is_home { "H" } else { "A" };
    let body_key = format!(
        "be.msg.preMatch.body{}{}",
        idx,
        if is_home { "Home" } else { "Away" }
    );

    InboxMessage::new(
        format!("prematch_{}", fixture_id),
        String::new(),
        String::new(),
        String::new(),
        date.to_string(),
    )
    .with_category(MessageCategory::MatchPreview)
    .with_priority(MessagePriority::Normal)
    .with_sender_role("")
    .with_action(action(
        "set_tactics",
        "",
        "be.msg.preMatch.actionTactics",
        ActionType::NavigateTo {
            route: "/dashboard?tab=Tactics".to_string(),
        },
    ))
    .with_action(action(
        "view_opponent",
        "",
        "be.msg.preMatch.actionScout",
        ActionType::NavigateTo {
            route: format!("/team/{}", opponent_id),
        },
    ))
    .with_context(MessageContext {
        fixture_id: Some(fixture_id.to_string()),
        team_id: Some(opponent_id.to_string()),
        ..Default::default()
    })
    .with_i18n(
        "be.msg.preMatch.subject",
        &body_key,
        params(&[
            ("venue", venue_short),
            ("opponent", opponent_name),
            ("matchDate", match_date),
            ("matchday", &matchday.to_string()),
        ]),
    )
    .with_sender_i18n("be.sender.assistantManager", "be.role.assistantManager")
}

#[allow(clippy::too_many_arguments)]
pub fn match_result_message(
    fixture_id: &str,
    home_name: &str,
    away_name: &str,
    home_goals: u8,
    away_goals: u8,
    home_team_id: &str,
    away_team_id: &str,
    user_team_id: &str,
    matchday: u32,
    date: &str,
) -> InboxMessage {
    let is_home = home_team_id == user_team_id;
    let user_goals = if is_home { home_goals } else { away_goals };
    let opp_goals = if is_home { away_goals } else { home_goals };

    let outcome = if user_goals > opp_goals {
        "Victory"
    } else if user_goals < opp_goals {
        "Defeat"
    } else {
        "Draw"
    };

    let mut rng = crate::seed::rng_from_key(&format!(
        "message/match-result/{home_team_id}/{away_team_id}/{matchday}/{date}"
    ));
    let body_key = format!(
        "be.msg.matchResult.body.{}{}",
        outcome.to_lowercase(),
        if outcome == "Draw" {
            String::new()
        } else {
            rng.random_range(0..2u8).to_string()
        }
    );

    InboxMessage::new(
        format!("result_{}", fixture_id),
        String::new(),
        String::new(),
        String::new(),
        date.to_string(),
    )
    .with_category(MessageCategory::MatchResult)
    .with_priority(if outcome == "Victory" {
        MessagePriority::Normal
    } else {
        MessagePriority::High
    })
    .with_sender_role("")
    .with_action(action(
        "view_standings",
        "",
        "be.msg.matchResult.actionStandings",
        ActionType::NavigateTo {
            route: "/dashboard?tab=Schedule".to_string(),
        },
    ))
    .with_context(MessageContext {
        fixture_id: Some(fixture_id.to_string()),
        match_result: Some(ContextMatchResult {
            home_team_id: home_team_id.to_string(),
            away_team_id: away_team_id.to_string(),
            home_team_name: home_name.to_string(),
            away_team_name: away_name.to_string(),
            home_goals,
            away_goals,
        }),
        ..Default::default()
    })
    .with_i18n(
        &format!("be.msg.matchResult.subject.{}", outcome.to_lowercase()),
        &body_key,
        {
            let mut p = params(&[
                ("home", home_name),
                ("away", away_name),
                ("homeGoals", &home_goals.to_string()),
                ("awayGoals", &away_goals.to_string()),
                ("matchday", &matchday.to_string()),
            ]);
            p.insert("outcome".to_string(), outcome.to_string());
            p
        },
    )
    .with_sender_i18n("be.sender.matchReporter", "be.role.pressOfficer")
}

/// The assistant manager's word that a match of `user_team_id` was not played, because one side, or
/// both, had nobody to field (#806). `awarded` is the match with the score it was given, which says
/// which side was short: the one that lost, or both when neither won.
pub fn match_forfeited_message(
    fixture_id: &str,
    awarded: ContextMatchResult,
    user_team_id: &str,
    date: &str,
) -> InboxMessage {
    let (our_goals, their_goals, opponent) = if awarded.home_team_id == user_team_id {
        (
            awarded.home_goals,
            awarded.away_goals,
            awarded.away_team_name.as_str(),
        )
    } else {
        (
            awarded.away_goals,
            awarded.home_goals,
            awarded.home_team_name.as_str(),
        )
    };
    let (subject_key, body_key) = match our_goals.cmp(&their_goals) {
        Ordering::Less => (
            "be.msg.matchForfeited.subject.us",
            "be.msg.matchForfeited.body.us",
        ),
        Ordering::Greater => (
            "be.msg.matchForfeited.subject.opponent",
            "be.msg.matchForfeited.body.opponent",
        ),
        Ordering::Equal => (
            "be.msg.matchForfeited.subject.neither",
            "be.msg.matchForfeited.body.neither",
        ),
    };
    let texts = params(&[
        ("home", awarded.home_team_name.as_str()),
        ("away", awarded.away_team_name.as_str()),
        ("homeGoals", &awarded.home_goals.to_string()),
        ("awayGoals", &awarded.away_goals.to_string()),
        ("opponent", opponent),
    ]);

    InboxMessage::new(
        format!("forfeit_{fixture_id}"),
        String::new(),
        String::new(),
        String::new(),
        date.to_string(),
    )
    .with_category(MessageCategory::MatchResult)
    .with_priority(MessagePriority::High)
    .with_sender_role("")
    .with_action(action(
        "view_standings",
        "",
        "be.msg.matchResult.actionStandings",
        ActionType::NavigateTo {
            route: "/dashboard?tab=Schedule".to_string(),
        },
    ))
    .with_context(MessageContext {
        fixture_id: Some(fixture_id.to_string()),
        match_result: Some(awarded),
        ..Default::default()
    })
    .with_i18n(subject_key, body_key, texts)
    .with_sender_i18n("be.sender.assistantManager", "be.role.assistantManager")
}
