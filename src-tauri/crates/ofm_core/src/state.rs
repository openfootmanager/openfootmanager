use crate::game::Game;
use crate::live_match_manager::LiveMatchSession;
use domain::stats::StatsState;
use std::collections::HashSet;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

fn set_option<T>(mutex: &Mutex<Option<T>>, value: T) {
    let mut lock = mutex.lock().unwrap();
    *lock = Some(value);
}

fn clear_option<T>(mutex: &Mutex<Option<T>>) {
    let mut lock = mutex.lock().unwrap();
    *lock = None;
}

fn with_option<T, F, R>(mutex: &Mutex<Option<T>>, f: F) -> Option<R>
where
    F: FnOnce(&T) -> R,
{
    let lock = mutex.lock().unwrap();
    lock.as_ref().map(f)
}

fn with_option_mut<T, F, R>(mutex: &Mutex<Option<T>>, f: F) -> Option<R>
where
    F: FnOnce(&mut T) -> R,
{
    let mut lock = mutex.lock().unwrap();
    lock.as_mut().map(f)
}

fn take_option<T>(mutex: &Mutex<Option<T>>) -> Option<T> {
    let mut lock = mutex.lock().unwrap();
    lock.take()
}

fn cloned_option<T: Clone>(mutex: &Mutex<Option<T>>) -> Option<T> {
    let lock = mutex.lock().unwrap();
    lock.clone()
}

/// Key returned when a write was meant for another career than the one that is active.
pub const CAREER_CHANGED_ERROR: &str = "be.error.careerChanged";
pub const NO_ACTIVE_GAME_ERROR: &str = "be.error.noActiveGameSession";

/// Which career a write is for.
///
/// A screen writes on behalf of the career it was shown (`Token`, handed out with the game by
/// `StateManager::next_career_token`), and a request sent for career A can arrive after career B
/// is active; checked inside the write, it is refused instead of landing in B. An agent or any
/// in-process caller acts on whichever career is active by definition (`Active`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Career {
    Active,
    Token(u64),
}

impl Career {
    /// Whether this write is for the career named by `token` (a game's or a live match's).
    pub fn permits(self, token: u64) -> bool {
        match self {
            Career::Active => true,
            Career::Token(wanted) => wanted == token,
        }
    }

    /// `Ok` when the write is for `game`'s career, the career-changed key otherwise.
    pub fn check(self, game: &Game) -> Result<(), String> {
        self.check_token(game.career_token)
    }

    /// [`Career::check`] against a career token held by something other than the game.
    pub fn check_token(self, token: u64) -> Result<(), String> {
        if self.permits(token) {
            Ok(())
        } else {
            Err(CAREER_CHANGED_ERROR.to_string())
        }
    }
}

/// The active session, behind mutexes.
///
/// The fields are private on purpose: the whole point of `get_game` /
/// `update_game` is that callers never hold a guard themselves, because a
/// `get` → mutate clone → `set` sequence loses updates when the GUI and an MCP
/// agent act concurrently. Handing out the `Mutex` would let a caller do
/// exactly that, or hold a lock across an `.await`.
pub struct StateManager {
    active_game: Mutex<Option<Game>>,
    /// Shared, so a save can hold the history while it writes without a copy of it
    /// ([`StateManager::share_stats_state`]).
    active_stats: Mutex<Option<Arc<StatsState>>>,
    live_match: Mutex<Option<LiveMatchSession>>,
    active_save_id: Mutex<Option<String>>,
    /// Last career token handed out (`next_career_token`); 0 is never issued.
    last_career_token: AtomicU64,
    /// The team-talk moments already used in this session (`crate::team_talk_moment`), so each is
    /// offered once however the talk arrives. Not saved: a loaded game starts with none used.
    team_talks_given: Mutex<HashSet<String>>,
}

impl Default for StateManager {
    fn default() -> Self {
        Self::new()
    }
}

impl StateManager {
    pub fn new() -> Self {
        Self {
            active_game: Mutex::new(None),
            active_stats: Mutex::new(None),
            live_match: Mutex::new(None),
            active_save_id: Mutex::new(None),
            last_career_token: AtomicU64::new(0),
            team_talks_given: Mutex::new(HashSet::new()),
        }
    }

    /// Uses up the team talk of `moment`: `true` the first time, `false` when it was used already.
    pub fn claim_team_talk_moment(&self, moment: &str) -> bool {
        self.team_talks_given
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(moment.to_string())
    }

    /// Gives back a moment [`Self::claim_team_talk_moment`] took, for a talk that then failed.
    pub fn release_team_talk_moment(&self, moment: &str) {
        self.team_talks_given
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(moment);
    }

    fn forget_team_talks(&self) {
        self.team_talks_given
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clear();
    }

    /// Installs `game` as the active one. Its revision starts at 0: an installed game is a new
    /// career (or a loaded save) with its own token, and revisions only order snapshots of one.
    pub fn set_game(&self, mut game: Game) {
        game.revision = 0;
        self.forget_team_talks();
        set_option(&self.active_game, game);
    }

    pub fn get_game<F, R>(&self, f: F) -> Option<R>
    where
        F: FnOnce(&Game) -> R,
    {
        with_option(&self.active_game, f)
    }

    /// Atomically read-modify-write the active game. The closure receives a mutable reference
    /// to the Game while the Mutex is held, preventing lost-update races between GUI and MCP.
    ///
    /// Every write raises `Game::revision` by one BEFORE the closure runs, so the game a closure
    /// clones back to the screen carries the revision of its own write. A closure that then
    /// refuses, or changes nothing, still raises it: the number only orders snapshots, and an
    /// unchanged game at a higher revision is the same game. This is the one place a game is
    /// written (the lock is private to this type), so nothing else has to remember to bump it.
    pub fn update_game<F, R>(&self, f: F) -> Option<R>
    where
        F: FnOnce(&mut Game) -> R,
    {
        let mut guard = self.active_game.lock().unwrap();
        guard.as_mut().map(|game| {
            game.revision = game.revision.saturating_add(1);
            f(game)
        })
    }

    /// The one way to write the active game on a caller's behalf: [`StateManager::update_game`]
    /// after the career check, under the same lock, so a request for another career changes
    /// nothing. The closure is not run for a refused write. `Err` is the career-changed key, or the
    /// no-active-game key when there is no game.
    pub fn update_game_for<F, R>(&self, career: Career, f: F) -> Result<R, String>
    where
        F: FnOnce(&mut Game) -> R,
    {
        self.update_game(|game| career.check(game).map(|()| f(game)))
            .unwrap_or_else(|| Err(NO_ACTIVE_GAME_ERROR.to_string()))
    }

    pub fn clear_game(&self) {
        self.forget_team_talks();
        clear_option(&self.active_game);
        clear_option(&self.active_stats);
        clear_option(&self.live_match);
    }

    pub fn set_stats_state(&self, stats: StatsState) {
        set_option(&self.active_stats, Arc::new(stats));
    }

    pub fn get_stats_state<F, R>(&self, f: F) -> Option<R>
    where
        F: FnOnce(&StatsState) -> R,
    {
        with_option(&self.active_stats, |stats| f(stats))
    }

    /// The match history as it stands, shared rather than copied: with every match played it grows
    /// by over 100 MB a season. The lock is held only to take it, so a save writes it to disk while
    /// the statistics screens go on reading.
    ///
    /// Drop it before the next match is recorded. Recording into a shared history copies it first
    /// (`append_stats_state`), so nothing is lost, but the copy is what sharing is there to avoid.
    /// A save drops it in time: it holds the operation gate every advance and finished match takes.
    pub fn share_stats_state(&self) -> Option<Arc<StatsState>> {
        cloned_option(&self.active_stats)
    }

    pub fn with_stats_state<F, R>(&self, f: F) -> Option<R>
    where
        F: FnOnce(&mut StatsState) -> R,
    {
        with_option_mut(&self.active_stats, |stats| f(Arc::make_mut(stats)))
    }

    pub fn clear_stats_state(&self) {
        clear_option(&self.active_stats);
    }

    pub fn append_stats_state(&self, stats: StatsState) {
        let mut lock = self.active_stats.lock().unwrap();
        match lock.as_mut() {
            Some(current) => Arc::make_mut(current).append(stats),
            None => *lock = Some(Arc::new(stats)),
        }
    }

    /// A token naming one installed career, never repeated within this process and never 0 (the
    /// value a game that was never installed carries). A command that writes into the active game
    /// on behalf of a screen checks the token the screen was given against the game's own, inside
    /// the write, so a request sent for career A cannot land in career B.
    pub fn next_career_token(&self) -> u64 {
        self.last_career_token.fetch_add(1, Ordering::Relaxed) + 1
    }

    pub fn set_save_id(&self, id: String) {
        set_option(&self.active_save_id, id);
    }

    pub fn get_save_id(&self) -> Option<String> {
        cloned_option(&self.active_save_id)
    }

    pub fn clear_save_id(&self) {
        clear_option(&self.active_save_id);
    }

    pub fn set_live_match(&self, session: LiveMatchSession) {
        set_option(&self.live_match, session);
    }

    pub fn take_live_match(&self) -> Option<LiveMatchSession> {
        take_option(&self.live_match)
    }

    pub fn with_live_match<F, R>(&self, f: F) -> Option<R>
    where
        F: FnOnce(&mut LiveMatchSession) -> R,
    {
        with_option_mut(&self.live_match, f)
    }
}

#[cfg(test)]
mod tests {
    use super::{CAREER_CHANGED_ERROR, Career, StateManager};
    use crate::clock::GameClock;
    use crate::game::Game;
    use crate::live_match_manager::{self, MatchMode};
    use chrono::{TimeZone, Utc};
    use domain::league::{Fixture, FixtureCompetition, FixtureStatus, League, StandingEntry};
    use domain::manager::Manager;
    use domain::player::{Player, PlayerAttributes, Position};
    use domain::stats::{StatsState, TeamMatchStatsRecord};
    use domain::team::Team;
    use std::sync::Arc;

    fn default_attrs(pos: Position) -> PlayerAttributes {
        let group = pos.to_group_position();
        let is_gk = matches!(group, Position::Goalkeeper);
        let is_def = matches!(group, Position::Defender);
        let is_fwd = matches!(group, Position::Forward);

        PlayerAttributes {
            pace: 65,
            stamina: 65,
            strength: 65,
            agility: 65,
            passing: 65,
            shooting: if is_gk { 30 } else { 65 },
            tackling: if is_gk || is_fwd { 35 } else { 65 },
            dribbling: if is_gk { 30 } else { 65 },
            defending: if is_gk {
                30
            } else if is_def {
                75
            } else {
                55
            },
            positioning: 65,
            vision: 65,
            decisions: 65,
            composure: 65,
            aggression: 50,
            teamwork: 65,
            leadership: 50,
            handling: if is_gk { 75 } else { 20 },
            reflexes: if is_gk { 75 } else { 30 },
            aerial: 60,
        }
    }

    fn make_player(id: &str, name: &str, team_id: &str, position: Position) -> Player {
        let mut player = Player::new(
            id.to_string(),
            name.to_string(),
            format!("Full {}", name),
            "1995-01-01".to_string(),
            "GB".to_string(),
            position.clone(),
            default_attrs(position),
        );
        player.team_id = Some(team_id.to_string());
        player.morale = 70;
        player.condition = 90;
        player
    }

    fn make_team(id: &str, name: &str) -> Team {
        Team::new(
            id.to_string(),
            name.to_string(),
            name[..3].to_string(),
            "England".to_string(),
            "London".to_string(),
            "Stadium".to_string(),
            40_000,
        )
    }

    fn make_squad(team_id: &str) -> Vec<Player> {
        let mut players = Vec::new();

        for idx in 0..2 {
            players.push(make_player(
                &format!("{}_gk{}", team_id, idx),
                &format!("GK{}", idx),
                team_id,
                Position::Goalkeeper,
            ));
        }

        for idx in 0..7 {
            players.push(make_player(
                &format!("{}_def{}", team_id, idx),
                &format!("Def{}", idx),
                team_id,
                Position::Defender,
            ));
        }

        for idx in 0..7 {
            players.push(make_player(
                &format!("{}_mid{}", team_id, idx),
                &format!("Mid{}", idx),
                team_id,
                Position::Midfielder,
            ));
        }

        for idx in 0..6 {
            players.push(make_player(
                &format!("{}_fwd{}", team_id, idx),
                &format!("Fwd{}", idx),
                team_id,
                Position::Forward,
            ));
        }

        players
    }

    fn make_game_with_fixture() -> Game {
        let clock = GameClock::new(Utc.with_ymd_and_hms(2025, 6, 15, 12, 0, 0).unwrap());
        let mut manager = Manager::new(
            "mgr1".to_string(),
            "Test".to_string(),
            "Manager".to_string(),
            "1980-01-01".to_string(),
            "England".to_string(),
        );
        manager.hire("team1".to_string());

        let team1 = make_team("team1", "Test FC");
        let team2 = make_team("team2", "Rival FC");

        let mut players = make_squad("team1");
        players.extend(make_squad("team2"));

        let fixture = Fixture {
            id: "fix1".to_string(),
            matchday: 1,
            date: "2025-06-15".to_string(),
            home_team_id: "team1".to_string(),
            away_team_id: "team2".to_string(),
            competition: FixtureCompetition::League,
            status: FixtureStatus::Scheduled,
            result: None,
            ..Default::default()
        };

        let league = League {
            id: "league1".to_string(),
            name: "Test League".to_string(),
            season: 1,
            fixtures: vec![fixture],
            standings: vec![
                StandingEntry::new("team1".to_string()),
                StandingEntry::new("team2".to_string()),
            ],
            transfer_log: vec![],
            transfer_rumours: vec![],
            ..Default::default()
        };

        let mut game = Game::new(clock, manager, vec![team1, team2], players, vec![], vec![]);
        game.league = Some(league);
        game
    }

    #[test]
    fn game_lifecycle_supports_set_get_and_clear() {
        let state = StateManager::new();
        assert_eq!(state.get_game(|game| game.teams.len()), None);

        state.set_game(make_game_with_fixture());

        assert_eq!(
            state.get_game(|game| game.manager.team_id.clone()),
            Some(Some("team1".to_string()))
        );

        state.clear_game();

        assert_eq!(state.get_game(|game| game.teams.len()), None);
    }

    /// Given career B is active (token 7) and a write meant for career A (token 3) arrives
    /// When it is applied through update_game_for
    /// Then it is refused with the career-changed key and its closure never runs; the right token
    ///      and Active both write.
    #[test]
    fn a_write_for_another_career_is_refused_and_changes_nothing() {
        let state = StateManager::new();
        let mut game = make_game_with_fixture();
        game.career_token = 7;
        state.set_game(game);

        let stale = state.update_game_for(Career::Token(3), |game| {
            game.manager.first_name = "Overwritten".to_string();
        });
        let before = state
            .get_game(|game| game.manager.first_name.clone())
            .unwrap();
        let right = state.update_game_for(Career::Token(7), |game| game.manager.first_name.clone());
        let active = state.update_game_for(Career::Active, |game| game.career_token);

        assert_eq!(stale, Err(CAREER_CHANGED_ERROR.to_string()));
        assert_eq!(right, Ok(before.clone()));
        assert_eq!(active, Ok(7));
        assert_ne!(before, "Overwritten");
    }

    /// Given no game at all
    /// When a write is applied for any career
    /// Then it is the no-active-game key.
    #[test]
    fn a_write_with_no_game_says_so() {
        let state = StateManager::new();

        assert_eq!(
            state.update_game_for(Career::Active, |_| ()),
            Err("be.error.noActiveGameSession".to_string())
        );
        assert_eq!(
            state.update_game_for(Career::Token(1), |_| ()),
            Err("be.error.noActiveGameSession".to_string())
        );
    }

    /// Given a state that has issued career tokens
    /// When more are asked for
    /// Then each is new and none is 0, the value an uninstalled game carries.
    #[test]
    fn career_tokens_are_never_repeated_and_never_zero() {
        let state = StateManager::new();

        let tokens: Vec<u64> = (0..3).map(|_| state.next_career_token()).collect();

        assert_eq!(tokens, [1, 2, 3]);
    }

    /// Given an installed game
    /// When it is written three times through update_game_for
    /// Then each write sees a revision one higher than the last, and the game the closure hands
    ///      back carries the revision of its own write, so a screen can order what it receives.
    #[test]
    fn every_write_raises_the_revision_and_the_returned_game_carries_it() {
        let state = StateManager::new();
        state.set_game(make_game_with_fixture());

        let returned: Vec<u64> = (0..3)
            .map(|_| {
                state
                    .update_game_for(Career::Active, |game| game.clone().revision)
                    .expect("an active game")
            })
            .collect();

        assert_eq!(returned, [1, 2, 3]);
        assert_eq!(state.get_game(|game| game.revision), Some(3));
    }

    /// Given a game that has been written to
    /// When it is installed again with set_game (a new career or a loaded save)
    /// Then it starts at revision 0, whatever the value it was handed carried.
    #[test]
    fn installing_a_game_starts_it_at_revision_zero() {
        let state = StateManager::new();
        let mut game = make_game_with_fixture();
        game.revision = 41;

        state.set_game(game);

        assert_eq!(state.get_game(|game| game.revision), Some(0));
    }

    /// Given a game saved before the revision existed
    /// When it is read back
    /// Then it loads, at revision 0.
    #[test]
    fn a_game_without_a_revision_loads_at_zero() {
        // The truthful form, as a save holds a game: a reader's copy hides a stranger's attributes
        // and does not load back as a game.
        let mut value =
            crate::wire::truthful_value(&make_game_with_fixture()).expect("game serializes");
        value
            .as_object_mut()
            .expect("a game is an object")
            .remove("revision");

        let game: Game = serde_json::from_value(value).expect("an old game loads");

        assert_eq!(game.revision, 0);
    }

    #[test]
    fn save_id_lifecycle_supports_set_get_and_clear() {
        let state = StateManager::new();
        assert_eq!(state.get_save_id(), None);

        state.set_save_id("save-1".to_string());
        assert_eq!(state.get_save_id(), Some("save-1".to_string()));

        state.clear_save_id();
        assert_eq!(state.get_save_id(), None);
    }

    #[test]
    fn live_match_lifecycle_supports_mutation_and_take() {
        let state = StateManager::new();
        let game = make_game_with_fixture();
        let session =
            live_match_manager::create_live_match(&game, 0, MatchMode::Spectator, false).unwrap();

        assert!(state.take_live_match().is_none());

        state.set_live_match(session);

        let mode = state
            .with_live_match(|live_match| {
                live_match.mode = MatchMode::Instant;
                live_match.mode
            })
            .unwrap();
        assert_eq!(mode, MatchMode::Instant);

        let taken = state.take_live_match().unwrap();
        assert_eq!(taken.mode, MatchMode::Instant);
        assert!(state.take_live_match().is_none());
        assert!(state.with_live_match(|_| ()).is_none());
    }

    /// Given a live match, when a same-career writer replaces its updated clone,
    /// then the session remains available to continue and finish.
    #[test]
    fn updating_the_same_career_keeps_its_live_match() {
        let state = StateManager::new();
        let mut game = make_game_with_fixture();
        let session =
            live_match_manager::create_live_match(&game, 0, MatchMode::Spectator, false).unwrap();
        state.set_game(game.clone());
        state.set_live_match(session);
        game.teams[0].finance += 1234;
        state.set_game(game.clone());
        assert!(state.with_live_match(|_| ()).is_some());
        assert_eq!(
            state.get_game(|game| game.teams[0].finance),
            Some(game.teams[0].finance)
        );
    }

    /// Given a live match, when its career is cleared, then no transient session survives.
    #[test]
    fn clearing_the_game_discards_its_live_match() {
        let state = StateManager::new();
        let game = make_game_with_fixture();
        let session =
            live_match_manager::create_live_match(&game, 0, MatchMode::Spectator, false).unwrap();
        state.set_game(game);
        state.set_live_match(session);
        state.clear_game();
        assert!(state.with_live_match(|_| ()).is_none());
        assert!(state.get_game(|_| ()).is_none());
    }

    fn game_for_moments() -> Game {
        let clock = GameClock::new(Utc.with_ymd_and_hms(2026, 5, 20, 12, 0, 0).unwrap());
        let manager = Manager::new(
            "mgr".to_string(),
            "Test".to_string(),
            "Manager".to_string(),
            "1980-01-01".to_string(),
            "England".to_string(),
        );
        Game::new(clock, manager, vec![], vec![], vec![], vec![])
    }

    /// Given a team-talk moment
    /// When it is claimed twice, given back, and claimed again
    /// Then the second claim is refused, and a moment given back can be claimed anew
    #[test]
    fn a_team_talk_moment_is_claimed_once_until_it_is_given_back() {
        let state = StateManager::new();

        assert!(state.claim_team_talk_moment("f1/HalfTime"));
        assert!(!state.claim_team_talk_moment("f1/HalfTime"));
        assert!(
            state.claim_team_talk_moment("f1/ExtraTimeHalfTime"),
            "another moment is its own"
        );
        state.release_team_talk_moment("f1/HalfTime");
        assert!(state.claim_team_talk_moment("f1/HalfTime"));
    }

    /// Given a moment claimed in one game
    /// When another game is set, or the game is cleared
    /// Then the moments start afresh: a new career is not refused for the last one's talks
    #[test]
    fn the_claimed_moments_do_not_outlive_the_game() {
        let state = StateManager::new();
        state.set_game(game_for_moments());
        assert!(state.claim_team_talk_moment("f1/HalfTime"));

        state.set_game(game_for_moments());
        assert!(state.claim_team_talk_moment("f1/HalfTime"));
        state.clear_game();
        assert!(state.claim_team_talk_moment("f1/HalfTime"));
    }

    fn a_match_between(home: &str, away: &str) -> StatsState {
        StatsState {
            player_matches: vec![],
            team_matches: vec![TeamMatchStatsRecord {
                fixture_id: format!("{home}-{away}"),
                season: 1,
                matchday: 1,
                date: "2025-06-15".to_string(),
                competition: FixtureCompetition::League,
                team_id: home.to_string(),
                opponent_team_id: away.to_string(),
                home_team_id: home.to_string(),
                away_team_id: away.to_string(),
                goals_for: 2,
                goals_against: 1,
                possession_pct: 55,
                shots: 12,
                shots_on_target: 5,
                passes_completed: 400,
                passes_attempted: 480,
                tackles_won: 15,
                interceptions: 9,
                fouls_committed: 11,
                yellow_cards: 1,
                red_cards: 0,
            }],
        }
    }

    fn fixtures_of(stats: &StatsState) -> Vec<&str> {
        stats
            .team_matches
            .iter()
            .map(|record| record.fixture_id.as_str())
            .collect()
    }

    /// Given a recorded match
    /// When the history is shared and let go, and another match is recorded
    /// Then sharing copied nothing, and the history grew where it was
    #[test]
    fn sharing_the_history_copies_nothing() {
        let state = StateManager::new();
        state.set_stats_state(a_match_between("a", "b"));

        let first = state.share_stats_state().unwrap();
        let second = state.share_stats_state().unwrap();
        assert!(Arc::ptr_eq(&first, &second));

        let place = Arc::as_ptr(&first);
        drop((first, second));
        state.append_stats_state(a_match_between("c", "d"));
        let grown = state.share_stats_state().unwrap();
        assert_eq!(Arc::as_ptr(&grown), place);
        assert_eq!(fixtures_of(&grown), ["a-b", "c-d"]);
    }

    /// Given a history shared with a save that is still writing it
    /// When a match is recorded
    /// Then the save's history stays as it was taken, and the match is in the live one
    #[test]
    fn a_match_recorded_while_the_history_is_shared_is_not_lost() {
        let state = StateManager::new();
        state.set_stats_state(a_match_between("a", "b"));
        let being_saved = state.share_stats_state().unwrap();

        state.append_stats_state(a_match_between("c", "d"));

        assert_eq!(fixtures_of(&being_saved), ["a-b"]);
        let live = state.share_stats_state().unwrap();
        assert_eq!(fixtures_of(&live), ["a-b", "c-d"]);
    }
}
