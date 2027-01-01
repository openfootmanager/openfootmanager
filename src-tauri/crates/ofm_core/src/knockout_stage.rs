//! Which stage of a bracket a knockout round is.
//!
//! A save holds a round's English name and nothing else, so no other module writes one.

use std::fmt;

/// The stage a knockout round is. `RoundOf` counts the teams still in, those with a bye included, so
/// a cup of six opens with a round of 6.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
