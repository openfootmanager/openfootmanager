//! Which match a press conference's article is about.
//!
//! The article is the only record that a club has spoken about a match, and a club speaks about each
//! one once (#1656). So an article outlives the season's news for as long as its match is in the
//! game: anything that deletes news must keep those `is_about_a_match_in` names.

use domain::league::{Fixture, League};
use domain::news::NewsArticle;

const ID_PREFIX: &str = "press_conf_";

/// The id of the article about `team_id`'s conference after `fixture`. The club is in it because a
/// manager who moves to the club they last played speaks for another squad.
pub fn article_id(team_id: &str, fixture: &Fixture) -> String {
    format!("{ID_PREFIX}{team_id}_{}", fixture.id)
}

/// Whether `article` reports `team_id`'s conference about `fixture`.
///
/// Until #1656 the id was the day's date and named no match. Such an article counts when it is not
/// older than the match, since the conference was about the latest match of its day.
pub fn is_about(article: &NewsArticle, team_id: &str, fixture: &Fixture) -> bool {
    let Some(subject) = article.id.strip_prefix(ID_PREFIX) else {
        return false;
    };
    if subject == article.date {
        return article.date >= fixture.date && article.team_ids.iter().any(|id| id == team_id);
    }
    subject
        .strip_prefix(team_id)
        .and_then(|rest| rest.strip_prefix('_'))
        == Some(fixture.id.as_str())
}

/// Whether `article` is about a match either club has played in one of `competitions`.
pub(crate) fn is_about_a_match_in<'a>(
    article: &NewsArticle,
    competitions: impl IntoIterator<Item = &'a League>,
) -> bool {
    article.id.starts_with(ID_PREFIX)
        && competitions
            .into_iter()
            .flat_map(|competition| &competition.fixtures)
            .filter(|fixture| fixture.result.is_some())
            .any(|fixture| {
                is_about(article, &fixture.home_team_id, fixture)
                    || is_about(article, &fixture.away_team_id, fixture)
            })
}
