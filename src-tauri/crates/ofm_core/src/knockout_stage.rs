//! Which stage of a bracket a knockout round is.
//!
//! A save holds a round's English name and nothing else, so no other module writes one or reads a
//! stage from one.

use std::fmt;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// The stage a knockout round is. `RoundOf` counts the teams still in, those with a bye included, so
/// a cup of six opens with a round of 6.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum KnockoutStage {
    Final,
    Semifinal,
    Quarterfinal,
    RoundOf { size: u32 },
}

impl KnockoutStage {
    /// The stage of a round that `entrants` teams are still in.
    pub(crate) fn of_entrants(entrants: usize) -> Self {
        match entrants {
            2 => Self::Final,
            4 => Self::Semifinal,
            8 => Self::Quarterfinal,
            size => Self::RoundOf { size: size as u32 },
        }
    }

    /// The stage of a round stored under `name`, or none when the game writes no such name: a world
    /// file can hold any. The number of ties would not do instead, since the World Cup play-off
    /// plays two finals side by side.
    pub(crate) fn named(name: &str) -> Option<Self> {
        let stage = match name {
            "Final" => Self::Final,
            "Semifinal" => Self::Semifinal,
            "Quarterfinal" => Self::Quarterfinal,
            _ => Self::RoundOf {
                size: name.strip_prefix("Round of ")?.parse().ok()?,
            },
        };
        // `parse` also takes "+16" and "016".
        (stage.to_string() == name).then_some(stage)
    }
}

/// The name a round of this stage is stored under.
impl fmt::Display for KnockoutStage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Final => f.write_str("Final"),
            Self::Semifinal => f.write_str("Semifinal"),
            Self::Quarterfinal => f.write_str("Quarterfinal"),
            Self::RoundOf { size } => write!(f, "Round of {size}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Given the name a draw stores for a field of any size
    /// When its stage is read back
    /// Then it is the stage that was drawn
    #[test]
    fn a_drawn_rounds_name_reads_back_as_its_stage() {
        for entrants in 2..=128 {
            let drawn = KnockoutStage::of_entrants(entrants);

            assert_eq!(KnockoutStage::named(&drawn.to_string()), Some(drawn));
        }
    }

    /// Given the names saves hold
    /// When their stages are read
    /// Then each is the stage a player has always been shown
    #[test]
    fn the_names_in_saves_give_their_stages() {
        for (name, stage) in [
            ("Final", KnockoutStage::Final),
            ("Semifinal", KnockoutStage::Semifinal),
            ("Quarterfinal", KnockoutStage::Quarterfinal),
            ("Round of 6", KnockoutStage::RoundOf { size: 6 }),
            ("Round of 16", KnockoutStage::RoundOf { size: 16 }),
            ("Round of 32", KnockoutStage::RoundOf { size: 32 }),
        ] {
            assert_eq!(KnockoutStage::named(name), Some(stage), "{name}");
        }
    }

    /// Given names the game never writes
    /// When their stages are read
    /// Then there is none
    #[test]
    fn a_name_the_game_never_writes_has_no_stage() {
        for name in [
            "",
            "Group Stage",
            "Round of ",
            "Round of sixteen",
            "Round of +16",
            "Round of 016",
            "Round of 16 ",
            "Round of 99999999999",
            "round of 16",
            "Quarter-finals",
            "Semi-final",
            "Preliminary round",
        ] {
            assert_eq!(KnockoutStage::named(name), None, "{name:?}");
        }
    }
}
