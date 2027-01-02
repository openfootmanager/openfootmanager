use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default, TS)]
pub enum CompetitionType {
    #[default]
    League,
    Cup,
    ContinentalClub,
    InternationalClub,
    InternationalNation,
    FriendlyCup,
}

impl CompetitionType {
    /// Every competition type. A new variant breaks the exhaustive match in this list's test until it is in both.
    pub const ALL: [CompetitionType; 6] = [
        CompetitionType::League,
        CompetitionType::Cup,
        CompetitionType::ContinentalClub,
        CompetitionType::InternationalClub,
        CompetitionType::InternationalNation,
        CompetitionType::FriendlyCup,
    ];
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default, TS)]
pub enum CompetitionScope {
    #[default]
    Domestic,
    Regional,
    Continental,
    International,
}

impl CompetitionScope {
    /// Every competition scope. A new variant breaks the exhaustive match in this list's test until it is in both.
    pub const ALL: [CompetitionScope; 4] = [
        CompetitionScope::Domestic,
        CompetitionScope::Regional,
        CompetitionScope::Continental,
        CompetitionScope::International,
    ];
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default, TS)]
pub enum CompetitionFormat {
    #[default]
    LeagueTable,
    Knockout,
    GroupAndKnockout,
}

impl CompetitionFormat {
    /// Every competition format. A new variant breaks the exhaustive match in this list's test until it is in both.
    pub const ALL: [CompetitionFormat; 3] = [
        CompetitionFormat::LeagueTable,
        CompetitionFormat::Knockout,
        CompetitionFormat::GroupAndKnockout,
    ];
}

/// Smallest supported group; authored values below this are rejected.
pub const MIN_GROUP_SIZE: u32 = 2;

/// Legacy and built-in group size when no authored override is supplied.
pub const DEFAULT_GROUP_SIZE: u32 = 4;

fn default_group_size() -> u32 {
    DEFAULT_GROUP_SIZE
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[serde(default)]
pub struct CompetitionRules {
    pub format: CompetitionFormat,
    pub counts_in_season_flow: bool,
    /// Maximum clubs per snake-seeded group; uneven fields are balanced.
    #[serde(default = "default_group_size")]
    pub group_size: u32,
    /// Group-and-knockout only: clubs advancing from each group.
    pub group_qualifiers_per_group: u32,
    /// Group-and-knockout only: additional best next-placed finishers across
    /// all groups that also advance (the 2026 World Cup's "best thirds").
    pub group_best_third_qualifiers: u32,
    /// Round-robin legs played inside each group.
    pub group_stage_legs: u8,
    /// Days between group-stage matchdays.
    pub group_matchday_gap_days: u32,
    /// Days between knockout rounds.
    pub knockout_round_gap_days: u32,
    /// Maximum fixtures scheduled on the same day within a single knockout round.
    /// Defaults to 1 (each match on its own day). Set higher for large tournaments
    /// like the World Cup where multiple matches happen on the same day.
    #[serde(default = "default_knockout_matches_per_day")]
    pub knockout_matches_per_day: u32,
}

fn default_knockout_matches_per_day() -> u32 {
    1
}

impl Default for CompetitionRules {
    fn default() -> Self {
        Self {
            format: CompetitionFormat::LeagueTable,
            counts_in_season_flow: true,
            group_size: DEFAULT_GROUP_SIZE,
            group_qualifiers_per_group: 2,
            group_best_third_qualifiers: 0,
            group_stage_legs: 2,
            group_matchday_gap_days: 7,
            knockout_round_gap_days: 14,
            knockout_matches_per_day: 1,
        }
    }
}

/// One group of a group-and-knockout competition: a mini league table whose
/// top finishers advance to the knockout rounds.
#[derive(Debug, Clone, Serialize, Deserialize, Default, TS)]
#[serde(default)]
pub struct GroupState {
    pub id: String,
    /// Short label ("A", "B", …); the UI renders it as "Group A".
    pub name: String,
    pub team_ids: Vec<String>,
    pub standings: Vec<StandingEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(default)]
pub struct KnockoutRoundState {
    pub id: String,
    pub name: String,
    pub fixture_ids: Vec<String>,
    /// Teams that advance from this round without playing (byes), used when the
    /// entrant count is not a power of two.
    pub bye_team_ids: Vec<String>,
    pub completed: bool,
}

/// One qualification berth a competition awards into another, based on this
/// season's results (e.g. "league finishers 1–4 enter the Champions Cup").
/// Authored on competition definitions; carried on the runtime competition so
/// it can be evaluated at season rollover.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[serde(rename_all = "camelCase")]
pub struct Berth {
    /// Competition id the qualifying club(s) enter.
    pub target: String,
    /// How the qualifying club(s) are chosen from this competition's results.
    pub rule: BerthRule,
    /// Optional cascade: when a chosen club has already taken a higher-priority
    /// berth, its place passes to this competition instead (e.g. cup winner
    /// already in the Champions Cup → their cup berth drops to the Europa Cup).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback_to: Option<String>,
}

/// How a [`Berth`] selects qualifying clubs from the source competition.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum BerthRule {
    /// League finishers in the inclusive 1-based range `[from, to]`.
    PositionRange { from: u32, to: u32 },
    /// The winner of this (knockout/group-and-knockout) competition.
    CupWinner,
    /// The winner of a playoff contested by league finishers in the inclusive
    /// 1-based range `[from, to]`.
    PlayoffWinner { from: u32, to: u32 },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct League {
    pub id: String,
    pub name: String,
    pub kind: CompetitionType,
    pub scope: CompetitionScope,
    pub season: u32,
    pub region_id: Option<String>,
    pub country_id: Option<String>,
    #[serde(default)]
    pub required_region_ids: Vec<String>,
    pub participant_ids: Vec<String>,
    pub rules: CompetitionRules,
    pub fixtures: Vec<Fixture>,
    pub standings: Vec<StandingEntry>,
    #[serde(default)]
    pub groups: Vec<GroupState>,
    pub knockout_rounds: Vec<KnockoutRoundState>,
    #[serde(default)]
    pub transfer_log: Vec<CompletedTransfer>,
    #[serde(default)]
    pub transfer_rumours: Vec<TransferRumour>,
    #[serde(default)]
    pub priority: u32,
    /// Qualification berths this competition awards, evaluated at rollover.
    #[serde(default)]
    pub berths: Vec<Berth>,
    /// Calendar month the season starts (1–12). Stored so rollover can compute
    /// the correct next-season start date without re-reading the definition.
    #[serde(default = "default_season_start_month")]
    pub season_start_month: u8,
    /// Day of month the season starts (1–31).
    #[serde(default = "default_season_start_day")]
    pub season_start_day: u8,
    /// Optional i18n key for the competition name. When set, the frontend
    /// translates via `t(name_key, { year })` instead of displaying `name` raw.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name_key: Option<String>,
    /// Durable authoring identity and edition provenance. Absent in legacy saves.
    #[serde(default)]
    pub calendar: Option<crate::competition_calendar::CalendarMetadata>,
    /// The competition's badge, relative to the asset root: an authored package
    /// logo, or `None` for a generated competition.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logo: Option<String>,
}

fn default_season_start_month() -> u8 {
    8
}
fn default_season_start_day() -> u8 {
    1
}

impl Default for League {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            kind: CompetitionType::League,
            scope: CompetitionScope::Domestic,
            season: 0,
            region_id: None,
            country_id: None,
            required_region_ids: Vec::new(),
            participant_ids: Vec::new(),
            rules: CompetitionRules::default(),
            fixtures: Vec::new(),
            standings: Vec::new(),
            groups: Vec::new(),
            knockout_rounds: Vec::new(),
            transfer_log: Vec::new(),
            transfer_rumours: Vec::new(),
            priority: 0,
            berths: Vec::new(),
            season_start_month: default_season_start_month(),
            season_start_day: default_season_start_day(),
            name_key: None,
            calendar: None,
            logo: None,
        }
    }
}

pub type CompetitionState = League;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
pub struct CompletedTransfer {
    pub date: String,
    pub from_team_id: String,
    pub to_team_id: String,
    pub player_id: String,
    pub fee: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
pub struct TransferRumour {
    pub id: String,
    pub date: String,
    pub player_id: String,
    pub player_name: String,
    pub team_id: String,
    pub team_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash, Default, TS)]
pub enum FixtureCompetition {
    #[default]
    League,
    Cup,
    ContinentalClub,
    InternationalClub,
    InternationalNation,
    Friendly,
    FriendlyCup,
    PreseasonTournament,
}

impl FixtureCompetition {
    /// Whether a match of this competition is played for something: everything but a friendly, a
    /// friendly cup and a preseason tournament. `Fixture::is_competitive` asks it, and so does
    /// anything that holds only a competition (a stats record).
    pub fn is_competitive(&self) -> bool {
        !matches!(
            self,
            FixtureCompetition::Friendly
                | FixtureCompetition::FriendlyCup
                | FixtureCompetition::PreseasonTournament
        )
    }
}

#[derive(Debug, Clone, Deserialize, TS)]
#[serde(default)]
#[ts(as = "FixtureWire<'static>")]
pub struct Fixture {
    pub id: String,
    pub competition_id: String,
    pub matchday: u32,
    pub date: String, // ISO 8601 date
    pub home_team_id: String,
    pub away_team_id: String,
    pub competition: FixtureCompetition,
    pub status: FixtureStatus,
    pub result: Option<MatchResult>,
    /// Set when the match was moved off a date the player had already been shown.
    #[serde(default)]
    pub postponement: Option<Postponement>,
}

/// A fixture as every serializer writes it, the save's JSON included: its fields plus
/// `competitive` and `advancing_team_id`, which are computed (from `competition`, from `result`)
/// so no screen decides them again. `Deserialize` ignores both on the way back in, so a saved
/// fixture loads with or without them. `advancing_team_id` is the side a knockout tie sends on, so
/// a screen reads it for knockout fixtures only. The TypeScript `Fixture` is generated from this
/// struct (`Fixture`'s `#[ts(as)]` takes its shape), so it describes exactly what is written.
/// That route cannot be flattened: a `#[serde(flatten)]` fixture would fail the generator.
#[derive(Serialize, TS)]
// The struct name the hand-written serializer used. JSON ignores it; other formats need not.
#[serde(rename = "Fixture")]
struct FixtureWire<'a> {
    id: &'a str,
    competition_id: &'a str,
    matchday: u32,
    date: &'a str,
    home_team_id: &'a str,
    away_team_id: &'a str,
    competition: &'a FixtureCompetition,
    status: &'a FixtureStatus,
    result: Option<&'a MatchResult>,
    postponement: Option<&'a Postponement>,
    competitive: bool,
    advancing_team_id: Option<&'a str>,
}

/// The destructuring makes a new `Fixture` field a compile error here, so it cannot be dropped
/// from every save unnoticed.
impl Serialize for Fixture {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let Fixture {
            id,
            competition_id,
            matchday,
            date,
            home_team_id,
            away_team_id,
            competition,
            status,
            result,
            postponement,
        } = self;
        FixtureWire {
            id,
            competition_id,
            matchday: *matchday,
            date,
            home_team_id,
            away_team_id,
            competition,
            status,
            result: result.as_ref(),
            postponement: postponement.as_ref(),
            competitive: self.is_competitive(),
            advancing_team_id: self.advancing_team_id(),
        }
        .serialize(serializer)
    }
}

/// Where a moved match was first scheduled and why it moved.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
pub struct Postponement {
    pub original_date: String,
    pub reason: RescheduleReason,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, TS)]
pub enum RescheduleReason {
    InternationalWindow,
    CupTie,
    ContinentalTie,
    LeagueClash,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
pub enum FixtureStatus {
    Scheduled,
    InProgress,
    Completed,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, TS)]
pub struct MatchResult {
    pub home_goals: u8,
    pub away_goals: u8,
    pub home_scorers: Vec<GoalEvent>,
    pub away_scorers: Vec<GoalEvent>,
    /// The match's statistics and events. The game sent to a screen has it for the user's own
    /// matches only: ask `get_match_report` for another match's.
    #[serde(default)]
    pub report: Option<CompactMatchReport>,
    /// Penalty-shootout score when a knockout tie is level after extra time.
    /// `None` for matches that never went to a shootout (the default). When set,
    /// it — not the regulation goals — decides who advances.
    #[serde(default)]
    pub home_penalties: Option<u8>,
    #[serde(default)]
    pub away_penalties: Option<u8>,
    /// What each side was expected to take from this league match, frozen at kick-off, and whose
    /// appointment each side's result counts for (#1509). `None` for a match nobody is judged on:
    /// a cup tie, a result from before this existed, or a club that could not be rated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub expected_points: Option<ExpectedPoints>,
    /// Why a club match has a score and no `report`. `None` for a match that was played, and for
    /// a score from before this was recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub unplayed: Option<UnplayedReason>,
}

/// Why a match was given a score without being played.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
pub enum UnplayedReason {
    /// Its day had passed when the career began. Only saves from before 0.4.0 hold it: such a match
    /// is played now.
    BeforeTheCareer,
    /// Its day went by in the career without it, and a load of the save settled it. Only saves from
    /// before 0.4.0 hold it: a load plays such a match now.
    MissedDay,
    /// A side could not field the seven players a match needs.
    NoSideToField,
}

/// The league points each side of one match was expected to take at kick-off, and the board stint
/// each side's result is judged for. A side with no stint (no manager in post at kick-off) is
/// judged for nobody.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
pub struct ExpectedPoints {
    pub home: f64,
    pub away: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional, type = "number")]
    pub home_stint: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional, type = "number")]
    pub away_stint: Option<u64>,
}

/// The stored name of the event that ends a match because its side has too few players left on the
/// pitch to play on. One of each side when both do.
pub const MATCH_ABANDONED_EVENT: &str = "MatchAbandoned";

/// How a match ended before its time: which sides had too few players left, and when.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Abandonment {
    pub minute: u8,
    pub home_fell_short: bool,
    pub away_fell_short: bool,
}

impl MatchResult {
    /// How the match was abandoned, read from its stored events. `None` for a match played to its
    /// end, and for one not played at all (`unplayed`).
    pub fn abandonment(&self) -> Option<Abandonment> {
        let events = &self.report.as_ref()?.events;
        let fell_short = |side: &str| {
            events
                .iter()
                .find(|event| event.event_type == MATCH_ABANDONED_EVENT && event.side == side)
        };
        let (home, away) = (fell_short("Home"), fell_short("Away"));
        Some(Abandonment {
            minute: home.or(away)?.minute,
            home_fell_short: home.is_some(),
            away_fell_short: away.is_some(),
        })
    }

    /// Whether the home side advances from a knockout tie: the penalty
    /// shootout decides it when the tie went to one, otherwise the goals do
    /// (a level result with no shootout still favours home, as before).
    pub fn advancing_is_home(&self) -> bool {
        let (home, away) = deciding_score(
            (self.home_goals, self.away_goals),
            (self.home_penalties, self.away_penalties),
        );
        home >= away
    }
}

/// The score that says who won a match, home side first: the shootout's when the goals are level
/// and there was one, the goals otherwise.
///
/// Guarding on equal goals keeps a malformed or mis-deserialized result, with penalties on a score
/// that is not level, from flipping the rightful winner.
pub fn deciding_score(goals: (u8, u8), penalties: (Option<u8>, Option<u8>)) -> (u8, u8) {
    match penalties {
        (Some(home), Some(away)) if goals.0 == goals.1 => (home, away),
        _ => goals,
    }
}

#[cfg(test)]
mod match_result_tests {
    use super::{
        Abandonment, CompactMatchEvent, CompactMatchReport, ExpectedPoints, MATCH_ABANDONED_EVENT,
        MatchResult,
    };

    fn result_with_events(events: &[(u8, &str, &str)]) -> MatchResult {
        MatchResult {
            report: Some(CompactMatchReport {
                events: events
                    .iter()
                    .map(|(minute, event_type, side)| CompactMatchEvent {
                        minute: *minute,
                        event_type: event_type.to_string(),
                        side: side.to_string(),
                        player_id: None,
                        secondary_player_id: None,
                    })
                    .collect(),
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    /// A result whose events are a red card for the away side in the 71st minute and the end of the
    /// match in the same one, recorded against each of `short_sides`.
    fn result_ended_by(short_sides: &[&str]) -> MatchResult {
        let mut events = vec![(71u8, "RedCard", "Away")];
        events.extend(
            short_sides
                .iter()
                .map(|side| (71, MATCH_ABANDONED_EVENT, *side)),
        );
        result_with_events(&events)
    }

    /// Given a match abandoned because its away side ran out of players,
    /// When it is asked how it was abandoned,
    /// Then it says the away side fell short, and when.
    #[test]
    fn a_result_says_which_side_ended_it_early() {
        assert_eq!(
            result_ended_by(&["Away"]).abandonment(),
            Some(Abandonment {
                minute: 71,
                home_fell_short: false,
                away_fell_short: true,
            })
        );
    }

    /// Given a match abandoned because both sides ran out of players,
    /// When it is asked how it was abandoned,
    /// Then it says both fell short, and when.
    #[test]
    fn a_result_says_when_both_sides_ended_it_early() {
        assert_eq!(
            result_ended_by(&["Home", "Away"]).abandonment(),
            Some(Abandonment {
                minute: 71,
                home_fell_short: true,
                away_fell_short: true,
            })
        );
    }

    /// Given a match with a red card that was played to its end,
    /// When it is asked how it was abandoned,
    /// Then it was not.
    #[test]
    fn a_match_played_to_its_end_was_not_abandoned() {
        assert_eq!(result_ended_by(&[]).abandonment(), None);
    }

    /// Given a result with no match report,
    /// When it is asked how it was abandoned,
    /// Then it was not, as far as anybody can say.
    #[test]
    fn a_result_without_a_report_was_not_abandoned() {
        assert_eq!(MatchResult::default().abandonment(), None);
    }

    /// Given a result saved before expected points were recorded
    /// When it is read back
    /// Then it loads with none, so it is never judged
    #[test]
    fn a_result_saved_without_expected_points_reads_as_unjudged() {
        let old = r#"{"home_goals":2,"away_goals":1,"home_scorers":[],"away_scorers":[]}"#;

        let result: MatchResult = serde_json::from_str(old).unwrap();

        assert_eq!(result.expected_points, None);
    }

    /// Given a result with expected points and both sides' stints
    /// When it is written and read back
    /// Then every value comes back as it was
    #[test]
    fn a_result_with_expected_points_reads_back_whole() {
        let result = MatchResult {
            home_goals: 1,
            expected_points: Some(ExpectedPoints {
                home: 1.625,
                away: 1.125,
                home_stint: Some(7),
                away_stint: Some(12),
            }),
            ..Default::default()
        };

        let read: MatchResult =
            serde_json::from_str(&serde_json::to_string(&result).unwrap()).unwrap();

        assert_eq!(read.expected_points, result.expected_points);
    }

    fn result(home: u8, away: u8, pens: Option<(u8, u8)>) -> MatchResult {
        MatchResult {
            home_goals: home,
            away_goals: away,
            home_penalties: pens.map(|(h, _)| h),
            away_penalties: pens.map(|(_, a)| a),
            ..Default::default()
        }
    }

    #[test]
    fn shootout_decides_a_level_knockout_not_the_home_side() {
        // 1-1, away wins the shootout 4-2 → away advances, not home.
        assert!(!result(1, 1, Some((2, 4))).advancing_is_home());
        // 1-1, home wins the shootout → home advances.
        assert!(result(1, 1, Some((5, 4))).advancing_is_home());
        // Decisive in regulation: goals decide, shootout untouched.
        assert!(result(2, 1, None).advancing_is_home());
        assert!(!result(0, 2, None).advancing_is_home());
    }

    #[test]
    fn penalties_only_decide_a_level_score() {
        // Malformed data: penalties present on a decisive 2-1. The goals must
        // win — the (lower) penalty tally cannot flip the rightful winner.
        assert!(result(2, 1, Some((1, 5))).advancing_is_home());
        assert!(!result(1, 2, Some((5, 1))).advancing_is_home());
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct GoalEvent {
    pub player_id: String,
    pub minute: u8,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, TS)]
pub struct CompactMatchReport {
    pub total_minutes: u8,
    pub home_stats: CompactTeamMatchStats,
    pub away_stats: CompactTeamMatchStats,
    pub events: Vec<CompactMatchEvent>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, TS)]
pub struct CompactTeamMatchStats {
    pub possession_pct: u8,
    pub shots: u16,
    pub shots_on_target: u16,
    pub fouls: u16,
    pub corners: u16,
    pub yellow_cards: u8,
    pub red_cards: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
pub struct CompactMatchEvent {
    pub minute: u8,
    pub event_type: String,
    pub side: String,
    pub player_id: Option<String>,
    pub secondary_player_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct StandingEntry {
    pub team_id: String,
    pub played: u32,
    pub won: u32,
    pub drawn: u32,
    pub lost: u32,
    pub goals_for: u32,
    pub goals_against: u32,
    pub points: u32,
}

/// The league points a side takes from a match it scored `scored` in and conceded `conceded`: 3
/// for a win, 1 for a draw, none for a defeat. The one rule the table and the board both read.
pub fn league_points(scored: u8, conceded: u8) -> u32 {
    match scored.cmp(&conceded) {
        std::cmp::Ordering::Greater => 3,
        std::cmp::Ordering::Equal => 1,
        std::cmp::Ordering::Less => 0,
    }
}

impl StandingEntry {
    pub fn new(team_id: String) -> Self {
        Self {
            team_id,
            played: 0,
            won: 0,
            drawn: 0,
            lost: 0,
            goals_for: 0,
            goals_against: 0,
            points: 0,
        }
    }

    pub fn goal_difference(&self) -> i32 {
        self.goals_for as i32 - self.goals_against as i32
    }

    pub fn record_result(&mut self, goals_for: u8, goals_against: u8) {
        self.played += 1;
        self.goals_for += goals_for as u32;
        self.goals_against += goals_against as u32;
        self.points += league_points(goals_for, goals_against);
        match goals_for.cmp(&goals_against) {
            std::cmp::Ordering::Greater => self.won += 1,
            std::cmp::Ordering::Equal => self.drawn += 1,
            std::cmp::Ordering::Less => self.lost += 1,
        }
    }
}

impl Fixture {
    pub fn counts_for_league_standings(&self) -> bool {
        matches!(self.competition, FixtureCompetition::League)
    }

    /// Whether the match is played for something: everything but a friendly, a friendly cup and a
    /// preseason tournament. The one statement of it (the cup summaries, the completion proof and
    /// the screens all ask it).
    pub fn is_competitive(&self) -> bool {
        self.competition.is_competitive()
    }

    /// The team advancing from this knockout fixture once a result is
    /// recorded: the winner on goals, or on penalties after a drawn tie.
    pub fn advancing_team_id(&self) -> Option<&str> {
        let result = self.result.as_ref()?;
        Some(if result.advancing_is_home() {
            self.home_team_id.as_str()
        } else {
            self.away_team_id.as_str()
        })
    }

    pub fn generates_match_report_news(&self) -> bool {
        matches!(
            self.competition,
            FixtureCompetition::League
                | FixtureCompetition::Cup
                | FixtureCompetition::ContinentalClub
                | FixtureCompetition::InternationalClub
                | FixtureCompetition::InternationalNation
                | FixtureCompetition::Friendly
                | FixtureCompetition::FriendlyCup
                | FixtureCompetition::PreseasonTournament
        )
    }
}

impl League {
    pub fn new(id: String, name: String, season: u32, team_ids: &[String]) -> Self {
        let standings = team_ids
            .iter()
            .map(|tid| StandingEntry::new(tid.clone()))
            .collect();

        Self {
            id,
            name,
            kind: CompetitionType::League,
            scope: CompetitionScope::Domestic,
            season,
            region_id: None,
            country_id: None,
            required_region_ids: Vec::new(),
            participant_ids: team_ids.to_vec(),
            rules: CompetitionRules::default(),
            fixtures: Vec::new(),
            standings,
            groups: Vec::new(),
            knockout_rounds: Vec::new(),
            transfer_log: Vec::new(),
            transfer_rumours: Vec::new(),
            priority: 0,
            berths: Vec::new(),
            season_start_month: default_season_start_month(),
            season_start_day: default_season_start_day(),
            name_key: None,
            calendar: None,
            logo: None,
        }
    }

    /// Whether `fixture_id` belongs to one of this competition's knockout
    /// rounds — a tie that must produce a winner. Knockout pairings are
    /// single-leg (the schedule generator never creates two-legged ties).
    pub fn is_knockout_fixture(&self, fixture_id: &str) -> bool {
        self.knockout_rounds
            .iter()
            .any(|round| round.fixture_ids.iter().any(|id| id == fixture_id))
    }

    pub fn sorted_standings(&self) -> Vec<StandingEntry> {
        sort_standings(self.standings.clone())
    }

    /// The league with its own table and each group's in table order, for a copy a screen shows.
    /// Never for the one the game keeps: its order is what separates clubs level on everything.
    pub fn with_tables_in_order(mut self) -> League {
        self.standings = sort_standings(self.standings);
        for group in &mut self.groups {
            group.standings = sort_standings(std::mem::take(&mut group.standings));
        }
        self
    }
}

/// Orders a table: points, then goal difference, then goals scored. The one ordering of a league
/// table, for a live table and for a snapshot of one alike.
pub fn sort_standings(mut standings: Vec<StandingEntry>) -> Vec<StandingEntry> {
    standings.sort_by(table_order);
    standings
}

/// The same table as [`sort_standings`] gives, its rows borrowed.
pub fn standings_in_order(standings: &[StandingEntry]) -> Vec<&StandingEntry> {
    let mut rows: Vec<_> = standings.iter().collect();
    rows.sort_by(|a, b| table_order(a, b));
    rows
}

fn table_order(a: &StandingEntry, b: &StandingEntry) -> std::cmp::Ordering {
    b.points
        .cmp(&a.points)
        .then(b.goal_difference().cmp(&a.goal_difference()))
        .then(b.goals_for.cmp(&a.goals_for))
}

impl Default for Fixture {
    fn default() -> Self {
        Self {
            id: String::new(),
            competition_id: String::new(),
            matchday: 0,
            date: String::new(),
            home_team_id: String::new(),
            away_team_id: String::new(),
            competition: FixtureCompetition::League,
            status: FixtureStatus::Scheduled,
            result: None,
            postponement: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Given the list of every competition type and an exhaustive numbering of the enum's variants
    /// When the list is checked against it
    /// Then it has one entry per number, in order.
    #[test]
    fn competition_type_all_lists_every_variant_once() {
        fn number(value: &CompetitionType) -> usize {
            match value {
                CompetitionType::League => 0,
                CompetitionType::Cup => 1,
                CompetitionType::ContinentalClub => 2,
                CompetitionType::InternationalClub => 3,
                CompetitionType::InternationalNation => 4,
                CompetitionType::FriendlyCup => 5,
            }
        }

        let numbers: Vec<usize> = CompetitionType::ALL.iter().map(number).collect();

        assert_eq!(numbers, vec![0, 1, 2, 3, 4, 5]);
    }

    /// Given the list of every competition scope and an exhaustive numbering of the enum's variants
    /// When the list is checked against it
    /// Then it has one entry per number, in order.
    #[test]
    fn competition_scope_all_lists_every_variant_once() {
        fn number(value: &CompetitionScope) -> usize {
            match value {
                CompetitionScope::Domestic => 0,
                CompetitionScope::Regional => 1,
                CompetitionScope::Continental => 2,
                CompetitionScope::International => 3,
            }
        }

        let numbers: Vec<usize> = CompetitionScope::ALL.iter().map(number).collect();

        assert_eq!(numbers, vec![0, 1, 2, 3]);
    }

    /// Given the list of every competition format and an exhaustive numbering of the enum's variants
    /// When the list is checked against it
    /// Then it has one entry per number, in order.
    #[test]
    fn competition_format_all_lists_every_variant_once() {
        fn number(value: &CompetitionFormat) -> usize {
            match value {
                CompetitionFormat::LeagueTable => 0,
                CompetitionFormat::Knockout => 1,
                CompetitionFormat::GroupAndKnockout => 2,
            }
        }

        let numbers: Vec<usize> = CompetitionFormat::ALL.iter().map(number).collect();

        assert_eq!(numbers, vec![0, 1, 2]);
    }

    /// Given a win, a draw and a defeat, each by any score
    /// When each is worth its league points
    /// Then a win is worth 3, a draw 1 and a defeat none
    #[test]
    fn a_win_is_worth_three_points_a_draw_one_and_a_defeat_none() {
        assert_eq!(
            [
                super::league_points(1, 0),
                super::league_points(5, 2),
                super::league_points(0, 0),
                super::league_points(3, 3),
                super::league_points(0, 1),
                super::league_points(2, 4),
            ],
            [3, 3, 1, 1, 0, 0]
        );
    }

    /// Given a fixture of each competition kind
    /// When it is asked whether it is competitive
    /// Then a friendly, a friendly cup and a preseason tournament are not, and every other kind is.
    #[test]
    fn only_friendlies_and_preseason_tournaments_are_not_competitive() {
        let kinds = [
            (FixtureCompetition::League, true),
            (FixtureCompetition::Cup, true),
            (FixtureCompetition::ContinentalClub, true),
            (FixtureCompetition::InternationalClub, true),
            (FixtureCompetition::InternationalNation, true),
            (FixtureCompetition::Friendly, false),
            (FixtureCompetition::FriendlyCup, false),
            (FixtureCompetition::PreseasonTournament, false),
        ];
        for (competition, expected) in kinds {
            let kind = format!("{competition:?}");
            let fixture = Fixture {
                competition,
                ..Default::default()
            };
            assert_eq!(fixture.is_competitive(), expected, "{kind}");
        }
    }

    /// Given a friendly cup fixture and a league fixture
    /// When they are serialised for the screens
    /// Then each carries `competitive`, the backend's answer, so no screen decides it again.
    #[test]
    fn a_serialised_fixture_says_whether_it_is_competitive() {
        let friendly_cup = Fixture {
            competition: FixtureCompetition::FriendlyCup,
            ..Default::default()
        };

        assert_eq!(
            serde_json::to_value(&friendly_cup).unwrap()["competitive"],
            false
        );
        assert_eq!(
            serde_json::to_value(Fixture::default()).unwrap()["competitive"],
            true
        );
    }

    fn knockout_fixture(home_goals: u8, away_goals: u8, penalties: Option<(u8, u8)>) -> Fixture {
        Fixture {
            home_team_id: "home".to_string(),
            away_team_id: "away".to_string(),
            competition: FixtureCompetition::Cup,
            result: Some(MatchResult {
                home_goals,
                away_goals,
                home_penalties: penalties.map(|(home, _)| home),
                away_penalties: penalties.map(|(_, away)| away),
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    /// Given a knockout tie level after extra time that the away side wins on penalties, a tie the
    ///       home side wins on goals, and a fixture with no result yet
    /// When they are serialised for the screens
    /// Then each carries `advancing_team_id`: the shootout winner, the goals winner, and null.
    #[test]
    fn a_serialised_fixture_names_the_side_that_advances() {
        let on_penalties = knockout_fixture(1, 1, Some((3, 4)));
        let on_goals = knockout_fixture(2, 1, None);
        let unplayed = Fixture::default();

        assert_eq!(
            serde_json::to_value(&on_penalties).unwrap()["advancing_team_id"],
            "away"
        );
        assert_eq!(
            serde_json::to_value(&on_goals).unwrap()["advancing_team_id"],
            "home"
        );
        assert!(serde_json::to_value(&unplayed).unwrap()["advancing_team_id"].is_null());
    }

    /// Given a played, postponed knockout fixture with every field set
    /// When it is serialised
    /// Then the JSON is exactly what screens and saves have always read, keys in the same order.
    #[test]
    fn a_serialised_fixture_keeps_its_exact_shape() {
        let fixture = Fixture {
            id: "fx-1".to_string(),
            competition_id: "eng-cup".to_string(),
            matchday: 3,
            date: "2026-11-07".to_string(),
            postponement: Some(Postponement {
                original_date: "2026-10-10".to_string(),
                reason: RescheduleReason::InternationalWindow,
            }),
            status: FixtureStatus::Completed,
            ..knockout_fixture(1, 1, Some((3, 4)))
        };

        assert_eq!(
            serde_json::to_string(&fixture).unwrap(),
            concat!(
                r#"{"id":"fx-1","competition_id":"eng-cup","matchday":3,"date":"2026-11-07","#,
                r#""home_team_id":"home","away_team_id":"away","competition":"Cup","#,
                r#""status":"Completed","result":{"home_goals":1,"away_goals":1,"#,
                r#""home_scorers":[],"away_scorers":[],"report":null,"home_penalties":3,"#,
                r#""away_penalties":4},"postponement":{"original_date":"2026-10-10","#,
                r#""reason":"InternationalWindow"},"competitive":true,"advancing_team_id":"away"}"#,
            )
        );
    }

    /// Given a fixture saved before the field existed, or carrying it
    /// When it is read back
    /// Then it loads either way: the answers are computed, never stored.
    #[test]
    fn a_fixture_loads_with_or_without_the_competitive_field() {
        let written = serde_json::to_string(&Fixture::default()).unwrap();
        let mut old: serde_json::Value = serde_json::from_str(&written).unwrap();
        old.as_object_mut().unwrap().remove("competitive");
        old.as_object_mut().unwrap().remove("advancing_team_id");

        assert!(serde_json::from_str::<Fixture>(&written).is_ok());
        assert!(serde_json::from_value::<Fixture>(old).is_ok());
    }

    #[test]
    fn old_competition_rules_default_to_four_clubs_per_group() {
        let rules: CompetitionRules = serde_json::from_str(
            r#"{"format":"GroupAndKnockout","group_qualifiers_per_group":2,"group_stage_legs":1}"#,
        )
        .unwrap();
        let json = serde_json::to_value(&rules).unwrap();
        assert_eq!(json["group_size"], 4);
        assert_eq!(rules.group_stage_legs, 1);
        assert_eq!(
            serde_json::to_value(CompetitionRules::default()).unwrap()["group_size"],
            4
        );
    }

    fn entry(team: &str, wins: u32, goals_for: u8, goals_against: u8) -> StandingEntry {
        let mut entry = StandingEntry::new(team.to_string());
        for _ in 0..wins {
            entry.record_result(goals_for, goals_against);
        }
        entry
    }

    /// Given a table in no order, when it is sorted, then points decide first, then goal
    /// difference, then goals scored.
    #[test]
    fn a_table_is_ordered_by_points_then_goal_difference_then_goals_scored() {
        let unsorted = vec![
            entry("lowest", 1, 1, 0),
            entry("more_goals", 2, 3, 1),
            entry("best_difference", 2, 4, 1),
            entry("fewer_goals", 2, 2, 0),
        ];

        let sorted: Vec<_> = sort_standings(unsorted)
            .into_iter()
            .map(|e| e.team_id)
            .collect();

        assert_eq!(
            sorted,
            ["best_difference", "more_goals", "fewer_goals", "lowest"]
        );
    }

    fn order_of(standings: Vec<StandingEntry>) -> Vec<String> {
        sort_standings(standings)
            .into_iter()
            .map(|entry| entry.team_id)
            .collect()
    }

    /// Given two clubs level on points, when the table is sorted, then the better goal difference
    /// leads although the other scored more.
    #[test]
    fn a_tie_on_points_goes_to_the_goal_difference() {
        let table = vec![entry("scored_more", 1, 9, 7), entry("better", 1, 4, 1)];
        assert_eq!(order_of(table), ["better", "scored_more"]);
    }

    /// Given two clubs level on points and goal difference, when the table is sorted, then the one
    /// that scored more leads.
    #[test]
    fn a_tie_on_goal_difference_goes_to_the_goals_scored() {
        let table = vec![entry("fewer", 1, 2, 1), entry("more", 1, 5, 4)];
        assert_eq!(order_of(table), ["more", "fewer"]);
    }

    /// Given clubs level on everything, when the table is sorted, then they keep the order they
    /// came in, whichever that was: no name or id decides it.
    #[test]
    fn clubs_level_on_everything_keep_the_order_they_came_in() {
        let level = |team| entry(team, 1, 2, 1);
        assert_eq!(
            order_of(vec![level("b"), level("c"), level("a")]),
            ["b", "c", "a"]
        );
        assert_eq!(
            order_of(vec![level("a"), level("b"), level("c")]),
            ["a", "b", "c"]
        );
    }

    /// Given a table with a leader, a tie on points and two clubs level on everything, when it is
    /// read without being copied, then its rows are in the order the sorted copy has.
    #[test]
    fn the_borrowed_table_is_in_the_order_of_the_sorted_one() {
        let table = vec![
            entry("level_b", 1, 1, 0),
            entry("level_a", 1, 1, 0),
            entry("better", 1, 4, 1),
            entry("leader", 2, 1, 0),
        ];

        let borrowed: Vec<_> = standings_in_order(&table)
            .into_iter()
            .map(|entry| entry.team_id.clone())
            .collect();

        assert_eq!(borrowed, ["leader", "better", "level_b", "level_a"]);
        assert_eq!(borrowed, order_of(table));
    }

    /// Given a league and a group stored out of order, when its tables are put in order, then both
    /// are.
    #[test]
    fn a_league_put_in_order_has_its_groups_in_order_too() {
        let league = League {
            standings: vec![entry("second", 1, 1, 0), entry("first", 2, 1, 0)],
            groups: vec![GroupState {
                standings: vec![entry("runner_up", 1, 1, 0), entry("winner", 2, 1, 0)],
                ..Default::default()
            }],
            ..Default::default()
        };

        let league = league.with_tables_in_order();

        assert_eq!(league.standings[0].team_id, "first");
        assert_eq!(league.groups[0].standings[0].team_id, "winner");
    }
}

#[cfg(test)]
mod postponement_tests {
    use super::*;
    use serde_json::json;

    /// Given a fixture saved before postponements existed, when it is loaded, then it has none.
    #[test]
    fn a_fixture_saved_before_postponements_loads_without_one() {
        let fixture: Fixture = serde_json::from_value(json!({
            "id": "f1", "competition_id": "c1", "matchday": 3, "date": "2033-03-01",
            "home_team_id": "a", "away_team_id": "b", "competition": "League",
            "status": "Scheduled", "result": null
        }))
        .unwrap();
        assert_eq!(fixture.postponement, None);
    }

    /// Given a postponed fixture, when serialized and loaded, then the original date and reason survive.
    #[test]
    fn a_postponement_round_trips_with_its_original_date_and_reason() {
        let fixture = Fixture {
            postponement: Some(Postponement {
                original_date: "2033-03-01".into(),
                reason: RescheduleReason::CupTie,
            }),
            ..Default::default()
        };
        let loaded: Fixture =
            serde_json::from_value(serde_json::to_value(&fixture).unwrap()).unwrap();
        assert_eq!(loaded.postponement, fixture.postponement);
    }

    /// Given a reason without an original date, when loaded, then it is rejected: the two travel together.
    #[test]
    fn a_reason_without_an_original_date_is_rejected() {
        let loaded = serde_json::from_value::<Fixture>(json!({
            "postponement": { "reason": "CupTie" }
        }));
        assert!(loaded.is_err());
    }
}

#[cfg(test)]
mod competition_logo_tests {
    use super::*;
    use serde_json::json;

    /// Given a competition saved before logos were stored
    /// When it is loaded and serialised again
    /// Then it has no logo and the old key set is unchanged: the field stays absent, not null.
    #[test]
    fn a_save_without_a_competition_logo_keeps_loading() {
        let loaded: League = serde_json::from_value(json!({
            "id": "eng-d1",
            "name": "First Division",
            "participant_ids": ["a", "b"],
        }))
        .expect("an old save loads");

        assert_eq!(loaded.logo, None);
        let serialised = serde_json::to_value(&loaded).unwrap();
        assert!(serialised.get("logo").is_none());
    }
}
