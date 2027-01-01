//! The club matches a run has played.

use std::collections::HashSet;

use domain::date::Moment;
use domain::league::{CompetitionType, Fixture};
use ofm_core::game::Game;

/// Hands out each club match of a run once. A league is renewed on the day it ends, so when the
/// manager's own season ends most leagues have their matches in the archive of finished seasons and
/// an empty calendar in their place. Reading the competitions alone misses all of those.
#[derive(Default)]
pub struct PlayedMatches {
    seen: HashSet<String>,
}

impl PlayedMatches {
    /// The matches played since the last call. Those from before the career are left out: they were
    /// played as it began, before the run.
    pub fn since_last<'a>(&mut self, game: &'a Game) -> Vec<&'a Fixture> {
        let opening = Moment::from(game.clock.start_date).day().to_iso();
        let of_nations: HashSet<&str> = game
            .competitions
            .iter()
            .filter(|competition| competition.kind == CompetitionType::InternationalNation)
            .map(|competition| competition.id.as_str())
            .collect();
        let running = game
            .competitions
            .iter()
            .map(|competition| (competition.id.as_str(), &competition.fixtures));
        let finished = game
            .edition_archive
            .iter()
            .map(|edition| (edition.competition_id.as_str(), &edition.fixtures));
        running
            .chain(finished)
            .filter(|(competition, _)| !of_nations.contains(competition))
            .flat_map(|(_, fixtures)| fixtures)
            .filter(|fixture| fixture.date >= opening && fixture.result.is_some())
            .filter(|fixture| self.seen.insert(fixture.id.clone()))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use domain::edition_archive::CompletedEdition;
    use domain::league::{League, MatchResult};

    use super::*;
    use crate::worlds::WorldSpec;

    fn played(id: &str, date: &str) -> Fixture {
        Fixture {
            id: id.to_string(),
            date: date.to_string(),
            result: Some(MatchResult::default()),
            ..Default::default()
        }
    }

    fn league(id: &str, fixtures: Vec<Fixture>) -> League {
        let mut league = League::new(id.to_string(), id.to_string(), 2027, &[]);
        league.fixtures = fixtures;
        league
    }

    /// Given a league renewed on the day it ended, another still going, and a national team match
    /// When the played matches are asked for, and again after one more match
    /// Then the club matches of both come once, the archived ones too, without those to come and
    ///      those from before the career; and then only the new one
    #[test]
    fn each_club_match_of_a_run_comes_once_even_after_its_league_was_renewed() {
        let mut game = WorldSpec::gate(1).build().expect("the world builds");
        let opening = Moment::from(game.clock.start_date).day().to_iso();
        let to_come = Fixture {
            result: None,
            ..played("to-come", "2099-01-02")
        };
        let mut nations = league("nations", vec![played("nations", "2099-01-01")]);
        nations.kind = CompetitionType::InternationalNation;
        game.competitions = vec![
            league("renewed", vec![]),
            league("going", vec![played("going", &opening), to_come]),
            nations,
        ];
        game.edition_archive = Default::default();
        game.edition_archive.push(CompletedEdition {
            competition_id: "renewed".to_string(),
            season: 2026,
            completed_on: "2099-01-01".to_string(),
            champion_id: String::new(),
            participant_ids: vec![],
            standings: vec![],
            groups: vec![],
            knockout_rounds: vec![],
            fixtures: vec![
                played("before-the-career", "1999-01-01"),
                played("archived", "2099-01-01"),
            ],
        });
        let mut matches = PlayedMatches::default();
        let mut ids = |game: &Game| -> Vec<String> {
            let new = matches.since_last(game);
            new.iter().map(|fixture| fixture.id.clone()).collect()
        };

        let first = ids(&game);
        game.competitions[1].fixtures[1].result = Some(MatchResult::default());
        let second = ids(&game);

        assert_eq!(first, ["going", "archived"]);
        assert_eq!(second, ["to-come"]);
    }
}
