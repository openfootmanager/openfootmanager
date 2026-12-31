//! The board's memory of who has managed which club: stints, opened at every appointment and
//! closed at every departure, for the user's manager and the AI's alike.
//!
//! A stint is told apart from the career entry it mirrors by its id, which is never reused: a
//! manager who leaves a club and comes back has two stints there, and a rule that judges "this
//! manager at this club" can tell them apart. Nothing reads stints yet; they are kept so that
//! later rules have the history from the day this code ships.

use crate::game::Game;
use domain::board::{BoardPressure, BoardState, PressureCause, Stint};

/// Adoption step 1: a career begun before stints existed gets one for every club that has a
/// manager now. Steps are cumulative; each later one is a constant below this one and a branch
/// in [`adopt`].
pub(crate) const ADOPTION_STEP_STINTS: u32 = 1;
/// The step that records where a loaded save's income history starts.
const ADOPTION_STEP_INCOME_HISTORY: u32 = 2;

/// The step a game made now starts at: nothing to adopt.
pub(crate) const CURRENT_ADOPTION_VERSION: u32 = ADOPTION_STEP_INCOME_HISTORY;

/// Opens a stint for `manager_id` at `club_id`, taking effect `on` (`YYYY-MM-DD`), and writes its
/// id on the manager's open career entry at that club. Returns the id.
///
/// A manager already on an open stint at that club keeps it (its id is returned and nothing is
/// added), so a path that runs twice cannot double-book him.
pub(crate) fn open_stint(game: &mut Game, manager_id: &str, club_id: &str, on: &str) -> u64 {
    let id = match game.board.stints.iter().find(|stint| {
        stint.ended_on.is_none() && stint.manager_id == manager_id && stint.club_id == club_id
    }) {
        Some(open) => open.id,
        None => {
            let id = game.board.next_stint_id;
            game.board.next_stint_id += 1;
            game.board.stints.push(Stint {
                id,
                manager_id: manager_id.to_string(),
                club_id: club_id.to_string(),
                started_on: on.to_string(),
                league_matches_judged: Some(0),
                ..Stint::default()
            });
            id
        }
    };
    tag_career_entry(game, manager_id, club_id, id);
    id
}

/// As [`open_stint`], for an appointment made in the day's tail, after that day's matches: the
/// new stint answers for its club's fixtures from the next day. An open stint already there is
/// returned as it is.
pub(crate) fn open_stint_after_the_days_matches(
    game: &mut Game,
    manager_id: &str,
    club_id: &str,
    on: &str,
) -> u64 {
    let first_new_id = game.board.next_stint_id;
    let id = open_stint(game, manager_id, club_id, on);
    if id >= first_new_id
        && let Some(stint) = game.board.stints.iter_mut().find(|stint| stint.id == id)
    {
        stint.opened_after_the_days_matches = true;
    }
    id
}

/// Whether the manager of `stint` answers for a fixture dated `date`: one on a later day, or one on
/// the day the stint opened unless it opened after that day's matches (an AI appointment in the
/// day's tail). The one rule for the board's mandates and for its judgement of each result.
pub(crate) fn answers_for(stint: &Stint, date: &str) -> bool {
    let day = date.get(..10).unwrap_or(date);
    let started = stint.started_on.as_str();
    day > started || (day == started && !stint.opened_after_the_days_matches)
}

/// The id of the open stint of `manager_id` at `club_id`, if there is one.
pub(crate) fn open_stint_id(board: &BoardState, manager_id: &str, club_id: &str) -> Option<u64> {
    board
        .stints
        .iter()
        .find(|stint| {
            stint.ended_on.is_none() && stint.manager_id == manager_id && stint.club_id == club_id
        })
        .map(|stint| stint.id)
}

/// Records on open stint `stint_id` that its board moved by `change` for `cause`, leaving its
/// manager's satisfaction at `satisfaction` (#1512). The record is of the fall since the board was
/// last satisfied, so a board satisfied now (from `firing::SATISFIED_FROM`) starts it afresh. The
/// one writer of [`Stint::pressure`], for the user's stint and every AI manager's.
pub(crate) fn record_pressure(
    game: &mut Game,
    stint_id: u64,
    cause: PressureCause,
    change: i32,
    satisfaction: u8,
) {
    let Some(stint) = game
        .board
        .stints
        .iter_mut()
        .find(|stint| stint.id == stint_id && stint.ended_on.is_none())
    else {
        return;
    };
    if satisfaction >= crate::firing::SATISFIED_FROM {
        stint.pressure = BoardPressure::default();
    } else {
        stint.pressure.add(cause, change);
    }
}

/// Ends the open stint of `manager_id` at `club_id`, if there is one.
pub(crate) fn close_stint(game: &mut Game, manager_id: &str, club_id: &str, on: &str) {
    if let Some(open) = game.board.stints.iter_mut().find(|stint| {
        stint.ended_on.is_none() && stint.manager_id == manager_id && stint.club_id == club_id
    }) {
        open.ended_on = Some(on.to_string());
    }
}

/// Writes `stint_id` on the open career entry at `club_id` of every record of the manager: the
/// user's manager is `game.manager` and has a copy in `game.managers` that
/// `Game::sync_user_manager_record` would otherwise overwrite the tag with.
fn tag_career_entry(game: &mut Game, manager_id: &str, club_id: &str, stint_id: u64) {
    let records = std::iter::once(&mut game.manager)
        .chain(game.managers.iter_mut())
        .filter(|manager| manager.id == manager_id);
    for manager in records {
        if let Some(entry) = manager.current_stint_mut(club_id) {
            entry.stint_id = Some(stint_id);
        }
    }
}

/// When a stint opened for a manager already in post starts.
#[derive(Clone, Copy, PartialEq, Eq)]
enum StintStart {
    /// On the day the manager's open career entry at the club started (today when there is none),
    /// for a manager the board first sees already in post: in a world built with its managers in
    /// post (a snapshot, a package), or in a save written before the board existed. He was in
    /// charge before the board counted anything, so the stint is past its dismissal grace even
    /// when no career entry says since when; the grace is for an appointment.
    InPost,
    /// Today, the first day of a new career begun from a save. The managers it keeps in post are
    /// incumbents, past the grace like [`StintStart::InPost`]; the user's own stint is the new
    /// career's appointment, and counts from nought.
    NewCareer,
}

/// Opens a stint for every club whose manager has none open, dated from that manager's open
/// career entry (today when he has none) and past the dismissal grace: the board first sees him
/// already in post. Returns whether it opened any.
pub(crate) fn open_missing_stints(game: &mut Game) -> bool {
    open_stints_for_managers_in_post(game, StintStart::InPost)
}

fn open_stints_for_managers_in_post(game: &mut Game, start: StintStart) -> bool {
    let today = game.clock.current_date.format("%Y-%m-%d").to_string();
    let missing: Vec<(String, String, String)> = game
        .teams
        .iter()
        .filter_map(|team| {
            let manager_id = team.manager_id.as_deref()?;
            let manager = game.manager_by_id(manager_id)?;
            let has_open_stint = game.board.stints.iter().any(|stint| {
                stint.ended_on.is_none()
                    && stint.manager_id == manager_id
                    && stint.club_id == team.id
            });
            if has_open_stint {
                return None;
            }
            let started_on = match start {
                StintStart::InPost => manager
                    .current_stint(&team.id)
                    .map_or_else(|| today.clone(), |entry| entry.start_date.clone()),
                StintStart::NewCareer => today.clone(),
            };
            Some((manager_id.to_string(), team.id.clone(), started_on))
        })
        .collect();
    let opened = !missing.is_empty();
    for (manager_id, club_id, started_on) in missing {
        let id = open_stint(game, &manager_id, &club_id, &started_on);
        let incumbent = match start {
            StintStart::InPost => true,
            StintStart::NewCareer => manager_id != game.manager.id,
        };
        if incumbent {
            mark_under_way(game, id);
        }
    }
    opened
}

/// Marks stint `stint_id` as a spell already under way before the board counted its league
/// matches, so it is past its dismissal grace: the manager has been in charge since before today.
fn mark_under_way(game: &mut Game, stint_id: u64) {
    if let Some(stint) = game
        .board
        .stints
        .iter_mut()
        .find(|stint| stint.id == stint_id)
    {
        stint.league_matches_judged = None;
    }
}

/// Counts one more judged league match for the open stint `stint_id`, the matches the board's
/// dismissal grace is measured in. A stint already past its grace (`None`) stays so.
pub(crate) fn count_judged_league_match(game: &mut Game, stint_id: u64) {
    if let Some(judged) = game
        .board
        .stints
        .iter_mut()
        .find(|stint| stint.id == stint_id && stint.ended_on.is_none())
        .and_then(|stint| stint.league_matches_judged.as_mut())
    {
        *judged = judged.saturating_add(1);
    }
}

/// Brings a game written before the board existed up to the current state, one step at a time.
/// Returns whether anything changed, so a caller knows to save. Run on load, before any path that
/// appoints a manager, so the managers already in post are adopted with their real start dates.
pub fn adopt(game: &mut Game) -> bool {
    let mut changed = false;
    if game.board.adoption_version < ADOPTION_STEP_STINTS {
        open_missing_stints(game);
        game.board.adoption_version = ADOPTION_STEP_STINTS;
        changed = true;
    }
    if game.board.adoption_version < ADOPTION_STEP_INCOME_HISTORY {
        // A journal backfilled from the old ledgers holds no gates and no sponsor money, and one
        // an earlier build backfilled is not told apart from a complete one: take today.
        game.board.income_history_from =
            Some(game.clock.current_date.format("%Y-%m-%d").to_string());
        game.board.adoption_version = ADOPTION_STEP_INCOME_HISTORY;
        changed = true;
    }
    changed
}

/// Starts the board afresh for a new career begun from a save. The old career's stints and
/// forecasts are dropped; every career entry forgets the stint it named, because a fresh board
/// hands the same ids out again; and each manager in post gets a stint from today, the new
/// career's first day, since his career entry may date from later in the old career.
///
/// A user still in charge of a club whose history the new career cleared gets an open spell there
/// from today first, so his stint has an entry to name it.
pub fn restart(game: &mut Game) {
    forget_career_stint_ids(game);
    game.board = BoardState {
        adoption_version: CURRENT_ADOPTION_VERSION,
        ..BoardState::default()
    };
    if let Some(club_id) = game.manager.team_id.clone() {
        let today = game.clock.current_date.format("%Y-%m-%d").to_string();
        let club_name = game
            .teams
            .iter()
            .find(|team| team.id == club_id)
            .map(|team| team.name.clone())
            .unwrap_or_else(|| club_id.clone());
        game.manager
            .ensure_open_career_entry(&club_id, &club_name, &today);
        game.sync_user_manager_record();
    }
    open_stints_for_managers_in_post(game, StintStart::NewCareer);
}

/// Clears the stint every career entry names, in every record of every manager (the user, the
/// active pool and the retired), for a board whose ids start again: an id kept from another
/// career's board would name a different stint on this one.
pub(crate) fn forget_career_stint_ids(game: &mut Game) {
    let records = std::iter::once(&mut game.manager)
        .chain(game.managers.iter_mut())
        .chain(game.retired_managers.iter_mut());
    for entry in records.flat_map(|manager| manager.career_history.iter_mut()) {
        entry.stint_id = None;
    }
}

/// Brings every open stint into line with the career entry of the spell it is: the entry names
/// it, and the stint starts when the entry does, but never after today.
///
/// Run once spells' start dates are final (history backdates a seeded manager's spell after his
/// stint opened) and after the clock is set back (a career opening at the start of its club's
/// season), so no stint starts after the day it could first be closed on.
pub(crate) fn reconcile_open_stints(game: &mut Game) {
    let today = game.clock.current_date.format("%Y-%m-%d").to_string();
    let open: Vec<(u64, String, String)> = game
        .board
        .stints
        .iter()
        .filter(|stint| stint.ended_on.is_none())
        .map(|stint| (stint.id, stint.manager_id.clone(), stint.club_id.clone()))
        .collect();
    for (stint_id, manager_id, club_id) in open {
        let spell_start = game
            .manager_by_id(&manager_id)
            .and_then(|manager| manager.current_stint(&club_id))
            .map(|entry| entry.start_date.clone());
        tag_career_entry(game, &manager_id, &club_id, stint_id);
        if let Some(stint) = game
            .board
            .stints
            .iter_mut()
            .find(|stint| stint.id == stint_id)
        {
            let started_on = spell_start.unwrap_or_else(|| stint.started_on.clone());
            // A spell that began before today was under way before the board counted it.
            if started_on < today {
                stint.league_matches_judged = None;
            }
            stint.started_on = started_on.min(today.clone());
        }
    }
}

/// Drops the stints that ended before `season` began, at the rollover that ends `season`: the
/// ones kept are every open stint and every one that ended in `season`, which becomes the previous
/// season once the rollover is done.
///
/// A season's number is the calendar year it starts in, and 1 January of that year is at or
/// before any league's start, so the cut keeps a little more than that season, never less.
pub(crate) fn prune_stints(game: &mut Game, season: u32) {
    let first_kept_day = format!("{season}-01-01");
    game.board
        .stints
        .retain(|stint| match stint.ended_on.as_deref() {
            None => true,
            Some(ended_on) => ended_on >= first_kept_day.as_str(),
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{club_in_442, game_with_user_at_user};
    use domain::board::BoardState;
    use domain::manager::ManagerCareerEntry;

    fn game_with_clubs(club_ids: &[&str]) -> Game {
        let teams = std::iter::once("user")
            .chain(club_ids.iter().copied())
            .map(club_in_442)
            .collect();
        let mut game = game_with_user_at_user(teams, vec![]);
        game.board = BoardState::default();
        game
    }

    fn stint_of<'a>(game: &'a Game, manager_id: &str, club_id: &str) -> &'a Stint {
        game.board
            .stints
            .iter()
            .find(|stint| stint.manager_id == manager_id && stint.club_id == club_id)
            .expect("a stint for that manager at that club")
    }

    /// Given a stint whose board is below satisfied, its record already holding a finance fall
    /// When a result moves it down by 3, and a closed stint's board is moved too
    /// Then the open stint's record adds the 3 under results beside the finance fall, and the
    ///      closed stint's record is untouched
    #[test]
    fn a_move_below_satisfied_is_added_under_its_cause() {
        let mut game = game_with_clubs(&["alpha"]);
        let open = open_stint(&mut game, "m1", "alpha", "2026-07-01");
        let closed = open_stint(&mut game, "m0", "alpha", "2025-07-01");
        close_stint(&mut game, "m0", "alpha", "2026-06-30");
        game.board.stints[0].pressure.finance = -4;

        record_pressure(&mut game, open, PressureCause::Results, -3, 40);
        record_pressure(&mut game, closed, PressureCause::Results, -3, 40);

        let open_record = stint_of(&game, "m1", "alpha").pressure;
        assert_eq!((open_record.results, open_record.finance), (-3, -4));
        assert_eq!(
            stint_of(&game, "m0", "alpha").pressure,
            BoardPressure::default()
        );
    }

    /// Given a stint whose record holds falls under every cause
    /// When a move leaves its board at 50, satisfied again
    /// Then the record is cleared: it is of the fall since the board was last satisfied
    #[test]
    fn a_board_satisfied_again_starts_a_fresh_record() {
        let mut game = game_with_clubs(&["alpha"]);
        let stint_id = open_stint(&mut game, "m1", "alpha", "2026-07-01");
        game.board.stints[0].pressure = BoardPressure {
            results: -9,
            finance: -6,
            review: -6,
            drift: 2,
        };

        record_pressure(&mut game, stint_id, PressureCause::Review, 15, 50);

        assert_eq!(
            stint_of(&game, "m1", "alpha").pressure,
            BoardPressure::default()
        );
    }

    /// Given an unemployed user and a vacant club
    /// When the user is hired there
    /// Then a stint opens for him, and his open career entry carries its id, in both records of him
    #[test]
    fn a_user_hire_opens_a_stint_and_the_career_entry_carries_its_id() {
        let mut game = game_with_clubs(&["alpha"]);
        game.manager.team_id = None;

        crate::job_offers::hire_manager(&mut game, "alpha", "2026-09-02").unwrap();

        let stint = stint_of(&game, "mgr", "alpha");
        assert_eq!(stint.started_on, "2026-09-02");
        assert_eq!(stint.ended_on, None);
        let entry = game.manager.current_stint("alpha").unwrap();
        assert_eq!(entry.stint_id, Some(stint.id));
        let copy = game.managers.iter().find(|m| m.id == "mgr").unwrap();
        assert_eq!(
            copy.current_stint("alpha").unwrap().stint_id,
            Some(stint.id)
        );
    }

    /// Given a club with no manager on record
    /// When the AI seeds its managers
    /// Then each new manager has a stint at his club, and his career entry carries its id
    #[test]
    fn an_ai_appointment_opens_a_stint_and_the_career_entry_carries_its_id() {
        let mut game = game_with_clubs(&["alpha"]);

        crate::ai_hiring::seed_ai_managers(&mut game);

        let manager_id = game
            .teams
            .iter()
            .find(|team| team.id == "alpha")
            .and_then(|team| team.manager_id.clone())
            .expect("the club has a manager");
        let stint = stint_of(&game, &manager_id, "alpha");
        let manager = game.managers.iter().find(|m| m.id == manager_id).unwrap();
        assert_eq!(
            manager.current_stint("alpha").unwrap().stint_id,
            Some(stint.id)
        );
    }

    /// Given an AI club left without a manager for six days, with no assistant to step up
    /// When the seventh day's vacancies are processed
    /// Then the manager it appoints has a stint from that day, named by his career entry
    #[test]
    fn a_vacancy_filled_by_the_ai_opens_a_stint() {
        let mut game = game_with_clubs(&["alpha"]);
        game.vacant_team_days.insert("alpha".into(), 6);

        crate::ai_hiring::process_vacant_ai_clubs(&mut game);

        let manager_id = game
            .manager_of_club("alpha")
            .map(|m| m.id.clone())
            .expect("the vacancy is filled");
        let stint = stint_of(&game, &manager_id, "alpha");
        assert_eq!(stint.started_on, "2026-09-01");
        let manager = game.managers.iter().find(|m| m.id == manager_id).unwrap();
        assert_eq!(
            manager.current_stint("alpha").unwrap().stint_id,
            Some(stint.id)
        );
    }

    /// Given an AI manager in post with a stint
    /// When the board sacks him
    /// Then his stint is closed on the day, and the club's next manager gets a new one
    #[test]
    fn a_departure_closes_the_stint() {
        let mut game = game_with_clubs(&["alpha"]);
        crate::ai_hiring::seed_ai_managers(&mut game);
        let manager_id = game
            .manager_of_club("alpha")
            .map(|manager| manager.id.clone())
            .expect("the club has a manager");

        assert!(crate::firing::fire_ai_manager_for_team(
            &mut game,
            "alpha",
            "2026-10-04"
        ));

        let stint = stint_of(&game, &manager_id, "alpha");
        assert_eq!(stint.ended_on.as_deref(), Some("2026-10-04"));
    }

    /// Given a user who takes club A, moves to club B and then back to A in one season
    /// When his stints are listed
    /// Then there are three, with three distinct ids, and only the last is open
    #[test]
    fn a_manager_who_returns_to_a_club_gets_a_new_stint_with_a_new_id() {
        let mut game = game_with_clubs(&["alpha", "bravo"]);
        game.manager.team_id = None;

        crate::job_offers::hire_manager(&mut game, "alpha", "2026-09-02").unwrap();
        crate::job_offers::switch_manager_team(&mut game, "bravo", "2026-10-02").unwrap();
        crate::job_offers::switch_manager_team(&mut game, "alpha", "2026-11-02").unwrap();

        let ids: Vec<u64> = game.board.stints.iter().map(|stint| stint.id).collect();
        assert_eq!(ids, vec![1, 2, 3]);
        let open: Vec<(&str, u64)> = game
            .board
            .stints
            .iter()
            .filter(|stint| stint.ended_on.is_none())
            .map(|stint| (stint.club_id.as_str(), stint.id))
            .collect();
        assert_eq!(open, vec![("alpha", 3)]);
        assert_eq!(game.board.next_stint_id, 4);
    }

    /// Given clubs run by the user and by an AI manager, none with a stint, as in a save from
    ///       before the board existed
    /// When the game is adopted
    /// Then each managed club has one stint dated from its manager's career entry, and the game
    ///      is at the current step
    #[test]
    fn adoption_opens_one_stint_per_managed_club_and_sets_the_version() {
        let mut game = game_with_clubs(&["alpha"]);
        crate::ai_hiring::seed_ai_managers(&mut game);
        let ai_id = game.manager_of_club("alpha").map(|m| m.id.clone()).unwrap();
        game.manager.career_history.push(ManagerCareerEntry::open(
            "user".into(),
            "user".into(),
            "2026-07-01".into(),
        ));
        game.teams
            .iter_mut()
            .find(|team| team.id == "user")
            .unwrap()
            .manager_id = Some("mgr".into());
        game.board = BoardState::default();

        let changed = adopt(&mut game);

        assert!(changed);
        assert_eq!(game.board.adoption_version, CURRENT_ADOPTION_VERSION);
        assert_eq!(game.board.stints.len(), 2);
        assert_eq!(stint_of(&game, "mgr", "user").started_on, "2026-07-01");
        assert_eq!(
            game.manager.current_stint("user").unwrap().stint_id,
            Some(stint_of(&game, "mgr", "user").id)
        );
        let ai_entry_start = game
            .managers
            .iter()
            .find(|m| m.id == ai_id)
            .and_then(|m| m.current_stint("alpha"))
            .map(|entry| entry.start_date.clone())
            .unwrap();
        assert_eq!(stint_of(&game, &ai_id, "alpha").started_on, ai_entry_start);
    }

    /// The AI manager of `club_id`, with his open career entry there started on `started_on`.
    fn ai_manager_at(game: &mut Game, club_id: &str, started_on: &str) -> String {
        crate::ai_hiring::seed_ai_managers(game);
        let ai_id = game.manager_of_club(club_id).map(|m| m.id.clone()).unwrap();
        let entry = game
            .managers
            .iter_mut()
            .find(|m| m.id == ai_id)
            .and_then(|m| m.current_stint_mut(club_id))
            .unwrap();
        entry.start_date = started_on.into();
        ai_id
    }

    /// Given an unemployed user and a vacant club
    /// When the user is hired there
    /// Then the user's stint counts judged league matches from nought: the dismissal grace
    ///      starts now
    #[test]
    fn a_stint_opened_at_an_appointment_counts_from_nought() {
        let mut game = game_with_clubs(&["alpha"]);
        game.manager.team_id = None;

        crate::job_offers::hire_manager(&mut game, "alpha", "2026-09-01").unwrap();

        assert_eq!(
            stint_of(&game, "mgr", "alpha").league_matches_judged,
            Some(0)
        );
    }

    /// Given an AI manager in charge of a club since 1 July 2026, with no stint, as in a save
    ///       from before the board existed, loaded on 1 September 2026
    /// When the game is adopted
    /// Then that manager's stint is past its dismissal grace: the spell was under way before the
    ///      board
    ///      counted it
    #[test]
    fn a_manager_adopted_in_post_since_before_today_is_past_the_grace() {
        let mut game = game_with_clubs(&["alpha"]);
        let ai_id = ai_manager_at(&mut game, "alpha", "2026-07-01");
        game.board = BoardState::default();

        adopt(&mut game);

        assert_eq!(stint_of(&game, &ai_id, "alpha").league_matches_judged, None);
    }

    /// Given an AI manager in charge of a club with no career entry there, as a save from before
    ///       the board existed may hold, and a final warning at satisfaction 5
    /// When the game is adopted, and the board then judges the manager
    /// Then the stint is past its dismissal grace though no entry says since when, and the
    ///      manager is sacked as on any day before this change
    #[test]
    fn an_incumbent_adopted_with_no_career_entry_is_past_the_grace() {
        let mut game = game_with_clubs(&["alpha"]);
        let ai_id = ai_manager_at(&mut game, "alpha", "2026-07-01");
        let manager = game.managers.iter_mut().find(|m| m.id == ai_id).unwrap();
        manager.career_history.clear();
        manager.satisfaction = 5;
        manager.warning_stage = 2;
        game.board = BoardState::default();

        adopt(&mut game);
        crate::firing::check_manager_firing(&mut game);

        assert_eq!(stint_of(&game, &ai_id, "alpha").league_matches_judged, None);
        assert_ne!(
            game.manager_of_club("alpha").map(|m| m.id.as_str()),
            Some(ai_id.as_str())
        );
    }

    /// Given a seeded AI manager whose stint opened today, counting from nought, and whose spell
    ///       the world's history then backdates to 1 July 2025
    /// When the open stints are brought into line with the spells
    /// Then the stint starts on 1 July 2025 and is past its dismissal grace
    #[test]
    fn a_stint_its_spell_backdates_is_past_its_grace() {
        let mut game = game_with_clubs(&["alpha"]);
        let ai_id = ai_manager_at(&mut game, "alpha", "2025-07-01");
        assert_eq!(
            stint_of(&game, &ai_id, "alpha").league_matches_judged,
            Some(0)
        );

        reconcile_open_stints(&mut game);

        let stint = stint_of(&game, &ai_id, "alpha");
        assert_eq!(stint.started_on, "2025-07-01");
        assert_eq!(stint.league_matches_judged, None);
    }

    /// Given a manager's open stint seven league matches in
    /// When the old stints are pruned, as the season rolls over
    /// Then the count is kept: the grace counts a stint's matches, not a season's
    #[test]
    fn the_judged_count_survives_the_pruning_of_old_stints() {
        let mut game = game_with_clubs(&["alpha"]);
        let ai_id = ai_manager_at(&mut game, "alpha", "2026-09-01");
        let stint_id = stint_of(&game, &ai_id, "alpha").id;
        for _ in 0..7 {
            count_judged_league_match(&mut game, stint_id);
        }

        prune_stints(&mut game, 2026);

        assert_eq!(
            stint_of(&game, &ai_id, "alpha").league_matches_judged,
            Some(7)
        );
    }

    /// Given a save whose AI manager took his club on 1 March 2027, and a new career from it
    ///       whose clock was reset to 1 September 2026
    /// When the board starts the new career
    /// Then his stint starts on the new career's first day, never on a date still to come
    #[test]
    fn a_new_career_starts_every_stint_on_its_first_day() {
        let mut game = game_with_clubs(&["alpha"]);
        let ai_id = ai_manager_at(&mut game, "alpha", "2027-03-01");

        restart(&mut game);

        assert_eq!(stint_of(&game, &ai_id, "alpha").started_on, "2026-09-01");
        assert_eq!(game.board.adoption_version, CURRENT_ADOPTION_VERSION);
    }

    /// Given a save whose AI manager stays in post at his club, on a final warning at
    ///       satisfaction 5
    /// When the board starts a new career from it, and then judges the manager
    /// Then his stint is past the dismissal grace, and he is sacked as he would have been: a new
    ///      career is not his appointment
    #[test]
    fn a_new_careers_incumbents_are_past_the_grace() {
        let mut game = game_with_clubs(&["alpha"]);
        let ai_id = ai_manager_at(&mut game, "alpha", "2026-07-01");
        let manager = game.managers.iter_mut().find(|m| m.id == ai_id).unwrap();
        manager.satisfaction = 5;
        manager.warning_stage = 2;

        restart(&mut game);
        crate::firing::check_manager_firing(&mut game);

        assert_eq!(stint_of(&game, &ai_id, "alpha").league_matches_judged, None);
        assert_ne!(
            game.manager_of_club("alpha").map(|m| m.id.as_str()),
            Some(ai_id.as_str())
        );
    }

    /// Given an employed user whose career history a new career from a save has cleared
    /// When the board starts that career
    /// Then the user's stint counts from nought: the new career is the user's appointment
    #[test]
    fn a_new_careers_user_has_the_grace_of_an_appointment() {
        let mut game = game_with_clubs(&["alpha"]);
        game.teams
            .iter_mut()
            .find(|team| team.id == "user")
            .unwrap()
            .manager_id = Some("mgr".into());
        game.manager.career_history.clear();
        game.sync_user_manager_record();

        restart(&mut game);

        assert_eq!(
            stint_of(&game, "mgr", "user").league_matches_judged,
            Some(0)
        );
    }

    /// Given a save whose AI manager has a closed spell at another club naming stint 1, the id
    ///       a fresh board hands out first
    /// When the board starts a new career from it
    /// Then the closed spell names no stint, and his open spell names the new board's stint
    #[test]
    fn a_new_career_forgets_the_stint_ids_of_the_old_one() {
        let mut game = game_with_clubs(&["alpha"]);
        let ai_id = ai_manager_at(&mut game, "alpha", "2026-07-01");
        let ai = game.managers.iter_mut().find(|m| m.id == ai_id).unwrap();
        let mut closed =
            ManagerCareerEntry::open("beta".into(), "beta".into(), "2025-07-01".into());
        closed.end_date = Some("2026-05-30".into());
        closed.stint_id = Some(1);
        ai.career_history.insert(0, closed);
        // Only the AI manager is in post, so the new board's first stint, id 1, is his.
        game.manager.career_history.clear();
        game.teams
            .iter_mut()
            .find(|t| t.id == "user")
            .unwrap()
            .manager_id = None;

        restart(&mut game);

        let ai = game.managers.iter().find(|m| m.id == ai_id).unwrap();
        let closed = ai
            .career_history
            .iter()
            .find(|e| e.team_id == "beta")
            .unwrap();
        assert_eq!(closed.stint_id, None);
        assert_eq!(
            ai.current_stint("alpha").unwrap().stint_id,
            Some(stint_of(&game, &ai_id, "alpha").id)
        );
    }

    /// Given a save whose retired manager's spell names stint 1, an id a fresh board hands out
    /// When the board starts a new career from it
    /// Then the retired manager's spell names no stint
    #[test]
    fn a_new_career_forgets_the_stint_ids_of_retired_managers() {
        let mut game = game_with_clubs(&["alpha"]);
        let mut retired = game.manager.clone();
        retired.id = "retired".into();
        retired.team_id = None;
        let mut spell =
            ManagerCareerEntry::open("alpha".into(), "alpha".into(), "2010-07-01".into());
        spell.end_date = Some("2015-05-30".into());
        spell.stint_id = Some(1);
        retired.career_history = vec![spell];
        game.retired_managers.push(retired);

        restart(&mut game);

        assert_eq!(game.retired_managers[0].career_history[0].stint_id, None);
    }

    /// Given an employed user whose career history a new career from a save has cleared
    /// When the board starts that career
    /// Then the user's stint at his club is named by an open spell there, in both of his records
    #[test]
    fn restarting_an_employed_users_career_names_his_stint() {
        let mut game = game_with_clubs(&["alpha"]);
        // As a saved game holds it: the club names the user as its manager.
        game.teams
            .iter_mut()
            .find(|team| team.id == "user")
            .unwrap()
            .manager_id = Some("mgr".into());
        game.manager.career_history.clear();
        game.sync_user_manager_record();

        restart(&mut game);

        let stint_id = stint_of(&game, "mgr", "user").id;
        assert_eq!(
            game.manager
                .current_stint("user")
                .and_then(|entry| entry.stint_id),
            Some(stint_id)
        );
        let copy = game
            .managers
            .iter()
            .find(|m| m.id == "mgr")
            .expect("the user's copy");
        assert_eq!(
            copy.current_stint("user").and_then(|entry| entry.stint_id),
            Some(stint_id)
        );
    }

    /// Given a game that has been adopted
    /// When it is adopted again
    /// Then nothing changes: no second stint, the same ids, the same version
    #[test]
    fn adopting_twice_changes_nothing() {
        let mut game = game_with_clubs(&["alpha"]);
        crate::ai_hiring::seed_ai_managers(&mut game);
        game.board = BoardState::default();
        adopt(&mut game);
        let after_first = game.board.clone();

        let changed = adopt(&mut game);

        assert!(!changed);
        assert_eq!(game.board, after_first);
    }

    /// Given an open stint, a stint that ended last season and one that ended three seasons ago
    /// When the rollover that ends the 2026 season prunes the stints
    /// Then the open one and the last season's stay, and the old one goes
    #[test]
    fn rollover_keeps_open_and_recent_stints_and_drops_older_ones() {
        let mut game = game_with_clubs(&[]);
        let stint = |id: u64, ended_on: Option<&str>| Stint {
            id,
            manager_id: format!("m{id}"),
            club_id: "alpha".into(),
            started_on: "2020-07-01".into(),
            ended_on: ended_on.map(str::to_string),
            ..Stint::default()
        };
        game.board.stints = vec![
            stint(1, None),
            stint(2, Some("2026-03-01")),
            stint(3, Some("2023-05-20")),
        ];

        prune_stints(&mut game, 2026);

        let kept: Vec<u64> = game.board.stints.iter().map(|stint| stint.id).collect();
        assert_eq!(kept, vec![1, 2]);
    }

    /// Given a career saved before the start of its income history was recorded
    /// When it is loaded and adopted
    /// Then the history is reliable from the day of that load, and the game is saved again
    #[test]
    fn adoption_marks_where_a_loaded_saves_income_history_starts() {
        let mut game = game_with_clubs(&["club-a"]);
        game.board.adoption_version = ADOPTION_STEP_STINTS;

        let changed = adopt(&mut game);

        assert!(changed);
        let today = game.clock.current_date.format("%Y-%m-%d").to_string();
        assert_eq!(game.board.income_history_from, Some(today));
        assert_eq!(game.board.adoption_version, CURRENT_ADOPTION_VERSION);
    }

    /// Given a game made now, whose journal holds everything from its first day
    /// When it is adopted
    /// Then no later start is recorded for its income history
    #[test]
    fn a_new_games_income_history_is_its_whole_career() {
        // Not `game_with_clubs`: that resets the board to an old save's.
        let mut game = game_with_user_at_user(vec![club_in_442("user")], vec![]);

        adopt(&mut game);

        assert_eq!(game.board.income_history_from, None);
    }
}
