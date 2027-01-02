//! The fields a package file may carry, nested ones included, read from the definitions themselves.
//!
//! One fully populated instance of every definition is written out here and its serialized keys are
//! the list. The struct literals are exhaustive on purpose (no `..Default::default()`): adding a
//! field to a definition stops this module compiling until it is added here, and then the
//! templates, `ofm-cli schema` and `docs/modding/SCHEMA_REFERENCE.md` are each checked against it.
//!
//! Every value is populated rather than defaulted because many fields carry `skip_serializing_if`:
//! a default instance would leave out exactly the optional fields most likely to be forgotten.

use std::collections::{BTreeSet, HashMap};

use domain::competition_calendar::{CalendarDate, DivisionIdentity, SeasonCalendar, SeasonPhase};
use domain::league::{Berth, BerthRule, CompetitionFormat, CompetitionScope, CompetitionType};
use domain::player::{PlayerAttributes, Position};
use domain::staff::{CoachingSpecialization, StaffAttributes, StaffRole};
use serde::Serialize;
use serde_json::Value;

use super::competition_def::{
    CompetitionDefinition, FormatDef, ParticipantSpec, SelectorKind, SelectorSpec,
};
use super::definitions::{NamePool, NamesDefinition, TeamColorsDef, TeamDef};
use super::package::{
    ConfederationDef, CountryDef, FallbackLeagueConfig, PlayerCareerEntryDef, PlayerDef, StaffDef,
    WorldMetaDef,
};
use super::scaffold::EntityKind;

/// The one map in the format: country code to name pool.
pub(super) const NAME_POOLS: &str = "pools";

/// Stands for the country code in a name-pool path.
pub(super) const ANY_KEY: &str = "*";

/// Every field of an entity of `kind`, as a dotted path in the spelling a package file uses:
/// `format.groupSize`, `careerHistory.teamName`, `pools.*.first_names`. A list adds nothing to the
/// path. Sorted.
pub fn schema_field_paths(kind: EntityKind) -> Vec<String> {
    field_paths(&populated_definition(kind))
        .into_iter()
        .collect()
}

/// The field paths of one entity as written, spelled as [`schema_field_paths`] spells them.
pub(super) fn field_paths(entity: &Value) -> BTreeSet<String> {
    let mut paths = BTreeSet::new();
    collect_paths(entity, "", &mut paths);
    paths
}

fn collect_paths(value: &Value, prefix: &str, paths: &mut BTreeSet<String>) {
    match value {
        // The keys of `pools` are country codes the author chooses, not fields.
        Value::Object(pools) if prefix == NAME_POOLS => {
            for pool in pools.values() {
                collect_paths(pool, &format!("{NAME_POOLS}.{ANY_KEY}"), paths);
            }
        }
        Value::Object(fields) => {
            for (name, value) in fields {
                let path = if prefix.is_empty() {
                    name.clone()
                } else {
                    format!("{prefix}.{name}")
                };
                collect_paths(value, &path, paths);
                paths.insert(path);
            }
        }
        Value::Array(items) => {
            for item in items {
                collect_paths(item, prefix, paths);
            }
        }
        _ => {}
    }
}

/// The definition of `kind` with every field filled in, as a package file would hold it.
pub(super) fn populated_definition(kind: EntityKind) -> Value {
    match kind {
        EntityKind::World => as_json(&populated_world()),
        EntityKind::Team => as_json(&populated_team()),
        EntityKind::Player => as_json(&populated_player()),
        EntityKind::Staff => as_json(&populated_staff()),
        EntityKind::Confederation => as_json(&ConfederationDef {
            id: "europe".into(),
            name: "Europe".into(),
        }),
        EntityKind::Country => as_json(&CountryDef {
            id: "ENG".into(),
            name: "England".into(),
            confederation: "europe".into(),
        }),
        EntityKind::Competition => as_json(&populated_competition()),
        EntityKind::Names => as_json(&NamesDefinition {
            version: 1,
            description: "Sample pools".into(),
            pools: HashMap::from([(
                "ENG".to_string(),
                NamePool {
                    first_names: vec!["James".into()],
                    last_names: vec!["Smith".into()],
                },
            )]),
        }),
    }
}

/// Plain data with string keys always serializes; if it ever did not, every field would be missing
/// and the parity tests would say so.
fn as_json(definition: &impl Serialize) -> Value {
    serde_json::to_value(definition).unwrap_or_default()
}

pub(super) fn populated_world() -> WorldMetaDef {
    WorldMetaDef {
        id: "sample".into(),
        name: "Sample".into(),
        description: "A sample".into(),
        default_followed_regions: vec!["europe".into()],
        default_followed_competitions: vec!["sample".into()],
        base_year: Some(1962),
        version: "1.0.0".into(),
        author: "Author".into(),
        format_version: 1,
        license: "CC-BY-4.0".into(),
        game_min_version: "0.3.0".into(),
        package_type: "database".into(),
        logo: Some("assets/images/logo.png".into()),
        fallback_league: Some(FallbackLeagueConfig {
            name: Some("Sample League".into()),
            legs: Some(2),
            scope: Some(CompetitionScope::Domestic),
        }),
    }
}

fn populated_team() -> TeamDef {
    TeamDef {
        id: "sample".into(),
        name: "Sample".into(),
        short_name: "SAM".into(),
        city: "City".into(),
        country: "ENG".into(),
        colors: TeamColorsDef {
            primary: "#cc0000".into(),
            secondary: "#ffffff".into(),
        },
        play_style: "Balanced".into(),
        stadium_name: "Sample Arena".into(),
        reputation_range: Some([300, 900]),
        finance_range: Some([500_000, 10_000_000]),
        logo: Some("assets/images/sample.png".into()),
        kit_pattern: Some("Solid".into()),
        founded_year: Some(1900),
    }
}

fn populated_player() -> PlayerDef {
    PlayerDef {
        id: "sample".into(),
        name: "Sample Player".into(),
        first_name: "Sample".into(),
        last_name: "Player".into(),
        club: "club-id".into(),
        nationality: "ENG".into(),
        position: Position::default(),
        date_of_birth: Some("1995-01-01".into()),
        age: Some(30),
        overall: Some(70),
        potential: Some(90),
        attributes: Some(populated_player_attributes()),
        photo: Some("assets/images/sample.png".into()),
        footedness: Some("Right".into()),
        youth: true,
        // The validator refuses `contractEnd` and `contractLength` together. Both are here only so
        // that each is listed; this instance is never validated.
        contract_start: Some("2024-07-01".into()),
        contract_end: Some("2028-06-30".into()),
        contract_length: Some(3),
        wage: Some(10_000),
        value: Some(5_000_000),
        weak_foot: Some(3),
        alternate_positions: vec![Position::LeftWinger],
        condition: Some(90),
        morale: Some(70),
        career_history: vec![PlayerCareerEntryDef {
            season: 2020,
            team_id: Some("club-id".into()),
            team_name: "Sample FC".into(),
            appearances: 30,
            goals: 10,
            assists: 5,
        }],
    }
}

fn populated_player_attributes() -> PlayerAttributes {
    PlayerAttributes {
        pace: 50,
        stamina: 50,
        strength: 50,
        agility: 50,
        passing: 50,
        shooting: 50,
        tackling: 50,
        dribbling: 50,
        defending: 50,
        positioning: 50,
        vision: 50,
        decisions: 50,
        composure: 50,
        aggression: 50,
        teamwork: 50,
        leadership: 50,
        handling: 50,
        reflexes: 50,
        aerial: 50,
    }
}

fn populated_staff() -> StaffDef {
    StaffDef {
        id: "sample".into(),
        first_name: "Sample".into(),
        last_name: "Staffer".into(),
        club: "club-id".into(),
        nationality: "ENG".into(),
        role: StaffRole::Coach,
        attributes: Some(StaffAttributes {
            coaching: 10,
            judging_ability: 10,
            judging_potential: 10,
            physiotherapy: 10,
        }),
        specialization: Some(CoachingSpecialization::Fitness),
        date_of_birth: Some("1975-01-01".into()),
        age: Some(50),
        known_as: Some("Sam Staffer".into()),
    }
}

fn populated_competition() -> CompetitionDefinition {
    CompetitionDefinition {
        id: "sample".into(),
        name: "Sample League".into(),
        r#type: CompetitionType::League,
        scope: CompetitionScope::Domestic,
        region_id: Some("europe".into()),
        country_id: Some("ENG".into()),
        required_region_ids: vec!["europe".into()],
        priority: 1,
        format: FormatDef {
            kind: CompetitionFormat::GroupAndKnockout,
            legs: Some(2),
            group_size: Some(4),
            qualifiers_per_group: Some(2),
            best_third_qualifiers: Some(0),
        },
        participants: ParticipantSpec {
            explicit: Some(vec!["club-id".into()]),
            selector: Some(SelectorSpec {
                kind: SelectorKind::ChampionsOf,
                country: Some("ENG".into()),
                region: Some("europe".into()),
                count: Some(4),
                exclude_competitions: vec!["other".into()],
                source_competition: Some("other".into()),
            }),
        },
        berths: vec![Berth {
            target: "other".into(),
            rule: BerthRule::PositionRange { from: 1, to: 4 },
            fallback_to: Some("another".into()),
        }],
        season_start_month: Some(8),
        season_start_day: Some(1),
        name_key: Some("competition.sample".into()),
        logo: Some("assets/images/sample.png".into()),
        calendar: Some(SeasonCalendar {
            division: Some(DivisionIdentity {
                family_id: "sample-league".into(),
                tier: 1,
                phase: SeasonPhase::Annual,
            }),
            window_end: Some(CalendarDate { month: 6, day: 30 }),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Given fields that sit inside an object, inside a list, and under a key the author chooses
    /// When the fields of their entities are listed
    /// Then each is there by its full path, in the spelling a package file uses
    #[test]
    fn nested_fields_are_listed_by_path() {
        for (kind, path) in [
            (EntityKind::Competition, "format.groupSize"),
            (EntityKind::Competition, "berths.rule.from"),
            (
                EntityKind::Competition,
                "participants.selector.excludeCompetitions",
            ),
            (EntityKind::Player, "careerHistory.teamName"),
            (EntityKind::Player, "attributes.pace"),
            (EntityKind::Names, "pools.*.first_names"),
            (EntityKind::World, "fallbackLeague.legs"),
        ] {
            let paths = schema_field_paths(kind);
            assert!(paths.iter().any(|known| known == path), "{path}: {paths:?}");
        }
    }

    /// Given the documented name-pool country "ENG" used to fill the instance
    /// When the fields are listed
    /// Then it is not among them: a country code is the author's own key
    #[test]
    fn a_country_code_is_not_a_field() {
        let paths = schema_field_paths(EntityKind::Names);

        assert!(!paths.iter().any(|path| path.contains("ENG")), "{paths:?}");
    }
}
