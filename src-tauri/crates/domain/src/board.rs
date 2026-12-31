//! What the board remembers between days: who managed which club and when (stints), the forecasts
//! of each club's season, and the mandate the board judges it against.
//!
//! Data only. The rules that open a stint, issue a forecast or read either live in `ofm_core`.
//! Every field is `#[serde(default)]`, so a save written before a field existed still loads.
//! Persistence is the `game_meta.board_json` column, not Game JSON.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// The board state of one career.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BoardState {
    /// How many adoption steps of `ofm_core::board_state` this save has been through. A save from
    /// before the board existed has 0; a new game starts at the current step.
    #[serde(default)]
    pub adoption_version: u32,
    /// The id the next [`Stint`] takes. Ids are never reused, so a stint is told apart from
    /// another spell of the same manager at the same club.
    #[serde(default = "first_stint_id")]
    pub next_stint_id: u64,
    #[serde(default)]
    pub stints: Vec<Stint>,
    #[serde(default)]
    pub forecasts: Vec<ClubEditionForecast>,
    #[serde(default)]
    pub mandates: Vec<SeasonMandate>,
    /// The day from which this save's cash journal is known to hold what its clubs earn. None for
    /// a career whose journal has held it since the career began; a save made before this was
    /// recorded takes the day it is first loaded (`board_state::adopt`).
    #[serde(default)]
    pub income_history_from: Option<String>,
    /// For each club, the league season whose end last set its wage budget.
    #[serde(default)]
    pub wage_budgets_judged: BTreeMap<String, u32>,
}

fn first_stint_id() -> u64 {
    1
}

impl Default for BoardState {
    fn default() -> Self {
        Self {
            adoption_version: 0,
            next_stint_id: first_stint_id(),
            stints: Vec::new(),
            forecasts: Vec::new(),
            mandates: Vec::new(),
            income_history_from: None,
            wage_budgets_judged: BTreeMap::new(),
        }
    }
}

/// One spell of one manager in charge of one club, from appointment to departure.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Stint {
    #[serde(default)]
    pub id: u64,
    #[serde(default)]
    pub manager_id: String,
    #[serde(default)]
    pub club_id: String,
    /// `YYYY-MM-DD`.
    #[serde(default)]
    pub started_on: String,
    /// `YYYY-MM-DD`. None while the manager is still in charge.
    #[serde(default)]
    pub ended_on: Option<String>,
    /// Satisfaction the board's finance charges have cost this stint this season, board support
    /// included; it stops at the season's cap and opens again at the rollover.
    #[serde(default)]
    pub finance_used: u32,
    /// `YYYY-MM-DD` of the last weekly finance charge, so one day is never charged twice.
    #[serde(default)]
    pub finance_last_applied: Option<String>,
    /// Opened in the day's tail, after that day's matches were played (an AI appointment): the
    /// stint answers for its club's fixtures from the next day. A user takes a job before the
    /// day's matches, and a save from before this field reads false, as it always did.
    #[serde(default)]
    pub opened_after_the_days_matches: bool,
    /// League matches the stint has been judged on, which the board's dismissal grace counts
    /// (#1513). `None` for a spell already under way when the board began counting (a save from
    /// before the count, or a spell that began before the career's world was built): such a stint
    /// is past its grace.
    #[serde(default)]
    pub league_matches_judged: Option<u32>,
    /// The board's season reviews of this stint, one per league edition it answered for, written
    /// on the day the edition completed (#1514). One review per edition: a repeat pass or a
    /// reload finds it here and changes nothing.
    #[serde(default)]
    pub reviews: Vec<EditionReview>,
    /// What has moved the board since it was last satisfied, by cause (#1512): the board's warning
    /// letters name the cause from it. A save from before it reads an empty record, and the next
    /// warning names results, as the letters always did.
    #[serde(default)]
    pub pressure: BoardPressure,
}

/// Satisfaction the board moved by since it was last satisfied, cause by cause: signed sums, a
/// fall negative. Kept for the stint's board, cleared whenever the board is satisfied again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct BoardPressure {
    /// League matches judged against their expected points.
    #[serde(default)]
    pub results: i32,
    /// The weekly finance charges and board support.
    #[serde(default)]
    pub finance: i32,
    /// The season reviews of league editions against their mandates.
    #[serde(default)]
    pub review: i32,
    /// The rollover's drift back toward the middle.
    #[serde(default)]
    pub drift: i32,
}

/// What moved a board's satisfaction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PressureCause {
    Results,
    Finance,
    Review,
    Drift,
}

impl BoardPressure {
    /// Adds `change` under `cause`.
    pub fn add(&mut self, cause: PressureCause, change: i32) {
        let sum = match cause {
            PressureCause::Results => &mut self.results,
            PressureCause::Finance => &mut self.finance,
            PressureCause::Review => &mut self.review,
            PressureCause::Drift => &mut self.drift,
        };
        *sum = sum.saturating_add(change);
    }
}

/// The board's review of a stint's league edition against its mandate (#1514).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct EditionReview {
    #[serde(default)]
    pub competition_id: String,
    #[serde(default)]
    pub season: u32,
    #[serde(default)]
    pub verdict: ReviewVerdict,
    /// League points short of the mandate's floor; 0 when the mandate was met.
    #[serde(default)]
    pub points_short: u32,
    /// What the review moved the board's satisfaction by.
    #[serde(default)]
    pub change: i32,
    /// `YYYY-MM-DD`.
    #[serde(default)]
    pub reviewed_on: String,
}

/// How a season measured up to its mandate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ReviewVerdict {
    /// The place or the points were reached.
    #[default]
    Met,
    /// The place was missed by one or two, the club still clear of the drop: neither praised nor
    /// held against the manager.
    NearMiss,
    /// Missed by more, or a points-only mandate's points not reached.
    Missed,
}

/// What a board asks of its club's league season: a finishing place or a points total, either of
/// which meets it (#1510).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct SeasonMandate {
    #[serde(default)]
    pub club_id: String,
    #[serde(default)]
    pub competition_id: String,
    #[serde(default)]
    pub season: u32,
    #[serde(default)]
    pub kind: MandateKind,
    /// The stint a [`MandateKind::Remaining`] contract was issued to; `None` for the club's
    /// mandate for the whole edition, which binds whoever is in charge from its first match.
    #[serde(default)]
    pub stint_id: Option<u64>,
    /// `YYYY-MM-DD`.
    #[serde(default)]
    pub issued_on: String,
    /// The version of the per-match model the request was worked out with.
    #[serde(default)]
    pub model_version: u32,
    /// The highest place that meets the mandate; `None` for a contract that asks for points only.
    #[serde(default)]
    pub position_target: Option<u32>,
    /// The league points that meet the mandate, whatever the table says.
    #[serde(default)]
    pub points_floor: u32,
    /// The league matches the mandate covers.
    #[serde(default)]
    pub games: u32,
    /// The points the board asks for: the forecast, last season's form carried over, and its
    /// ambition. The floor sits a tolerance under it.
    #[serde(default)]
    pub requested_points: f64,
    /// The wins the board would like to see: a milestone, never a sanction.
    #[serde(default)]
    pub expected_wins: u32,
    /// The board's ambition, factor by factor, in league points over the matches covered.
    #[serde(default)]
    pub ambition: Vec<AmbitionContribution>,
    /// The rest of what the request was built from, over the matches covered, as it was at issue:
    /// the board's explanation reads it, so it adds up to what was asked. `None` for a mandate
    /// issued before it was kept (#1512).
    #[serde(default)]
    pub request_basis: Option<RequestBasis>,
}

/// What a mandate's request was built from, as it was when the mandate was issued, over the
/// matches covered. Kept whole on the mandate because the forecast it came from can be rescored
/// later. With the mandate's ambition its parts add up to the request.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
pub struct RequestBasis {
    /// The club's Club OVR rank in the edition, 1 the strongest.
    #[serde(default)]
    pub ovr_rank: u32,
    /// Rated clubs in the edition.
    #[serde(default)]
    pub clubs: u32,
    /// The league points the squad's Club OVR is worth over those matches.
    #[serde(default)]
    pub squad_points: f64,
    /// Last season's points beyond, or short of, the rating, carried over to those matches.
    #[serde(default)]
    pub form_points: f64,
    /// What holding the request within what those matches can give took off it (negative) or
    /// added (positive, up from below zero); 0 when it was not held.
    #[serde(default)]
    pub season_limit_points: f64,
}

/// Which league matches a mandate covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum MandateKind {
    /// The whole edition, issued before its first match to every rated club.
    #[default]
    FullEdition,
    /// The matches left when a manager took over mid-edition: points only, so a newcomer never
    /// answers for a table they inherited.
    Remaining,
}

/// One reason a board asks for more, or less, than the forecast.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum AmbitionFactor {
    /// Finished above, or below, where its squad ranks, over the last three league seasons.
    RecentFinishes,
    /// League titles in the last five seasons.
    Honours,
    /// Transfer budget against the wage bill.
    Resources,
    /// The coaching staff's rating.
    Staff,
    /// The club's stature. Only ever asks for more. The default: an entry saved without its
    /// factor is read as stature, and with no points it asks for nothing.
    #[default]
    Reputation,
}

/// What one ambition factor adds to, or takes from, a request.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct AmbitionContribution {
    #[serde(default)]
    pub factor: AmbitionFactor,
    #[serde(default)]
    pub points: f64,
}

/// How a league's matches are settled in a career, which decides the per-match model a forecast
/// of that league is scored with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Settlement {
    /// Played by the match engine, as every club match is.
    MatchEngine,
    /// Settled by scoreline alone: a fixture missed before the career or stranded in the past. Until
    /// 0.4.0 also every match of a league the player did not follow, which old saves still record.
    Scoreline,
}

/// What the club's Club OVR says its league points should be in one edition of one competition,
/// issued once per edition and closed with the actual result when the edition ends.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct ClubEditionForecast {
    #[serde(default)]
    pub club_id: String,
    #[serde(default)]
    pub competition_id: String,
    #[serde(default)]
    pub season: u32,
    /// The version of the per-match model the points were computed with.
    #[serde(default)]
    pub model_version: u32,
    /// `YYYY-MM-DD`.
    #[serde(default)]
    pub issued_on: String,
    #[serde(default)]
    pub club_ovr: f64,
    /// 1 is the strongest rated club of the edition.
    #[serde(default)]
    pub ovr_rank: u32,
    /// Rated clubs in the edition.
    #[serde(default)]
    pub clubs: u32,
    /// The club's league fixtures in the edition.
    #[serde(default)]
    pub games: u32,
    #[serde(default)]
    pub ovr_points: f64,
    /// What the club did beyond its rating the season before, carried forward.
    #[serde(default)]
    pub residual_points: f64,
    /// Issued after the edition had started, so the rating saw a season already in progress.
    #[serde(default)]
    pub partial: bool,
    /// Filled when the edition closes.
    #[serde(default)]
    pub actual_points: Option<u32>,
    #[serde(default)]
    pub actual_games: Option<u32>,
    /// How the league's matches were settled when `ovr_points` was last scored. A league that
    /// changes settlement mid-edition (the user takes a job there) is scored again. `None` on a
    /// forecast saved before this was recorded, which is scored again too: no default could say
    /// which model it was scored with.
    #[serde(default)]
    pub settlement: Option<Settlement>,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Given an ambition entry saved without its fields, and one with its factor only
    /// When each is read back
    /// Then a missing factor reads as stature and missing points as nothing, so the board state
    ///      around it still loads
    #[test]
    fn an_ambition_entry_missing_its_fields_reads_as_stature_worth_nothing() {
        let entry: AmbitionContribution = serde_json::from_str("{}").unwrap();
        assert_eq!(entry.factor, AmbitionFactor::Reputation);
        assert_eq!(entry.points, 0.0);

        let entry: AmbitionContribution = serde_json::from_str(r#"{"factor":"Staff"}"#).unwrap();
        assert_eq!(entry.factor, AmbitionFactor::Staff);
        assert_eq!(entry.points, 0.0);
    }

    /// Given a stint saved before the board kept its pressure record
    /// When it is read back
    /// Then its record is empty, so the next warning names results as the letters always did
    #[test]
    fn a_stint_saved_before_the_pressure_record_reads_an_empty_one() {
        let stint: Stint = serde_json::from_str(r#"{"id":4,"club_id":"c1"}"#).unwrap();

        assert_eq!(stint.pressure, BoardPressure::default());
    }

    /// Given an empty record
    /// When each cause adds a change, results twice
    /// Then each sum holds its own cause's changes
    #[test]
    fn each_cause_adds_to_its_own_sum() {
        let mut pressure = BoardPressure::default();
        pressure.add(PressureCause::Results, -3);
        pressure.add(PressureCause::Results, 1);
        pressure.add(PressureCause::Finance, -4);
        pressure.add(PressureCause::Review, -7);
        pressure.add(PressureCause::Drift, 5);

        assert_eq!(
            pressure,
            BoardPressure {
                results: -2,
                finance: -4,
                review: -7,
                drift: 5,
            }
        );
    }

    /// Given an empty JSON object, as a save from before the board stores it
    /// When it is read as a board state
    /// Then it is the default, and the first stint will take id 1
    #[test]
    fn an_empty_board_json_reads_as_the_default_state() {
        let state: BoardState = serde_json::from_str("{}").unwrap();

        assert_eq!(state, BoardState::default());
        assert_eq!(state.next_stint_id, 1);
        assert_eq!(state.adoption_version, 0);
        assert!(state.stints.is_empty() && state.forecasts.is_empty());
    }

    /// Given a board state with a closed stint and a closed forecast, none of it default
    /// When it is written to JSON and read back
    /// Then every field comes back as it was
    #[test]
    fn a_board_state_survives_a_json_round_trip() {
        let state = BoardState {
            adoption_version: 1,
            income_history_from: Some("2027-05-24".into()),
            wage_budgets_judged: [("c1".to_string(), 2026)].into(),
            next_stint_id: 9,
            stints: vec![Stint {
                id: 8,
                manager_id: "m1".into(),
                club_id: "c1".into(),
                started_on: "2026-07-01".into(),
                ended_on: Some("2027-03-02".into()),
                finance_used: 2,
                finance_last_applied: Some("2026-12-01".into()),
                // Non-default, so the round trip proves the field is stored.
                opened_after_the_days_matches: true,
                league_matches_judged: Some(14),
                reviews: vec![EditionReview {
                    competition_id: "league-1".into(),
                    season: 2026,
                    verdict: ReviewVerdict::Missed,
                    points_short: 4,
                    change: -6,
                    reviewed_on: "2027-05-20".into(),
                }],
                pressure: BoardPressure {
                    results: -9,
                    finance: -6,
                    review: 3,
                    drift: 2,
                },
            }],
            forecasts: vec![ClubEditionForecast {
                club_id: "c1".into(),
                competition_id: "league-1".into(),
                season: 2026,
                model_version: 1,
                issued_on: "2026-07-01".into(),
                club_ovr: 71.25,
                ovr_rank: 3,
                clubs: 20,
                games: 38,
                ovr_points: 61.5,
                residual_points: -2.75,
                partial: true,
                actual_points: Some(58),
                actual_games: Some(38),
                settlement: Some(Settlement::Scoreline),
            }],
            mandates: vec![SeasonMandate {
                club_id: "c1".into(),
                competition_id: "league-1".into(),
                season: 2026,
                kind: MandateKind::Remaining,
                stint_id: Some(8),
                issued_on: "2027-01-04".into(),
                model_version: 2,
                position_target: None,
                points_floor: 21,
                games: 15,
                requested_points: 24.5,
                expected_wins: 6,
                ambition: vec![AmbitionContribution {
                    factor: AmbitionFactor::Honours,
                    points: 0.75,
                }],
                request_basis: Some(RequestBasis {
                    ovr_rank: 3,
                    clubs: 18,
                    squad_points: 22.25,
                    form_points: 1.5,
                    season_limit_points: -0.25,
                }),
            }],
        };

        let json = serde_json::to_string(&state).unwrap();
        let back: BoardState = serde_json::from_str(&json).unwrap();

        assert_eq!(back, state);
    }

    /// Given a mandate saved before the board kept what its request was built from
    /// When it is read back
    /// Then it has no request basis, and the rest of it reads as saved
    #[test]
    fn a_mandate_saved_without_its_request_basis_reads_as_none() {
        let json = r#"{"mandates":[{"club_id":"c1","competition_id":"league-1","season":2026,
            "kind":"Remaining","stint_id":8,"games":15,"requested_points":24.5}]}"#;

        let state: BoardState = serde_json::from_str(json).unwrap();

        let mandate = &state.mandates[0];
        assert_eq!(mandate.request_basis, None);
        assert_eq!((mandate.games, mandate.requested_points), (15, 24.5));
    }

    /// Given a forecast saved before the board recorded how its league was settled
    /// When it is read back
    /// Then its settlement is unrecorded, and the rest of it reads as saved
    #[test]
    fn a_forecast_saved_without_a_settlement_reads_as_unrecorded() {
        let json = r#"{"forecasts":[{"club_id":"c1","competition_id":"league-1","season":2026,
            "model_version":1,"ovr_points":61.5}]}"#;

        let state: BoardState = serde_json::from_str(json).unwrap();

        let forecast = &state.forecasts[0];
        assert_eq!(forecast.settlement, None);
        assert_eq!(
            (
                forecast.club_id.as_str(),
                forecast.model_version,
                forecast.ovr_points
            ),
            ("c1", 1, 61.5)
        );
    }
}
