//! What the screen does to a news article's structured params before it resolves the text, in
//! English: `normalize*Params` in `src/utils/backendI18n.ts`, which this follows line by line and
//! `src/utils/backendTextGolden.json` holds it to.
//!
//! An article carries JSON params (`resultsData`, `standingsData`, `scorersData`, `quotesData`,
//! `dealsData`, `unbeatenTeamsData`) that the screen lays out into the lines of its body, and a few
//! plain params of its own (`results`, `scorers`, ...) that the backend leaves empty or only as an
//! English fallback. Without this the body's slots stay unfilled (a match report with no goals, a
//! press conference with no quote, a roundup that never names its biggest winner).
//!
//! Each expansion reads only the article's original params, none reads another's output, and one
//! whose JSON cannot be read adds nothing (the screen then shows the params as they came).

use domain::news::NewsArticle;
use serde_json::{Map, Number, Value};

use super::{money_param, resolve, resolve_params, Params};

/// The key a season-awards winner at no club carries, and the English literal older articles
/// stored instead.
const FREE_AGENT_KEY: &str = "common.freeAgent";
const LEGACY_FREE_AGENT_NAME: &str = "Free Agent";
const SEASON_AWARDS: &str = "be.news.seasonAwards.";
const PRESEASON_NO_RESULTS: &str = "be.news.preseasonDigest.bodyNoResults";
const PRESEASON_WITH_RESULTS: &str = "be.news.preseasonDigest.bodyWithResults";
const ROUNDUP_BODY: &str = "be.news.roundup.body";
const STANDINGS_BODY: &str = "be.news.standings.body";
const TRANSFER_ROUNDUP_BODY: &str = "be.news.transferRoundup.body";
const PRESS_CONFERENCE: &str = "be.news.pressConference.";
/// Every match report body's key starts `be.news.matchReport.` and then `body` (`body`, `bodyDraw`,
/// ...). Kept as a prefix and a word so that no literal here is a key `en.json` lacks, which
/// `tests/backend_keys.rs` would read it as.
const MATCH_REPORT: &str = "be.news.matchReport.";
const MATCH_REPORT_BODY_WORD: &str = "body";
const MATCH_REPORT_COPIES: [&str; 3] = [
    "be.news.matchReport.reportFriendly.body",
    "be.news.matchReport.reportPreseason.body",
    "be.news.matchReport.reportCompetition.body",
];

/// The article's params with the lines its structured params stand for added.
pub(super) fn expanded_params(article: &NewsArticle) -> Params {
    let original = &article.i18n_params;
    let body_key = article.body_key.as_deref().unwrap_or_default();
    let headline_key = article.headline_key.as_deref().unwrap_or_default();
    let mut expanded = original.clone();
    super::legacy::normalize_weekly_digest(article, &mut expanded);
    for added in [
        season_awards_teams(body_key, original),
        preseason_digest(body_key, original),
        roundup(body_key, original),
        standings(body_key, original),
        match_report(body_key, original),
        press_conference(headline_key, body_key, original),
        transfer_roundup(body_key, original),
    ]
    .into_iter()
    .flatten()
    {
        expanded.extend(added);
    }
    expanded
}

/// A param that is there and not empty (the screen's `if (params.name)`).
fn present<'a>(params: &'a Params, name: &str) -> Option<&'a String> {
    params.get(name).filter(|text| !text.is_empty())
}

fn items(data: &str) -> Option<Vec<Value>> {
    serde_json::from_str(data).ok()
}

/// A list of records the screen reads a field of, one by one. A list with a `null` entry parses,
/// but on the screen that read throws and the article keeps the params as the backend wrote them,
/// so here it is no list at all. (An entry that is a number or a string has no such field and does
/// not throw there; those are left as they are.)
fn records(data: &str) -> Option<Vec<Value>> {
    items(data).filter(|list| list.iter().all(|entry| !entry.is_null()))
}

/// JavaScript's `String(value ?? "")` for what the backend writes: a string as it is, a number
/// without a trailing `.0`, nothing as nothing.
fn text_of(value: Option<&Value>) -> String {
    match value {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(text)) => text.clone(),
        Some(Value::Number(number)) => number_text(number),
        Some(other) => other.to_string(),
    }
}

fn number_text(number: &Number) -> String {
    match number.as_f64() {
        Some(value) if number.is_f64() && value.fract() == 0.0 && value.abs() < 1e15 => {
            format!("{}", value as i64)
        }
        _ => number.to_string(),
    }
}

/// The text of the first of `names` the item has (`a ?? b ?? ""`).
fn first_text(item: &Value, names: &[&str]) -> String {
    names
        .iter()
        .find_map(|name| item.get(name).filter(|value| !value.is_null()))
        .map(|value| text_of(Some(value)))
        .unwrap_or_default()
}

fn params_of<const N: usize>(pairs: [(&str, String); N]) -> Params {
    pairs
        .into_iter()
        .map(|(name, value)| (name.to_string(), value))
        .collect()
}

fn results_lines(data: &str, line_key: &str) -> Option<String> {
    let results = records(data)?;
    let lines: Vec<String> = results
        .iter()
        .map(|result| {
            let home = text_of(result.get("home"));
            let away = text_of(result.get("away"));
            let home_goals = first_text(result, &["home_goals", "homeGoals"]);
            let away_goals = first_text(result, &["away_goals", "awayGoals"]);
            let fallback = format!("  {home} {home_goals} - {away_goals} {away}");
            resolve(
                Some(line_key),
                &fallback,
                &params_of([
                    ("home", home),
                    ("homeGoals", home_goals),
                    ("away", away),
                    ("awayGoals", away_goals),
                ]),
            )
        })
        .collect();
    Some(lines.join("\n"))
}

fn preseason_digest(body_key: &str, params: &Params) -> Option<Params> {
    if body_key != PRESEASON_NO_RESULTS && body_key != PRESEASON_WITH_RESULTS {
        return None;
    }
    let mut added = Params::new();
    if let Some(data) = present(params, "resultsData") {
        added.insert(
            "results".to_string(),
            results_lines(data, "be.news.preseasonDigest.resultLine")?,
        );
    }
    if let Some(data) = present(params, "unbeatenTeamsData") {
        added.insert("unbeatenLine".to_string(), unbeaten_line(data)?);
    }
    Some(added)
}

/// The preseason digest's sentence about the clubs still unbeaten: none, one, two, or a list.
fn unbeaten_line(data: &str) -> Option<String> {
    // `Intl.ListFormat.format` throws on a team that is no string, and the screen then keeps the
    // params as the backend wrote them.
    let teams: Vec<String> = items(data)?
        .iter()
        .map(|team| team.as_str().map(str::to_string))
        .collect::<Option<_>>()?;
    Some(match teams.as_slice() {
        [] => String::new(),
        [team] => resolve(
            Some("be.news.preseasonDigest.unbeatenLine.one"),
            &format!("\n\n{team} remain unbeaten in preseason."),
            &params_of([("team", team.clone())]),
        ),
        [first, second] => resolve(
            Some("be.news.preseasonDigest.unbeatenLine.two"),
            &format!("\n\n{first} and {second} remain unbeaten in preseason."),
            &params_of([("first", first.clone()), ("second", second.clone())]),
        ),
        _ => {
            let list = english_list(&teams);
            resolve(
                Some("be.news.preseasonDigest.unbeatenLine.multiple"),
                &format!("\n\n{list} remain unbeaten in preseason."),
                &params_of([("teams", list.clone()), ("count", teams.len().to_string())]),
            )
        }
    })
}

/// `Intl.ListFormat("en", { style: "long", type: "conjunction" })`: "A, B, and C".
fn english_list(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [only] => only.clone(),
        [first, second] => format!("{first} and {second}"),
        [init @ .., last] => format!("{}, and {last}", init.join(", ")),
    }
}

fn roundup(body_key: &str, params: &Params) -> Option<Params> {
    if body_key != ROUNDUP_BODY {
        return None;
    }
    let mut added = Params::new();
    if let Some(data) = present(params, "resultsData") {
        added.insert(
            "results".to_string(),
            results_lines(data, "be.news.roundup.resultLine")?,
        );
    }
    // The screen tests the trimmed name and passes the name as it came.
    let line = match params.get("biggestWinner") {
        Some(name) if !name.trim().is_empty() => resolve(
            Some("be.news.roundup.biggestWinnerLine"),
            &format!(" {name} recorded the biggest win of the day."),
            &params_of([("biggestWinner", name.clone())]),
        ),
        _ => String::new(),
    };
    added.insert("biggestWinnerLine".to_string(), line);
    Some(added)
}

fn standings(body_key: &str, params: &Params) -> Option<Params> {
    if body_key != STANDINGS_BODY {
        return None;
    }
    let entries = records(present(params, "standingsData")?)?;
    let lines: Vec<String> = entries
        .iter()
        .map(|entry| {
            let rank = text_of(entry.get("rank"));
            let team = text_of(entry.get("team"));
            let points = text_of(entry.get("points"));
            let goal_difference = first_text(entry, &["goal_difference", "goalDifference"]);
            let fallback = format!("  {rank}. {team} — {points} pts (GD: {goal_difference})");
            resolve(
                Some("be.news.standings.entry"),
                &fallback,
                &params_of([
                    ("rank", rank),
                    ("team", team),
                    ("points", points),
                    ("goalDifference", goal_difference),
                ]),
            )
        })
        .collect();
    Some(params_of([("standings", lines.join("\n"))]))
}

fn match_report(body_key: &str, params: &Params) -> Option<Params> {
    let is_match_report = body_key
        .strip_prefix(MATCH_REPORT)
        .is_some_and(|rest| rest.starts_with(MATCH_REPORT_BODY_WORD))
        || MATCH_REPORT_COPIES.contains(&body_key);
    if !is_match_report {
        return None;
    }
    let scorers = records(present(params, "scorersData")?)?;
    if scorers.is_empty() {
        return Some(params_of([
            ("scorers", String::new()),
            ("scorersSection", String::new()),
        ]));
    }
    let goals: Vec<String> = scorers
        .iter()
        .map(|scorer| {
            let player = text_of(scorer.get("player"));
            let minute = text_of(scorer.get("minute"));
            let team = text_of(scorer.get("team"));
            let fallback = format!("{player} ({minute}', {team})");
            resolve(
                Some("be.news.matchReport.scorer"),
                &fallback,
                &params_of([("player", player), ("minute", minute), ("team", team)]),
            )
        })
        .collect();
    let text = goals.join(", ");
    let section = resolve(
        Some("be.news.matchReport.scorersSection"),
        &format!("\n\nGoals: {text}"),
        &params_of([("scorers", text.clone())]),
    );
    Some(params_of([("scorers", text), ("scorersSection", section)]))
}

fn press_conference(headline_key: &str, body_key: &str, params: &Params) -> Option<Params> {
    if !headline_key.starts_with(PRESS_CONFERENCE) && !body_key.starts_with(PRESS_CONFERENCE) {
        return None;
    }
    let quotes = records(present(params, "quotesData")?)?;
    let said: Vec<String> = quotes
        .iter()
        .map(|quote| {
            let key = quote.get("key").and_then(Value::as_str);
            let fallback = quote.get("fallback").and_then(Value::as_str).unwrap_or("");
            let quote_params = match quote.get("params") {
                Some(Value::Object(object)) if object.values().any(is_not_a_string_param) => {
                    return None;
                }
                // Spread into an object on the screen, a list is read value by value alike.
                Some(Value::Array(list)) if list.iter().any(is_not_a_string_param) => {
                    return None;
                }
                Some(Value::Object(object)) => string_params(object),
                _ => Params::new(),
            };
            Some(resolve(key, fallback, &resolve_params(&quote_params)))
        })
        .collect::<Option<Vec<String>>>()?
        .into_iter()
        .filter(|quote| !quote.is_empty())
        .collect();
    let first = said.first()?.clone();
    let bulleted: Vec<String> = said.iter().map(|quote| format!("• \"{quote}\"")).collect();
    Some(params_of([
        ("quote", first),
        ("quotes", bulleted.join("\n")),
    ]))
}

/// Whether this value of a quote's params is read by the screen in a way the resolver does not
/// follow. `resolveParamValues` asks every value whether it is a key (`value.includes(".")`): a
/// number, a boolean, a null or an object throws there. An array gets past that, but a param named
/// like a money figure, a country or a date is then read with `.trim()` (and the like), which it
/// lacks, and any other array is laid out as its own text. The screen keeps the params as the
/// backend wrote them when it throws, so the resolver does the same for every value that is not a
/// string, the one kind every param name reads alike.
fn is_not_a_string_param(value: &Value) -> bool {
    !value.is_string()
}

fn string_params(object: &Map<String, Value>) -> Params {
    object
        .iter()
        .map(|(name, value)| (name.clone(), text_of(Some(value))))
        .collect()
}

fn transfer_roundup(body_key: &str, params: &Params) -> Option<Params> {
    if body_key != TRANSFER_ROUNDUP_BODY {
        return None;
    }
    let deals = records(present(params, "dealsData")?)?;
    let lines: Vec<String> = deals
        .iter()
        .map(|deal| {
            let mut fields = deal.as_object().map(string_params).unwrap_or_default();
            // The screen writes the fee compact, as it writes every money param of a message. It
            // reads the fee with `.trim()`, which only a string has: a deal with no fee, or one
            // that is null or a number, throws there and the article keeps its own deals.
            let fee = money_param("fee", deal.get("fee")?.as_str()?);
            fields.insert("fee".to_string(), fee.clone());
            let fallback = format!(
                "  {}: {} -> {} ({})",
                text_of(deal.get("player")),
                text_of(deal.get("fromTeam")),
                text_of(deal.get("toTeam")),
                fee
            );
            Some(resolve(
                Some("be.news.transferRoundup.dealLine"),
                &fallback,
                &fields,
            ))
        })
        .collect::<Option<Vec<String>>>()?;
    Some(params_of([("deals", lines.join("\n"))]))
}

/// A season-awards article names its winners' clubs by param; a winner at no club (nothing, the
/// legacy literal, or the key itself) becomes the free-agent key, which the params pass then turns
/// into words (`normalizeSeasonAwardsParams`, `storedTeamLabel`).
fn season_awards_teams(body_key: &str, params: &Params) -> Option<Params> {
    if !body_key.starts_with(SEASON_AWARDS) {
        return None;
    }
    let teams: Params = ["goldenBootTeam", "potyTeam"]
        .into_iter()
        .filter_map(|name| {
            let stored = params.get(name)?.trim();
            let no_club =
                stored.is_empty() || stored == LEGACY_FREE_AGENT_NAME || stored == FREE_AGENT_KEY;
            let label = if no_club { FREE_AGENT_KEY } else { stored };
            Some((name.to_string(), label.to_string()))
        })
        .collect();
    Some(teams)
}

#[cfg(test)]
mod tests {
    use super::*;

    const AWARDS_BODY: &str = "be.news.seasonAwards.bodyBoth";

    fn params(pairs: &[(&str, &str)]) -> Params {
        pairs
            .iter()
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .collect()
    }

    /// Given a season-awards winner whose club is empty, the legacy literal, or the key itself
    /// When the awards' clubs are read
    /// Then each is the free-agent key (the English text of the first two is the same, so only the
    ///      params can tell them from a club)
    #[test]
    fn a_winner_at_no_club_is_the_free_agent_key() {
        let read = season_awards_teams(
            AWARDS_BODY,
            &params(&[("goldenBootTeam", ""), ("potyTeam", "Free Agent")]),
        )
        .expect("an awards article");
        let again = season_awards_teams(
            AWARDS_BODY,
            &params(&[("goldenBootTeam", " common.freeAgent "), ("potyTeam", "  ")]),
        )
        .expect("an awards article");

        assert_eq!(read["goldenBootTeam"], FREE_AGENT_KEY);
        assert_eq!(read["potyTeam"], FREE_AGENT_KEY);
        assert_eq!(again["goldenBootTeam"], FREE_AGENT_KEY);
        assert_eq!(again["potyTeam"], FREE_AGENT_KEY);
    }

    /// Given a winner at a club, with spaces around the name
    /// When the awards' clubs are read
    /// Then the club is its trimmed name
    #[test]
    fn a_winner_at_a_club_keeps_the_clubs_name() {
        let read = season_awards_teams(AWARDS_BODY, &params(&[("potyTeam", " North ")]))
            .expect("an awards article");

        assert_eq!(read["potyTeam"], "North");
    }

    /// Given an awards article that names no club for one award, and an article that is no awards
    /// When the awards' clubs are read
    /// Then the missing param is not invented, and the other article is left alone
    #[test]
    fn only_an_awards_article_and_only_the_clubs_it_names_are_read() {
        let read = season_awards_teams(AWARDS_BODY, &params(&[("goldenBootTeam", "North")]))
            .expect("an awards article");

        assert!(!read.contains_key("potyTeam"));
        assert!(
            season_awards_teams("be.news.roundup.body", &params(&[("potyTeam", "")])).is_none()
        );
    }
}
