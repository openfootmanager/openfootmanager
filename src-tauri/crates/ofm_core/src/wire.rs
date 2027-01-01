//! What leaves the backend of a player's potential: nothing.
//!
//! A player's potential is the game's hidden truth. The club may read an opinion of it, a range,
//! on his profile (`player_knowledge::potential_opinion`), and never the number, its own players
//! included (maintainer, 21 Oct). The true value stays where the game needs it: in the live game
//! and in the save.
//!
//! So `Game` serializes its players, and the youth prospects its messages carry, with potential 0
//! (`players_for_reader`, `messages_for_reader`). `Game`'s JSON is only ever a copy
//! for a reader (the screens, every command that returns it or a response that embeds it, and the
//! MCP game-state dumps), never the save: the database stores players and message contexts
//! through their own types (`db::repositories`), and a legacy JSON save is only ever read. Doing it
//! in the serializer means a new path to the screens cannot leak by forgetting to redact.
//!
//! Outside a `Game`, the club's own squad uses `without_potential`, the archive uses
//! [`ReaderPlayer::archived`], and the inbox and its archive use `message_for_readers`.
//!
//! The one reader who needs the truth is the harness that checks a save against the live game
//! (`truthful_value`).
//!
//! **Who the copy is for.** `Game`'s serializer (`serialize_game`) writes for the reader already
//! set, if one is, and otherwise for the manager's club. The setting lives in a thread-local for
//! the length of one synchronous `serialize` call, behind a guard that restores the reader before
//! it, so a nested or unwinding call leaves nothing behind. The club's copy writes each player as
//! a [`ReaderPlayer`]: his rating and attributes only when the club knows him, his value as
//! [`VisibleValue`] gives it, his current and recorded wages only when [`VisibleWage`] gives an exact
//! figure. Game's players
//! written with no reader set (the derived serializer called directly) are written for no club at
//! all, so everyone is unknown: never as the truth, and never with a rival's rating.
//! A raw `Player` serializes as he is, so new reader paths must project him too.
//!
//! **Match reports.** Every match in the world is played, so a season holds some 9,000 reports, a
//! third of the game's JSON, and a screen reads one only when it shows that match. A reader's copy
//! keeps the reports of his own club's matches; another match's is asked for on its own
//! (`slices::schedule::query_match_report`).
//!
//! **Tables.** A reader's copy has every table in order (`domain::league::standings_in_order`), so
//! no screen sorts one. The game and the save keep theirs as they are.
//!
//! **Knockout rounds.** Each goes out with the stage its stored name stands for
//! (`KnockoutStage::named`), so no screen reads the English name. The game and the save hold the
//! name alone.
//!
//! **Ages.** Every player, staff member and youth prospect goes out with his age on the game's date
//! (`age_for_readers`), so no screen counts birthdays. The game and the save hold the date alone.
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use domain::age::age_on;
use domain::competition_calendar::CalendarMetadata;
use domain::contract_ledger::{ContractSource, ReleaseReason};
use domain::date::Day;
use domain::league::{
    Berth, CompetitionRules, CompetitionScope, CompetitionType, CompletedTransfer, Fixture,
    GroupState, KnockoutRoundState, League, MatchResult, StandingEntry, TransferRumour,
    standings_in_order,
};
use domain::message::InboxMessage;
use domain::news::NewsArticle;
use domain::player::{
    ActiveLoan, CareerEntry, Footedness, Injury, LoanOffer, Player, PlayerAttributes, PlayerMedia,
    PlayerMoraleCore, PlayerMovementEntry, PlayerMovementKind, PlayerSeasonStats, PlayerTrait,
    Position, SquadRole, TransferOffer,
};
use domain::staff::Staff;
use domain::team::TrainingFocus;
use serde::Serialize;
use serde::ser::{SerializeSeq, Serializer};
use ts_rs::TS;

use crate::game::Game;
use crate::knockout_stage::KnockoutStage;
use crate::player_knowledge::{KnowledgeView, VisibleValue, VisibleWage, knows_rating};

/// Who a game's JSON is being written for.
#[derive(Clone)]
enum Reader {
    /// The manager's club, with what it knows of each player: what every screen and MCP tool
    /// receives.
    Club(Rc<KnowledgeView>),
    /// The save harness and the developers' dump: every player as the game holds him.
    Truthful,
}

thread_local! {
    static READER: RefCell<Option<Reader>> = const { RefCell::new(None) };
}

/// The reader set for as long as the scope lives; dropping it restores the one before.
///
/// Not `Send`: a scope held across an `.await` could be dropped on another worker thread, restoring
/// that thread's reader and leaving this one's set. As it is, such a future fails to compile.
struct ReaderScope {
    previous: Option<Reader>,
    _not_send: std::marker::PhantomData<*const ()>,
}

impl ReaderScope {
    fn enter(reader: Reader) -> Self {
        Self {
            previous: READER.with(|current| current.replace(Some(reader))),
            _not_send: std::marker::PhantomData,
        }
    }
}

impl Drop for ReaderScope {
    fn drop(&mut self) {
        let previous = self.previous.take();
        READER.with(|current| *current.borrow_mut() = previous);
    }
}

/// The reader set now, cloned out so no borrow is held while anything is written: writing
/// re-enters (a game inside a response, a scope inside a scope).
fn current_reader() -> Option<Reader> {
    READER.with(|current| current.borrow().clone())
}

/// What the reader's club knows, or `None` in the truthful scope. When nobody said who is reading
/// it is the view of no club, so everything a club would have to know is left out.
fn readers_view() -> Option<Rc<KnowledgeView>> {
    match current_reader() {
        Some(Reader::Truthful) => None,
        Some(Reader::Club(view)) => Some(view),
        None => Some(Rc::new(KnowledgeView::of_nobody())),
    }
}

/// `Game`'s serializer (`impl Serialize for Game`): the game written for the reader already set,
/// or else for the manager's club, through the derived serializer.
pub(crate) fn serialize_game<S: Serializer>(game: &Game, serializer: S) -> Result<S::Ok, S::Error> {
    let _scope = current_reader()
        .is_none()
        .then(|| ReaderScope::enter(Reader::Club(Rc::new(KnowledgeView::of(game)))));
    // The derived serializer, an inherent function (`remote = "Self"` on `Game`); the trait method
    // would come back here.
    Game::serialize(game, serializer)
}

/// A competition as a reader receives it: every field of [`League`], its fixtures without other
/// clubs' match reports (`ReaderFixtures`), its tables in order, its knockout rounds with their
/// stages. Borrowed, so no copy of a season's fixtures is made.
#[derive(Serialize, TS)]
#[ts(rename = "League")]
pub(crate) struct ReaderLeague<'a> {
    id: &'a str,
    name: &'a str,
    kind: &'a CompetitionType,
    scope: &'a CompetitionScope,
    season: u32,
    region_id: Option<&'a str>,
    country_id: Option<&'a str>,
    required_region_ids: &'a [String],
    participant_ids: &'a [String],
    rules: &'a CompetitionRules,
    // A report left out is the `null` a `MatchResult` already allows.
    #[ts(as = "Vec<Fixture>")]
    fixtures: ReaderFixtures<'a>,
    standings: Vec<&'a StandingEntry>,
    #[ts(as = "Vec<GroupState>")]
    groups: Vec<ReaderGroup<'a>>,
    knockout_rounds: Vec<ReaderKnockoutRound<'a>>,
    transfer_log: &'a [CompletedTransfer],
    transfer_rumours: &'a [TransferRumour],
    priority: u32,
    /// Qualification berths this competition awards, evaluated at rollover.
    berths: &'a [Berth],
    /// Calendar month the season starts (1–12). Stored so rollover can compute
    /// the correct next-season start date without re-reading the definition.
    season_start_month: u8,
    /// Day of month the season starts (1–31).
    season_start_day: u8,
    /// Optional i18n key for the competition name. When set, the frontend
    /// translates via `t(name_key, { year })` instead of displaying `name` raw.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    name_key: Option<&'a str>,
    /// Durable authoring identity and edition provenance. Absent in legacy saves.
    calendar: Option<&'a CalendarMetadata>,
    /// The competition's badge, relative to the asset root: an authored package
    /// logo, or `None` for a generated competition.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    logo: Option<&'a str>,
}

impl<'a> ReaderLeague<'a> {
    fn of(league: &'a League, view: &'a KnowledgeView) -> Self {
        // Every field by name, so one added to `League` does not compile here until it is written.
        let League {
            id,
            name,
            kind,
            scope,
            season,
            region_id,
            country_id,
            required_region_ids,
            participant_ids,
            rules,
            // `ReaderFixtures` reads them from the league.
            fixtures: _,
            standings,
            groups,
            knockout_rounds,
            transfer_log,
            transfer_rumours,
            priority,
            berths,
            season_start_month,
            season_start_day,
            name_key,
            calendar,
            logo,
        } = league;
        Self {
            id,
            name,
            kind,
            scope,
            season: *season,
            region_id: region_id.as_deref(),
            country_id: country_id.as_deref(),
            required_region_ids,
            participant_ids,
            rules,
            fixtures: ReaderFixtures {
                competition: league,
                view,
            },
            standings: standings_in_order(standings),
            groups: groups.iter().map(ReaderGroup::of).collect(),
            knockout_rounds: knockout_rounds
                .iter()
                .map(ReaderKnockoutRound::of)
                .collect(),
            transfer_log,
            transfer_rumours,
            priority: *priority,
            berths,
            season_start_month: *season_start_month,
            season_start_day: *season_start_day,
            name_key: name_key.as_deref(),
            calendar: calendar.as_ref(),
            logo: logo.as_deref(),
        }
    }
}

/// A group with its table in order.
#[derive(Serialize)]
struct ReaderGroup<'a> {
    id: &'a str,
    name: &'a str,
    team_ids: &'a [String],
    standings: Vec<&'a StandingEntry>,
}

impl<'a> ReaderGroup<'a> {
    fn of(group: &'a GroupState) -> Self {
        let GroupState {
            id,
            name,
            team_ids,
            standings,
        } = group;
        Self {
            id,
            name,
            team_ids,
            standings: standings_in_order(standings),
        }
    }
}

/// A knockout round with the stage its stored name stands for.
#[derive(Serialize, TS)]
struct ReaderKnockoutRound<'a> {
    id: &'a str,
    /// The English name the round is stored under: what a screen shows when `stage` is null.
    name: &'a str,
    /// Null for a name the game never writes, such as a world file's own.
    stage: Option<KnockoutStage>,
    fixture_ids: &'a [String],
    /// Teams that advance from this round without playing (byes), used when the
    /// entrant count is not a power of two.
    bye_team_ids: &'a [String],
    completed: bool,
}

impl<'a> ReaderKnockoutRound<'a> {
    fn of(round: &'a KnockoutRoundState) -> Self {
        let KnockoutRoundState {
            id,
            name,
            fixture_ids,
            bye_team_ids,
            completed,
        } = round;
        Self {
            id,
            name,
            stage: KnockoutStage::named(name),
            fixture_ids,
            bye_team_ids,
            completed: *completed,
        }
    }
}

/// A competition's fixtures for a reader: the report of a match his club did not play reads `null`.
struct ReaderFixtures<'a> {
    competition: &'a League,
    view: &'a KnowledgeView,
}

impl Serialize for ReaderFixtures<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let fixtures = &self.competition.fixtures;
        let mut seq = serializer.serialize_seq(Some(fixtures.len()))?;
        for fixture in fixtures {
            match &fixture.result {
                Some(result)
                    if result.report.is_some()
                        && !self.view.is_in_match(self.competition, fixture) =>
                {
                    seq.serialize_element(&without_report(fixture, result))?;
                }
                _ => seq.serialize_element(fixture)?,
            }
        }
        seq.end()
    }
}

/// `fixture`, whose result is `result`, without its report. The report is never copied.
pub(crate) fn without_report(fixture: &Fixture, result: &MatchResult) -> Fixture {
    let MatchResult {
        home_goals,
        away_goals,
        home_scorers,
        away_scorers,
        report: _,
        home_penalties,
        away_penalties,
        expected_points,
        unplayed,
    } = result;
    Fixture {
        id: fixture.id.clone(),
        competition_id: fixture.competition_id.clone(),
        matchday: fixture.matchday,
        date: fixture.date.clone(),
        home_team_id: fixture.home_team_id.clone(),
        away_team_id: fixture.away_team_id.clone(),
        competition: fixture.competition.clone(),
        status: fixture.status.clone(),
        result: Some(MatchResult {
            home_goals: *home_goals,
            away_goals: *away_goals,
            home_scorers: home_scorers.clone(),
            away_scorers: away_scorers.clone(),
            report: None,
            home_penalties: *home_penalties,
            away_penalties: *away_penalties,
            expected_points: expected_points.clone(),
            unplayed: *unplayed,
        }),
        postponement: fixture.postponement.clone(),
    }
}

#[derive(Serialize, TS)]
pub(crate) struct ReaderCompetition<'a> {
    #[serde(flatten)]
    league: ReaderLeague<'a>,
    zones: crate::promotion::TableZones,
    /// Every region that has to be followed for this competition to be: those it names, and its
    /// own when it is domestic or regional.
    needed_region_ids: Vec<String>,
    /// Whether its current edition has not started, is running or is finished.
    edition_status: crate::end_of_season::EditionStatus,
}

pub(crate) fn competitions_for_reader<S: Serializer>(
    competitions: &[League],
    serializer: S,
) -> Result<S::Ok, S::Error> {
    let Some(view) = readers_view() else {
        return competitions.serialize(serializer);
    };
    let mut seq = serializer.serialize_seq(Some(competitions.len()))?;
    for (league, zones) in competitions
        .iter()
        .zip(crate::end_of_season::table_zones(competitions))
    {
        seq.serialize_element(&ReaderCompetition {
            league: ReaderLeague::of(league, &view),
            zones,
            needed_region_ids: crate::world::competition_required_region_ids(league),
            edition_status: crate::end_of_season::edition_status(league),
        })?;
    }
    seq.end()
}

/// `Game.league`, the legacy mirror of the user's competition, for a reader: a copy of what
/// `competitions` holds, so it leaves out the same reports.
pub(crate) fn league_for_reader<S: Serializer>(
    league: &Option<League>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    let Some(view) = readers_view() else {
        return league.serialize(serializer);
    };
    league
        .as_ref()
        .map(|league| ReaderLeague::of(league, &view))
        .serialize(serializer)
}

/// A league's final table (`slices::final_table`) for a reader. Nobody's view is enough: it holds no
/// match reports to keep for a club.
pub(crate) fn final_table_for_reader<S: Serializer>(
    league: &League,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    ReaderLeague::of(league, &KnowledgeView::of_nobody()).serialize(serializer)
}

/// What a reader never receives of a player: his potential, and the Wonderkid tag the game reads off
/// it (`player_rating::qualifies_for_wonderkid`), which would tell the true potential in one bit.
/// The club's own verdict reaches the profile as `PotentialOpinion::wonderkid` instead. Nor the price
/// an author gave him, an exact figure for a player the club may know only a range for.
fn redact(player: &mut Player) {
    player.authored_value = None;
    player.potential = 0;
    player.traits.retain(|tag| *tag != PlayerTrait::Wonderkid);
    // Each season's record of it too (`CareerEntry::potential`).
    for season in &mut player.career {
        season.potential = None;
    }
}

/// `player` as a reader may receive him: everything but his potential, which reads 0, the Wonderkid
/// tag read from it and an author's price (`redact`).
pub fn without_potential(mut player: Player) -> Player {
    redact(&mut player);
    player
}

/// `Game.players` for a reader. Each player is copied one at a time, so the copy never holds more
/// than one player beside the game. In the truthful scope, the players as they are.
pub(crate) fn players_for_reader<S: Serializer>(
    players: &[Player],
    serializer: S,
) -> Result<S::Ok, S::Error> {
    let Some(view) = readers_view() else {
        return players.serialize(serializer);
    };
    let mut seq = serializer.serialize_seq(Some(players.len()))?;
    for player in players {
        seq.serialize_element(&ReaderPlayer::of(player, &view))?;
    }
    seq.end()
}

/// A staff member as a reader receives them: everything the game holds, and their age.
#[derive(Serialize, TS)]
pub(crate) struct ReaderStaff<'a> {
    #[serde(flatten)]
    staff: &'a Staff,
    /// Whole years today; none when the date of birth cannot be read.
    age: Option<i32>,
}

/// `Game.staff` for a reader. In the truthful scope, the staff as they are.
pub(crate) fn staff_for_reader<S: Serializer>(
    staff: &[Staff],
    serializer: S,
) -> Result<S::Ok, S::Error> {
    let Some(view) = readers_view() else {
        return staff.serialize(serializer);
    };
    serializer.collect_seq(staff.iter().map(|staff| ReaderStaff {
        staff,
        age: age_for_readers(view.today(), &staff.date_of_birth),
    }))
}

/// A news article as a reader receives it: everything the game holds, and the season whose awards
/// it presents.
#[derive(Serialize, TS)]
#[ts(rename = "NewsArticle")]
pub(crate) struct ReaderNewsArticle<'a> {
    #[serde(flatten)]
    article: &'a NewsArticle,
    /// The season whose awards it presents, which opens them as a ceremony; none for any other.
    awards_season: Option<u32>,
}

/// News for a reader, in the game and in the feed. In the truthful scope, the articles as they are.
pub(crate) fn news_for_reader<S: Serializer>(
    news: &[NewsArticle],
    serializer: S,
) -> Result<S::Ok, S::Error> {
    if readers_view().is_none() {
        return news.serialize(serializer);
    }
    serializer.collect_seq(news.iter().map(|article| ReaderNewsArticle {
        article,
        awards_season: crate::news::awards_season(article),
    }))
}

/// Someone's age as a reader receives it: whole years on `today`, or none when the date of birth
/// cannot be read. A copy written for nobody has no day (`KnowledgeView::today`), so no ages.
pub(crate) fn age_for_readers(today: Day, date_of_birth: &str) -> Option<i32> {
    if today == Day::MIN {
        return None;
    }
    age_on(today, date_of_birth)
}

/// A career as the club may see it: each season's rating (`CareerEntry::ovr`) only when the club
/// knows the player's rating now (`player_knowledge::knows_rating`). A stranger's old ratings
/// would otherwise give his rating away.
fn career_as_the_club_may_see_it(mut career: Vec<CareerEntry>, knows: bool) -> Vec<CareerEntry> {
    if !knows {
        for season in &mut career {
            season.ovr = None;
        }
    }
    career
}

// The save requires every contract's wage. A reader still gets the agreement when its pay
// is private, so the optional field belongs to the reader alone.
#[derive(Debug, Clone, Serialize, TS)]
pub struct ReaderContract {
    pub start: Option<String>,
    pub end: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub weekly_wage: Option<u32>,
    pub source: ContractSource,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ReaderMovement {
    pub date: String,
    pub kind: PlayerMovementKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub from_team_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub from_team_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub to_team_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub to_team_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub fee: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub loan_end_date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub contract: Option<ReaderContract>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub release_reason: Option<ReleaseReason>,
}

impl ReaderMovement {
    fn of(entry: PlayerMovementEntry, shows_wages: bool) -> Self {
        let PlayerMovementEntry {
            date,
            kind,
            from_team_id,
            from_team_name,
            to_team_id,
            to_team_name,
            fee,
            loan_end_date,
            contract,
            release_reason,
        } = entry;
        Self {
            date,
            kind,
            from_team_id,
            from_team_name,
            to_team_id,
            to_team_name,
            fee,
            loan_end_date,
            release_reason,
            contract: contract.map(|terms| ReaderContract {
                start: terms.start,
                end: terms.end,
                weekly_wage: shows_wages.then_some(terms.weekly_wage),
                source: terms.source,
            }),
        }
    }
}

/// A player as a reader receives him in the game's JSON: every field of [`Player`], his rating and
/// attributes only when the club knows them (`player_knowledge::knows_rating`: its own player, or
/// one in its division), his value as a range when it does not know him (`VisibleValue`), his wages
/// only when it knows them exactly (`VisibleWage`), and his potential as 0 ([`without_potential`]).
#[derive(Debug, Clone, Serialize, TS)]
pub struct ReaderPlayer {
    pub id: String,
    pub match_name: String,
    pub full_name: String,
    pub date_of_birth: String,
    /// Whole years today; none when his date of birth cannot be read.
    pub age: Option<i32>,
    pub nationality: String,
    pub football_nation: String,
    pub birth_country: Option<String>,
    pub media: PlayerMedia,
    pub position: Position,
    pub natural_position: Position,
    pub alternate_positions: Vec<Position>,
    pub footedness: Footedness,
    pub weak_foot: u8,
    /// None when the club does not know him.
    pub attributes: Option<PlayerAttributes>,
    pub condition: u8,
    pub morale: u8,
    pub fitness: u8,
    pub injury: Option<Injury>,
    pub team_id: Option<String>,
    pub retired: bool,
    pub squad_role: SquadRole,
    pub traits: Vec<PlayerTrait>,
    /// None when the club does not know him.
    pub ovr: Option<u8>,
    pub potential: u8,
    pub market_value: u64,
    /// The top of the range when the club does not know him; none when `market_value` is exact.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub market_value_to: Option<u64>,
    pub stats: PlayerSeasonStats,
    /// This season's league matches, keyed by the competition where they were played.
    /// Transfers preserve the entries; each division ranks only its own matches.
    pub league_stats_by_competition: BTreeMap<String, PlayerSeasonStats>,
    pub career: Vec<CareerEntry>,
    pub training_focus: Option<TrainingFocus>,
    pub transfer_listed: bool,
    pub loan_listed: bool,
    pub transfer_offers: Vec<TransferOffer>,
    pub loan_offers: Vec<LoanOffer>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_loan: Option<ActiveLoan>,
    pub morale_core: PlayerMoraleCore,
    /// Whether he refuses to talk about a new contract with the manager today.
    pub renewal_talks_blocked: bool,
    pub jersey_number: Option<u8>,
    pub movement_history: Vec<ReaderMovement>,
    pub wage: Option<u32>,
    pub contract_start: Option<String>,
    pub contract_end: Option<String>,
    /// The last day a loan of him may end; none when no contract sets one.
    pub latest_loan_end: Option<String>,
}

impl ReaderPlayer {
    fn of(player: &Player, view: &KnowledgeView) -> Self {
        let seen = view.of_player(player);
        Self::project(
            player.clone(),
            view.today(),
            knows_rating(&seen.knowledge),
            seen.value,
            seen.wage,
        )
    }

    /// Retirement makes his final ability public. No club holds his contract any more.
    pub fn archived(player: Player, today: Day) -> Self {
        let value = VisibleValue::exact(player.market_value);
        Self::project(player, today, true, value, VisibleWage::Hidden)
    }

    fn project(
        player: Player,
        today: Day,
        knows: bool,
        value: VisibleValue,
        visible_wage: VisibleWage,
    ) -> Self {
        // A scout's estimate comes only from the wage request, never the movement ledger.
        let wage = match visible_wage {
            VisibleWage::Exact { weekly } => Some(weekly),
            VisibleWage::Approximate { .. } | VisibleWage::Hidden => None,
        };
        let contract_start = player.contract_start().map(str::to_owned);
        let contract_end = player.contract_end().map(str::to_owned);
        let latest_loan_end = crate::transfers::latest_loan_end(&player)
            .ok()
            .flatten()
            .map(Day::to_iso);
        let renewal_talks_blocked = crate::contracts::has_active_manager_block(&player, today);
        // Every field by name, so a field added to `Player` does not compile here until the wire
        // decides what a reader receives of it.
        let Player {
            id,
            match_name,
            full_name,
            date_of_birth,
            nationality,
            football_nation,
            birth_country,
            media,
            position,
            natural_position,
            alternate_positions,
            footedness,
            weak_foot,
            attributes,
            condition,
            morale,
            fitness,
            injury,
            team_id,
            retired,
            squad_role,
            traits,
            ovr,
            potential,
            market_value: _,
            // None by now (`redact`), as the JSON of a player without one leaves it out.
            authored_value: _,
            stats,
            league_stats_by_competition,
            career,
            // Saved in its own column and never serialized (`#[serde(skip)]`): the wire carries none.
            season_stints: _,
            // The same: who is protected, and since when he has waited, are the game's own business.
            protected_from_leaving: _,
            free_since: _,
            movement_history,
            training_focus,
            transfer_listed,
            loan_listed,
            transfer_offers,
            loan_offers,
            active_loan,
            morale_core,
            jersey_number,
        } = without_potential(player);
        Self {
            id,
            match_name,
            full_name,
            age: age_for_readers(today, &date_of_birth),
            date_of_birth,
            nationality,
            football_nation,
            birth_country,
            media,
            position,
            natural_position,
            alternate_positions,
            footedness,
            weak_foot,
            attributes: knows.then_some(attributes),
            condition,
            morale,
            fitness,
            injury,
            team_id,
            retired,
            squad_role,
            traits,
            ovr: knows.then_some(ovr),
            potential,
            market_value: value.from,
            market_value_to: value.to,
            stats,
            league_stats_by_competition,
            career: career_as_the_club_may_see_it(career, knows),
            movement_history: movement_history
                .into_entries()
                .into_iter()
                .map(|entry| ReaderMovement::of(entry, wage.is_some()))
                .collect(),
            wage,
            contract_start,
            contract_end,
            latest_loan_end,
            training_focus,
            transfer_listed,
            loan_listed,
            transfer_offers,
            loan_offers,
            active_loan,
            morale_core,
            renewal_talks_blocked,
            jersey_number,
        }
    }
}

// A report still carries Player, whose numbers cannot be null. Zero means undisclosed,
// as for potential. The card gets its ranges from player_knowledge, even for old reports.
fn redact_prospect(prospect: &mut Player) {
    redact(prospect);
    prospect.ovr = 0;
    prospect.career = career_as_the_club_may_see_it(std::mem::take(&mut prospect.career), false);
    prospect.market_value = 0;
    prospect.weak_foot = 0;
    prospect.condition = 0;
    prospect.fitness = 0;
    prospect.morale = 0;
    prospect.attributes = PlayerAttributes {
        pace: 0,
        stamina: 0,
        strength: 0,
        agility: 0,
        passing: 0,
        shooting: 0,
        tackling: 0,
        dribbling: 0,
        defending: 0,
        positioning: 0,
        vision: 0,
        decisions: 0,
        composure: 0,
        aggression: 0,
        teamwork: 0,
        leadership: 0,
        handling: 0,
        reflexes: 0,
        aerial: 0,
    };
}

/// The card needs the proposed terms. Signing uses the original player in the stored report
/// (`apply_youth_recruitment_response`), so only the reader's copy may hide the exact figures.
pub fn message_for_readers(message: &InboxMessage, today: Day) -> InboxMessage {
    let mut wire = message.clone();
    let context = &mut wire.context;
    if let Some(prospects) = context.youth_prospects.as_mut() {
        context.youth_prospect_ages = Some(
            prospects
                .iter()
                .filter_map(|prospect| {
                    let age = age_for_readers(today, &prospect.date_of_birth)?;
                    Some((prospect.id.clone(), age))
                })
                .collect(),
        );
        for prospect in prospects {
            redact_prospect(prospect);
        }
    }
    wire
}

/// The inbox as a reader may receive it (`message_for_readers`): what every command that answers
/// with the messages themselves returns, rather than the game.
pub fn messages_for_readers(messages: &[InboxMessage], today: Day) -> Vec<InboxMessage> {
    messages
        .iter()
        .map(|message| message_for_readers(message, today))
        .collect()
}

/// Only youth reports need a copy for the reader. The save comparison needs every message intact.
pub(crate) fn messages_for_reader<S: Serializer>(
    messages: &[InboxMessage],
    serializer: S,
) -> Result<S::Ok, S::Error> {
    let Some(view) = readers_view() else {
        return messages.serialize(serializer);
    };
    let mut seq = serializer.serialize_seq(Some(messages.len()))?;
    for message in messages {
        if message.context.youth_prospects.is_some() {
            seq.serialize_element(&message_for_readers(message, view.today()))?;
        } else {
            seq.serialize_element(message)?;
        }
    }
    seq.end()
}

/// The whole game as JSON, potentials and Wonderkid tags included: what the save holds, for the developers' MCP dump
/// (`dev_full_game_state`, refused on a competition server) and the harness that compares a save
/// with the live game through it. Nothing a player reads. It reads back as the game
/// (`serde_json::from_value`), but for the fields `Game` never serializes (`#[serde(skip)]`, such
/// as the archives and the cash journal); a reader's copy does not read back at all.
pub fn truthful_value(game: &Game) -> serde_json::Result<serde_json::Value> {
    let _scope = ReaderScope::enter(Reader::Truthful);
    serde_json::to_value(game)
}

/// Every number a JSON value holds under a key named `potential`, with where it sits; a scout's
/// range (an object) is not one. The guard tests read a reader's copy through it.
#[cfg(test)]
pub(crate) fn potentials_in(value: &serde_json::Value) -> Vec<(String, u64)> {
    fn walk(value: &serde_json::Value, path: &str, found: &mut Vec<(String, u64)>) {
        match value {
            serde_json::Value::Object(map) => {
                for (key, child) in map {
                    let at = format!("{path}.{key}");
                    if key == "potential"
                        && let Some(number) = child.as_u64()
                    {
                        found.push((at.clone(), number));
                    }
                    walk(child, &at, found);
                }
            }
            serde_json::Value::Array(items) => {
                for (index, child) in items.iter().enumerate() {
                    walk(child, &format!("{path}[{index}]"), found);
                }
            }
            _ => {}
        }
    }
    let mut found = Vec::new();
    walk(value, "", &mut found);
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::GameClock;
    use crate::game::{PotentialRange, ScoutedPlayer};
    use crate::test_support::uniform_attributes;
    use domain::contract_ledger::ContractRecord;
    use domain::league::FixtureCompetition;
    use domain::manager::Manager;
    use domain::message::MessageContext;
    use domain::player::{ContractRenewalState, Position, RenewalSessionStatus};
    use domain::staff::{StaffAttributes, StaffRole};

    fn player(id: &str, team_id: Option<&str>, potential: u8) -> Player {
        let mut player = Player::new(
            id.to_string(),
            id.to_string(),
            id.to_string(),
            "2008-01-01".to_string(),
            "GB".to_string(),
            Position::Midfielder,
            uniform_attributes(60),
        );
        player.team_id = team_id.map(str::to_string);
        player.potential = potential;
        // A rating of his own, nonzero and different for each player here, so a rating written as 0
        // or as another player's is not mistaken for the right one.
        player.ovr = potential - 20;
        // The game's own tag, read from his true potential: no reader may receive it either.
        player.traits = vec![PlayerTrait::Wonderkid];
        // A recorded season, its potential the game's record: no reader receives that either.
        player.career = vec![domain::player::CareerEntry {
            season: 2025,
            // A rating of his own, as the rows beside his are: nonzero and different for each.
            ovr: Some(potential - 30),
            potential: Some(potential),
            ..Default::default()
        }];
        player
    }

    /// A world holding the manager's own youngster (potential 88), a rival (82), a scouted player
    /// with a report (79, the report's range 75-83), and a youth report naming a prospect (91).
    fn world() -> Game {
        let mut manager = Manager::new(
            "m1".to_string(),
            "A".to_string(),
            "B".to_string(),
            "1980-01-01".to_string(),
            "GB".to_string(),
        );
        manager.team_id = Some("mine".to_string());
        let clock = GameClock::new(Day::from_ymd(2026, 9, 15).unwrap().noon());
        let players = vec![
            player("own", Some("mine"), 88),
            player("rival", Some("rival"), 82),
            player("far", Some("faraway"), 79),
        ];
        let mut game = Game::new(clock, manager, vec![], players, vec![], vec![]);
        game.scouted_players.push(ScoutedPlayer {
            player_id: "far".to_string(),
            scouted_on: "2026-09-01".to_string(),
            attributes: uniform_attributes(game.players[2].ovr),
            potential: Some(PotentialRange { low: 75, high: 83 }),
            scout_name: Some("Ann Scout".to_string()),
        });
        game.messages.push(
            InboxMessage::new(
                "youth-scout-1".to_string(),
                String::new(),
                String::new(),
                "Ann Scout".to_string(),
                "2026-09-01".to_string(),
            )
            .with_context(MessageContext {
                youth_prospects: Some(vec![player("prospect", None, 91)]),
                ..MessageContext::default()
            }),
        );
        game
    }

    /// Given a domestic league, a regional cup, a continental cup that names a region other than its
    ///       own, and a domestic league that names its own region and another
    /// When the game is written for the screens
    /// Then each says every region it needs followed, sorted and once: its own only when it is
    ///      domestic or regional
    #[test]
    fn a_competition_tells_a_screen_every_region_it_needs() {
        let competition = |id: &str, scope, region: &str, named: &[&str]| League {
            id: id.into(),
            scope,
            region_id: Some(region.into()),
            required_region_ids: named.iter().map(|id| id.to_string()).collect(),
            ..Default::default()
        };
        let mut game = world();
        game.competitions = vec![
            competition("league", CompetitionScope::Domestic, "europe", &[]),
            competition("regional", CompetitionScope::Regional, "asia", &[]),
            competition(
                "continental",
                CompetitionScope::Continental,
                "europe",
                &["africa"],
            ),
            competition(
                "two-regions",
                CompetitionScope::Domestic,
                "europe",
                &["south-america", "europe"],
            ),
        ];

        let sent = serde_json::to_value(&game).unwrap();

        let needed: Vec<_> = sent["competitions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|competition| competition["needed_region_ids"].clone())
            .collect();
        assert_eq!(
            needed,
            [
                serde_json::json!(["europe"]),
                serde_json::json!(["asia"]),
                serde_json::json!(["africa"]),
                serde_json::json!(["europe", "south-america"]),
            ]
        );
    }

    /// Given a friendly cup whose one tie has been played, and a league with a match to come
    /// When the game is written for the screens
    /// Then each says where its edition stands: the cup is finished, the league has not started
    #[test]
    fn a_competition_tells_a_screen_where_its_edition_stands() {
        let competition = |id: &str, format, status| League {
            id: id.into(),
            rules: domain::league::CompetitionRules {
                format,
                ..Default::default()
            },
            fixtures: vec![Fixture {
                status,
                ..Default::default()
            }],
            ..Default::default()
        };
        let mut game = world();
        game.competitions = vec![
            competition(
                "friendly-cup",
                domain::league::CompetitionFormat::Knockout,
                domain::league::FixtureStatus::Completed,
            ),
            competition(
                "league",
                domain::league::CompetitionFormat::LeagueTable,
                domain::league::FixtureStatus::Scheduled,
            ),
        ];
        game.competitions[0].fixtures[0].competition =
            domain::league::FixtureCompetition::FriendlyCup;

        let sent = serde_json::to_value(&game).unwrap();

        assert_eq!(sent["competitions"][0]["edition_status"], "finished");
        assert_eq!(sent["competitions"][1]["edition_status"], "not_started");
    }

    fn record_contracts(player: &mut Player) {
        let club = player.contract_club_id().map(str::to_owned);
        player
            .record_movement(PlayerMovementEntry {
                from_team_id: Some("former".into()),
                to_team_id: club.clone(),
                fee: Some(700_000),
                contract: Some(ContractRecord {
                    start: Some("2024-07-01".into()),
                    end: Some("2026-06-30".into()),
                    weekly_wage: 9_731,
                    source: ContractSource::Transfer,
                }),
                ..PlayerMovementEntry::new("2024-07-01", PlayerMovementKind::PermanentTransfer)
            })
            .unwrap();
        player
            .record_movement(PlayerMovementEntry {
                to_team_id: club,
                contract: Some(ContractRecord {
                    start: Some("2026-07-01".into()),
                    end: Some("2029-06-30".into()),
                    weekly_wage: 15_843,
                    source: ContractSource::Renewal,
                }),
                ..PlayerMovementEntry::new("2026-07-01", PlayerMovementKind::Renewal)
            })
            .unwrap();
    }

    fn assert_private_wages(row: &serde_json::Value) {
        assert_eq!(row.get("wage"), Some(&serde_json::Value::Null));
        let history = row["movement_history"].as_array().unwrap();
        assert_eq!(history[0]["from_team_id"], "former");
        assert_eq!(history[0]["fee"], 700_000);
        assert_eq!(history[0]["contract"]["source"], "transfer");
        assert_eq!(history[1]["contract"]["end"], "2029-06-30");
        for entry in &history[..2] {
            assert!(entry["contract"].get("weekly_wage").is_none());
        }
    }

    /// Given a division rival with two contracts, when the game is sent,
    /// then his rating, clubs, dates and fee are public but neither wage is.
    #[test]
    fn a_known_rivals_contracts_keep_everything_but_pay() {
        let mut game = world();
        game.competitions.push(League::new(
            "league".into(),
            "league".into(),
            2026,
            &["mine".into(), "rival".into()],
        ));
        record_contracts(&mut game.players[1]);

        let value = serde_json::to_value(&game).unwrap();

        let rival = &value["players"][1];
        assert_eq!(rival["ovr"], 62);
        assert_eq!(rival["contract_start"], "2026-07-01");
        assert_eq!(rival["contract_end"], "2029-06-30");
        assert_eq!(rival["movement_history"][0]["to_team_id"], "rival");
        assert_private_wages(rival);
        for wage in ["9731", "15843"] {
            assert!(!value.to_string().contains(wage));
        }
    }

    /// Given a scouted player, when the game and the wage request are read,
    /// then only the request gives a figure and it is rounded.
    #[test]
    fn a_scouted_wage_only_comes_from_the_wage_request() {
        let mut game = world();
        record_contracts(&mut game.players[2]);

        let value = serde_json::to_value(&game).unwrap();

        assert_private_wages(&value["players"][2]);
        assert_eq!(
            crate::player_knowledge::visible_wage(&game, &game.players[2]),
            crate::player_knowledge::VisibleWage::Approximate { weekly: 16_000 }
        );
    }

    /// Given a stranger with staged terms and a released player, when the game is sent,
    /// then the staged end and release survive without current or past wages.
    #[test]
    fn strangers_and_free_agents_have_no_wage_on_the_wire() {
        let mut game = world();
        game.players[1].stage_contract(None, Some("2028-06-30".into()), 12_345);
        let mut released = player("released", Some("other"), 77);
        record_contracts(&mut released);
        released
            .record_movement(PlayerMovementEntry::new(
                "2026-09-01",
                PlayerMovementKind::Released,
            ))
            .unwrap();
        released.team_id = None;
        game.players.push(released);

        let value = serde_json::to_value(game).unwrap();

        assert_eq!(value["players"][1]["contract_end"], "2028-06-30");
        assert_eq!(
            value["players"][1].get("wage"),
            Some(&serde_json::Value::Null)
        );
        let free = &value["players"][3];
        assert_private_wages(free);
        assert_eq!(free["movement_history"][2]["kind"], "released");
    }

    /// Given a senior, an academy player and loans in both directions, when the club reads
    /// the game, then VisibleWage is exact for all four and their full contracts stay.
    #[test]
    fn the_club_keeps_senior_youth_and_both_loanees_wages() {
        let mut game = world();
        game.players.truncate(1);
        let mut youth = player("academy", Some("mine"), 86);
        youth.squad_role = SquadRole::Youth;
        game.players.push(youth);
        for (id, parent, borrower) in [("out", "mine", "other"), ("in", "other", "mine")] {
            let mut loanee = player(id, Some(borrower), 80);
            loanee.active_loan = Some(
                serde_json::from_value(serde_json::json!({
                    "parent_team_id": parent, "loan_team_id": borrower, "wage_contribution_pct": 60,
                    "start_date": "2026-08-01", "end_date": "2027-06-30"
                }))
                .unwrap(),
            );
            game.players.push(loanee);
        }
        for player in &mut game.players {
            record_contracts(player);
        }

        let value = serde_json::to_value(&game).unwrap();

        for (index, player) in game.players.iter().enumerate() {
            assert_eq!(
                crate::player_knowledge::visible_wage(&game, player),
                crate::player_knowledge::VisibleWage::Exact { weekly: 15_843 },
                "{}",
                player.id
            );
            let mut expected = serde_json::to_value(without_potential(player.clone())).unwrap();
            expected["age"] = 18.into();
            expected["renewal_talks_blocked"] = false.into();
            expected["latest_loan_end"] = "2029-06-30".into();
            assert_eq!(value["players"][index], expected, "{}", player.id);
        }
    }

    /// Given an unemployed manager with a report, when the game is sent,
    /// then neither his former club nor scouting grants exact wages.
    #[test]
    fn an_unemployed_manager_receives_no_contract_wages() {
        let mut game = world();
        game.manager.team_id = None;
        for player in &mut game.players {
            record_contracts(player);
        }

        let value = serde_json::to_value(game).unwrap();

        let rows = value["players"].as_array().unwrap();
        assert_eq!(rows.len(), 3);
        for row in rows {
            assert_private_wages(row);
        }
    }

    /// Given another club's two contracts, when a reader copy precedes a truthful round trip,
    /// then the live ledger and both saved wages remain intact.
    #[test]
    fn the_truthful_form_keeps_every_contract_wage() {
        let mut game = world();
        record_contracts(&mut game.players[1]);
        let original = game.players[1].movement_history.clone();

        serde_json::to_value(&game).unwrap();
        let saved = truthful_value(&game).unwrap();
        assert_eq!(saved["players"][1]["wage"], 15_843);
        let loaded: Game = serde_json::from_value(saved).unwrap();

        assert_eq!(game.players[1].movement_history, original);
        assert_eq!(loaded.players[1].movement_history, original);
    }

    /// What a reader receives of the value of `id`, and the top of its range, in a world where every
    /// player is worth 2,380,517.
    fn value_read_of(id: &str) -> (serde_json::Value, serde_json::Value) {
        let mut game = world();
        for player in &mut game.players {
            player.market_value = 2_380_517;
        }
        let read = serde_json::to_value(&game).unwrap();
        let player = read["players"]
            .as_array()
            .unwrap()
            .iter()
            .find(|player| player["id"] == id)
            .expect("the player is in the world");
        (
            player["market_value"].clone(),
            player["market_value_to"].clone(),
        )
    }

    /// Given the club's own player, worth 2,380,517
    /// When the game is serialized for a reader
    /// Then he keeps the figure, with no top
    #[test]
    fn a_reader_receives_his_own_players_exact_value() {
        assert_eq!(
            value_read_of("own"),
            (2_380_517.into(), serde_json::Value::Null)
        );
    }

    /// Given a player the club's scout just reported on, worth 2,380,517
    /// When the game is serialized for a reader
    /// Then he keeps the figure, with no top
    #[test]
    fn a_reader_receives_a_scouted_players_exact_value() {
        assert_eq!(
            value_read_of("far"),
            (2_380_517.into(), serde_json::Value::Null)
        );
    }

    /// Given a report of 74 and a player now rated 76, when January prices reach the bid form,
    /// then the opening value is the single figure for 74 and the game keeps the price for 76.
    #[test]
    fn the_bid_form_receives_the_reported_value_after_the_january_update() {
        let mut game = world();
        game.clock = GameClock::new(Day::from_ymd(2027, 1, 1).unwrap().noon());
        game.scouted_players[0].attributes = uniform_attributes(74);
        game.players[2].attributes = uniform_attributes(76);
        game.players[2].ovr = 76;
        crate::contracts::refresh_market_values_on_update_day(&mut game);

        let read = serde_json::to_value(&game).unwrap();

        assert_eq!(read["players"][2]["market_value"], 4_107_000);
        assert!(read["players"][2]["market_value_to"].is_null());
        assert_eq!(game.players[2].market_value, 4_332_000);
    }

    /// Given a stranger worth 2,380,517
    /// When the game is serialized for a reader
    /// Then his value is a range: it is computed from the rating, so the figure would tell it
    #[test]
    fn a_reader_never_receives_a_strangers_exact_value() {
        assert_eq!(value_read_of("rival"), (2_000_000.into(), 3_000_000.into()));
    }

    /// Given a report written before the last season rollover
    /// When the game is serialized for a reader
    /// Then the player's value is a range again
    #[test]
    fn an_out_of_date_report_gives_the_reader_a_range() {
        let mut game = world();
        game.players[2].market_value = 2_380_517;
        game.last_season_rollover_on = Some("2026-09-10".to_string());

        let value = serde_json::to_value(&game).unwrap();

        assert_eq!(value["players"][2]["market_value"], 2_000_000);
        assert_eq!(value["players"][2]["market_value_to"], 3_000_000);
    }

    /// Given a retired player of another club
    /// When his archived profile is read
    /// Then his last value is exact, like the rating shown beside it
    #[test]
    fn a_retirees_last_value_is_exact() {
        let mut retiree = player("retiree", None, 82);
        retiree.market_value = 2_380_517;

        let archived = ReaderPlayer::archived(retiree, Day::from_ymd(2026, 9, 15).unwrap());

        assert_eq!(archived.market_value, 2_380_517);
        assert_eq!(archived.market_value_to, None);
    }

    /// Given a world whose players, scouted player and youth prospect all have a true potential
    /// When the game is serialized for a reader
    /// Then no potential in it is a number but 0: not the club's own player's, a rival's, a
    ///      scouted player's or a prospect's (the scout's range is an object and stays)
    #[test]
    fn a_reader_never_receives_a_players_potential() {
        let value = serde_json::to_value(world()).unwrap();

        let leaked: Vec<_> = potentials_in(&value)
            .into_iter()
            .filter(|(_, potential)| *potential != 0)
            .collect();
        assert_eq!(leaked, vec![]);
        assert_eq!(potentials_in(&value).len(), 4, "every player was looked at");
        assert!(
            !value.to_string().contains("\"Wonderkid\""),
            "a reader's copy carries no Wonderkid tag"
        );
        let seasons: Vec<&serde_json::Value> = value["players"]
            .as_array()
            .unwrap()
            .iter()
            .map(|player| &player["career"][0])
            .collect();
        assert!(
            seasons
                .iter()
                .all(|season| season.get("potential").is_none()),
            "no season's record carries his potential: {seasons:?}"
        );
        assert_eq!(seasons[0]["ovr"], 58, "his season's rating does");
        assert_eq!(value["scouted_players"][0]["potential"]["low"], 75);
    }

    /// Given the same world
    /// When it is serialized for a reader
    /// Then the live game still holds every true potential: only the copy is redacted
    #[test]
    fn redacting_the_copy_leaves_the_game_its_truth() {
        let game = world();

        serde_json::to_value(&game).unwrap();

        let potentials: Vec<u8> = game.players.iter().map(|player| player.potential).collect();
        assert_eq!(potentials, vec![88, 82, 79]);
        let prospect = &game.messages[0].context.youth_prospects.as_ref().unwrap()[0];
        assert_eq!(prospect.potential, 91);
    }

    /// Given the world's youth report, its prospect's true potential 91, in the inbox and in the
    ///       archive
    /// When the inbox and a page of the archive are read
    /// Then each gives the prospect with potential 0, and the game still holds 91
    #[test]
    fn the_inbox_and_its_archive_never_send_a_prospects_potential() {
        let mut game = world();
        game.archived_messages = game.messages.clone();
        let prospect_of =
            |message: &InboxMessage| message.context.youth_prospects.as_ref().unwrap()[0].potential;

        let inbox =
            crate::slices::inbox::query_messages(&game, &crate::slices::inbox::MessagesQuery {});
        let archive = crate::inbox_archive::page(&game, None, 10);

        assert_eq!(prospect_of(&inbox[0]), 0);
        assert_eq!(prospect_of(&archive.items[0]), 0);
        assert_eq!(prospect_of(&game.messages[0]), 91);
        assert_eq!(prospect_of(&game.archived_messages[0]), 91);
    }

    fn world_with_unsigned_prospects() -> Game {
        use crate::game::{YouthScoutingObjective, YouthScoutingRegion};
        let mut game = world();
        game.messages.clear();
        game.teams.push(crate::test_support::club_in_442("mine"));
        let mut scout = scout("scout", "1980-05-01");
        scout.team_id = game.manager.team_id.clone();
        game.staff.push(scout);
        crate::scouting::start_youth_scouting(
            &mut game,
            "scout",
            YouthScoutingRegion::Domestic,
            YouthScoutingObjective::Balanced,
            None,
        )
        .unwrap();
        game.youth_scouting_assignments[0].days_remaining = 1;
        crate::scouting::process_scouting(&mut game);
        let prospects = game.messages[0].context.youth_prospects.as_mut().unwrap();
        let recruit = &mut prospects[1];
        recruit.market_value = 2_380_517;
        recruit.attributes.pace = 87;
        recruit.weak_foot = 4;
        recruit.condition = 82;
        recruit.fitness = 76;
        recruit.morale = 61;
        recruit.career.push(CareerEntry {
            season: 2025,
            ovr: Some(53),
            ..Default::default()
        });
        recruit.stage_contract(None, Some("2029-06-30".into()), 345);
        game.archived_messages = game.messages.clone();
        game
    }

    /// Given a youth report with unsigned prospects,
    /// when the inbox, archive and game dump are read and one prospect signs,
    /// then each copy hides their ratings, attributes and values and the original player joins.
    #[test]
    fn youth_reports_hide_exact_figures_and_sign_the_stored_player() {
        use crate::player_knowledge::{youth_prospect_opinions, youth_prospect_values};
        use crate::slices::inbox::{MessagesQuery, query_messages};

        let mut game = world_with_unsigned_prospects();
        let report = &game.messages[0];
        let prospects = report.context.youth_prospects.as_ref().unwrap();
        let recruit = prospects[1].clone();
        assert!(recruit.ovr > 0 && recruit.potential > 0);
        assert!(prospects.iter().all(|player| player.team_id.is_none()));

        let inbox = query_messages(&game, &MessagesQuery {});
        let archive = crate::inbox_archive::page(&game, None, 10);
        let dump = serde_json::to_value(&game).unwrap();
        let sent = serde_json::to_value(&inbox[0]).unwrap();
        assert_eq!(
            truthful_value(&game).unwrap()["messages"][0],
            serde_json::to_value(report).unwrap()
        );
        assert_eq!(sent, dump["messages"][0]);
        assert_eq!(sent, serde_json::to_value(&archive.items[0]).unwrap());
        let rows = sent["context"]["youth_prospects"].as_array().unwrap();
        assert_eq!(rows.len(), prospects.len());
        for (row, original) in rows.iter().zip(prospects) {
            assert_eq!(row["id"], original.id);
            assert_eq!(row["full_name"], original.full_name);
            assert_eq!(row["ovr"], 0);
            assert_eq!(row["weak_foot"], 0);
            assert_eq!(row["condition"], 0);
            assert_eq!(row["fitness"], 0);
            assert_eq!(row["morale"], 0);
            assert_eq!(
                row["attributes"],
                serde_json::to_value(uniform_attributes(0)).unwrap()
            );
            assert_eq!(row["market_value"], 0);
            assert_eq!(row["potential"], 0);
        }
        assert!(rows[1]["career"][0].get("ovr").is_none());
        assert_eq!(rows[1]["wage"], 345);
        assert_eq!(rows[1]["contract_end"], "2029-06-30");
        let value = youth_prospect_values(&game, &report.id)[&recruit.id];
        assert_eq!((value.from, value.to), (2_000_000, Some(3_000_000)));
        let opinions = youth_prospect_opinions(&game, &report.id);
        let opinion = &opinions[&recruit.id];
        assert!(opinion.low < opinion.high);

        let action = &inbox[0].actions[1];
        crate::scouting::apply_youth_recruitment_response(
            &mut game,
            &inbox[0].id,
            &action.id,
            "sign",
        )
        .expect("the second prospect signs");
        let signed = game
            .players
            .iter()
            .find(|player| player.id == recruit.id)
            .unwrap();
        assert_eq!(signed.team_id.as_deref(), Some("mine"));
        assert_eq!(signed.ovr, recruit.ovr);
        assert_eq!(signed.weak_foot, recruit.weak_foot);
        assert_eq!(signed.condition, recruit.condition);
        assert_eq!(signed.fitness, recruit.fitness);
        assert_eq!(signed.morale, recruit.morale);
        assert_eq!(signed.attributes, recruit.attributes);
        assert_eq!(signed.market_value, recruit.market_value);
        assert_eq!(signed.wage(), 345);
        assert_eq!(signed.potential, recruit.potential);
        assert_eq!(signed.career, recruit.career);
        assert_eq!(
            youth_prospect_values(&game, &inbox[0].id)[&recruit.id],
            VisibleValue::exact(2_380_517)
        );
    }

    /// Given the same world
    /// When it is written as the truthful form and read back
    /// Then it is the game again, every true potential included: the form the save harness and the
    ///      developers' dump rely on
    #[test]
    fn the_truthful_form_reads_back_as_the_game() {
        let game = world();

        let back: Game = serde_json::from_value(truthful_value(&game).unwrap()).unwrap();

        let potentials: Vec<u8> = back.players.iter().map(|player| player.potential).collect();
        assert_eq!(potentials, vec![88, 82, 79]);
        let prospect = &back.messages[0].context.youth_prospects.as_ref().unwrap()[0];
        assert_eq!(prospect.potential, 91);
    }

    /// Given Game's players written through their field serializer with no reader set
    /// When they are serialized
    /// Then they are written as for the club, never as the truth
    #[test]
    fn game_players_written_with_no_reader_are_never_the_truth() {
        #[derive(Serialize)]
        struct Loose {
            #[serde(serialize_with = "players_for_reader")]
            players: Vec<Player>,
        }

        let value = serde_json::to_value(Loose {
            players: world().players,
        })
        .unwrap();

        let potentials: Vec<u64> = potentials_in(&value).into_iter().map(|(_, p)| p).collect();
        assert_eq!(potentials, vec![0, 0, 0]);
        let ratings: Vec<&serde_json::Value> = value["players"]
            .as_array()
            .unwrap()
            .iter()
            .map(|player| &player["ovr"])
            .collect();
        assert!(ratings.iter().all(|ovr| ovr.is_null()), "{ratings:?}");
    }

    /// Given the game, and the derived serializer called directly (the inherent function
    ///       `remote = "Self"` makes public), with no reader set
    /// When the game is serialized that way
    /// Then it is a reader's copy, not the truth: going round `serialize_game` gains nothing
    #[test]
    fn the_derived_serializer_called_directly_is_never_the_truth() {
        let game = world();

        let value = Game::serialize(&game, serde_json::value::Serializer).unwrap();

        assert_eq!(value["players"][0]["potential"], 0);
        assert_eq!(
            value["players"][0]["ovr"],
            serde_json::Value::Null,
            "written for no club: even the manager's own player's rating is hidden, never a rival's shown"
        );
    }

    /// Given the manager's own player, a rival outside his division, and a player his scout
    ///       reported on
    /// When the game is serialized for the club
    /// Then the own player's rating and attributes are there, and the other two's are not: the
    ///      scouted player's are in the scout's report, the rival's nowhere
    #[test]
    fn the_club_sees_the_ratings_of_the_players_it_knows() {
        let value = serde_json::to_value(world()).unwrap();
        let player = |id: &str| {
            value["players"]
                .as_array()
                .unwrap()
                .iter()
                .find(|player| player["id"] == id)
                .unwrap()
                .clone()
        };

        assert_eq!(
            player("own")["ovr"],
            68,
            "the own player's rating, as he holds it"
        );
        assert!(player("own")["attributes"].is_object());
        for hidden in ["rival", "far"] {
            assert!(player(hidden)["ovr"].is_null(), "{hidden}");
            assert!(player(hidden)["attributes"].is_null(), "{hidden}");
        }
        assert_eq!(value["scouted_players"][0]["player_id"], "far");
    }

    /// Given a rival in the manager's own division, one in another, and the manager's own player,
    ///       each with a rating of his own
    /// When the game is serialized for the club
    /// Then the own player's and the division rival's ratings are written exactly (68 and 62), the
    ///      other division's player's not at all
    #[test]
    fn the_ratings_of_own_and_division_players_are_written_exactly() {
        let mut game = world();
        game.competitions = vec![
            domain::league::League::new(
                "division-one".to_string(),
                "division-one".to_string(),
                2026,
                &["mine".to_string(), "rival".to_string()],
            ),
            domain::league::League::new(
                "division-two".to_string(),
                "division-two".to_string(),
                2026,
                &["faraway".to_string(), "other".to_string()],
            ),
        ];

        let value = serde_json::to_value(&game).unwrap();

        let ratings: Vec<&serde_json::Value> = value["players"]
            .as_array()
            .unwrap()
            .iter()
            .map(|player| &player["ovr"])
            .collect();
        assert_eq!(
            ratings,
            vec![
                &serde_json::json!(68),
                &serde_json::json!(62),
                &serde_json::Value::Null
            ]
        );
    }

    /// Given the manager's own player, a rival in his division and one in another, each with a
    ///       season's rating on record (58, 52 and 49)
    /// When the game is serialized for the club
    /// Then the own player's and the division rival's seasons keep their ratings, and the other
    ///      division's player's has none: an old rating would tell his rating now
    #[test]
    fn a_strangers_old_season_ratings_are_not_sent_and_the_clubs_players_are() {
        let mut game = world();
        game.competitions = vec![
            domain::league::League::new(
                "division-one".to_string(),
                "division-one".to_string(),
                2026,
                &["mine".to_string(), "rival".to_string()],
            ),
            domain::league::League::new(
                "division-two".to_string(),
                "division-two".to_string(),
                2026,
                &["faraway".to_string(), "other".to_string()],
            ),
        ];

        let value = serde_json::to_value(&game).unwrap();

        let seasons: Vec<Option<u64>> = value["players"]
            .as_array()
            .unwrap()
            .iter()
            .map(|player| player["career"][0]["ovr"].as_u64())
            .collect();
        assert_eq!(seasons, vec![Some(58), Some(52), None]);
    }

    /// Given a player the club knows as a division rival, and the same player unknown
    /// When each is made a reader's player
    /// Then the known one carries his rating and attributes, the unknown one neither
    #[test]
    fn a_division_rival_is_seen_and_a_stranger_is_not() {
        let rival = player("rival", Some("rival"), 82);

        let mut game = world();
        let stranger = ReaderPlayer::of(&rival, &KnowledgeView::of(&game));
        game.competitions.push(League::new(
            "league".into(),
            "league".into(),
            2026,
            &["mine".into(), "rival".into()],
        ));
        let known = ReaderPlayer::of(&rival, &KnowledgeView::of(&game));

        assert_eq!(known.ovr, Some(rival.ovr));
        assert!(known.attributes.is_some());
        assert_eq!((stranger.ovr, stranger.attributes), (None, None));
    }

    /// Given the club's own player
    /// When he is written as a reader's player and as the game holds him
    /// Then the two are the same JSON but for his potential and what only a reader is given (his
    ///      age, whether he talks about a renewal and how long he can be lent): the wire type
    ///      carries every field `Player` writes, so none is lost by mirroring it
    #[test]
    fn a_reader_player_writes_every_field_a_player_does() {
        let own = player("own", Some("mine"), 88);

        let reader =
            serde_json::to_value(ReaderPlayer::of(&own, &KnowledgeView::of(&world()))).unwrap();
        let mut truth = serde_json::to_value(without_potential(own)).unwrap();
        truth["age"] = 18.into();
        truth["renewal_talks_blocked"] = false.into();
        truth["latest_loan_end"] = serde_json::Value::Null;

        assert_eq!(reader, truth);
    }

    /// Given a rival whose author priced him at 100,000,000, named in a youth report too
    /// When the game is sent to the screens, and written as the game holds it
    /// Then the screens receive nothing of the author's price, in the list, the report or a copy of
    ///      the player on his own, and the game keeps it
    #[test]
    fn an_authors_price_reaches_no_reader() {
        let holds_a_price = |player: &serde_json::Value| {
            player
                .get("authored_value")
                .is_some_and(|price| !price.is_null())
        };
        let mut game = world();
        game.players[1].authored_value = Some(domain::player::AuthoredValue {
            value: 100_000_000,
            worth_at_start: 5_301_600,
        });
        let priced = game.players[1].clone();
        game.messages[0].context.youth_prospects = Some(vec![priced.clone()]);

        let sent = serde_json::to_value(&game).unwrap();
        let held = truthful_value(&game).unwrap();

        assert_eq!(sent["players"][1].get("authored_value"), None);
        let prospect = &sent["messages"][0]["context"]["youth_prospects"][0];
        assert_eq!(prospect["id"], priced.id.as_str());
        assert!(!holds_a_price(prospect), "{prospect}");
        let alone = serde_json::to_value(without_potential(priced)).unwrap();
        assert!(!holds_a_price(&alone), "{alone}");
        assert_eq!(
            held["players"][1]["authored_value"]["value"],
            100_000_000_u64
        );
    }

    /// Given the truthful scope, and a reader's copy written inside it and after it
    /// When the game is serialized
    /// Then inside it the game is written truthfully (the outer reader wins), and after it the
    ///      scope is gone: the next copy is a reader's again
    #[test]
    fn a_reader_scope_restores_the_reader_before_it() {
        let game = world();

        let inside = {
            let _scope = ReaderScope::enter(Reader::Truthful);
            serde_json::to_value(&game).unwrap()
        };
        let after = serde_json::to_value(&game).unwrap();

        assert_eq!(inside["players"][0]["potential"], 88);
        assert_eq!(after["players"][0]["potential"], 0);
        assert!(
            READER.with(|current| current.borrow().is_none()),
            "nothing is left set"
        );
    }

    /// Given an outer truthful scope that is still alive
    /// When `truthful_value` runs inside it (its own, inner scope ends) and an ordinary
    ///      serialization follows while the outer scope lives
    /// Then that serialization is still truthful (the inner scope restored the outer reader, not
    ///      "no reader"), and once the outer scope ends the next one is a reader's copy again
    #[test]
    fn an_inner_scope_ending_leaves_the_outer_reader_set() {
        let game = world();

        let (during, after_outer) = {
            let _outer = ReaderScope::enter(Reader::Truthful);
            truthful_value(&game).unwrap();
            let during = serde_json::to_value(&game).unwrap();
            (
                during,
                READER.with(|current| matches!(*current.borrow(), Some(Reader::Truthful))),
            )
        };
        let after = serde_json::to_value(&game).unwrap();

        assert!(after_outer, "the outer reader is still the truthful one");
        assert_eq!(during["players"][0]["potential"], 88);
        assert_eq!(after["players"][0]["potential"], 0);
        assert!(
            READER.with(|current| current.borrow().is_none()),
            "nothing is left set"
        );
    }

    /// Given a truthful scope alive when the code holding it panics, and the panic is caught
    /// When the game is serialized afterwards on the same thread
    /// Then no reader is left set, and it is a reader's copy: the potential reads 0 and the
    ///      Wonderkid tag is gone (a panic must not leave the thread writing the truth)
    #[test]
    fn a_panic_inside_a_truthful_scope_leaves_no_reader_set() {
        let game = world();

        let outcome = std::panic::catch_unwind(|| {
            let _scope = ReaderScope::enter(Reader::Truthful);
            panic!("a failure while the truthful scope is alive");
        });
        let after = serde_json::to_value(&game).unwrap();

        assert!(outcome.is_err(), "the closure did panic");
        assert!(
            READER.with(|current| current.borrow().is_none()),
            "the unwind restored the reader"
        );
        assert_eq!(after["players"][0]["potential"], 0);
        assert_eq!(after["players"][0]["traits"], serde_json::json!([]));
    }

    /// The fields of a player worked out for a reader, which the game and the save never hold.
    const READER_ONLY: [&str; 4] = [
        "market_value_to",
        "age",
        "renewal_talks_blocked",
        "latest_loan_end",
    ];

    /// Given the same world
    /// When it is written as the truthful form and as a reader's copy
    /// Then the two differ only in the potentials (his own and each season's), the Wonderkid
    ///      tags, wages, and the ratings and attributes the club does not know, which the truthful form
    ///      gives as they are, and what only a reader is given (`READER_ONLY`)
    #[test]
    fn the_truthful_form_only_differs_in_private_player_fields() {
        let game = world();
        let truthful = truthful_value(&game).unwrap();
        let mut redacted = serde_json::to_value(&game).unwrap();

        // A JSON object keeps its keys sorted, so the messages come before the players: compare
        // the potentials as a set.
        let mut truths: Vec<u64> = potentials_in(&truthful)
            .into_iter()
            .map(|(_, potential)| potential)
            .collect();
        truths.sort_unstable();
        // Each player's potential and his recorded season's.
        assert_eq!(truths, vec![79, 79, 82, 82, 88, 88, 91, 91]);
        for (index, player) in game.players.iter().enumerate() {
            redacted["players"][index]["potential"] = player.potential.into();
            // What the club cannot know of a rival or a scouted player, which the truth holds.
            redacted["players"][index]["wage"] = player.wage().into();
            redacted["players"][index]["ovr"] = player.ovr.into();
            redacted["players"][index]["attributes"] =
                serde_json::to_value(&player.attributes).unwrap();
            redacted["players"][index]["market_value"] = player.market_value.into();
            for field in READER_ONLY {
                redacted["players"][index]
                    .as_object_mut()
                    .unwrap()
                    .remove(field);
            }
        }
        redacted["messages"][0]["context"]
            .as_object_mut()
            .unwrap()
            .remove("youth_prospect_ages");
        let prospect = &game.messages[0].context.youth_prospects.as_ref().unwrap()[0];
        let row = &mut redacted["messages"][0]["context"]["youth_prospects"][0];
        row["potential"] = prospect.potential.into();
        row["ovr"] = prospect.ovr.into();
        row["weak_foot"] = prospect.weak_foot.into();
        row["condition"] = prospect.condition.into();
        row["fitness"] = prospect.fitness.into();
        row["morale"] = prospect.morale.into();
        row["attributes"] = serde_json::to_value(&prospect.attributes).unwrap();
        row["market_value"] = prospect.market_value.into();
        row["career"] = serde_json::to_value(&prospect.career).unwrap();
        let true_tags = serde_json::json!(["Wonderkid"]);
        for (index, player) in game.players.iter().enumerate() {
            redacted["players"][index]["traits"] = true_tags.clone();
            redacted["players"][index]["career"] = serde_json::to_value(&player.career).unwrap();
        }
        redacted["messages"][0]["context"]["youth_prospects"][0]["traits"] = true_tags;
        assert_eq!(redacted, truthful);
    }

    fn played(id: &str, home: &str, away: &str) -> Fixture {
        Fixture {
            id: id.to_string(),
            competition_id: "league".to_string(),
            matchday: 3,
            date: "2026-09-12".to_string(),
            home_team_id: home.to_string(),
            away_team_id: away.to_string(),
            status: domain::league::FixtureStatus::Completed,
            result: Some(MatchResult {
                home_goals: 1,
                home_scorers: vec![domain::league::GoalEvent {
                    player_id: "own".to_string(),
                    minute: 61,
                }],
                report: Some(domain::league::CompactMatchReport {
                    total_minutes: 94,
                    ..Default::default()
                }),
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    /// The world with a league in which the user's club and two others have each played, the legacy
    /// mirror included.
    fn world_with_played_matches() -> Game {
        let mut game = world();
        let clubs = ["mine", "rival", "faraway"].map(str::to_string);
        let mut league = League::new("league".into(), "League".into(), 2026, &clubs);
        league.fixtures = vec![
            played("own-match", "rival", "mine"),
            played("others-match", "rival", "faraway"),
        ];
        league.name_key = Some("competitions.league".to_string());
        game.league = Some(league.clone());
        game.competitions = vec![league];
        game
    }

    /// The report each of a league's fixtures carries in the JSON.
    fn reports_in(league: &serde_json::Value) -> Vec<&serde_json::Value> {
        let fixtures = league["fixtures"].as_array().unwrap();
        fixtures.iter().map(|f| &f["result"]["report"]).collect()
    }

    /// Given a match of the user's club and one between two others, both with a report
    /// When the game is sent
    /// Then only his club's match carries its report, in the competitions and in the legacy mirror,
    ///      and the other match keeps its score and scorers
    #[test]
    fn a_reader_receives_only_his_own_clubs_match_reports() {
        let value = serde_json::to_value(world_with_played_matches()).unwrap();

        for league in [&value["competitions"][0], &value["league"]] {
            let reports = reports_in(league);
            assert_eq!(reports[0]["total_minutes"], 94);
            assert_eq!(reports[1], &serde_json::Value::Null);
            let others = &league["fixtures"][1]["result"];
            assert_eq!(others["home_goals"], 1);
            assert_eq!(others["home_scorers"][0]["minute"], 61);
        }
    }

    /// Given a package club with the id of a national side, which has played for its nation, and the
    ///       club's own league match, both with a report
    /// When the game is sent
    /// Then only the league match carries its report: a national side's match is never a club's,
    ///      whether the competition or the fixture says so
    #[test]
    fn a_national_side_with_the_clubs_id_keeps_its_report_out() {
        for (kind, played_in) in [
            (
                CompetitionType::InternationalNation,
                FixtureCompetition::Cup,
            ),
            (
                CompetitionType::Cup,
                FixtureCompetition::InternationalNation,
            ),
        ] {
            let mut game = world_with_played_matches();
            let mut nations = League::new("nations".into(), "Nations".into(), 2026, &[]);
            nations.kind = kind;
            let mut match_of_nations = played("nations-match", "mine", "faraway");
            match_of_nations.competition = played_in;
            nations.fixtures = vec![match_of_nations];
            game.competitions.push(nations);

            let value = serde_json::to_value(game).unwrap();

            let league = &value["competitions"][0];
            assert_eq!(reports_in(league)[0]["total_minutes"], 94);
            let nations = &value["competitions"][1];
            assert_eq!(reports_in(nations), [&serde_json::Value::Null]);
        }
    }

    /// Given a manager without a club
    /// When the game is sent
    /// Then no match carries a report
    #[test]
    fn a_manager_without_a_club_receives_no_match_report() {
        let mut game = world_with_played_matches();
        game.manager.team_id = None;

        let value = serde_json::to_value(game).unwrap();

        for league in [&value["competitions"][0], &value["league"]] {
            assert_eq!(reports_in(league), [&serde_json::Value::Null; 2]);
        }
    }

    /// Given the same world
    /// When it is written as the truthful form and read back
    /// Then every match has its report
    #[test]
    fn the_truthful_form_keeps_every_match_report() {
        let back: Game =
            serde_json::from_value(truthful_value(&world_with_played_matches()).unwrap()).unwrap();

        for league in [&back.competitions[0], back.league.as_ref().unwrap()] {
            let with_report = |f: &&Fixture| f.result.as_ref().is_some_and(|r| r.report.is_some());
            assert_eq!(league.fixtures.iter().filter(with_report).count(), 2);
        }
    }

    /// Given a league whose matches carry no report and which has no knockout round
    /// When it is written for a reader and as it is
    /// Then the two are the same JSON: only the reports and the rounds' stages set them apart
    #[test]
    fn a_readers_league_has_every_key_of_the_league() {
        let mut game = world_with_played_matches();
        let league = game.league.as_mut().unwrap();
        for fixture in &mut league.fixtures {
            fixture.result.as_mut().unwrap().report = None;
        }

        let value = serde_json::to_value(&game).unwrap();

        let as_it_is = serde_json::to_value(game.league.as_ref().unwrap()).unwrap();
        assert_eq!(value["league"], as_it_is);
    }

    fn row(team: &str, points: u32) -> StandingEntry {
        StandingEntry {
            points,
            ..StandingEntry::new(team.to_string())
        }
    }

    /// A league and its one group, both stored with the leader last and two clubs level on
    /// everything ahead of it, "b" before "a".
    fn world_with_tables_out_of_order() -> Game {
        let mut game = world_with_played_matches();
        let stored = vec![row("b", 1), row("a", 1), row("leader", 3)];
        for league in game.competitions.iter_mut().chain(game.league.as_mut()) {
            league.standings = stored.clone();
            league.groups = vec![GroupState {
                id: "group".to_string(),
                name: "A".to_string(),
                team_ids: vec!["b".to_string(), "a".to_string(), "leader".to_string()],
                standings: stored.clone(),
            }];
        }
        game
    }

    fn clubs_in(table: &serde_json::Value) -> Vec<&str> {
        let rows = table.as_array().unwrap();
        rows.iter()
            .map(|r| r["team_id"].as_str().unwrap())
            .collect()
    }

    /// Given a league stored out of table order
    /// When the game is sent
    /// Then its table is in order, clubs level on everything as they were stored, in the
    ///      competitions and in the legacy mirror
    #[test]
    fn a_reader_receives_the_league_table_in_order() {
        let value = serde_json::to_value(world_with_tables_out_of_order()).unwrap();

        for league in [&value["competitions"][0], &value["league"]] {
            assert_eq!(clubs_in(&league["standings"]), ["leader", "b", "a"]);
        }
    }

    /// Given a group stored out of table order
    /// When the game is sent
    /// Then its table is in order and the group keeps its other fields
    #[test]
    fn a_reader_receives_each_groups_table_in_order() {
        let game = world_with_tables_out_of_order();
        let value = serde_json::to_value(&game).unwrap();

        for league in [&value["competitions"][0], &value["league"]] {
            let group = &league["groups"][0];
            assert_eq!(clubs_in(&group["standings"]), ["leader", "b", "a"]);
            let mut stored = serde_json::to_value(&game.competitions[0].groups[0]).unwrap();
            stored["standings"] = group["standings"].clone();
            assert_eq!(group, &stored);
        }
    }

    /// Given a league and a group stored out of table order
    /// When the truthful form is written
    /// Then both keep the order the game holds them in
    #[test]
    fn the_truthful_form_keeps_the_stored_order_of_a_table() {
        let value = truthful_value(&world_with_tables_out_of_order()).unwrap();

        for league in [&value["competitions"][0], &value["league"]] {
            assert_eq!(clubs_in(&league["standings"]), ["b", "a", "leader"]);
            let group = &league["groups"][0];
            assert_eq!(clubs_in(&group["standings"]), ["b", "a", "leader"]);
        }
    }

    /// A cup, and its legacy mirror, whose rounds are read from a save that holds only these names.
    fn world_with_rounds_named(names: &[&str]) -> Game {
        let mut game = world_with_played_matches();
        let rounds: Vec<KnockoutRoundState> = names
            .iter()
            .map(|name| serde_json::from_value(serde_json::json!({ "name": name })).unwrap())
            .collect();
        for league in game.competitions.iter_mut().chain(game.league.as_mut()) {
            league.knockout_rounds = rounds.clone();
        }
        game
    }

    /// Given an old save's cup, whose rounds have only their English names
    /// When the game is sent
    /// Then each round comes with its stage, in the competitions and in the legacy mirror
    #[test]
    fn a_reader_receives_the_stage_of_each_knockout_round() {
        let names = ["Round of 16", "Quarterfinal", "Semifinal", "Final"];
        let value = serde_json::to_value(world_with_rounds_named(&names)).unwrap();

        for league in [&value["competitions"][0], &value["league"]] {
            let rounds = league["knockout_rounds"].as_array().unwrap();
            let stages: Vec<_> = rounds.iter().map(|round| round["stage"].clone()).collect();
            assert_eq!(
                stages,
                [
                    serde_json::json!({ "kind": "round_of", "size": 16 }),
                    serde_json::json!({ "kind": "quarterfinal" }),
                    serde_json::json!({ "kind": "semifinal" }),
                    serde_json::json!({ "kind": "final" }),
                ]
            );
        }
    }

    /// Given a round stored under a name the game never writes
    /// When the game is sent
    /// Then it comes with that name and no stage
    #[test]
    fn a_reader_receives_the_name_of_a_round_without_a_stage() {
        let value = serde_json::to_value(world_with_rounds_named(&["Preliminary round"])).unwrap();

        let round = &value["competitions"][0]["knockout_rounds"][0];
        assert_eq!(round["name"], "Preliminary round");
        assert_eq!(round["stage"], serde_json::Value::Null);
    }

    /// Given a cup with a drawn round
    /// When the round is written as the save writes it, and as the truthful form does
    /// Then neither holds a stage
    #[test]
    fn a_stored_knockout_round_holds_no_stage() {
        let game = world_with_rounds_named(&["Final"]);

        let saved = serde_json::to_value(&game.competitions[0].knockout_rounds).unwrap();
        let truthful = truthful_value(&game).unwrap();

        assert_eq!(saved[0].get("stage"), None);
        assert_eq!(truthful["competitions"][0]["knockout_rounds"], saved);
        assert_eq!(truthful["league"]["knockout_rounds"], saved);
    }

    fn article(id: &str) -> NewsArticle {
        NewsArticle::new(
            id.to_string(),
            String::new(),
            String::new(),
            String::new(),
            "2026-05-20".to_string(),
            domain::news::NewsCategory::Editorial,
        )
    }

    /// Given the article on the awards of season 2026 and another one
    /// When the game is sent
    /// Then the first names the season whose awards it presents, and the other none
    #[test]
    fn a_reader_receives_the_season_an_awards_article_presents() {
        let mut game = world();
        game.news = vec![article("season_awards_2026"), article("season_preview")];

        let value = serde_json::to_value(&game).unwrap();

        assert_eq!(value["news"][0]["awards_season"], 2026);
        assert!(value["news"][1]["awards_season"].is_null());
    }

    /// Given the article on the awards of season 2026
    /// When the news feed is sent
    /// Then it names the season there too
    #[test]
    fn the_news_feed_gives_the_season_an_awards_article_presents() {
        let mut game = world();
        game.news = vec![article("season_awards_2026")];

        let feed =
            crate::slices::news::query_news_feed(&game, &crate::slices::news::NewsFeedQuery {});

        let value = serde_json::to_value(feed).unwrap();
        assert_eq!(value["articles"][0]["awards_season"], 2026);
        assert_eq!(value["articles"][0]["id"], "season_awards_2026");
    }

    /// Given a player whose contract runs to 30 June 2029
    /// When the game is sent
    /// Then a loan of him may end that day at the latest
    #[test]
    fn a_loan_may_last_as_long_as_the_players_contract() {
        let mut game = world();
        record_contracts(&mut game.players[1]);

        let value = serde_json::to_value(&game).unwrap();

        assert_eq!(value["players"][1]["latest_loan_end"], "2029-06-30");
    }

    /// Given a player without a contract
    /// When the game is sent
    /// Then no day limits a loan of him
    #[test]
    fn no_day_limits_a_loan_of_a_player_without_a_contract() {
        let value = serde_json::to_value(world()).unwrap();

        assert!(value["players"][1]["latest_loan_end"].is_null());
    }

    /// Whether the screens are told that talks are blocked, on 15 September 2026, for a player whose
    /// renewal state has this `status` and names this last day of a block.
    fn renewal_talks_blocked(status: RenewalSessionStatus, until: Option<&str>) -> bool {
        let mut game = world();
        game.players[0].morale_core.renewal_state = Some(ContractRenewalState {
            status,
            manager_blocked_until: until.map(str::to_string),
            ..ContractRenewalState::default()
        });
        let value = serde_json::to_value(&game).unwrap();
        value["players"][0]["renewal_talks_blocked"]
            .as_bool()
            .unwrap()
    }

    /// Given a player who refuses to talk until today
    /// When the game is sent
    /// Then his talks are still blocked: the block holds through the day it names
    #[test]
    fn renewal_talks_are_blocked_through_the_day_the_block_ends() {
        assert!(renewal_talks_blocked(
            RenewalSessionStatus::Blocked,
            Some("2026-09-15")
        ));
    }

    /// Given a player whose refusal to talk ended yesterday
    /// When the game is sent
    /// Then his talks are open again
    #[test]
    fn renewal_talks_open_the_day_after_the_block_ends() {
        assert!(!renewal_talks_blocked(
            RenewalSessionStatus::Blocked,
            Some("2026-09-14")
        ));
    }

    /// Given a player who refuses to talk, with no day named
    /// When the game is sent
    /// Then his talks are blocked
    #[test]
    fn renewal_talks_are_blocked_when_the_block_names_no_day() {
        assert!(renewal_talks_blocked(RenewalSessionStatus::Blocked, None));
    }

    /// Given a player in open talks, with a day in the future left over from an old block
    /// When the game is sent
    /// Then his talks are not blocked
    #[test]
    fn open_renewal_talks_are_not_blocked() {
        assert!(!renewal_talks_blocked(
            RenewalSessionStatus::Open,
            Some("2099-01-01")
        ));
    }

    fn scout(id: &str, date_of_birth: &str) -> Staff {
        Staff::new(
            id.to_string(),
            "Pat".to_string(),
            "Scout".to_string(),
            date_of_birth.to_string(),
            StaffRole::Scout,
            StaffAttributes {
                coaching: 40,
                judging_ability: 60,
                judging_potential: 60,
                physiotherapy: 30,
            },
        )
    }

    /// The world on 15 September 2026, its three players, three scouts and three prospects each with
    /// a birthday today, a birthday tomorrow and a date of birth nobody can read, in that order.
    fn world_of_birthdays() -> Game {
        let births = ["2000-09-15", "2000-09-16", "not a date"];
        let mut game = world();
        for (player, born) in game.players.iter_mut().zip(births) {
            player.date_of_birth = born.to_string();
        }
        game.staff = births.map(|born| scout(born, born)).into();
        let prospects = births.map(|born| {
            let mut prospect = player(born, None, 91);
            prospect.date_of_birth = born.to_string();
            prospect
        });
        game.messages[0].context.youth_prospects = Some(prospects.into());
        game
    }

    fn ages_in(people: &serde_json::Value) -> Vec<Option<i64>> {
        let people = people.as_array().unwrap();
        people
            .iter()
            .map(|person| person.get("age").expect("the key is always sent").as_i64())
            .collect()
    }

    /// Given players with a birthday today, one tomorrow and a date nobody can read
    /// When the game is sent
    /// Then each comes with his age on the game's date, and the third with none
    #[test]
    fn a_reader_receives_each_players_age_today() {
        let value = serde_json::to_value(world_of_birthdays()).unwrap();

        assert_eq!(ages_in(&value["players"]), [Some(26), Some(25), None]);
    }

    /// Given staff with a birthday today, one tomorrow and a date nobody can read
    /// When the game is sent
    /// Then each comes with their age on the game's date, the third with none, and every field the
    ///      game holds of them
    #[test]
    fn a_reader_receives_each_staff_members_age_today() {
        let game = world_of_birthdays();
        let value = serde_json::to_value(&game).unwrap();

        assert_eq!(ages_in(&value["staff"]), [Some(26), Some(25), None]);
        let mut first = serde_json::to_value(&game.staff[0]).unwrap();
        first["age"] = 26.into();
        assert_eq!(value["staff"][0], first);
    }

    /// Given a youth report on prospects with a birthday today, one tomorrow and a date nobody can
    ///       read, in the inbox and in the archive
    /// When the game is sent, and the inbox and the archive are read
    /// Then the report gives each prospect's age on the game's date, and none for the third
    #[test]
    fn a_youth_report_gives_each_prospects_age_today() {
        let mut game = world_of_birthdays();
        game.archived_messages = game.messages.clone();
        let ages = BTreeMap::from([
            ("2000-09-15".to_string(), 26),
            ("2000-09-16".to_string(), 25),
        ]);

        let sent = serde_json::to_value(&game).unwrap();
        let inbox =
            crate::slices::inbox::query_messages(&game, &crate::slices::inbox::MessagesQuery {});
        let archive = crate::inbox_archive::page(&game, None, 10);
        let answered = messages_for_readers(&game.messages, game.clock.today());

        assert_eq!(
            sent["messages"][0]["context"]["youth_prospect_ages"],
            serde_json::to_value(&ages).unwrap()
        );
        for message in [&inbox[0], &archive.items[0], &answered[0]] {
            assert_eq!(message.context.youth_prospect_ages.as_ref(), Some(&ages));
        }
    }

    /// Given players, staff and a youth report
    /// When the truthful form is written
    /// Then it carries no age: the save and the game hold the date of birth alone
    #[test]
    fn the_truthful_form_carries_no_ages() {
        let value = truthful_value(&world_of_birthdays()).unwrap();

        assert!(value["players"][0].get("age").is_none());
        assert!(value["staff"][0].get("age").is_none());
        let context = &value["messages"][0]["context"];
        assert!(context["youth_prospects"].is_array());
        assert!(context.get("youth_prospect_ages").is_none());
    }

    /// Given staff written through their field serializer with no reader set, so with no day
    /// When they are serialized
    /// Then no age is made up for them
    #[test]
    fn a_copy_written_for_nobody_gives_no_ages() {
        #[derive(Serialize)]
        struct Loose {
            #[serde(serialize_with = "staff_for_reader")]
            staff: Vec<Staff>,
        }

        let value = serde_json::to_value(Loose {
            staff: world_of_birthdays().staff,
        })
        .unwrap();

        assert_eq!(ages_in(&value["staff"]), [None, None, None]);
    }
}
