use crate::game::Game;
use crate::national_team::INTERNATIONAL_FRIENDLY_COMPETITION_ID;
use crate::slices::player_names::{PlayerNameEntry, retired_names};
use domain::league::{CompactMatchReport, Fixture, FixtureCompetition, FixtureStatus};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use ts_rs::TS;

#[derive(Debug, Clone, Deserialize)]
pub struct ScheduleQuery {
    pub competition_id: String,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct FixtureResult {
    pub home_goals: u8,
    pub away_goals: u8,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct FixtureSummary {
    pub id: String,
    pub matchday: u32,
    pub date: String,
    pub home_team_id: String,
    pub home_team_name: String,
    pub away_team_id: String,
    pub away_team_name: String,
    /// Serialises to "League", "Cup", "PreseasonTournament", etc.
    pub competition: String,
    pub competition_id: String,
    /// "Scheduled" | "InProgress" | "Completed"
    pub status: String,
    pub result: Option<FixtureResult>,
    /// The date the match was first scheduled for, when it has been moved.
    pub rescheduled_from: Option<String>,
}

/// A group of fixtures sharing a matchday and a date (a round postponed in part is several groups),
/// or a competition and a date for cup rounds.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct MatchdayGroup {
    /// Stable key used as React list key and scroll anchor target.
    pub key: String,
    /// ISO date of the first fixture in this group — used for calendar dots.
    pub date: String,
    /// Matchday number (0 for non-league cup/international rounds).
    pub matchday: u32,
    /// Competition type string ("League", "Cup", …).
    pub competition: String,
    /// True for the group that contains the user's earliest upcoming match.
    pub is_next_user_match: bool,
    pub fixtures: Vec<FixtureSummary>,
}

#[derive(Debug, Serialize)]
pub struct ScheduleSlice {
    pub competition_id: String,
    pub competition_name: String,
    /// Game's current date (YYYY-MM-DD), used by the calendar to open on the
    /// right month and to split past/upcoming groups.
    pub today: String,
    pub past_groups: Vec<MatchdayGroup>,
    pub upcoming_groups: Vec<MatchdayGroup>,
    /// Date of the user's next scheduled match, if any.
    pub next_user_match_date: Option<String>,
}

/// A match's report, with the names of the players in it who have retired since, by player id. The
/// season's end retires players while other leagues still play, and then the game a screen holds has
/// nobody by that id.
#[derive(Debug, PartialEq, Serialize, TS)]
pub struct NamedMatchReport {
    pub report: CompactMatchReport,
    pub retired_player_names: BTreeMap<String, PlayerNameEntry>,
}

/// The report of one match, by the competition it belongs to and its own id. The game a screen holds
/// carries only the user's own matches' reports (`crate::wire`), so another match's is read here.
/// `Ok(None)` is a match with none: not played yet, or its score never came from a played match.
pub fn query_match_report(
    game: &Game,
    competition_id: &str,
    fixture_id: &str,
) -> Result<Option<NamedMatchReport>, String> {
    let fixture = fixture_in(game, competition_id, fixture_id)?;
    let report = fixture
        .result
        .as_ref()
        .and_then(|result| result.report.as_ref());
    Ok(report.map(|report| NamedMatchReport {
        report: report.clone(),
        retired_player_names: retired_names(game, &player_ids_in(report)),
    }))
}

fn player_ids_in(report: &CompactMatchReport) -> BTreeSet<&str> {
    report
        .events
        .iter()
        .flat_map(|event| [&event.player_id, &event.secondary_player_id])
        .flatten()
        .map(String::as_str)
        .collect()
}

/// National friendlies are in no competition of the game: each is kept by its home side.
fn fixture_in<'a>(
    game: &'a Game,
    competition_id: &str,
    fixture_id: &str,
) -> Result<&'a Fixture, String> {
    let is_wanted = |fixture: &&Fixture| fixture.id == fixture_id;
    let fixture = if competition_id == INTERNATIONAL_FRIENDLY_COMPETITION_ID {
        game.national_teams
            .iter()
            .flat_map(|team| &team.fixtures)
            .find(is_wanted)
    } else {
        let competition = game
            .competitions_in_play()
            .iter()
            .find(|competition| competition.id == competition_id)
            .ok_or("be.error.competitionNotFound")?;
        // Last season's matches stay on show after the league is renewed (`slices::final_table`).
        let finished = game
            .edition_archive
            .iter()
            .filter(|edition| edition.competition_id == competition_id)
            .flat_map(|edition| &edition.fixtures);
        competition.fixtures.iter().chain(finished).find(is_wanted)
    };
    fixture.ok_or_else(|| "be.error.liveMatch.fixtureNotFound".to_string())
}

pub fn query_schedule(game: &Game, query: &ScheduleQuery) -> Option<ScheduleSlice> {
    let competition = game
        .competitions
        .iter()
        .find(|c| c.id == query.competition_id)?;

    let today = game.clock.today().to_iso();
    let user_team_id = game.manager.team_id.as_deref().unwrap_or("");

    let team_name: BTreeMap<&str, &str> = game
        .teams
        .iter()
        .map(|t| (t.id.as_str(), t.name.as_str()))
        .collect();

    // Build ordered groups: key → Vec<FixtureSummary>.
    // BTreeMap preserves insertion order when keys sort correctly.
    // Key format mirrors the frontend's getFixtureGroupKey.
    let mut groups: BTreeMap<String, Vec<FixtureSummary>> = BTreeMap::new();

    let mut sorted_fixtures: Vec<&Fixture> = competition.fixtures.iter().collect();
    sorted_fixtures.sort_by(|a, b| a.date.cmp(&b.date).then(a.matchday.cmp(&b.matchday)));

    for fixture in sorted_fixtures {
        let key = group_key(fixture);
        let summary = project_fixture(fixture, &team_name);
        groups.entry(key).or_default().push(summary);
    }

    // Find the key of the group containing the user's earliest upcoming match.
    let next_user_match_key: Option<String> = competition
        .fixtures
        .iter()
        .filter(|f| {
            f.status == FixtureStatus::Scheduled
                && f.date.as_str() >= today.as_str()
                && (f.home_team_id == user_team_id || f.away_team_id == user_team_id)
        })
        .min_by_key(|f| &f.date)
        .map(group_key);

    let next_user_match_date = next_user_match_key.as_deref().and_then(|key| {
        groups
            .get(key)
            .and_then(|fs| fs.first().map(|f| f.date.clone()))
    });

    let mut past_groups: Vec<MatchdayGroup> = Vec::new();
    let mut upcoming_groups: Vec<MatchdayGroup> = Vec::new();

    for (key, fixtures) in groups {
        let date = fixtures.first().map(|f| f.date.clone()).unwrap_or_default();
        let matchday = fixtures.first().map(|f| f.matchday).unwrap_or(0);
        let competition_str = fixtures
            .first()
            .map(|f| f.competition.clone())
            .unwrap_or_default();
        let is_next_user_match = next_user_match_key.as_deref() == Some(key.as_str());

        // A group is "upcoming" when it has any scheduled fixture on or after today.
        let is_upcoming = fixtures
            .iter()
            .any(|f| f.status == "Scheduled" && f.date.as_str() >= today.as_str());

        let group = MatchdayGroup {
            key,
            date,
            matchday,
            competition: competition_str,
            is_next_user_match,
            fixtures,
        };

        if is_upcoming {
            upcoming_groups.push(group);
        } else {
            past_groups.push(group);
        }
    }

    // Sort by date, not by BTreeMap key (which is lexicographic and breaks at matchday ≥ 10), and
    // numerically by matchday within a date, so matchdays 9 and 10 sharing a day stay in order.
    upcoming_groups
        .sort_by(|a, b| (&a.date, a.matchday, &a.key).cmp(&(&b.date, b.matchday, &b.key)));
    past_groups.sort_by(|a, b| (&b.date, b.matchday, &b.key).cmp(&(&a.date, a.matchday, &a.key)));

    Some(ScheduleSlice {
        competition_id: competition.id.clone(),
        competition_name: competition.name.clone(),
        today,
        past_groups,
        upcoming_groups,
        next_user_match_date,
    })
}

fn group_key(fixture: &Fixture) -> String {
    if fixture.competition == FixtureCompetition::League {
        format!(
            "{}-league-{}-{}",
            fixture.competition_id, fixture.matchday, fixture.date
        )
    } else {
        format!(
            "{}-{}-{}",
            fixture.competition_id,
            competition_type_str(&fixture.competition),
            fixture.date
        )
    }
}

fn competition_type_str(c: &FixtureCompetition) -> &'static str {
    match c {
        FixtureCompetition::League => "League",
        FixtureCompetition::Cup => "Cup",
        FixtureCompetition::ContinentalClub => "ContinentalClub",
        FixtureCompetition::InternationalClub => "InternationalClub",
        FixtureCompetition::InternationalNation => "InternationalNation",
        FixtureCompetition::Friendly => "Friendly",
        FixtureCompetition::FriendlyCup => "FriendlyCup",
        FixtureCompetition::PreseasonTournament => "PreseasonTournament",
    }
}

fn project_fixture(fixture: &Fixture, team_name: &BTreeMap<&str, &str>) -> FixtureSummary {
    let home_name = team_name
        .get(fixture.home_team_id.as_str())
        .copied()
        .unwrap_or(&fixture.home_team_id)
        .to_string();
    let away_name = team_name
        .get(fixture.away_team_id.as_str())
        .copied()
        .unwrap_or(&fixture.away_team_id)
        .to_string();

    let status = match fixture.status {
        FixtureStatus::Scheduled => "Scheduled",
        FixtureStatus::InProgress => "InProgress",
        FixtureStatus::Completed => "Completed",
    };

    let result = fixture.result.as_ref().map(|r| FixtureResult {
        home_goals: r.home_goals,
        away_goals: r.away_goals,
    });

    FixtureSummary {
        id: fixture.id.clone(),
        matchday: fixture.matchday,
        date: fixture.date.clone(),
        home_team_id: fixture.home_team_id.clone(),
        home_team_name: home_name,
        away_team_id: fixture.away_team_id.clone(),
        away_team_name: away_name,
        competition: competition_type_str(&fixture.competition).to_string(),
        competition_id: fixture.competition_id.clone(),
        status: status.to_string(),
        result,
        rescheduled_from: fixture
            .postponement
            .as_ref()
            .map(|postponement| postponement.original_date.clone()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::Game;
    use domain::league::{
        CompactMatchEvent, Fixture, FixtureCompetition, FixtureStatus, League, MatchResult,
    };
    use domain::player::{Player, Position};
    use domain::retired_player::RetiredPlayer;

    fn make_fixture(
        id: &str,
        matchday: u32,
        date: &str,
        home: &str,
        away: &str,
        status: FixtureStatus,
    ) -> Fixture {
        Fixture {
            postponement: None,
            id: id.to_string(),
            competition_id: "league-1".to_string(),
            matchday,
            date: date.to_string(),
            home_team_id: home.to_string(),
            away_team_id: away.to_string(),
            competition: FixtureCompetition::League,
            status,
            result: None,
        }
    }

    /// Given a matchday played today and the next one scheduled for next week
    /// When the schedule is queried on the day of the first
    /// Then the matchday already played is listed as past: a group is upcoming only while it
    ///      still has a match to play
    #[test]
    fn a_matchday_played_today_is_listed_as_past() {
        let fixtures = vec![
            make_completed_fixture("f1", 1, "2026-08-15", "user-team", "other-team", 2, 1),
            make_fixture(
                "f2",
                2,
                "2026-08-22",
                "other-team",
                "user-team",
                FixtureStatus::Scheduled,
            ),
        ];
        let game = make_game(fixtures, "2026-08-15", "user-team");
        let slice = query_schedule(
            &game,
            &ScheduleQuery {
                competition_id: "league-1".to_string(),
            },
        )
        .unwrap();

        let ids = |groups: &[MatchdayGroup]| -> Vec<String> {
            groups
                .iter()
                .flat_map(|group| group.fixtures.iter().map(|fixture| fixture.id.clone()))
                .collect()
        };
        assert_eq!(
            (ids(&slice.past_groups), ids(&slice.upcoming_groups)),
            (vec!["f1".to_string()], vec!["f2".to_string()])
        );
    }

    /// Given a round with one match played three days after the others, when the schedule is queried,
    /// then the round is two groups, each carrying its own date.
    #[test]
    fn schedule_groups_a_split_round_by_date() {
        let game = make_game(
            vec![
                make_completed_fixture("f1", 5, "2033-03-08", "user-team", "other-team", 1, 0),
                make_completed_fixture("f2", 5, "2033-03-11", "other-team", "user-team", 0, 0),
            ],
            "2033-03-12",
            "user-team",
        );
        let slice = query_schedule(
            &game,
            &ScheduleQuery {
                competition_id: "league-1".into(),
            },
        )
        .unwrap();
        let mut dates: Vec<_> = slice
            .past_groups
            .iter()
            .map(|g| (g.matchday, g.date.as_str()))
            .collect();
        dates.sort();
        assert_eq!(dates, vec![(5, "2033-03-08"), (5, "2033-03-11")]);
    }

    /// Given matchdays 9 and 10 played on one date, when the schedule is queried, then they are
    /// listed in numeric order (the group keys sort 10 before 9).
    #[test]
    fn matchdays_nine_and_ten_on_one_date_stay_in_numeric_order() {
        let game = make_game(
            vec![
                make_completed_fixture("f1", 10, "2033-03-08", "user-team", "other-team", 1, 0),
                make_completed_fixture("f2", 9, "2033-03-08", "x", "y", 0, 0),
                make_fixture("f3", 10, "2033-03-20", "a", "b", FixtureStatus::Scheduled),
                make_fixture("f4", 9, "2033-03-20", "c", "d", FixtureStatus::Scheduled),
            ],
            "2033-03-12",
            "user-team",
        );
        let slice = query_schedule(
            &game,
            &ScheduleQuery {
                competition_id: "league-1".into(),
            },
        )
        .unwrap();
        let upcoming: Vec<_> = slice.upcoming_groups.iter().map(|g| g.matchday).collect();
        let past: Vec<_> = slice.past_groups.iter().map(|g| g.matchday).collect();
        assert_eq!(upcoming, vec![9, 10]);
        assert_eq!(past, vec![10, 9]);
    }

    /// Given a moved fixture, when the schedule is queried, then its row names the date it was first set for.
    #[test]
    fn a_moved_fixture_row_names_its_original_date() {
        use domain::league::{Postponement, RescheduleReason};
        let mut moved = make_fixture(
            "f1",
            5,
            "2033-03-11",
            "user-team",
            "other-team",
            FixtureStatus::Scheduled,
        );
        moved.postponement = Some(Postponement {
            original_date: "2033-03-08".into(),
            reason: RescheduleReason::CupTie,
        });
        let game = make_game(
            vec![
                moved,
                make_fixture(
                    "f2",
                    6,
                    "2033-03-18",
                    "other-team",
                    "user-team",
                    FixtureStatus::Scheduled,
                ),
            ],
            "2033-03-01",
            "user-team",
        );
        let slice = query_schedule(
            &game,
            &ScheduleQuery {
                competition_id: "league-1".into(),
            },
        )
        .unwrap();
        let rows: Vec<_> = slice
            .upcoming_groups
            .iter()
            .flat_map(|g| &g.fixtures)
            .collect();
        assert_eq!(
            rows.iter()
                .find(|f| f.id == "f1")
                .unwrap()
                .rescheduled_from
                .as_deref(),
            Some("2033-03-08")
        );
        assert_eq!(
            rows.iter().find(|f| f.id == "f2").unwrap().rescheduled_from,
            None
        );
    }

    fn make_completed_fixture(
        id: &str,
        matchday: u32,
        date: &str,
        home: &str,
        away: &str,
        hg: u8,
        ag: u8,
    ) -> Fixture {
        Fixture {
            postponement: None,
            id: id.to_string(),
            competition_id: "league-1".to_string(),
            matchday,
            date: date.to_string(),
            home_team_id: home.to_string(),
            away_team_id: away.to_string(),
            competition: FixtureCompetition::League,
            status: FixtureStatus::Completed,
            result: Some(MatchResult {
                home_goals: hg,
                away_goals: ag,
                home_scorers: vec![],
                away_scorers: vec![],
                report: None,
                home_penalties: None,
                away_penalties: None,
                expected_points: None,
                unplayed: None,
            }),
        }
    }

    fn make_game(fixtures: Vec<Fixture>, today: &str, user_team: &str) -> Game {
        use domain::date::Moment;
        use domain::manager::Manager;
        use domain::team::Team;

        let competition = League {
            id: "league-1".to_string(),
            name: "Test League".to_string(),
            fixtures,
            participant_ids: vec!["user-team".to_string(), "other-team".to_string()],
            ..Default::default()
        };

        let start: Moment = format!("{today}T00:00:00Z").parse().expect("valid date");
        let clock = crate::clock::GameClock::new(start.into());

        let mut manager = Manager::new(
            "mgr-1".to_string(),
            "Test".to_string(),
            "Manager".to_string(),
            "1980-01-01".to_string(),
            "EN".to_string(),
        );
        manager.team_id = Some(user_team.to_string());

        let team_a = Team::new(
            "user-team".to_string(),
            "User FC".to_string(),
            "UFC".to_string(),
            "EN".to_string(),
            "London".to_string(),
            "Stadium A".to_string(),
            30_000,
        );
        let team_b = Team::new(
            "other-team".to_string(),
            "Other FC".to_string(),
            "OFC".to_string(),
            "EN".to_string(),
            "Manchester".to_string(),
            "Stadium B".to_string(),
            25_000,
        );

        let mut game = Game::new(clock, manager, vec![team_a, team_b], vec![], vec![], vec![]);
        game.competitions = vec![competition];
        game.sync_legacy_league();
        game
    }

    /// Given a match scheduled today, when the clock reaches noon, then the match is still next.
    #[test]
    fn a_match_scheduled_today_is_still_next_at_noon() {
        let fixtures = vec![make_fixture(
            "f1",
            1,
            "2024-02-29",
            "user-team",
            "other-team",
            FixtureStatus::Scheduled,
        )];
        let mut game = make_game(fixtures, "2024-02-29", "user-team");
        game.clock.current_date = game.clock.today().noon().into();
        let query = ScheduleQuery {
            competition_id: "league-1".into(),
        };
        let slice = query_schedule(&game, &query).unwrap();
        assert_eq!(slice.next_user_match_date.as_deref(), Some("2024-02-29"));
    }

    #[test]
    fn returns_none_for_unknown_competition() {
        let game = make_game(vec![], "2026-08-15", "user-team");
        let query = ScheduleQuery {
            competition_id: "no-such-league".to_string(),
        };
        assert!(query_schedule(&game, &query).is_none());
    }

    #[test]
    fn splits_past_and_upcoming_correctly() {
        let fixtures = vec![
            make_completed_fixture("f1", 1, "2026-08-10", "user-team", "other-team", 2, 1),
            make_fixture(
                "f2",
                2,
                "2026-08-17",
                "other-team",
                "user-team",
                FixtureStatus::Scheduled,
            ),
            make_fixture(
                "f3",
                3,
                "2026-08-24",
                "user-team",
                "other-team",
                FixtureStatus::Scheduled,
            ),
        ];
        let game = make_game(fixtures, "2026-08-15", "user-team");
        let slice = query_schedule(
            &game,
            &ScheduleQuery {
                competition_id: "league-1".to_string(),
            },
        )
        .unwrap();

        assert_eq!(slice.past_groups.len(), 1);
        assert_eq!(slice.upcoming_groups.len(), 2);
        // Past is most recent first.
        assert_eq!(slice.past_groups[0].fixtures[0].id, "f1");
        // Upcoming is chronological — earliest first.
        assert_eq!(slice.upcoming_groups[0].fixtures[0].id, "f2");
    }

    #[test]
    fn marks_next_user_match_group() {
        let fixtures = vec![
            make_completed_fixture("f1", 1, "2026-08-10", "user-team", "other-team", 2, 1),
            make_fixture(
                "f2",
                2,
                "2026-08-17",
                "other-team",
                "user-team",
                FixtureStatus::Scheduled,
            ),
            make_fixture(
                "f3",
                3,
                "2026-08-24",
                "user-team",
                "other-team",
                FixtureStatus::Scheduled,
            ),
        ];
        let game = make_game(fixtures, "2026-08-15", "user-team");
        let slice = query_schedule(
            &game,
            &ScheduleQuery {
                competition_id: "league-1".to_string(),
            },
        )
        .unwrap();

        // Matchday 2 contains user team first upcoming match.
        let next = slice.upcoming_groups.iter().find(|g| g.is_next_user_match);
        assert!(next.is_some());
        assert_eq!(next.unwrap().matchday, 2);
        assert_eq!(slice.next_user_match_date.as_deref(), Some("2026-08-17"));
    }

    #[test]
    fn no_next_match_when_all_completed() {
        let fixtures = vec![make_completed_fixture(
            "f1",
            1,
            "2026-08-10",
            "user-team",
            "other-team",
            1,
            0,
        )];
        let game = make_game(fixtures, "2026-08-15", "user-team");
        let slice = query_schedule(
            &game,
            &ScheduleQuery {
                competition_id: "league-1".to_string(),
            },
        )
        .unwrap();
        assert!(slice.next_user_match_date.is_none());
        assert!(slice.upcoming_groups.iter().all(|g| !g.is_next_user_match));
    }

    #[test]
    fn upcoming_groups_sorted_correctly_with_double_digit_matchdays() {
        // BTreeMap key sort puts "league-1-league-10" before "league-1-league-2" lexicographically.
        // Groups must be ordered by date, not by key.
        let mut fixtures = Vec::new();
        for md in 1u32..=12 {
            let date = format!("2026-08-{:02}", md + 10);
            fixtures.push(make_fixture(
                &format!("f{}", md),
                md,
                &date,
                "user-team",
                "other-team",
                FixtureStatus::Scheduled,
            ));
        }
        let game = make_game(fixtures, "2026-08-01", "user-team");
        let slice = query_schedule(
            &game,
            &ScheduleQuery {
                competition_id: "league-1".to_string(),
            },
        )
        .unwrap();

        // Upcoming groups must be in ascending date order (matchday 1 first, 12 last).
        let dates: Vec<&str> = slice
            .upcoming_groups
            .iter()
            .map(|g| g.date.as_str())
            .collect();
        let mut sorted = dates.clone();
        sorted.sort();
        assert_eq!(
            dates, sorted,
            "upcoming_groups must be sorted by date, not lexicographic key"
        );
        // Verify matchday 1 (earliest date) is first, not matchday 10.
        assert_eq!(slice.upcoming_groups[0].matchday, 1);
        assert_eq!(slice.upcoming_groups[9].matchday, 10);
    }

    #[test]
    fn past_groups_sorted_most_recent_first_with_double_digit_matchdays() {
        let mut fixtures = Vec::new();
        for md in 1u32..=12 {
            let date = format!("2026-07-{:02}", md + 1);
            fixtures.push(make_completed_fixture(
                &format!("f{}", md),
                md,
                &date,
                "user-team",
                "other-team",
                1,
                0,
            ));
        }
        let game = make_game(fixtures, "2026-08-15", "user-team");
        let slice = query_schedule(
            &game,
            &ScheduleQuery {
                competition_id: "league-1".to_string(),
            },
        )
        .unwrap();

        // Past groups must be in descending date order (matchday 12 first, 1 last).
        let dates: Vec<&str> = slice.past_groups.iter().map(|g| g.date.as_str()).collect();
        let mut sorted_desc = dates.clone();
        sorted_desc.sort_by(|a, b| b.cmp(a));
        assert_eq!(
            dates, sorted_desc,
            "past_groups must be sorted by date descending"
        );
        assert_eq!(slice.past_groups[0].matchday, 12);
        assert_eq!(slice.past_groups[11].matchday, 1);
    }

    #[test]
    fn team_names_are_resolved() {
        let fixtures = vec![make_fixture(
            "f1",
            1,
            "2026-08-17",
            "user-team",
            "other-team",
            FixtureStatus::Scheduled,
        )];
        let game = make_game(fixtures, "2026-08-15", "user-team");
        let slice = query_schedule(
            &game,
            &ScheduleQuery {
                competition_id: "league-1".to_string(),
            },
        )
        .unwrap();

        let fixture = &slice.upcoming_groups[0].fixtures[0];
        assert_eq!(fixture.home_team_name, "User FC");
        assert_eq!(fixture.away_team_name, "Other FC");
    }

    /// Given a played match with a report, one with a score and no report, and one to come
    /// When each match's report is asked for
    /// Then the first is answered with it and the other two with none
    #[test]
    fn a_matchs_report_is_read_by_its_competition_and_id() {
        let mut game = make_game(
            vec![
                make_completed_fixture("f1", 1, "2026-08-15", "a", "b", 2, 1),
                make_completed_fixture("f2", 1, "2026-08-15", "c", "d", 0, 0),
                make_fixture("f3", 2, "2026-08-22", "b", "a", FixtureStatus::Scheduled),
            ],
            "2026-08-15",
            "user-team",
        );
        let report = CompactMatchReport {
            total_minutes: 94,
            ..Default::default()
        };
        game.competitions[0].fixtures[0]
            .result
            .as_mut()
            .unwrap()
            .report = Some(report.clone());

        let report_of = |fixture_id| query_match_report(&game, "league-1", fixture_id);

        assert_eq!(
            report_of("f1"),
            Ok(Some(NamedMatchReport {
                report,
                retired_player_names: BTreeMap::new(),
            }))
        );
        assert_eq!(report_of("f2"), Ok(None));
        assert_eq!(report_of("f3"), Ok(None));
    }

    fn player(id: &str, name: &str) -> Player {
        Player::new(
            id.to_string(),
            format!("{name} (match)"),
            name.to_string(),
            "1988-01-01".to_string(),
            "England".to_string(),
            Position::Midfielder,
            crate::test_support::uniform_attributes(60),
        )
    }

    /// A match "f1" in which "scorer" scored from a pass of "assister" and "booked" was booked.
    fn game_with_a_goal_and_a_booking() -> Game {
        let event =
            |event_type: &str, player_id: &str, secondary: Option<&str>| CompactMatchEvent {
                minute: 14,
                event_type: event_type.to_string(),
                side: "Home".to_string(),
                player_id: Some(player_id.to_string()),
                secondary_player_id: secondary.map(str::to_string),
            };
        let mut played = make_completed_fixture("f1", 1, "2026-08-15", "a", "b", 1, 0);
        played.result.as_mut().unwrap().report = Some(CompactMatchReport {
            events: vec![
                event("Goal", "scorer", Some("assister")),
                event("YellowCard", "booked", None),
            ],
            ..Default::default()
        });
        make_game(vec![played], "2026-08-15", "user-team")
    }

    fn retire(game: &mut Game, id: &str, name: &str) {
        game.retired_players.push(RetiredPlayer::from_player(
            &player(id, name),
            "2026-08-15",
            2026,
        ));
    }

    /// The full names that come with the report of "f1", by player id.
    fn retired_names_with_the_report(game: &Game) -> Vec<(String, String)> {
        query_match_report(game, "league-1", "f1")
            .unwrap()
            .expect("the match has a report")
            .retired_player_names
            .into_iter()
            .map(|(id, name)| (id, name.full_name))
            .collect()
    }

    /// Given a match whose scorer, assister and booked player have all retired since, and a retired
    ///       player who was not in it
    /// When its report is asked for
    /// Then the three come with it by name, and the fourth does not
    #[test]
    fn a_report_comes_with_the_names_of_its_retired_players() {
        let mut game = game_with_a_goal_and_a_booking();
        retire(&mut game, "scorer", "Sam Scorer");
        retire(&mut game, "assister", "Ada Assister");
        retire(&mut game, "booked", "Bo Booked");
        retire(&mut game, "elsewhere", "Eli Elsewhere");

        let expected = [
            ("assister", "Ada Assister"),
            ("booked", "Bo Booked"),
            ("scorer", "Sam Scorer"),
        ]
        .map(|(id, name)| (id.to_string(), name.to_string()));
        assert_eq!(retired_names_with_the_report(&game), expected);
    }

    /// Given a match whose scorer has retired since and whose assister still plays
    /// When its report is asked for
    /// Then only the scorer's name comes with it: the screens have the assister's
    #[test]
    fn a_report_does_not_name_a_player_still_in_the_game() {
        let mut game = game_with_a_goal_and_a_booking();
        retire(&mut game, "scorer", "Sam Scorer");
        game.players.push(player("assister", "Ada Assister"));

        assert_eq!(
            retired_names_with_the_report(&game),
            [("scorer".to_string(), "Sam Scorer".to_string())]
        );
    }

    /// Given a career with one competition
    /// When the report of a match in another competition, and of an unknown match, is asked for
    /// Then each is refused with a key that says which of the two is unknown
    #[test]
    fn an_unknown_matchs_report_is_refused() {
        let game = make_game(vec![], "2026-08-15", "user-team");

        assert_eq!(
            query_match_report(&game, "cup", "f1"),
            Err("be.error.competitionNotFound".to_string())
        );
        assert_eq!(
            query_match_report(&game, "league-1", "f1"),
            Err("be.error.liveMatch.fixtureNotFound".to_string())
        );
    }

    /// Given a league renewed after its season, and a match of that season
    /// When the match's report is asked for
    /// Then it is read from the finished season: the league no longer has the match
    #[test]
    fn a_finished_seasons_match_report_is_read_after_the_league_is_renewed() {
        let mut game = game_with_a_goal_and_a_booking();
        let finished = std::mem::take(&mut game.competitions[0].fixtures);
        game.edition_archive = vec![domain::edition_archive::CompletedEdition {
            competition_id: "league-1".into(),
            season: 2026,
            completed_on: "2026-08-15".into(),
            champion_id: "user-team".into(),
            participant_ids: vec![],
            standings: vec![],
            groups: vec![],
            knockout_rounds: vec![],
            fixtures: finished,
        }]
        .into();

        let report = query_match_report(&game, "league-1", "f1");

        assert!(matches!(report, Ok(Some(_))), "{report:?}");
    }

    /// Given a career that holds its league only in the legacy mirror
    /// When a match's report is asked for
    /// Then the mirror answers it
    #[test]
    fn a_legacy_careers_match_report_is_read_from_its_one_league() {
        let mut game = make_game(
            vec![make_completed_fixture(
                "f1",
                1,
                "2026-08-15",
                "a",
                "b",
                2,
                1,
            )],
            "2026-08-15",
            "user-team",
        );
        game.league = game.competitions.pop();

        assert_eq!(query_match_report(&game, "league-1", "f1"), Ok(None));
    }

    /// Given a career whose list of competitions holds only a cup, and a legacy mirror that holds
    ///       another league
    /// When the report of a match in that league is asked for
    /// Then the league is unknown: the mirror answers only for a career with no list
    #[test]
    fn the_mirror_answers_no_report_beside_a_list_of_competitions() {
        let mut game = make_game(vec![], "2026-08-15", "user-team");
        let mut mirrored = game.competitions[0].clone();
        let mut played = make_completed_fixture("f1", 1, "2026-08-15", "a", "b", 2, 1);
        played.result.as_mut().unwrap().report = Some(CompactMatchReport::default());
        mirrored.fixtures = vec![played];
        game.league = Some(mirrored);
        game.competitions[0].id = "cup".to_string();

        assert_eq!(
            query_match_report(&game, "league-1", "f1"),
            Err("be.error.competitionNotFound".to_string())
        );
    }

    /// A career with one national friendly, "ntf-1", played and without a report.
    fn game_with_a_national_friendly() -> Game {
        let mut friendly = make_completed_fixture("ntf-1", 1, "2026-08-15", "nt-br", "nt-ar", 1, 0);
        friendly.competition_id = INTERNATIONAL_FRIENDLY_COMPETITION_ID.to_string();
        friendly.competition = FixtureCompetition::InternationalNation;
        let mut game = make_game(vec![], "2026-08-15", "user-team");
        game.national_teams = vec![domain::national_team::NationalTeam {
            id: "nt-br".to_string(),
            fixtures: vec![friendly],
            ..Default::default()
        }];
        game
    }

    /// Given a national friendly, which its home side keeps and no competition of the game holds
    /// When its report is asked for
    /// Then the match is known and has none
    #[test]
    fn a_national_friendly_has_no_report() {
        assert_eq!(
            query_match_report(
                &game_with_a_national_friendly(),
                INTERNATIONAL_FRIENDLY_COMPETITION_ID,
                "ntf-1"
            ),
            Ok(None)
        );
    }

    /// Given a career with one national friendly
    /// When the report of another is asked for
    /// Then the match is the unknown one, not the competition
    #[test]
    fn an_unknown_national_friendly_is_an_unknown_match() {
        assert_eq!(
            query_match_report(
                &game_with_a_national_friendly(),
                INTERNATIONAL_FRIENDLY_COMPETITION_ID,
                "ntf-2"
            ),
            Err("be.error.liveMatch.fixtureNotFound".to_string())
        );
    }
}
