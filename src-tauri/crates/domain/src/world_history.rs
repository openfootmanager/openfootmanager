use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use ts_rs::TS;

use crate::player::{PlayerSeasonStats, Position};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, TS)]
pub struct WorldHistoryArchive {
    #[serde(default)]
    pub rivalries: Vec<WorldRivalry>,
    /// Season, champion and runner-up of each generated rivalry until the first club is chosen.
    /// A season that reopens may have strengthened an older rivalry.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(skip)]
    pub generated_rivalry_finishes: Vec<(u32, String, String)>,
    #[serde(default)]
    pub season_awards: Vec<HistoricalSeasonAwardsRecord>,
    #[serde(default)]
    pub world_cup_champions: Vec<WorldCupChampionRecord>,
    /// FIFA-style national-team ranking points, updated after every
    /// international match. Drives World Cup draw pots and qualifying seeding.
    #[serde(default)]
    pub national_team_ranking: Vec<NationRankingRecord>,
    /// Confirmed World Cup hosts by year (real history plus those the game has
    /// awarded). The host auto-qualifies and is seeded into Pot 1.
    #[serde(default)]
    pub world_cup_hosts: Vec<WorldCupHostRecord>,
    /// Players who left the game while a league they had played in was still going, kept only
    /// until that league's awards are recorded.
    #[serde(default)]
    pub departed_contenders: Vec<DepartedContender>,
    /// The first season of a generated past the clubs' managers have not been given yet. Set when
    /// the world is built, taken when a career begins in it; `None` in a save from before it, whose
    /// managers have theirs. No screen reads it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(skip)]
    pub managers_owed_from: Option<u32>,
    /// The ids of the managers the world gave its clubs when it was built, until a career begins in
    /// it. What an author wrote about his own managers is never changed; these have no more behind
    /// them than the world says. No screen reads it.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    #[ts(skip)]
    pub managers_seated_by_the_world: BTreeSet<String>,
    /// The ids of the players who came with a career when the world was given its past, until a
    /// career begins in it. Only the others have their seasons of that past on record. No screen
    /// reads it.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    #[ts(skip)]
    pub players_with_an_authored_career: BTreeSet<String>,
    /// The first of the seasons before the career that were played when the world was built, and so
    /// the first any player has on record, unless an author wrote of an earlier one. It stays as it
    /// is for the whole career. `None` in a world without a past and in a save from before it was
    /// kept. Screens read what it means for a player from `ofm_core::player_career`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(skip)]
    pub first_played_season: Option<u32>,
}

/// What one league's awards need of a player who is no longer in the game when it ends.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
pub struct DepartedContender {
    pub competition_id: String,
    pub player_id: String,
    pub player_name: String,
    pub date_of_birth: String,
    pub position: Position,
    /// The club he was playing for when he left.
    pub team_id: Option<String>,
    /// The clubs he had moved from before that, the latest first.
    pub former_team_ids: Vec<String>,
    /// His matches in this league alone.
    pub stats: PlayerSeasonStats,
    /// The league's season those were in.
    pub season: u32,
    /// The date he left, YYYY-MM-DD.
    pub left_on: String,
    /// How many of the players still in the game come before him in the roster. Two level on an
    /// award other than those for goals and assists are separated by that order, which leaving must
    /// not change.
    pub players_ahead: u32,
}

/// The host nation awarded a future World Cup.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
pub struct WorldCupHostRecord {
    pub year: u32,
    pub nation_code: String,
    pub nation_name: String,
}

/// One nation's place in the world ranking.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
pub struct NationRankingRecord {
    pub nation_code: String,
    pub points: f64,
}

/// A nation crowned at a World Cup — the game world's highest honour.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
pub struct WorldCupChampionRecord {
    pub year: u32,
    pub nation_code: String,
    pub nation_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
pub struct WorldRivalry {
    pub team_a_id: String,
    pub team_b_id: String,
    pub intensity: u8,
    #[serde(default)]
    pub started_season: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
pub struct HistoricalSeasonAwardsRecord {
    pub season: u32,
    /// The league whose awards these are. `None` for awards across the whole world: those a save
    /// from before the past was played was given, an author's, and a record from before the league
    /// was kept.
    #[serde(default)]
    pub competition_id: Option<String>,
    #[serde(default)]
    pub golden_boot: Option<HistoricalPlayerAwardWinner>,
    #[serde(default)]
    pub assist_king: Option<HistoricalPlayerAwardWinner>,
    #[serde(default)]
    pub player_of_year: Option<HistoricalPlayerAwardWinner>,
    #[serde(default)]
    pub clean_sheet_king: Option<HistoricalPlayerAwardWinner>,
    #[serde(default)]
    pub most_appearances: Option<HistoricalPlayerAwardWinner>,
    #[serde(default)]
    pub young_player: Option<HistoricalPlayerAwardWinner>,
    #[serde(default)]
    pub manager_of_season: Option<HistoricalManagerAwardWinner>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
pub struct HistoricalPlayerAwardWinner {
    pub player_id: String,
    pub player_name: String,
    pub team_id: String,
    pub team_name: String,
    pub value: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
pub struct HistoricalManagerAwardWinner {
    pub manager_id: String,
    pub manager_name: String,
    pub team_id: String,
    pub team_name: String,
    pub value: f64,
    #[serde(default)]
    pub win_rate: Option<f64>,
}

impl WorldHistoryArchive {
    pub fn upsert_rivalry(
        &mut self,
        team_a_id: impl Into<String>,
        team_b_id: impl Into<String>,
        intensity: u8,
        started_season: Option<u32>,
    ) {
        let Some(rivalry) = WorldRivalry::new(
            team_a_id.into(),
            team_b_id.into(),
            intensity,
            started_season,
        ) else {
            return;
        };

        if let Some(existing) = self.rivalries.iter_mut().find(|existing| {
            existing.team_a_id == rivalry.team_a_id && existing.team_b_id == rivalry.team_b_id
        }) {
            *existing = rivalry;
        } else {
            self.rivalries.push(rivalry);
        }

        self.rivalries.sort_by(|left, right| {
            left.team_a_id
                .cmp(&right.team_a_id)
                .then_with(|| left.team_b_id.cmp(&right.team_b_id))
        });
    }

    /// Keeps one record per league and season, the latest season first and a season's leagues by id.
    pub fn record_season_awards(&mut self, record: HistoricalSeasonAwardsRecord) {
        if let Some(existing) = self.season_awards.iter_mut().find(|existing| {
            existing.season == record.season && existing.competition_id == record.competition_id
        }) {
            *existing = record;
        } else {
            self.season_awards.push(record);
        }

        self.season_awards.sort_by(|left, right| {
            right
                .season
                .cmp(&left.season)
                .then_with(|| left.competition_id.cmp(&right.competition_id))
        });
    }

    /// The awards of one league's season, or `None` when that season has none recorded. A record of
    /// the whole world's awards is not that league's, so it never answers for one.
    pub fn league_season_awards(
        &self,
        competition_id: &str,
        season: u32,
    ) -> Option<&HistoricalSeasonAwardsRecord> {
        self.season_awards.iter().find(|record| {
            record.season == season && record.competition_id.as_deref() == Some(competition_id)
        })
    }

    pub fn record_world_cup_champion(&mut self, record: WorldCupChampionRecord) {
        if let Some(existing) = self
            .world_cup_champions
            .iter_mut()
            .find(|existing| existing.year == record.year)
        {
            *existing = record;
        } else {
            self.world_cup_champions.push(record);
        }

        self.world_cup_champions
            .sort_by_key(|entry| std::cmp::Reverse(entry.year));
    }

    /// Current ranking points for a nation, if it has been ranked.
    pub fn ranking_points(&self, nation_code: &str) -> Option<f64> {
        self.national_team_ranking
            .iter()
            .find(|record| record.nation_code == nation_code)
            .map(|record| record.points)
    }

    /// Set a nation's ranking points (insert or replace).
    pub fn set_ranking_points(&mut self, nation_code: &str, points: f64) {
        if let Some(record) = self
            .national_team_ranking
            .iter_mut()
            .find(|record| record.nation_code == nation_code)
        {
            record.points = points;
        } else {
            self.national_team_ranking.push(NationRankingRecord {
                nation_code: nation_code.to_string(),
                points,
            });
        }
    }

    /// Seed a nation's ranking only if it has none yet (e.g. from squad
    /// strength when a World Cup is first scheduled).
    pub fn seed_ranking(&mut self, nation_code: &str, points: f64) {
        if self.ranking_points(nation_code).is_none() {
            self.set_ranking_points(nation_code, points);
        }
    }

    /// Update both nations' ranking points from one international result with a
    /// zero-sum Elo step. A knockout decided on penalties counts as a draw for
    /// ranking purposes (as in the real FIFA ranking). Unranked nations start
    /// from a neutral base.
    pub fn apply_national_result(
        &mut self,
        home_code: &str,
        away_code: &str,
        home_goals: u8,
        away_goals: u8,
        decided_on_penalties: bool,
    ) {
        const BASE: f64 = 1000.0;
        const K: f64 = 30.0;
        if home_code.is_empty() || away_code.is_empty() || home_code == away_code {
            return;
        }
        let home_points = self.ranking_points(home_code).unwrap_or(BASE);
        let away_points = self.ranking_points(away_code).unwrap_or(BASE);
        let expected_home = 1.0 / (1.0 + 10_f64.powf((away_points - home_points) / 400.0));
        let actual_home = if decided_on_penalties || home_goals == away_goals {
            0.5
        } else if home_goals > away_goals {
            1.0
        } else {
            0.0
        };
        let margin =
            1.0 + ((f64::from(home_goals) - f64::from(away_goals)).abs() - 1.0).max(0.0) * 0.2;
        let delta = K * margin * (actual_home - expected_home);
        self.set_ranking_points(home_code, home_points + delta);
        self.set_ranking_points(away_code, away_points - delta);
    }

    /// Record (or replace) the host awarded a World Cup year.
    pub fn record_world_cup_host(&mut self, record: WorldCupHostRecord) {
        if let Some(existing) = self
            .world_cup_hosts
            .iter_mut()
            .find(|existing| existing.year == record.year)
        {
            *existing = record;
        } else {
            self.world_cup_hosts.push(record);
        }
        self.world_cup_hosts.sort_by_key(|left| left.year);
    }

    /// The confirmed host nation code for a World Cup year, if any.
    pub fn world_cup_host(&self, year: u32) -> Option<&str> {
        self.world_cup_hosts
            .iter()
            .find(|record| record.year == year)
            .map(|record| record.nation_code.as_str())
    }

    /// Nation codes ordered by ranking points, strongest first.
    pub fn ranked_nation_codes(&self) -> Vec<String> {
        let mut ranked = self.national_team_ranking.clone();
        ranked.sort_by(|left, right| {
            right
                .points
                .partial_cmp(&left.points)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| left.nation_code.cmp(&right.nation_code))
        });
        ranked
            .into_iter()
            .map(|record| record.nation_code)
            .collect()
    }
}

impl WorldRivalry {
    pub fn new(
        team_a_id: String,
        team_b_id: String,
        intensity: u8,
        started_season: Option<u32>,
    ) -> Option<Self> {
        if team_a_id.is_empty() || team_b_id.is_empty() || team_a_id == team_b_id {
            return None;
        }

        let (team_a_id, team_b_id) = if team_a_id <= team_b_id {
            (team_a_id, team_b_id)
        } else {
            (team_b_id, team_a_id)
        };

        Some(Self {
            team_a_id,
            team_b_id,
            intensity: intensity.min(100),
            started_season,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{HistoricalPlayerAwardWinner, HistoricalSeasonAwardsRecord, WorldHistoryArchive};
    use std::collections::BTreeSet;

    /// Given an older award without a rate, when loaded, then it stays unknown.
    #[test]
    fn a_missing_historical_rate_stays_unknown() {
        let winner: super::HistoricalManagerAwardWinner = serde_json::from_value(serde_json::json!({
            "manager_id":"m", "manager_name":"Alex", "team_id":"a", "team_name":"Alpha", "value":12
        })).unwrap();
        assert_eq!(winner.win_rate, None);
    }

    #[test]
    fn world_history_archive_deserializes_missing_fields_to_empty_vectors() {
        let archive: WorldHistoryArchive = serde_json::from_str("{}").unwrap();

        assert!(archive.rivalries.is_empty());
        assert!(archive.season_awards.is_empty());
    }

    /// Given a world that seated a manager, still owes its managers a past from 2020 and has a player
    ///       whose career an author wrote and played seasons from 2030, and a save from before any of
    ///       it was kept
    /// When each is loaded
    /// Then the first still knows all four, and the second none
    #[test]
    fn what_a_world_knows_of_its_past_survives_a_save() {
        let world = WorldHistoryArchive {
            managers_owed_from: Some(2020),
            managers_seated_by_the_world: BTreeSet::from(["mgr_alpha".to_string()]),
            players_with_an_authored_career: BTreeSet::from(["striker".to_string()]),
            first_played_season: Some(2030),
            ..Default::default()
        };

        let loaded: WorldHistoryArchive =
            serde_json::from_str(&serde_json::to_string(&world).unwrap()).unwrap();
        let older: WorldHistoryArchive = serde_json::from_str("{}").unwrap();

        assert_eq!(loaded, world);
        assert_eq!(older, WorldHistoryArchive::default());
    }

    #[test]
    fn ranking_rewards_winners_and_seeds_only_when_absent() {
        let mut archive = WorldHistoryArchive::default();
        archive.seed_ranking("BR", 1500.0);
        archive.seed_ranking("BR", 9999.0); // already ranked → no-op
        assert_eq!(archive.ranking_points("BR"), Some(1500.0));

        archive.seed_ranking("AR", 1500.0);
        archive.apply_national_result("BR", "AR", 2, 0, false);
        assert!(archive.ranking_points("BR").unwrap() > 1500.0);
        assert!(archive.ranking_points("AR").unwrap() < 1500.0);
        // Elo is zero-sum.
        let total = archive.ranking_points("BR").unwrap() + archive.ranking_points("AR").unwrap();
        assert!((total - 3000.0).abs() < 1e-6);

        assert_eq!(
            archive.ranked_nation_codes().first().map(String::as_str),
            Some("BR")
        );
    }

    #[test]
    fn penalty_win_counts_as_a_draw_for_ranking() {
        let mut archive = WorldHistoryArchive::default();
        archive.seed_ranking("BR", 1500.0);
        archive.seed_ranking("AR", 1500.0);
        // Equal points + a shootout (treated as a draw) → no movement.
        archive.apply_national_result("BR", "AR", 1, 1, true);
        assert_eq!(archive.ranking_points("BR"), Some(1500.0));
        assert_eq!(archive.ranking_points("AR"), Some(1500.0));
    }

    #[test]
    fn upsert_rivalry_normalizes_pair_and_replaces_existing_entry() {
        let mut archive = WorldHistoryArchive::default();
        archive.upsert_rivalry("team-b", "team-a", 81, Some(2024));
        archive.upsert_rivalry("team-a", "team-b", 95, Some(2026));

        assert_eq!(archive.rivalries.len(), 1);
        assert_eq!(archive.rivalries[0].team_a_id, "team-a");
        assert_eq!(archive.rivalries[0].team_b_id, "team-b");
        assert_eq!(archive.rivalries[0].intensity, 95);
        assert_eq!(archive.rivalries[0].started_season, Some(2026));
    }

    #[test]
    fn record_season_awards_replaces_existing_season_and_keeps_latest_first() {
        let mut archive = WorldHistoryArchive::default();
        archive.record_season_awards(HistoricalSeasonAwardsRecord {
            season: 2025,
            competition_id: None,
            golden_boot: Some(HistoricalPlayerAwardWinner {
                player_id: "player-1".to_string(),
                player_name: "First Winner".to_string(),
                team_id: "team-1".to_string(),
                team_name: "Alpha FC".to_string(),
                value: 20.0,
            }),
            assist_king: None,
            player_of_year: None,
            clean_sheet_king: None,
            most_appearances: None,
            young_player: None,
            manager_of_season: None,
        });
        archive.record_season_awards(HistoricalSeasonAwardsRecord {
            season: 2026,
            competition_id: None,
            golden_boot: None,
            assist_king: None,
            player_of_year: None,
            clean_sheet_king: None,
            most_appearances: None,
            young_player: None,
            manager_of_season: None,
        });
        archive.record_season_awards(HistoricalSeasonAwardsRecord {
            season: 2025,
            competition_id: None,
            golden_boot: Some(HistoricalPlayerAwardWinner {
                player_id: "player-2".to_string(),
                player_name: "Replacement Winner".to_string(),
                team_id: "team-2".to_string(),
                team_name: "Beta FC".to_string(),
                value: 24.0,
            }),
            assist_king: None,
            player_of_year: None,
            clean_sheet_king: None,
            most_appearances: None,
            young_player: None,
            manager_of_season: None,
        });

        assert_eq!(archive.season_awards.len(), 2);
        assert_eq!(archive.season_awards[0].season, 2026);
        assert_eq!(archive.season_awards[1].season, 2025);
        assert_eq!(
            archive.season_awards[1]
                .golden_boot
                .as_ref()
                .map(|winner| winner.player_name.as_str()),
            Some("Replacement Winner")
        );
    }

    fn awards_of(
        season: u32,
        competition_id: Option<&str>,
        top_scorer: &str,
    ) -> HistoricalSeasonAwardsRecord {
        HistoricalSeasonAwardsRecord {
            season,
            competition_id: competition_id.map(str::to_string),
            golden_boot: Some(HistoricalPlayerAwardWinner {
                player_id: top_scorer.to_string(),
                player_name: top_scorer.to_string(),
                team_id: "team-1".to_string(),
                team_name: "Alpha FC".to_string(),
                value: 20.0,
            }),
            assist_king: None,
            player_of_year: None,
            clean_sheet_king: None,
            most_appearances: None,
            young_player: None,
            manager_of_season: None,
        }
    }

    fn top_scorer<'a>(
        archive: &'a WorldHistoryArchive,
        competition_id: &str,
        season: u32,
    ) -> Option<&'a str> {
        archive
            .league_season_awards(competition_id, season)?
            .golden_boot
            .as_ref()
            .map(|winner| winner.player_id.as_str())
    }

    /// Given two leagues' awards for the same season,
    /// When both are recorded and one is recorded again,
    /// Then each league keeps its own, and only the repeated one is replaced.
    #[test]
    fn two_leagues_of_one_season_each_keep_their_awards() {
        let mut archive = WorldHistoryArchive::default();
        archive.record_season_awards(awards_of(2026, Some("b"), "b-first"));
        archive.record_season_awards(awards_of(2026, Some("a"), "a-first"));
        archive.record_season_awards(awards_of(2026, Some("b"), "b-second"));

        assert_eq!(archive.season_awards.len(), 2);
        assert_eq!(top_scorer(&archive, "a", 2026), Some("a-first"));
        assert_eq!(top_scorer(&archive, "b", 2026), Some("b-second"));
    }

    /// Given a season whose only awards are the whole world's,
    /// When a league's awards for that season are looked up,
    /// Then there are none: the world's winners are not passed off as the league's.
    #[test]
    fn the_worlds_awards_do_not_answer_for_a_league() {
        let mut archive = WorldHistoryArchive::default();
        archive.record_season_awards(awards_of(2025, None, "world-best"));

        assert_eq!(archive.league_season_awards("a", 2025), None);
    }

    /// Given an awards record saved before the league was kept,
    /// When it is read back,
    /// Then it loads with its winners and names no league.
    #[test]
    fn an_awards_record_from_before_the_league_was_kept_still_loads() {
        let archive: WorldHistoryArchive = serde_json::from_str(
            r#"{"season_awards":[{"season":2025,"golden_boot":{"player_id":"p","player_name":"P",
                "team_id":"t","team_name":"T","value":20.0}}]}"#,
        )
        .unwrap();

        let record = &archive.season_awards[0];
        assert_eq!(record.competition_id, None);
        assert_eq!(record.golden_boot.as_ref().unwrap().player_id, "p");
    }
}
