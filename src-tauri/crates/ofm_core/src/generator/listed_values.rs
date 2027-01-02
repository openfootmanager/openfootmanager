//! How a club's or a player's text is read when the game knows only a fixed list of values for it.
//!
//! A definition keeps these as plain text, so a value outside the list loads as the default instead
//! of refusing the package. The generator and the author's warning both read it here, and the
//! warning says which value the game really uses.

use domain::player::Footedness;
use domain::team::{KitPattern, PlayStyle};

pub(super) fn read_play_style(text: &str) -> PlayStyle {
    text.parse().unwrap_or(PlayStyle::Balanced)
}

pub(super) fn read_kit_pattern(text: &str) -> KitPattern {
    text.parse().unwrap_or_default()
}

pub(super) fn read_footedness(text: &str) -> Footedness {
    text.parse().unwrap_or_default()
}

/// The accepted texts of a club's `playStyle`.
pub fn play_style_names() -> Vec<&'static str> {
    PlayStyle::ALL.iter().map(PlayStyle::name).collect()
}

/// The accepted texts of a club's `kitPattern`.
pub fn kit_pattern_names() -> Vec<&'static str> {
    KitPattern::ALL.iter().map(KitPattern::name).collect()
}

/// The accepted texts of a player's `footedness`.
pub fn footedness_names() -> Vec<&'static str> {
    Footedness::ALL.iter().map(Footedness::name).collect()
}
