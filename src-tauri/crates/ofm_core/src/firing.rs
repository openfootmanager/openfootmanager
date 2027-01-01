use crate::game::Game;
use domain::board::BoardPressure;
use domain::message::*;
use domain::news::{NewsArticle, NewsCategory};
use serde::Serialize;
use std::collections::HashMap;
use ts_rs::TS;

/// The satisfaction at or below which the board warns its manager (`manager_standing` reads it
/// for the words the Manager tab shows).
pub(crate) const WARN_THRESHOLD: u8 = 25;
const FINAL_WARN_THRESHOLD: u8 = 18;
const FIRE_THRESHOLD: u8 = 10;
/// League matches a manager's stint is judged on before the board may dismiss them (#1513): one
/// rule for the user and every AI manager. The warnings still go out during the grace. The
/// maintainer's starting value (9 Dec 2026); the final calibration re-tunes it.
const DISMISSAL_GRACE_LEAGUE_MATCHES: u32 = 10;
/// The satisfaction from which the board is satisfied with its manager: the Manager tab's
/// "satisfied" band starts here (`manager_standing`), and here the board forgives him and its
/// warning lapses (maintainer, 4 Nov 2026). One constant, so the tab can never call a board
/// satisfied while it still holds a warning; well clear of the warning threshold, so a manager
/// hovering near 25 is not sent a fresh letter each time he dips back to it.
pub(crate) const SATISFIED_FROM: u8 = 50;

/// What the board blames for the fall since it was last satisfied (#1512): what its warning
/// letters name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum WarningCause {
    Results,
    Finances,
    Both,
}

/// What `pressure` blames (maintainer ruling, 15 Dec 2026): both when results and finances each
/// account for at least a third of the fall, otherwise the larger. Results are the matches and the
/// season reviews, each a net sum; the drift only ever moves a board below satisfied back up. A
/// record with no fall, as a save from before it was kept, blames results, as the letters always
/// did.
pub fn warning_cause(pressure: &BoardPressure) -> WarningCause {
    let results = pressure
        .results
        .saturating_add(pressure.review)
        .min(0)
        .unsigned_abs();
    let finances = pressure.finance.min(0).unsigned_abs();
    let fall = results + finances;
    if fall == 0 {
        WarningCause::Results
    } else if 3 * results >= fall && 3 * finances >= fall {
        WarningCause::Both
    } else if finances > results {
        WarningCause::Finances
    } else {
        WarningCause::Results
    }
}

/// What the user's board blames now: the record of the user's open stint at `team_id`.
pub(crate) fn users_warning_cause(game: &Game, team_id: &str) -> WarningCause {
    crate::board_state::open_stint_id(&game.board, &game.manager.id, team_id)
        .and_then(|stint_id| game.board.stints.iter().find(|stint| stint.id == stint_id))
        .map_or(WarningCause::Results, |stint| {
            warning_cause(&stint.pressure)
        })
}

/// The body of the board's first warning letter that names `cause`. The results wording keeps its
/// key, which letters already in a save name.
fn warning_body(cause: WarningCause) -> &'static str {
    match cause {
        WarningCause::Results => "be.msg.boardWarning.body",
        WarningCause::Finances => "be.msg.boardWarning.bodyFinances",
        WarningCause::Both => "be.msg.boardWarning.bodyBoth",
    }
}

/// The body of the board's final warning letter that names `cause`.
fn final_warning_body(cause: WarningCause) -> &'static str {
    match cause {
        WarningCause::Results => "be.msg.boardFinalWarning.body",
        WarningCause::Finances => "be.msg.boardFinalWarning.bodyFinances",
        WarningCause::Both => "be.msg.boardFinalWarning.bodyBoth",
    }
}

const WARNING_ID_PREFIX: &str = "board_warning";
const FINAL_WARNING_ID_PREFIX: &str = "board_final_warning";
const FIRED_ID_PREFIX: &str = "board_fired";

// warning_stage on Manager: 0 = none, 1 = warning issued, 2 = final warning issued.
// Reset on hire/fire so warnings don't carry across clubs, and when the board's satisfaction climbs
// back to SATISFIED_FROM, so a manager who recovered is warned afresh before he is sacked.
/// The board has warned its manager once.
pub(crate) const STAGE_WARNING: u8 = 1;
/// The board has given its manager a final warning.
pub(crate) const STAGE_FINAL: u8 = 2;

enum FiringDecision {
    NoAction,
    Warning,
    FinalWarning,
    Fire,
    /// The board is satisfied again (from [`SATISFIED_FROM`]): its warning lapses.
    LiftWarning,
}

fn params(pairs: &[(&str, &str)]) -> HashMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

/// Check manager satisfaction and issue warnings or fire.
/// Returns `true` if the manager was fired.
pub fn check_manager_firing(game: &mut Game) -> bool {
    game.sync_user_manager_record();

    let user_fired = check_user_manager_firing(game);
    check_ai_manager_firings(game);
    game.sync_user_manager_record();

    user_fired
}

/// What the board does at `satisfaction` with its manager at warning `stage`. One rule for the user and
/// every AI manager.
///
/// From [`SATISFIED_FROM`] a warning on record lapses (#1249); between the warning threshold and it,
/// the warning stands and no new letter is sent. It used to stay until the manager was hired or
/// sacked, so a manager who recovered and later slid again was sacked at 10 with no fresh warning,
/// while the Manager tab told him the board was satisfied.
///
/// A `protected` manager is not sacked: in the stint's dismissal grace, or on course for the
/// mandate (#1514). Where the ladder would sack, the board sends its final warning if it has not
/// yet, and otherwise waits.
fn firing_decision(satisfaction: u8, stage: u8, protected: bool) -> FiringDecision {
    match ladder_decision(satisfaction, stage) {
        FiringDecision::Fire if protected => {
            if stage < STAGE_FINAL {
                FiringDecision::FinalWarning
            } else {
                FiringDecision::NoAction
            }
        }
        decision => decision,
    }
}

/// Whether the board holds back from sacking the manager of `club_id`: in the stint's dismissal
/// grace, or on course for the mandate of the edition being played (the off-course guard, D-2).
fn protected_from_dismissal(game: &Game, manager_id: &str, club_id: &str) -> bool {
    in_dismissal_grace(game, manager_id, club_id)
        || game
            .board
            .stints
            .iter()
            .find(|stint| {
                stint.ended_on.is_none()
                    && stint.manager_id == manager_id
                    && stint.club_id == club_id
            })
            .is_some_and(|stint| on_course_for_the_mandate(game, stint))
}

/// Whether `stint` is on course for the mandate of the edition being played, by the off-course
/// guard's rule: the board does not sack its manager while this holds. The season harness reads
/// it for each stint the board ends, on the day it ends.
pub fn on_course_for_the_mandate(game: &Game, stint: &domain::board::Stint) -> bool {
    crate::board_judgement::stint_on_course(game, stint)
}

/// Whether the open stint of `manager_id` at `club_id` is in its dismissal grace: judged on fewer
/// than [`DISMISSAL_GRACE_LEAGUE_MATCHES`] league matches. A spell already under way when the
/// board began counting, or one with no stint on record, is past it.
fn in_dismissal_grace(game: &Game, manager_id: &str, club_id: &str) -> bool {
    game.board
        .stints
        .iter()
        .find(|stint| {
            stint.ended_on.is_none() && stint.manager_id == manager_id && stint.club_id == club_id
        })
        .and_then(|stint| stint.league_matches_judged)
        .is_some_and(|judged| judged < DISMISSAL_GRACE_LEAGUE_MATCHES)
}

fn ladder_decision(satisfaction: u8, stage: u8) -> FiringDecision {
    if satisfaction > WARN_THRESHOLD {
        return if satisfaction >= SATISFIED_FROM && stage > 0 {
            FiringDecision::LiftWarning
        } else {
            FiringDecision::NoAction
        };
    }
    if satisfaction <= FIRE_THRESHOLD {
        if stage >= STAGE_WARNING {
            FiringDecision::Fire
        } else {
            FiringDecision::Warning
        }
    } else if satisfaction <= FINAL_WARN_THRESHOLD {
        if stage < STAGE_FINAL {
            FiringDecision::FinalWarning
        } else {
            FiringDecision::NoAction
        }
    } else if satisfaction <= WARN_THRESHOLD && stage < STAGE_WARNING {
        FiringDecision::Warning
    } else {
        FiringDecision::NoAction
    }
}

fn check_user_manager_firing(game: &mut Game) -> bool {
    let Some(club_id) = game.manager.team_id.clone() else {
        return false;
    };

    let satisfaction = game.manager.satisfaction;
    let stage = game.manager.warning_stage;
    let protected = protected_from_dismissal(game, &game.manager.id, &club_id);

    match firing_decision(satisfaction, stage, protected) {
        FiringDecision::Fire => {
            execute_firing(game);
            return true;
        }
        FiringDecision::Warning => send_warning(game),
        FiringDecision::FinalWarning => {
            send_final_warning(game);
        }
        FiringDecision::LiftWarning => game.manager.warning_stage = 0,
        FiringDecision::NoAction => {}
    }

    false
}

fn check_ai_manager_firings(game: &mut Game) {
    let user_manager_id = if game.manager_id.is_empty() {
        game.manager.id.clone()
    } else {
        game.manager_id.clone()
    };

    let ai_manager_ids: Vec<String> = game
        .managers
        .iter()
        .filter(|manager| manager.id != user_manager_id && manager.team_id.is_some())
        .map(|manager| manager.id.clone())
        .collect();

    for manager_id in ai_manager_ids {
        let Some(index) = game
            .managers
            .iter()
            .position(|manager| manager.id == manager_id)
        else {
            continue;
        };

        let manager = &game.managers[index];
        let (satisfaction, stage) = (manager.satisfaction, manager.warning_stage);
        let protected = manager
            .team_id
            .as_deref()
            .is_some_and(|club_id| protected_from_dismissal(game, &manager.id, club_id));

        match firing_decision(satisfaction, stage, protected) {
            FiringDecision::Warning => {
                game.managers[index].warning_stage = STAGE_WARNING;
            }
            FiringDecision::FinalWarning => {
                game.managers[index].warning_stage = STAGE_FINAL;
            }
            FiringDecision::Fire => {
                execute_ai_firing(game, index);
            }
            FiringDecision::LiftWarning => {
                game.managers[index].warning_stage = 0;
            }
            FiringDecision::NoAction => {}
        }
    }
}

fn execute_ai_firing(game: &mut Game, manager_index: usize) {
    let today = game.clock.today().to_iso();
    execute_ai_firing_on_date(game, manager_index, &today);
}

fn execute_ai_firing_on_date(game: &mut Game, manager_index: usize, today: &str) {
    let manager = game.managers[manager_index].clone();
    let team_id = manager.team_id.clone().unwrap_or_default();
    let team_name = game
        .teams
        .iter()
        .find(|team| team.id == team_id)
        .map(|team| team.name.clone())
        .unwrap_or_default();

    if let Some(team) = game.teams.iter_mut().find(|team| team.id == team_id) {
        team.manager_id = None;
    }

    game.managers[manager_index].fire(today);
    crate::board_state::close_stint(game, &manager.id, &team_id, today);
    // A stand-in was never a candidate: they go back to being only an assistant, so the directory
    // and the unemployed pool never list them while they wait for the season-end clear-out.
    if game.managers[manager_index].interim {
        let stand_in = game.managers.remove(manager_index);
        game.retired_managers.push(stand_in);
    }
    game.news.push(ai_managerial_change_article(
        &manager.id,
        &manager.display_name,
        &team_id,
        &team_name,
        today,
    ));
}

pub fn fire_ai_manager_for_team(game: &mut Game, team_id: &str, date: &str) -> bool {
    let user_manager_id = if game.manager_id.is_empty() {
        game.manager.id.clone()
    } else {
        game.manager_id.clone()
    };

    let Some(index) = game.managers.iter().position(|manager| {
        manager.id != user_manager_id && manager.team_id.as_deref() == Some(team_id)
    }) else {
        return false;
    };

    execute_ai_firing_on_date(game, index, date);
    true
}

fn ai_managerial_change_article(
    manager_id: &str,
    manager_name: &str,
    team_id: &str,
    team_name: &str,
    date: &str,
) -> NewsArticle {
    NewsArticle::new(
        format!("managerial_change_{}_{}", team_id, date),
        String::new(),
        String::new(),
        String::new(),
        date.to_string(),
        NewsCategory::ManagerialChange,
    )
    .with_teams(vec![team_id.to_string()])
    .with_i18n(
        "be.news.managerialChange.headline",
        "be.news.managerialChange.body",
        "be.source.leagueWire",
        params(&[
            ("team", team_name),
            ("manager", manager_name),
            ("managerId", manager_id),
        ]),
    )
}

fn execute_firing(game: &mut Game) {
    let today = game.clock.today().to_iso();
    let team_id = game.manager.team_id.clone().unwrap_or_default();
    let team_name = game
        .teams
        .iter()
        .find(|t| t.id == team_id)
        .map(|t| t.name.clone())
        .unwrap_or_default();

    // Clear manager from team
    if let Some(team) = game.teams.iter_mut().find(|t| t.id == team_id) {
        team.manager_id = None;
    }

    // Close career history and unassign
    game.manager
        .ensure_open_career_entry(&team_id, &team_name, &today);
    game.manager.fire(&today);
    let manager_id = game.manager.id.clone();
    crate::board_state::close_stint(game, &manager_id, &team_id, &today);

    // Send dismissal message (unique ID so it doesn't collide with a future firing at another club)
    let msg = InboxMessage::new(
        format!("{}_{}_{}", FIRED_ID_PREFIX, team_id, today),
        String::new(),
        String::new(),
        String::new(),
        today,
    )
    .with_category(MessageCategory::BoardDirective)
    .with_priority(MessagePriority::Urgent)
    .with_sender_role("")
    .with_i18n(
        "be.msg.boardFired.subject",
        "be.msg.boardFired.body",
        params(&[("team", &team_name)]),
    )
    .with_sender_i18n("be.sender.boardOfDirectors", "be.role.chairman");

    game.messages.push(msg);
}

fn send_warning(game: &mut Game) {
    let today = game.clock.today().to_iso();
    let team_id = game.manager.team_id.clone().unwrap_or_default();
    let team_name = game
        .teams
        .iter()
        .find(|t| t.id == team_id)
        .map(|t| t.name.clone())
        .unwrap_or_default();

    game.manager.warning_stage = STAGE_WARNING;

    let msg = InboxMessage::new(
        format!("{}_{}_{}", WARNING_ID_PREFIX, team_id, today),
        String::new(),
        String::new(),
        String::new(),
        today,
    )
    .with_category(MessageCategory::BoardDirective)
    .with_priority(MessagePriority::High)
    .with_sender_role("")
    .with_i18n(
        "be.msg.boardWarning.subject",
        warning_body(users_warning_cause(game, &team_id)),
        params(&[("team", &team_name)]),
    )
    .with_sender_i18n("be.sender.boardOfDirectors", "be.role.chairman");

    game.messages.push(msg);
}

fn send_final_warning(game: &mut Game) {
    let today = game.clock.today().to_iso();
    let team_id = game.manager.team_id.clone().unwrap_or_default();
    let team_name = game
        .teams
        .iter()
        .find(|t| t.id == team_id)
        .map(|t| t.name.clone())
        .unwrap_or_default();

    game.manager.warning_stage = STAGE_FINAL;

    let msg = InboxMessage::new(
        format!("{}_{}_{}", FINAL_WARNING_ID_PREFIX, team_id, today),
        String::new(),
        String::new(),
        String::new(),
        today,
    )
    .with_category(MessageCategory::BoardDirective)
    .with_priority(MessagePriority::Urgent)
    .with_sender_role("")
    .with_i18n(
        "be.msg.boardFinalWarning.subject",
        final_warning_body(users_warning_cause(game, &team_id)),
        params(&[("team", &team_name)]),
    )
    .with_sender_i18n("be.sender.boardOfDirectors", "be.role.chairman");

    game.messages.push(msg);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::GameClock;
    use domain::date::Day;
    use domain::manager::{Manager, ManagerCareerEntry};
    use domain::news::NewsCategory;
    use domain::team::Team;

    fn make_game(satisfaction: u8) -> Game {
        let clock = GameClock::new(Day::from_ymd(2026, 10, 15).unwrap().noon());
        let mut manager = Manager::new(
            "mgr1".to_string(),
            "Alex".to_string(),
            "Boss".to_string(),
            "1980-01-01".to_string(),
            "England".to_string(),
        );
        manager.hire("team1".to_string());
        manager.satisfaction = satisfaction;
        manager.career_history.push(ManagerCareerEntry {
            team_id: "team1".to_string(),
            team_name: "Test FC".to_string(),
            start_date: "2026-07-01".to_string(),
            end_date: None,
            matches: 10,
            wins: 2,
            draws: 3,
            losses: 5,
            best_league_position: Some(12),
            stint_id: None,
        });

        let mut team = Team::new(
            "team1".to_string(),
            "Test FC".to_string(),
            "TST".to_string(),
            "England".to_string(),
            "Testville".to_string(),
            "Test Ground".to_string(),
            20_000,
        );
        team.manager_id = Some("mgr1".to_string());

        Game::new(clock, manager, vec![team], vec![], vec![], vec![])
    }

    /// Puts `manager_id` on a stint at `club_id` begun today, judged on `judged` league matches.
    fn on_a_stint_judged_for(game: &mut Game, manager_id: &str, club_id: &str, judged: u32) {
        let today = game.clock.today().to_iso();
        let stint_id = crate::board_state::open_stint(game, manager_id, club_id, &today);
        let stint = game
            .board
            .stints
            .iter_mut()
            .find(|stint| stint.id == stint_id)
            .unwrap();
        stint.league_matches_judged = Some(judged);
    }

    /// An AI manager in charge of `club_id` at `satisfaction`, on a final warning.
    fn ai_manager_on_a_final_warning(id: &str, club_id: &str, satisfaction: u8) -> Manager {
        let mut manager = Manager::new(
            id.to_string(),
            "Marco".to_string(),
            "Rossi".to_string(),
            "1978-03-12".to_string(),
            "Italy".to_string(),
        );
        manager.hire(club_id.to_string());
        manager.satisfaction = satisfaction;
        manager.warning_stage = STAGE_FINAL;
        manager
    }

    /// Given the user nine league matches into a stint at team1, the board at 5 and a warning
    ///       already given
    /// When the board checks the user
    /// Then the user is not sacked, since no manager is dismissed in a stint's first ten league
    ///      matches, and the board's final warning still goes out
    #[test]
    fn the_user_is_not_sacked_in_a_stints_first_ten_league_matches() {
        let mut game = make_game(5);
        game.manager.warning_stage = STAGE_WARNING;
        on_a_stint_judged_for(&mut game, "mgr1", "team1", 9);

        let fired = check_manager_firing(&mut game);

        assert!(!fired);
        assert_eq!(game.manager.team_id.as_deref(), Some("team1"));
        assert_eq!(game.manager.warning_stage, STAGE_FINAL);
        assert!(
            game.messages
                .iter()
                .any(|message| message.id.starts_with(FINAL_WARNING_ID_PREFIX))
        );
    }

    /// Puts the open stint of `manager_id` at `club_id` on a league edition still being played,
    /// begun on 1 August, under a whole-edition mandate of 4 matches asking for 6 points with a
    /// floor of 4 (a tolerance of 2). The stint was judged on two home draws or results given as
    /// `(scored, conceded)`, each expected to bring 1.5 points; two matches remain.
    fn judged_on(game: &mut Game, manager_id: &str, club_id: &str, results: [(u8, u8); 2]) {
        use domain::board::{MandateKind, SeasonMandate};
        use domain::league::{
            ExpectedPoints, Fixture, FixtureCompetition, FixtureStatus, League, MatchResult,
        };
        let stint = game
            .board
            .stints
            .iter_mut()
            .find(|stint| stint.manager_id == manager_id && stint.ended_on.is_none())
            .unwrap();
        stint.started_on = "2026-08-01".to_string();
        let stint_id = stint.id;
        let competition_id = format!("league-{club_id}");
        let mut league = League::new(
            competition_id.clone(),
            "League".to_string(),
            2026,
            &[club_id.to_string(), "rival".to_string()],
        );
        let fixture = |day: &str, result: Option<(u8, u8)>| Fixture {
            id: format!("{competition_id}-{day}"),
            competition_id: competition_id.clone(),
            matchday: 1,
            date: day.to_string(),
            home_team_id: club_id.to_string(),
            away_team_id: "rival".to_string(),
            competition: FixtureCompetition::League,
            status: if result.is_some() {
                FixtureStatus::Completed
            } else {
                FixtureStatus::Scheduled
            },
            result: result.map(|(scored, conceded)| MatchResult {
                home_goals: scored,
                away_goals: conceded,
                expected_points: Some(ExpectedPoints {
                    home: 1.5,
                    away: 1.5,
                    home_stint: Some(stint_id),
                    away_stint: None,
                }),
                ..MatchResult::default()
            }),
            postponement: None,
        };
        league.fixtures = vec![
            fixture("2026-08-10", Some(results[0])),
            fixture("2026-08-17", Some(results[1])),
            fixture("2026-11-01", None),
            fixture("2026-11-08", None),
        ];
        game.board.mandates.push(SeasonMandate {
            club_id: club_id.to_string(),
            competition_id,
            season: 2026,
            kind: MandateKind::FullEdition,
            position_target: None,
            points_floor: 4,
            requested_points: 6.0,
            games: 4,
            ..SeasonMandate::default()
        });
        game.competitions.push(league);
    }

    /// Given the user and an AI manager each past the grace at 5 on a final warning, each judged
    ///       on two draws expected to bring 3 points: 2 points, on course down to 3 less the
    ///       tolerance of 2 pro rata
    /// When the boards check them
    /// Then neither is sacked: a manager on course for the mandate keeps the job (D-2), by one rule
    ///      for the user and the AI
    #[test]
    fn a_manager_on_course_for_the_mandate_is_not_sacked() {
        let mut game = make_game(5);
        game.manager.warning_stage = STAGE_FINAL;
        game.managers = vec![
            game.manager.clone(),
            ai_manager_on_a_final_warning("mgr2", "team2", 5),
        ];
        on_a_stint_judged_for(&mut game, "mgr1", "team1", 12);
        on_a_stint_judged_for(&mut game, "mgr2", "team2", 12);
        judged_on(&mut game, "mgr1", "team1", [(1, 1), (1, 1)]);
        judged_on(&mut game, "mgr2", "team2", [(1, 1), (1, 1)]);

        assert!(!check_manager_firing(&mut game));

        assert_eq!(game.manager.team_id.as_deref(), Some("team1"));
        let mgr2 = game.managers.iter().find(|manager| manager.id == "mgr2");
        assert_eq!(
            mgr2.and_then(|manager| manager.team_id.as_deref()),
            Some("team2")
        );
    }

    /// Given the same, each judged on a defeat and a draw: 1 point, under 2
    /// When the boards check them
    /// Then both are sacked: off course, the ladder decides as before
    #[test]
    fn a_manager_off_course_for_the_mandate_is_sacked() {
        let mut game = make_game(5);
        game.manager.warning_stage = STAGE_FINAL;
        game.managers = vec![
            game.manager.clone(),
            ai_manager_on_a_final_warning("mgr2", "team2", 5),
        ];
        on_a_stint_judged_for(&mut game, "mgr1", "team1", 12);
        on_a_stint_judged_for(&mut game, "mgr2", "team2", 12);
        judged_on(&mut game, "mgr1", "team1", [(0, 1), (1, 1)]);
        judged_on(&mut game, "mgr2", "team2", [(0, 1), (1, 1)]);

        assert!(check_manager_firing(&mut game));

        let mgr2 = game.managers.iter().find(|manager| manager.id == "mgr2");
        assert_eq!(mgr2.and_then(|manager| manager.team_id.clone()), None);
    }

    /// Puts the open stint of `manager_id` at `club_id`, begun on 1 August, between the two
    /// phases of a split season, each under a whole-edition mandate of 2 matches asking for 3
    /// points with a floor of 2. The first phase is complete, lost twice where 1.5 points were
    /// expected each time: off course. The second has its mandate already set and no match played.
    fn between_the_phases_of_a_split_season(game: &mut Game, manager_id: &str, club_id: &str) {
        use domain::board::{MandateKind, SeasonMandate};
        use domain::league::{
            ExpectedPoints, Fixture, FixtureCompetition, FixtureStatus, League, MatchResult,
        };
        let stint = game
            .board
            .stints
            .iter_mut()
            .find(|stint| stint.manager_id == manager_id && stint.ended_on.is_none())
            .unwrap();
        stint.started_on = "2026-08-01".to_string();
        let stint_id = stint.id;
        let phase = |number: u8, played: bool| {
            let competition_id = format!("league-{club_id}-{number}");
            let mut league = League::new(
                competition_id.clone(),
                format!("Phase {number}"),
                2026,
                &[club_id.to_string(), "rival".to_string()],
            );
            let dates = if played {
                ["2026-08-10", "2026-11-08"]
            } else {
                ["2027-01-10", "2027-01-17"]
            };
            league.fixtures = dates
                .iter()
                .enumerate()
                .map(|(leg, date)| {
                    let at_home = leg == 0;
                    let (home, away) = if at_home {
                        (club_id.to_string(), "rival".to_string())
                    } else {
                        ("rival".to_string(), club_id.to_string())
                    };
                    Fixture {
                        id: format!("{competition_id}-{date}"),
                        competition_id: competition_id.clone(),
                        matchday: 1,
                        date: (*date).to_string(),
                        home_team_id: home,
                        away_team_id: away,
                        competition: FixtureCompetition::League,
                        status: if played {
                            FixtureStatus::Completed
                        } else {
                            FixtureStatus::Scheduled
                        },
                        result: played.then(|| MatchResult {
                            home_goals: u8::from(!at_home),
                            away_goals: u8::from(at_home),
                            expected_points: Some(ExpectedPoints {
                                home: 1.5,
                                away: 1.5,
                                home_stint: at_home.then_some(stint_id),
                                away_stint: (!at_home).then_some(stint_id),
                            }),
                            ..MatchResult::default()
                        }),
                        postponement: None,
                    }
                })
                .collect();
            let mandate = SeasonMandate {
                club_id: club_id.to_string(),
                competition_id,
                season: 2026,
                kind: MandateKind::FullEdition,
                position_target: None,
                points_floor: 2,
                requested_points: 3.0,
                games: 2,
                ..SeasonMandate::default()
            };
            (league, mandate)
        };
        for (league, mandate) in [phase(1, true), phase(2, false)] {
            game.board.mandates.push(mandate);
            game.competitions.push(league);
        }
        assert!(crate::end_of_season::is_league_complete(
            &game.competitions[game.competitions.len() - 2]
        ));
    }

    /// The user and an AI manager each past the grace at 5 on a final warning, between the phases
    /// of a split season whose first they lost and whose second has not begun, on `today`.
    fn sacked_between_the_phases_on(today: (i32, u32, u32)) -> (bool, Game) {
        let mut game = make_game(5);
        game.clock = GameClock::new(Day::from_ymd(today.0, today.1, today.2).unwrap().noon());
        game.manager.warning_stage = STAGE_FINAL;
        game.managers = vec![
            game.manager.clone(),
            ai_manager_on_a_final_warning("mgr2", "team2", 5),
        ];
        on_a_stint_judged_for(&mut game, "mgr1", "team1", 12);
        on_a_stint_judged_for(&mut game, "mgr2", "team2", 12);
        between_the_phases_of_a_split_season(&mut game, "mgr1", "team1");
        between_the_phases_of_a_split_season(&mut game, "mgr2", "team2");
        let fired = check_manager_firing(&mut game);
        (fired, game)
    }

    /// Given the user and an AI manager on a final warning past the grace, on the day their split
    ///       season's first phase completes, off course in it, the second phase's mandate set and
    ///       none of its matches played
    /// When the boards check them
    /// Then both are sacked: a phase not yet begun holds no pace to be on course for (#1620)
    #[test]
    fn a_split_seasons_next_phase_does_not_protect_a_manager_on_the_first_phases_last_day() {
        let (fired, game) = sacked_between_the_phases_on((2026, 11, 8));

        assert!(fired);
        assert_eq!(game.manager.team_id, None);
        let mgr2 = game.managers.iter().find(|manager| manager.id == "mgr2");
        assert_eq!(mgr2.and_then(|manager| manager.team_id.clone()), None);
    }

    /// Given the same in the gap between the phases, weeks before the second begins
    /// When the boards check them
    /// Then both are sacked
    #[test]
    fn a_split_seasons_next_phase_does_not_protect_a_manager_in_the_gap_before_it() {
        let (fired, game) = sacked_between_the_phases_on((2026, 12, 1));

        assert!(fired);
        assert_eq!(game.manager.team_id, None);
        let mgr2 = game.managers.iter().find(|manager| manager.id == "mgr2");
        assert_eq!(mgr2.and_then(|manager| manager.team_id.clone()), None);
    }

    /// Given the user ten league matches into a stint, the board at 5 and on a final warning
    /// When the board checks the user
    /// Then the grace is over and the board sacks the user
    #[test]
    fn the_user_is_sacked_once_ten_league_matches_are_judged() {
        let mut game = make_game(5);
        game.manager.warning_stage = STAGE_FINAL;
        on_a_stint_judged_for(&mut game, "mgr1", "team1", 10);

        assert!(check_manager_firing(&mut game));
        assert!(game.manager.team_id.is_none());
    }

    /// Given two AI managers at 5 on a final warning, one nine league matches into a stint and
    ///       one ten
    /// When the boards check them
    /// Then the first keeps the job and the second is sacked: the user's grace, by the same rule
    #[test]
    fn an_ai_manager_has_the_same_grace_as_the_user() {
        let mut game = make_game(60);
        game.managers = vec![
            game.manager.clone(),
            ai_manager_on_a_final_warning("mgr2", "team2", 5),
            ai_manager_on_a_final_warning("mgr3", "team3", 5),
        ];
        on_a_stint_judged_for(&mut game, "mgr2", "team2", 9);
        on_a_stint_judged_for(&mut game, "mgr3", "team3", 10);

        check_manager_firing(&mut game);

        let club_of = |id: &str| {
            game.managers
                .iter()
                .find(|manager| manager.id == id)
                .and_then(|manager| manager.team_id.clone())
        };
        assert_eq!(club_of("mgr2").as_deref(), Some("team2"));
        assert_eq!(club_of("mgr3"), None);
    }

    /// Given the user on a final warning at 5, on a spell already under way when the board began
    ///       counting league matches (a save from before the count)
    /// When the board checks the user
    /// Then the user is past the grace and is sacked, as before the grace existed
    #[test]
    fn a_spell_under_way_before_the_count_is_past_its_grace() {
        let mut game = make_game(5);
        game.manager.warning_stage = STAGE_FINAL;
        on_a_stint_judged_for(&mut game, "mgr1", "team1", 0);
        for stint in &mut game.board.stints {
            stint.league_matches_judged = None;
        }

        assert!(check_manager_firing(&mut game));
    }

    /// Given a save from before career history existed: the manager has a club, an empty history
    /// and no matches on record, because `matches_managed` only grows at season end
    /// When the board sacks the manager in that first season
    /// Then the career stage is Unemployed (job offers), not AwaitingClub (any club for free).
    #[test]
    fn a_pre_history_save_sacked_in_its_first_season_is_unemployed() {
        let mut game = make_game(0);
        game.manager.career_history.clear();
        game.manager.career_stats.matches_managed = 0;

        execute_firing(&mut game);

        assert_eq!(
            crate::career_stage::career_stage(&game),
            crate::career_stage::CareerStage::Unemployed
        );
        let entry = game
            .manager
            .career_history
            .first()
            .expect("backfilled entry");
        assert_eq!(entry.team_id, "team1");
        assert_eq!(entry.team_name, "Test FC");
        assert_eq!(entry.end_date.as_deref(), Some("2026-10-15"));
    }

    #[test]
    fn no_action_when_satisfaction_above_warning_threshold() {
        let mut game = make_game(50);
        let fired = check_manager_firing(&mut game);
        assert!(!fired);
        assert!(game.manager.team_id.is_some());
        assert!(game.messages.is_empty());
    }

    fn pressure(results: i32, finance: i32, review: i32) -> BoardPressure {
        BoardPressure {
            results,
            finance,
            review,
            drift: 0,
        }
    }

    /// Given falls since the board was last satisfied split between results and finances
    /// When the board names the cause
    /// Then both when each is at least a third of the fall, otherwise the larger; a season review
    ///      counts with the results, and a record with no fall names results (maintainer, 15 Dec)
    #[test]
    fn the_board_blames_both_from_a_third_of_the_fall_each_and_otherwise_the_larger() {
        let named = |results, finance, review| warning_cause(&pressure(results, finance, review));

        assert_eq!(named(-10, -5, 0), WarningCause::Both);
        assert_eq!(named(-11, -5, 0), WarningCause::Results);
        assert_eq!(named(-5, -10, 0), WarningCause::Both);
        assert_eq!(named(-5, -11, 0), WarningCause::Finances);
        assert_eq!(named(0, -8, -16), WarningCause::Both);
        assert_eq!(named(4, -12, 0), WarningCause::Finances);
        assert_eq!(named(0, 0, 0), WarningCause::Results);
    }

    /// Puts the user on a stint at team1 whose record holds `record`.
    fn users_record(game: &mut Game, record: BoardPressure) {
        let stint_id = crate::board_state::open_stint(game, "mgr1", "team1", "2026-07-01");
        let stint = game
            .board
            .stints
            .iter_mut()
            .find(|stint| stint.id == stint_id)
            .unwrap();
        stint.pressure = record;
    }

    /// Given the user's board at 25, its fall since it was last satisfied mostly finance charges
    /// When the board warns the user
    /// Then the letter blames the club's finances, not its results
    #[test]
    fn a_warning_for_a_fall_mostly_from_finances_blames_the_finances() {
        let mut game = make_game(25);
        users_record(&mut game, pressure(-4, -20, 0));

        check_manager_firing(&mut game);

        assert_eq!(
            game.messages[0].body_key.as_deref(),
            Some("be.msg.boardWarning.bodyFinances")
        );
    }

    /// Given the user's board at 18 after a warning, its fall split evenly between results and
    ///       finances
    /// When the board gives its final warning
    /// Then the letter blames both
    #[test]
    fn a_final_warning_for_a_split_fall_blames_both() {
        let mut game = make_game(18);
        game.manager.warning_stage = STAGE_WARNING;
        users_record(&mut game, pressure(-12, -12, 0));

        check_manager_firing(&mut game);

        let letter = game
            .messages
            .iter()
            .find(|message| message.id.starts_with(FINAL_WARNING_ID_PREFIX))
            .unwrap();
        assert_eq!(
            letter.body_key.as_deref(),
            Some("be.msg.boardFinalWarning.bodyBoth")
        );
    }

    #[test]
    fn warning_sent_at_warning_threshold() {
        let mut game = make_game(25);
        let fired = check_manager_firing(&mut game);
        assert!(!fired);
        assert!(game.manager.team_id.is_some());
        assert_eq!(game.messages.len(), 1);
        assert!(game.messages[0].id.starts_with(WARNING_ID_PREFIX));
        assert_eq!(game.messages[0].priority, MessagePriority::High);
        assert_eq!(
            game.messages[0].subject_key.as_deref(),
            Some("be.msg.boardWarning.subject")
        );
        assert_eq!(
            game.messages[0].body_key.as_deref(),
            Some("be.msg.boardWarning.body")
        );
        assert_eq!(
            game.messages[0].sender_key.as_deref(),
            Some("be.sender.boardOfDirectors")
        );
        assert_eq!(
            game.messages[0].sender_role_key.as_deref(),
            Some("be.role.chairman")
        );
        assert_eq!(game.manager.warning_stage, STAGE_WARNING);
    }

    #[test]
    fn final_warning_sent_at_final_warning_threshold() {
        let mut game = make_game(18);
        let fired = check_manager_firing(&mut game);
        assert!(!fired);
        assert!(game.manager.team_id.is_some());
        assert_eq!(game.messages.len(), 1);
        assert!(game.messages[0].id.starts_with(FINAL_WARNING_ID_PREFIX));
        assert_eq!(game.messages[0].priority, MessagePriority::Urgent);
        assert_eq!(
            game.messages[0].subject_key.as_deref(),
            Some("be.msg.boardFinalWarning.subject")
        );
        assert_eq!(
            game.messages[0].body_key.as_deref(),
            Some("be.msg.boardFinalWarning.body")
        );
        assert_eq!(game.manager.warning_stage, STAGE_FINAL);
    }

    #[test]
    fn not_fired_at_fire_threshold_without_prior_warning() {
        let mut game = make_game(5);
        let fired = check_manager_firing(&mut game);
        assert!(!fired);
        assert!(game.manager.team_id.is_some());
        // Should send the initial warning first (normal progression)
        assert_eq!(game.messages.len(), 1);
        assert!(game.messages[0].id.starts_with(WARNING_ID_PREFIX));
    }

    #[test]
    fn fired_at_fire_threshold_with_prior_warning() {
        let mut game = make_game(5);
        game.manager.warning_stage = STAGE_WARNING;

        let fired = check_manager_firing(&mut game);
        assert!(fired);
        assert!(game.manager.team_id.is_none());
        assert_eq!(game.messages.len(), 1);
        assert!(game.messages[0].id.starts_with(FIRED_ID_PREFIX));
        assert_eq!(game.messages[0].priority, MessagePriority::Urgent);
        assert_eq!(
            game.messages[0].subject_key.as_deref(),
            Some("be.msg.boardFired.subject")
        );
        assert_eq!(
            game.messages[0].body_key.as_deref(),
            Some("be.msg.boardFired.body")
        );
        assert_eq!(
            game.messages[0].sender_key.as_deref(),
            Some("be.sender.boardOfDirectors")
        );
        assert_eq!(
            game.messages[0].sender_role_key.as_deref(),
            Some("be.role.chairman")
        );
    }

    #[test]
    fn career_history_closed_on_firing() {
        let mut game = make_game(5);
        game.manager.warning_stage = STAGE_FINAL;

        check_manager_firing(&mut game);
        let entry = &game.manager.career_history[0];
        assert_eq!(entry.end_date, Some("2026-10-15".to_string()));
    }

    /// Given the user in charge of team1, on a board stint since 1 July 2026, on a final warning
    /// When the board sacks him on 15 October 2026
    /// Then his stint ends that day
    #[test]
    fn the_users_sacking_closes_his_board_stint() {
        let mut game = make_game(5);
        game.manager.warning_stage = STAGE_FINAL;
        let stint_id = crate::board_state::open_stint(&mut game, "mgr1", "team1", "2026-07-01");
        // Fifteen weeks into the spell, the dismissal grace is long over.
        on_a_stint_judged_for(&mut game, "mgr1", "team1", DISMISSAL_GRACE_LEAGUE_MATCHES);

        check_manager_firing(&mut game);

        let stint = game
            .board
            .stints
            .iter()
            .find(|stint| stint.id == stint_id)
            .unwrap();
        assert_eq!(stint.ended_on.as_deref(), Some("2026-10-15"));
    }

    #[test]
    fn team_manager_id_cleared_on_firing() {
        let mut game = make_game(5);
        game.manager.warning_stage = STAGE_WARNING;

        check_manager_firing(&mut game);
        assert!(game.teams[0].manager_id.is_none());
    }

    #[test]
    fn warning_stage_does_not_carry_across_clubs() {
        // Manager previously warned/fired at an old club; after re-hire,
        // a new ≤10 satisfaction drop must not instantly fire them.
        let mut game = make_game(5);
        game.manager.warning_stage = 0; // simulate fresh hire
        let fired = check_manager_firing(&mut game);
        assert!(!fired);
        assert!(game.manager.team_id.is_some());
        assert_eq!(game.messages.len(), 1);
        assert!(game.messages[0].id.starts_with(WARNING_ID_PREFIX));
    }

    /// Given a manager on a final warning whose board climbs back to 50, then slides to 24
    /// When the board checks him at 50 and again at 24
    /// Then at 50, satisfied, the warning lapses, and at 24 he gets a fresh warning and keeps his job (the old
    ///      warning stayed on record, so 24 brought no letter and 10 would have sacked him unwarned)
    #[test]
    fn a_manager_who_recovers_is_warned_afresh_when_he_slips_again() {
        let mut game = make_game(50);
        game.manager.warning_stage = STAGE_FINAL;

        check_manager_firing(&mut game);
        assert_eq!(game.manager.warning_stage, 0);
        assert!(game.messages.is_empty());

        game.manager.satisfaction = 24;
        let fired = check_manager_firing(&mut game);

        assert!(!fired);
        assert_eq!(game.manager.warning_stage, STAGE_WARNING);
        let ids: Vec<&str> = game.messages.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, vec![format!("{WARNING_ID_PREFIX}_team1_2026-10-15")]);
    }

    /// Given a warned manager whose board is at 25, 26, 40 or 49
    /// When the board checks him
    /// Then the warning stands and no second letter is sent: the board forgives only once it is
    ///      satisfied, at 50
    #[test]
    fn a_warning_stands_until_the_board_is_satisfied_again() {
        for satisfaction in [25, 26, 40, 49] {
            let mut game = make_game(satisfaction);
            game.manager.warning_stage = STAGE_WARNING;

            check_manager_firing(&mut game);

            assert_eq!(
                game.manager.warning_stage, STAGE_WARNING,
                "at {satisfaction}"
            );
            assert!(game.messages.is_empty(), "at {satisfaction}");
        }
    }

    /// Given two AI managers on a final warning, one whose board is back to 50 and one at 49
    /// When the boards check their managers
    /// Then the first's warning lapses and the second's stands: one rule for the user and every AI
    ///      manager
    #[test]
    fn an_ai_managers_warning_lapses_when_his_board_recovers() {
        let mut game = make_game(60);
        let mut ai_manager = Manager::new(
            "mgr2".to_string(),
            "Marco".to_string(),
            "Rossi".to_string(),
            "1978-03-12".to_string(),
            "Italy".to_string(),
        );
        ai_manager.hire("team2".to_string());
        ai_manager.satisfaction = 50;
        ai_manager.warning_stage = STAGE_FINAL;
        let mut still_warned = ai_manager.clone();
        still_warned.id = "mgr3".to_string();
        still_warned.hire("team3".to_string());
        // A hire clears the warning stage, so his final warning is set after it.
        still_warned.warning_stage = STAGE_FINAL;
        still_warned.satisfaction = 49;
        game.managers = vec![game.manager.clone(), ai_manager, still_warned];

        check_manager_firing(&mut game);

        let stage_of = |id: &str| {
            game.managers
                .iter()
                .find(|m| m.id == id)
                .map(|m| m.warning_stage)
        };
        assert_eq!(stage_of("mgr2"), Some(0));
        assert_eq!(stage_of("mgr3"), Some(STAGE_FINAL));
    }

    #[test]
    fn warning_message_ids_are_unique_per_club_and_date() {
        let mut game = make_game(25);
        check_manager_firing(&mut game);
        let first_id = game.messages[0].id.clone();
        assert!(first_id.contains("team1"));
        assert!(first_id.contains("2026-10-15"));
    }

    #[test]
    fn warning_deduplication() {
        let mut game = make_game(25);
        check_manager_firing(&mut game);
        assert_eq!(game.messages.len(), 1);
        // Call again — should not add a second warning
        check_manager_firing(&mut game);
        assert_eq!(game.messages.len(), 1);
    }

    #[test]
    fn no_action_when_manager_has_no_team() {
        let mut game = make_game(5);
        game.manager.team_id = None;
        let fired = check_manager_firing(&mut game);
        assert!(!fired);
        assert!(game.messages.is_empty());
    }

    /// Given an AI manager named Marco Rossi and known as Il Professore
    /// When his club sacks him
    /// Then the news calls him Il Professore
    #[test]
    fn the_news_of_a_sacking_names_the_manager_as_he_is_known() {
        let mut game = make_game(60);
        let mut sacked = ai_manager_on_a_final_warning("mgr2", "team2", 5);
        sacked.set_known_as(Some("Il Professore".to_string()));
        game.managers = vec![game.manager.clone(), sacked];

        assert!(fire_ai_manager_for_team(&mut game, "team2", "2026-10-15"));

        assert_eq!(game.news.len(), 1);
        assert_eq!(game.news[0].i18n_params["manager"], "Il Professore");
    }

    #[test]
    fn ai_manager_firing_generates_news_without_firing_user_manager() {
        let mut game = make_game(60);

        let mut ai_team = Team::new(
            "team2".to_string(),
            "Rival FC".to_string(),
            "RIV".to_string(),
            "England".to_string(),
            "Riverton".to_string(),
            "Rival Ground".to_string(),
            18_000,
        );
        ai_team.manager_id = Some("mgr2".to_string());
        game.teams.push(ai_team);

        let mut ai_manager = Manager::new(
            "mgr2".to_string(),
            "Marco".to_string(),
            "Rossi".to_string(),
            "1978-03-12".to_string(),
            "Italy".to_string(),
        );
        ai_manager.hire("team2".to_string());
        ai_manager.satisfaction = 5;
        ai_manager.warning_stage = STAGE_WARNING;

        game.managers = vec![game.manager.clone(), ai_manager];

        let fired = check_manager_firing(&mut game);

        assert!(!fired, "AI firings should not report the user as fired");
        assert_eq!(game.manager.team_id, Some("team1".to_string()));
        assert!(
            game.teams
                .iter()
                .find(|team| team.id == "team2")
                .and_then(|team| team.manager_id.clone())
                .is_none(),
            "The AI club should become vacant after the firing"
        );
        assert!(
            game.managers
                .iter()
                .find(|manager| manager.id == "mgr2")
                .and_then(|manager| manager.team_id.clone())
                .is_none(),
            "The fired AI manager should no longer be attached to the club"
        );
        assert!(
            game.news.iter().any(|article| {
                article.category == NewsCategory::ManagerialChange
                    && article.team_ids.contains(&"team2".to_string())
                    && article.headline.is_empty()
                    && article.body.is_empty()
                    && article.source.is_empty()
                    && article.headline_key.as_deref() == Some("be.news.managerialChange.headline")
                    && article.body_key.as_deref() == Some("be.news.managerialChange.body")
                    && article.source_key.as_deref() == Some("be.source.leagueWire")
            }),
            "An AI managerial dismissal should create a managerial-change news article"
        );
    }
}
