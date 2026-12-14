//! What the board remembers between days: who managed which club and when (stints), and the
//! shadow forecasts the board will judge each club's season against.
//!
//! Data only. The rules that open a stint, issue a forecast or read either live in `ofm_core`.
//! Every field is `#[serde(default)]`, so a save written before a field existed still loads.
//! Persistence is the `game_meta.board_json` column, not Game JSON.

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
    /// League matches the stint has been judged on, which the board's dismissal grace counts
    /// (#1513). `None` for a spell already under way when the board began counting (a save from
    /// before the count, or a spell that began before the career's world was built): such a stint
    /// is past its grace.
    #[serde(default)]
    pub league_matches_judged: Option<u32>,
}

/// How a league's matches are settled in a career, which decides the per-match model a forecast
/// of that league is scored with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Settlement {
    /// Played by the match engine: a competition in the career's active scope.
    MatchEngine,
    /// Settled by scoreline alone: a dormant competition, outside the active scope.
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
            next_stint_id: 9,
            stints: vec![Stint {
                id: 8,
                manager_id: "m1".into(),
                club_id: "c1".into(),
                started_on: "2026-07-01".into(),
                ended_on: Some("2027-03-02".into()),
                finance_used: 2,
                finance_last_applied: Some("2026-12-01".into()),
                league_matches_judged: Some(14),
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
        };

        let json = serde_json::to_string(&state).unwrap();
        let back: BoardState = serde_json::from_str(&json).unwrap();

        assert_eq!(back, state);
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
