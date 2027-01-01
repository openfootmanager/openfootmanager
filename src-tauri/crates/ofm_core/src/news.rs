mod match_report;
pub mod press_conference;
pub use match_report::{
    MatchReportFacts, ReportCompetition, ReportScorer, ReportSide, match_report_article,
};

use crate::season_awards::SeasonAwards;
use domain::league::League;
use domain::news::*;
use rand::{Rng, RngExt};
use serde::Serialize;
use std::collections::HashMap;

/// Helper to build a HashMap<String, String> from key-value pairs.
fn params(pairs: &[(&str, &str)]) -> HashMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

fn result_lines(results: &[(String, u8, String, u8)]) -> Vec<String> {
    results
        .iter()
        .map(|(home, hg, away, ag)| {
            let home_goals = hg.to_string();
            let away_goals = ag.to_string();
            let mut line = String::with_capacity(
                home.len() + away.len() + home_goals.len() + away_goals.len() + 7,
            );
            line.push(' ');
            line.push(' ');
            line.push_str(home);
            line.push(' ');
            line.push_str(&home_goals);
            line.push(' ');
            line.push('-');
            line.push(' ');
            line.push_str(&away_goals);
            line.push(' ');
            line.push_str(away);
            line
        })
        .collect()
}

#[derive(Serialize)]
struct RoundupResultParam<'a> {
    home: &'a str,
    #[serde(rename = "homeGoals")]
    home_goals: u8,
    away: &'a str,
    #[serde(rename = "awayGoals")]
    away_goals: u8,
}

fn roundup_results_data(results: &[(String, u8, String, u8)]) -> String {
    let entries: Vec<RoundupResultParam<'_>> = results
        .iter()
        .map(|(home, home_goals, away, away_goals)| RoundupResultParam {
            home,
            home_goals: *home_goals,
            away,
            away_goals: *away_goals,
        })
        .collect();

    serde_json::to_string(&entries).unwrap_or_else(|_| "[]".to_string())
}

fn biggest_winner_name(results: &[(String, u8, String, u8)]) -> String {
    results
        .iter()
        .filter(|(_, hg, _, ag)| hg != ag)
        .max_by_key(|(_, hg, _, ag)| (*hg as i8 - *ag as i8).unsigned_abs())
        .map(
            |(home, hg, away, ag)| {
                if hg > ag { home.clone() } else { away.clone() }
            },
        )
        .unwrap_or_default()
}

fn goal_difference_text(goal_difference: i16) -> String {
    if goal_difference >= 0 {
        let goal_difference_text = goal_difference.to_string();
        let mut text = String::with_capacity(goal_difference_text.len() + 1);
        text.push('+');
        text.push_str(&goal_difference_text);
        text
    } else {
        goal_difference.to_string()
    }
}

fn standings_lines(top_teams: &[(String, u32, i16)]) -> Vec<String> {
    top_teams
        .iter()
        .enumerate()
        .map(|(idx, (name, points, goal_difference))| {
            let rank = (idx + 1).to_string();
            let points_text = points.to_string();
            let goal_difference_text = goal_difference_text(*goal_difference);
            let mut line = String::with_capacity(
                rank.len() + name.len() + points_text.len() + goal_difference_text.len() + 15,
            );
            line.push(' ');
            line.push(' ');
            line.push_str(&rank);
            line.push('.');
            line.push(' ');
            line.push_str(name);
            line.push(' ');
            line.push('—');
            line.push(' ');
            line.push_str(&points_text);
            line.push(' ');
            line.push('p');
            line.push('t');
            line.push('s');
            line.push(' ');
            line.push('(');
            line.push('G');
            line.push('D');
            line.push(':');
            line.push(' ');
            line.push_str(&goal_difference_text);
            line.push(')');
            line
        })
        .collect()
}

#[derive(Serialize)]
struct StandingsLineParam<'a> {
    rank: usize,
    team: &'a str,
    points: u32,
    #[serde(rename = "goalDifference")]
    goal_difference: String,
}

fn standings_data(top_teams: &[(String, u32, i16)]) -> String {
    let entries: Vec<StandingsLineParam<'_>> = top_teams
        .iter()
        .enumerate()
        .map(
            |(idx, (name, points, goal_difference))| StandingsLineParam {
                rank: idx + 1,
                team: name,
                points: *points,
                goal_difference: goal_difference_text(*goal_difference),
            },
        )
        .collect();

    serde_json::to_string(&entries).unwrap_or_else(|_| "[]".to_string())
}

fn preseason_unbeaten_line(unbeaten_teams: &[String]) -> String {
    match unbeaten_teams {
        [] => String::new(),
        [team] => format!("\n\n{} remain unbeaten in preseason.", team),
        [first, second, ..] => {
            format!("\n\n{} and {} remain unbeaten in preseason.", first, second)
        }
    }
}

fn preseason_unbeaten_data(unbeaten_teams: &[String]) -> String {
    serde_json::to_string(unbeaten_teams).unwrap_or_else(|_| "[]".to_string())
}

/// The calendar day of an RFC 3339 timestamp or plain date.
pub(crate) fn day_of(date: &str) -> &str {
    date.get(..10).unwrap_or(date)
}

/// One roundup per competition and day: a round postponed in part gets a roundup for each day its
/// matches are played. The matchday is not part of the id, because the day's lowest matchday can
/// change while the day is still being played, and the second pass of the day must find the first
/// pass's article instead of writing another.
pub(crate) fn roundup_article_id(competition_id: &str, day: &str) -> String {
    format!("roundup_{competition_id}_{day}")
}

pub(crate) fn standings_article_id(competition_id: &str, day: &str) -> String {
    format!("standings_{competition_id}_{day}")
}

/// Generate a league roundup article summarising the results of one day of a matchday.
pub fn league_roundup_article(
    competition_id: &str,
    matchday: u32,
    results: &[(String, u8, String, u8)], // (home_name, home_goals, away_name, away_goals)
    date: &str,
) -> NewsArticle {
    let mut rng =
        crate::seed::rng_from_key(&format!("news/roundup/{competition_id}/{matchday}/{date}"));
    let results_data = roundup_results_data(results);
    let biggest_winner = biggest_winner_name(results);

    let total_goals: u8 = results.iter().map(|(_, hg, _, ag)| hg + ag).sum();

    let source_keys = [
        "be.source.leagueWire",
        "be.source.footballHerald",
        "be.source.sportsGazette",
    ];
    let src_idx = rng.random_range(0..source_keys.len());
    let headline_idx = rng.random_range(0..3);

    NewsArticle::new(
        roundup_article_id(competition_id, day_of(date)),
        String::new(),
        String::new(),
        String::new(),
        date.to_string(),
        NewsCategory::LeagueRoundup,
    )
    .with_i18n(
        &format!("be.news.roundup.headline{}", headline_idx),
        "be.news.roundup.body",
        source_keys[src_idx],
        params(&[
            ("matchday", &matchday.to_string()),
            ("totalGoals", &total_goals.to_string()),
            ("matchCount", &results.len().to_string()),
            ("results", &result_lines(results).join("\n")),
            ("resultsData", &results_data),
            ("biggestWinner", &biggest_winner),
        ]),
    )
}

/// Generate a standings update article after a matchday.
pub fn standings_update_article(
    competition_id: &str,
    matchday: u32,
    top_teams: &[(String, u32, i16)], // (team_name, points, goal_diff)
    date: &str,
) -> NewsArticle {
    let mut rng = crate::seed::rng_from_key(&format!(
        "news/standings/{competition_id}/{matchday}/{date}"
    ));

    let leader = top_teams
        .first()
        .map(|(n, _, _)| n.as_str())
        .unwrap_or("Unknown");
    let standings_data = standings_data(top_teams);

    let source_keys = [
        "be.source.leagueWire",
        "be.source.footballHerald",
        "be.source.leagueChronicle",
    ];
    let src_idx = rng.random_range(0..source_keys.len());
    let headline_idx = rng.random_range(0..3);

    NewsArticle::new(
        standings_article_id(competition_id, day_of(date)),
        String::new(),
        String::new(),
        String::new(),
        date.to_string(),
        NewsCategory::StandingsUpdate,
    )
    .with_i18n(
        &format!("be.news.standings.headline{}", headline_idx),
        "be.news.standings.body",
        source_keys[src_idx],
        params(&[
            ("matchday", &matchday.to_string()),
            ("leader", leader),
            ("standings", &standings_lines(top_teams).join("\n")),
            ("standingsData", &standings_data),
        ]),
    )
}

/// The division a preview or awards article covers. The stored name is the fallback.
/// A generated division also carries the details needed to name it in the player's language.
pub struct PreviewDivision<'a> {
    pub name: &'a str,
    /// The translation key of a generated division's name; a hand-made division has none.
    pub name_key: Option<&'a str>,
    pub country_id: Option<&'a str>,
    pub season: u32,
    /// The tier of a generated division (1 is the top flight): a third tier or lower is named by it.
    pub tier: Option<u32>,
    /// `"opening"` or `"closing"` for a split-season division (Apertura / Clausura); `None` for an
    /// annual one.
    pub phase: Option<&'a str>,
}

impl PreviewDivision<'_> {
    fn write_params(&self, params: &mut HashMap<String, String>) {
        params.insert("competition".to_string(), self.name.to_string());
        if let Some(name_key) = self.name_key {
            params.insert("competitionKey".to_string(), name_key.to_string());
            params.insert("competitionSeason".to_string(), self.season.to_string());
            if let Some(tier) = self.tier {
                params.insert("competitionTier".to_string(), tier.to_string());
            }
            if let Some(phase) = self.phase {
                params.insert("competitionPhase".to_string(), phase.to_string());
            }
        }
        if let Some(country_id) = self.country_id {
            params.insert("competitionCountry".to_string(), country_id.to_string());
        }
    }
}

/// A club in the race a preview describes, with its Club OVR at full strength (`club_rating`);
/// `None` for a club that cannot field eleven, which is listed but never favourite over a rated club.
pub struct PreviewClub {
    pub name: String,
    pub strength: Option<f64>,
}

/// The strongest club is the favourite; clubs level on strength go to the name that sorts first, so
/// the pick does not depend on the order the clubs arrive in. The dark horse is drawn from the clubs
/// named differently.
fn preview_contenders<'a>(clubs: &'a [PreviewClub], rng: &mut impl Rng) -> (&'a str, &'a str) {
    let rating = |club: &PreviewClub| club.strength.unwrap_or(f64::NEG_INFINITY);
    let Some(favourite) = clubs.iter().max_by(|left, right| {
        rating(left)
            .total_cmp(&rating(right))
            .then_with(|| right.name.cmp(&left.name))
    }) else {
        return ("", "");
    };

    // Draw the dark horse from the clubs actually named differently, falling back
    // to the favourite when there are none. The obvious formulation — keep picking
    // at random until the name differs — never terminates if every club shares a
    // name, and a package is free to do that; guarding on `clubs.len()`, as
    // this used to, does not catch it.
    let others: Vec<&PreviewClub> = clubs
        .iter()
        .filter(|club| club.name != favourite.name)
        .collect();
    let dark_horse = if others.is_empty() {
        favourite
    } else {
        others[rng.random_range(0..others.len())]
    };

    (favourite.name.as_str(), dark_horse.name.as_str())
}

/// Generate a season preview article at the start of the season, of `division` and the `clubs` in it.
pub fn season_preview_article(
    division: &PreviewDivision<'_>,
    clubs: &[PreviewClub],
    date: &str,
) -> NewsArticle {
    let team_names: Vec<&str> = clubs.iter().map(|club| club.name.as_str()).collect();
    let mut rng =
        crate::seed::rng_from_key(&format!("news/preview/{date}/{}", team_names.join(",")));

    let (favourite, dark_horse) = preview_contenders(clubs, &mut rng);
    let headline_idx = rng.random_range(0..3);

    let mut article_params = params(&[
        ("teamCount", &clubs.len().to_string()),
        ("favourite", favourite),
        ("darkHorse", dark_horse),
        ("teamList", &team_names.join(", ")),
    ]);
    division.write_params(&mut article_params);

    NewsArticle::new(
        "season_preview".to_string(),
        String::new(),
        String::new(),
        String::new(),
        date.to_string(),
        NewsCategory::SeasonPreview,
    )
    .with_i18n(
        &format!("be.news.seasonPreview.headline{}", headline_idx),
        "be.news.seasonPreview.body",
        "be.source.footballHerald",
        article_params,
    )
}

pub fn managerial_appointment_article(
    manager_id: &str,
    manager_name: &str,
    team_id: &str,
    team_name: &str,
    date: &str,
) -> NewsArticle {
    NewsArticle::new(
        format!("managerial_appointment_{}_{}", team_id, date),
        String::new(),
        String::new(),
        String::new(),
        date.to_string(),
        NewsCategory::ManagerialChange,
    )
    .with_teams(vec![team_id.to_string()])
    .with_i18n(
        "be.news.managerialAppointment.headline",
        "be.news.managerialAppointment.body",
        "be.source.leagueWire",
        params(&[
            ("team", team_name),
            ("manager", manager_name),
            ("managerId", manager_id),
        ]),
    )
}

fn format_transfer_fee(fee: u64) -> String {
    crate::currency::format_compact_money(fee, crate::currency::DEFAULT_CURRENCY_CODE)
        .unwrap_or_else(|| format!("{}{}", crate::currency::default_currency_symbol(), fee))
}

pub fn transfer_roundup_article(
    id: &str,
    week_start: &str,
    transfers: &[(String, String, String, String, String, String, u64)],
    date: &str,
) -> NewsArticle {
    let deals_data = serde_json::to_string(
        &transfers
            .iter()
            .map(|(player, from_team, to_team, _, _, _, fee)| {
                serde_json::json!({
                    "player": player,
                    "fromTeam": from_team,
                    "toTeam": to_team,
                    "fee": fee.to_string(),
                })
            })
            .collect::<Vec<_>>(),
    )
    .unwrap_or_default();
    let deals = transfers
        .iter()
        .map(|(player, from_team, to_team, _, _, _, fee)| {
            format!(
                "  {}: {} -> {} ({})",
                player,
                from_team,
                to_team,
                format_transfer_fee(*fee)
            )
        })
        .collect::<Vec<_>>()
        .join("\n");

    let mut team_ids = Vec::new();
    let mut player_ids = Vec::new();
    for (_, _, _, player_id, from_team_id, to_team_id, _) in transfers {
        if !player_ids.contains(player_id) {
            player_ids.push(player_id.clone());
        }
        if !team_ids.contains(from_team_id) {
            team_ids.push(from_team_id.clone());
        }
        if !team_ids.contains(to_team_id) {
            team_ids.push(to_team_id.clone());
        }
    }

    NewsArticle::new(
        id.to_string(),
        String::new(),
        String::new(),
        String::new(),
        date.to_string(),
        NewsCategory::TransferRoundup,
    )
    .with_teams(team_ids)
    .with_players(player_ids)
    .with_i18n(
        "be.news.transferRoundup.headline",
        "be.news.transferRoundup.body",
        "be.source.transferIntelligence",
        params(&[
            ("weekStart", week_start),
            ("transferCount", &transfers.len().to_string()),
            ("deals", &deals),
            ("dealsData", &deals_data),
        ]),
    )
}

/// The club an awards article names for a winner. A winner at no club has no name, and travels as
/// the free-agent translation key, which the reader resolves in the player's language.
fn award_team_param(team_name: &str) -> String {
    if team_name.is_empty() {
        "common.freeAgent".to_string()
    } else {
        team_name.to_string()
    }
}

/// What the id of an article on a season's awards begins with; the season follows.
const SEASON_AWARDS_ID: &str = "season_awards_";

/// The season whose awards `article` presents, or none for any other article.
pub(crate) fn awards_season(article: &NewsArticle) -> Option<u32> {
    article.id.strip_prefix(SEASON_AWARDS_ID)?.parse().ok()
}

/// Generate the end-of-season awards ceremony news article.
///
/// Returns `None` when neither marquee award (Golden Boot, Player of the Year) has a winner —
/// nothing to celebrate, so no article.
pub fn season_awards_article(
    awards: &SeasonAwards,
    league: &League,
    date: &str,
) -> Option<NewsArticle> {
    let golden_boot = awards.golden_boot.first();
    let poty = awards.player_of_year.first();
    let manager = awards.manager_of_season.first();
    if golden_boot.is_none() && poty.is_none() {
        return None;
    }

    let season = league.season;
    let mut i18n_params = HashMap::new();
    PreviewDivision::from(league).write_params(&mut i18n_params);
    i18n_params.insert("competitionId".to_string(), league.id.clone());
    i18n_params.insert("season".to_string(), season.to_string());
    if let Some(gb) = golden_boot {
        i18n_params.insert("goldenBootWinner".to_string(), gb.player_name.clone());
        i18n_params.insert(
            "goldenBootTeam".to_string(),
            award_team_param(&gb.team_name),
        );
        i18n_params.insert("goldenBootGoals".to_string(), (gb.value as u32).to_string());
    }
    if let Some(p) = poty {
        i18n_params.insert("potyWinner".to_string(), p.player_name.clone());
        i18n_params.insert("potyTeam".to_string(), award_team_param(&p.team_name));
        i18n_params.insert("potyRating".to_string(), format!("{:.1}", p.value));
    }
    if let Some(manager) = manager {
        i18n_params.insert("managerWinner".to_string(), manager.manager_name.clone());
        i18n_params.insert("managerTeam".to_string(), manager.team_name.clone());
        if let Some(rate) = manager.win_rate {
            i18n_params.insert("managerWinRate".to_string(), format!("{rate:.0}"));
        }
    }

    let body_key = match (golden_boot, poty) {
        (Some(_), Some(_)) => "be.news.seasonAwards.bodyBoth",
        (Some(_), None) => "be.news.seasonAwards.bodyGoldenBootOnly",
        (None, Some(_)) => "be.news.seasonAwards.bodyPotyOnly",
        (None, None) => unreachable!(),
    };

    let mut player_ids = Vec::new();
    let mut team_ids = Vec::new();
    for entry in [golden_boot, poty].into_iter().flatten() {
        if !entry.player_id.is_empty() && !player_ids.contains(&entry.player_id) {
            player_ids.push(entry.player_id.clone());
        }
        if !entry.team_id.is_empty() && !team_ids.contains(&entry.team_id) {
            team_ids.push(entry.team_id.clone());
        }
    }
    if let Some(manager) = manager
        && !manager.team_id.is_empty()
        && !team_ids.contains(&manager.team_id)
    {
        team_ids.push(manager.team_id.clone());
    }

    Some(
        NewsArticle::new(
            format!("{SEASON_AWARDS_ID}{season}"),
            String::new(),
            String::new(),
            String::new(),
            date.to_string(),
            NewsCategory::Editorial,
        )
        .with_teams(team_ids)
        .with_players(player_ids)
        .with_i18n(
            "be.news.seasonAwards.headline",
            body_key,
            "be.source.footballHerald",
            i18n_params,
        ),
    )
}

#[allow(clippy::too_many_arguments)]
pub fn major_transfer_article(
    id: &str,
    player_id: &str,
    player_name: &str,
    from_team_id: &str,
    from_team_name: &str,
    to_team_id: &str,
    to_team_name: &str,
    fee: u64,
    date: &str,
) -> NewsArticle {
    let fee_display = fee.to_string();

    NewsArticle::new(
        id.to_string(),
        String::new(),
        String::new(),
        String::new(),
        date.to_string(),
        NewsCategory::TransferRumour,
    )
    .with_teams(vec![from_team_id.to_string(), to_team_id.to_string()])
    .with_players(vec![player_id.to_string()])
    .with_i18n(
        "be.news.majorTransfer.headline",
        "be.news.majorTransfer.body",
        "be.source.leagueChronicle",
        params(&[
            ("player", player_name),
            ("fromTeam", from_team_name),
            ("toTeam", to_team_name),
            ("fee", &fee_display),
        ]),
    )
}

#[allow(clippy::too_many_arguments)]
pub fn loan_move_article(
    id: &str,
    player_id: &str,
    player_name: &str,
    from_team_id: &str,
    from_team_name: &str,
    to_team_id: &str,
    to_team_name: &str,
    end_date: &str,
    date: &str,
) -> NewsArticle {
    NewsArticle::new(
        id.to_string(),
        String::new(),
        String::new(),
        String::new(),
        date.to_string(),
        NewsCategory::TransferRumour,
    )
    .with_teams(vec![from_team_id.to_string(), to_team_id.to_string()])
    .with_players(vec![player_id.to_string()])
    .with_i18n(
        "be.news.loanMove.headline",
        "be.news.loanMove.body",
        "be.source.transferIntelligence",
        params(&[
            ("player", player_name),
            ("fromTeam", from_team_name),
            ("toTeam", to_team_name),
            ("endDate", end_date),
        ]),
    )
}

/// The division's leading scorer, as the weekly digest names and links them.
pub struct DigestTopScorer<'a> {
    pub player_id: &'a str,
    pub name: &'a str,
    pub goals: u32,
}

/// The weekly digest of a division.
///
/// It says only what it carries: the storyline sentence appears when `storyline_count`
/// storylines were published with it, and the scorer clause when the division has a scorer.
pub fn weekly_digest_article(
    id: &str,
    week_start: &str,
    leader_team_id: &str,
    leader: &str,
    top_scorer: Option<&DigestTopScorer<'_>>,
    storyline_count: usize,
    date: &str,
) -> NewsArticle {
    let body_key = match (top_scorer.is_some(), storyline_count > 0) {
        (false, true) => "be.news.weeklyDigest.bodyNoTopScorer",
        (true, true) => "be.news.weeklyDigest.bodyWithTopScorer",
        (false, false) => "be.news.weeklyDigest.bodyNoTopScorerNoStorylines",
        (true, false) => "be.news.weeklyDigest.bodyWithTopScorerNoStorylines",
    };

    let mut i18n_params = params(&[("weekStart", week_start), ("leader", leader)]);
    if let Some(scorer) = top_scorer {
        i18n_params.insert("topScorer".to_string(), scorer.name.to_string());
        i18n_params.insert("topScorerGoals".to_string(), scorer.goals.to_string());
    }
    if storyline_count > 0 {
        i18n_params.insert("storylineCount".to_string(), storyline_count.to_string());
    }

    NewsArticle::new(
        id.to_string(),
        String::new(),
        String::new(),
        String::new(),
        date.to_string(),
        NewsCategory::Editorial,
    )
    .with_teams(vec![leader_team_id.to_string()])
    .with_players(
        top_scorer
            .map(|scorer| vec![scorer.player_id.to_string()])
            .unwrap_or_default(),
    )
    .with_i18n(
        "be.news.weeklyDigest.headline",
        body_key,
        "be.source.leagueChronicle",
        i18n_params,
    )
}

pub fn preseason_digest_article(
    id: &str,
    week_start: &str,
    results: &[(String, u8, String, u8)],
    unbeaten_teams: &[String],
    date: &str,
) -> NewsArticle {
    let results_data = roundup_results_data(results);
    let total_goals: u32 = results
        .iter()
        .map(|(_, home_goals, _, away_goals)| u32::from(*home_goals) + u32::from(*away_goals))
        .sum();
    let unbeaten_line = preseason_unbeaten_line(unbeaten_teams);
    let unbeaten_teams_data = preseason_unbeaten_data(unbeaten_teams);

    let body_key = if results.is_empty() {
        "be.news.preseasonDigest.bodyNoResults"
    } else {
        "be.news.preseasonDigest.bodyWithResults"
    };

    NewsArticle::new(
        id.to_string(),
        String::new(),
        String::new(),
        String::new(),
        date.to_string(),
        NewsCategory::Editorial,
    )
    .with_i18n(
        "be.news.preseasonDigest.headline",
        body_key,
        "be.source.leagueChronicle",
        params(&[
            ("weekStart", week_start),
            ("resultCount", &results.len().to_string()),
            ("totalGoals", &total_goals.to_string()),
            ("results", &result_lines(results).join("\n")),
            ("resultsData", &results_data),
            ("unbeatenLine", &unbeaten_line),
            ("unbeatenTeamsData", &unbeaten_teams_data),
        ]),
    )
}

pub fn title_race_storyline_article(
    id: &str,
    leader_team_id: &str,
    leader: &str,
    challenger_team_id: &str,
    challenger: &str,
    gap: u32,
    date: &str,
) -> NewsArticle {
    NewsArticle::new(
        id.to_string(),
        String::new(),
        String::new(),
        String::new(),
        date.to_string(),
        NewsCategory::Editorial,
    )
    .with_teams(vec![
        leader_team_id.to_string(),
        challenger_team_id.to_string(),
    ])
    .with_i18n(
        "be.news.storyline.titleRace.headline",
        "be.news.storyline.titleRace.body",
        "be.source.leagueChronicle",
        params(&[
            ("leader", leader),
            ("challenger", challenger),
            ("gap", &gap.to_string()),
        ]),
    )
}

pub fn unbeaten_streak_storyline_article(
    id: &str,
    team_id: &str,
    team: &str,
    run_length: u32,
    date: &str,
) -> NewsArticle {
    NewsArticle::new(
        id.to_string(),
        String::new(),
        String::new(),
        String::new(),
        date.to_string(),
        NewsCategory::Editorial,
    )
    .with_teams(vec![team_id.to_string()])
    .with_i18n(
        "be.news.storyline.unbeatenStreak.headline",
        "be.news.storyline.unbeatenStreak.body",
        "be.source.leagueChronicle",
        params(&[("team", team), ("runLength", &run_length.to_string())]),
    )
}

/// Generate a speculative transfer rumour article linking a player to other clubs.
///
/// Unlike `major_transfer_article` (which reports a completed move), this function
/// produces gossip-style speculation. The article is attributed to a tabloid-leaning
/// source and uses intentionally hedged language.
pub fn transfer_rumour_gossip_article(
    id: &str,
    player_id: &str,
    player_name: &str,
    from_team_id: &str,
    from_team_name: &str,
    date: &str,
) -> NewsArticle {
    let mut rng = crate::seed::rng_from_key(id);
    let headline_idx = rng.random_range(0..3);
    let body_idx = rng.random_range(0..3);

    let source_keys = [
        "be.source.transferIntelligence",
        "be.source.sportsGazette",
        "be.source.footballHerald",
    ];
    let src_idx = rng.random_range(0..source_keys.len());

    NewsArticle::new(
        id.to_string(),
        String::new(),
        String::new(),
        String::new(),
        date.to_string(),
        NewsCategory::TransferRumour,
    )
    .with_teams(vec![from_team_id.to_string()])
    .with_players(vec![player_id.to_string()])
    .with_i18n(
        &format!("be.news.transferRumour.headline{}", headline_idx),
        &format!("be.news.transferRumour.body{}", body_idx),
        source_keys[src_idx],
        params(&[("player", player_name), ("team", from_team_name)]),
    )
}

/// Generate a news article reporting that a notable player has been injured.
pub fn injury_news_article(
    id: &str,
    player_id: &str,
    player_name: &str,
    team_id: &str,
    team_name: &str,
    days_out: u32,
    date: &str,
) -> NewsArticle {
    let mut rng = crate::seed::rng_from_key(id);

    let is_short = days_out <= 7;
    let weeks = days_out.div_ceil(7);
    // Body keys: locale-specific phrasing for days (short) vs weeks (long).
    // headline2 (contains duration) is only picked for long injuries so the locale
    // template can use {{weeksOut}} without needing a conditional.
    let duration_suffix = if is_short { "Days" } else { "Weeks" };

    let headline_count = if is_short { 2 } else { 3 };
    let headline_idx = rng.random_range(0..headline_count);

    let body_idx = rng.random_range(0..2_usize);

    let source_keys = [
        "be.source.leagueWire",
        "be.source.footballHerald",
        "be.source.matchDayPress",
    ];
    let src_idx = rng.random_range(0..source_keys.len());

    NewsArticle::new(
        id.to_string(),
        String::new(),
        String::new(),
        String::new(),
        date.to_string(),
        NewsCategory::InjuryNews,
    )
    .with_teams(vec![team_id.to_string()])
    .with_players(vec![player_id.to_string()])
    .with_i18n(
        &format!("be.news.injuryNews.headline{}", headline_idx),
        &format!("be.news.injuryNews.body{}{}", body_idx, duration_suffix),
        source_keys[src_idx],
        params(&[
            ("player", player_name),
            ("team", team_name),
            ("daysOut", &days_out.to_string()),
            ("weeksOut", &weeks.to_string()),
        ]),
    )
}

#[cfg(test)]
mod tests {
    use super::{
        PreviewClub, PreviewDivision, league_roundup_article, season_awards_article,
        season_preview_article, standings_update_article,
    };
    use crate::season_awards::{AwardEntry, SeasonAwards};
    use domain::league::League;
    use domain::news::{NewsArticle, NewsCategory};

    fn empty_awards() -> SeasonAwards {
        SeasonAwards {
            golden_boot: vec![],
            assist_king: vec![],
            player_of_year: vec![],
            clean_sheet_king: vec![],
            most_appearances: vec![],
            young_player: vec![],
            manager_of_season: vec![],
        }
    }

    fn award_entry(
        player_id: &str,
        player_name: &str,
        team_id: &str,
        team_name: &str,
        value: f64,
    ) -> AwardEntry {
        AwardEntry {
            player_id: player_id.to_string(),
            player_name: player_name.to_string(),
            team_id: team_id.to_string(),
            team_name: team_name.to_string(),
            value,
        }
    }

    #[test]
    fn league_roundup_article_includes_results_totals_and_biggest_winner() {
        let results = vec![
            ("Alpha FC".to_string(), 3, "Beta FC".to_string(), 0),
            ("Gamma FC".to_string(), 1, "Delta FC".to_string(), 1),
        ];

        let article = league_roundup_article("league1", 4, &results, "2025-08-12");

        assert_eq!(article.id, "roundup_league1_2025-08-12");
        assert_eq!(article.category, NewsCategory::LeagueRoundup);
        assert_eq!(article.headline, "");
        assert_eq!(article.body, "");
        assert_eq!(article.source, "");
        assert!(
            [
                "be.news.roundup.headline0",
                "be.news.roundup.headline1",
                "be.news.roundup.headline2"
            ]
            .contains(&article.headline_key.as_deref().unwrap())
        );
        assert_eq!(article.body_key.as_deref(), Some("be.news.roundup.body"));
        assert!(
            [
                "be.source.leagueWire",
                "be.source.footballHerald",
                "be.source.sportsGazette"
            ]
            .contains(&article.source_key.as_deref().unwrap())
        );
        assert_eq!(article.i18n_params.get("matchday"), Some(&"4".to_string()));
        assert_eq!(
            article.i18n_params.get("totalGoals"),
            Some(&"5".to_string())
        );
        assert_eq!(
            article.i18n_params.get("matchCount"),
            Some(&"2".to_string())
        );
        assert_eq!(
            article.i18n_params.get("results"),
            Some(&"  Alpha FC 3 - 0 Beta FC\n  Gamma FC 1 - 1 Delta FC".to_string())
        );
        let results_data = article.i18n_params.get("resultsData").unwrap();
        assert!(results_data.contains("\"home\":\"Alpha FC\""));
        assert!(results_data.contains("\"homeGoals\":3"));
        assert!(results_data.contains("\"away\":\"Beta FC\""));
        assert!(results_data.contains("\"awayGoals\":0"));
        assert_eq!(
            article.i18n_params.get("biggestWinner"),
            Some(&"Alpha FC".to_string())
        );
    }

    #[test]
    fn league_roundup_article_leaves_biggest_winner_empty_when_all_matches_are_draws() {
        let results = vec![
            ("Alpha FC".to_string(), 1, "Beta FC".to_string(), 1),
            ("Gamma FC".to_string(), 0, "Delta FC".to_string(), 0),
        ];

        let article = league_roundup_article("league1", 5, &results, "2025-08-19");

        assert_eq!(article.body, "");
        assert_eq!(
            article.i18n_params.get("biggestWinner"),
            Some(&String::new())
        );
    }

    #[test]
    fn standings_update_article_formats_leader_and_goal_differences() {
        let standings = vec![
            ("Alpha FC".to_string(), 12, 5),
            ("Beta FC".to_string(), 10, 0),
            ("Gamma FC".to_string(), 9, -3),
        ];

        let article = standings_update_article("league1", 4, &standings, "2025-08-12");

        assert_eq!(article.id, "standings_league1_2025-08-12");
        assert_eq!(article.category, NewsCategory::StandingsUpdate);
        assert_eq!(article.headline, "");
        assert_eq!(article.body, "");
        assert_eq!(article.source, "");
        assert!(
            [
                "be.news.standings.headline0",
                "be.news.standings.headline1",
                "be.news.standings.headline2"
            ]
            .contains(&article.headline_key.as_deref().unwrap())
        );
        assert_eq!(article.body_key.as_deref(), Some("be.news.standings.body"));
        assert!(
            [
                "be.source.leagueWire",
                "be.source.footballHerald",
                "be.source.leagueChronicle"
            ]
            .contains(&article.source_key.as_deref().unwrap())
        );
        assert_eq!(article.i18n_params.get("matchday"), Some(&"4".to_string()));
        assert_eq!(
            article.i18n_params.get("leader"),
            Some(&"Alpha FC".to_string())
        );
        assert_eq!(
            article.i18n_params.get("standings"),
            Some(&"  1. Alpha FC — 12 pts (GD: +5)\n  2. Beta FC — 10 pts (GD: +0)\n  3. Gamma FC — 9 pts (GD: -3)".to_string())
        );
        assert_eq!(
            article.i18n_params.get("standingsData"),
            Some(&"[{\"rank\":1,\"team\":\"Alpha FC\",\"points\":12,\"goalDifference\":\"+5\"},{\"rank\":2,\"team\":\"Beta FC\",\"points\":10,\"goalDifference\":\"+0\"},{\"rank\":3,\"team\":\"Gamma FC\",\"points\":9,\"goalDifference\":\"-3\"}]".to_string())
        );
    }

    #[test]
    fn standings_update_article_handles_empty_table_with_unknown_leader() {
        let article = standings_update_article("league1", 1, &[], "2025-08-01");

        assert_eq!(article.body, "");
        assert_eq!(
            article.i18n_params.get("leader"),
            Some(&"Unknown".to_string())
        );
        assert_eq!(article.i18n_params.get("standings"), Some(&String::new()));
        assert_eq!(
            article.i18n_params.get("standingsData"),
            Some(&"[]".to_string())
        );
    }

    fn division() -> PreviewDivision<'static> {
        PreviewDivision {
            name: "Test First Division",
            name_key: None,
            country_id: None,
            season: 2027,
            tier: None,
            phase: None,
        }
    }

    fn club(name: &str, strength: f64) -> PreviewClub {
        PreviewClub {
            name: name.to_string(),
            strength: Some(strength),
        }
    }

    /// Given a division with an unrated club (it cannot field eleven) whose name sorts first, and a
    ///      rated club rated as low as a club can be
    /// When the preview is written
    /// Then the unrated club is listed but the rated club is the favourite
    #[test]
    fn an_unrated_club_is_listed_but_never_favourite_over_a_rated_one() {
        let clubs = vec![
            PreviewClub {
                name: "Aardvark FC".to_string(),
                strength: None,
            },
            club("Zebra FC", 0.0),
        ];

        let article = season_preview_article(&division(), &clubs, "2025-08-01");

        assert_eq!(article.i18n_params.get("teamCount"), Some(&"2".to_string()));
        assert_eq!(
            article.i18n_params.get("favourite"),
            Some(&"Zebra FC".to_string())
        );
    }

    /// Given a division of three clubs
    /// When its preview is written
    /// Then it lists the clubs, names two different contenders from among them, and names the
    ///      division by its stored name.
    #[test]
    fn season_preview_article_includes_team_list_and_distinct_contenders() {
        let clubs = vec![
            club("Alpha FC", 60.0),
            club("Beta FC", 70.0),
            club("Gamma FC", 65.0),
        ];
        let names: Vec<String> = clubs.iter().map(|club| club.name.clone()).collect();

        let article = season_preview_article(&division(), &clubs, "2025-08-01");

        assert_eq!(article.id, "season_preview");
        assert_eq!(article.category, NewsCategory::SeasonPreview);
        assert_eq!(article.headline, "");
        assert_eq!(article.body, "");
        assert_eq!(article.source, "");
        assert_eq!(
            article.source_key.as_deref(),
            Some("be.source.footballHerald")
        );
        assert!(
            [
                "be.news.seasonPreview.headline0",
                "be.news.seasonPreview.headline1",
                "be.news.seasonPreview.headline2"
            ]
            .contains(&article.headline_key.as_deref().unwrap())
        );
        assert_eq!(
            article.body_key.as_deref(),
            Some("be.news.seasonPreview.body")
        );
        assert_eq!(article.i18n_params.get("teamCount"), Some(&"3".to_string()));
        assert_eq!(
            article.i18n_params.get("teamList"),
            Some(&"Alpha FC, Beta FC, Gamma FC".to_string())
        );
        assert_eq!(
            article.i18n_params.get("competition"),
            Some(&"Test First Division".to_string())
        );

        let favourite = article.i18n_params.get("favourite").unwrap();
        let dark_horse = article.i18n_params.get("darkHorse").unwrap();
        assert!(names.contains(favourite));
        assert!(names.contains(dark_horse));
        assert_ne!(favourite, dark_horse);
    }

    /// Given a division whose strongest club is listed last, on several dates
    /// When the preview is written each time
    /// Then the favourite is that strongest club every time (not a draw), and the dark horse is
    ///      another club.
    #[test]
    fn the_favourite_is_the_strongest_club_not_a_draw() {
        let clubs = vec![
            club("Alpha FC", 55.0),
            club("Beta FC", 61.0),
            club("Gamma FC", 58.0),
            club("Delta FC", 72.5),
        ];

        for day in 1..=20 {
            let article = season_preview_article(&division(), &clubs, &format!("2025-08-{day:02}"));

            assert_eq!(
                article.i18n_params.get("favourite"),
                Some(&"Delta FC".to_string()),
                "on day {day}"
            );
            assert_ne!(
                article.i18n_params.get("darkHorse"),
                Some(&"Delta FC".to_string()),
                "on day {day}"
            );
        }
    }

    /// Given clubs level on strength, listed in two different orders
    /// When the preview is written
    /// Then the favourite is the one whose name sorts first in both, so the pick does not depend on
    ///      the order the division's clubs arrive in (it shifts when clubs are promoted or relegated).
    #[test]
    fn level_clubs_have_the_name_that_sorts_first_as_favourite_in_any_order() {
        let orders = [
            ["Gamma FC", "Alpha FC", "Beta FC"],
            ["Beta FC", "Gamma FC", "Alpha FC"],
        ];

        for order in orders {
            let clubs: Vec<PreviewClub> = order.iter().map(|name| club(name, 50.0)).collect();
            for day in 1..=10 {
                let article =
                    season_preview_article(&division(), &clubs, &format!("2025-08-{day:02}"));
                assert_eq!(
                    article.i18n_params.get("favourite"),
                    Some(&"Alpha FC".to_string()),
                    "order {order:?}, day {day}"
                );
            }
        }
    }

    /// Given a generated division, with a name key, a country and an edition
    /// When its preview is written
    /// Then the article carries them beside the stored name, so the frontend names the division in
    ///      the player's language; a hand-made division (no key) carries only its stored name.
    #[test]
    fn the_division_travels_with_its_name_key_country_and_edition() {
        let clubs = vec![club("Alpha FC", 60.0), club("Beta FC", 70.0)];
        let generated = PreviewDivision {
            name: "ENG Second Division",
            name_key: Some("tournaments.competitions.secondDivision"),
            country_id: Some("ENG"),
            season: 2027,
            tier: None,
            phase: None,
        };

        let article = season_preview_article(&generated, &clubs, "2025-08-01");
        let handmade = season_preview_article(&division(), &clubs, "2025-08-01");

        let param = |article: &NewsArticle, name: &str| article.i18n_params.get(name).cloned();
        assert_eq!(
            param(&article, "competition"),
            Some("ENG Second Division".to_string())
        );
        assert_eq!(
            param(&article, "competitionKey"),
            Some("tournaments.competitions.secondDivision".to_string())
        );
        assert_eq!(
            param(&article, "competitionCountry"),
            Some("ENG".to_string())
        );
        assert_eq!(
            param(&article, "competitionSeason"),
            Some("2027".to_string())
        );
        assert_eq!(param(&handmade, "competitionKey"), None);
        assert_eq!(param(&handmade, "competitionCountry"), None);
    }

    #[test]
    fn season_preview_article_handles_single_team_without_looping() {
        let clubs = vec![club("Solo FC", 50.0)];

        let article = season_preview_article(&division(), &clubs, "2025-08-01");

        assert_eq!(article.body, "");
        assert_eq!(article.i18n_params.get("teamCount"), Some(&"1".to_string()));
        assert_eq!(
            article.i18n_params.get("favourite"),
            Some(&"Solo FC".to_string())
        );
        assert_eq!(
            article.i18n_params.get("darkHorse"),
            Some(&"Solo FC".to_string())
        );
    }

    /// The single-team guard was on the *count*, but the dark-horse search rejected
    /// picks by *name*. A package is free to give several clubs the same name, and
    /// then no pick ever differs from the favourite and the search never returns.
    #[test]
    fn season_preview_article_handles_duplicate_team_names_without_looping() {
        let clubs = vec![club("United", 50.0), club("United", 50.0)];

        let article = season_preview_article(&division(), &clubs, "2025-08-01");

        assert_eq!(
            article.i18n_params.get("favourite"),
            Some(&"United".to_string())
        );
        assert_eq!(
            article.i18n_params.get("darkHorse"),
            Some(&"United".to_string())
        );
    }

    /// A world with no clubs at all must not index into an empty slice.
    #[test]
    fn season_preview_article_handles_no_teams() {
        let article = season_preview_article(&division(), &[], "2025-08-01");

        assert_eq!(article.i18n_params.get("favourite"), Some(&String::new()));
        assert_eq!(article.i18n_params.get("darkHorse"), Some(&String::new()));
    }

    // ---------------------------------------------------------------------
    // season_awards_article — celebrates marquee winners on the final day
    // ---------------------------------------------------------------------

    /// Given an unplayed record, when news names the manager, then it omits the rate alone.
    #[test]
    fn awards_news_omits_an_unplayed_rate() {
        let mut awards = empty_awards();
        awards
            .golden_boot
            .push(award_entry("p", "Pat", "a", "Alpha", 4.0));
        awards
            .manager_of_season
            .push(crate::season_awards::ManagerAwardEntry {
                manager_name: "Alex".into(),
                ..Default::default()
            });
        let article = season_awards_article(&awards, &awards_league(1), "2026-05-20").unwrap();
        assert_eq!(article.i18n_params["managerWinner"], "Alex");
        assert!(!article.i18n_params.contains_key("managerWinRate"));
    }

    /// Given played matches without a win, when news records the rate, then it keeps zero.
    #[test]
    fn awards_news_keeps_a_measured_zero() {
        let mut awards = empty_awards();
        awards
            .golden_boot
            .push(award_entry("p", "Pat", "a", "Alpha", 4.0));
        awards
            .manager_of_season
            .push(crate::season_awards::ManagerAwardEntry {
                win_rate: Some(0.0),
                ..Default::default()
            });
        let article = season_awards_article(&awards, &awards_league(1), "2026-05-20").unwrap();
        assert_eq!(article.i18n_params["managerWinRate"], "0");
    }

    fn awards_league(season: u32) -> League {
        League::new("league".into(), "Premier League".into(), season, &[])
    }

    /// Given the article written on the awards of season 3
    /// When it is asked which season's awards it presents
    /// Then it says season 3
    #[test]
    fn an_awards_article_knows_its_season() {
        let awards = SeasonAwards {
            golden_boot: vec![award_entry("p1", "Victor Vale", "team1", "Alpha FC", 24.0)],
            ..empty_awards()
        };

        let article = season_awards_article(&awards, &awards_league(3), "2026-05-20").unwrap();

        assert_eq!(super::awards_season(&article), Some(3));
    }

    #[test]
    fn season_awards_article_returns_none_when_no_marquee_winners() {
        let awards = empty_awards();
        assert!(season_awards_article(&awards, &awards_league(1), "2026-05-20").is_none());
    }

    #[test]
    fn season_awards_article_returns_none_when_only_minor_awards_present() {
        // Without a Golden Boot or Player of the Year, there's nothing headline-worthy.
        let mut awards = empty_awards();
        awards.assist_king = vec![award_entry("p1", "Maker", "t1", "Test FC", 12.0)];
        awards.most_appearances = vec![award_entry("p1", "Maker", "t1", "Test FC", 36.0)];
        assert!(season_awards_article(&awards, &awards_league(1), "2026-05-20").is_none());
    }

    #[test]
    fn season_awards_article_celebrates_golden_boot_winner() {
        let mut awards = empty_awards();
        awards.golden_boot = vec![award_entry("p1", "Star Striker", "team1", "Test FC", 22.0)];

        let article = season_awards_article(&awards, &awards_league(3), "2026-05-20")
            .expect("expected an awards article when Golden Boot has a winner");

        assert_eq!(article.id, "season_awards_3");
        assert_eq!(article.category, NewsCategory::Editorial);
        assert_eq!(article.date, "2026-05-20");
        assert_eq!(article.headline, "");
        assert_eq!(article.body, "");
        assert_eq!(article.source, "");
        assert_eq!(
            article.body_key.as_deref(),
            Some("be.news.seasonAwards.bodyGoldenBootOnly")
        );
        assert_eq!(
            article.i18n_params.get("goldenBootWinner"),
            Some(&"Star Striker".to_string())
        );
        assert_eq!(
            article.i18n_params.get("goldenBootTeam"),
            Some(&"Test FC".to_string())
        );
        assert_eq!(
            article.i18n_params.get("goldenBootGoals"),
            Some(&"22".to_string())
        );
        assert!(article.player_ids.contains(&"p1".to_string()));
        assert!(article.team_ids.contains(&"team1".to_string()));
    }

    /// Given a Golden Boot won by a player at no club (no team id, no team name)
    /// When the awards article is written
    /// Then its team parameter is the free-agent translation key, not an empty string: the reader
    ///      resolves it in the player's language (an empty name reads as nothing).
    #[test]
    fn season_awards_article_names_a_free_agent_winners_club_by_key() {
        let mut awards = empty_awards();
        awards.golden_boot = vec![award_entry("p1", "Star Striker", "", "", 22.0)];
        awards.player_of_year = vec![award_entry("p1", "Star Striker", "", "", 7.9)];

        let article =
            season_awards_article(&awards, &awards_league(3), "2026-05-20").expect("an article");

        assert_eq!(
            article.i18n_params.get("goldenBootTeam"),
            Some(&"common.freeAgent".to_string())
        );
        assert_eq!(
            article.i18n_params.get("potyTeam"),
            Some(&"common.freeAgent".to_string())
        );
    }

    #[test]
    fn season_awards_article_celebrates_player_of_the_year_winner() {
        let mut awards = empty_awards();
        awards.player_of_year = vec![award_entry("p2", "Magnifique", "team2", "Rival FC", 8.4)];

        let article = season_awards_article(&awards, &awards_league(2), "2026-05-20")
            .expect("expected an awards article when POTY has a winner");

        assert_eq!(article.body, "");
        assert_eq!(
            article.body_key.as_deref(),
            Some("be.news.seasonAwards.bodyPotyOnly")
        );
        assert_eq!(
            article.i18n_params.get("potyWinner"),
            Some(&"Magnifique".to_string())
        );
        assert_eq!(
            article.i18n_params.get("potyTeam"),
            Some(&"Rival FC".to_string())
        );
        assert!(article.player_ids.contains(&"p2".to_string()));
        assert!(article.team_ids.contains(&"team2".to_string()));
    }

    #[test]
    fn season_awards_article_celebrates_both_winners_when_both_exist() {
        let mut awards = empty_awards();
        awards.golden_boot = vec![award_entry("p1", "Striker", "team1", "Test FC", 18.0)];
        awards.player_of_year = vec![award_entry("p2", "Maestro", "team2", "Rival FC", 7.9)];

        let article = season_awards_article(&awards, &awards_league(5), "2026-05-20").unwrap();

        assert_eq!(article.body, "");
        assert_eq!(
            article.body_key.as_deref(),
            Some("be.news.seasonAwards.bodyBoth")
        );
        assert_eq!(
            article.i18n_params.get("goldenBootWinner"),
            Some(&"Striker".to_string())
        );
        assert_eq!(
            article.i18n_params.get("potyWinner"),
            Some(&"Maestro".to_string())
        );
        assert!(article.player_ids.contains(&"p1".to_string()));
        assert!(article.player_ids.contains(&"p2".to_string()));
        assert!(article.team_ids.contains(&"team1".to_string()));
        assert!(article.team_ids.contains(&"team2".to_string()));
    }

    #[test]
    fn season_awards_article_dedupes_team_ids_when_winners_share_a_club() {
        let mut awards = empty_awards();
        awards.golden_boot = vec![award_entry("p1", "Striker", "team1", "Test FC", 18.0)];
        awards.player_of_year = vec![award_entry("p2", "Maestro", "team1", "Test FC", 7.9)];

        let article = season_awards_article(&awards, &awards_league(1), "2026-05-20").unwrap();

        assert_eq!(article.team_ids.len(), 1);
        assert_eq!(article.team_ids[0], "team1");
    }

    #[test]
    fn season_awards_article_uses_i18n_keys_for_localization() {
        let mut awards = empty_awards();
        awards.golden_boot = vec![award_entry("p1", "Striker", "team1", "Test FC", 18.0)];
        awards.player_of_year = vec![award_entry("p2", "Maestro", "team2", "Rival FC", 7.9)];

        let article = season_awards_article(&awards, &awards_league(4), "2026-05-20").unwrap();

        assert!(
            article.headline_key.is_some(),
            "headline_key must be set so the headline can be translated"
        );
        assert!(
            article.body_key.is_some(),
            "body_key must be set so the body can be translated"
        );
        assert!(
            article.source_key.is_some(),
            "source_key must be set so the byline can be translated"
        );
        assert_eq!(
            article.i18n_params.get("season"),
            Some(&"4".to_string()),
            "season number must be in i18n params for the localized template"
        );
    }

    #[test]
    fn season_awards_article_body_key_differs_per_award_combination() {
        let gb_winner = award_entry("p1", "Striker", "team1", "Test FC", 18.0);
        let poty_winner = award_entry("p2", "Maestro", "team2", "Rival FC", 7.9);

        let mut both = empty_awards();
        both.golden_boot = vec![gb_winner.clone()];
        both.player_of_year = vec![poty_winner.clone()];

        let mut gb_only = empty_awards();
        gb_only.golden_boot = vec![gb_winner];

        let mut poty_only = empty_awards();
        poty_only.player_of_year = vec![poty_winner];

        let key_both = season_awards_article(&both, &awards_league(1), "d")
            .unwrap()
            .body_key
            .unwrap();
        let key_gb = season_awards_article(&gb_only, &awards_league(1), "d")
            .unwrap()
            .body_key
            .unwrap();
        let key_poty = season_awards_article(&poty_only, &awards_league(1), "d")
            .unwrap()
            .body_key
            .unwrap();

        assert_ne!(key_both, key_gb);
        assert_ne!(key_both, key_poty);
        assert_ne!(key_gb, key_poty);
    }

    #[test]
    fn transfer_rumour_gossip_article_sets_expected_fields() {
        use super::transfer_rumour_gossip_article;
        let article = transfer_rumour_gossip_article(
            "rumour_player1_2026-08-01",
            "player-1",
            "Adam Smith",
            "team-1",
            "Alpha FC",
            "2026-08-01",
        );

        assert_eq!(article.id, "rumour_player1_2026-08-01");
        assert_eq!(article.category, NewsCategory::TransferRumour);
        assert_eq!(article.team_ids, vec!["team-1".to_string()]);
        assert_eq!(article.player_ids, vec!["player-1".to_string()]);
        assert_eq!(article.headline, "");
        assert_eq!(article.body, "");
        assert_eq!(article.source, "");
        assert!(
            article
                .headline_key
                .as_deref()
                .unwrap()
                .starts_with("be.news.transferRumour.headline")
        );
        assert!(
            article
                .body_key
                .as_deref()
                .unwrap()
                .starts_with("be.news.transferRumour.body")
        );
        assert!(
            [
                "be.source.transferIntelligence",
                "be.source.sportsGazette",
                "be.source.footballHerald"
            ]
            .contains(&article.source_key.as_deref().unwrap())
        );
        assert_eq!(
            article.i18n_params.get("player").map(|s| s.as_str()),
            Some("Adam Smith")
        );
        assert_eq!(
            article.i18n_params.get("team").map(|s| s.as_str()),
            Some("Alpha FC")
        );
    }

    #[test]
    fn transfer_roundup_article_uses_dedicated_category_and_entities() {
        use super::transfer_roundup_article;
        let article = transfer_roundup_article(
            "weekly_transfer_roundup_2026_w31",
            "2026-08-03",
            &[
                (
                    "Adam Smith".to_string(),
                    "Alpha FC".to_string(),
                    "Beta FC".to_string(),
                    "player-1".to_string(),
                    "team-1".to_string(),
                    "team-2".to_string(),
                    1_800_000,
                ),
                (
                    "Bruno Costa".to_string(),
                    "Gamma FC".to_string(),
                    "Delta FC".to_string(),
                    "player-2".to_string(),
                    "team-3".to_string(),
                    "team-4".to_string(),
                    850_000,
                ),
            ],
            "2026-08-03",
        );

        assert_eq!(article.category, NewsCategory::TransferRoundup);
        assert_eq!(article.headline, "");
        assert_eq!(article.body, "");
        assert_eq!(article.source, "");
        assert_eq!(
            article.headline_key.as_deref(),
            Some("be.news.transferRoundup.headline")
        );
        assert_eq!(
            article.body_key.as_deref(),
            Some("be.news.transferRoundup.body")
        );
        assert_eq!(
            article.source_key.as_deref(),
            Some("be.source.transferIntelligence")
        );
        assert_eq!(
            article.i18n_params.get("weekStart"),
            Some(&"2026-08-03".to_string())
        );
        assert_eq!(
            article.i18n_params.get("transferCount"),
            Some(&"2".to_string())
        );
        assert!(
            article
                .i18n_params
                .get("deals")
                .is_some_and(|deals| deals.contains("Adam Smith: Alpha FC -> Beta FC (€1.8M)"))
        );
        assert!(
            article
                .i18n_params
                .get("dealsData")
                .is_some_and(|deals| deals.contains("\"fromTeam\":\"Alpha FC\""))
        );
        assert_eq!(
            article.player_ids,
            vec!["player-1".to_string(), "player-2".to_string()]
        );
        assert_eq!(
            article.team_ids,
            vec![
                "team-1".to_string(),
                "team-2".to_string(),
                "team-3".to_string(),
                "team-4".to_string()
            ]
        );
    }

    #[test]
    fn injury_news_article_sets_expected_fields() {
        use super::injury_news_article;
        let article = injury_news_article(
            "injury_player2_2026-08-10",
            "player-2",
            "Bruno Costa",
            "team-2",
            "Beta FC",
            14,
            "2026-08-10",
        );

        assert_eq!(article.id, "injury_player2_2026-08-10");
        assert_eq!(article.category, NewsCategory::InjuryNews);
        assert_eq!(article.team_ids, vec!["team-2".to_string()]);
        assert_eq!(article.player_ids, vec!["player-2".to_string()]);
        assert_eq!(article.headline, "");
        assert_eq!(article.body, "");
        assert_eq!(article.source, "");
        assert!(
            article
                .headline_key
                .as_deref()
                .unwrap()
                .starts_with("be.news.injuryNews.headline")
        );
        assert!(
            article
                .body_key
                .as_deref()
                .unwrap()
                .starts_with("be.news.injuryNews.body")
        );
        assert!(
            [
                "be.source.leagueWire",
                "be.source.footballHerald",
                "be.source.matchDayPress"
            ]
            .contains(&article.source_key.as_deref().unwrap())
        );
        assert_eq!(
            article.i18n_params.get("player").map(|s| s.as_str()),
            Some("Bruno Costa")
        );
        assert_eq!(
            article.i18n_params.get("team").map(|s| s.as_str()),
            Some("Beta FC")
        );
        // 14 days ≈ 2 weeks → long injury selects Weeks body variant
        assert!(article.body_key.as_deref().unwrap().ends_with("Weeks"));
        assert_eq!(
            article.i18n_params.get("weeksOut").map(|s| s.as_str()),
            Some("2")
        );
    }

    #[test]
    fn injury_news_article_short_injury_uses_days() {
        use super::injury_news_article;
        let article = injury_news_article(
            "injury_test_short",
            "player-3",
            "Carlos Diaz",
            "team-3",
            "Gamma FC",
            5,
            "2026-09-01",
        );
        // Short injury selects Days body variant and never picks headline2
        assert!(article.body_key.as_deref().unwrap().ends_with("Days"));
        assert_eq!(
            article.i18n_params.get("daysOut").map(|s| s.as_str()),
            Some("5")
        );
        assert_ne!(
            article.headline_key.as_deref().unwrap(),
            "be.news.injuryNews.headline2"
        );
    }
}
