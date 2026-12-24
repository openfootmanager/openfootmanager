//! Which match a press conference's article is about.
//!
//! The article is the only record that a club has spoken about a match, and a club speaks about each
//! one once (#1656). So an article outlives the season's news for as long as its match is in the
//! game: anything that deletes news must keep those that [`is_about_a_kept_match`] names.

use crate::end_of_season::is_regenerated_at_rollover;
use crate::game::Game;
use domain::league::{Fixture, League, MatchResult};
use domain::news::NewsArticle;

const ID_PREFIX: &str = "press_conf_";

/// The id of the article about `team_id`'s conference after `fixture`. The club is in it because a
/// manager who moves to the club they last played speaks for another squad.
pub fn article_id(team_id: &str, fixture: &Fixture) -> String {
    format!("{ID_PREFIX}{team_id}_{}", fixture.id)
}

/// The scoreline an article carries as its `result`: "Home FC 2 - 1 Away FC".
pub fn result_line(game: &Game, fixture: &Fixture, played: &MatchResult) -> String {
    format!(
        "{} {} - {} {}",
        game.team_name_or_id(&fixture.home_team_id),
        played.home_goals,
        played.away_goals,
        game.team_name_or_id(&fixture.away_team_id)
    )
}

/// Whether `team_id` has already held a conference about `fixture`.
pub fn is_already_held(game: &Game, team_id: &str, fixture: &Fixture) -> bool {
    game.news.iter().any(|article| {
        match_spoken_about(game, article, team_id).is_some_and(|(_, about)| about.id == fixture.id)
    })
}

/// Whether `article` is about a match that the season rollover leaves in the game: one of a
/// competition with matches still to play.
pub(crate) fn is_about_a_kept_match(game: &Game, article: &NewsArticle) -> bool {
    article.team_ids.iter().any(|team_id| {
        match_spoken_about(game, article, team_id)
            .is_some_and(|(competition, _)| !is_regenerated_at_rollover(competition))
    })
}

/// The match `article` reports `team_id`'s conference about, with its competition; `None` when it
/// is no conference of theirs, its match is gone or it cannot be told which match it was.
fn match_spoken_about<'a>(
    game: &'a Game,
    article: &NewsArticle,
    team_id: &str,
) -> Option<(&'a League, &'a Fixture)> {
    let subject = article.id.strip_prefix(ID_PREFIX)?;
    let mut played = game.competitions.iter().flat_map(|competition| {
        competition
            .fixtures
            .iter()
            .filter(|fixture| fixture.result.is_some())
            .filter(|fixture| fixture.home_team_id == team_id || fixture.away_team_id == team_id)
            .map(move |fixture| (competition, fixture))
    });
    if subject != article.date {
        let fixture_id = subject.strip_prefix(team_id)?.strip_prefix('_')?;
        return played.find(|(_, fixture)| fixture.id == fixture_id);
    }
    if !article.team_ids.iter().any(|id| id == team_id) {
        return None;
    }
    match_of_the_day(game, article, played.collect())
}

/// The match an article from before #1656 is about. Its id is its day and names no match, and a
/// conference was about the latest match then: one of that day, or before that day's kick-off the
/// one before it. The scoreline tells them apart. When both ended alike it cannot, and a conference
/// the club may not have held is better allowed than refused.
fn match_of_the_day<'a>(
    game: &Game,
    article: &NewsArticle,
    played: Vec<(&'a League, &'a Fixture)>,
) -> Option<(&'a League, &'a Fixture)> {
    let result = article.i18n_params.get("result")?;
    let day_before = played
        .iter()
        .map(|(_, fixture)| fixture.date.as_str())
        .filter(|date| *date < article.date.as_str())
        .max();
    let mut candidates = played.iter().filter(|(_, fixture)| {
        (fixture.date == article.date || Some(fixture.date.as_str()) == day_before)
            && fixture
                .result
                .as_ref()
                .is_some_and(|played| result_line(game, fixture, played) == *result)
    });
    match (candidates.next(), candidates.next()) {
        (Some(only), None) => Some(*only),
        _ => None,
    }
}
