use crate::league::FixtureCompetition;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct StatsState {
    pub player_matches: Vec<PlayerMatchStatsRecord>,
    pub team_matches: Vec<TeamMatchStatsRecord>,
}

impl StatsState {
    pub fn from_records(
        player_matches: Vec<PlayerMatchStatsRecord>,
        team_matches: Vec<TeamMatchStatsRecord>,
    ) -> Self {
        Self {
            player_matches,
            team_matches,
        }
    }

    pub fn append(&mut self, other: StatsState) {
        self.player_matches.extend(other.player_matches);
        self.team_matches.extend(other.team_matches);
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PlayerMatchStatsRecord {
    pub fixture_id: String,
    pub season: u32,
    pub matchday: u32,
    pub date: String,
    pub competition: FixtureCompetition,
    pub player_id: String,
    pub team_id: String,
    pub opponent_team_id: String,
    pub home_team_id: String,
    pub away_team_id: String,
    pub home_goals: u8,
    pub away_goals: u8,
    pub minutes_played: u8,
    pub goals: u8,
    pub assists: u8,
    pub shots: u8,
    pub shots_on_target: u8,
    pub passes_completed: u8,
    pub passes_attempted: u8,
    pub tackles_won: u8,
    pub interceptions: u8,
    pub fouls_committed: u8,
    pub yellow_cards: u8,
    pub red_cards: u8,
    pub rating: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TeamMatchStatsRecord {
    pub fixture_id: String,
    pub season: u32,
    pub matchday: u32,
    pub date: String,
    pub competition: FixtureCompetition,
    pub team_id: String,
    pub opponent_team_id: String,
    pub home_team_id: String,
    pub away_team_id: String,
    pub goals_for: u8,
    pub goals_against: u8,
    pub possession_pct: u8,
    pub shots: u16,
    pub shots_on_target: u16,
    pub passes_completed: u16,
    pub passes_attempted: u16,
    pub tackles_won: u16,
    pub interceptions: u16,
    pub fouls_committed: u16,
    pub yellow_cards: u8,
    pub red_cards: u8,
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAYER: &str = concat!(
        r#"{"fixture_id":"final","season":2030,"matchday":7,"date":"2030-06-01","competition":"Cup","#,
        r#""player_id":"keeper","team_id":"red","opponent_team_id":"blue","home_team_id":"red","#,
        r#""away_team_id":"blue","home_goals":3,"away_goals":1,"minutes_played":87,"goals":0,"#,
        r#""assists":1,"shots":2,"shots_on_target":1,"passes_completed":29,"passes_attempted":43,"#,
        r#""tackles_won":4,"interceptions":5,"fouls_committed":6,"yellow_cards":2,"red_cards":1,"rating":7.25}"#
    );
    const TEAM: &str = concat!(
        r#"{"fixture_id":"final","season":2030,"matchday":7,"date":"2030-06-01","competition":"Cup","#,
        r#""team_id":"blue","opponent_team_id":"red","home_team_id":"red","away_team_id":"blue","#,
        r#""goals_for":1,"goals_against":3,"possession_pct":41,"shots":18,"shots_on_target":9,"#,
        r#""passes_completed":423,"passes_attempted":588,"tackles_won":12,"interceptions":13,"#,
        r#""fouls_committed":14,"yellow_cards":3,"red_cards":0}"#
    );

    fn player() -> PlayerMatchStatsRecord {
        serde_json::from_str(PLAYER).unwrap()
    }

    fn team() -> TeamMatchStatsRecord {
        serde_json::from_str(TEAM).unwrap()
    }

    /// Given both kinds of record, when exported, then the old JSON bytes stay in field order.
    #[test]
    fn world_exports_keep_the_original_history_bytes() {
        let stats = StatsState::from_records(vec![player()], vec![team()]);
        let expected = format!(r#"{{"player_matches":[{PLAYER}],"team_matches":[{TEAM}]}}"#);
        assert_eq!(serde_json::to_string(&stats).unwrap(), expected);
    }

    /// Given an old world without team records, when read, then its player survives and teams default to empty.
    #[test]
    fn an_old_world_can_omit_the_team_history() {
        let json = format!(r#"{{"player_matches":[{PLAYER}]}}"#);
        let stats: StatsState = serde_json::from_str(&json).unwrap();
        assert_eq!(stats.player_matches, vec![player()]);
        assert!(stats.team_matches.is_empty());
    }

    /// Given rows differing only in day or score, when read, then both lists keep each original row in order.
    #[test]
    fn records_that_disagree_about_one_fixture_keep_their_own_facts() {
        let mut later = player();
        later.matchday = 8;
        let mut guest = player();
        guest.team_id = "guest".into();
        guest.opponent_team_id = "guest".into();
        let mut higher = team();
        higher.goals_against = 5;
        let players = vec![later, player(), guest, player()];
        let teams = vec![team(), higher, team()];
        let stats = StatsState::from_records(players.clone(), teams.clone());
        assert_eq!(stats.player_matches, players);
        assert_eq!(stats.team_matches, teams);
    }

    /// Given histories with overlapping names, when merged, then each list matches consecutive recording.
    #[test]
    fn appending_histories_preserves_both_record_orders() {
        let mut next = player();
        next.fixture_id = "earlier".into();
        next.player_id = "striker".into();
        let mut club = team();
        club.fixture_id = next.fixture_id.clone();
        club.goals_for = 6;
        let mut stats = StatsState::from_records(vec![player()], vec![team()]);
        stats.append(StatsState::from_records(
            vec![next.clone(), player()],
            vec![club.clone()],
        ));
        let expected = StatsState::from_records(vec![player(), next, player()], vec![team(), club]);
        assert_eq!(stats.player_matches, expected.player_matches);
        assert_eq!(stats.team_matches, expected.team_matches);
    }
}
