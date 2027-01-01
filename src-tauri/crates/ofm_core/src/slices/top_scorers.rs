//! The leading scorers of a competition, in the order every screen shows them.

use std::collections::{BTreeMap, HashMap};

use domain::league::Fixture;
use domain::stats::StatsState;
use serde::Serialize;
use ts_rs::TS;

use crate::scoring_order::{ScoringRecord, by_goals};
use crate::slices::player_names::PlayerNameEntry;

const SCORERS_LISTED: usize = 10;

/// A player and his goals in one competition's season.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
pub struct TopScorer {
    pub player_id: String,
    pub goals: u32,
}

/// One season of a competition.
pub(super) struct Edition<'a> {
    pub season: u32,
    pub fixtures: &'a [Fixture],
}

#[derive(Default)]
struct Tally {
    goals: u32,
    assists: u32,
    minutes_played: u32,
}

/// The leading scorers of each of `editions`, the best first (`scoring_order::by_goals`). A scorer
/// `names` does not have cannot be shown, so he is left out.
///
/// The goals are the results' own. The assists and minutes are those `history` has of the same
/// matches, and it has none of national teams' matches or of those played before it was kept: such
/// scorers have no assists and unknown minutes, and two of them go by name. The history is read once
/// for all the editions.
pub(super) fn top_scorers(
    editions: &[Edition<'_>],
    names: &BTreeMap<String, PlayerNameEntry>,
    history: &StatsState,
) -> Vec<Vec<TopScorer>> {
    let mut tallies: Vec<HashMap<&str, Tally>> = Vec::with_capacity(editions.len());
    let mut edition_of_match = HashMap::new();
    for (index, edition) in editions.iter().enumerate() {
        let mut scorers: HashMap<&str, Tally> = HashMap::new();
        for fixture in edition.fixtures.iter().filter(|f| f.is_competitive()) {
            let Some(result) = &fixture.result else {
                continue;
            };
            edition_of_match.insert((fixture.id.as_str(), edition.season), index);
            for goal in result.home_scorers.iter().chain(&result.away_scorers) {
                scorers.entry(&goal.player_id).or_default().goals += 1;
            }
        }
        tallies.push(scorers);
    }

    let played = history.player_matches_in(|fixture_id, season| {
        edition_of_match.get(&(fixture_id, season)).copied()
    });
    for (index, record) in played {
        if let Some(tally) = tallies[index].get_mut(record.player_id) {
            tally.assists += u32::from(record.assists);
            tally.minutes_played += u32::from(record.minutes_played);
        }
    }

    tallies
        .iter()
        .map(|scorers| leading(scorers, names))
        .collect()
}

fn leading(
    scorers: &HashMap<&str, Tally>,
    names: &BTreeMap<String, PlayerNameEntry>,
) -> Vec<TopScorer> {
    let mut ranked: Vec<ScoringRecord> = scorers
        .iter()
        .filter_map(|(player_id, tally)| {
            Some(ScoringRecord {
                goals: tally.goals,
                assists: tally.assists,
                minutes_played: tally.minutes_played,
                match_name: &names.get(*player_id)?.match_name,
                player_id,
            })
        })
        .collect();
    ranked.sort_by(by_goals);
    ranked
        .into_iter()
        .take(SCORERS_LISTED)
        .map(|scorer| TopScorer {
            player_id: scorer.player_id.to_string(),
            goals: scorer.goals,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::league::{FixtureCompetition, GoalEvent, MatchResult};
    use domain::stats::PlayerMatchStatsRecord;

    const SEASON: u32 = 2033;

    fn named(ids: &[&str]) -> BTreeMap<String, PlayerNameEntry> {
        let entry = |id: &&str| {
            (
                id.to_string(),
                PlayerNameEntry {
                    match_name: id.to_string(),
                    full_name: id.to_string(),
                    team_id: None,
                    team_name: None,
                },
            )
        };
        ids.iter().map(entry).collect()
    }

    /// A match of `competition` with these scorers, a goal each.
    fn played(id: &str, competition: FixtureCompetition, scorers: &[&str]) -> Fixture {
        let goal = |id: &&str| GoalEvent {
            player_id: id.to_string(),
            minute: 30,
        };
        Fixture {
            id: id.into(),
            competition,
            result: Some(MatchResult {
                home_scorers: scorers.iter().map(goal).collect(),
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    fn record(
        (fixture_id, season): (&str, u32),
        player_id: &str,
        [assists, minutes_played]: [u8; 2],
    ) -> PlayerMatchStatsRecord {
        serde_json::from_value(serde_json::json!({
            "fixture_id": fixture_id, "season": season, "matchday": 1, "date": "2033-05-01",
            "competition": "League", "player_id": player_id, "team_id": "a",
            "opponent_team_id": "b", "home_team_id": "a", "away_team_id": "b", "home_goals": 0,
            "away_goals": 0, "minutes_played": minutes_played, "goals": 0, "assists": assists,
            "shots": 0, "shots_on_target": 0, "passes_completed": 0, "passes_attempted": 0,
            "tackles_won": 0, "interceptions": 0, "fouls_committed": 0, "yellow_cards": 0,
            "red_cards": 0, "rating": 6.5
        }))
        .expect("a player's match")
    }

    fn ids(scorers: &[TopScorer]) -> Vec<&str> {
        scorers
            .iter()
            .map(|scorer| scorer.player_id.as_str())
            .collect()
    }

    /// Given two players on a goal each in a league, the second by name with an assist in it, and the
    ///       first with an assist in a cup and another in the league's last season
    /// When the league's and the cup's scorers are listed together
    /// Then the second leads the league and the first the cup: an assist counts in its own match alone
    #[test]
    fn assists_count_in_the_competition_and_season_they_were_made_in() {
        let league = [played(
            "league-1",
            FixtureCompetition::League,
            &["Abel", "Zico"],
        )];
        let cup = [played("cup-1", FixtureCompetition::Cup, &["Zico", "Abel"])];
        let history = StatsState::from_records(
            vec![
                record(("league-1", SEASON - 1), "Abel", [1, 90]),
                record(("league-1", SEASON), "Abel", [0, 90]),
                record(("league-1", SEASON), "Zico", [1, 90]),
                record(("cup-1", SEASON), "Abel", [1, 90]),
                record(("cup-1", SEASON), "Zico", [0, 90]),
            ],
            vec![],
        );
        let edition = |fixtures| Edition {
            season: SEASON,
            fixtures,
        };

        let listed = top_scorers(
            &[edition(&league[..]), edition(&cup[..])],
            &named(&["Abel", "Zico"]),
            &history,
        );

        assert_eq!(ids(&listed[0]), ["Zico", "Abel"]);
        assert_eq!(ids(&listed[1]), ["Abel", "Zico"]);
    }

    /// Given three players on two goals with no assist, and a history with the minutes of two of them,
    ///       the last by name having played the least
    /// When the scorers are listed, and again with no history at all
    /// Then the two known come first, the fewer minutes ahead, and the third last; and without a
    ///      history they go by name
    #[test]
    fn scorers_whose_minutes_were_not_kept_come_after_the_others() {
        let scorers = ["Abel", "Abel", "Moran", "Moran", "Zico", "Zico"];
        let fixtures = [played("m", FixtureCompetition::League, &scorers)];
        let history = StatsState::from_records(
            vec![
                record(("m", SEASON), "Moran", [0, 90]),
                record(("m", SEASON), "Zico", [0, 60]),
            ],
            vec![],
        );
        let listed = |history: &StatsState| {
            let edition = Edition {
                season: SEASON,
                fixtures: &fixtures,
            };
            top_scorers(&[edition], &named(&["Abel", "Moran", "Zico"]), history).remove(0)
        };

        assert_eq!(ids(&listed(&history)), ["Zico", "Moran", "Abel"]);
        assert_eq!(
            ids(&listed(&StatsState::default())),
            ["Abel", "Moran", "Zico"]
        );
        assert_eq!(listed(&history)[0].goals, 2);
    }

    /// Given a friendly with a scorer, a match not played yet, and a league match with a scorer whose
    ///       name is known and a better one whose name is not
    /// When the scorers are listed
    /// Then only the named scorer of the league match is there, with his one goal
    #[test]
    fn friendlies_and_nameless_scorers_are_left_out() {
        let fixtures = [
            played("friendly", FixtureCompetition::Friendly, &["Abel"]),
            played(
                "league",
                FixtureCompetition::League,
                &["gone", "gone", "Abel"],
            ),
            Fixture::default(),
        ];
        let edition = Edition {
            season: SEASON,
            fixtures: &fixtures,
        };

        let listed = top_scorers(&[edition], &named(&["Abel"]), &StatsState::default());

        assert_eq!((ids(&listed[0]), listed[0][0].goals), (vec!["Abel"], 1));
    }

    /// Given twelve scorers, the last with two goals
    /// When they are listed
    /// Then ten are, and he is first of them
    #[test]
    fn ten_scorers_are_listed() {
        let players: Vec<String> = (10..22).map(|number| format!("p{number}")).collect();
        let players: Vec<&str> = players.iter().map(String::as_str).collect();
        let fixtures = [
            played("one", FixtureCompetition::League, &players),
            played("two", FixtureCompetition::League, &["p21"]),
        ];
        let edition = Edition {
            season: SEASON,
            fixtures: &fixtures,
        };

        let listed = top_scorers(&[edition], &named(&players), &StatsState::default());

        assert_eq!(listed[0].len(), 10);
        assert_eq!(listed[0][0].player_id, "p21");
    }
}
