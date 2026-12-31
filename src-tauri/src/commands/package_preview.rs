use ofm_core::generator::package::preview_participant_count as preview_participant_count_internal;
use ofm_core::generator::{CompetitionDefinition, ConfederationDef, CountryDef, TeamDef};

/// How many clubs the competition `id` would really get from the project as it stands, resolved as
/// the game resolves it when a world is created. Missing or duplicate IDs and patch selectors
/// have no count. For missing or cyclic dependencies the resolver uses available clubs only.
#[tauri::command]
pub fn preview_participant_count(
    id: String,
    package_type: String,
    teams: Vec<TeamDef>,
    countries: Vec<CountryDef>,
    confederations: Vec<ConfederationDef>,
    competitions: Vec<CompetitionDefinition>,
) -> Option<usize> {
    preview_participant_count_internal(
        &id,
        &package_type,
        teams,
        countries,
        confederations,
        competitions,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn definition(id: &str, participants: serde_json::Value) -> CompetitionDefinition {
        serde_json::from_value(json!({
            "id": id, "name": id, "type": "League", "scope": "Domestic",
            "format": {"kind": "LeagueTable"}, "participants": participants
        }))
        .unwrap()
    }

    fn preview(kind: &str, competitions: Vec<CompetitionDefinition>) -> Option<usize> {
        preview_participant_count(
            "cup".into(),
            kind.into(),
            vec![],
            vec![],
            vec![],
            competitions,
        )
    }

    fn champions(id: &str, source: &str) -> CompetitionDefinition {
        definition(
            id,
            json!({"selector":{"kind":"championsOf","sourceCompetition":source}}),
        )
    }

    /// Given a patch without its base, when ranking English clubs, then the count is unknown.
    #[test]
    fn a_patch_cannot_count_clubs_selected_from_its_base() {
        let cup = definition(
            "cup",
            json!({"selector":{"kind":"topByReputation","country":"ENG","count":20}}),
        );
        assert_eq!(preview("patch", vec![cup]), None);
    }

    /// Given a patch cup, when drawing from another competition, then its count needs the base.
    #[test]
    fn a_patch_cannot_count_qualifiers_from_another_competition() {
        assert_eq!(preview("patch", vec![champions("cup", "league")]), None);
    }

    /// Given a patch naming its clubs, when previewed, then the list needs no base.
    #[test]
    fn a_patch_can_count_explicit_clubs() {
        let cup = definition("cup", json!({"explicit":["a","b"]}));
        assert_eq!(preview("patch", vec![cup]), Some(2));
    }

    /// Given a draft with a duplicate id, when resolved, then neither list can stand for both.
    #[test]
    fn a_duplicate_competition_id_has_no_count() {
        let first = definition("cup", json!({"explicit":["a","b"]}));
        let other = definition("cup", json!({"explicit":["c"]}));
        assert_eq!(preview("database", vec![first, other]), None);
    }

    /// Given a missing source, when a database cup requests champions, then none are available.
    #[test]
    fn a_missing_source_uses_the_resolvers_empty_field() {
        assert_eq!(
            preview("database", vec![champions("cup", "missing")]),
            Some(0)
        );
    }

    /// Given a cycle, when both sources are pending, then the resolver uses its fallback.
    #[test]
    fn a_selector_cycle_falls_back_to_available_clubs() {
        assert_eq!(
            preview(
                "database",
                vec![champions("cup", "other"), champions("other", "cup")]
            ),
            Some(0)
        );
    }

    /// Given more places than eligible clubs and a prior competition,
    /// when previewing a selector, then only eligible unclaimed clubs count.
    #[test]
    fn preview_counts_resolved_clubs_instead_of_the_selector_limit() {
        let teams = ["ENG", "ENG", "BR"]
            .into_iter()
            .enumerate()
            .map(|(i, country)| {
                serde_json::from_value(json!({
                    "id": i.to_string(), "name": "Team", "city": "Town", "country": country,
                    "colors": {"primary": "#000000", "secondary": "#ffffff"}
                }))
                .unwrap()
            })
            .collect();
        let target = definition(
            "target",
            json!({"selector":{
                "kind":"topByReputation", "country":"ENG","count":8, "excludeCompetitions":["first"]
            }}),
        );
        let first = definition("first", json!({"explicit":["0"]}));
        assert_eq!(
            preview_participant_count(
                "target".into(),
                "database".into(),
                teams,
                vec![],
                vec![],
                vec![target, first]
            ),
            Some(1)
        );
    }
}
