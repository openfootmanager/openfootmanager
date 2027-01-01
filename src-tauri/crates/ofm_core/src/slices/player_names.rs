//! The names of players a view mentions only by id.

use crate::game::Game;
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
