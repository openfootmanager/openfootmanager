//! What the manager's club knows about a player: the one rule every screen that shows a player's
//! rating, potential, condition, value or wage reads, so none of them decides it for itself.

use std::collections::{HashMap, HashSet};

use domain::date::Day;
use domain::league::{Fixture, League};
use domain::player::{Player, PlayerAttributes, PlayerMovementEntry, PlayerMovementKind};
use domain::staff::StaffRole;
use serde::Serialize;
use ts_rs::TS;

use crate::contracts::{value_at_worth, worth_at_rating, worth_on};
use crate::game::{Game, ScoutedPlayer};
use crate::player_rating::natural_rating_from;
use crate::potential_opinion::{OpinionSource, PotentialOpinion, SeenPlayer, judged_range};
use crate::slices::scouted_report::is_out_of_date;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PlayerKnowledge {
    /// The club's own player, including one it has loaned out or loaned in.
    Own,
    /// A player at a club in the manager's own division: the staff see him every season.
    Known,
    /// A player the club has a scout's report on, and whether that report still describes him.
    Scouted { scouted_on: String, current: bool },
    /// Nothing beyond what is public.
    Unknown,
}

/// The strongest thing the club knows, in this order: its own player, then a player in its division,
/// then one a scout reported on, then nothing. A scouted player at a club in the manager's division is
/// `Known` (live), not `Scouted` (a snapshot). An unemployed manager has no club and no division, so
/// he knows only the players his scouts reported on.
pub fn player_knowledge(game: &Game, player: &Player) -> PlayerKnowledge {
    KnowledgeView::of(game).knowledge(player)
}

/// What the manager's club can see, worked out once per request rather than once per player: the
/// club, the clubs in its division, the clubs it meets today, and what its scouts' reports say of
/// each player they cover. A list asks it about every row, so no row searches the reports.
///
/// It owns what it read, so it outlives the borrow of the game it was made from: the game's JSON
/// keeps one for the length of a serialization (`crate::wire`).
pub struct KnowledgeView {
    today: Day,
    club: Option<String>,
    known_clubs: HashSet<String>,
    opponents_today: HashSet<String>,
    reports: HashMap<String, ReportSeen>,
}

/// Whether the club sees the player's live rating and attributes: its own player, or one in its
/// division. A scouted player's are the scout's, in his report; anyone else's, nobody's.
pub fn knows_rating(knowledge: &PlayerKnowledge) -> bool {
    matches!(knowledge, PlayerKnowledge::Own | PlayerKnowledge::Known)
}

/// What a scout's report tells the club of a player: when it was made, and whether it still
/// describes him.
struct ReportSeen {
    scouted_on: String,
    current: bool,
    attributes: PlayerAttributes,
}

impl KnowledgeView {
    pub fn of(game: &Game) -> Self {
        let club = game.manager.team_id.as_deref();
        let owned = |clubs: HashSet<&str>| clubs.into_iter().map(str::to_string).collect();
        Self {
            today: game.clock.today(),
            club: club.map(str::to_string),
            known_clubs: club
                .map_or_else(HashSet::new, |club| owned(clubs_in_division_of(game, club))),
            opponents_today: club
                .map_or_else(HashSet::new, |club| owned(opponents_today(game, club))),
            reports: reports_by_player(game),
        }
    }

    /// The view of no club at all: everyone is unknown. What a reader's copy of the game is written
    /// for when nobody said who is reading (`crate::wire`), so a missed path hides, never leaks.
    pub(crate) fn of_nobody() -> Self {
        Self {
            today: Day::MIN,
            club: None,
            known_clubs: HashSet::new(),
            opponents_today: HashSet::new(),
            reports: HashMap::new(),
        }
    }

    /// The day the view was taken on; `Day::MIN` when it is of nobody.
    pub(crate) fn today(&self) -> Day {
        self.today
    }

    /// The strongest thing the club knows about the player (see [`player_knowledge`]).
    pub fn knowledge(&self, player: &Player) -> PlayerKnowledge {
        if self
            .club
            .as_deref()
            .is_some_and(|club| is_at_or_owned_by(player, club))
        {
            return PlayerKnowledge::Own;
        }
        if player
            .team_id
            .as_deref()
            .is_some_and(|club| self.known_clubs.contains(club))
        {
            return PlayerKnowledge::Known;
        }
        match self.reports.get(player.id.as_str()) {
            Some(report) => PlayerKnowledge::Scouted {
                scouted_on: report.scouted_on.clone(),
                current: report.current,
            },
            None => PlayerKnowledge::Unknown,
        }
    }

    /// The club knows the squad at `club_id`: its own, or a rival in its division, whose players
    /// it sees every season. A figure about a whole squad, such as its average rating, shows only
    /// then; a few scouted players would make a skewed figure that looks authoritative.
    pub fn knows_squad_at(&self, club_id: &str) -> bool {
        self.club.as_deref() == Some(club_id) || self.known_clubs.contains(club_id)
    }

    /// Whether the club plays in `fixture`, a match of `competition` ([`Game::is_match_of_club`]).
    pub(crate) fn is_in_match(&self, competition: &League, fixture: &Fixture) -> bool {
        self.club
            .as_deref()
            .is_some_and(|club| Game::is_match_of_club(competition, fixture, club))
    }

    fn condition_for(&self, knowledge: &PlayerKnowledge, player: &Player) -> Option<u8> {
        let meets_today = player
            .team_id
            .as_deref()
            .is_some_and(|club| self.opponents_today.contains(club));
        (*knowledge == PlayerKnowledge::Own || meets_today).then_some(player.condition)
    }
}

/// Every club whose division is the same table as `club`'s. A club's division is the table
/// `club_league_table` picks for it, so only that table's own clubs can share it.
fn clubs_in_division_of<'a>(game: &'a Game, club: &str) -> HashSet<&'a str> {
    let Some(division) = division_of(game, club) else {
        return HashSet::new();
    };
    let Some(table) = game.competitions.iter().find(|table| table.id == division) else {
        return HashSet::new();
    };
    table
        .participant_ids
        .iter()
        .map(String::as_str)
        .chain(table.standings.iter().map(|row| row.team_id.as_str()))
        .filter(|candidate| division_of(game, candidate) == Some(division))
        .collect()
}

/// The clubs `club` meets today, in any competition.
fn opponents_today<'a>(game: &'a Game, club: &str) -> HashSet<&'a str> {
    let today = game.clock.today().to_iso();
    game.competitions
        .iter()
        .flat_map(|competition| &competition.fixtures)
        .filter(|fixture| fixture.date == today)
        .filter_map(|fixture| {
            if fixture.home_team_id == club {
                Some(fixture.away_team_id.as_str())
            } else if fixture.away_team_id == club {
                Some(fixture.home_team_id.as_str())
            } else {
                None
            }
        })
        .collect()
}

/// The club holds his contract (a loaned-out player's `team_id` is the borrower) or he plays for it
/// (a loaned-in player's `team_id` is the club).
fn is_at_or_owned_by(player: &Player, club_id: &str) -> bool {
    player.team_id.as_deref() == Some(club_id)
        || player
            .active_loan
            .as_ref()
            .is_some_and(|loan| loan.parent_team_id == club_id)
}

/// The league table a club contests. The legacy `game.league` never stands in for one.
fn division_of<'a>(game: &'a Game, club: &str) -> Option<&'a str> {
    crate::end_of_season::club_league_table(game, club).map(|league| league.id.as_str())
}

/// Each scouted player's report. The first report for a player is his, as
/// `query_scouted_report` reads it; scouting a player again replaces his report anyway.
/// What each player's report says, the first report kept where a player has several, as before.
fn reports_by_player(game: &Game) -> HashMap<String, ReportSeen> {
    let last_rollover = game.last_season_rollover_on.as_deref();
    let mut reports = HashMap::with_capacity(game.scouted_players.len());
    for report in &game.scouted_players {
        reports
            .entry(report.player_id.clone())
            .or_insert_with(|| ReportSeen {
                scouted_on: report.scouted_on.clone(),
                current: !is_out_of_date(report, last_rollover),
                attributes: report.attributes.clone(),
            });
    }
    reports
}

/// The weekly wage the club may see: exact for its own player, rounded for one its scout reported
/// on, and nothing for anyone else. A known rival's wage is his club's business, like his condition.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum VisibleWage {
    Exact {
        weekly: u32,
    },
    /// Rounded to two significant figures: what a scout would hear, not the contract's figure.
    Approximate {
        weekly: u32,
    },
    Hidden,
}

impl VisibleWage {
    pub(crate) fn for_knowledge(knowledge: &PlayerKnowledge, player: &Player) -> VisibleWage {
        match knowledge {
            PlayerKnowledge::Own => VisibleWage::Exact {
                weekly: player.wage(),
            },
            PlayerKnowledge::Scouted { .. } => VisibleWage::Approximate {
                weekly: two_significant_figures(player.wage()),
            },
            PlayerKnowledge::Known | PlayerKnowledge::Unknown => VisibleWage::Hidden,
        }
    }

    /// The figure the club may see, exact or rounded; none when the wage is hidden.
    pub fn value(&self) -> Option<u32> {
        match self {
            VisibleWage::Exact { weekly } | VisibleWage::Approximate { weekly } => Some(*weekly),
            VisibleWage::Hidden => None,
        }
    }
}

/// The market value the club may see. A value is worked out from the rating and the age
/// (`contracts::worth`), and the age is public, so an exact value tells a rating the club does not
/// know.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
pub struct VisibleValue {
    /// His value, or the foot of the range it falls in.
    pub from: u64,
    /// The top of that range; none when `from` is his exact value.
    pub to: Option<u64>,
}

impl VisibleValue {
    pub(crate) fn exact(value: u64) -> Self {
        Self {
            from: value,
            to: None,
        }
    }

    pub(crate) fn range(value: u64) -> Self {
        let (from, to) = value_range(value);
        Self { from, to: Some(to) }
    }

    fn top(self) -> u64 {
        self.to.unwrap_or(self.from)
    }
}

/// A squad's value as the club may see it: exact when every player's is, a range otherwise.
impl std::iter::Sum for VisibleValue {
    fn sum<I: Iterator<Item = Self>>(values: I) -> Self {
        values.fold(Self::exact(0), |total, value| Self {
            from: total.from + value.from,
            to: (total.to.is_some() || value.to.is_some()).then(|| total.top() + value.top()),
        })
    }
}

/// The range a value the club does not know is shown in: from the step at or under it to the next,
/// the steps being 1, 1.5, 2, 3, 5 and 7 times a power of ten.
fn value_range(value: u64) -> (u64, u64) {
    const TENTHS: [u64; 7] = [10, 15, 20, 30, 50, 70, 100];
    if value == 0 {
        return (0, 0);
    }
    let mut scale = 1;
    while value / scale >= 10 {
        scale *= 10;
    }
    let tenths = value.saturating_mul(10) / scale;
    let step = TENTHS.iter().rposition(|step| *step <= tenths).unwrap_or(0);
    (TENTHS[step] * scale / 10, TENTHS[step + 1] * scale / 10)
}

/// The weekly wage a player would ask of the manager's club, as far as the club can tell. Like his
/// value it is worked out from his rating and his age, so the exact figure is for a club that may
/// see his exact value, and any other is told a range (`contracts::visible_expected_wage`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
pub struct VisibleExpectedWage {
    /// What he would ask, or the foot of the range it falls in.
    pub from: u32,
    /// The top of that range; none when `from` is exactly what he would ask.
    pub to: Option<u32>,
}

impl VisibleExpectedWage {
    /// The range `wage` falls in, by the steps a value is shown in.
    fn range(wage: u32) -> Self {
        let (from, to) = value_range(wage.into());
        let figure = |amount| u32::try_from(amount).unwrap_or(u32::MAX);
        Self {
            from: figure(from),
            to: Some(figure(to)),
        }
    }

    /// The wage an offer to him opens at: what he would ask, or the middle of the range.
    pub fn middle(self) -> u32 {
        self.to
            .map_or(self.from, |to| self.from + (to - self.from) / 2)
    }
}

/// Whether a visible value can satisfy a min/max bound. A range passes when a value inside it
/// could, so a filter tells no more than the range does. Nobody is worth at least `min` and at most a
/// smaller `max`, so such bounds pass nobody.
pub(crate) fn passes_value_filter(value: VisibleValue, min: Option<u64>, max: Option<u64>) -> bool {
    if min.zip(max).is_some_and(|(min, max)| min > max) {
        return false;
    }
    let reaches = |min| value.from >= min || value.to.is_some_and(|to| to > min);
    min.is_none_or(reaches) && max.is_none_or(|max| value.from <= max)
}

/// What a list row may show about a player: the club's knowledge of him, and his rating, wage,
/// value and condition as that knowledge allows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PlayerVisibility {
    pub knowledge: PlayerKnowledge,
    /// His rating for the club's own player and a division rival; none for a scouted or unknown one
    /// until a scout's estimate exists.
    pub ovr: Option<u8>,
    pub wage: VisibleWage,
    pub value: VisibleValue,
    pub condition: Option<u8>,
}

impl KnowledgeView {
    /// The price can include an author's premium. The wage request always starts from worth alone.
    pub(crate) fn visible_worth(&self, player: &Player) -> VisibleValue {
        self.visible_figure(
            player,
            &self.knowledge(player),
            worth_on(player, self.today),
            std::convert::identity,
        )
    }

    /// Only a change in rating calls for a new figure. Repricing an unchanged player would
    /// discard the price kept between market updates.
    fn visible_figure(
        &self,
        player: &Player,
        knowledge: &PlayerKnowledge,
        actual: u64,
        at_worth: impl FnOnce(u64) -> u64,
    ) -> VisibleValue {
        if knows_rating(knowledge) {
            return VisibleValue::exact(actual);
        }
        let Some(report) = self.reports.get(&player.id).filter(|report| report.current) else {
            return VisibleValue::range(actual);
        };
        let rating = natural_rating_from(player, &report.attributes);
        if rating == player.ovr {
            return VisibleValue::exact(actual);
        }
        VisibleValue::exact(at_worth(worth_at_rating(player, self.today, rating)))
    }

    pub fn of_player(&self, player: &Player) -> PlayerVisibility {
        let knowledge = self.knowledge(player);
        PlayerVisibility {
            ovr: knows_rating(&knowledge).then_some(player.ovr),
            wage: VisibleWage::for_knowledge(&knowledge, player),
            value: self.visible_figure(player, &knowledge, player.market_value, |worth| {
                value_at_worth(player.authored_value, worth)
            }),
            condition: self.condition_for(&knowledge, player),
            knowledge,
        }
    }
}

/// Whether a visible rating passes a min/max filter. An unknown rating fails any bound that is set
/// (maintainer, 29 Oct): a filter on a rating the club does not know would tell it.
pub fn passes_ovr_filter(ovr: Option<u8>, min: Option<u8>, max: Option<u8>) -> bool {
    if min.is_none() && max.is_none() {
        return true;
    }
    ovr.is_some_and(|ovr| min.is_none_or(|min| ovr >= min) && max.is_none_or(|max| ovr <= max))
}

/// Whether a visible wage passes a maximum. A hidden wage fails a set maximum, as an unknown rating
/// fails a rating bound, so a price filter is never an oracle for a wage the club cannot see.
pub fn passes_wage_filter(wage: &VisibleWage, max: Option<u32>) -> bool {
    max.is_none_or(|max| wage.value().is_some_and(|weekly| weekly <= max))
}

/// Orders two visible ratings for a list sorted by rating, ascending or descending: an unknown
/// rating sorts after every known one either way (maintainer, 29 Oct).
pub fn compare_visible_ovr(a: Option<u8>, b: Option<u8>, ascending: bool) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    match (a, b) {
        (Some(a), Some(b)) if ascending => a.cmp(&b),
        (Some(a), Some(b)) => b.cmp(&a),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

pub fn visible_wage(game: &Game, player: &Player) -> VisibleWage {
    let view = KnowledgeView::of(game);
    VisibleWage::for_knowledge(&view.knowledge(player), player)
}

/// The player's condition as the club may see it. Its own player's always; an opponent's on the
/// day the two clubs meet, in any competition, as the team sheet and the warm-up show it
/// (maintainer, 29 Oct), a loanee counting for the club he plays for; nobody else's, a rival in
/// the club's own division included.
pub fn visible_condition(game: &Game, player: &Player) -> Option<u8> {
    let view = KnowledgeView::of(game);
    view.condition_for(&view.knowledge(player), player)
}

fn two_significant_figures(value: u32) -> u32 {
    let mut step = 1;
    while value / step >= 100 {
        step *= 10;
    }
    // Round half up to the step: 1,250 → 1,300, 15,843 → 16,000.
    value.saturating_add(step / 2) / step * step
}

/// The knowledge of each requested player. An id no player has is left out of the answer.
pub fn players_knowledge(game: &Game, player_ids: &[String]) -> HashMap<String, PlayerKnowledge> {
    let wanted: HashSet<&str> = player_ids.iter().map(String::as_str).collect();
    let view = KnowledgeView::of(game);
    game.players
        .iter()
        .filter(|player| wanted.contains(player.id.as_str()))
        .map(|player| (player.id.clone(), view.knowledge(player)))
        .collect()
}

/// Six weeks of daily sessions: how long the club's staff watch one of its players train before
/// they hold an opinion of his potential (maintainer, B3).
pub const COACHES_OPINION_AFTER_DAYS: i64 = 42;

/// What the club may read of a player's potential: an opinion, as a range, never the number.
///
/// The club's coaching staff (its coaches and assistant manager) hold one about a player who has
/// trained with the club for six weeks (judged by their best eye for potential, worked out from
/// today's potential, so it follows his development).
/// Otherwise it is the opinion a scout wrote into his report, as of the report's date. Nobody else
/// is judged: knowing a division rival's rating is not knowing his potential. A player whose
/// potential is not stored (0) has none.
///
/// Whether the opinion makes him a wonderkid is read against his age today and the rating the
/// club sees: his own for its player, the report's figure for a scouted one.
pub fn potential_opinion(game: &Game, player: &Player) -> Option<PotentialOpinion> {
    if player.potential == 0 {
        return None;
    }
    coaches_opinion(game, player).or_else(|| scouts_opinion(game, player))
}

fn coaches_opinion(game: &Game, player: &Player) -> Option<PotentialOpinion> {
    let club = game.manager.team_id.as_deref()?;
    let since = trains_with_club_since(player, club)?;
    let since = Day::parse_lenient(since)?;
    let today = game.clock.today();
    if today.days_since(since) < COACHES_OPINION_AFTER_DAYS {
        return None;
    }
    // The coaching staff's best eye (the maintainer's "coaches' opinion": not a scout's or a
    // physio's); between equals the first by id, so the judge (whose id seeds the range) never
    // depends on the order a save lists the staff in.
    let judge = game
        .staff
        .iter()
        .filter(|staff| staff.team_id.as_deref() == Some(club))
        .filter(|staff| matches!(staff.role, StaffRole::Coach | StaffRole::AssistantManager))
        .max_by(|left, right| {
            left.attributes
                .judging_potential
                .cmp(&right.attributes.judging_potential)
                .then_with(|| right.id.cmp(&left.id))
        })?;
    let range = judged_range(
        &player.id,
        &judge.id,
        player.potential,
        judge.attributes.judging_potential,
    );
    // The club's own player: it knows his rating exactly.
    let seen = seen_today(game, player, player.ovr);
    Some(PotentialOpinion::of(range, OpinionSource::Coaches, seen))
}

/// The player as the club sees him today, rated `rating`. His age is today's, whatever day the
/// opinion was formed: a player who has outgrown wonderkid age since his report is not one.
fn seen_today(game: &Game, player: &Player, rating: u8) -> SeenPlayer {
    let today = game.clock.today();
    SeenPlayer {
        age: domain::age::playing_age(today, &player.date_of_birth),
        rating,
    }
}

/// The day since which the player has trained with `club` every day: the day he arrived, or for a
/// loanee the day his loan began.
///
/// A player the club has loaned out trains at the borrowing club, so its staff are not watching
/// him: while he is away there is none, and on his return the count starts again from the day he
/// came back (maintainer, B3-Q3).
fn trains_with_club_since<'a>(player: &'a Player, club: &str) -> Option<&'a str> {
    if player.team_id.as_deref() != Some(club) {
        return None;
    }
    if let Some(loan) = player.active_loan.as_ref()
        && loan.loan_team_id == club
    {
        return Some(&loan.start_date);
    }
    let last_return = player
        .movement_history
        .iter()
        .filter(|entry| {
            entry.kind == PlayerMovementKind::LoanReturn
                && entry.to_team_id.as_deref() == Some(club)
        })
        .map(|entry| entry.date.as_str())
        .max();
    let arrived = player
        .joined_current_club_on()
        .map(|arrival| training_began_on(player, club, arrival));
    // ISO dates order like the days they name, so the later of the two is the larger string.
    arrived.into_iter().chain(last_return).max()
}

/// The day a player who arrived at `club` on `arrival` began training there. Two arrivals are
/// dated later than that:
/// - the contract a career opened with, dated the career's first day, though a player already at
///   the club joined when that contract began;
/// - a loan made permanent, dated the purchase, though he has trained there since his loan began.
///
/// Any other arrival is the day itself.
fn training_began_on<'a>(player: &'a Player, club: &str, arrival: &'a str) -> &'a str {
    let into_club = |entry: &&PlayerMovementEntry| entry.to_team_id.as_deref() == Some(club);
    let arrival_entry = player
        .movement_history
        .iter()
        .filter(into_club)
        .find(|entry| {
            entry.date == arrival
                && matches!(
                    entry.kind,
                    PlayerMovementKind::InitialContract | PlayerMovementKind::LoanToBuy
                )
        });
    let earlier = match arrival_entry.map(|entry| &entry.kind) {
        Some(PlayerMovementKind::InitialContract) => arrival_entry
            .and_then(|entry| entry.contract.as_ref())
            .and_then(|contract| contract.start.as_deref()),
        Some(PlayerMovementKind::LoanToBuy) => player
            .movement_history
            .iter()
            .filter(into_club)
            .filter(|entry| entry.kind == PlayerMovementKind::LoanStart && *entry.date <= *arrival)
            .map(|entry| entry.date.as_str())
            .max(),
        _ => None,
    };
    earlier.unwrap_or(arrival)
}

fn scouts_opinion(game: &Game, player: &Player) -> Option<PotentialOpinion> {
    let report = game
        .scouted_players
        .iter()
        .find(|report| report.player_id == player.id)?;
    report_opinion(game, player, report)
}

/// The scout's opinion of each prospect in the youth scouting report `message_id`, by prospect id:
/// the opinion his report gave, read as a scout report reads (`prospect_report`). A prospect the
/// report gave no opinion of (one written before reports carried them) is left out, as is every
/// prospect of a message that is not a youth report.
pub fn youth_prospect_opinions(game: &Game, message_id: &str) -> HashMap<String, PotentialOpinion> {
    let Some(context) = game
        .messages
        .iter()
        .find(|message| message.id == message_id)
        .map(|message| &message.context)
    else {
        return HashMap::new();
    };
    let (Some(prospects), Some(opinions)) =
        (&context.youth_prospects, &context.youth_prospect_opinions)
    else {
        return HashMap::new();
    };
    prospects
        .iter()
        .filter_map(|prospect| {
            let opinion = opinions
                .iter()
                .find(|opinion| opinion.prospect_id == prospect.id)?;
            let report = crate::scouting::prospect_report(prospect, opinion);
            report_opinion(game, prospect, &report).map(|opinion| (prospect.id.clone(), opinion))
        })
        .collect()
}

/// The value of each prospect in the youth scouting report `message_id`, by prospect id, as the club
/// may see it: a range until he joins, because the report never tells his rating. The message keeps
/// the prospect as he was found, so one who joined is valued as he is now. Empty for a message that
/// is not a youth report.
pub fn youth_prospect_values(game: &Game, message_id: &str) -> HashMap<String, VisibleValue> {
    let view = KnowledgeView::of(game);
    of_youth_prospects(game, message_id, |_, now| view.of_player(now).value)
}

/// The weekly wage of each prospect in the youth scouting report `message_id`, by prospect id, for
/// a list of youngsters: the range of what he would sign on today, or his exact wage while he is the
/// club's own. One who has moved on keeps the range of the report's offer: what another club pays him
/// is not ours to know. Empty for a message that is not a youth report.
pub fn youth_prospect_wages(game: &Game, message_id: &str) -> HashMap<String, VisibleExpectedWage> {
    let view = KnowledgeView::of(game);
    let club = game
        .teams
        .iter()
        .find(|team| Some(&team.id) == game.manager.team_id.as_ref());
    let today = game.clock.today();
    of_youth_prospects(game, message_id, |found, now| match view.knowledge(now) {
        PlayerKnowledge::Own => VisibleExpectedWage {
            from: now.wage(),
            to: None,
        },
        _ => {
            let terms =
                club.and_then(|team| crate::scouting::recruitment_terms(found, team, today));
            VisibleExpectedWage::range(terms.map_or(found.wage(), |(wage, _)| wage))
        }
    })
}

/// What `tell` says of each prospect in the youth report `message_id`, from his record in the report
/// and from the one he has now, which is the same until he joins a club.
fn of_youth_prospects<T>(
    game: &Game,
    message_id: &str,
    tell: impl Fn(&Player, &Player) -> T,
) -> HashMap<String, T> {
    game.messages
        .iter()
        .find(|message| message.id == message_id)
        .and_then(|message| message.context.youth_prospects.as_ref())
        .into_iter()
        .flatten()
        .map(|prospect| {
            let now = game.players.iter().find(|player| player.id == prospect.id);
            (prospect.id.clone(), tell(prospect, now.unwrap_or(prospect)))
        })
        .collect()
}

/// The opinion a scout's `report` on `player` gives.
fn report_opinion(
    game: &Game,
    player: &Player,
    report: &ScoutedPlayer,
) -> Option<PotentialOpinion> {
    let range = report.potential?;
    // The figure the report's attributes rate him at, never his true rating, which the club does
    // not know (maintainer, B3c).
    let seen = seen_today(
        game,
        player,
        natural_rating_from(player, &report.attributes),
    );
    // An old report is still the scout's opinion, read as an old report: it says so.
    Some(PotentialOpinion::of(
        range,
        OpinionSource::Scout {
            scout_name: report.scout_name.clone(),
            scouted_on: report.scouted_on.clone(),
            current: !is_out_of_date(report, game.last_season_rollover_on.as_deref()),
        },
        seen,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::GameClock;
    use crate::test_support::uniform_attributes;
    use domain::league::League;
    use domain::manager::Manager;
    use domain::player::{ActiveLoan, Position};
    use domain::staff::{Staff, StaffAttributes};

    const MY_CLUB: &str = "mine";

    fn player(id: &str, team_id: Option<&str>) -> Player {
        let mut player = Player::new(
            id.to_string(),
            id.to_string(),
            id.to_string(),
            "2000-01-01".to_string(),
            "GB".to_string(),
            Position::Midfielder,
            uniform_attributes(60),
        );
        player.team_id = team_id.map(str::to_string);
        player
    }

    fn loan(parent: &str, borrower: &str) -> ActiveLoan {
        ActiveLoan {
            parent_team_id: parent.to_string(),
            loan_team_id: borrower.to_string(),
            start_date: "2026-07-01".to_string(),
            end_date: "2027-06-30".to_string(),
            wage_contribution_pct: 100,
            buy_option_fee: None,
            previous_seasons_minutes: 0,
            previous_seasons_appearances: 0,
            loan_start_minutes: 0,
            loan_start_appearances: 0,
            development_reported_minutes: 0,
            development_reported_appearances: 0,
        }
    }

    fn division(id: &str, clubs: &[&str]) -> League {
        let clubs: Vec<String> = clubs.iter().map(|club| club.to_string()).collect();
        League::new(id.to_string(), id.to_string(), 2026, &clubs)
    }

    /// A knockout cup: a competition that is not anyone's division.
    fn cup(id: &str, clubs: &[&str]) -> League {
        let mut cup = division(id, clubs);
        cup.kind = domain::league::CompetitionType::Cup;
        cup.rules.format = domain::league::CompetitionFormat::Knockout;
        cup
    }

    /// My club and "rival" play in division one; "faraway" plays in division two.
    fn world(manager_club: Option<&str>, players: Vec<Player>) -> Game {
        let mut manager = Manager::new(
            "m1".to_string(),
            "A".to_string(),
            "B".to_string(),
            "1980-01-01".to_string(),
            "GB".to_string(),
        );
        manager.team_id = manager_club.map(str::to_string);
        let clock = GameClock::new(Day::from_ymd(2026, 9, 15).unwrap().noon());
        let mut game = Game::new(clock, manager, vec![], players, vec![], vec![]);
        game.competitions = vec![
            division("division-one", &[MY_CLUB, "rival"]),
            division("division-two", &["faraway", "other"]),
        ];
        game
    }

    fn scouted(game: &mut Game, player_id: &str, scouted_on: &str) {
        game.scouted_players.push(ScoutedPlayer {
            player_id: player_id.to_string(),
            scouted_on: scouted_on.to_string(),
            attributes: uniform_attributes(60),
            potential: None,
            scout_name: None,
        });
    }

    fn knowledge_of(game: &Game, player_id: &str) -> PlayerKnowledge {
        let player = game.players.iter().find(|p| p.id == player_id).unwrap();
        player_knowledge(game, player)
    }

    /// Given a player at the manager's club
    /// When the club's knowledge of him is asked
    /// Then he is the club's own
    #[test]
    fn a_player_at_the_club_is_its_own() {
        let game = world(Some(MY_CLUB), vec![player("p", Some(MY_CLUB))]);

        assert_eq!(knowledge_of(&game, "p"), PlayerKnowledge::Own);
    }

    /// Given a player the club has loaned out to a club in another division
    /// When the club's knowledge of him is asked
    /// Then he is still its own: it holds his contract
    #[test]
    fn a_player_the_club_loaned_out_is_still_its_own() {
        let mut loanee = player("p", Some("faraway"));
        loanee.active_loan = Some(loan(MY_CLUB, "faraway"));
        let game = world(Some(MY_CLUB), vec![loanee]);

        assert_eq!(knowledge_of(&game, "p"), PlayerKnowledge::Own);
    }

    /// Given a player another division's club has loaned to the manager's club
    /// When the club's knowledge of him is asked
    /// Then he is its own: he trains with it every day
    #[test]
    fn a_player_loaned_in_is_the_clubs_own() {
        let mut loanee = player("p", Some(MY_CLUB));
        loanee.active_loan = Some(loan("faraway", MY_CLUB));
        let game = world(Some(MY_CLUB), vec![loanee]);

        assert_eq!(knowledge_of(&game, "p"), PlayerKnowledge::Own);
    }

    /// Given a player at a club in the manager's own division
    /// When the club's knowledge of him is asked
    /// Then he is known, without a scout
    #[test]
    fn a_rival_in_the_same_division_is_known() {
        let game = world(Some(MY_CLUB), vec![player("p", Some("rival"))]);

        assert_eq!(knowledge_of(&game, "p"), PlayerKnowledge::Known);
    }

    /// Given a player at a club in another division, never scouted
    /// When the club's knowledge of him is asked
    /// Then nothing is known
    #[test]
    fn a_player_in_another_division_is_unknown() {
        let game = world(Some(MY_CLUB), vec![player("p", Some("faraway"))]);

        assert_eq!(knowledge_of(&game, "p"), PlayerKnowledge::Unknown);
    }

    /// Given "mover", still in division one's standings but now playing division two (its table
    ///      with the later finished fixture, which is the one a club's division is read from)
    /// When the club's knowledge of a mover player is asked
    /// Then he is unknown: a club is known by the division it plays in now, not by a table it
    ///      still appears in
    #[test]
    fn a_club_listed_in_the_division_but_playing_another_is_not_known() {
        let mut game = world(Some(MY_CLUB), vec![player("m", Some("mover"))]);
        game.competitions[0]
            .standings
            .push(domain::league::StandingEntry {
                team_id: "mover".to_string(),
                played: 0,
                won: 0,
                drawn: 0,
                lost: 0,
                goals_for: 0,
                goals_against: 0,
                points: 0,
            });
        game.competitions[1]
            .participant_ids
            .push("mover".to_string());
        fixture_in(&mut game, "division-two", "2026-09-01", "mover", "faraway");
        game.competitions[1].fixtures[0].status = domain::league::FixtureStatus::Completed;

        assert_eq!(knowledge_of(&game, "m"), PlayerKnowledge::Unknown);
    }

    /// Given a player in another division whom a scout reported on
    /// When the club's knowledge of him is asked
    /// Then it is the scout's report, dated, current or not exactly as the report itself says
    #[test]
    fn a_scouted_player_is_known_through_the_report_and_its_own_verdict() {
        for scouted_on in ["2026-03-10", "2026-09-01"] {
            let mut game = world(Some(MY_CLUB), vec![player("p", Some("faraway"))]);
            game.season_context.season_start = Some("2026-08-01".to_string());
            scouted(&mut game, "p", scouted_on);
            let report_is_out_of_date =
                crate::slices::scouted_report::query_scouted_report(&game, "p")
                    .unwrap()
                    .out_of_date;

            assert_eq!(
                knowledge_of(&game, "p"),
                PlayerKnowledge::Scouted {
                    scouted_on: scouted_on.to_string(),
                    current: !report_is_out_of_date,
                }
            );
        }
    }

    /// Given three players in another division after the season ended on 25 May: one scouted in
    ///       March, before it, one scouted in September, after it, and one never scouted
    /// When one view is asked about each of them, as a list asks about every row
    /// Then each is answered from his own report: out of date, current, and unknown
    #[test]
    fn one_view_answers_each_scouted_player_from_his_own_report() {
        let mut game = world(
            Some(MY_CLUB),
            vec![
                player("stale", Some("faraway")),
                player("fresh", Some("faraway")),
                player("never", Some("faraway")),
            ],
        );
        game.last_season_rollover_on = Some("2026-05-25".to_string());
        scouted(&mut game, "stale", "2026-03-10");
        scouted(&mut game, "fresh", "2026-09-01");
        let view = KnowledgeView::of(&game);
        let knowledge_of =
            |id: &str| view.knowledge(game.players.iter().find(|p| p.id == id).unwrap());

        assert_eq!(
            knowledge_of("stale"),
            PlayerKnowledge::Scouted {
                scouted_on: "2026-03-10".to_string(),
                current: false,
            }
        );
        assert_eq!(
            knowledge_of("fresh"),
            PlayerKnowledge::Scouted {
                scouted_on: "2026-09-01".to_string(),
                current: true,
            }
        );
        assert_eq!(knowledge_of("never"), PlayerKnowledge::Unknown);
    }

    /// Given a free agent, never scouted, and one a scout reported on
    /// When the club's knowledge of each is asked
    /// Then the first is unknown (no club puts him in anyone's division) and the second is scouted
    #[test]
    fn a_free_agent_is_unknown_unless_scouted() {
        let mut game = world(
            Some(MY_CLUB),
            vec![player("free", None), player("free-scouted", None)],
        );
        scouted(&mut game, "free-scouted", "2026-09-01");

        assert_eq!(knowledge_of(&game, "free"), PlayerKnowledge::Unknown);
        assert!(matches!(
            knowledge_of(&game, "free-scouted"),
            PlayerKnowledge::Scouted { .. }
        ));
    }

    /// Given an unemployed manager
    /// When his knowledge of a player in division one, and of a scouted one, is asked
    /// Then no division is his, so the first is unknown, and the scouted one is still scouted
    #[test]
    fn an_unemployed_manager_knows_only_what_was_scouted() {
        let mut game = world(
            None,
            vec![player("p", Some("rival")), player("s", Some("faraway"))],
        );
        scouted(&mut game, "s", "2026-09-01");

        assert_eq!(knowledge_of(&game, "p"), PlayerKnowledge::Unknown);
        assert!(matches!(
            knowledge_of(&game, "s"),
            PlayerKnowledge::Scouted { .. }
        ));
    }

    /// Given two clubs in no league table, sharing only the old single league a legacy save keeps
    /// When the knowledge of the other club's player is asked
    /// Then the old league does not stand in for a division: he is unknown
    #[test]
    fn a_club_outside_every_table_knows_no_division() {
        let mut game = world(Some("homeless"), vec![player("p", Some("neighbour"))]);
        game.league = Some(division("legacy", &["homeless", "neighbour"]));

        assert_eq!(knowledge_of(&game, "p"), PlayerKnowledge::Unknown);
    }

    /// Given the manager's club, a rival in his division and a club in another division
    /// When the view is asked whether the club knows each squad
    /// Then it knows its own and its rival's, and not the other division's
    #[test]
    fn the_club_knows_its_own_squad_and_its_division_rivals() {
        let game = world(Some(MY_CLUB), vec![]);
        let view = KnowledgeView::of(&game);

        assert!(view.knows_squad_at(MY_CLUB));
        assert!(view.knows_squad_at("rival"));
        assert!(!view.knows_squad_at("faraway"));
    }

    /// Given a club in no league table, as a legacy save can have
    /// When the view is asked whether the club knows its own squad
    /// Then it does: no division is needed to know one's own players
    #[test]
    fn a_club_outside_every_table_still_knows_its_own_squad() {
        let game = world(Some("homeless"), vec![]);
        let view = KnowledgeView::of(&game);

        assert!(view.knows_squad_at("homeless"));
        assert!(!view.knows_squad_at("rival"));
    }

    /// Given a manager without a club
    /// When the view is asked whether the club knows any squad
    /// Then it knows none
    #[test]
    fn an_unemployed_manager_knows_no_squad() {
        let game = world(None, vec![]);
        let view = KnowledgeView::of(&game);

        for club in [MY_CLUB, "rival", "faraway"] {
            assert!(!view.knows_squad_at(club), "{club}");
        }
    }

    fn paid(mut player: Player, weekly: u32) -> Player {
        player.stage_wage(weekly);
        player
    }

    /// Given the club's own player on 15,843 a week
    /// When the wage it may see is asked
    /// Then it is the exact figure
    #[test]
    fn the_clubs_own_player_shows_his_exact_wage() {
        let game = world(
            Some(MY_CLUB),
            vec![paid(player("p", Some(MY_CLUB)), 15_843)],
        );
        let player = &game.players[0];

        assert_eq!(
            visible_wage(&game, player),
            VisibleWage::Exact { weekly: 15_843 }
        );
    }

    /// Given a player in another division on 15,843 a week, whom a scout reported on
    /// When the wage the club may see is asked
    /// Then it is about 16,000: two significant figures, never the contract's figure
    #[test]
    fn a_scouted_player_shows_an_approximate_wage() {
        let mut game = world(
            Some(MY_CLUB),
            vec![paid(player("p", Some("faraway")), 15_843)],
        );
        scouted(&mut game, "p", "2026-09-01");
        let player = &game.players[0];

        assert_eq!(
            visible_wage(&game, player),
            VisibleWage::Approximate { weekly: 16_000 }
        );
    }

    /// Given a rival in the manager's own division, and a player elsewhere nobody scouted
    /// When the wage the club may see is asked
    /// Then neither shows one: a known rival's wage is his club's business
    #[test]
    fn a_known_or_unknown_players_wage_is_hidden() {
        let game = world(
            Some(MY_CLUB),
            vec![
                paid(player("known", Some("rival")), 15_843),
                paid(player("unknown", Some("faraway")), 15_843),
            ],
        );

        assert_eq!(visible_wage(&game, &game.players[0]), VisibleWage::Hidden);
        assert_eq!(visible_wage(&game, &game.players[1]), VisibleWage::Hidden);
    }

    /// Given wages of 999, 1,250, 12,345 and 7 a week
    /// When they are rounded for a scout's ear
    /// Then they keep two significant figures: 1,000, 1,300, 12,000 and 7
    #[test]
    fn an_approximate_wage_keeps_two_significant_figures() {
        let rounded = |weekly| {
            let mut game = world(Some(MY_CLUB), vec![paid(player("p", None), weekly)]);
            scouted(&mut game, "p", "2026-09-01");
            visible_wage(&game, &game.players[0])
        };

        assert_eq!(rounded(999), VisibleWage::Approximate { weekly: 1_000 });
        assert_eq!(rounded(1_250), VisibleWage::Approximate { weekly: 1_300 });
        assert_eq!(rounded(12_345), VisibleWage::Approximate { weekly: 12_000 });
        assert_eq!(rounded(7), VisibleWage::Approximate { weekly: 7 });
    }

    /// Given a request for several players, one of them an id no player has
    /// When their knowledge is asked in one go
    /// Then each real player is answered and the unknown id is left out
    #[test]
    fn a_bulk_request_answers_each_player_and_skips_unknown_ids() {
        let game = world(
            Some(MY_CLUB),
            vec![
                player("own", Some(MY_CLUB)),
                player("rival-player", Some("rival")),
            ],
        );
        let ids = ["own", "rival-player", "nobody"].map(str::to_string);

        let answer = players_knowledge(&game, &ids);

        assert_eq!(answer.len(), 2);
        assert_eq!(answer["own"], PlayerKnowledge::Own);
        assert_eq!(answer["rival-player"], PlayerKnowledge::Known);
    }

    /// A player on `condition`.
    fn tired(mut player: Player, condition: u8) -> Player {
        player.condition = condition;
        player
    }

    /// Schedules `home` against `away` in division one on `date`.
    fn fixture_on(game: &mut Game, date: &str, home: &str, away: &str) {
        fixture_in(game, "division-one", date, home, away);
    }

    /// Schedules `home` against `away` in `competition_id` on `date`.
    fn fixture_in(game: &mut Game, competition_id: &str, date: &str, home: &str, away: &str) {
        let competition = game
            .competitions
            .iter_mut()
            .find(|competition| competition.id == competition_id)
            .unwrap();
        competition.fixtures.push(domain::league::Fixture {
            id: format!("{home}-{away}-{date}"),
            competition_id: competition_id.to_string(),
            matchday: 1,
            date: date.to_string(),
            home_team_id: home.to_string(),
            away_team_id: away.to_string(),
            competition: domain::league::FixtureCompetition::League,
            status: domain::league::FixtureStatus::Scheduled,
            result: None,
            postponement: None,
        });
    }

    fn condition_of(game: &Game, player_id: &str) -> Option<u8> {
        let player = game.players.iter().find(|p| p.id == player_id).unwrap();
        visible_condition(game, player)
    }

    /// Given the club's own player on 64% condition, with no match today
    /// When his condition is asked
    /// Then it shows: the club's own player's condition is always the club's to see
    #[test]
    fn the_clubs_own_players_condition_always_shows() {
        let game = world(Some(MY_CLUB), vec![tired(player("p", Some(MY_CLUB)), 64)]);

        assert_eq!(condition_of(&game, "p"), Some(64));
    }

    /// Given "rival" playing the club today (15 Sep, away), and one of rival's players on 71%
    /// When his condition is asked
    /// Then it shows, as the team sheet and the warm-up would show it
    #[test]
    fn an_opponents_condition_shows_on_the_day_they_meet() {
        let mut game = world(Some(MY_CLUB), vec![tired(player("r", Some("rival")), 71)]);
        fixture_on(&mut game, "2026-09-15", "rival", MY_CLUB);

        assert_eq!(condition_of(&game, "r"), Some(71));
    }

    /// Given the club drawn at home today against "faraway", a club from another division, in a
    ///      cup (a competition other than the club's division), and one of faraway's players on 58%
    /// When his condition is asked
    /// Then it shows: any competition's matchday hands over the team sheet, not the league's alone
    #[test]
    fn an_opponents_condition_shows_on_a_cup_tie_too() {
        let mut game = world(Some(MY_CLUB), vec![tired(player("f", Some("faraway")), 58)]);
        game.competitions
            .push(cup("cup", &[MY_CLUB, "rival", "faraway", "other"]));
        fixture_in(&mut game, "cup", "2026-09-15", MY_CLUB, "faraway");

        assert_eq!(condition_of(&game, "f"), Some(58));
    }

    /// Given "rival" playing the club tomorrow, not today
    /// When one of rival's players' condition is asked today
    /// Then it does not show: a division rival is known, but his condition is his club's business
    #[test]
    fn an_opponents_condition_is_hidden_before_matchday() {
        let mut game = world(Some(MY_CLUB), vec![tired(player("r", Some("rival")), 71)]);
        fixture_on(&mut game, "2026-09-16", MY_CLUB, "rival");

        assert_eq!(condition_of(&game, "r"), None);
    }

    /// Given the club meeting "rival" today
    /// When a player of "faraway", which the club does not meet, is asked about
    /// Then his condition stays hidden: a matchday hands over the opponent's team sheet only, not
    ///      every club's
    #[test]
    fn a_matchday_shows_only_the_opponents_condition() {
        let mut game = world(Some(MY_CLUB), vec![tired(player("f", Some("faraway")), 71)]);
        fixture_on(&mut game, "2026-09-15", MY_CLUB, "rival");

        assert_eq!(condition_of(&game, "f"), None);
    }

    /// Given "rival" and "faraway" meeting each other today, the club not playing them
    /// When a "faraway" player's condition is asked
    /// Then it does not show: only the club's own opponent's team sheet is in its hands
    #[test]
    fn a_matchday_between_two_other_clubs_shows_nothing() {
        let mut game = world(Some(MY_CLUB), vec![tired(player("f", Some("faraway")), 71)]);
        fixture_on(&mut game, "2026-09-15", "rival", "faraway");

        assert_eq!(condition_of(&game, "f"), None);
    }

    /// Given a manager with no club, and "rival" playing "faraway" today
    /// When a rival player's condition is asked
    /// Then it does not show: a manager without a club has no opponent
    #[test]
    fn an_unemployed_manager_sees_no_opponents_condition() {
        let mut game = world(None, vec![tired(player("r", Some("rival")), 71)]);
        fixture_on(&mut game, "2026-09-15", "rival", "faraway");

        assert_eq!(condition_of(&game, "r"), None);
    }

    /// A player rated `ovr` on `weekly` a week and 64% condition.
    fn rated(id: &str, team_id: Option<&str>, ovr: u8, weekly: u32) -> Player {
        let mut player = tired(paid(player(id, team_id), weekly), 64);
        player.ovr = ovr;
        player.market_value = 2_380_517;
        player
    }

    fn visibility_of(game: &Game, player_id: &str) -> PlayerVisibility {
        let player = game.players.iter().find(|p| p.id == player_id).unwrap();
        KnowledgeView::of(game).of_player(player)
    }

    /// Given the club's own player, rated 74 on 15,843 a week and 64% condition
    /// When a list row asks what it may show
    /// Then everything: his rating, his exact wage and his condition
    #[test]
    fn a_list_row_shows_everything_about_the_clubs_own_player() {
        let game = world(Some(MY_CLUB), vec![rated("p", Some(MY_CLUB), 74, 15_843)]);

        assert_eq!(
            visibility_of(&game, "p"),
            PlayerVisibility {
                knowledge: PlayerKnowledge::Own,
                ovr: Some(74),
                wage: VisibleWage::Exact { weekly: 15_843 },
                value: VisibleValue {
                    from: 2_380_517,
                    to: None,
                },
                condition: Some(64),
            }
        );
    }

    /// Given a division rival rated 74
    /// When a list row asks what it may show
    /// Then his rating, but not his wage or condition
    #[test]
    fn a_list_row_shows_a_known_rivals_rating_only() {
        let game = world(Some(MY_CLUB), vec![rated("r", Some("rival"), 74, 15_843)]);

        assert_eq!(
            visibility_of(&game, "r"),
            PlayerVisibility {
                knowledge: PlayerKnowledge::Known,
                ovr: Some(74),
                wage: VisibleWage::Hidden,
                value: VisibleValue {
                    from: 2_380_517,
                    to: None,
                },
                condition: None,
            }
        );
    }

    fn reported_at_74(now: u8) -> Game {
        let mut target = rated("target", Some("faraway"), now, 15_843);
        target.attributes = uniform_attributes(now);
        target.morale = 75;
        let mut game = world(Some(MY_CLUB), vec![target]);
        let mut club = crate::test_support::club_in_442(MY_CLUB);
        club.reputation = 50;
        game.teams.push(club);
        scouted(&mut game, "target", "2026-09-01");
        game.scouted_players[0].attributes = uniform_attributes(74);
        game
    }

    fn shown_figures(game: &Game) -> (VisibleValue, VisibleExpectedWage) {
        let player = &game.players[0];
        (
            visibility_of(game, &player.id).value,
            crate::contracts::visible_expected_wage(game, player, &game.teams[0]),
        )
    }

    fn exact_figures(value: u64, weekly: u32) -> (VisibleValue, VisibleExpectedWage) {
        (
            VisibleValue::exact(value),
            VisibleExpectedWage {
                from: weekly,
                to: None,
            },
        )
    }

    /// Given a scout saw a midfielder at 74, when training takes him to 76,
    /// then the request still comes from his 74 at his natural position.
    #[test]
    fn training_does_not_raise_the_wage_request_in_a_current_report() {
        let mut game = reported_at_74(76);
        game.players[0].natural_position = Position::CentralMidfielder;
        game.players[0].position = Position::Forward;
        game.scouted_players[0].attributes.shooting = 20;

        assert_eq!(
            shown_figures(&game).1,
            VisibleExpectedWage {
                from: 17_000,
                to: None
            }
        );
    }

    /// Given a report of 74, when the January update prices him at 76,
    /// then the manager still sees the value at 74.
    #[test]
    fn the_january_update_keeps_the_reported_rating_in_the_value_shown() {
        let mut game = reported_at_74(76);
        game.clock = GameClock::new(Day::from_ymd(2027, 1, 1).unwrap().noon());

        crate::contracts::refresh_market_values_on_update_day(&mut game);

        assert_eq!(game.players[0].market_value, 3_465_600);
        assert_eq!(shown_figures(&game).0, VisibleValue::exact(3_285_600));
    }

    /// Given a stored price from an earlier update, when his rating still matches the report,
    /// then the manager sees that price and his exact request.
    #[test]
    fn an_unchanged_rating_keeps_the_stored_value_and_exact_request() {
        let game = reported_at_74(74);

        assert_eq!(shown_figures(&game), exact_figures(2_380_517, 17_000));
    }

    /// Given a player priced at 76 since a report of 74, when a scout sees him again,
    /// then both figures follow the new report.
    #[test]
    fn a_new_report_updates_both_figures() {
        let mut game = reported_at_74(76);
        crate::contracts::refresh_market_values(&mut game);
        assert_eq!(shown_figures(&game), exact_figures(3_285_600, 17_000));

        game.scouted_players[0].scouted_on = game.clock.today().to_iso();
        game.scouted_players[0].attributes = game.players[0].attributes.clone();

        assert_eq!(shown_figures(&game), exact_figures(3_465_600, 18_000));
    }

    /// Given an old report of 74, when the player, now rated 76, joins our club,
    /// then the stored value and his own request take precedence over the report.
    #[test]
    fn our_own_player_shows_his_own_figures() {
        let mut game = reported_at_74(76);
        game.players[0].team_id = Some(MY_CLUB.into());

        assert_eq!(shown_figures(&game), exact_figures(2_380_517, 18_000));
    }

    /// Given an old report of 74, when the player, now rated 76, joins a division rival,
    /// then the stored value and his own request take precedence over the report.
    #[test]
    fn a_division_rivals_player_shows_his_own_figures() {
        let mut game = reported_at_74(76);
        game.players[0].team_id = Some("rival".into());

        assert_eq!(shown_figures(&game), exact_figures(2_380_517, 18_000));
    }

    /// Given an author priced him at twice his starting worth, when he improves,
    /// then the report doubles his value but the request still follows his worth.
    #[test]
    fn an_authors_price_scales_only_the_reported_value() {
        let mut game = reported_at_74(76);
        game.players[0].authored_value = Some(domain::player::AuthoredValue {
            value: 6_000_000,
            worth_at_start: 3_000_000,
        });
        crate::contracts::refresh_market_values(&mut game);

        assert_eq!(shown_figures(&game), exact_figures(6_571_200, 17_000));
    }

    /// Given an author priced him at zero, when his rating changes,
    /// then his price stays zero and he still asks for a wage.
    #[test]
    fn an_authors_zero_price_stays_zero_in_a_report() {
        let mut game = reported_at_74(76);
        game.players[0].authored_value = Some(domain::player::AuthoredValue {
            value: 0,
            worth_at_start: 3_000_000,
        });
        crate::contracts::refresh_market_values(&mut game);

        assert_eq!(shown_figures(&game), exact_figures(0, 17_000));
    }

    /// Given a report of 74, when he falls to 72 and prices are updated,
    /// then neither figure tells the manager about the fall.
    #[test]
    fn a_fall_in_rating_leaves_both_figures_at_the_reported_rating() {
        let mut game = reported_at_74(72);
        crate::contracts::refresh_market_values(&mut game);

        assert_eq!(shown_figures(&game), exact_figures(3_285_600, 17_000));
    }

    /// Given he was 23 when scouted, when he turns 24 and is unhappy at a small club's approach,
    /// then both figures use his new age and the request includes both premiums.
    #[test]
    fn the_report_uses_todays_age_morale_and_club_standing() {
        let mut game = reported_at_74(76);
        game.players[0].date_of_birth = "2002-09-10".into();
        game.players[0].morale = 40;
        game.teams[0].reputation = 39;

        assert_eq!(shown_figures(&game), exact_figures(3_285_600, 20_000));
    }

    /// A player rated 76 and reported at 74 before the last rollover, so the report is out of date.
    fn reported_last_season() -> Game {
        let mut game = reported_at_74(76);
        game.players[0].date_of_birth = "1998-01-01".into();
        game.last_season_rollover_on = Some("2026-09-02".into());
        game
    }

    fn a_strangers_ranges() -> (VisibleValue, VisibleExpectedWage) {
        (
            VisibleValue {
                from: 2_000_000,
                to: Some(3_000_000),
            },
            VisibleExpectedWage {
                from: 15_000,
                to: Some(25_000),
            },
        )
    }

    /// Given a player rated 76, when his report expires,
    /// then the price and request each show their own range.
    #[test]
    fn a_stale_report_gives_ranges() {
        assert_eq!(shown_figures(&reported_last_season()), a_strangers_ranges());
    }

    /// Given a player rated 76, when nobody has scouted him,
    /// then the price and request show the same ranges as after a stale report.
    #[test]
    fn no_report_gives_the_same_ranges_as_a_stale_one() {
        let mut game = reported_last_season();
        game.scouted_players.clear();

        assert_eq!(shown_figures(&game), a_strangers_ranges());
    }

    /// The ranges a club that does not know the players reads for their `values`.
    fn strangers_ranges<const N: usize>(values: [u64; N]) -> [(u64, Option<u64>); N] {
        values.map(|value| {
            let shown = VisibleValue::range(value);
            (shown.from, shown.to)
        })
    }

    /// Given values exactly on a step of the ladder
    /// When a club that does not know the players reads them
    /// Then each opens the range above it
    #[test]
    fn a_value_on_a_step_opens_the_range_above_it() {
        assert_eq!(
            strangers_ranges([700, 1_000_000, 1_500_000, 3_000_000, 100_000_000]),
            [
                (700, Some(1_000)),
                (1_000_000, Some(1_500_000)),
                (1_500_000, Some(2_000_000)),
                (3_000_000, Some(5_000_000)),
                (100_000_000, Some(150_000_000)),
            ]
        );
    }

    /// Given values one short of a step of the ladder
    /// When a club that does not know the players reads them
    /// Then each closes the range below that step
    #[test]
    fn a_value_just_under_a_step_stays_in_the_range_below_it() {
        assert_eq!(
            strangers_ranges([699_999, 999_999, 2_999_999]),
            [
                (500_000, Some(700_000)),
                (700_000, Some(1_000_000)),
                (2_000_000, Some(3_000_000)),
            ]
        );
    }

    /// Given a value of 7,350,750, between two steps of the ladder
    /// When a club that does not know the player reads it
    /// Then it is the two steps around it, 7,000,000 and 10,000,000
    #[test]
    fn a_value_between_two_steps_is_the_range_they_make() {
        assert_eq!(
            strangers_ranges([7_350_750]),
            [(7_000_000, Some(10_000_000))]
        );
    }

    /// Given a player whose value is 0
    /// When a club that does not know him reads it
    /// Then both ends are 0
    #[test]
    fn a_strangers_value_of_zero_has_no_width() {
        assert_eq!(
            VisibleValue::range(0),
            VisibleValue {
                from: 0,
                to: Some(0)
            }
        );
    }

    /// Given a player who asks exactly 6,500
    /// When the wage an offer to him opens at is asked
    /// Then it is the 6,500
    #[test]
    fn an_offer_opens_at_the_wage_the_club_knows_he_asks() {
        let expected = VisibleExpectedWage {
            from: 6_500,
            to: None,
        };

        assert_eq!(expected.middle(), 6_500);
    }

    /// Given a player who asks somewhere between 5,500 and 8,000
    /// When the wage an offer to him opens at is asked
    /// Then it is 6,750, half way up the range
    #[test]
    fn an_offer_opens_at_the_middle_of_an_expected_range() {
        let expected = VisibleExpectedWage {
            from: 5_500,
            to: Some(8_000),
        };

        assert_eq!(expected.middle(), 6_750);
    }

    /// Given a player the club values between 2,000,000 and 3,000,000
    /// When the list asks for a least value of 2,800,000 and a greatest of 2,200,000
    /// Then he does not pass, though his range reaches each bound on its own
    #[test]
    fn bounds_the_wrong_way_round_pass_no_range() {
        let range = VisibleValue {
            from: 2_000_000,
            to: Some(3_000_000),
        };

        assert!(!passes_value_filter(
            range,
            Some(2_800_000),
            Some(2_200_000)
        ));
    }

    /// A youth report naming `prospects`, in a world where the manager runs his club.
    fn world_with_a_youth_report(prospects: Vec<Player>) -> Game {
        let mut game = world(Some(MY_CLUB), vec![]);
        let mut report = domain::message::InboxMessage::new(
            "youth-scout-1".to_string(),
            String::new(),
            String::new(),
            "Ann Scout".to_string(),
            "2026-09-01".to_string(),
        );
        report.context.youth_prospects = Some(prospects);
        game.messages.push(report);
        game
    }

    /// Given a youth report on a prospect worth 2,380,517 who has no club
    /// When the values of its prospects are asked
    /// Then his is the range 2,000,000 to 3,000,000: the report never tells his rating
    #[test]
    fn a_youth_report_values_its_prospects_as_ranges() {
        let mut prospect = player("prospect", None);
        prospect.market_value = 2_380_517;
        let game = world_with_a_youth_report(vec![prospect]);

        let values = youth_prospect_values(&game, "youth-scout-1");

        assert_eq!(
            values["prospect"],
            VisibleValue {
                from: 2_000_000,
                to: Some(3_000_000)
            }
        );
    }

    /// Given a youth report on a prospect worth 2,380,517 who has since joined the club's academy
    /// When the values of its prospects are asked
    /// Then his is exact: he is the club's own player
    #[test]
    fn a_prospect_who_joined_the_club_has_an_exact_value() {
        let mut prospect = player("prospect", Some(MY_CLUB));
        prospect.market_value = 2_380_517;
        let game = world_with_a_youth_report(vec![prospect]);

        let values = youth_prospect_values(&game, "youth-scout-1");

        assert_eq!(values["prospect"], VisibleValue::exact(2_380_517));
    }

    /// Given a prospect found when he was worth 2,380,517, who joined the academy and is now valued
    ///       at 3,100,000
    /// When the values of the old report's prospects are asked
    /// Then his is the 3,100,000 his own page shows
    #[test]
    fn a_prospect_who_joined_the_club_is_valued_as_he_is_now() {
        let mut prospect = player("prospect", Some(MY_CLUB));
        prospect.market_value = 2_380_517;
        let mut game = world_with_a_youth_report(vec![prospect.clone()]);
        prospect.market_value = 3_100_000;
        game.players.push(prospect);

        let values = youth_prospect_values(&game, "youth-scout-1");

        assert_eq!(values["prospect"], VisibleValue::exact(3_100_000));
    }

    /// Given a youth report on a prospect who would be signed on 2,380 a week
    /// When the wages of its prospects are asked, before and after he joins the club
    /// Then his is the range 2,000 to 3,000, and the exact wage once he is the club's own
    #[test]
    fn a_youth_prospects_wage_is_a_range_until_he_joins() {
        let wages_of = |team_id| {
            let prospect = paid(player("prospect", team_id), 2_380);
            youth_prospect_wages(&world_with_a_youth_report(vec![prospect]), "youth-scout-1")
        };

        let range = VisibleExpectedWage {
            from: 2_000,
            to: Some(3_000),
        };
        let exact = VisibleExpectedWage {
            from: 2_380,
            to: None,
        };
        assert_eq!(wages_of(None)["prospect"], range);
        assert_eq!(wages_of(Some(MY_CLUB))["prospect"], exact);
    }

    /// Given a player in another division whom a scout reported on
    /// When a list row asks what it may show
    /// Then his wage as about the figure, but no rating (until a scout's estimate exists) and no
    ///      condition
    #[test]
    fn a_list_row_shows_a_scouted_players_approximate_wage_only() {
        let mut game = world(Some(MY_CLUB), vec![rated("f", Some("faraway"), 74, 15_843)]);
        scouted(&mut game, "f", "2026-09-01");

        let visibility = visibility_of(&game, "f");

        assert_eq!(visibility.ovr, None);
        assert_eq!(visibility.wage, VisibleWage::Approximate { weekly: 16_000 });
        assert_eq!(visibility.condition, None);
    }

    /// Given a player in another division, never scouted
    /// When a list row asks what it may show
    /// Then nothing beyond what is public
    #[test]
    fn a_list_row_shows_nothing_private_about_an_unknown_player() {
        let game = world(Some(MY_CLUB), vec![rated("f", Some("faraway"), 74, 15_843)]);

        assert_eq!(
            visibility_of(&game, "f"),
            PlayerVisibility {
                knowledge: PlayerKnowledge::Unknown,
                ovr: None,
                wage: VisibleWage::Hidden,
                value: VisibleValue {
                    from: 2_000_000,
                    to: Some(3_000_000),
                },
                condition: None,
            }
        );
    }

    /// Given the club meeting "faraway" today
    /// When a list row asks what it may show about one of faraway's players
    /// Then his condition, as the team sheet shows it, but still no rating or wage
    #[test]
    fn a_list_row_shows_an_opponents_condition_on_matchday() {
        let mut game = world(Some(MY_CLUB), vec![rated("f", Some("faraway"), 74, 15_843)]);
        game.competitions.push(cup("cup", &[MY_CLUB, "faraway"]));
        fixture_in(&mut game, "cup", "2026-09-15", "faraway", MY_CLUB);

        let visibility = visibility_of(&game, "f");

        assert_eq!(visibility.condition, Some(64));
        assert_eq!(visibility.ovr, None);
        assert_eq!(visibility.wage, VisibleWage::Hidden);
    }

    /// Given an exact, an approximate and a hidden wage
    /// When their figure is asked
    /// Then the first two give theirs and the hidden one gives none
    #[test]
    fn a_visible_wage_gives_its_figure_unless_hidden() {
        assert_eq!(VisibleWage::Exact { weekly: 15_843 }.value(), Some(15_843));
        assert_eq!(
            VisibleWage::Approximate { weekly: 16_000 }.value(),
            Some(16_000)
        );
        assert_eq!(VisibleWage::Hidden.value(), None);
    }

    /// Given a min/max rating filter
    /// When a known and an unknown rating are tested against it
    /// Then the known one passes inside the bounds and fails outside; the unknown one fails any set
    ///      bound and passes only when none is set
    #[test]
    fn an_unknown_rating_fails_any_set_rating_bound() {
        assert!(passes_ovr_filter(Some(74), Some(70), Some(80)));
        assert!(!passes_ovr_filter(Some(69), Some(70), None));
        assert!(!passes_ovr_filter(Some(81), None, Some(80)));
        assert!(!passes_ovr_filter(None, Some(1), None));
        assert!(!passes_ovr_filter(None, None, Some(99)));
        assert!(passes_ovr_filter(None, None, None));
    }

    /// Given a maximum wage filter
    /// When exact, approximate and hidden wages are tested against it
    /// Then a visible figure passes at or under the maximum; a hidden wage fails any set maximum
    ///      and passes only when none is set
    #[test]
    fn a_hidden_wage_fails_a_set_wage_maximum() {
        assert!(passes_wage_filter(
            &VisibleWage::Exact { weekly: 15_000 },
            Some(15_000)
        ));
        assert!(!passes_wage_filter(
            &VisibleWage::Approximate { weekly: 16_000 },
            Some(15_000)
        ));
        assert!(!passes_wage_filter(&VisibleWage::Hidden, Some(1_000_000)));
        assert!(passes_wage_filter(&VisibleWage::Hidden, None));
    }

    /// Given ratings 80, unknown and 70
    /// When they are sorted by rating, descending and then ascending
    /// Then the known ones run in that direction and the unknown one comes last both times
    #[test]
    fn an_unknown_rating_sorts_after_every_known_one_either_way() {
        let mut ratings = vec![Some(70), None, Some(80)];

        ratings.sort_by(|a, b| compare_visible_ovr(*a, *b, false));
        assert_eq!(ratings, vec![Some(80), Some(70), None]);

        ratings.sort_by(|a, b| compare_visible_ovr(*a, *b, true));
        assert_eq!(ratings, vec![Some(70), Some(80), None]);
    }

    // The world's date is 15 Sep 2026: 4 Aug is six weeks (42 days) before it, 5 Aug a day short.
    const SIX_WEEKS_AGO: &str = "2026-08-04";
    const A_DAY_SHORT_OF_SIX_WEEKS: &str = "2026-08-05";

    /// `player`, his potential `potential`, after he arrived at `club` on `date`.
    fn arrived(mut player: Player, club: &str, date: &str, potential: u8) -> Player {
        player.potential = potential;
        player
            .record_movement(PlayerMovementEntry {
                to_team_id: Some(club.to_string()),
                ..PlayerMovementEntry::new(date, PlayerMovementKind::PermanentTransfer)
            })
            .unwrap();
        player
    }

    /// A coach at `club` whose eye for potential is `judging_potential`.
    fn staff_at(id: &str, club: &str, judging_potential: u8) -> Staff {
        staff_in_role(id, club, StaffRole::Coach, judging_potential)
    }

    /// A member of `club`'s staff in `role`, whose eye for potential is `judging_potential`.
    fn staff_in_role(id: &str, club: &str, role: StaffRole, judging_potential: u8) -> Staff {
        let mut staff = Staff::new(
            id.to_string(),
            id.to_string(),
            id.to_string(),
            "1970-01-01".to_string(),
            role,
            StaffAttributes {
                coaching: 50,
                judging_ability: 50,
                judging_potential,
                physiotherapy: 50,
            },
        );
        staff.team_id = Some(club.to_string());
        staff
    }

    fn opinion_of(game: &Game, player_id: &str) -> Option<PotentialOpinion> {
        let player = game.players.iter().find(|p| p.id == player_id).unwrap();
        potential_opinion(game, player)
    }

    fn width(opinion: &PotentialOpinion) -> u8 {
        opinion.high - opinion.low
    }

    /// A world in which the last season ended on 25 May, holding a player in another division
    /// (potential 80) whose scout, Ann Scout, wrote 76-84 on `scouted_on`.
    fn scouted_by_ann_on(scouted_on: &str) -> Game {
        let mut far = player("far", Some("faraway"));
        far.potential = 80;
        let mut game = world(Some(MY_CLUB), vec![far]);
        game.last_season_rollover_on = Some("2026-05-25".to_string());
        game.scouted_players.push(ScoutedPlayer {
            player_id: "far".to_string(),
            scouted_on: scouted_on.to_string(),
            attributes: uniform_attributes(60),
            potential: Some(crate::game::PotentialRange { low: 76, high: 84 }),
            scout_name: Some("Ann Scout".to_string()),
        });
        game
    }

    /// Given a player in another division whose scout, Ann Scout, wrote 76-84 on 1 Sep, after the
    ///       season ended on 25 May
    /// When the club's opinion of his potential is asked
    /// Then it is her range, with its band (the tier of 80, A), how sure she was, and her name,
    ///      date and a current report
    #[test]
    fn a_scouted_player_shows_the_opinion_his_scout_wrote() {
        let game = scouted_by_ann_on("2026-09-01");

        assert_eq!(
            opinion_of(&game, "far"),
            Some(PotentialOpinion {
                low: 76,
                high: 84,
                band: crate::player_tier::PlayerTier::A,
                certainty: crate::potential_opinion::Certainty::FairlySure,
                source: OpinionSource::Scout {
                    scout_name: Some("Ann Scout".to_string()),
                    scouted_on: "2026-09-01".to_string(),
                    current: true,
                },
                wonderkid: false,
            })
        );
    }

    /// Given the same report, written on 10 Mar, before the season ended on 25 May
    /// When the club's opinion of his potential is asked
    /// Then it is still her opinion, said to be out of date, as the report's own verdict says: an
    ///      old scout's opinion is an old report, not no opinion
    #[test]
    fn a_scouts_opinion_from_before_the_season_ended_is_shown_as_out_of_date() {
        let game = scouted_by_ann_on("2026-03-10");
        let report_is_out_of_date =
            crate::slices::scouted_report::query_scouted_report(&game, "far")
                .unwrap()
                .out_of_date;

        assert!(report_is_out_of_date, "the fixture's report is stale");
        assert_eq!(
            opinion_of(&game, "far").map(|opinion| opinion.source),
            Some(OpinionSource::Scout {
                scout_name: Some("Ann Scout".to_string()),
                scouted_on: "2026-03-10".to_string(),
                current: false,
            })
        );
    }

    /// Given a player scouted before reports carried an opinion of his potential
    /// When the club's opinion is asked
    /// Then there is none, until he is scouted again
    #[test]
    fn a_report_written_before_opinions_shows_none() {
        let mut far = player("far", Some("faraway"));
        far.potential = 80;
        let mut game = world(Some(MY_CLUB), vec![far]);
        scouted(&mut game, "far", "2026-09-01");

        assert_eq!(opinion_of(&game, "far"), None);
    }

    /// Given a rival in the manager's division and a player in another, neither scouted
    /// When the club's opinion of each one's potential is asked
    /// Then there is none: knowing a rival's rating is not knowing his potential
    #[test]
    fn a_known_rival_or_an_unscouted_player_shows_no_opinion() {
        let mut rival = player("rival-player", Some("rival"));
        rival.potential = 80;
        let mut far = player("far", Some("faraway"));
        far.potential = 80;
        let mut game = world(Some(MY_CLUB), vec![rival, far]);
        game.staff = vec![staff_at("coach", MY_CLUB, 90)];

        assert_eq!(opinion_of(&game, "rival-player"), None);
        assert_eq!(opinion_of(&game, "far"), None);
    }

    /// Given the club's own player who arrived a day short of six weeks ago, and a coach
    /// When the club's opinion of his potential is asked
    /// Then there is none yet: the staff have not watched him long enough
    #[test]
    fn the_clubs_own_player_has_no_opinion_before_six_weeks_with_it() {
        let own = arrived(
            player("own", Some(MY_CLUB)),
            MY_CLUB,
            A_DAY_SHORT_OF_SIX_WEEKS,
            80,
        );
        let mut game = world(Some(MY_CLUB), vec![own]);
        game.staff = vec![staff_at("coach", MY_CLUB, 90)];

        assert_eq!(opinion_of(&game, "own"), None);
    }

    /// Given the club's own player who arrived six weeks ago, his true potential 80
    /// When the club's opinion of his potential is asked
    /// Then it is the coaches' opinion, and its range holds his true potential
    #[test]
    fn after_six_weeks_the_clubs_own_player_has_the_coaches_opinion() {
        let own = arrived(player("own", Some(MY_CLUB)), MY_CLUB, SIX_WEEKS_AGO, 80);
        let mut game = world(Some(MY_CLUB), vec![own]);
        game.staff = vec![staff_at("coach", MY_CLUB, 90)];

        let opinion = opinion_of(&game, "own").expect("six weeks of training");

        assert_eq!(opinion.source, OpinionSource::Coaches);
        assert!(opinion.low <= 80 && 80 <= opinion.high, "{opinion:?}");
    }

    /// Given the club's own player, its two coaches with eyes of 30 and 70, and a 95 at another club
    /// When the club's opinion of his potential is asked
    /// Then it is the 70's: 8 points wide, the club's best eye and nobody else's
    #[test]
    fn the_coaches_opinion_comes_from_the_clubs_best_eye() {
        let own = arrived(player("own", Some(MY_CLUB)), MY_CLUB, SIX_WEEKS_AGO, 80);
        let mut game = world(Some(MY_CLUB), vec![own]);
        game.staff = vec![
            staff_at("poor", MY_CLUB, 30),
            staff_at("good", MY_CLUB, 70),
            staff_at("elsewhere", "rival", 95),
        ];

        assert_eq!(width(&opinion_of(&game, "own").unwrap()), 8);
    }

    /// Given the club's own player of six weeks and more, scouted before he arrived
    /// When the club's opinion of his potential is asked
    /// Then it is the coaches', who see him every day, not the old report's
    #[test]
    fn the_coaches_opinion_wins_over_a_scouts_report_for_the_clubs_own_player() {
        let own = arrived(player("own", Some(MY_CLUB)), MY_CLUB, SIX_WEEKS_AGO, 80);
        let mut game = world(Some(MY_CLUB), vec![own]);
        game.staff = vec![staff_at("coach", MY_CLUB, 90)];
        game.scouted_players.push(ScoutedPlayer {
            player_id: "own".to_string(),
            scouted_on: "2026-01-10".to_string(),
            attributes: uniform_attributes(60),
            potential: Some(crate::game::PotentialRange { low: 70, high: 88 }),
            scout_name: Some("Ann Scout".to_string()),
        });

        assert_eq!(
            opinion_of(&game, "own").unwrap().source,
            OpinionSource::Coaches
        );
    }

    /// Given the club's own player of six weeks and more, at a club with no staff
    /// When the club's opinion of his potential is asked
    /// Then there is none: nobody at the club judges potential
    #[test]
    fn a_club_with_no_staff_holds_no_opinion() {
        let own = arrived(player("own", Some(MY_CLUB)), MY_CLUB, SIX_WEEKS_AGO, 80);
        let game = world(Some(MY_CLUB), vec![own]);

        assert_eq!(opinion_of(&game, "own"), None);
    }

    /// Given a player scouted with a range, whose potential is not stored (0)
    /// When the club's opinion of his potential is asked
    /// Then there is none: there is nothing for the opinion to be about
    #[test]
    fn a_player_with_no_stored_potential_has_no_opinion() {
        let far = player("far", Some("faraway"));
        let mut game = world(Some(MY_CLUB), vec![far]);
        game.scouted_players.push(ScoutedPlayer {
            player_id: "far".to_string(),
            scouted_on: "2026-09-01".to_string(),
            attributes: uniform_attributes(60),
            potential: Some(crate::game::PotentialRange { low: 76, high: 84 }),
            scout_name: None,
        });

        assert_eq!(game.players[0].potential, 0);
        assert_eq!(opinion_of(&game, "far"), None);
    }

    /// Given a player on loan at the club since 1 Jul, and one whose loan began on 1 Sep
    /// When the club's opinion of each one's potential is asked
    /// Then the first, past six weeks of his loan, has the coaches' opinion, and the second none
    #[test]
    fn a_player_on_loan_at_the_club_counts_six_weeks_from_his_loan_start() {
        let mut settled = player("settled", Some(MY_CLUB));
        settled.potential = 80;
        settled.active_loan = Some(loan("rival", MY_CLUB));
        let mut fresh = player("fresh", Some(MY_CLUB));
        fresh.potential = 80;
        fresh.active_loan = Some(ActiveLoan {
            start_date: "2026-09-01".to_string(),
            ..loan("rival", MY_CLUB)
        });
        let mut game = world(Some(MY_CLUB), vec![settled, fresh]);
        game.staff = vec![staff_at("coach", MY_CLUB, 90)];

        assert_eq!(
            opinion_of(&game, "settled").map(|opinion| opinion.source),
            Some(OpinionSource::Coaches)
        );
        assert_eq!(opinion_of(&game, "fresh"), None);
    }

    /// Given the club's own player, at the club for years, now out on loan at a rival
    /// When the club's opinion of his potential is asked
    /// Then there is none: he trains at the borrowing club, where the club's staff can't watch him
    #[test]
    fn a_player_the_club_has_loaned_out_has_no_coaches_opinion_while_away() {
        let mut away = arrived(player("away", Some(MY_CLUB)), MY_CLUB, "2024-07-01", 80);
        away.team_id = Some("rival".to_string());
        away.active_loan = Some(loan(MY_CLUB, "rival"));
        let mut game = world(Some(MY_CLUB), vec![away]);
        game.staff = vec![staff_at("coach", MY_CLUB, 90)];

        assert_eq!(opinion_of(&game, "away"), None);
    }

    /// Given two of the club's own players back from loan, one since 20 Aug and one since 1 Jul
    /// When the club's opinion of each one's potential is asked
    /// Then the six weeks count from his return: the first has none yet, the second the coaches'
    #[test]
    fn a_player_back_from_loan_counts_six_weeks_from_his_return() {
        let back_from = |id: &str, returned_on: &str| {
            let mut back = arrived(player(id, Some(MY_CLUB)), MY_CLUB, "2024-07-01", 80);
            back.record_movement(PlayerMovementEntry {
                from_team_id: Some("rival".to_string()),
                to_team_id: Some(MY_CLUB.to_string()),
                ..PlayerMovementEntry::new(returned_on, PlayerMovementKind::LoanReturn)
            })
            .unwrap();
            back
        };
        let mut game = world(
            Some(MY_CLUB),
            vec![
                back_from("recent", "2026-08-20"),
                back_from("settled", "2026-07-01"),
            ],
        );
        game.staff = vec![staff_at("coach", MY_CLUB, 90)];

        assert_eq!(opinion_of(&game, "recent"), None);
        assert_eq!(
            opinion_of(&game, "settled").map(|opinion| opinion.source),
            Some(OpinionSource::Coaches)
        );
    }

    /// `player` at `club` when the career opened on `opened_on`, on a contract that began on
    /// `contract_start`, as `record_opening_contracts` writes it.
    fn there_when_the_career_opened(
        mut player: Player,
        club: &str,
        opened_on: &str,
        contract_start: &str,
    ) -> Player {
        player.potential = 80;
        player
            .record_movement(PlayerMovementEntry {
                to_team_id: Some(club.to_string()),
                contract: Some(domain::contract_ledger::ContractRecord {
                    start: Some(contract_start.to_string()),
                    end: Some("2029-06-30".to_string()),
                    weekly_wage: 5_000,
                    source: domain::contract_ledger::ContractSource::Initial,
                }),
                ..PlayerMovementEntry::new(opened_on, PlayerMovementKind::InitialContract)
            })
            .unwrap();
        player
    }

    /// Given a career that opened five days ago, its club's player on a contract that began in 2024,
    ///       and another whose contract began a week before the career opened
    /// When the club's opinion of each one's potential is asked
    /// Then the first has the coaches' opinion at once: he joined when his contract began, not on
    ///      the career's first day. The second, at the club for under six weeks, has none yet
    #[test]
    fn a_player_at_the_club_when_the_career_opened_counts_from_his_contract_start() {
        let mut game = world(
            Some(MY_CLUB),
            vec![
                there_when_the_career_opened(
                    player("veteran", Some(MY_CLUB)),
                    MY_CLUB,
                    "2026-09-10",
                    "2024-07-01",
                ),
                there_when_the_career_opened(
                    player("newcomer", Some(MY_CLUB)),
                    MY_CLUB,
                    "2026-09-10",
                    "2026-09-03",
                ),
            ],
        );
        game.staff = vec![staff_at("coach", MY_CLUB, 90)];

        assert_eq!(
            opinion_of(&game, "veteran").map(|opinion| opinion.source),
            Some(OpinionSource::Coaches)
        );
        assert_eq!(opinion_of(&game, "newcomer"), None);
    }

    /// Given eight of the club's own players, and two coaches with the same eye for potential,
    ///       listed in either order (as a reload may list them)
    /// When the club's opinion of each player's potential is asked
    /// Then it is the same range both ways, the first coach by id's: the judge between equals is
    ///      picked by id, not by the list's order, so the opinion never shifts on reload
    #[test]
    fn equally_good_coaches_give_the_same_opinion_in_any_order() {
        let ids: Vec<String> = (0..8).map(|n| format!("own-{n}")).collect();
        // Two judges agree on a player by chance about one time in nine; across eight players
        // they must differ somewhere, or this test could not tell which of them judged.
        assert!(
            ids.iter().any(
                |id| judged_range(id, "a-coach", 80, 70) != judged_range(id, "b-coach", 80, 70)
            ),
            "the two coaches give every player the same range"
        );
        let squad = ids
            .iter()
            .map(|id| arrived(player(id, Some(MY_CLUB)), MY_CLUB, SIX_WEEKS_AGO, 80))
            .collect();
        let mut game = world(Some(MY_CLUB), squad);
        game.staff = vec![
            staff_at("b-coach", MY_CLUB, 70),
            staff_at("a-coach", MY_CLUB, 70),
        ];
        let ranges = |game: &Game| -> Vec<(u8, u8)> {
            ids.iter()
                .map(|id| opinion_of(game, id).unwrap())
                .map(|opinion| (opinion.low, opinion.high))
                .collect()
        };
        let one_way = ranges(&game);
        game.staff.reverse();
        let other_way = ranges(&game);
        let first_by_id: Vec<(u8, u8)> = ids
            .iter()
            .map(|id| judged_range(id, "a-coach", 80, 70))
            .map(|range| (range.low, range.high))
            .collect();

        assert_eq!(one_way, other_way);
        assert_eq!(one_way, first_by_id, "the coach with the first id judges");
    }

    /// Given a player on loan at the club since 1 Jul, whose buy option the club takes up today,
    ///       15 Sep (the purchase is recorded as an arrival dated today)
    /// When the club's opinion of his potential is asked
    /// Then it is still the coaches': he has trained with the club since his loan began, and
    ///      buying him did not take him off the training ground
    #[test]
    fn a_loanee_bought_by_the_club_keeps_the_coaches_opinion() {
        let mut bought = player("bought", Some(MY_CLUB));
        bought.potential = 80;
        bought
            .record_movement(PlayerMovementEntry {
                from_team_id: Some("rival".to_string()),
                to_team_id: Some(MY_CLUB.to_string()),
                ..PlayerMovementEntry::new("2026-07-01", PlayerMovementKind::LoanStart)
            })
            .unwrap();
        bought
            .record_movement(PlayerMovementEntry {
                from_team_id: Some("rival".to_string()),
                to_team_id: Some(MY_CLUB.to_string()),
                ..PlayerMovementEntry::new("2026-09-15", PlayerMovementKind::LoanToBuy)
            })
            .unwrap();
        let mut game = world(Some(MY_CLUB), vec![bought]);
        game.staff = vec![staff_at("coach", MY_CLUB, 90)];

        assert_eq!(game.players[0].joined_current_club_on(), Some("2026-09-15"));
        assert_eq!(
            opinion_of(&game, "bought").map(|opinion| opinion.source),
            Some(OpinionSource::Coaches)
        );
    }

    /// Given the club's own player of six weeks, its coach with an eye of 30, and its scout and
    ///       physio with eyes of 90 and 85
    /// When the club's opinion of his potential is asked
    /// Then it is the coach's, 18 points wide: the coaches' opinion is the coaching staff's, and a
    ///      scout or a physio does not set it however sharp his eye
    #[test]
    fn a_scout_who_out_judges_the_coach_does_not_set_the_coaches_opinion() {
        let own = arrived(player("own", Some(MY_CLUB)), MY_CLUB, SIX_WEEKS_AGO, 80);
        let mut game = world(Some(MY_CLUB), vec![own]);
        game.staff = vec![
            staff_at("coach", MY_CLUB, 30),
            staff_in_role("scout", MY_CLUB, StaffRole::Scout, 90),
            staff_in_role("physio", MY_CLUB, StaffRole::Physio, 85),
        ];

        assert_eq!(width(&opinion_of(&game, "own").unwrap()), 18);
    }

    /// Given the club's own player of six weeks, its coach with an eye of 30 and its assistant
    ///       manager with an eye of 70
    /// When the club's opinion of his potential is asked
    /// Then it is the assistant manager's, 8 points wide: he is coaching staff too
    #[test]
    fn the_assistant_manager_judges_with_the_coaches() {
        let own = arrived(player("own", Some(MY_CLUB)), MY_CLUB, SIX_WEEKS_AGO, 80);
        let mut game = world(Some(MY_CLUB), vec![own]);
        game.staff = vec![
            staff_at("coach", MY_CLUB, 30),
            staff_in_role("assistant", MY_CLUB, StaffRole::AssistantManager, 70),
        ];

        assert_eq!(width(&opinion_of(&game, "own").unwrap()), 8);
    }

    /// Given the club's own player of six weeks, at a club whose staff are a scout and a physio
    /// When the club's opinion of his potential is asked
    /// Then there is none: no coaching staff, no coaches' opinion
    #[test]
    fn a_club_with_no_coaching_staff_holds_no_coaches_opinion() {
        let own = arrived(player("own", Some(MY_CLUB)), MY_CLUB, SIX_WEEKS_AGO, 80);
        let mut game = world(Some(MY_CLUB), vec![own]);
        game.staff = vec![
            staff_in_role("scout", MY_CLUB, StaffRole::Scout, 90),
            staff_in_role("physio", MY_CLUB, StaffRole::Physio, 85),
        ];

        assert_eq!(opinion_of(&game, "own"), None);
    }

    // --- The wonderkid verdict: the club's opinion, read against what it sees (B3c) ---

    /// Born 1 Mar 2008: 18 on the world's date.
    const BORN_AN_18_YEAR_OLD: &str = "2008-03-01";

    /// The lowest elite potential.
    const ELITE: u8 = crate::player_tier::S_TIER_MIN_RATING;

    /// A world holding "far", 18, in another division: truly potential 70 and rated 60, so the
    /// game's rule does not call him a wonderkid. His scout, on 1 Sep, rated his attributes 60
    /// everywhere and judged his potential `low`-`high`.
    fn scouted_youngster(low: u8, high: u8) -> Game {
        let mut far = player("far", Some("faraway"));
        far.date_of_birth = BORN_AN_18_YEAR_OLD.to_string();
        far.potential = 70;
        far.ovr = 60;
        let mut game = world(Some(MY_CLUB), vec![far]);
        game.scouted_players.push(ScoutedPlayer {
            player_id: "far".to_string(),
            scouted_on: "2026-09-01".to_string(),
            attributes: uniform_attributes(60),
            potential: Some(crate::game::PotentialRange { low, high }),
            scout_name: Some("Ann Scout".to_string()),
        });
        game
    }

    /// The rating the report on "far" rates him at: its attributes at his natural position.
    fn report_rating(game: &Game) -> u8 {
        natural_rating_from(&game.players[0], &game.scouted_players[0].attributes)
    }

    /// Whether the game's own rule calls "far" a wonderkid, from his true potential and rating.
    fn truly_a_wonderkid(game: &Game) -> bool {
        let far = &game.players[0];
        let today = game.clock.today();
        let age = domain::age::playing_age(today, &far.date_of_birth);
        crate::player_rating::qualifies_for_wonderkid(age, far.potential, far.ovr)
    }

    fn wonderkid_verdict(game: &Game, player_id: &str) -> bool {
        opinion_of(game, player_id).expect("an opinion").wonderkid
    }

    /// Given an 18-year-old whose true potential (70) is no wonderkid's, but whose scout judged him
    ///       elite (a range whose middle is the lowest elite potential), with room to grow above the
    ///       report's rating
    /// When the club's opinion of him is asked
    /// Then it calls him a wonderkid: the tag follows what the club thinks, not what is true
    #[test]
    fn a_scout_who_judges_a_youngster_elite_makes_him_a_wonderkid_whatever_his_truth() {
        let game = scouted_youngster(ELITE - 1, ELITE + 1);

        assert!(
            !truly_a_wonderkid(&game),
            "the fixture is no wonderkid in truth"
        );
        assert!(wonderkid_verdict(&game, "far"));
    }

    /// Given an 18-year-old who truly is a wonderkid (potential 95, rated 60), whose scout's range
    ///       reaches elite at its top but whose middle falls one short
    /// When the club's opinion of him is asked
    /// Then it does not call him a wonderkid: a vague scout can miss one
    #[test]
    fn a_scout_whose_range_falls_short_of_elite_misses_a_true_wonderkid() {
        let mut game = scouted_youngster(ELITE - 3, ELITE + 1);
        game.players[0].potential = 95;

        assert!(
            truly_a_wonderkid(&game),
            "the fixture is a wonderkid in truth"
        );
        assert!(!wonderkid_verdict(&game, "far"));
    }

    /// Given a scouted 18-year-old judged elite, whose report rates his attributes 75 everywhere
    ///       (too close to the opinion's middle to leave a wonderkid's room) though he is truly
    ///       rated 55
    /// When the club's opinion of him is asked
    /// Then it does not call him a wonderkid: his room to grow is measured from the report's
    ///      figure, never his true rating, which the club does not know
    #[test]
    fn a_scouted_players_room_to_grow_is_measured_from_the_reports_rating() {
        let mut game = scouted_youngster(ELITE - 1, ELITE + 1);
        game.players[0].ovr = 55;
        game.scouted_players[0].attributes = uniform_attributes(75);
        let room = crate::player_rating::WONDERKID_MIN_GROWTH_ROOM;

        assert!(
            ELITE.saturating_sub(report_rating(&game)) < room,
            "the report leaves less than a wonderkid's room"
        );
        assert!(ELITE - game.players[0].ovr >= room, "his truth leaves room");
        assert!(!wonderkid_verdict(&game, "far"));
    }

    /// Given a player judged elite by a scout on 10 Mar, when he was still of wonderkid age, who is
    ///       one year past it on the world's date
    /// When the club's opinion of him is asked
    /// Then it does not call him a wonderkid: his age is today's, not the report's day's
    #[test]
    fn a_scouted_player_who_has_outgrown_wonderkid_age_since_his_report_is_not_one() {
        let mut game = scouted_youngster(ELITE - 1, ELITE + 1);
        game.players[0].date_of_birth = "2005-06-01".to_string();
        game.scouted_players[0].scouted_on = "2026-03-10".to_string();
        let max_age = crate::player_rating::WONDERKID_MAX_AGE;
        let age_on = |date: &str| {
            let on = Day::parse_lenient(date).unwrap();
            domain::age::playing_age(on, "2005-06-01")
        };

        assert_eq!(
            age_on("2026-03-10"),
            max_age,
            "of wonderkid age on the report's day"
        );
        assert_eq!(age_on("2026-09-15"), max_age + 1, "past it today");
        assert!(!wonderkid_verdict(&game, "far"));
    }

    /// The club's own 18-year-old of six weeks, truly potential `ELITE + 2` and rated `ovr`, judged
    /// by a coach whose eye (90) reaches two either side: the coaches' middle is elite however the
    /// coach's range falls.
    fn coached_youngster(ovr: u8) -> Game {
        let mut own = arrived(
            player("own", Some(MY_CLUB)),
            MY_CLUB,
            SIX_WEEKS_AGO,
            ELITE + 2,
        );
        own.date_of_birth = BORN_AN_18_YEAR_OLD.to_string();
        own.ovr = ovr;
        let mut game = world(Some(MY_CLUB), vec![own]);
        game.staff = vec![staff_at("coach", MY_CLUB, 90)];
        game
    }

    /// Given the club's own 18-year-old judged elite by his coaches, rated a wonderkid's growth room
    ///       below the lowest elite potential
    /// When the club's opinion of him is asked
    /// Then the coaches call him a wonderkid
    #[test]
    fn the_coaches_call_their_own_elite_youngster_a_wonderkid() {
        let game = coached_youngster(ELITE - crate::player_rating::WONDERKID_MIN_GROWTH_ROOM);

        assert_eq!(
            opinion_of(&game, "own").unwrap().band,
            crate::player_tier::PlayerTier::S
        );
        assert!(wonderkid_verdict(&game, "own"));
    }

    /// Given the same youngster rated five points higher, so that even the coaches' highest middle
    ///       leaves him less than a wonderkid's room
    /// When the club's opinion of him is asked
    /// Then the coaches do not call him one: they measure from his exact rating
    #[test]
    fn the_coaches_measure_their_own_players_room_from_his_exact_rating() {
        let game = coached_youngster(ELITE - crate::player_rating::WONDERKID_MIN_GROWTH_ROOM + 5);

        assert_eq!(
            opinion_of(&game, "own").unwrap().band,
            crate::player_tier::PlayerTier::S
        );
        assert!(!wonderkid_verdict(&game, "own"));
    }
}
