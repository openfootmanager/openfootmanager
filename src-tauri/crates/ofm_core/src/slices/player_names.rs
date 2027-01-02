//! The names of players a view mentions only by id.

use crate::game::Game;
use domain::league::Fixture;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use ts_rs::TS;

/// The names and club of a player whom a view mentions only by id. A retired player has no club.
#[derive(Debug, PartialEq, Eq, Serialize, TS)]
pub struct PlayerNameEntry {
    pub match_name: String,
    pub full_name: String,
    pub team_id: Option<String>,
    pub team_name: Option<String>,
}

/// Those of `ids` who have left `game.players` for the archive.
pub(super) fn retired_names(
    game: &Game,
    ids: &BTreeSet<&str>,
) -> BTreeMap<String, PlayerNameEntry> {
    game.retired_players
        .iter()
        .filter(|player| ids.contains(player.id.as_str()))
        .map(|player| {
            (
                player.id.clone(),
                PlayerNameEntry {
                    match_name: player.match_name.clone(),
                    full_name: player.full_name.clone(),
                    team_id: None,
                    team_name: None,
                },
            )
        })
        .collect()
}

/// The players who scored in `fixtures`. A scorer who has since retired still scored that goal.
pub(super) fn scorer_names<'a>(
    game: &Game,
    fixtures: impl IntoIterator<Item = &'a Fixture>,
) -> BTreeMap<String, PlayerNameEntry> {
    let scorer_ids: BTreeSet<&str> = fixtures
        .into_iter()
        .filter_map(|fixture| fixture.result.as_ref())
        .flat_map(|result| result.home_scorers.iter().chain(&result.away_scorers))
        .map(|goal| goal.player_id.as_str())
        .collect();
    let club_names: BTreeMap<&str, &str> = game
        .teams
        .iter()
        .map(|team| (team.id.as_str(), team.name.as_str()))
        .collect();
    let on_roster = game
        .players
        .iter()
        .filter(|player| scorer_ids.contains(player.id.as_str()))
        .map(|player| {
            let club = player.team_id.as_deref();
            (
                player.id.clone(),
                PlayerNameEntry {
                    match_name: player.match_name.clone(),
                    full_name: player.full_name.clone(),
                    team_id: player.team_id.clone(),
                    team_name: club
                        .and_then(|id| club_names.get(id))
                        .map(|name| name.to_string()),
                },
            )
        });
    let mut names = retired_names(game, &scorer_ids);
    names.extend(on_roster);
    names
}
