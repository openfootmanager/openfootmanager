use crate::clock::GameClock;
use domain::finance::CashJournal;
use domain::league::{CompetitionType, FixtureCompetition, FixtureStatus, League};
use domain::manager::Manager;
use domain::message::InboxMessage;
use domain::national_team::NationalTeam;
use domain::news::NewsArticle;
use domain::player::{Player, PlayerAttributes, Position};
use domain::season::SeasonContext;
use domain::staff::Staff;
use domain::team::Team;
use domain::world_history::WorldHistoryArchive;

use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap};
use ts_rs::TS;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub enum ObjectiveType {
    LeaguePosition,
    /// The league points that meet the board's mandate whatever the table says (#1510).
    LeaguePoints,
    Wins,
    /// No longer set: kept so a save from before the mandates still loads its objectives.
    GoalsScored,
    FinancialStability,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct BoardObjective {
    pub id: String,
    pub description: String,
    pub target: u32,
    pub objective_type: ObjectiveType,
    pub met: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct ScoutingAssignment {
    pub id: String,
    pub scout_id: String,
    pub player_id: String,
    pub days_remaining: u32,
}

/// What a finished scouting job revealed about a player, as of `scouted_on`.
/// The attributes are a snapshot: they do not follow the player's later changes.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct ScoutedPlayer {
    pub player_id: String,
    pub scouted_on: String,
    pub attributes: PlayerAttributes,
    /// The scout's opinion of his potential on `scouted_on`: a range that held the true value that
    /// day, narrower for a better judge (`potential_opinion`). Like the attributes beside it, it is
    /// a snapshot: after a season end the player has developed, and the report reads as out of date.
    /// None for a report written before reports carried one; such a player shows no opinion until
    /// he is scouted again.
    #[serde(default)]
    pub potential: Option<PotentialRange>,
    /// Who wrote the report, kept with it: a scout who has since left can't be looked up.
    #[serde(default)]
    pub scout_name: Option<String>,
}

/// A range of potential ratings, both ends inclusive, on the 1-99 scale.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PotentialRange {
    pub low: u8,
    pub high: u8,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub enum YouthScoutingRegion {
    #[default]
    Domestic,
    International,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub enum YouthScoutingObjective {
    #[default]
    Balanced,
    HighPotential,
    ReadySoon,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct YouthScoutingAssignment {
    pub id: String,
    pub scout_id: String,
    #[serde(default)]
    pub region: YouthScoutingRegion,
    #[serde(default)]
    pub objective: YouthScoutingObjective,
    pub target_position: Option<Position>,
    pub days_remaining: u32,
}

/// What the calendar sweep needs to know about the day it ends: which bracket fixtures had
/// already been shown to the player when `date` began.
#[derive(Debug, Clone)]
pub struct DayStart {
    pub date: String,
    pub bracket_fixtures: std::collections::HashSet<(String, String)>,
}

// `Game`'s JSON is written for a reader, never for the save (`crate::wire`), so the derived
// serializer is wrapped: `impl Serialize for Game` below sets who the copy is for, then calls it.
// `remote = "Self"` turns the derived `serialize`/`deserialize` into inherent functions for that.
// A plain comment, not a doc comment: ts-rs would copy a doc comment into the generated `Game.ts`.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(remote = "Self")]
pub struct Game {
    pub clock: GameClock,
    pub manager: Manager,
    #[serde(default)]
    pub manager_id: String,
    #[serde(default)]
    pub managers: Vec<Manager>,
    pub teams: Vec<Team>,
    /// Serialized without potential: the game's JSON only ever goes to a reader (`crate::wire`).
    #[serde(serialize_with = "crate::wire::players_for_reader")]
    #[ts(as = "Vec<crate::wire::ReaderPlayer>")]
    pub players: Vec<Player>,
    #[serde(serialize_with = "crate::wire::staff_for_reader")]
    #[ts(as = "Vec<crate::wire::ReaderStaff<'static>>")]
    pub staff: Vec<Staff>,
    /// Serialized with a youth report's prospects' potential left out, as `players` is.
    #[serde(serialize_with = "crate::wire::messages_for_reader")]
    pub messages: Vec<InboxMessage>,
    #[serde(default, serialize_with = "crate::wire::news_for_reader")]
    #[ts(as = "Vec<crate::wire::ReaderNewsArticle<'static>>")]
    pub news: Vec<NewsArticle>,
    #[serde(default, serialize_with = "crate::wire::competitions_for_reader")]
    #[ts(as = "Vec<crate::wire::ReaderCompetition<'static>>")]
    pub competitions: Vec<League>,
    #[serde(default)]
    pub national_teams: Vec<NationalTeam>,
    // The aliases are the names these had when a save was one JSON document (`saves.db`).
    #[serde(default, alias = "active_region_ids")]
    pub followed_region_ids: Vec<String>,
    #[serde(default, alias = "active_competition_ids")]
    pub followed_competition_ids: Vec<String>,
    /// DEPRECATED (legacy, back-compat only). Superseded by `competitions`, which
    /// is the single source of truth. Retained for two reasons: loading saves
    /// written before the multi-competition system (see
    /// [`Game::promote_legacy_league`], run on load to populate `competitions`
    /// from it), and as the turn loop's working buffer (`sync_legacy_league`
    /// mirrors the user's competition here). Do not add new readers; it will be
    /// removed once the save-format gate has migrated all saves off it.
    #[serde(default, serialize_with = "crate::wire::league_for_reader")]
    #[ts(as = "Option<crate::wire::ReaderLeague<'static>>")]
    pub league: Option<League>,
    #[serde(default)]
    pub scouting_assignments: Vec<ScoutingAssignment>,
    #[serde(default)]
    pub youth_scouting_assignments: Vec<YouthScoutingAssignment>,
    #[serde(default)]
    pub scouted_players: Vec<ScoutedPlayer>,
    #[serde(default)]
    pub board_objectives: Vec<BoardObjective>,
    #[serde(default)]
    pub season_context: SeasonContext,
    #[serde(default)]
    pub days_since_last_job_offer: Option<u32>,
    #[serde(default)]
    pub available_staff_market_last_activity_date: Option<String>,
    #[serde(default)]
    pub vacant_team_days: HashMap<String, u32>,
    #[serde(default)]
    pub world_history: WorldHistoryArchive,
    /// Frozen outcomes of finished competition editions; append-only. Skipped on IPC serde
    /// because nothing in the UI reads it yet and it grows every season. Persistence is the
    /// `competition_edition_archive` table, not Game JSON.
    #[serde(skip)]
    pub edition_archive: domain::edition_archive::EditionArchive,
    /// Players who have stopped playing, frozen at retirement. Skipped on IPC serde like the
    /// edition archive: it only grows. Persistence is the `retired_players` table.
    #[serde(skip)]
    pub retired_players: Vec<domain::retired_player::RetiredPlayer>,
    /// What the daily calendar sweep last saw of the calendar. The sweep runs only when this
    /// differs from the calendar as it stands. `None` after a load, so the first day after one
    /// always sweeps.
    #[serde(skip)]
    pub calendar_fingerprint: Option<u64>,
    /// The bracket fixtures that existed when the current day began, taken before anything is
    /// played. A round drawn during the day is not among them, however it came to be drawn (the
    /// player's own result, another match): its dates were never shown to the player. Dropped at
    /// the end of the day it describes.
    #[serde(skip)]
    pub day_start: Option<DayStart>,
    /// Unemployed managers who have left the active pool, whole and frozen, so a club's past
    /// managers stay readable without every reader of `managers` filtering them out. Skipped on
    /// IPC serde like the other archives. Persistence is the `retired_managers` table.
    #[serde(skip)]
    pub retired_managers: Vec<Manager>,
    /// Read mail older than half a year, moved out of `messages` so the daily response stays small
    /// (`inbox_archive`). Skipped on IPC serde like the other archives; the UI pages it through
    /// `get_archived_messages`. Persistence is the `archived_messages` table.
    #[serde(skip)]
    pub archived_messages: Vec<InboxMessage>,
    /// Tactics the player saved, in the order they made them. Career-scoped, not club-scoped.
    /// Persistence is the `custom_tactics` table.
    #[serde(default)]
    pub custom_tactics: Vec<domain::custom_tactic::CustomTactic>,
    /// True once the player's old browser library of custom tactics has been copied into this
    /// career. The copy runs once: without the mark, a tactic the player deleted would be copied
    /// back from the browser key on the next load. A save from before this existed reads false and
    /// is copied in once more, then marked. Persistence is `game_meta.legacy_tactics_imported`.
    #[serde(default)]
    pub legacy_tactics_imported: bool,
    /// The first date a completed home fixture is paid a gate for (`YYYY-MM-DD`). Fixed by the
    /// first settlement (`finances::gate`), so a save from before per-fixture gates is not paid for
    /// the fixtures it had already played. `None` until then. Persistence is
    /// `game_meta.gate_settled_from`.
    #[serde(default)]
    pub gate_settled_from: Option<String>,
    /// The day the world's yearly work last ran (ISO date): every player aged then, and the year's
    /// growth applied. It is not always the last season end, which is
    /// `end_of_season::last_rollover_on`. A scout's report taken before it no longer describes the
    /// player. `None` until this career's first run; a save from before the field takes it from its
    /// last league season on load (`end_of_season::backfill_last_season_rollover`). Persistence is
    /// `game_meta.last_season_rollover_on`.
    #[serde(default)]
    pub last_season_rollover_on: Option<String>,
    /// How many cash-journal posts existed when the last season ended. Posts at this index and
    /// after belong to the new season, so a settlement on the rollover calendar day after the
    /// cutoff advanced still counts. The format-11 upgrade freezes the old date cutoff at
    /// the end of its journal prefix, or at zero if the career has no known rollover day.
    /// Persistence is `game_meta.last_season_rollover_journal_len`. Skipped on IPC: the live
    /// backend Game is the source of truth, like the journal itself.
    #[serde(skip)]
    pub last_season_rollover_journal_len: Option<u32>,
    /// Names the career this game was installed as (`StateManager::next_career_token`). It travels
    /// to the screen with the game, and a command that writes on the screen's behalf hands it back
    /// to be checked against the active game inside the write. Not saved: a loaded game is
    /// installed again and gets a fresh one. 0 for a game that was never installed (tests).
    #[serde(default)]
    pub career_token: u64,
    /// How many writes the active game has had since it was installed
    /// (`StateManager::update_game` adds one before every write). A screen holding a game from
    /// this career applies a snapshot only when its revision is not older, so a slow refetch
    /// never replaces a newer game. It orders snapshots of ONE career: compare it only together
    /// with `career_token`, which is per-process. Not saved: an installed game starts at 0.
    #[serde(default)]
    pub revision: u64,
    /// Keys of events that have already been announced to the player.
    ///
    /// This is the sent-ledger. It exists because `messages` cannot serve as
    /// one: the player deletes from the inbox and clears it, so "is this id in
    /// `messages`?" answers "is it still in the mailbox", not "was it ever
    /// sent". Generators that used the mailbox as their guard re-fired the
    /// moment a message was removed — see issue #520. Nothing outside
    /// [`crate::inbox`] should write to this.
    #[serde(default)]
    pub emitted_events: BTreeSet<String>,
    /// Per-locale translation bundles from the world package (if any), keyed by
    /// locale code. The frontend merges these into the active i18n namespace so
    /// custom competition `name_key` values resolve to package-supplied strings.
    #[serde(default, skip_serializing_if = "std::collections::HashMap::is_empty")]
    pub extra_translations: std::collections::HashMap<String, serde_json::Value>,
    /// Records which `.ofm` packages were used to build this save.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub package_lockfile: Vec<crate::generator::PackageLock>,
    /// The one seed every random choice on the day path is derived from, through
    /// [`Game::rng_for`]. It is the seed the world was generated from, so a career
    /// can be replayed from its start; `0` only for a game that was never given one
    /// (tests), which is still a fixed seed and so still reproducible.
    #[serde(default)]
    pub seed: u64,
    /// True for a career that began before World Cups were drawn from the game's seed: its
    /// field and groups keep being drawn from the cup year alone, as they were, so a draw
    /// already made is not contradicted by the next. Never set on a new game.
    #[serde(default)]
    pub legacy_world_cup_draw: bool,

    /// Append-only cash journal. `Clone` is a pointer bump; `post` copy-on-writes.
    /// Skipped on IPC serde. Persistence is incremental SQL, not Game JSON.
    #[serde(skip)]
    pub cash_journal: CashJournal,
    /// Ids `post` added since the last successful flush of the live Game.
    /// `SaveManager::save_game` takes `&Game` and cannot clear this; see
    /// `persist_active_game`.
    #[serde(skip)]
    pub cash_journal_dirty_ids: Vec<String>,
    /// Every emergency squad top-up this session made
    /// ([`crate::squad_floor::restore_minimum_squad`]). A diagnostic, not game
    /// state: never saved or sent over IPC, so a loaded game starts it empty.
    /// Ordinary squad planning should leave it empty for AI clubs; tests and
    /// the season harness read it to check that it does.
    #[serde(skip)]
    pub squad_floor_top_ups: Vec<crate::squad_floor::SquadFloorTopUp>,
    /// Manager stints and the club-edition forecasts the board keeps. Skipped on IPC serde like
    /// the edition archive: nothing in the UI reads it. Persistence is the `game_meta.board_json`
    /// column, not Game JSON.
    #[serde(skip)]
    pub board: domain::board::BoardState,
    /// When the world's yearly work last ran and by whose season, and when the season's figures
    /// began. Skipped on IPC like the board. Persistence is the `game_meta.world_year_json` column.
    #[serde(skip)]
    pub world_year: crate::end_of_season::WorldYear,
}

impl serde::Serialize for Game {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        crate::wire::serialize_game(self, serializer)
    }
}

impl<'de> serde::Deserialize<'de> for Game {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        // The derived deserializer (`remote = "Self"`): a legacy JSON save reads as it always did.
        Game::deserialize(deserializer)
    }
}
impl Game {
    /// The manager in charge of `club_id`: one of the AI managers, or the user's own. None for a
    /// club without one, or an id no club has.
    pub fn manager_of_club(&self, club_id: &str) -> Option<&Manager> {
        let manager_id = self
            .teams
            .iter()
            .find(|team| team.id == club_id)?
            .manager_id
            .as_deref()?;
        self.manager_by_id(manager_id)
    }

    /// The manager with `manager_id`. The user's own record first: the managers list holds a copy
    /// of him too, which can lag behind the live one until it is synced.
    pub fn manager_by_id(&self, manager_id: &str) -> Option<&Manager> {
        if self.manager.id == manager_id {
            return Some(&self.manager);
        }
        self.managers
            .iter()
            .find(|manager| manager.id == manager_id)
    }

    pub fn new(
        clock: GameClock,
        manager: Manager,
        teams: Vec<Team>,
        players: Vec<Player>,
        staff: Vec<Staff>,
        messages: Vec<InboxMessage>,
    ) -> Self {
        let manager_id = manager.id.clone();
        let managers = vec![manager.clone()];
        let mut game = Self {
            clock,
            manager,
            manager_id,
            managers,
            teams,
            players,
            staff,
            messages,
            news: vec![],
            competitions: vec![],
            national_teams: vec![],
            followed_region_ids: vec![],
            followed_competition_ids: vec![],
            league: None,
            scouting_assignments: vec![],
            youth_scouting_assignments: vec![],
            scouted_players: vec![],
            board_objectives: vec![],
            season_context: SeasonContext::default(),
            days_since_last_job_offer: None,
            available_staff_market_last_activity_date: None,
            vacant_team_days: HashMap::new(),
            world_history: WorldHistoryArchive::default(),
            edition_archive: Default::default(),
            retired_players: Vec::new(),
            calendar_fingerprint: None,
            day_start: None,
            retired_managers: Vec::new(),
            custom_tactics: Vec::new(),
            legacy_tactics_imported: false,
            gate_settled_from: None,
            last_season_rollover_on: None,
            last_season_rollover_journal_len: None,
            career_token: 0,
            revision: 0,
            archived_messages: Vec::new(),
            emitted_events: BTreeSet::new(),
            extra_translations: std::collections::HashMap::new(),
            package_lockfile: vec![],
            seed: 0,
            legacy_world_cup_draw: false,
            cash_journal: CashJournal::default(),
            cash_journal_dirty_ids: Vec::new(),
            squad_floor_top_ups: Vec::new(),
            // A game made now has nothing to adopt: every step of `board_state` is already in.
            board: domain::board::BoardState {
                adoption_version: crate::board_state::CURRENT_ADOPTION_VERSION,
                ..domain::board::BoardState::default()
            },
            world_year: Default::default(),
        };
        game.promote_legacy_league();
        crate::football_identity::upgrade_game_football_identities(&mut game);
        crate::season_context::refresh_game_context(&mut game);
        game
    }

    pub fn sync_user_manager_record(&mut self) {
        let user_manager_id = self.manager_id.clone();
        if let Some(existing) = self
            .managers
            .iter_mut()
            .find(|manager| manager.id == user_manager_id)
        {
            *existing = self.manager.clone();
        } else {
            self.managers.push(self.manager.clone());
        }
    }

    pub fn promote_legacy_league(&mut self) {
        if self.competitions.is_empty()
            && let Some(league) = self.league.clone()
        {
            self.competitions.push(league);
        }
        self.sync_legacy_league();
    }

    pub fn sync_legacy_league(&mut self) {
        // The legacy `league` field backs the home dashboard (next match, league
        // position, etc.), so it must mirror the competition the user's club
        // actually plays in — not just the first competition in the world.
        //
        // When there is nothing to sync from, leave the mirror alone rather than clearing it. A
        // save written before `competitions` existed has the legacy field as its only copy, and
        // `promote_legacy_league` fills `competitions` from it on load — so an empty vector here
        // means "no competitions to mirror", never "the user has no league". Clearing it cost the
        // delegate path its round summary, which reads the mirror.
        //
        // A manager out of work follows the league of the last club he managed
        // (`end_of_season::followed_club`), as the season's preview, awards and summary do, so a
        // sacked manager's Home screens read the league he left instead of the world's first
        // competition (#1296). One who has never had a club still mirrors the first competition:
        // the season's rollover reads the mirror and must not freeze, and the screens show him
        // nothing of it.
        if let Some(index) = self.mirror_competition_index() {
            self.league = Some(self.competitions[index].clone());
        }
    }

    /// Index of the competition the legacy mirror shows: the user's club's competition, else the
    /// followed club's ladder table, else the first competition. `None` when there are none.
    ///
    /// One selector for every writer of the mirror, so a rumour filed against it lands in the
    /// competition the next sync will mirror (#1449).
    pub(crate) fn mirror_competition_index(&self) -> Option<usize> {
        self.user_competition_index()
            .or_else(|| {
                let club = crate::end_of_season::followed_club(self)?;
                let table = crate::end_of_season::club_league_table(self, club)?;
                self.competitions
                    .iter()
                    .position(|competition| competition.id == table.id)
            })
            .or((!self.competitions.is_empty()).then_some(0))
    }

    /// Every competition the world is actually playing, legacy saves included.
    ///
    /// `competitions` is the modern home for them; a save old enough to predate
    /// it has one competition sitting in `league` and nothing in the list. Any
    /// pass over the world's fixtures owes both shapes the same answer.
    pub fn competitions_in_play(&self) -> &[League] {
        if self.competitions.is_empty() {
            self.league.as_slice()
        } else {
            &self.competitions
        }
    }

    /// Simulation moves one competition into the legacy slot with `mem::take`.
    /// Read it in place of the empty table, never in addition to a real schedule
    /// that may have changed since the mirror was last refreshed.
    pub(crate) fn matchday_competitions(&self) -> impl Iterator<Item = &League> {
        self.competitions_in_play().iter().map(|table| {
            if table.id.is_empty() && table.fixtures.is_empty() {
                self.league.as_ref().unwrap_or(table)
            } else {
                table
            }
        })
    }

    /// [`Self::competitions_in_play`], to change them. The mirror is not written again:
    /// [`Self::sync_legacy_league`] does that.
    pub(crate) fn competitions_in_play_mut(&mut self) -> &mut [League] {
        if self.competitions.is_empty() {
            self.league.as_mut_slice()
        } else {
            &mut self.competitions
        }
    }

    /// Whether the user's club has a scheduled fixture on `date`: the source of truth for "is today
    /// a match day" ([`Self::scheduled_user_fixture_on`]).
    pub fn user_has_scheduled_match_on(&self, date: &str) -> bool {
        self.scheduled_user_fixture_on(date).is_some()
    }

    /// Where the user's scheduled fixture on `date` is: the index of its competition in
    /// `competitions`, and the fixture's index within it. Every competition counts, league or cup,
    /// followed or not: the match is the user's to play either way. The legacy `league` mirror is
    /// not asked while there are competitions, because it misses cups and the turn loop swaps
    /// competitions through it.
    ///
    /// The competition is `None` for a game with no `competitions`: its one league is in the
    /// legacy `league` slot already, and the caller leaves it there.
    pub fn scheduled_user_fixture_on(&self, date: &str) -> Option<(Option<usize>, usize)> {
        let team_id = self.manager.team_id.as_deref()?;
        let due = |competition: &League| {
            competition.fixtures.iter().position(|fixture| {
                fixture.date == date
                    && fixture.status == FixtureStatus::Scheduled
                    && Self::is_match_of_club(competition, fixture, team_id)
            })
        };
        if self.competitions.is_empty() {
            return Some((None, due(self.league.as_ref()?)?));
        }
        self.competitions
            .iter()
            .enumerate()
            .find_map(|(index, competition)| Some((Some(index), due(competition)?)))
    }

    /// The user's next scheduled fixture in any competition they play in, on or after today.
    /// Cups and the domestic league share this answer, so a cup tie tomorrow is the next match
    /// even while the legacy mirror still holds the league.
    pub fn user_next_scheduled_fixture(&self) -> Option<&domain::league::Fixture> {
        let team_id = self.manager.team_id.as_deref()?;
        let today = self.clock.today().to_iso();
        self.competitions_in_play()
            .iter()
            .flat_map(|competition| {
                competition
                    .fixtures
                    .iter()
                    .filter(move |fixture| Self::is_match_of_club(competition, fixture, team_id))
            })
            .filter(|fixture| {
                fixture.date.as_str() >= today.as_str()
                    && fixture.status == FixtureStatus::Scheduled
            })
            .min_by(|a, b| a.date.cmp(&b.date).then(a.id.cmp(&b.id)))
    }

    /// Every fixture of the user's club, played or not, with the competition it belongs to, by date:
    /// the matches the schedule screen shows the club in, also in a competition the career does not
    /// follow. Empty when they manage nobody.
    pub fn user_fixtures(&self) -> Vec<(&League, &domain::league::Fixture)> {
        let Some(team_id) = self.manager.team_id.as_deref() else {
            return Vec::new();
        };
        let mut fixtures: Vec<_> = self
            .competitions_in_play()
            .iter()
            .flat_map(|competition| {
                competition
                    .fixtures
                    .iter()
                    .map(move |fixture| (competition, fixture))
            })
            .filter(|(competition, fixture)| Self::is_match_of_club(competition, fixture, team_id))
            .collect();
        fixtures.sort_by(|(_, a), (_, b)| a.date.cmp(&b.date).then(a.id.cmp(&b.id)));
        fixtures
    }

    /// Whether the club `team_id` plays in `fixture`, a match of `competition`. A national team's
    /// match never is a club's, even when a package gives a club the id of a national side: the
    /// national-team engine plays it, and no club match can be started from it.
    pub(crate) fn is_match_of_club(
        competition: &League,
        fixture: &domain::league::Fixture,
        team_id: &str,
    ) -> bool {
        competition.kind != CompetitionType::InternationalNation
            && fixture.competition != FixtureCompetition::InternationalNation
            && (fixture.home_team_id == team_id || fixture.away_team_id == team_id)
    }

    /// The only league a pre-competitions save has, if the user's club plays in it. `None` once
    /// `competitions` is populated: the mirror is then a snapshot, never a source. `None` when the
    /// manager is unemployed or their club is not in that copy.
    fn legacy_league_when_competitions_empty(&self) -> Option<&League> {
        self.competitions
            .is_empty()
            .then_some(self.league.as_ref())
            .flatten()
            .filter(|league| self.user_club_takes_part_in(league))
    }

    /// Whether the user's club takes part in `competition`. `false` when they manage nobody.
    fn user_club_takes_part_in(&self, competition: &League) -> bool {
        let Some(team_id) = self.manager.team_id.as_deref() else {
            return false;
        };
        Self::club_takes_part_in(competition, team_id)
    }

    /// Membership is public and independent of whether the manager has taken a club yet.
    pub(crate) fn club_takes_part_in(competition: &League, team_id: &str) -> bool {
        competition
            .standings
            .iter()
            .any(|entry| entry.team_id == team_id)
            || competition.participant_ids.iter().any(|id| id == team_id)
    }

    /// Index of the competition the user's club plays in, preferring its
    /// domestic league. `None` when unemployed or no competition lists the club.
    ///
    /// Shared with the transfer log so a record involving the user's club lands in the same
    /// competition `sync_legacy_league` mirrors, rather than one the mirror never shows.
    pub(crate) fn user_competition_index(&self) -> Option<usize> {
        self.manager
            .team_id
            .as_deref()
            .and_then(|club_id| self.club_competition_index(club_id))
    }

    /// The same competition hiring will mirror, before or after the manager joins the club.
    pub(crate) fn club_competition_index(&self, club_id: &str) -> Option<usize> {
        self.competitions
            .iter()
            .position(|competition| {
                competition.kind == CompetitionType::League
                    && Self::club_takes_part_in(competition, club_id)
            })
            .or_else(|| {
                self.competitions
                    .iter()
                    .position(|competition| Self::club_takes_part_in(competition, club_id))
            })
    }

    /// The user's domestic **league**, and only that: `None` when their club plays cup football
    /// only, which is a real state rather than an error.
    ///
    /// Distinct from [`Self::user_competition`], which falls back to *any* competition the club
    /// takes part in. That fallback is right for "which competition is this manager's" and wrong for
    /// anything needing a league table: a knockout cup has no table, and its "matchday" is a round
    /// number from a different sequence, so borrowing it produces a digest describing nothing.
    pub fn user_league(&self) -> Option<&League> {
        self.competitions
            .iter()
            .find(|competition| {
                competition.kind == CompetitionType::League
                    && self.user_club_takes_part_in(competition)
            })
            .or_else(|| {
                self.legacy_league_when_competitions_empty()
                    .filter(|league| league.kind == CompetitionType::League)
            })
    }

    /// The competition the user's club plays in, preferring its domestic league.
    ///
    /// Distinct from [`Self::primary_competition`], which is just the first
    /// competition in the world — in a multi-competition save those are rarely
    /// the same thing.
    pub fn user_competition(&self) -> Option<&League> {
        self.user_competition_index()
            .map(|index| &self.competitions[index])
            .or_else(|| self.legacy_league_when_competitions_empty())
    }

    pub fn primary_competition(&self) -> Option<&League> {
        self.competitions.first().or(self.league.as_ref())
    }

    /// Confederation/region id for a country code. Prefers the world's own
    /// data — a domestic competition's declared region — so data-defined
    /// confederations are respected at runtime, falling back to the built-in
    /// nation catalog for countries the world doesn't place itself.
    pub fn region_for_country(&self, country_code: &str) -> String {
        self.competitions
            .iter()
            .filter(|competition| competition.country_id.as_deref() == Some(country_code))
            .find_map(|competition| competition.region_id.clone())
            .unwrap_or_else(|| crate::nations::region_for_code(country_code).to_string())
    }

    /// A club's display name, or its id when no club has it — the fallback
    /// every inbox message, news item and result row wants, so a dangling id
    /// still says something rather than nothing.
    pub fn team_name_or_id(&self, team_id: &str) -> String {
        self.teams
            .iter()
            .find(|team| team.id == team_id)
            .map(|team| team.name.clone())
            .unwrap_or_else(|| team_id.to_string())
    }

    /// Whether the player follows `competition`: it and its region are among those the career
    /// chose. It decides what the news covers, never how a match is played. An empty set follows
    /// everything, as in a world that never chose.
    pub fn follows_competition(&self, competition: &League) -> bool {
        let region_selected = self.followed_region_ids.is_empty()
            || competition
                .region_id
                .as_ref()
                .is_none_or(|region_id| self.followed_region_ids.contains(region_id));
        let competition_selected = self.followed_competition_ids.is_empty()
            || self.followed_competition_ids.contains(&competition.id);
        competition_selected && region_selected
    }

    pub fn primary_competition_mut(&mut self) -> Option<&mut League> {
        if self.competitions.is_empty()
            && let Some(league) = self.league.clone()
        {
            self.competitions.push(league);
        }
        self.competitions.first_mut()
    }

    pub fn competition_by_id(&self, competition_id: &str) -> Option<&League> {
        self.competitions
            .iter()
            .find(|competition| competition.id == competition_id)
    }

    pub fn competition_by_id_mut(&mut self, competition_id: &str) -> Option<&mut League> {
        self.competitions
            .iter_mut()
            .find(|competition| competition.id == competition_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::GameClock;
    use domain::date::Day;
    use domain::league::Fixture;
    use domain::manager::Manager;

    fn game_with_only_a_legacy_league() -> Game {
        let clock = GameClock::new(Day::from_ymd(2025, 6, 15).unwrap().noon());
        let manager = Manager::new(
            "mgr1".to_string(),
            "Test".to_string(),
            "Manager".to_string(),
            "1980-01-01".to_string(),
            "England".to_string(),
        );
        let mut game = Game::new(clock, manager, vec![], vec![], vec![], vec![]);
        game.competitions.clear();
        game.league = Some(League::new(
            "league1".to_string(),
            "Test League".to_string(),
            1,
            &["team1".to_string(), "team2".to_string()],
        ));
        game
    }

    #[test]
    fn syncing_with_no_competitions_keeps_the_legacy_league() {
        // The shape of a save written before `competitions` existed: the legacy field is the only
        // copy of the user's league. `promote_legacy_league` fills the vector from it in the save
        // reader, so an empty vector here means "nothing to mirror", never "the user has no
        // league" — and this used to clear the field, destroying the only copy. It cost the
        // delegate path its round summary, which reads the mirror.
        let mut game = game_with_only_a_legacy_league();

        game.sync_legacy_league();

        assert_eq!(
            game.league.as_ref().map(|league| league.id.as_str()),
            Some("league1"),
            "syncing from an empty competition list must not erase the league it was mirroring"
        );
    }

    #[test]
    fn syncing_still_mirrors_the_users_competition_when_there_is_one() {
        let mut game = game_with_only_a_legacy_league();
        game.manager.hire("team3".to_string());
        let mut other = League::new(
            "league2".to_string(),
            "Their League".to_string(),
            1,
            &["team3".to_string(), "team4".to_string()],
        );
        other.participant_ids = vec!["team3".to_string(), "team4".to_string()];
        game.competitions = vec![other];

        game.sync_legacy_league();

        assert_eq!(
            game.league.as_ref().map(|league| league.id.as_str()),
            Some("league2"),
            "with a competition to mirror, the stale legacy copy is replaced"
        );
    }

    fn division_with_matches(id: &str, matches: &[(&str, &str, &str)]) -> League {
        let mut league = League::new(id.to_string(), id.to_string(), 1, &[]);
        league.fixtures = matches
            .iter()
            .map(|(date, home, away)| Fixture {
                date: date.to_string(),
                home_team_id: home.to_string(),
                away_team_id: away.to_string(),
                status: FixtureStatus::Scheduled,
                ..Fixture::default()
            })
            .collect();
        league
    }

    /// Given a career that follows only an Argentine league, though the user's club plays in
    ///       England's second division and has a match there today
    /// When the user's match is looked for
    /// Then it is found in that division, and today is a match day: following decides the news,
    ///      not who plays the match
    #[test]
    fn the_users_match_is_found_in_a_division_the_career_does_not_follow() {
        let mut game = game_with_only_a_legacy_league();
        game.manager.hire("eng-00".to_string());
        game.competitions = vec![
            division_with_matches("ar-d1", &[("2036-05-01", "arg-00", "arg-01")]),
            division_with_matches(
                "eng-d2",
                &[
                    ("2036-04-24", "eng-01", "eng-00"),
                    ("2036-05-01", "eng-00", "eng-01"),
                ],
            ),
        ];
        game.followed_competition_ids = vec!["ar-d1".to_string()];

        assert_eq!(
            game.scheduled_user_fixture_on("2036-05-01"),
            Some((Some(1), 1))
        );
        assert!(game.user_has_scheduled_match_on("2036-05-01"));
        assert_eq!(game.scheduled_user_fixture_on("2036-05-02"), None);
    }

    /// Given a package club with the id of a national side, which plays today, while the club's own
    ///       match is a week later
    /// When the user's match, next match and matches are looked for
    /// Then only the club's own is found: the national-team engine plays the other
    #[test]
    fn a_national_team_with_the_clubs_id_plays_no_match_of_the_users() {
        for (kind, competition) in [
            (
                CompetitionType::InternationalNation,
                FixtureCompetition::InternationalNation,
            ),
            (
                CompetitionType::InternationalNation,
                FixtureCompetition::Cup,
            ),
            (
                CompetitionType::Cup,
                FixtureCompetition::InternationalNation,
            ),
        ] {
            let mut game = game_with_only_a_legacy_league();
            game.clock = GameClock::new(Day::from_ymd(2036, 5, 1).unwrap().noon());
            game.manager.hire("nt-br".to_string());
            let mut tournament =
                division_with_matches("nations", &[("2036-05-01", "nt-br", "nt-ar")]);
            tournament.kind = kind;
            tournament.fixtures[0].competition = competition;
            game.competitions = vec![
                tournament,
                division_with_matches("br-d1", &[("2036-05-08", "nt-br", "br-01")]),
            ];

            assert_eq!(game.scheduled_user_fixture_on("2036-05-01"), None);
            assert_eq!(
                game.scheduled_user_fixture_on("2036-05-08"),
                Some((Some(1), 0))
            );
            let next = game.user_next_scheduled_fixture().expect("a league match");
            assert_eq!(next.date, "2036-05-08");
            let dates: Vec<&str> = game
                .user_fixtures()
                .iter()
                .map(|(_, fixture)| fixture.date.as_str())
                .collect();
            assert_eq!(dates, ["2036-05-08"]);
        }
    }

    /// Given a save written before competitions existed, whose only league is the mirror
    /// When the user's match is looked for
    /// Then it is found and no competition is named, so the caller leaves the mirror where it is
    #[test]
    fn a_match_in_the_legacy_league_names_no_competition() {
        let mut game = game_with_only_a_legacy_league();
        game.manager.hire("eng-00".to_string());
        game.league = Some(division_with_matches(
            "legacy",
            &[("2036-05-01", "eng-00", "eng-01")],
        ));

        assert_eq!(
            game.scheduled_user_fixture_on("2036-05-01"),
            Some((None, 0))
        );
        assert!(game.user_has_scheduled_match_on("2036-05-01"));
    }

    /// A world of two divisions, the first listed holding a1 and a2, the second b1 and b2.
    fn two_division_world() -> Game {
        let mut game = game_with_only_a_legacy_league();
        let division = |id: &str, clubs: [&str; 2]| {
            let clubs = clubs.map(String::from);
            let mut league = League::new(id.to_string(), id.to_string(), 1, &clubs);
            league.participant_ids = clubs.to_vec();
            league
        };
        game.competitions = vec![
            division("first", ["a1", "a2"]),
            division("second", ["b1", "b2"]),
        ];
        game
    }

    /// The manager sacked from `club` as the game records it: a stint opened there and closed (a
    /// bare `hire` opens none, so he would have no last club).
    fn sack_from(game: &mut Game, club: &str) {
        game.manager.hire(club.to_string());
        game.manager
            .career_history
            .push(domain::manager::ManagerCareerEntry::open(
                club.to_string(),
                club.to_string(),
                "2024-07-01".to_string(),
            ));
        game.manager.fire("2025-03-01");
    }

    fn rumour_player(id: &str, team_id: &str) -> Player {
        let mut player = Player::new(
            id.to_string(),
            id.to_string(),
            id.to_string(),
            "2000-01-01".to_string(),
            "England".to_string(),
            Position::Forward,
            PlayerAttributes {
                pace: 60,
                stamina: 60,
                strength: 60,
                agility: 60,
                passing: 60,
                shooting: 60,
                tackling: 60,
                dribbling: 60,
                defending: 60,
                positioning: 60,
                vision: 60,
                decisions: 60,
                composure: 60,
                aggression: 60,
                teamwork: 60,
                leadership: 60,
                handling: 30,
                reflexes: 30,
                aerial: 60,
            },
        );
        player.team_id = Some(team_id.to_string());
        player.market_value = 1_000_000;
        player.morale = 70;
        player.stage_contract_end(Some("2028-06-30".to_string()));
        player
    }

    fn mirrored(game: &Game) -> Option<&str> {
        game.league.as_ref().map(|league| league.id.as_str())
    }

    /// Given a manager sacked from a second-division club, in a world whose first listed division
    ///       is another club's
    /// When the legacy mirror is synced
    /// Then it is the second division, the league he left: the Home screens that read the mirror
    ///      follow him as the season summary does, not the world's first competition
    #[test]
    fn a_sacked_managers_mirror_is_the_league_of_his_last_club() {
        let mut game = two_division_world();
        sack_from(&mut game, "b1");

        game.sync_legacy_league();

        assert_eq!(mirrored(&game), Some("second"));
    }

    /// Given a manager who has never had a club
    /// When the legacy mirror is synced
    /// Then it is still the first competition: the season's rollover reads the mirror and must not
    ///      freeze, so what the Home screens show him is a display question, not the mirror's
    #[test]
    fn a_manager_who_never_had_a_club_still_mirrors_the_first_competition() {
        let mut game = two_division_world();

        game.sync_legacy_league();

        assert_eq!(mirrored(&game), Some("first"));
    }

    /// Given a manager with a club in the second division
    /// When the legacy mirror is synced
    /// Then it is his club's competition, as before (a club beats a last club)
    #[test]
    fn an_employed_managers_mirror_is_his_clubs_competition() {
        let mut game = two_division_world();
        game.manager.hire("b2".to_string());

        game.sync_legacy_league();

        assert_eq!(mirrored(&game), Some("second"));
    }

    /// Given a manager sacked from a club that no league table lists
    /// When the legacy mirror is synced
    /// Then it falls back to the first competition, as for a manager with no club
    #[test]
    fn a_sacked_managers_mirror_falls_back_when_his_last_club_has_no_table() {
        let mut game = two_division_world();
        sack_from(&mut game, "nowhere");

        game.sync_legacy_league();

        assert_eq!(mirrored(&game), Some("first"));
    }

    /// Given a manager sacked from a club that played an opening and a closing table, and the
    ///       stale mirror still holding the opening one
    /// When the mirror is synced and the weekly rumour writer runs
    /// Then the mirror follows the later table, and the new rumour is filed against that table,
    ///      never the opening one.
    #[test]
    fn a_sacked_managers_mirror_follows_the_later_split_season_table() {
        let mut game = two_division_world();
        let mut opening = League::new(
            "eng-opening".to_string(),
            "Opening".to_string(),
            1,
            &["b1".to_string(), "b2".to_string()],
        );
        let mut closing = League::new(
            "eng-closing".to_string(),
            "Closing".to_string(),
            1,
            &["b1".to_string(), "b2".to_string()],
        );
        let completed = |competition: &str, id: &str, date: &str| domain::league::Fixture {
            id: id.to_string(),
            competition_id: competition.to_string(),
            date: date.to_string(),
            home_team_id: "b1".to_string(),
            away_team_id: "b2".to_string(),
            status: FixtureStatus::Completed,
            ..Default::default()
        };
        opening.fixtures = vec![completed("eng-opening", "opening-1", "2025-01-15")];
        closing.fixtures = vec![completed("eng-closing", "closing-1", "2025-05-20")];
        let opening_mirror = opening.clone();
        game.league = Some(opening.clone());
        game.competitions = vec![opening, closing];
        game.players.push(rumour_player("rumour-target", "b2"));
        sack_from(&mut game, "b1");

        assert_eq!(game.mirror_competition_index(), Some(1));
        game.sync_legacy_league();

        assert_eq!(mirrored(&game), Some("eng-closing"));

        // Put the stale opening table back in the legacy mirror: the writer must choose the
        // closing competition from the selector, not whatever the mirror happens to hold.
        game.league = Some(opening_mirror);
        let date = "2025-06-15T12:00:00Z";
        let articles = crate::turn::generate_weekly_rumours_for_test(&mut game, "test", date);
        let has_target = |league: &League| {
            league
                .transfer_rumours
                .iter()
                .any(|rumour| rumour.player_id == "rumour-target")
        };

        assert!(
            has_target(&game.competitions[1]),
            "the rumour is filed against the closing table: {:?}",
            game.competitions[1].transfer_rumours
        );
        assert!(
            game.league.as_ref().is_some_and(has_target),
            "the synced mirror carries the same rumour"
        );
        assert!(
            game.competitions[0].transfer_rumours.is_empty(),
            "the opening table receives no rumour"
        );
        assert!(
            articles
                .iter()
                .any(|article| article.id.contains("rumour-target")),
            "the generated article is returned"
        );
    }

    /// Given a save with no competitions and only the legacy league, and the manager hired there
    /// When the user's league is asked
    /// Then it is that league: the only copy a pre-competitions save has
    #[test]
    fn user_league_reads_the_legacy_copy_when_competitions_are_empty() {
        let mut game = game_with_only_a_legacy_league();
        game.manager.hire("team1".to_string());

        assert_eq!(
            game.user_league().map(|league| league.id.as_str()),
            Some("league1")
        );
    }

    /// Given the user's domestic league in competitions and a cup sitting in the legacy mirror
    /// When the user's league is asked
    /// Then it is the domestic league, never the cup the turn loop left in the slot
    #[test]
    fn user_league_ignores_a_cup_left_in_the_mirror() {
        let mut game = game_with_only_a_legacy_league();
        game.manager.hire("team1".to_string());
        let mut cup = League::new(
            "cup1".to_string(),
            "Cup".to_string(),
            1,
            &["team1".to_string(), "team2".to_string()],
        );
        cup.kind = CompetitionType::Cup;
        game.league = Some(cup);
        game.competitions = vec![League::new(
            "league1".to_string(),
            "Test League".to_string(),
            1,
            &["team1".to_string(), "team2".to_string()],
        )];

        assert_eq!(
            game.user_league().map(|league| league.id.as_str()),
            Some("league1")
        );
    }

    /// Given a save with no competitions and a cup sitting in the legacy slot, and the manager hired
    /// When the user's league and competition are asked
    /// Then the league is none (a cup is not a table) and the competition is that cup
    #[test]
    fn user_league_ignores_a_cup_left_as_the_only_legacy_copy() {
        let mut game = game_with_only_a_legacy_league();
        game.manager.hire("team1".to_string());
        let mut cup = League::new(
            "cup1".to_string(),
            "Cup".to_string(),
            1,
            &["team1".to_string(), "team2".to_string()],
        );
        cup.kind = CompetitionType::Cup;
        game.league = Some(cup);

        assert_eq!(game.user_league().map(|league| league.id.as_str()), None);
        assert_eq!(
            game.user_competition()
                .map(|competition| competition.id.as_str()),
            Some("cup1")
        );
    }

    /// Given a save with no competitions and a league sitting in the legacy slot, and no club
    /// When the user's league and competition are asked
    /// Then both are none: an unemployed manager has no competition
    #[test]
    fn user_league_is_none_when_the_manager_is_unemployed_even_with_a_legacy_copy() {
        let game = game_with_only_a_legacy_league();

        assert_eq!(game.user_league().map(|league| league.id.as_str()), None);
        assert_eq!(
            game.user_competition()
                .map(|competition| competition.id.as_str()),
            None
        );
    }

    /// Given a save with no competitions and a league of team1 and team2 in the legacy slot
    /// When the manager is hired at a club that league does not list
    /// Then the user's league is none: that copy is not theirs
    #[test]
    fn user_league_is_none_when_the_hired_club_is_not_in_the_legacy_copy() {
        let mut game = game_with_only_a_legacy_league();
        game.manager.hire("team3".to_string());

        assert_eq!(game.user_league().map(|league| league.id.as_str()), None);
        assert_eq!(
            game.user_competition()
                .map(|competition| competition.id.as_str()),
            None
        );
    }

    fn scheduled_fixture(id: &str, date: &str, home: &str, away: &str) -> domain::league::Fixture {
        domain::league::Fixture {
            id: id.to_string(),
            date: date.to_string(),
            home_team_id: home.to_string(),
            away_team_id: away.to_string(),
            status: FixtureStatus::Scheduled,
            ..Default::default()
        }
    }

    /// Given a cup tie tomorrow in competitions and a league match next week sitting in the mirror
    /// When the next scheduled fixture is asked
    /// Then it is the cup tie: the next match is the earliest in any competition the club plays
    #[test]
    fn the_next_scheduled_fixture_is_the_earliest_in_any_competition() {
        let mut game = game_with_only_a_legacy_league();
        game.manager.hire("team1".to_string());
        let mut league = League::new(
            "league1".to_string(),
            "Test League".to_string(),
            1,
            &["team1".to_string(), "team2".to_string()],
        );
        league.fixtures = vec![scheduled_fixture(
            "league-week",
            "2025-06-22",
            "team1",
            "team2",
        )];
        let mut cup = League::new(
            "cup1".to_string(),
            "Cup".to_string(),
            1,
            &["team1".to_string(), "team2".to_string()],
        );
        cup.kind = CompetitionType::Cup;
        cup.fixtures = vec![scheduled_fixture("cup-tie", "2025-06-16", "team2", "team1")];
        game.league = Some(league.clone());
        game.competitions = vec![league, cup];

        let next = game
            .user_next_scheduled_fixture()
            .expect("the cup tie is tomorrow");
        assert_eq!(next.id, "cup-tie");
        assert_eq!(next.date, "2025-06-16");
    }
}
