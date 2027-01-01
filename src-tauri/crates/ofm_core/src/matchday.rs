//! One path through a day on which the user's club plays.
//!
//! A live-match day is not `process_day`: the user's own fixture is played separately, and the rest
//! of the day happens around it. That sequence used to live only in the Tauri application layer, in
//! two near-copies — and [`crate::turn::finish_live_match_day_with_capture`] is only its *tail*.
//! Driving the tail alone leaves the user's fixture `Scheduled`, so the sweep plays it through the
//! batch engine instead of the live one, which is a path no real caller takes.
//!
//! So it lives here, where the season harness and the application layer can both call it rather
//! than each keeping their own version. #608 is what that costs: two copies of a day's steps
//! drifted, and the divergence was invisible for months because the user's own table stayed right.

use crate::game::Game;
use crate::live_match_manager;
use domain::date::Day;
use domain::league::{Fixture, FixtureStatus, MATCH_ABANDONED_EVENT, StandingEntry};
use domain::stats::StatsState;
use engine::report::MatchReport;

/// What a played matchday hands back to the caller.
pub struct UserMatchdayOutcome {
    /// The user's own match, for callers that persist or display it. `None` when it was forfeited,
    /// because a side had too few players to field.
    pub report: Option<MatchReport>,
    /// The user's league table and round number as they stood *before* the day, for the round
    /// digest. Captured before the match is settled, because by the time the day is finished the
    /// round has been played and every delta would read as zero.
    pub league_round_context: Option<LeagueRoundContext>,
}

/// The user's league round on one date: which matchday it is, and the table before it was played.
/// Scoped to the DATE, because a round can be spread over several days once a match is postponed.
#[derive(Debug, Clone)]
pub struct LeagueRoundContext {
    pub date: String,
    pub matchday: u32,
    pub previous_standings: Vec<StandingEntry>,
}

/// The user's league round as it stands right now: the matchday of its fixture due today, and its
/// table before that round is played.
///
/// Deliberately the user's league and not the competition being played — on a cup day the digest
/// still describes the league round, and a knockout cup has no table to take a baseline from.
///
/// `user_league` and not `user_competition`, which falls back to any competition the club is in: for
/// a club that plays cup football only that returned the *cup*, and the digest then took a cup round
/// number and a knockout's empty standings as its league baseline. The right answer there is no
/// digest at all, which is what `None` gives.
///
/// The legacy mirror is a fallback only when there are no competitions at all — a save written
/// before `competitions` existed, where the mirror *is* the league. Reaching for it whenever no
/// league is found would hand a cup-only club whatever the mirror happened to hold.
pub fn user_league_round_context(game: &Game) -> Option<LeagueRoundContext> {
    let today = game.clock.today().to_iso();
    let league = game.user_league().or_else(|| {
        game.competitions
            .is_empty()
            .then_some(game.league.as_ref())
            .flatten()
    })?;
    let matchday = league
        .fixtures
        .iter()
        .filter(|fixture| fixture.date == today && fixture.counts_for_league_standings())
        .map(|fixture| fixture.matchday)
        .min()?;

    Some(LeagueRoundContext {
        date: today,
        matchday,
        previous_standings: league.standings.clone(),
    })
}

/// Whether a fixture may go to extra time, i.e. whether it is a knockout tie.
///
/// Indexes the competition currently in the legacy slot, which is where both the day-start code and
/// the live session put the fixture's own competition. A league match that goes to penalties is
/// what happens when a caller assumes `true` — see #601.
pub fn fixture_allows_extra_time(game: &Game, fixture_index: usize) -> bool {
    game.league
        .as_ref()
        .and_then(|league| {
            league
                .fixtures
                .get(fixture_index)
                .map(|fixture| league.is_knockout_fixture(&fixture.id))
        })
        .unwrap_or(false)
}

/// Play the user's fixture to completion and finish the day around it.
///
/// Covers the whole sequence for a match that resolves in one call: swap the competition into the
/// legacy slot, create the session, simulate the rest of the round, apply the user's result, restore
/// the competition, and run the day's tail. This is what the delegate/instant path does and what a
/// season harness needs.
///
/// `competition_index` is `None` when there is no competition to name — a save written before
/// `competitions` existed, where the user's league is reachable only through the legacy `game.league`
/// mirror. `Some(index)` must name a competition that exists; one that does not is refused rather
/// than reinterpreted.
///
/// It deliberately does **not** serve `Live`/`Spectator`. Those suspend between session creation and
/// the match being played while the UI drives the minutes, so their sequence belongs to the session
/// lifecycle and cannot be one call.
///
/// The fixture is played with [`MatchMode::Instant`] and no user side. That matters to anything
/// calling this as its "live path": it exercises the day's apply-and-finish sequence on the live
/// engine — benches, both managers, a full report — but not a steppable session, because nobody
/// makes an in-match decision. A harness mode named for this should say so, or it claims coverage of
/// the `Live` lifecycle it does not have.
///
/// A match a side has too few players for is forfeited, and the day goes on around it all the same
/// ([`finish_forfeited_matchday_with_capture`]).
pub fn play_user_matchday_with_capture<F>(
    game: &mut Game,
    competition_index: Option<usize>,
    fixture_index: usize,
    on_capture: &mut F,
) -> Result<UserMatchdayOutcome, String>
where
    F: FnMut(StatsState),
{
    let today = game.clock.today().to_iso();
    crate::turn::begin_day(game);

    // The mirror is swapped in before the session is built, because the kick-off gate and
    // `create_live_match` both read the fixture out of it. So a kick-off that is refused has to put
    // it back: `update_game` mutates the live game in place, and an early return would leave the
    // player's game pointing at another competition entirely, with no match played to explain why
    // their fixture list changed.
    let mirror_before_the_swap = game.league.clone();
    if let Some(competition_index) = competition_index {
        // `None` means "the mirror already holds the fixture" — a save written before `competitions`
        // existed. `Some` names a competition, and naming one that is not there is a caller error:
        // the old signature took a bare index and encoded "none" as one past the end, so a genuinely
        // wrong index was indistinguishable from the legacy case and played the day out of whatever
        // the mirror happened to hold. A stranger's fixture, reported `Ok`.
        let Some(competition) = game.competitions.get(competition_index).cloned() else {
            return Err(live_match_manager::LIVE_MATCH_FIXTURE_NOT_FOUND_ERROR.to_string());
        };
        game.league = Some(competition);
    }

    let league_round_context = user_league_round_context(game);
    let played = match live_match_manager::play_unwatched_fixture(game, fixture_index) {
        Ok(played) => played,
        Err(error) => {
            if finish_forfeited_matchday_with_capture(
                game,
                competition_index,
                fixture_index,
                on_capture,
            ) {
                return Ok(UserMatchdayOutcome {
                    report: None,
                    league_round_context,
                });
            }
            game.league = mirror_before_the_swap;
            return Err(error);
        }
    };
    let live_match_manager::UnwatchedFixture {
        report,
        home_team_id,
        away_team_id,
        expected_points,
    } = played;

    crate::turn::simulate_other_matches_with_capture(game, &today, Some(fixture_index), on_capture);

    crate::turn::apply_played_match_with_capture(
        game,
        fixture_index,
        (&home_team_id, &away_team_id),
        &report,
        expected_points,
        on_capture,
    );

    put_the_competition_back(game, competition_index);
    crate::turn::finish_live_match_day_with_capture(game, on_capture);

    Ok(UserMatchdayOutcome {
        report: Some(report),
        league_round_context,
    })
}

/// Finishes the user's match day when their match could not kick off because a side has too few
/// players to field: the match is forfeited by the rule every match is, and the day goes on around it.
///
/// For whoever kicked the match off, delegated or to be watched, once [`crate::turn::begin_day`] has
/// run and with the competition in the legacy slot, as kick-off left it. `false`, with nothing
/// changed, when the match was kept from starting by something else: the day is not played, and the
/// caller puts the mirror back.
pub fn finish_forfeited_matchday_with_capture<F>(
    game: &mut Game,
    competition_index: Option<usize>,
    fixture_index: usize,
    on_capture: &mut F,
) -> bool
where
    F: FnMut(StatsState),
{
    if !crate::turn::settle_by_forfeit(game, fixture_index) {
        return false;
    }
    let today = game.clock.today().to_iso();
    crate::turn::simulate_other_matches_with_capture(game, &today, Some(fixture_index), on_capture);
    put_the_competition_back(game, competition_index);
    crate::turn::finish_live_match_day_with_capture(game, on_capture);
    true
}

/// Moves the competition in the legacy slot back to its place among the competitions. A save with no
/// competition to name keeps it where it is.
fn put_the_competition_back(game: &mut Game, competition_index: Option<usize>) {
    if let Some(competition_index) = competition_index
        && let Some(updated_competition) = game.league.take()
    {
        game.competitions[competition_index] = updated_competition;
        game.sync_legacy_league();
    }
}

/// Empties the events of each match's report, most of the memory a match takes. The report stays: by
/// it the awards and the boards tell a match that was played from one that was given a score. So do the
/// events that say a match was abandoned, without which a level cup tie looks undecided
/// (`MatchResult::abandonment`).
pub(crate) fn drop_match_events<'a>(fixtures: impl Iterator<Item = &'a mut Fixture>) {
    for report in fixtures.filter_map(|fixture| fixture.result.as_mut()?.report.as_mut()) {
        report
            .events
            .retain(|event| event.event_type == MATCH_ABANDONED_EVENT);
        report.events.shrink_to_fit();
    }
}

/// Whether `fixture` is still `Scheduled` although its day is `on_or_before` or earlier — a
/// match nobody played, and nothing will: every "due today" check matches on the date alone.
///
/// An unreadable date is *not* stranded. Rewriting a fixture whose date cannot even be read is
/// the more destructive of the two mistakes.
pub fn is_stranded(fixture: &Fixture, on_or_before: Day) -> bool {
    fixture.status == FixtureStatus::Scheduled
        && Day::parse_lenient(&fixture.date).is_some_and(|date| date <= on_or_before)
}

/// A fixture [`stranded_fixtures`] found, and where it lives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StrandedFixture {
    /// The id of the competition, or of the national team, that holds the fixture.
    pub owner: String,
    pub fixture_id: String,
    /// The `%Y-%m-%d` day it was due.
    pub date: String,
}

/// Every fixture in the game still `Scheduled` though dated `on_or_before` or earlier: club
/// competitions *and* the window fixtures held by national teams, not only the user's league.
///
/// The core tests and load-time repair share this definition of a stranded fixture. The
/// season harness can use the same query when its integration lands.
pub fn stranded_fixtures(game: &Game, on_or_before: Day) -> Vec<StrandedFixture> {
    let club = game.competitions_in_play().iter().flat_map(|competition| {
        competition
            .fixtures
            .iter()
            .map(move |f| (&competition.id, f))
    });
    let national = game
        .national_teams
        .iter()
        .flat_map(|team| team.fixtures.iter().map(move |f| (&team.id, f)));
    club.chain(national)
        .filter(|(_, fixture)| is_stranded(fixture, on_or_before))
        .map(|(owner, fixture)| StrandedFixture {
            owner: owner.clone(),
            fixture_id: fixture.id.clone(),
            date: fixture.date.clone(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{drop_match_events, play_user_matchday_with_capture, user_league_round_context};
    use crate::clock::GameClock;
    use crate::game::Game;
    use crate::test_support::{club_in_442, squad_of_fifteen};
    use domain::date::Day;
    use domain::league::{
        CompactMatchEvent, CompactMatchReport, CompetitionType, Fixture, FixtureCompetition,
        FixtureStatus, League, MATCH_ABANDONED_EVENT, MatchResult, StandingEntry,
    };
    use domain::manager::Manager;

    const TODAY: &str = "2036-05-01";

    fn game_managing(team_id: &str) -> Game {
        let mut manager = Manager::new(
            "mgr".to_string(),
            "Test".to_string(),
            "Manager".to_string(),
            "1980-01-01".to_string(),
            "England".to_string(),
        );
        manager.hire(team_id.to_string());
        let clock = GameClock::new(Day::from_ymd(2036, 5, 1).unwrap().noon().into());
        Game::new(clock, manager, vec![], vec![], vec![], vec![])
    }

    fn competition(
        id: &str,
        kind: CompetitionType,
        participants: &[&str],
        matchday: u32,
    ) -> League {
        let mut competition = League::new(
            id.to_string(),
            id.to_string(),
            2036,
            &participants
                .iter()
                .map(|id| (*id).to_string())
                .collect::<Vec<_>>(),
        );
        competition.kind = kind;
        competition.standings = participants
            .iter()
            .map(|id| StandingEntry::new((*id).to_string()))
            .collect();
        competition.fixtures = vec![Fixture {
            postponement: None,
            id: format!("{id}-f1"),
            competition_id: id.to_string(),
            matchday,
            date: TODAY.to_string(),
            home_team_id: participants[0].to_string(),
            away_team_id: participants[1].to_string(),
            competition: FixtureCompetition::League,
            status: FixtureStatus::Scheduled,
            result: None,
        }];
        competition
    }

    /// **Given** the user's club plays in a league, **when** the round context is asked for,
    /// **then** it is that league's round and table.
    #[test]
    fn the_baseline_is_the_users_own_league() {
        let mut game = game_managing("eng-00");
        game.competitions = vec![
            competition("cup", CompetitionType::Cup, &["eng-00", "eng-01"], 7),
            competition("eng-d1", CompetitionType::League, &["eng-00", "eng-01"], 32),
        ];

        let context = user_league_round_context(&game).expect("the user is in a league");

        assert_eq!(context.matchday, 32, "the league's round, not the cup's");
        assert_eq!(context.previous_standings.len(), 2);
    }

    /// **Given** a late match of one round and an on-time match of the next both fall today, **when**
    /// the round context is asked for, **then** it carries today's date and the lowest of the two matchdays.
    #[test]
    fn the_context_is_scoped_to_today_with_the_lowest_matchday_played() {
        let mut game = game_managing("eng-00");
        let mut league = competition("eng-d1", CompetitionType::League, &["eng-00", "eng-01"], 21);
        let mut late = league.fixtures[0].clone();
        late.id = "late".into();
        late.matchday = 20;
        late.home_team_id = "eng-02".into();
        late.away_team_id = "eng-03".into();
        league.fixtures.push(late);
        game.competitions = vec![league];

        let context = user_league_round_context(&game).expect("the user is in a league");

        assert_eq!((context.date.as_str(), context.matchday), (TODAY, 20));
    }

    /// **Given** only a friendly is played today, **when** the round context is asked for, **then**
    /// there is none: a friendly is not a league round.
    #[test]
    fn a_day_with_only_a_friendly_has_no_league_round() {
        let mut game = game_managing("eng-00");
        let mut league = competition("eng-d1", CompetitionType::League, &["eng-00", "eng-01"], 0);
        league.fixtures[0].competition = FixtureCompetition::Friendly;
        game.competitions = vec![league];

        assert!(user_league_round_context(&game).is_none());
    }

    /// **Given** the user's club is in a cup and no league at all, **when** the round context is
    /// asked for, **then** there is none.
    ///
    /// `user_competition` falls back to any competition the club is in, so this used to answer with
    /// the *cup*: a cup round number presented as a league matchday, and a knockout's standings —
    /// empty, or the seeded positions of whoever was drawn — as the table the digest measures
    /// movement against. Every delta in that digest is meaningless. No league, no digest.
    #[test]
    fn a_club_that_plays_only_cup_football_has_no_league_round() {
        let mut game = game_managing("eng-00");
        game.competitions = vec![
            competition("cup", CompetitionType::Cup, &["eng-00", "eng-01"], 7),
            // A league exists in the world, but the user's club is not in it.
            competition("eng-d1", CompetitionType::League, &["eng-02", "eng-03"], 32),
        ];

        assert!(
            user_league_round_context(&game).is_none(),
            "a cup round is not a league round, and a knockout has no table to be a baseline"
        );
    }

    /// **Given** a save written before `competitions` existed — the league is in the legacy mirror
    /// only — **when** the round context is asked for, **then** the mirror supplies it.
    #[test]
    fn a_pre_competitions_save_takes_its_baseline_from_the_mirror() {
        let mut game = game_managing("eng-00");
        game.league = Some(competition(
            "legacy",
            CompetitionType::League,
            &["eng-00", "eng-01"],
            14,
        ));

        let context =
            user_league_round_context(&game).expect("the mirror is the only copy this save has");

        assert_eq!(context.matchday, 14);
        assert_eq!(context.previous_standings.len(), 2);
    }

    /// **Given** competitions exist but none is the user's league, **when** the round context is
    /// asked for, **then** the legacy mirror is *not* consulted.
    ///
    /// The mirror is a working buffer as well as a legacy home — `turn` swaps competitions through
    /// it — so falling back to it whenever no league is found would hand a cup-only club a baseline
    /// from whatever was last staged there.
    #[test]
    fn the_mirror_is_not_consulted_when_competitions_exist() {
        let mut game = game_managing("eng-00");
        game.competitions = vec![competition(
            "cup",
            CompetitionType::Cup,
            &["eng-00", "eng-01"],
            7,
        )];
        // As the day-start code would have left it.
        game.league = Some(competition(
            "someone-elses-league",
            CompetitionType::League,
            &["eng-02", "eng-03"],
            9,
        ));

        assert!(
            user_league_round_context(&game).is_none(),
            "the mirror is a staging slot here, not this club's league"
        );
    }

    /// **Given** the user's cup tie and a round of the user's league between two other clubs, both
    /// today, **when** the user delegates the tie, **then** the digest gets the league's round and its
    /// table from before the day.
    #[test]
    fn a_delegated_match_still_answers_with_the_users_league_round() {
        let clubs = ["user", "cup-guest", "home", "away"];
        let mut game = game_managing("user");
        game.teams = clubs.into_iter().map(club_in_442).collect();
        game.players = clubs.into_iter().flat_map(squad_of_fifteen).collect();
        let league = competition(
            "league",
            CompetitionType::League,
            &["home", "away", "user", "cup-guest"],
            32,
        );
        let mut cup = competition("cup", CompetitionType::Cup, &["user", "cup-guest"], 7);
        cup.fixtures[0].competition = FixtureCompetition::Cup;
        game.competitions = vec![league, cup];
        game.sync_legacy_league();

        let outcome = play_user_matchday_with_capture(&mut game, Some(1), 0, &mut |_| {})
            .expect("the tie is played");

        assert!(outcome.report.is_some(), "the tie was not forfeited");
        let context = outcome.league_round_context.expect("the league's round");
        assert_eq!(context.matchday, 32, "the league's round, not the cup's");
        assert_eq!(context.previous_standings.len(), clubs.len());
        assert!(context.previous_standings.iter().all(|row| row.played == 0));
        assert!(
            game.competitions[0]
                .standings
                .iter()
                .any(|row| row.played == 1),
            "the round was played after the table was kept"
        );
    }

    /// Given the stored report of a match with a goal that was then abandoned
    /// When its events are dropped to save memory
    /// Then the goal is gone, and the match is still known as abandoned
    #[test]
    fn a_match_without_its_events_is_still_known_as_abandoned() {
        let event = |event_type: &str| CompactMatchEvent {
            minute: 71,
            event_type: event_type.to_string(),
            side: "Home".to_string(),
            player_id: None,
            secondary_player_id: None,
        };
        let mut fixture = Fixture {
            postponement: None,
            id: "tie".to_string(),
            competition_id: "cup".to_string(),
            matchday: 1,
            date: TODAY.to_string(),
            home_team_id: "a".to_string(),
            away_team_id: "b".to_string(),
            competition: FixtureCompetition::Cup,
            status: FixtureStatus::Completed,
            result: Some(MatchResult {
                report: Some(CompactMatchReport {
                    events: vec![event("Goal"), event(MATCH_ABANDONED_EVENT)],
                    ..Default::default()
                }),
                ..Default::default()
            }),
        };

        drop_match_events(std::iter::once(&mut fixture));

        let result = fixture.result.expect("the result stays");
        assert!(result.abandonment().is_some());
        assert_eq!(result.report.map(|report| report.events.len()), Some(1));
    }

    mod stranded_tests {
        use super::super::{StrandedFixture, stranded_fixtures};
        use crate::clock::GameClock;
        use crate::game::Game;
        use domain::date::Day;
        use domain::league::{Fixture, FixtureCompetition, FixtureStatus, League};
        use domain::manager::Manager;
        use domain::national_team::NationalTeam;

        fn fixture(id: &str, date: &str, status: FixtureStatus) -> Fixture {
            Fixture {
                postponement: None,
                id: id.to_string(),
                competition_id: "c".to_string(),
                matchday: 1,
                date: date.to_string(),
                home_team_id: "a".to_string(),
                away_team_id: "b".to_string(),
                competition: FixtureCompetition::League,
                status,
                result: None,
            }
        }

        fn game_with(fixtures: Vec<Fixture>) -> Game {
            let manager = Manager::new(
                "m".to_string(),
                "A".to_string(),
                "B".to_string(),
                "1980-01-01".to_string(),
                "England".to_string(),
            );
            let mut game = Game::new(
                GameClock::new(Day::from_ymd(2030, 9, 10).unwrap().midnight().into()),
                manager,
                vec![],
                vec![],
                vec![],
                vec![],
            );
            let mut league = League::new("mine".to_string(), "Mine".to_string(), 2030, &[]);
            league.fixtures = fixtures;
            game.competitions = vec![league];
            game
        }

        fn day(date: &str) -> Day {
            Day::parse_lenient(date).unwrap()
        }

        /// Given a game with one Scheduled fixture dated yesterday,
        /// When the rule runs for today,
        /// Then it is returned, with where it lives and when it was due.
        #[test]
        fn a_scheduled_fixture_in_the_past_is_stranded() {
            let game = game_with(vec![fixture("old", "2030-09-09", FixtureStatus::Scheduled)]);

            let stranded = stranded_fixtures(&game, day("2030-09-10"));

            assert_eq!(stranded.len(), 1);
            assert_eq!(stranded[0].fixture_id, "old");
            assert_eq!(stranded[0].owner, "mine");
            assert_eq!(stranded[0].date, "2030-09-09");
        }

        /// Given an empty competition list and an overdue fixture in the legacy league,
        /// When the shared query checks for stranded fixtures,
        /// Then it returns that fixture with its legacy owner and date.
        #[test]
        fn the_legacy_league_is_checked_for_stranded_fixtures() {
            let mut game = game_with(vec![fixture(
                "legacy-old",
                "2030-09-09",
                FixtureStatus::Scheduled,
            )]);
            game.league = game.competitions.pop();
            assert!(game.competitions.is_empty());

            assert_eq!(
                stranded_fixtures(&game, day("2030-09-10")),
                vec![StrandedFixture {
                    owner: "mine".to_string(),
                    fixture_id: "legacy-old".to_string(),
                    date: "2030-09-09".to_string(),
                }]
            );
        }

        /// Given Completed fixtures and Scheduled fixtures dated tomorrow,
        /// When the rule runs for today,
        /// Then none are returned; and one dated today is, because the rule is "on or before".
        #[test]
        fn a_completed_or_future_fixture_is_not() {
            let game = game_with(vec![
                fixture("done", "2030-09-09", FixtureStatus::Completed),
                fixture("later", "2030-09-11", FixtureStatus::Scheduled),
                fixture("today", "2030-09-10", FixtureStatus::Scheduled),
            ]);

            let stranded = stranded_fixtures(&game, day("2030-09-10"));

            assert_eq!(
                stranded
                    .iter()
                    .map(|s| s.fixture_id.as_str())
                    .collect::<Vec<_>>(),
                vec!["today"]
            );
        }

        /// Given a stranded fixture in a competition other than mine, and one on a national team,
        /// When the rule runs,
        /// Then both are returned (the rule is not scoped to the user's league).
        #[test]
        fn every_competition_is_checked() {
            let mut game = game_with(vec![]);
            let mut other = League::new("other".to_string(), "Other".to_string(), 2030, &[]);
            other.fixtures = vec![fixture("elsewhere", "2030-09-01", FixtureStatus::Scheduled)];
            game.competitions.push(other);
            let mut national =
                NationalTeam::new("nt-x".to_string(), "X".to_string(), "X".to_string(), None);
            national.fixtures = vec![fixture("window", "2030-09-02", FixtureStatus::Scheduled)];
            game.national_teams = vec![national];

            let mut found: Vec<(String, String)> = stranded_fixtures(&game, day("2030-09-10"))
                .into_iter()
                .map(|s| (s.owner, s.fixture_id))
                .collect();
            found.sort();

            assert_eq!(
                found,
                vec![
                    ("nt-x".to_string(), "window".to_string()),
                    ("other".to_string(), "elsewhere".to_string())
                ]
            );
        }

        /// Given an unpadded fixture, when checked on its due day, then its original spelling survives.
        #[test]
        fn a_stranded_fixture_keeps_its_unpadded_date() {
            let game = game_with(vec![fixture("old", "2030-9-10", FixtureStatus::Scheduled)]);
            let stranded = stranded_fixtures(&game, game.clock.today());
            assert_eq!(stranded.len(), 1);
            assert_eq!(stranded[0].date, "2030-9-10");
        }

        /// Given a fixture whose date cannot be read,
        /// When the rule runs,
        /// Then it is not reported: repairing a fixture whose date is unknown is the worse mistake.
        #[test]
        fn a_fixture_with_an_unreadable_date_is_not_stranded() {
            let game = game_with(vec![fixture("odd", "someday", FixtureStatus::Scheduled)]);

            assert!(stranded_fixtures(&game, day("2030-09-10")).is_empty());
        }
    }
}
