//! Old saved inbox messages and news that the backend wrote before it carried keys (#1388):
//! plain English that has to be re-worded from the text alone, or a weekly digest whose week
//! only survived in an old label or headline.
//!
//! The historical patterns, capture names and target keys live in the one shared declarative
//! table `src/utils/backendI18n.legacyRules.json`, which `src/utils/backendI18n.legacy.ts` reads
//! too. Neither language keeps a second grammar for the old forms; the wording itself stays in
//! the locale files.

use std::collections::HashMap;
use std::sync::OnceLock;

use domain::message::{ActionType, InboxMessage, MessageAction};
use domain::news::NewsArticle;
use serde::Deserialize;

use super::{resolve, resolve_params, Params, ResolvedMessage};

const RULES_JSON: &str = include_str!("../../../../src/utils/backendI18n.legacyRules.json");

#[derive(Deserialize)]
struct Rules {
    delegated_renewals: DelegatedRenewalsRules,
    takeover_contract_review: TakeoverReviewRules,
    weekly_digest: WeeklyDigestRules,
}

#[derive(Deserialize)]
struct DelegatedRenewalsRules {
    id_prefix: String,
    subject_key: String,
    body_key: String,
    sender_key: String,
    sender_role_key: String,
    summary: Rule,
    successful: Rule,
    stalled: Rule,
    failed: Rule,
    notes: Vec<Rule>,
}

#[derive(Deserialize)]
struct TakeoverReviewRules {
    id_prefix: String,
    subject: String,
    subject_key: String,
    sender_key: String,
    sender_role_key: String,
    review_action_ids: Vec<String>,
    review_action_route: String,
    review_action_key: String,
    ack_action_ids: Vec<String>,
    ack_action_key: String,
    variants: Vec<Rule>,
}

#[derive(Deserialize)]
struct WeeklyDigestRules {
    headline_key: String,
    week_label_param: String,
    week_start_param: String,
    week_label: Rule,
    headline: Rule,
}

#[derive(Deserialize)]
struct Rule {
    #[serde(default)]
    key: String,
    captures: Vec<String>,
    #[serde(default)]
    fixed: Params,
    pattern: Vec<Segment>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Segment {
    Text { text: String },
    Capture { capture: String, kind: CaptureKind },
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "lowercase")]
enum CaptureKind {
    Text,
    Digits,
    Date,
}

impl CaptureKind {
    /// The prefix byte lengths this capture can take on `text`, in ascending order. Greedy
    /// matching tries them from the end, as the historical regular expressions' `.+` and `\d+`
    /// did.
    fn lengths(self, text: &str) -> Vec<usize> {
        match self {
            Self::Text => {
                let mut lengths = Vec::new();
                for (index, ch) in text.char_indices() {
                    if ch == '\n' || ch == '\r' {
                        break;
                    }
                    lengths.push(index + ch.len_utf8());
                }
                lengths
            }
            Self::Digits => {
                let count = text
                    .bytes()
                    .take_while(|byte| byte.is_ascii_digit())
                    .count();
                (1..=count).collect()
            }
            Self::Date => {
                let bytes = text.as_bytes();
                let valid = bytes.len() >= 10
                    && bytes[..10]
                        .iter()
                        .enumerate()
                        .all(|(index, byte)| match index {
                            4 | 7 => *byte == b'-',
                            _ => byte.is_ascii_digit(),
                        });
                if valid {
                    vec![10]
                } else {
                    Vec::new()
                }
            }
        }
    }
}

static RULES: OnceLock<Option<Rules>> = OnceLock::new();

fn rules() -> Option<&'static Rules> {
    RULES
        .get_or_init(|| serde_json::from_str(RULES_JSON).ok())
        .as_ref()
}

/// Match `pattern` against the whole of `text`, trying each capture from its longest possible
/// prefix first. Returns each capture name's text.
fn match_pattern(pattern: &[Segment], text: &str) -> Option<HashMap<String, String>> {
    let mut groups = HashMap::new();
    match_segments(pattern, text, &mut groups).then_some(groups)
}

fn match_segments(segments: &[Segment], text: &str, groups: &mut HashMap<String, String>) -> bool {
    let Some((segment, rest)) = segments.split_first() else {
        return text.is_empty();
    };
    match segment {
        Segment::Text { text: literal } => text
            .strip_prefix(literal)
            .is_some_and(|remaining| match_segments(rest, remaining, groups)),
        Segment::Capture { capture, kind } => {
            for length in kind.lengths(text).into_iter().rev() {
                let (prefix, remaining) = text.split_at(length);
                groups.insert(capture.clone(), prefix.to_string());
                if match_segments(rest, remaining, groups) {
                    return true;
                }
            }
            groups.remove(capture);
            false
        }
    }
}

/// The params `rule`'s pattern captures from `text`, with its fixed params, or `None` if the
/// text is not that historical form.
fn match_rule(rule: &Rule, text: &str) -> Option<Params> {
    let groups = match_pattern(&rule.pattern, text)?;
    let mut params = rule.fixed.clone();
    for name in &rule.captures {
        if let Some(value) = groups.get(name) {
            params.insert(name.clone(), value.clone());
        }
    }
    Some(params)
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

fn assistant_name_fallback(
    message: &InboxMessage,
    sender_key: &str,
    sender_role_key: &str,
) -> (String, String) {
    (
        resolve_text(sender_key, &message.sender, &Params::new()),
        resolve_text(sender_role_key, &message.sender_role, &Params::new()),
    )
}

// ── Delegated renewals ──────────────────────────────────────────────────────

/// `inferLegacyDelegatedRenewalsParams`: an old message that stored only text still gives the
/// summary line's team and counts before its subject and body are resolved.
pub(super) fn infer_delegated_renewals_params(message: &InboxMessage) -> Option<Params> {
    let rules = &rules()?.delegated_renewals;
    if !message.id.starts_with(rules.id_prefix.as_str()) {
        return None;
    }
    let summary = message
        .body
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())?;
    match_rule(&rules.summary, summary)
}

fn resolve_renewal_note(detail: &str, notes: &[Rule]) -> String {
    for rule in notes {
        if let Some(params) = match_rule(rule, detail) {
            return resolve_text(&rule.key, detail, &params);
        }
    }
    detail.to_string()
}

fn resolve_renewal_line(line: &str, rules: &DelegatedRenewalsRules) -> String {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return line.to_string();
    }
    if let Some(params) = match_rule(&rules.summary, trimmed) {
        return resolve_text(&rules.summary.key, trimmed, &params);
    }
    if let Some(params) = match_rule(&rules.successful, trimmed) {
        return resolve_text(&rules.successful.key, trimmed, &params);
    }
    for rule in [&rules.stalled, &rules.failed] {
        if let Some(mut params) = match_rule(rule, trimmed) {
            let Some(detail) = params.get("detail").cloned() else {
                continue;
            };
            params.insert(
                "detail".to_string(),
                resolve_renewal_note(&detail, &rules.notes),
            );
            return resolve_text(&rule.key, trimmed, &params);
        }
    }
    line.to_string()
}

fn resolve_renewal_body(body: &str, rules: &DelegatedRenewalsRules) -> String {
    body.split('\n')
        .map(|line| resolve_renewal_line(line, rules))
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
    let Some(rules) = rules().map(|rules| &rules.delegated_renewals) else {
        return;
    };
    if !message.id.starts_with(rules.id_prefix.as_str()) || has_any_key(message) {
        return;
    }
    let has_report = message
        .context
        .delegated_renewal_report
        .as_ref()
        .is_some_and(|report| !report.cases.is_empty());
    resolved.subject = resolve_text(&rules.subject_key, &message.subject, params);
    resolved.body = if has_report {
        resolve_text(&rules.body_key, &message.body, params)
    } else {
        resolve_renewal_body(&message.body, rules)
    };
    let (sender, sender_role) =
        assistant_name_fallback(message, &rules.sender_key, &rules.sender_role_key);
    resolved.sender = sender;
    resolved.sender_role = sender_role;
}

// ── Takeover contract review ────────────────────────────────────────────────

fn is_takeover_review_action(action: &MessageAction, rules: &TakeoverReviewRules) -> bool {
    if rules.review_action_ids.contains(&action.id) {
        return true;
    }
    matches!(
        &action.action_type,
        ActionType::NavigateTo { route } if route.as_str() == rules.review_action_route
    )
}

fn is_takeover_ack_action(action: &MessageAction, rules: &TakeoverReviewRules) -> bool {
    rules.ack_action_ids.contains(&action.id)
        || matches!(&action.action_type, ActionType::Acknowledge)
}

/// `resolveLegacyTakeoverContractReviewMessage`: an old plain-text takeover review takes the
/// wording of its body variant and the labels of its review and acknowledge actions.
pub(super) fn resolve_takeover_contract_review(
    message: &InboxMessage,
    resolved: &mut ResolvedMessage,
) {
    let Some(rules) = rules().map(|rules| &rules.takeover_contract_review) else {
        return;
    };
    if has_any_key(message) {
        return;
    }
    if !message.id.starts_with(rules.id_prefix.as_str())
        && message.subject.as_str() != rules.subject.as_str()
    {
        return;
    }
    let normalized = message.body.replace("\r\n", "\n");
    let body = normalized.strip_suffix('\n').unwrap_or(&normalized);
    let Some((variant, params)) = rules
        .variants
        .iter()
        .find_map(|rule| match_rule(rule, body).map(|params| (rule, params)))
    else {
        return;
    };
    resolved.subject = resolve_text(&rules.subject_key, &message.subject, &params);
    resolved.body = resolve_text(&variant.key, &message.body, &params);
    let (sender, sender_role) =
        assistant_name_fallback(message, &rules.sender_key, &rules.sender_role_key);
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
        if is_takeover_review_action(original, rules) {
            action.label = resolve_text(&rules.review_action_key, &action.label, &params);
        } else if is_takeover_ack_action(original, rules) {
            action.label = resolve_text(&rules.ack_action_key, &action.label, &params);
        }
    }
}

// ── Weekly digest legacy params ─────────────────────────────────────────────

fn has_week_start(params: &Params, param: &str) -> bool {
    params
        .get(param)
        .is_some_and(|week_start| !week_start.is_empty())
}

/// `normalizeNewsParams`: a weekly digest saved before `weekStart` existed kept its week in an
/// English `weekLabel` param, or only in its stored headline; move it to `weekStart` and drop
/// the old label.
pub(super) fn normalize_weekly_digest(article: &NewsArticle, params: &mut Params) {
    let Some(rules) = rules().map(|rules| &rules.weekly_digest) else {
        return;
    };
    if article.headline_key.as_deref() != Some(rules.headline_key.as_str()) {
        return;
    }
    if !has_week_start(params, &rules.week_start_param) {
        let label = params
            .get(&rules.week_label_param)
            .filter(|label| !label.is_empty())
            .cloned();
        if let Some(label) = label {
            if let Some(captured) = match_rule(&rules.week_label, &label) {
                if let Some(week_start) = captured.get(&rules.week_start_param) {
                    params.insert(rules.week_start_param.clone(), week_start.clone());
                }
            }
        }
    }
    if !has_week_start(params, &rules.week_start_param) {
        if let Some(captured) = match_rule(&rules.headline, &article.headline) {
            if let Some(week_start) = captured.get(&rules.week_start_param) {
                params.insert(rules.week_start_param.clone(), week_start.clone());
            }
        }
    }
    params.remove(&rules.week_label_param);
}
