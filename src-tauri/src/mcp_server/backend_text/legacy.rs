//! Old saved inbox messages and news that the backend wrote before it carried keys (#1388):
//! plain English that has to be re-worded from the text alone, or a weekly digest whose week
//! only survived in an old label or headline. `src/utils/backendI18n.legacy.ts` is the reference,
//! and `src/utils/backendTextGolden.json` holds the two resolvers to the same text.

use domain::message::{ActionType, InboxMessage, MessageAction};
use domain::news::NewsArticle;

use super::{resolve, resolve_params, Params, ResolvedMessage};

const DELEGATED_RENEWALS_PREFIX: &str = "delegated_renewals_";
const TAKEOVER_REVIEW_PREFIX: &str = "contract_review_takeover_";
const TAKEOVER_REVIEW_SUBJECT: &str = "Assistant Manager - Contract Review";
const WEEKLY_DIGEST_HEADLINE_KEY: &str = "be.news.weeklyDigest.headline";
const WEEKLY_DIGEST_WEEK_LABEL_PREFIX: &str = "Week of ";
const WEEKLY_DIGEST_HEADLINE_PREFIX: &str = "Weekly Digest — Week of ";

fn is_digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

fn take_digits_before<'a>(text: &'a str, marker: &str) -> Option<(&'a str, &'a str)> {
    let index = text.find(marker)?;
    let digits = &text[..index];
    is_digits(digits).then_some((digits, &text[index + marker.len()..]))
}

fn marker_indices(text: &str, marker: &str) -> Vec<usize> {
    text.match_indices(marker).map(|(index, _)| index).collect()
}

fn params_of(pairs: &[(&str, &str)]) -> Params {
    pairs
        .iter()
        .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
        .collect()
}

/// The text `key` with `params` filled in, as `resolveBackendText` reads a legacy line: every
/// value passes the same param normalizing (money, keys, dates) the screen applies.
fn resolve_text(key: &str, fallback: &str, params: &Params) -> String {
    let resolved = resolve_params(params);
    resolve(Some(key), fallback, &resolved)
}

fn has_any_key(message: &InboxMessage) -> bool {
    [
        &message.subject_key,
        &message.body_key,
        &message.sender_key,
        &message.sender_role_key,
    ]
    .into_iter()
    .any(|key| key.as_deref().is_some_and(|key| !key.is_empty()))
}

fn assistant_name_fallback(message: &InboxMessage) -> (String, String) {
    (
        resolve_text(
            "be.sender.assistantManager",
            &message.sender,
            &Params::new(),
        ),
        resolve_text(
            "be.role.assistantManager",
            &message.sender_role,
            &Params::new(),
        ),
    )
}

// ── Delegated renewals ──────────────────────────────────────────────────────

/// `inferLegacyDelegatedRenewalsParams`: an old message that stored only text still gives the
/// summary line's team and counts before its subject and body are resolved.
pub(super) fn infer_delegated_renewals_params(message: &InboxMessage) -> Option<Params> {
    if !message.id.starts_with(DELEGATED_RENEWALS_PREFIX) {
        return None;
    }
    message
        .body
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .and_then(parse_renewal_summary)
}

fn parse_renewal_summary(trimmed: &str) -> Option<Params> {
    const PREFIX: &str = "Boss, I went through our renewal list at ";
    const SUFFIX: &str = " failed.";
    let rest = trimmed.strip_prefix(PREFIX)?.strip_suffix(SUFFIX)?;
    const TEAM_MARKER: &str = ". ";
    for index in marker_indices(rest, TEAM_MARKER).into_iter().rev() {
        let team = &rest[..index];
        if team.is_empty() {
            continue;
        }
        let Some((successes, tail)) =
            take_digits_before(&rest[index + TEAM_MARKER.len()..], " completed, ")
        else {
            continue;
        };
        let Some((stalled, failures)) = take_digits_before(tail, " still pending, ") else {
            continue;
        };
        if is_digits(failures) {
            return Some(params_of(&[
                ("team", team),
                ("successes", successes),
                ("stalled", stalled),
                ("failures", failures),
            ]));
        }
    }
    None
}

fn parse_renewal_success(trimmed: &str) -> Option<(&str, &str, &str)> {
    const PREFIX: &str = "Completed: ";
    const SUFFIX: &str = "/wk.";
    let rest = trimmed.strip_prefix(PREFIX)?.strip_suffix(SUFFIX)?;
    const AGREED_MARKER: &str = " agreed to ";
    for index in marker_indices(rest, AGREED_MARKER).into_iter().rev() {
        let player = &rest[..index];
        if player.is_empty() {
            continue;
        }
        let tail = &rest[index + AGREED_MARKER.len()..];
        let Some((years, wage)) = take_digits_before(tail, " year(s) on €") else {
            continue;
        };
        if is_digits(wage) {
            return Some((player, years, wage));
        }
    }
    None
}

fn parse_renewal_status(trimmed: &str) -> Option<(&'static str, &str, &str)> {
    let (status, rest) = if let Some(rest) = trimmed.strip_prefix("Still difficult: ") {
        ("stalled", rest)
    } else if let Some(rest) = trimmed.strip_prefix("Failed: ") {
        ("failed", rest)
    } else {
        return None;
    };
    const DETAIL_MARKER: &str = " — ";
    for index in marker_indices(rest, DETAIL_MARKER).into_iter().rev() {
        let player = &rest[..index];
        let detail = &rest[index + DETAIL_MARKER.len()..];
        if !player.is_empty() && !detail.is_empty() {
            return Some((status, player, detail));
        }
    }
    None
}

fn split_digits_around<'a>(
    text: &'a str,
    prefix: &str,
    middle: &str,
    suffix: &str,
) -> Option<(&'a str, &'a str)> {
    let rest = text.strip_prefix(prefix)?.strip_suffix(suffix)?;
    let index = rest.find(middle)?;
    let first = &rest[..index];
    let second = &rest[index + middle.len()..];
    (is_digits(first) && is_digits(second)).then_some((first, second))
}

fn resolve_renewal_note(detail: &str) -> String {
    if let Some((wage, years)) = split_digits_around(
        detail,
        "Their camp want around €",
        "/wk for ",
        " years, which is beyond the delegation limits.",
    ) {
        return resolve_text(
            "be.msg.delegatedRenewals.notes.beyondLimits",
            detail,
            &params_of(&[("wage", wage), ("years", years)]),
        );
    }
    if let Some((wage, years)) = split_digits_around(
        detail,
        "They would listen, but they still want about €",
        "/wk for ",
        " years and prefer to hear from you directly.",
    ) {
        return resolve_text(
            "be.msg.delegatedRenewals.notes.prefersManager",
            detail,
            &params_of(&[("wage", wage), ("years", years)]),
        );
    }
    if detail == "You told me not to reopen contract talks yet." {
        return resolve_text(
            "be.msg.delegatedRenewals.notes.managerBlocked",
            detail,
            &Params::new(),
        );
    }
    if detail
        == "They are not willing to commit through me under the current relationship and contract situation."
    {
        return resolve_text(
            "be.msg.delegatedRenewals.notes.relationshipBlocked",
            detail,
            &Params::new(),
        );
    }
    detail.to_string()
}

fn resolve_renewal_line(line: &str) -> String {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return line.to_string();
    }
    if let Some(params) = parse_renewal_summary(trimmed) {
        return resolve_text("be.msg.delegatedRenewals.body", trimmed, &params);
    }
    if let Some((player, years, wage)) = parse_renewal_success(trimmed) {
        return resolve_text(
            "be.msg.delegatedRenewals.case.successful",
            trimmed,
            &params_of(&[("player", player), ("years", years), ("wage", wage)]),
        );
    }
    if let Some((status, player, detail)) = parse_renewal_status(trimmed) {
        let detail = resolve_renewal_note(detail);
        let key = if status == "stalled" {
            "be.msg.delegatedRenewals.case.stalled"
        } else {
            "be.msg.delegatedRenewals.case.failed"
        };
        return resolve_text(
            key,
            trimmed,
            &params_of(&[("player", player), ("detail", detail.as_str())]),
        );
    }
    line.to_string()
}

fn resolve_renewal_body(body: &str) -> String {
    body.split('\n')
        .map(resolve_renewal_line)
        .collect::<Vec<_>>()
        .join("\n")
}

/// `resolveLegacyDelegatedRenewalsMessage`: an old plain-text report is re-worded into the
/// delegated-renewals keys, or its stored report context is shown as the summary sentence.
pub(super) fn resolve_delegated_renewals(
    message: &InboxMessage,
    resolved: &mut ResolvedMessage,
    params: &Params,
) {
    if !message.id.starts_with(DELEGATED_RENEWALS_PREFIX) || has_any_key(message) {
        return;
    }
    let has_report = message
        .context
        .delegated_renewal_report
        .as_ref()
        .is_some_and(|report| !report.cases.is_empty());
    resolved.subject = resolve_text("be.msg.delegatedRenewals.subject", &message.subject, params);
    resolved.body = if has_report {
        resolve_text("be.msg.delegatedRenewals.body", &message.body, params)
    } else {
        resolve_renewal_body(&message.body)
    };
    let (sender, sender_role) = assistant_name_fallback(message);
    resolved.sender = sender;
    resolved.sender_role = sender_role;
}

// ── Takeover contract review ────────────────────────────────────────────────

const TAKE_OVER_ARRIVAL: &str =
    "Your assistant has reviewed the squad contracts after your arrival. ";
const TAKE_OVER_NONE_URGENT_SUFFIX: &str = " player(s) are due to come up for renewal this season, but none require an immediate decision today.\n\nStart mapping out who you want to keep so the situation stays under control.";
const TAKE_OVER_URGENT_TOTAL_SUFFIX: &str =
    " player(s) are due to come up for renewal this season, and ";
const TAKE_OVER_URGENT_URGENT_SUFFIX: &str = " already need attention inside the next six months.\n\nYou do not need to solve everything at once, but these cases should be near the top of your early workload.";
const TAKE_OVER_FINAL_URGENT_MARKER: &str = " need attention inside the next six months, and ";
const TAKE_OVER_FINAL_SUFFIX: &str = " are already in the final month.\n\nStabilize the urgent cases first, then work through the wider renewal list in stages.";

fn parse_takeover_none_urgent(body: &str) -> Option<Params> {
    let rest = body.strip_prefix(TAKE_OVER_ARRIVAL)?;
    let (total, tail) = take_digits_before(rest, TAKE_OVER_NONE_URGENT_SUFFIX)?;
    tail.is_empty().then(|| {
        params_of(&[
            ("totalExpiring", total),
            ("urgentContracts", "0"),
            ("finalMonthContracts", "0"),
        ])
    })
}

fn parse_takeover_urgent(body: &str) -> Option<Params> {
    let rest = body.strip_prefix(TAKE_OVER_ARRIVAL)?;
    let (total, tail) = take_digits_before(rest, TAKE_OVER_URGENT_TOTAL_SUFFIX)?;
    let (urgent, tail) = take_digits_before(tail, TAKE_OVER_URGENT_URGENT_SUFFIX)?;
    tail.is_empty().then(|| {
        params_of(&[
            ("totalExpiring", total),
            ("urgentContracts", urgent),
            ("finalMonthContracts", "0"),
        ])
    })
}

fn parse_takeover_final_month(body: &str) -> Option<Params> {
    let rest = body.strip_prefix(TAKE_OVER_ARRIVAL)?;
    let (total, tail) = take_digits_before(
        rest,
        " player(s) are due to come up for renewal this season, ",
    )?;
    let (urgent, tail) = take_digits_before(tail, TAKE_OVER_FINAL_URGENT_MARKER)?;
    let final_month = tail.strip_suffix(TAKE_OVER_FINAL_SUFFIX)?;
    is_digits(final_month).then(|| {
        params_of(&[
            ("totalExpiring", total),
            ("urgentContracts", urgent),
            ("finalMonthContracts", final_month),
        ])
    })
}

fn parse_takeover_review(body: &str) -> Option<(&'static str, Params)> {
    let normalized = body.replace("\r\n", "\n");
    let body = normalized.strip_suffix('\n').unwrap_or(&normalized);
    if let Some(params) = parse_takeover_none_urgent(body) {
        return Some(("be.msg.takeoverContractReview.bodyNoneUrgent", params));
    }
    if let Some(params) = parse_takeover_urgent(body) {
        return Some(("be.msg.takeoverContractReview.bodyUrgent", params));
    }
    parse_takeover_final_month(body)
        .map(|params| ("be.msg.takeoverContractReview.bodyFinalMonth", params))
}

fn is_takeover_review_action(action: &MessageAction) -> bool {
    if action.id == "view_squad" || action.id == "review_squad" {
        return true;
    }
    matches!(
        &action.action_type,
        ActionType::NavigateTo { route } if route.as_str() == "/dashboard?tab=Squad"
    )
}

fn is_takeover_ack_action(action: &MessageAction) -> bool {
    action.id == "ack" || matches!(&action.action_type, ActionType::Acknowledge)
}

/// `resolveLegacyTakeoverContractReviewMessage`: an old plain-text takeover review takes the
/// wording of its body variant and the labels of its review and acknowledge actions.
pub(super) fn resolve_takeover_contract_review(
    message: &InboxMessage,
    resolved: &mut ResolvedMessage,
) {
    if has_any_key(message) {
        return;
    }
    if !message.id.starts_with(TAKEOVER_REVIEW_PREFIX) && message.subject != TAKEOVER_REVIEW_SUBJECT
    {
        return;
    }
    let Some((body_key, variant)) = parse_takeover_review(&message.body) else {
        return;
    };
    resolved.subject = resolve_text(
        "be.msg.takeoverContractReview.subject",
        &message.subject,
        &variant,
    );
    resolved.body = resolve_text(body_key, &message.body, &variant);
    let (sender, sender_role) = assistant_name_fallback(message);
    resolved.sender = sender;
    resolved.sender_role = sender_role;
    for (original, action) in message.actions.iter().zip(resolved.actions.iter_mut()) {
        if original
            .label_key
            .as_deref()
            .is_some_and(|key| !key.is_empty())
        {
            continue;
        }
        if is_takeover_review_action(original) {
            action.label = resolve_text(
                "be.msg.takeoverContractReview.actionReview",
                &action.label,
                &variant,
            );
        } else if is_takeover_ack_action(original) {
            action.label = resolve_text("be.msg.event.ack", &action.label, &variant);
        }
    }
}

// ── Weekly digest legacy params ─────────────────────────────────────────────

fn is_iso_day(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.len() == 10
        && bytes.iter().enumerate().all(|(index, byte)| match index {
            4 | 7 => *byte == b'-',
            _ => byte.is_ascii_digit(),
        })
}

fn has_week_start(params: &Params) -> bool {
    params
        .get("weekStart")
        .is_some_and(|week_start| !week_start.is_empty())
}

/// `normalizeNewsParams`: a weekly digest saved before `weekStart` existed kept its week in an
/// English `weekLabel` param, or only in its stored headline; move it to `weekStart` and drop
/// the old label.
pub(super) fn normalize_weekly_digest(article: &NewsArticle, params: &mut Params) {
    if article.headline_key.as_deref() != Some(WEEKLY_DIGEST_HEADLINE_KEY) {
        return;
    }
    if !has_week_start(params) {
        if let Some(label) = params.get("weekLabel").filter(|label| !label.is_empty()) {
            if let Some(week_start) = label
                .strip_prefix(WEEKLY_DIGEST_WEEK_LABEL_PREFIX)
                .filter(|week_start| is_iso_day(week_start))
            {
                params.insert("weekStart".to_string(), week_start.to_string());
            }
        }
    }
    if !has_week_start(params) {
        if let Some(week_start) = article
            .headline
            .strip_prefix(WEEKLY_DIGEST_HEADLINE_PREFIX)
            .filter(|week_start| is_iso_day(week_start))
        {
            params.insert("weekStart".to_string(), week_start.to_string());
        }
    }
    params.remove("weekLabel");
}
