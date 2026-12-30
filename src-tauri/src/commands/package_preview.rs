use ofm_core::generator::package::preview_participant_count as preview_participant_count_internal;
use ofm_core::generator::{CompetitionDefinition, ConfederationDef, CountryDef, TeamDef};

/// How many clubs the competition `id` would really get from the project as it stands, resolved as
/// the game resolves it when a world is created. `None` when `competitions` has no such id, or
/// it selects from one that can't be resolved.
#[tauri::command]
pub fn preview_participant_count(
    id: String,
    teams: Vec<TeamDef>,
    countries: Vec<CountryDef>,
    confederations: Vec<ConfederationDef>,
    competitions: Vec<CompetitionDefinition>,
) -> Option<usize> {
    preview_participant_count_internal(&id, teams, countries, confederations, competitions)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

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
        let definition = |id: &str, participants: serde_json::Value| {
            serde_json::from_value(json!({
                "id": id, "name": id, "type": "League", "scope": "Domestic",
                "format": {"kind": "LeagueTable"}, "participants": participants
            }))
            .unwrap()
        };
        let target = definition(
            "target",
            json!({"selector":{
                "kind":"topByReputation", "country":"ENG","count":8, "excludeCompetitions":["first"]
            }}),
        );
        let first = definition("first", json!({"explicit":["0"]}));
        assert_eq!(
            preview_participant_count("target".into(), teams, vec![], vec![], vec![target, first]),
            Some(1)
        );
    }
}
