//! Results of the game lifecycle tools.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::tool_results;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SaveSummary {
    pub id: String,
    pub manager_name: String,
    pub last_played_at: String,
    /// The career's in-game date and start date, when the save's index carries them (#1561).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game_date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_date: Option<String>,
    /// Days from `start_date` to `game_date`, when both are known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub day: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SaveList {
    pub saves: Vec<SaveSummary>,
}

impl fmt::Display for SaveList {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.saves.is_empty() {
            return write!(f, "## Saves\n\nNo saves found.");
        }
        write!(
            f,
            "## Saves\n\n| ID | Manager | Last Played | In-game progress |\n|---|---|---|---|"
        )?;
        for save in &self.saves {
            let progress = match (&save.game_date, save.day) {
                (Some(date), Some(day)) => format!("{date} (day {day})"),
                (Some(date), None) => date.clone(),
                _ => "—".to_string(),
            };
            write!(
                f,
                "\n| {} | {} | {} | {} |",
                save.id, save.manager_name, save.last_played_at, progress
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
    /// `None` while the game waits for `game_select_team`.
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
                "No club yet: call `game_select_team` to start the career."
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

    fn summary(game_date: Option<&str>, day: Option<i64>) -> SaveSummary {
        SaveSummary {
            id: "save-1".to_string(),
            manager_name: "Jane Doe".to_string(),
            last_played_at: "2026-08-02T00:00:00Z".to_string(),
            game_date: game_date.map(str::to_string),
            start_date: Some("2026-07-01".to_string()),
            day,
        }
    }

    /// Given a save with an in-game date and a known career day
    /// When the list is rendered for an agent
    /// Then its progress cell shows the date and the day (#1561)
    #[test]
    fn the_save_list_shows_date_and_day_when_both_are_known() {
        let list = SaveList {
            saves: vec![summary(Some("2026-08-15"), Some(45))],
        };

        assert!(list.to_string().contains("2026-08-15 (day 45)"), "{list}");
    }

    /// Given a save with an in-game date but no known day
    /// When the list is rendered
    /// Then its progress cell shows the date alone
    #[test]
    fn the_save_list_shows_the_date_alone_when_the_day_is_unknown() {
        let list = SaveList {
            saves: vec![summary(Some("2026-08-15"), None)],
        };

        let rendered = list.to_string();
        assert!(rendered.contains("| 2026-08-15 |"), "{rendered}");
    }

    /// Given a save whose index carries no in-game dates
    /// When the list is rendered
    /// Then its progress cell is a dash, and the save still lists
    #[test]
    fn the_save_list_shows_a_dash_when_progress_is_unknown() {
        let mut save = summary(None, None);
        save.start_date = None;
        let list = SaveList { saves: vec![save] };

        let rendered = list.to_string();
        assert!(rendered.contains("| — |"), "{rendered}");
    }
}
