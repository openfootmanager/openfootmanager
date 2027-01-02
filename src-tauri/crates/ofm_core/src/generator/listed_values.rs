//! The fixed lists of values a package field may take, as an author writes them.
//!
//! A definition keeps some of them as plain text, so a value outside the list loads as the default
//! instead of refusing the package. The generator and the author's warning both read those here, and
//! the warning says which value the game really uses.

use domain::league::{CompetitionFormat, CompetitionScope, CompetitionType};
use domain::player::{Footedness, Position};
use domain::staff::{CoachingSpecialization, StaffRole};
use domain::team::{KitPattern, PlayStyle};
use serde::Serialize;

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

/// The accepted texts of a player's `position`.
pub fn position_names() -> Vec<String> {
    written(&Position::ALL)
}

/// The accepted texts of a staff member's `role`.
pub fn staff_role_names() -> Vec<String> {
    written(&StaffRole::ALL)
}

/// The accepted texts of a staff member's `specialization`.
pub fn coaching_specialization_names() -> Vec<String> {
    written(&CoachingSpecialization::ALL)
}

/// The accepted texts of a competition's `type`.
pub fn competition_type_names() -> Vec<String> {
    written(&CompetitionType::ALL)
}

/// The accepted texts of a competition's `scope`.
pub fn competition_scope_names() -> Vec<String> {
    written(&CompetitionScope::ALL)
}

/// The accepted texts of a competition's `format.kind`.
pub fn competition_format_names() -> Vec<String> {
    written(&CompetitionFormat::ALL)
}

/// The text each value serializes as. All of them are values without data, which serialize as text.
fn written<T: Serialize>(values: &[T]) -> Vec<String> {
    values
        .iter()
        .filter_map(|value| Some(serde_json::to_value(value).ok()?.as_str()?.to_string()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::de::DeserializeOwned;
    use std::fmt::Debug;

    /// Given every value of each list that a package refuses to load outside of
    /// When its text is read back
    /// Then it is the same value, and none is missing.
    #[test]
    fn every_listed_text_reads_back_as_its_value() {
        fn read_back<T: Serialize + DeserializeOwned + Debug + PartialEq>(values: &[T]) {
            let read: Vec<T> = written(values)
                .into_iter()
                .map(|text| serde_json::from_value(text.into()).expect("a listed text loads"))
                .collect();
            assert_eq!(read, values);
        }

        read_back(&Position::ALL);
        read_back(&StaffRole::ALL);
        read_back(&CoachingSpecialization::ALL);
        read_back(&CompetitionType::ALL);
        read_back(&CompetitionScope::ALL);
        read_back(&CompetitionFormat::ALL);
    }
}
