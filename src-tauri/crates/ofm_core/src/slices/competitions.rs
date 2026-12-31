use crate::game::Game;
use domain::league::CompetitionState;
use domain::world_history::WorldCupChampionRecord;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Deserialize)]
pub struct CompetitionsQuery {}

/// Minimal player name info needed to display top-scorer rows.
#[derive(Debug, Serialize)]
pub struct PlayerNameEntry {
    pub match_name: String,
    pub full_name: String,
    pub team_id: Option<String>,
    pub team_name: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct CompetitionsView {
    #[serde(serialize_with = "crate::wire::competitions_for_reader")]
    pub competitions: Vec<CompetitionState>,
    /// Club team names keyed by ID (only teams appearing in competitions).
    pub team_names: BTreeMap<String, String>,
    /// National team names keyed by ID.
    pub national_team_names: BTreeMap<String, String>,
    /// i18n keys for national team nation names, keyed by national team ID.
    /// Frontend resolves these via `t(key)` and the `nations.nationalTeamTemplate`
    /// template rather than displaying the raw English `national_team_names` entry.
    pub national_team_name_keys: BTreeMap<String, String>,
    /// Name info for every player who has scored in a competition fixture.
    pub player_names: BTreeMap<String, PlayerNameEntry>,
    pub world_cup_champions: Vec<WorldCupChampionRecord>,
    pub manager_team_id: Option<String>,
    pub user_competition_id: Option<String>,
    pub active_competition_ids: Vec<String>,
}

pub fn query_competitions(game: &Game, _query: &CompetitionsQuery) -> CompetitionsView {
    let competitions = game.competitions.clone();

    // Build club team lookup from all competitions' participants and fixtures.
    let club_team_ids: BTreeSet<&str> = competitions
        .iter()
        .flat_map(|c| {
            c.participant_ids.iter().map(String::as_str).chain(
                c.fixtures
                    .iter()
                    .flat_map(|f| [f.home_team_id.as_str(), f.away_team_id.as_str()]),
            )
        })
        .collect();

    let team_map: BTreeMap<&str, &str> = game
        .teams
        .iter()
        .map(|t| (t.id.as_str(), t.name.as_str()))
        .collect();

    let team_names: BTreeMap<String, String> = team_map
        .iter()
        .filter(|(id, _)| club_team_ids.contains(*id))
        .map(|(id, name)| (id.to_string(), name.to_string()))
        .collect();

    let national_team_names: BTreeMap<String, String> = game
        .national_teams
        .iter()
        .map(|nt| (nt.id.clone(), nt.name.clone()))
        .collect();

    let national_team_name_keys: BTreeMap<String, String> = game
        .national_teams
        .iter()
        .filter_map(|nt| nt.name_key.as_ref().map(|key| (nt.id.clone(), key.clone())))
        .collect();

    let player_names = scorer_names(game, &team_map);

    CompetitionsView {
        competitions,
        team_names,
        national_team_names,
        national_team_name_keys,
        player_names,
        world_cup_champions: game.world_history.world_cup_champions.clone(),
        manager_team_id: game.manager.team_id.clone(),
        user_competition_id: game
            .user_competition_index()
            .map(|index| game.competitions[index].id.clone()),
        active_competition_ids: game.active_competition_ids.clone(),
    }
}

fn scorer_names(game: &Game, team_map: &BTreeMap<&str, &str>) -> BTreeMap<String, PlayerNameEntry> {
    let scorer_ids: BTreeSet<&str> = game
        .competitions
        .iter()
        .flat_map(|c| c.fixtures.iter())
        .filter_map(|f| f.result.as_ref())
        .flat_map(|r| {
            r.home_scorers
                .iter()
                .chain(r.away_scorers.iter())
                .map(|s| s.player_id.as_str())
        })
        .collect();

    let on_roster = game
        .players
        .iter()
        .filter(|p| scorer_ids.contains(p.id.as_str()))
        .map(|p| {
            let team_name = p
                .team_id
                .as_deref()
                .and_then(|tid| team_map.get(tid))
                .map(|n| n.to_string());
            (
                p.id.clone(),
                PlayerNameEntry {
                    match_name: p.match_name.clone(),
                    full_name: p.full_name.clone(),
                    team_id: p.team_id.clone(),
                    team_name,
                },
            )
        });
    // A scorer who has since retired into the archive still scored that goal.
    let retired = game
        .retired_players
        .iter()
        .filter(|p| scorer_ids.contains(p.id.as_str()))
        .map(|p| {
            (
                p.id.clone(),
                PlayerNameEntry {
                    match_name: p.match_name.clone(),
                    full_name: p.full_name.clone(),
                    team_id: None,
                    team_name: None,
                },
            )
        });
    retired.chain(on_roster).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{TimeZone, Utc};
    use domain::league::{Fixture, FixtureStatus, GoalEvent, League, MatchResult};
    use domain::manager::Manager;
    use domain::player::{Player, PlayerAttributes, Position};
    use domain::retired_player::RetiredPlayer;

    use crate::clock::GameClock;

    fn scorer(id: &str, name: &str) -> Player {
        let value = 60;
        let attributes = PlayerAttributes {
            pace: value,
            stamina: value,
            strength: value,
            agility: value,
            passing: value,
            shooting: value,
            tackling: value,
            dribbling: value,
            defending: value,
            positioning: value,
            vision: value,
            decisions: value,
            composure: value,
            aggression: value,
            teamwork: value,
            leadership: value,
            handling: value,
            reflexes: value,
            aerial: value,
        };
        Player::new(
            id.into(),
            format!("{name} (match)"),
            name.into(),
            "1988-01-01".into(),
            "England".into(),
            Position::Forward,
            attributes,
        )
    }

    fn game_with_players(players: Vec<Player>) -> Game {
        let manager = Manager::new(
            "mgr".into(),
            "Alex".into(),
            "Manager".into(),
            "1980-01-01".into(),
            "England".into(),
        );
        let clock = GameClock::new(Utc.with_ymd_and_hms(2040, 6, 1, 12, 0, 0).unwrap());
        Game::new(clock, manager, vec![], players, vec![], vec![])
    }

    fn game_where_both_scored(active: Player, retired: Player) -> Game {
        let scored = |player: &Player| GoalEvent {
            player_id: player.id.clone(),
            minute: 30,
        };
        let fixture = Fixture {
            status: FixtureStatus::Completed,
            home_team_id: "home".into(),
            away_team_id: "away".into(),
            result: Some(MatchResult {
                home_goals: 1,
                away_goals: 1,
                home_scorers: vec![scored(&active)],
                away_scorers: vec![scored(&retired)],
                ..Default::default()
            }),
            ..Default::default()
        };
        let league = League {
            id: "league".into(),
            participant_ids: vec!["home".into(), "away".into()],
            fixtures: vec![fixture],
            ..Default::default()
        };
        let mut game = game_with_players(vec![active]);
        game.competitions = vec![league];
        game.retired_players
            .push(RetiredPlayer::from_player(&retired, "2039-06-30", 2039));
        game
    }

    fn game_with_cup_first() -> Game {
        let mut game = game_with_players(vec![]);
        game.manager.team_id = Some("home".into());
        game.competitions = vec![
            League {
                id: "cup".into(),
                kind: domain::league::CompetitionType::Cup,
                participant_ids: vec!["home".into()],
                ..Default::default()
            },
            League {
                id: "league".into(),
                participant_ids: vec!["home".into()],
                ..Default::default()
            },
        ];
        game
    }

    /// Given a cup listed first, when Tournaments loads, then it receives the club's league id.
    #[test]
    fn tournaments_gets_the_league_id_even_when_a_cup_comes_first() {
        let game = game_with_cup_first();

        let view = query_competitions(&game, &CompetitionsQuery {});

        assert_eq!(
            serde_json::to_value(view).unwrap()["user_competition_id"],
            "league"
        );
    }

    /// Given a club playing only in a cup, when Tournaments loads, then it receives the cup id.
    #[test]
    fn tournaments_gets_the_cup_id_for_a_club_without_a_league() {
        let mut game = game_with_cup_first();
        game.competitions.truncate(1);

        let view = query_competitions(&game, &CompetitionsQuery {});

        assert_eq!(
            serde_json::to_value(view).unwrap()["user_competition_id"],
            "cup"
        );
    }

    /// Given a manager without a club, when Tournaments loads, then it receives an explicit null.
    #[test]
    fn tournaments_gets_no_competition_id_between_jobs() {
        let mut game = game_with_cup_first();
        game.manager.team_id = None;

        let view = query_competitions(&game, &CompetitionsQuery {});

        assert_eq!(
            serde_json::to_value(view)
                .unwrap()
                .get("user_competition_id"),
            Some(&serde_json::Value::Null)
        );
    }

    /// Given an old result whose scorer has since retired into the archive, when the competitions
    /// view is built, then both scorers' names resolve and the retiree has no club.
    #[test]
    fn a_retired_scorer_in_an_old_result_still_has_a_name() {
        let game =
            game_where_both_scored(scorer("p-active", "Ann Active"), scorer("p-old", "Ada Old"));

        let view = query_competitions(&game, &CompetitionsQuery {});

        assert_eq!(view.player_names["p-active"].full_name, "Ann Active");
        let retired = &view.player_names["p-old"];
        assert_eq!(retired.full_name, "Ada Old");
        assert_eq!(retired.match_name, "Ada Old (match)");
        assert_eq!(retired.team_id, None);
        assert_eq!(retired.team_name, None);
    }
}
