//! Which fields of a participant selector each kind reads. The others load and change nothing, so
//! validation warns about them and the World Editor shows no control for them.

use super::{SelectorKind, SelectorSpec};

/// A field of [`SelectorSpec`] beside its kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectorField {
    Country,
    Region,
    Count,
    ExcludeCompetitions,
    SourceCompetition,
}

impl SelectorField {
    /// The field as a package writes it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Country => "country",
            Self::Region => "region",
            Self::Count => "count",
            Self::ExcludeCompetitions => "excludeCompetitions",
            Self::SourceCompetition => "sourceCompetition",
        }
    }
}

impl SelectorKind {
    /// Every kind. `selector_kind_all_lists_every_variant_once` fails until a new one is added.
    pub const ALL: [SelectorKind; 4] = [
        SelectorKind::TopByReputation,
        SelectorKind::AllInCountry,
        SelectorKind::AllInRegion,
        SelectorKind::ChampionsOf,
    ];

    /// The kind as a package writes it.
    pub fn name(self) -> &'static str {
        match self {
            Self::TopByReputation => "topByReputation",
            Self::AllInCountry => "allInCountry",
            Self::AllInRegion => "allInRegion",
            Self::ChampionsOf => "championsOf",
        }
    }

    /// The fields that decide which clubs the kind picks.
    pub fn fields(self) -> &'static [SelectorField] {
        match self {
            Self::TopByReputation => &[
                SelectorField::Country,
                SelectorField::Count,
                SelectorField::ExcludeCompetitions,
            ],
            Self::AllInCountry => &[SelectorField::Country, SelectorField::ExcludeCompetitions],
            Self::AllInRegion => &[SelectorField::Region, SelectorField::ExcludeCompetitions],
            // It ranks its source directly, without leaving out the clubs of other tables.
            Self::ChampionsOf => &[SelectorField::SourceCompetition, SelectorField::Count],
        }
    }

    fn reads(self, field: SelectorField) -> bool {
        self.fields().contains(&field)
    }
}

impl SelectorSpec {
    pub(super) fn effective_exclusions(&self) -> &[String] {
        if self.kind.reads(SelectorField::ExcludeCompetitions) {
            &self.exclude_competitions
        } else {
            &[]
        }
    }

    pub(super) fn participant_limit(&self) -> usize {
        match self.count {
            Some(count) if self.kind.reads(SelectorField::Count) => count as usize,
            _ => usize::MAX,
        }
    }

    /// The fields the author filled in that this kind does not read.
    pub(in crate::generator) fn ignored_fields(&self) -> Vec<SelectorField> {
        let written = |text: &Option<String>| text.as_ref().is_some_and(|text| !text.is_empty());
        [
            (SelectorField::Country, written(&self.country)),
            (SelectorField::Region, written(&self.region)),
            (SelectorField::Count, self.count.is_some()),
            (
                SelectorField::ExcludeCompetitions,
                !self.exclude_competitions.is_empty(),
            ),
            (
                SelectorField::SourceCompetition,
                written(&self.source_competition),
            ),
        ]
        .into_iter()
        .filter(|(field, is_written)| *is_written && !self.kind.reads(*field))
        .map(|(field, _)| field)
        .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::super::{
        CompetitionDefinitionFile, CompetitionField, FieldClub, ReputationBasis,
        resolve_definition_participants,
    };
    use super::*;
    use crate::generator::WorldRegionDefinition;
    use serde_json::json;

    /// A selector with every field filled in.
    fn complete(kind: SelectorKind) -> SelectorSpec {
        SelectorSpec {
            kind,
            country: Some("ENG".into()),
            region: Some("europe".into()),
            count: Some(2),
            exclude_competitions: vec!["first".into()],
            source_competition: Some("first".into()),
        }
    }

    /// Three nations of three clubs, the nations in two regions.
    fn field() -> CompetitionField {
        let clubs = ["ENG", "FR", "BR"].into_iter().flat_map(|nation| {
            (1..=3).map(move |number| FieldClub {
                id: format!("{nation}-{number}"),
                nation: nation.to_string(),
                reputation: 900 - number,
                anonymous: false,
            })
        });
        let region = |id: &str, countries: &[&str]| WorldRegionDefinition {
            id: id.to_string(),
            name: id.to_string(),
            country_codes: countries.iter().map(|code| code.to_string()).collect(),
        };
        CompetitionField::new(
            clubs.collect(),
            vec![
                region("europe", &["ENG", "FR"]),
                region("south-america", &["BR"]),
            ],
        )
    }

    /// The clubs `selector` picks, beside two leagues it may name.
    fn picked(selector: &SelectorSpec) -> Vec<String> {
        let competition = |id: &str, participants: serde_json::Value| {
            json!({
                "id": id, "name": id, "type": "League", "scope": "Domestic",
                "format": {"kind": "LeagueTable"}, "participants": participants
            })
        };
        let file: CompetitionDefinitionFile = serde_json::from_value(json!({"competitions": [
            competition("first", json!({"explicit": ["ENG-1", "FR-1", "BR-1"]})),
            competition("second", json!({"explicit": ["ENG-2", "FR-2", "BR-2"]})),
            competition("target", json!({"selector": selector})),
        ]}))
        .expect("a definition file");
        let mut clubs = resolve_definition_participants(&file, &field(), ReputationBasis::Stored);
        clubs.remove("target").expect("the target was resolved")
    }

    /// Given each kind with every field filled in
    /// When one field at a time gets another value
    /// Then the clubs picked change exactly for the fields the kind says it reads.
    #[test]
    fn a_kind_reads_exactly_the_fields_it_lists() {
        for kind in SelectorKind::ALL {
            for field in [
                SelectorField::Country,
                SelectorField::Region,
                SelectorField::Count,
                SelectorField::ExcludeCompetitions,
                SelectorField::SourceCompetition,
            ] {
                let mut changed = complete(kind);
                match field {
                    SelectorField::Country => changed.country = Some("FR".into()),
                    SelectorField::Region => changed.region = Some("south-america".into()),
                    SelectorField::Count => changed.count = Some(1),
                    SelectorField::ExcludeCompetitions => changed.exclude_competitions.clear(),
                    SelectorField::SourceCompetition => {
                        changed.source_competition = Some("second".into());
                    }
                }

                assert_eq!(
                    picked(&changed) != picked(&complete(kind)),
                    kind.fields().contains(&field),
                    "{kind:?} {field:?}"
                );
            }
        }
    }

    /// Given the list of every kind and an exhaustive numbering of the enum's variants
    /// When the list is checked against it
    /// Then it has one entry per number, in order.
    #[test]
    fn selector_kind_all_lists_every_variant_once() {
        fn number(kind: &SelectorKind) -> usize {
            match kind {
                SelectorKind::TopByReputation => 0,
                SelectorKind::AllInCountry => 1,
                SelectorKind::AllInRegion => 2,
                SelectorKind::ChampionsOf => 3,
            }
        }

        let numbers: Vec<usize> = SelectorKind::ALL.iter().map(number).collect();

        assert_eq!(numbers, vec![0, 1, 2, 3]);
    }

    /// Given a selector of each kind with every field filled in
    /// When it is written to a package
    /// Then the kind and the fields carry the names this module gives them.
    #[test]
    fn kinds_and_fields_are_named_as_a_package_writes_them() {
        for kind in SelectorKind::ALL {
            let written = serde_json::to_value(complete(kind)).expect("a selector");
            let written = written.as_object().expect("an object");

            assert_eq!(written["kind"], kind.name());
            let named = complete(kind).ignored_fields();
            let mut names: Vec<&str> = named
                .iter()
                .chain(kind.fields())
                .map(|f| f.name())
                .collect();
            names.push("kind");
            names.sort_unstable();
            let mut keys: Vec<&str> = written.keys().map(String::as_str).collect();
            keys.sort_unstable();
            assert_eq!(names, keys, "{kind:?}");
        }
    }
}
