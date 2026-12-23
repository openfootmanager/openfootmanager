//! A press conference, held by the screen's command and by the MCP tool.
//!
//! Both used to apply one their own way, and the MCP copy drifted: fixed morale steps where the
//! screen draws from a range, one headline where the screen has two, and only the first quote kept.
//! There is one rule now. Its draws come from the career's seed, so the same answers on the same
//! day of the same career do the same thing whoever gives them.

use std::collections::HashMap;

use ofm_core::morale::apply_morale_change;
use rand::{Rng, RngExt};
use serde::{Deserialize, Serialize};

use ofm_core::game::Game;
use ofm_core::state::{Career, StateManager};

/// One answer the manager gave. The screen also sends the question's text and the answer's tone,
/// which nothing here reads.
#[derive(Debug, Deserialize)]
pub struct PressConferenceAnswer {
    pub question_id: String,
    pub response_id: String,
    pub response_text: String,
    #[serde(default)]
    pub response_text_key: String,
    #[serde(default)]
    pub response_text_params: HashMap<String, String>,
    /// The player the question was about; empty when it named none.
    #[serde(default)]
    pub player_id: String,
}

#[derive(Debug, Serialize)]
struct LocalizedPressQuote {
    #[serde(skip_serializing_if = "String::is_empty")]
    key: String,
    fallback: String,
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    params: HashMap<String, String>,
}

/// What a press conference did, and the match it was about.
#[derive(Debug)]
#[cfg_attr(
    not(feature = "mcp"),
    expect(
        dead_code,
        reason = "only the MCP tool reports who moved and the match; owner=#592"
    )
)]
pub struct PressConferenceOutcome {
    /// The change asked of the whole squad. Morale is clamped, so it may not all have landed.
    pub morale_delta: i16,
    /// How many of the squad ended on a different morale.
    pub squad_players_moved: usize,
    pub squad_size: usize,
    pub home_team_name: String,
    pub away_team_name: String,
    pub home_score: u8,
    pub away_score: u8,
}

/// Holds a press conference in the career `career` names, and reads `project` from the game it
/// left, under one lock; refused if another career is active.
pub fn hold_press_conference<R>(
    state: &StateManager,
    career: Career,
    answers: &[PressConferenceAnswer],
    project: impl FnOnce(&Game, PressConferenceOutcome) -> R,
) -> Result<R, String> {
    state.update_game_for(career, |game| {
        let outcome = apply_press_conference(game, answers)?;
        Ok(project(game, outcome))
    })?
}

/// Applies a press conference to the game: individual morale, squad morale, and the news article.
///
/// Every failure is resolved before the first mutation. `update_game` cannot roll back a closure
/// that returns `Err`, so a check placed after a morale change would leave the squad's mood moved
/// with no article to explain it.
pub fn apply_press_conference(
    game: &mut Game,
    answers: &[PressConferenceAnswer],
) -> Result<PressConferenceOutcome, String> {
    // One conference per game day. See `todays_article_id` for what a second one costs.
    let (article_id, already_held) = todays_article_id(game);
    if already_held {
        return Err("be.error.liveMatch.pressConferenceAlreadyHeld".to_string());
    }

    // Who is speaking, and about which match, both come from the game. When the caller sent them,
    // the article reported whatever it was handed: a result that never happened, or a club the
    // manager does not manage.
    let user_team_id = game
        .manager
        .team_id
        .clone()
        .ok_or("be.error.noTeamAssigned")?;

    // Every named player must be one the user actually manages, checked before anything moves.
    if names_player_outside_squad(game, &user_team_id, answers) {
        return Err("be.error.playerNotInSquad".to_string());
    }

    let (home_team_id, away_team_id, home_score, away_score) =
        last_completed_match(game, &user_team_id).ok_or("be.error.liveMatch.noCompletedMatch")?;

    // Past this point nothing returns `Err` (see the note above).
    let home_team_name = game.team_name_or_id(&home_team_id);
    let away_team_name = game.team_name_or_id(&away_team_id);
    let squad_before: Vec<(usize, u8)> = game
        .players
        .iter()
        .enumerate()
        .filter(|(_, player)| player.team_id.as_deref() == Some(&user_team_id))
        .map(|(index, player)| (index, player.morale))
        .collect();

    let mut rng = game.rng_today("press-conference");
    let morale_delta = apply_morale_effects(game, &user_team_id, answers, &mut rng);
    let result = format!("{home_team_name} {home_score} - {away_score} {away_team_name}");
    let article = conference_article(game, article_id, user_team_id, result, answers, &mut rng);
    game.news.push(article);

    Ok(PressConferenceOutcome {
        morale_delta,
        squad_players_moved: squad_before
            .iter()
            .filter(|(index, before)| game.players[*index].morale != *before)
            .count(),
        squad_size: squad_before.len(),
        home_team_name,
        away_team_name,
        home_score,
        away_score,
    })
}

/// Moves the players the answers name, then the whole squad; returns the squad's change.
fn apply_morale_effects(
    game: &mut Game,
    user_team_id: &str,
    answers: &[PressConferenceAnswer],
    rng: &mut impl Rng,
) -> i16 {
    let mut morale_delta: i16 = 0;
    for answer in answers {
        let response = answer.response_id.as_str();
        // Saturating: this runs with the game mutex held, and an overflow panic on an absurdly
        // long list would poison it.
        morale_delta = morale_delta.saturating_add(squad_morale_draw(response, rng));

        if answer.question_id == "player_focus" && !answer.player_id.is_empty() {
            let player_delta = named_player_morale_draw(response, rng);
            if let Some(player) = game
                .players
                .iter_mut()
                .find(|player| player.id == answer.player_id)
            {
                player.morale = apply_morale_change(player.morale, player_delta);
            }
        }
    }

    let morale_delta = morale_delta.clamp(-8, 8);
    if morale_delta != 0 {
        for player in game.players.iter_mut() {
            if player.team_id.as_deref() == Some(user_team_id) {
                player.morale = apply_morale_change(player.morale, morale_delta);
            }
        }
    }
    morale_delta
}

/// What a response does to the whole squad, by its stable identifier.
fn squad_morale_draw(response_id: &str, rng: &mut impl Rng) -> i16 {
    match response_id {
        "humble" | "fair" | "positive" | "focused" | "grateful" | "patience" | "appreciate"
        | "understand" => rng.random_range(1..=3),
        "confident" | "ambitious" | "shared" => rng.random_range(2..=5),
        "defiant" | "frustrated" => rng.random_range(-2..=2),
        "curt" | "evasive" => rng.random_range(-3..=0),
        "accept" | "detailed" | "apologize" => rng.random_range(0..=2),
        "deflect" => rng.random_range(-1..=1),
        "praise" => rng.random_range(3..=6),
        "demanding" => rng.random_range(-2..=3),
        _ => 0,
    }
}

/// What a response to a question about one player does to that player, besides the squad's change.
fn named_player_morale_draw(response_id: &str, rng: &mut impl Rng) -> i16 {
    match response_id {
        "praise" => rng.random_range(4..=8),
        "demanding" => rng.random_range(-3..=4),
        "deflect" => rng.random_range(-2..=1),
        _ => rng.random_range(0..=3),
    }
}

/// The news article the conference files.
fn conference_article(
    game: &Game,
    article_id: String,
    user_team_id: String,
    result: String,
    answers: &[PressConferenceAnswer],
    rng: &mut impl Rng,
) -> domain::news::NewsArticle {
    let quotes: Vec<LocalizedPressQuote> = answers
        .iter()
        .filter(|answer| !answer.response_text.is_empty())
        .map(|answer| LocalizedPressQuote {
            key: answer.response_text_key.clone(),
            fallback: answer.response_text.clone(),
            params: answer.response_text_params.clone(),
        })
        .collect();
    let mentioned_player_ids = answers
        .iter()
        .filter(|answer| !answer.player_id.is_empty())
        .map(|answer| answer.player_id.clone())
        .collect();

    let headline_key = if quotes.is_empty() {
        "be.news.pressConference.headlinePostMatch"
    } else if rng.random::<bool>() {
        "be.news.pressConference.headlineManagerQuote"
    } else {
        "be.news.pressConference.headlinePressConf"
    };
    let body_key = match quotes.len() {
        0 => "be.news.pressConference.bodyNone",
        1 => "be.news.pressConference.bodySingle",
        _ => "be.news.pressConference.bodyMultiple",
    };

    let mut i18n_params = HashMap::new();
    i18n_params.insert("team".to_string(), game.team_name_or_id(&user_team_id));
    i18n_params.insert("result".to_string(), result);
    if let Some(first) = quotes.first() {
        i18n_params.insert(
            "quote".to_string(),
            first.fallback.trim_matches('"').to_string(),
        );
        if let Ok(quotes_data) = serde_json::to_string(&quotes) {
            i18n_params.insert("quotesData".to_string(), quotes_data);
        }
    }

    domain::news::NewsArticle::new(
        article_id,
        String::new(),
        String::new(),
        String::new(),
        game.clock.current_date.format("%Y-%m-%d").to_string(),
        domain::news::NewsCategory::MatchReport,
    )
    .with_teams(vec![user_team_id])
    .with_players(mentioned_player_ids)
    .with_i18n(headline_key, body_key, "be.source.sportsDaily", i18n_params)
}

/// The match a press conference held today is about: the most recent fixture that has a result,
/// involving the team, across every competition it plays in.
///
/// Reading `game.league` instead would silently report the last *league* match after a cup tie:
/// that field mirrors one competition, and `Game` says so itself — "the legacy `league` mirror
/// misses cups and isn't reliable" (`game.rs`).
///
/// The filter is the result, not `FixtureStatus::Completed`, and deliberately so. A fixture
/// carrying a `MatchResult` has by definition been played, whereas the status is a workflow marker
/// that `league_repo::parse_fixture_status` defaults to `Scheduled` for any value it does not
/// recognise — so a status filter could hide a match that really was played. The two cannot
/// disagree in practice anyway: every write of `result` sets the status first (`turn/post_match.rs`,
/// `catchup.rs`), and `InProgress` is never assigned outside tests.
///
/// Returns `(home_team_id, away_team_id, home_goals, away_goals)`, owned so the caller can go on to
/// borrow `game` mutably.
fn last_completed_match(game: &Game, team_id: &str) -> Option<(String, String, u8, u8)> {
    let fixture = game
        .competitions
        .iter()
        .flat_map(|competition| competition.fixtures.iter())
        .filter(|f| f.result.is_some() && (f.home_team_id == team_id || f.away_team_id == team_id))
        .max_by(|a, b| a.date.cmp(&b.date))?;
    let result = fixture
        .result
        .as_ref()
        .expect("filtered to fixtures with a result");
    Some((
        fixture.home_team_id.clone(),
        fixture.away_team_id.clone(),
        result.home_goals,
        result.away_goals,
    ))
}

/// Whether an answer names a player who is not in the team's squad.
///
/// A named player is found among the whole world's, so without this an opposition striker could be
/// praised into a better mood. The UI only ever offers the user's own squad; this is the backend
/// saying so too. An empty id names nobody.
fn names_player_outside_squad(
    game: &Game,
    team_id: &str,
    answers: &[PressConferenceAnswer],
) -> bool {
    let squad: std::collections::HashSet<&str> = game
        .players
        .iter()
        .filter(|player| player.team_id.as_deref() == Some(team_id))
        .map(|player| player.id.as_str())
        .collect();
    answers
        .iter()
        .map(|answer| answer.player_id.as_str())
        .any(|id| !id.is_empty() && !squad.contains(id))
}

/// The id the conference's news article will carry, and whether one already exists.
///
/// The id is derived from the date alone, so a second conference on the same day files an article
/// sharing the first one's id — the id the news list keys on and selects by, which makes the later
/// article unreachable — and re-applies the whole squad delta, walking every player towards maximum
/// morale. This is the guard every other generator of a date-derived article id already uses; see
/// `turn/news.rs`.
fn todays_article_id(game: &Game) -> (String, bool) {
    let article_id = format!("press_conf_{}", game.clock.current_date.format("%Y-%m-%d"));
    let already_held = game.news.iter().any(|article| article.id == article_id);
    (article_id, already_held)
}
