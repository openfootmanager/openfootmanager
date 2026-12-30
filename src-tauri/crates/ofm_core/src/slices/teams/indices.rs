use super::TeamStanding;
use super::projection::project_standing;
use crate::game::Game;
use domain::league::{CompetitionScope, CompetitionType, League};
use domain::player::Player;
use std::collections::HashMap;

pub(super) type LeagueByTeam<'a> = HashMap<&'a str, &'a League>;
pub(super) type StandingByTeam = HashMap<String, (u32, TeamStanding)>;

pub(crate) fn index_players_by_team(players: &[Player]) -> HashMap<&str, Vec<&Player>> {
    let mut by_team: HashMap<&str, Vec<&Player>> = HashMap::new();
    for player in players {
        if let Some(team_id) = &player.team_id {
            by_team.entry(team_id.as_str()).or_default().push(player);
        }
    }
    by_team
}

pub(super) fn domestic_leagues(game: &Game) -> Vec<&League> {
    let filtered: Vec<&League> = game
        .competitions
        .iter()
        .filter(|c| c.kind == CompetitionType::League && c.scope == CompetitionScope::Domestic)
        .collect();
    if !filtered.is_empty() {
        return filtered;
    }
    game.league.as_ref().map(|l| vec![l]).unwrap_or_default()
}

pub(super) fn index_league_membership<'a>(
    leagues: &[&'a League],
) -> (LeagueByTeam<'a>, StandingByTeam) {
    let mut league_by_team: LeagueByTeam = HashMap::new();
    let mut standing_by_team: StandingByTeam = HashMap::new();
    for league in leagues {
        for team_id in league_member_ids(league) {
            league_by_team.entry(team_id).or_insert(league);
        }
        for (idx, entry) in league.sorted_standings().into_iter().enumerate() {
            let standing = project_standing(&entry);
            standing_by_team
                .entry(entry.team_id)
                .or_insert((idx as u32 + 1, standing));
        }
    }
    (league_by_team, standing_by_team)
}

/// The clubs of `league`: its participants, or, for a legacy league that never recorded them, the
/// clubs of its table.
pub(crate) fn league_member_ids(league: &League) -> Vec<&str> {
    if !league.participant_ids.is_empty() {
        league.participant_ids.iter().map(String::as_str).collect()
    } else {
        league
            .standings
            .iter()
            .map(|e| e.team_id.as_str())
            .collect()
    }
}
