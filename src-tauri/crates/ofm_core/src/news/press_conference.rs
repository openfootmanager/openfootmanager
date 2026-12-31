//! Which match a press conference's article is about.
//!
//! The article is the only record that a club has spoken about a match, and a club speaks about each
//! one once (#1656). So an article outlives the season's news for as long as its match is in the
//! game: anything that deletes news must keep those that [`is_about_a_kept_match`] names.

use std::collections::HashSet;
use std::ops::RangeInclusive;

use crate::game::Game;
use domain::league::{Fixture, League, MatchResult};
use domain::news::NewsArticle;

/// The squad and individual morale effects of a recognised press answer.
#[derive(Clone)]
pub struct PressReaction {
    squad: Option<RangeInclusive<i16>>,
    player: RangeInclusive<i16>,
}

impl PressReaction {
    const ANSWERS: &[(&[&str], Self)] = &[
        (
            &[
                "humble",
                "fair",
                "positive",
                "focused",
                "grateful",
                "patience",
                "appreciate",
                "understand",
            ],
            Self::new(Some(1..=3), 0..=3),
        ),
        (
            &["confident", "ambitious", "shared"],
            Self::new(Some(2..=5), 0..=3),
        ),
        (&["defiant", "frustrated"], Self::new(Some(-2..=2), 0..=3)),
        (&["curt", "evasive"], Self::new(Some(-3..=0), 0..=3)),
        (
            &["accept", "detailed", "apologize"],
            Self::new(Some(0..=2), 0..=3),
        ),
        (&["deflect"], Self::new(Some(-1..=1), -2..=1)),
        (&["praise"], Self::new(Some(3..=6), 4..=8)),
        (&["demanding"], Self::new(Some(-2..=3), -3..=4)),
        (&["brief"], Self::new(None, 0..=3)),
    ];

    const fn new(squad: Option<RangeInclusive<i16>>, player: RangeInclusive<i16>) -> Self {
        Self { squad, player }
    }

    /// Advertise these exact spellings to callers submitting conference answers.
    pub fn response_ids() -> impl Iterator<Item = &'static str> {
        Self::ANSWERS
            .iter()
            .flat_map(|(ids, _)| ids.iter().copied())
    }

    /// Resolve every response ID before applying any effects so one unknown answer
    /// can still cancel the whole conference.
    pub fn for_answer(response_id: &str) -> Result<Self, &'static str> {
        Self::ANSWERS
            .iter()
            .find(|(ids, _)| ids.contains(&response_id))
            .map(|(_, reaction)| reaction.clone())
            .ok_or("be.error.liveMatch.unknownPressAnswer")
    }

    /// `brief` gives zero without a draw, preserving the seeded sequence for later
    /// answers and the article.
    pub fn squad_change(&self, rng: &mut impl rand::Rng) -> i16 {
        use rand::RngExt;
        self.squad
            .clone()
            .map_or(0, |range| rng.random_range(range))
    }

    /// After `squad_change`, draw this extra change only for a named player in a
    /// `player_focus` question.
    pub fn player_change(&self, rng: &mut impl rand::Rng) -> i16 {
        use rand::RngExt;
        rng.random_range(self.player.clone())
    }
}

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
/// competition that is not `closing`.
pub(crate) fn is_about_a_kept_match(
    game: &Game,
    article: &NewsArticle,
    closing: &HashSet<String>,
) -> bool {
    article.team_ids.iter().any(|team_id| {
        match_spoken_about(game, article, team_id)
            .is_some_and(|(competition, _)| !closing.contains(&competition.id))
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

#[cfg(test)]
mod tests {
    use super::PressReaction;

    /// Given every press answer, when its reaction is resolved, then the squad and
    /// named player each have their own exact morale bounds, including no squad draw for brief.
    #[test]
    fn each_press_answer_keeps_its_squad_and_player_morale_ranges() {
        let expected = [
            ("accept", Some(0..=2), 0..=3),
            ("ambitious", Some(2..=5), 0..=3),
            ("apologize", Some(0..=2), 0..=3),
            ("appreciate", Some(1..=3), 0..=3),
            ("brief", None, 0..=3),
            ("confident", Some(2..=5), 0..=3),
            ("curt", Some(-3..=0), 0..=3),
            ("defiant", Some(-2..=2), 0..=3),
            ("deflect", Some(-1..=1), -2..=1),
            ("demanding", Some(-2..=3), -3..=4),
            ("detailed", Some(0..=2), 0..=3),
            ("evasive", Some(-3..=0), 0..=3),
            ("fair", Some(1..=3), 0..=3),
            ("focused", Some(1..=3), 0..=3),
            ("frustrated", Some(-2..=2), 0..=3),
            ("grateful", Some(1..=3), 0..=3),
            ("humble", Some(1..=3), 0..=3),
            ("patience", Some(1..=3), 0..=3),
            ("positive", Some(1..=3), 0..=3),
            ("praise", Some(3..=6), 4..=8),
            ("shared", Some(2..=5), 0..=3),
            ("understand", Some(1..=3), 0..=3),
        ];
        assert_eq!(PressReaction::response_ids().count(), expected.len());
        for (id, squad, player) in expected {
            let reaction = PressReaction::for_answer(id).unwrap();
            assert_eq!(reaction.squad, squad, "squad morale for {id}");
            assert_eq!(reaction.player, player, "player morale for {id}");
        }
    }
}
