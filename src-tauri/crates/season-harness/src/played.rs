//! Competition editions and the club matches a run has played.

use std::collections::HashSet;

use domain::league::{CompetitionType, Fixture, FixtureCompetition, League, StandingEntry};
use ofm_core::end_of_season::{is_league_complete, season_has_started};
use ofm_core::game::Game;

/// The archive keeps the participants and table of the old season, but no competition kind.
#[derive(Clone, Copy)]
pub struct Edition<'a> {
    pub id: &'a str,
    pub season: u32,
    pub participant_ids: &'a [String],
    pub fixtures: &'a [Fixture],
    pub standings: &'a [StandingEntry],
    kind: Option<&'a CompetitionType>,
    current: Option<&'a League>,
}

impl<'a> From<&'a League> for Edition<'a> {
    fn from(league: &'a League) -> Self {
        Self {
            id: &league.id,
            season: league.season,
            participant_ids: &league.participant_ids,
            fixtures: &league.fixtures,
            standings: &league.standings,
            kind: Some(&league.kind),
            current: Some(league),
        }
    }
}

impl Edition<'_> {
    pub fn is_league(&self) -> bool {
        match self.kind {
            Some(kind) => *kind == CompetitionType::League,
            None => self
                .fixtures
                .iter()
                .any(Fixture::counts_for_league_standings),
        }
    }

    pub fn is_national(&self) -> bool {
        match self.kind {
            Some(kind) => *kind == CompetitionType::InternationalNation,
            None => self
                .fixtures
                .iter()
                .any(|fixture| fixture.competition == FixtureCompetition::InternationalNation),
        }
    }

    pub fn has_started(&self) -> bool {
        self.current.is_none_or(season_has_started)
    }

    pub fn is_finished_league(&self) -> bool {
        self.is_league() && self.current.is_none_or(is_league_complete)
    }
}

/// One copy per competition and season. The frozen record wins during the handoff to a new season.
pub fn editions(game: &Game) -> impl Iterator<Item = Edition<'_>> {
    let archived: HashSet<_> = game
        .edition_archive
        .iter()
        .map(|edition| (edition.competition_id.as_str(), edition.season))
        .collect();
    let running = game
        .competitions
        .iter()
        .filter(move |league| !archived.contains(&(league.id.as_str(), league.season)))
        .map(Edition::from);
    let finished = game.edition_archive.iter().map(move |edition| Edition {
        id: &edition.competition_id,
        season: edition.season,
        participant_ids: &edition.participant_ids,
        fixtures: &edition.fixtures,
        standings: &edition.standings,
        kind: game
            .competition_by_id(&edition.competition_id)
            .map(|league| &league.kind),
        current: None,
    });
    let mut seen = HashSet::new();
    running
        .chain(finished)
        .filter(move |edition| seen.insert((edition.id, edition.season)))
}

/// Fixture ids may recur when a competition starts a new season.
#[derive(Default)]
pub struct SeenMatches(HashSet<(String, u32, String)>);

impl SeenMatches {
    pub fn first_read(&mut self, edition: &Edition<'_>, fixture: &Fixture) -> bool {
        self.0
            .insert((edition.id.to_owned(), edition.season, fixture.id.clone()))
    }
}

/// Hands out each club match of a run once. A league is renewed on the day it ends, so when the
/// manager's own season ends most leagues have their matches in the archive of finished seasons and
/// an empty calendar in their place. Reading the competitions alone misses all of those.
#[derive(Default)]
pub struct PlayedMatches {
    seen: SeenMatches,
}

impl PlayedMatches {
    /// The matches played since the last call. Those from before the career are left out: they were
    /// played as it began, before the run.
    pub fn since_last<'a>(&mut self, game: &'a Game) -> Vec<&'a Fixture> {
        let opening = game.clock.start_date.day().to_iso();
        editions(game)
            .filter(|edition| !edition.is_national())
            .flat_map(|edition| {
                edition
                    .fixtures
                    .iter()
                    .map(move |fixture| (edition, fixture))
            })
            .filter(|(_, fixture)| fixture.date >= opening && fixture.result.is_some())
            .filter(|(edition, fixture)| self.seen.first_read(edition, fixture))
            .map(|(_, fixture)| fixture)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use domain::edition_archive::CompletedEdition;
    use domain::league::MatchResult;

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

    fn renewed_league() -> Game {
        let clock = ofm_core::clock::GameClock::new("2026-01-01T00:00:00Z".parse().unwrap());
        let manager = domain::manager::Manager::new(
            "manager".into(),
            "A".into(),
            "B".into(),
            "1980-01-01".into(),
            "ENG".into(),
        );
        let mut game = Game::new(clock, manager, vec![], vec![], vec![], vec![]);
        game.competitions = vec![league("division", vec![played("first", "2027-01-01")])];
        game.edition_archive.push(CompletedEdition {
            competition_id: "division".into(),
            season: 2026,
            completed_on: "2026-06-01".into(),
            champion_id: "alpha".into(),
            participant_ids: vec!["alpha".into(), "beta".into()],
            standings: vec![],
            groups: vec![],
            knockout_rounds: vec![],
            fixtures: vec![played("first", "2026-06-01")],
        });
        game
    }

    /// Given a league that reused a fixture id after renewal
    /// When both seasons are read at two rollovers
    /// Then each season contributes its own result once.
    #[test]
    fn a_reused_fixture_id_counts_once_in_each_edition() {
        let game = renewed_league();
        let mut matches = PlayedMatches::default();
        let mut dates: Vec<_> = matches
            .since_last(&game)
            .into_iter()
            .map(|fixture| fixture.date.as_str())
            .collect();
        dates.sort_unstable();
        assert_eq!(dates, ["2026-06-01", "2027-01-01"]);
        assert!(matches.since_last(&game).is_empty());
    }

    /// Given a finished edition still in the live slot with a stale list of fixtures
    /// When its matches are read
    /// Then only the frozen result counts.
    #[test]
    fn the_archive_settles_an_edition_that_is_still_current() {
        let mut game = renewed_league();
        game.competitions[0].season = 2026;
        game.competitions[0].fixtures[0].id = "stale".into();

        let matches = PlayedMatches::default().since_last(&game);

        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].date, "2026-06-01");
    }

    /// Given a league renewed on the day it ended, another still going, and a national team match
    /// When the played matches are asked for, and again after one more match
    /// Then the club matches of both come once, the archived ones too, without those to come and
    ///      those from before the career; and then only the new one
    #[test]
    fn each_club_match_of_a_run_comes_once_even_after_its_league_was_renewed() {
        let mut game = WorldSpec::gate(1).build().expect("the world builds");
        let opening = game.clock.start_date.day().to_iso();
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
