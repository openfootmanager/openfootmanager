//! Results of the game lifecycle tools.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::season::BoardPreview;
use crate::tool_results;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SaveSummary {
    pub id: String,
    pub manager_name: String,
    pub last_played_at: String,
    /// In-game time progress, absent when the save's database could not be read.
    #[serde(default)]
    pub game_date: Option<String>,
    #[serde(default)]
    pub days_elapsed: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SaveList {
    pub saves: Vec<SaveSummary>,
}

/// The In-Game column of the save table: the in-game date and day count, or a
/// dash when the save's database could not be read for progress.
fn in_game_cell(save: &SaveSummary) -> String {
    match (&save.game_date, save.days_elapsed) {
        (Some(date), Some(days)) => {
            format!("{} (day {days})", date.get(..10).unwrap_or(date.as_str()))
        }
        _ => "\u{2014}".to_string(),
    }
}

impl fmt::Display for SaveList {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.saves.is_empty() {
            return write!(f, "## Saves\n\nNo saves found.");
        }
        write!(
            f,
            "## Saves\n\n| ID | Manager | Last Played | In-Game |\n|---|---|---|---|"
        )?;
        for save in &self.saves {
            write!(
                f,
                "\n| {} | {} | {} | {} |",
                save.id,
                save.manager_name,
                save.last_played_at,
                in_game_cell(save)
            )?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameSaved {
    pub save_id: String,
    pub date: String,
}

impl fmt::Display for GameSaved {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "## Game Saved\n\n**Save ID**: {}\n**Date**: {}",
            self.save_id, self.date
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameCreated {
    pub manager_first_name: String,
    pub manager_last_name: String,
    pub nationality: String,
    /// `None` until the manager has chosen a first club.
    pub save_id: Option<String>,
}

impl fmt::Display for GameCreated {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "## Game Created\n\nManager: {} {}\nNationality: {}\n",
            self.manager_first_name, self.manager_last_name, self.nationality
        )?;
        match &self.save_id {
            Some(save_id) => write!(
                f,
                "Save ID: {save_id}\n\nUse `info_game_summary` to see your current state."
            ),
            None => write!(
                f,
                "Use `game_select_team` only to choose your first club. If you have managed before, \
                 use `jobs_available` and `jobs_apply`."
            ),
        }
    }
}

/// What the board of a club would ask if you began the career there with `game_select_team`.
/// `board_preview` is `None` when it would set no target, or when the matches played before the
/// career opens could still change it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TeamPreview {
    pub team_id: String,
    pub board_preview: Option<BoardPreview>,
}

impl fmt::Display for TeamPreview {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "## Board Preview: {}\n\n", self.team_id)?;
        match &self.board_preview {
            Some(preview) => write!(f, "The board would ask: {preview}."),
            None => write!(
                f,
                "No target to show: the board would set you none, or the matches played before the \
                 career opens could still change it. After game_select_team, \
                 season_board_expectation has it."
            ),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TeamSelected {
    pub save_id: String,
}

impl fmt::Display for TeamSelected {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "## Team Selected\n\n**Save ID**: {}\nTeam assigned and game saved.",
            self.save_id
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SaveLoaded {
    pub save_id: String,
    pub manager_name: String,
    pub date: String,
}

impl fmt::Display for SaveLoaded {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "## Save Loaded\n\n**Save ID**: {}\n**Manager**: {}\n**Date**: {}",
            self.save_id, self.manager_name, self.date
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReturnedToMenu {
    pub saved: bool,
}

impl fmt::Display for ReturnedToMenu {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.saved {
            write!(
                f,
                "## Returned to Menu\n\nGame saved and cleared. Use `game_load_save` to resume."
            )
        } else {
            write!(
                f,
                "## Returned to Menu\n\nGame cleared without saving. Use `game_load_save` to resume."
            )
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorldExported {
    pub path: String,
}

impl fmt::Display for WorldExported {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "## World Exported\n\nWritten to: {}", self.path)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SaveDeleted {
    pub save_id: String,
}

impl fmt::Display for SaveDeleted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "## Save Deleted\n\nSave {} has been permanently deleted.",
            self.save_id
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorldDatabase {
    pub id: String,
    pub name: String,
    pub team_count: usize,
    pub player_count: usize,
    pub source: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorldDatabases {
    pub databases: Vec<WorldDatabase>,
}

impl fmt::Display for WorldDatabases {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.databases.is_empty() {
            return write!(f, "## World Databases\n\nNo world databases found.");
        }
        write!(
            f,
            "## World Databases\n\n| ID | Name | Teams | Players | Source |\n|---|---|---|---|---|"
        )?;
        for db in &self.databases {
            write!(
                f,
                "\n| {} | {} | {} | {} | {} |",
                db.id, db.name, db.team_count, db.player_count, db.source
            )?;
        }
        write!(
            f,
            "\n\nUse `game_new` with `world_source` set to a database path to start with that world."
        )
    }
}

tool_results!(
    SaveList,
    GameSaved,
    GameCreated,
    TeamPreview,
    TeamSelected,
    SaveLoaded,
    ReturnedToMenu,
    WorldExported,
    SaveDeleted,
    WorldDatabases,
);

#[cfg(test)]
mod tests {
    use super::*;

    fn saves(game_date: Option<&str>, days_elapsed: Option<u32>) -> SaveList {
        SaveList {
            saves: vec![SaveSummary {
                id: "save-1".to_string(),
                manager_name: "Jane Doe".to_string(),
                last_played_at: "2026-08-02T00:00:00Z".to_string(),
                game_date: game_date.map(str::to_string),
                days_elapsed,
            }],
        }
    }

    /// Given a save whose database could be read, so it has an in-game date and day count
    /// When the save list is rendered as text
    /// Then the In-Game column shows the calendar date and the days since the career started.
    #[test]
    fn the_in_game_column_shows_the_date_and_day_for_a_readable_save() {
        let text = saves(Some("2026-08-15T00:00:00+00:00"), Some(45)).to_string();

        assert_eq!(
            text,
            "## Saves\n\n\
             | ID | Manager | Last Played | In-Game |\n\
             |---|---|---|---|\n\
             | save-1 | Jane Doe | 2026-08-02T00:00:00Z | 2026-08-15 (day 45) |"
        );
    }

    /// Given a save whose database could not be read, so it has no in-game progress
    /// When the save list is rendered as text
    /// Then the In-Game column shows a dash rather than a blank or a zero.
    #[test]
    fn the_in_game_column_shows_a_dash_when_progress_is_absent() {
        let text = saves(None, None).to_string();

        assert_eq!(
            text.lines().last(),
            Some("| save-1 | Jane Doe | 2026-08-02T00:00:00Z | \u{2014} |"),
            "{text}"
        );
    }

    /// Given the answer of a build from before saves carried their in-game progress
    /// When a newer client reads it
    /// Then the save is there without progress, rather than the whole answer being refused.
    #[test]
    fn a_save_listed_by_an_older_build_reads_without_progress() {
        let older = serde_json::json!({
            "id": "save-1",
            "manager_name": "Jane Doe",
            "last_played_at": "2026-08-02T00:00:00Z",
        });

        let save: SaveSummary = serde_json::from_value(older).unwrap();

        assert_eq!(save, saves(None, None).saves[0]);
    }

    /// Given a world that opens without a club
    /// When the agent reads the next step
    /// Then the reply reserves team selection for the first club and explains how to apply later.
    #[test]
    fn a_clubless_start_explains_when_to_choose_a_club() {
        let created = GameCreated {
            manager_first_name: "Ada".into(),
            manager_last_name: "Lovelace".into(),
            nationality: "England".into(),
            save_id: None,
        };

        let reply = created.to_string();

        assert!(reply.contains("game_select_team"));
        assert!(reply.contains("first club"));
        assert!(reply.contains("jobs_available"));
        assert!(reply.contains("jobs_apply"));
    }
}
