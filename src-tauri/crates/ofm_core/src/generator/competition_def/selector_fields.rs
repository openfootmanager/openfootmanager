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
    /// The competition the clubs come from, when the kind takes them from one.
    pub(super) fn effective_source(&self) -> Option<&str> {
        self.source_competition
            .as_deref()
            .filter(|_| self.kind.reads(SelectorField::SourceCompetition))
    }

    /// The competitions whose clubs are left out, when the kind leaves any out.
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
        resolve_definition_participants, validate_definitions_for_field,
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

    /// Three nations of three clubs, the nations in two regions. No two clubs are equally strong, and
    /// every English club is stronger than every French one, and those than the Brazilian.
    fn field() -> CompetitionField {
        let clubs = [("ENG", 900), ("FR", 800), ("BR", 700)];
        let clubs = clubs.into_iter().flat_map(|(nation, strongest)| {
            (1..=3).map(move |number| FieldClub {
                id: format!("{nation}-{number}"),
                nation: nation.to_string(),
                reputation: strongest - number,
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

    fn competition(id: &str, participants: serde_json::Value) -> serde_json::Value {
        json!({
            "id": id, "name": id, "type": "League", "scope": "Domestic",
            "format": {"kind": "LeagueTable"}, "participants": participants
        })
    }

    fn definitions(competitions: Vec<serde_json::Value>) -> CompetitionDefinitionFile {
        serde_json::from_value(json!({"competitions": competitions})).expect("a definition file")
    }

    /// The clubs `selector` picks, beside two leagues it may name.
    fn picked(selector: serde_json::Value) -> Vec<String> {
        let file = definitions(vec![
            competition("first", json!({"explicit": ["ENG-1", "FR-1", "BR-1"]})),
            competition("second", json!({"explicit": ["ENG-2", "FR-2", "BR-2"]})),
            competition("target", json!({"selector": selector})),
        ]);
        let mut clubs = resolve_definition_participants(&file, &field(), ReputationBasis::Stored);
        clubs.remove("target").expect("the target was resolved")
    }

    /// Given selectors for the strongest of a country, with and without a number and exclusions,
    ///       that also carry a region and a source
    /// When each is resolved
    /// Then only the country, the number and the exclusions decide the clubs.
    #[test]
    fn the_strongest_of_a_country_obey_the_number_and_the_exclusions() {
        let pick = |count: Option<u32>, excluded: &[&str]| {
            picked(json!({
                "kind": "topByReputation", "country": "ENG", "count": count,
                "excludeCompetitions": excluded, "region": "south-america",
                "sourceCompetition": "second"
            }))
        };

        assert_eq!(pick(Some(2), &[]), ["ENG-1", "ENG-2"]);
        assert_eq!(pick(None, &[]), ["ENG-1", "ENG-2", "ENG-3"]);
        assert_eq!(pick(Some(1), &["first"]), ["ENG-2"]);
    }

    /// Given selectors for every club of a country that also carry a number, a region and a source
    /// When each is resolved, with an exclusion and without
    /// Then only the country and the exclusion decide the clubs.
    #[test]
    fn every_club_of_a_country_is_picked_whatever_the_number() {
        let pick = |excluded: &[&str]| {
            picked(json!({
                "kind": "allInCountry", "country": "FR", "excludeCompetitions": excluded,
                "count": 1, "region": "south-america", "sourceCompetition": "second"
            }))
        };

        assert_eq!(pick(&[]), ["FR-1", "FR-2", "FR-3"]);
        assert_eq!(pick(&["first"]), ["FR-2", "FR-3"]);
    }

    /// Given selectors for every club of a region that also carry a number, a country and a source
    /// When each is resolved, with an exclusion and without
    /// Then only the region and the exclusion decide the clubs.
    #[test]
    fn every_club_of_a_region_is_picked_whatever_the_number() {
        let pick = |excluded: &[&str]| {
            picked(json!({
                "kind": "allInRegion", "region": "europe", "excludeCompetitions": excluded,
                "count": 1, "country": "BR", "sourceCompetition": "second"
            }))
        };

        assert_eq!(
            pick(&[]),
            ["ENG-1", "ENG-2", "ENG-3", "FR-1", "FR-2", "FR-3"]
        );
        assert_eq!(pick(&["first"]), ["ENG-2", "ENG-3", "FR-2", "FR-3"]);
    }

    /// Given selectors for the best of another competition that also exclude it and carry a country
    ///       and a region
    /// When each is resolved, with a number and without
    /// Then only the source and the number decide the clubs.
    #[test]
    fn the_best_of_a_competition_obey_the_source_and_the_number() {
        let pick = |source: &str, count: Option<u32>| {
            picked(json!({
                "kind": "championsOf", "sourceCompetition": source, "count": count,
                "excludeCompetitions": ["first"], "country": "BR", "region": "south-america"
            }))
        };

        assert_eq!(pick("first", Some(2)), ["ENG-1", "FR-1"]);
        assert_eq!(pick("first", None), ["ENG-1", "FR-1", "BR-1"]);
        assert_eq!(pick("second", Some(1)), ["ENG-2"]);
    }

    /// Given a cup for the best of a league, whose own selector still names the cup as a source its
    ///       kind does not read
    /// When the clubs of both are resolved
    /// Then the cup gets the league's clubs: neither waits for the other.
    #[test]
    fn an_ignored_source_makes_no_dependency() {
        let file = definitions(vec![
            competition(
                "cup-a",
                json!({"selector": {"kind": "championsOf", "sourceCompetition": "league-b"}}),
            ),
            competition(
                "league-b",
                json!({"selector": {
                    "kind": "allInCountry", "country": "ENG", "sourceCompetition": "cup-a"
                }}),
            ),
        ]);

        let clubs = resolve_definition_participants(&file, &field(), ReputationBasis::Stored);

        assert_eq!(clubs["cup-a"], ["ENG-1", "ENG-2", "ENG-3"]);
    }

    /// Given selectors whose ignored fields name a country, a region and competitions nobody defines
    /// When the definitions are validated
    /// Then nothing is refused: those fields change nothing.
    #[test]
    fn an_ignored_field_is_never_an_error() {
        let file = definitions(vec![
            competition(
                "league-a",
                json!({"selector": {
                    "kind": "allInCountry", "country": "ENG", "count": 0, "region": "deleted",
                    "sourceCompetition": "deleted"
                }}),
            ),
            competition(
                "cup-b",
                json!({"selector": {
                    "kind": "championsOf", "sourceCompetition": "league-a", "country": "deleted",
                    "region": "deleted", "excludeCompetitions": ["deleted"]
                }}),
            ),
        ]);

        let errors = validate_definitions_for_field(&file, &field(), ReputationBasis::Stored);

        assert!(errors.is_empty(), "{errors:?}");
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
