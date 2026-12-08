//! How the user's own players stand in the match being played: the figures the substitutions
//! screens show beside a name, read by the backend's one rules so the screen paints them and never
//! judges them.
//!
//! The match's snapshot carries each player's condition as a bare number (the engine does not know
//! the game's bands), and his morale is not in it at all (it is the club's, taken at kick-off). This
//! projection puts the condition through `condition_status`, the one band rule every screen reads,
//! and sets the morale beside it.

use std::collections::HashMap;

use engine::PlayerData;
use serde::Serialize;
use ts_rs::TS;

use crate::training::{ConditionStatus, condition_status};

/// One of the user's players in the match as it stands now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
pub struct LivePlayerStatus {
    /// His condition now: the band, the word for it and the tone to paint it in.
    pub condition: ConditionStatus,
    /// His morale, 0 to 100. The number only: its band waits for the ruling on morale bands.
    pub morale: u8,
}

/// Every one of the user's players the match knows (the eleven and the bench), by player id.
/// Empty when the user is not playing in the match.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, TS)]
pub struct LiveClubStatus {
    pub players: HashMap<String, LivePlayerStatus>,
}

/// The status of each of `players`, with the morale `morale_of` knows for him. A player the club
/// holds no record of is left out rather than shown with a made-up morale.
pub fn live_club_status<'a>(
    players: impl IntoIterator<Item = &'a PlayerData>,
    morale_of: impl Fn(&str) -> Option<u8>,
) -> LiveClubStatus {
    let players = players
        .into_iter()
        .filter_map(|player| {
            let morale = morale_of(&player.id)?;
            Some((
                player.id.clone(),
                LivePlayerStatus {
                    condition: condition_status(player.condition),
                    morale,
                },
            ))
        })
        .collect();
    LiveClubStatus { players }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::training::FitnessStatus;
    use engine::{PlayerRole, Position};

    fn player(id: &str, condition: u8) -> PlayerData {
        PlayerData {
            id: id.to_string(),
            name: id.to_string(),
            position: Position::Midfielder,
            ovr: 70,
            condition,
            fitness: 100,
            injury_risk: 1.0,
            line_familiarity: [1.0; 4],
            morale_factor: 1.0,
            pace: 70,
            stamina: 70,
            strength: 70,
            agility: 70,
            passing: 70,
            shooting: 70,
            tackling: 70,
            dribbling: 70,
            defending: 70,
            positioning: 70,
            vision: 70,
            decisions: 70,
            composure: 70,
            aggression: 70,
            teamwork: 70,
            leadership: 70,
            handling: 70,
            reflexes: 70,
            aerial: 70,
            traits: vec![],
            role: PlayerRole::Standard,
        }
    }

    fn morale_table(entries: &[(&str, u8)]) -> impl Fn(&str) -> Option<u8> {
        let table: HashMap<String, u8> = entries
            .iter()
            .map(|(id, morale)| ((*id).to_string(), *morale))
            .collect();
        move |id| table.get(id).copied()
    }

    /// Given players at 88, 71, 33 and 12 condition,
    /// When their status is read,
    /// Then each is in the band the one rule gives him: Fresh, Tiring, Exhausted, Critical.
    #[test]
    fn each_condition_is_in_the_band_the_one_rule_gives() {
        let squad = [
            player("a", 88),
            player("b", 71),
            player("c", 33),
            player("d", 12),
        ];
        let morale = morale_table(&[("a", 60), ("b", 60), ("c", 60), ("d", 60)]);

        let status = live_club_status(&squad, morale);

        let band = |id: &str| status.players[id].condition.band;
        assert_eq!(band("a"), FitnessStatus::Fresh);
        assert_eq!(band("b"), FitnessStatus::Tiring);
        assert_eq!(band("c"), FitnessStatus::Exhausted);
        assert_eq!(band("d"), FitnessStatus::Critical);
    }

    /// Given a player at the edge of a band (75 is Fresh, 74 Tiring),
    /// When his status is read,
    /// Then the word and the tone are the ones `condition_status` gives for that number.
    #[test]
    fn the_word_and_tone_are_those_of_the_one_rule() {
        let squad = [player("edge", 75), player("below", 74)];
        let morale = morale_table(&[("edge", 50), ("below", 50)]);

        let status = live_club_status(&squad, morale);

        assert_eq!(status.players["edge"].condition, condition_status(75));
        assert_eq!(status.players["below"].condition, condition_status(74));
    }

    /// Given two players with different morale in the club's books,
    /// When their status is read,
    /// Then each carries his own morale number.
    #[test]
    fn each_player_carries_his_own_morale() {
        let squad = [player("calm", 90), player("upset", 90)];
        let morale = morale_table(&[("calm", 82), ("upset", 17)]);

        let status = live_club_status(&squad, morale);

        assert_eq!(status.players["calm"].morale, 82);
        assert_eq!(status.players["upset"].morale, 17);
    }

    /// Given a player the club keeps no record of,
    /// When the status is read,
    /// Then he is left out, not shown with an invented morale.
    #[test]
    fn a_player_the_club_has_no_record_of_is_left_out() {
        let squad = [player("known", 90), player("stranger", 90)];
        let morale = morale_table(&[("known", 55)]);

        let status = live_club_status(&squad, morale);

        assert!(status.players.contains_key("known"));
        assert!(!status.players.contains_key("stranger"));
    }
}
