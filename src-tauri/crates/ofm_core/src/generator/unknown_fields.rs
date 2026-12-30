//! Fields a package file carries that no definition has: a typo, or a field of another entity.
//!
//! The parser skips such a field without a word, so its author sees a world that is not the one
//! they wrote (#595). It stays a warning, never an error: a package made for a later version of the
//! game may carry fields this one has not heard of.
//!
//! What was skipped is asked of the parser itself (`serde_ignored`) rather than worked out from the
//! field list, so every spelling a definition accepts, the older `short_name` included, is known
//! here without being listed again.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use serde::de::DeserializeOwned;
use serde_ignored::Path;
use serde_yaml::Value;

use super::package::{PackageError, WorldPackage};
use super::scaffold::EntityKind;
use super::schema_fields::{ANY_KEY, NAME_POOLS, schema_field_paths};

pub(super) const UNKNOWN_FIELD: &str = "be.warning.package.unknownField";
/// Its own code rather than an optional parameter: a sentence without a suggestion is another
/// sentence in every language.
pub(super) const UNKNOWN_FIELD_SUGGESTION: &str = "be.warning.package.unknownFieldSuggestion";
const OUTSIDE_ITEMS: &str = "be.warning.package.fieldOutsideItems";

/// The key every file names its entity with. It belongs to the file, not to the entity.
const SCHEMA_KEY: &str = "schema";

/// The unknown fields of a package's files, each with the number of entities that carry it: a typo
/// made in a list of players is made in all of them, and is one thing to fix.
#[derive(Debug, Default)]
pub(super) struct UnknownFields {
    fields: BTreeMap<UnknownField, Occurrences>,
    outside_items: BTreeSet<(String, String)>,
}

#[derive(Debug, Default)]
struct Occurrences {
    entities: usize,
    // A shared suggestion must work for every affected berth in the file.
    includes_cup_winner: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct UnknownField {
    file: String,
    schema: String,
    path: Vec<String>,
}

impl UnknownFields {
    /// Reads an entity, noting the fields it carries that `T` does not have. They are noted for an
    /// entity that cannot be read too: a misspelt required field is why it cannot.
    pub(super) fn parse<T: DeserializeOwned>(
        &mut self,
        value: Value,
        file: &str,
        schema: &str,
    ) -> Result<T, serde_yaml::Error> {
        let mut unknown = unknown_berth_rule_fields(&value, schema);
        let parsed = serde_ignored::deserialize(value, |path| {
            let mut names = Vec::new();
            collect_names(&path, &mut names);
            if !matches!(names.as_slice(), [name] if name == SCHEMA_KEY) {
                unknown.entry(names).or_default();
            }
        });
        for (path, cup_winner) in unknown {
            self.note(file, schema, path, cup_winner);
        }
        parsed
    }

    /// Notes the keys beside a file's `items` list that the format does not have.
    pub(super) fn note_beside_items(&mut self, container: &serde_yaml::Mapping, file: &str) {
        for key in container.keys().filter_map(Value::as_str) {
            if key != SCHEMA_KEY {
                self.outside_items
                    .insert((file.to_string(), key.to_string()));
            }
        }
    }

    fn note(&mut self, file: &str, schema: &str, path: Vec<String>, cup_winner: bool) {
        let field = UnknownField {
            file: file.to_string(),
            schema: schema.to_string(),
            path,
        };
        let count = self.fields.entry(field).or_default();
        count.entities += 1;
        count.includes_cup_winner |= cup_winner;
    }

    /// Takes over what another package's files carried: stacking does not make a typo right.
    pub(super) fn absorb(&mut self, other: UnknownFields) {
        self.outside_items.extend(other.outside_items);
        for (field, other_count) in other.fields {
            let count = self.fields.entry(field).or_default();
            count.entities += other_count.entities;
            count.includes_cup_winner |= other_count.includes_cup_winner;
        }
    }
}

/// One warning for each unknown field of each file, naming the field it was probably meant to be.
pub(super) fn unknown_field_warnings(package: &WorldPackage) -> Vec<PackageError> {
    package
        .unknown_fields
        .fields
        .iter()
        .map(|(field, count)| {
            let suggestion = suggestion_for(&field.schema, &field.path, count.includes_cup_winner);
            let code = match suggestion {
                Some(_) => UNKNOWN_FIELD_SUGGESTION,
                None => UNKNOWN_FIELD,
            };
            let warning = PackageError::new(code, &field.file)
                .with("field", display_path(&field.path))
                .with("entities", count.entities.to_string());
            match suggestion {
                Some(suggestion) => warning.with("suggestion", suggestion),
                None => warning,
            }
        })
        .chain(
            package
                .unknown_fields
                .outside_items
                .iter()
                .map(|(file, key)| {
                    PackageError::new(OUTSIDE_ITEMS, file)
                        .with("field", display_path(std::slice::from_ref(key)))
                }),
        )
        .collect()
}

fn display_path(names: &[String]) -> String {
    names
        .iter()
        .map(|name| name.replace('\\', r"\\").replace('.', r"\."))
        .collect::<Vec<_>>()
        .join(".")
}

/// The field names along a path, outermost first. A place in a list is not a field.
fn collect_names(path: &Path, names: &mut Vec<String>) {
    match path {
        Path::Root => {}
        Path::Seq { parent, .. }
        | Path::Some { parent }
        | Path::NewtypeStruct { parent }
        | Path::NewtypeVariant { parent } => collect_names(parent, names),
        Path::Map { parent, key } => {
            collect_names(parent, names);
            names.push(key.clone());
        }
    }
}

/// `BerthRule` is an internally tagged enum. serde reads one through a buffer of its own, so
/// nothing reports what was skipped inside it, and its keys are compared with the field list.
fn unknown_berth_rule_fields(competition: &Value, schema: &str) -> BTreeMap<Vec<String>, bool> {
    let mut unknown = BTreeMap::new();
    if schema != EntityKind::Competition.schema_name() {
        return unknown;
    }
    let Some(berths) = competition.get("berths").and_then(Value::as_sequence) else {
        return unknown;
    };
    let Some(known) = field_paths_of(schema) else {
        return unknown;
    };
    for rule in berths
        .iter()
        .filter_map(|berth| berth.get("rule").and_then(Value::as_mapping))
    {
        let cup_winner = rule.get("kind").and_then(Value::as_str) == Some("cupWinner");
        for key in rule.keys().filter_map(Value::as_str) {
            if !known.contains(&format!("berths.rule.{key}")) || !allowed_on_rule(key, cup_winner) {
                let path = vec!["berths".into(), "rule".into(), key.into()];
                *unknown.entry(path).or_default() |= cup_winner;
            }
        }
    }
    unknown
}

fn allowed_on_rule(key: &str, cup_winner: bool) -> bool {
    !cup_winner || key == "kind"
}

fn field_paths_of(schema: &str) -> Option<&'static [String]> {
    static PATHS: [OnceLock<Vec<String>>; EntityKind::ALL.len()] =
        [const { OnceLock::new() }; EntityKind::ALL.len()];
    EntityKind::ALL
        .iter()
        .zip(&PATHS)
        .find(|(kind, _)| kind.schema_name() == schema)
        .map(|(kind, paths)| paths.get_or_init(|| schema_field_paths(*kind)).as_slice())
}

/// The field `path` was probably meant to be: the closest one in the same place, if one is close
/// enough to be a typo or another way to write the same words.
fn suggestion_for(schema: &str, path: &[String], cup_winner: bool) -> Option<String> {
    let (name, place) = path.split_last()?;
    let known = field_paths_of(schema)?;
    let listed_place = match place {
        [pools, _country] if pools == NAME_POOLS => format!("{NAME_POOLS}.{ANY_KEY}"),
        _ => display_path(place),
    };
    let closest = known
        .iter()
        .map(|field| field.rsplit_once('.').unwrap_or(("", field.as_str())))
        .filter(|(field_place, _)| *field_place == listed_place)
        .filter(|(_, field)| *field != name.as_str() && allowed_on_rule(field, cup_winner))
        .map(|(_, field)| {
            let distance = strsim::damerau_levenshtein(&plain(name), &plain(field));
            (distance, field)
        })
        .min()
        .filter(|(distance, field)| *distance <= typo_allowance(field))
        .map(|(_, field)| field)?;
    Some(if place.is_empty() {
        closest.to_string()
    } else {
        format!("{}.{closest}", display_path(place))
    })
}

/// How many letters may be wrong in a field of this length for it still to be the likely one: one
/// in a short name, where two would make `pace` a guess for `age`, and two in a longer one.
fn typo_allowance(field: &str) -> usize {
    if field.len() < 6 { 1 } else { 2 }
}

/// A name without what only its style decides, so `first_name` and `FirstName` read as `firstName`.
fn plain(name: &str) -> String {
    name.chars()
        .filter(|letter| letter.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::generator::{
        is_unreadable, load_world_package, load_world_package_files, merge_world_packages,
        package_warnings,
    };

    /// A package directory holding `files`, loaded.
    fn loaded(files: &[(&str, &str)]) -> (WorldPackage, Vec<PackageError>) {
        loaded_with(files, load_world_package)
    }

    fn loaded_with(
        files: &[(&str, &str)],
        load: fn(&std::path::Path) -> (WorldPackage, Vec<PackageError>),
    ) -> (WorldPackage, Vec<PackageError>) {
        let dir = std::env::temp_dir().join(format!("ofm-unknown-{}", uuid::Uuid::new_v4()));
        for (name, body) in files {
            let path = dir.join(name);
            std::fs::create_dir_all(path.parent().expect("a folder")).expect("folder made");
            std::fs::write(path, body).expect("file written");
        }
        let loaded = load(&dir);
        std::fs::remove_dir_all(&dir).ok();
        loaded
    }

    /// (file, field, suggestion) of every unknown-field warning.
    fn unknown(package: &WorldPackage) -> Vec<(String, String, Option<String>)> {
        let param = |warning: &PackageError, name: &str| {
            warning
                .params
                .iter()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.clone())
        };
        package_warnings(package)
            .iter()
            .filter(|w| {
                matches!(
                    w.code.as_str(),
                    UNKNOWN_FIELD | UNKNOWN_FIELD_SUGGESTION | OUTSIDE_ITEMS
                )
            })
            .map(|w| {
                let suggestion = param(w, "suggestion");
                assert_eq!(suggestion.is_some(), w.code == UNKNOWN_FIELD_SUGGESTION);
                (
                    w.file.clone(),
                    param(w, "field").expect("the field"),
                    suggestion,
                )
            })
            .collect()
    }

    /// The unknown fields of one file, without its name.
    fn unknown_in(name: &str, body: &str) -> Vec<(String, Option<String>)> {
        unknown(&loaded(&[(name, body)]).0)
            .into_iter()
            .map(|(_, field, suggestion)| (field, suggestion))
            .collect()
    }

    fn found(field: &str, suggestion: Option<&str>) -> (String, Option<String>) {
        (field.to_string(), suggestion.map(str::to_string))
    }

    const COUNTRY: &str = r#"{"schema":"country","id":"ENG","name":"England","#;

    /// Given a country with a field the format has never had
    /// When the package is loaded
    /// Then it loads without an error, and a warning names the file and the field
    #[test]
    fn a_field_no_definition_has_is_a_warning_and_the_package_loads() {
        let (package, errors) =
            loaded(&[("c.json", &format!("{COUNTRY}\"anthem\":\"God Save\"}}"))]);

        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(package.countries.len(), 1);
        assert_eq!(
            unknown(&package),
            [("c.json".to_string(), "anthem".to_string(), None)]
        );
    }

    /// Given a country whose confederation is misspelt
    /// When its warnings are listed
    /// Then the warning names the field that was meant
    #[test]
    fn a_misspelt_field_names_the_one_that_was_meant() {
        assert_eq!(
            unknown_in("c.json", &format!("{COUNTRY}\"confedration\":\"x\"}}")),
            [found("confedration", Some("confederation"))]
        );
    }

    /// Given a long field missing two letters, when reported, then it still gets a suggestion.
    #[test]
    fn two_edits_are_close_enough_for_a_long_field() {
        assert_eq!(
            unknown_in("c.json", &format!("{COUNTRY}\"confedrtion\":\"x\"}}")),
            [found("confedrtion", Some("confederation"))]
        );
    }

    /// Given a long field missing three letters, when reported, then it gets no suggestion.
    #[test]
    fn three_edits_are_too_many_for_a_long_field() {
        assert_eq!(
            unknown_in("c.json", &format!("{COUNTRY}\"confedrton\":\"x\"}}")),
            [found("confedrton", None)]
        );
    }

    /// Given fields written in another style than the format's, one of them too many letters away to
    ///       pass for a typo
    /// When the warnings are listed
    /// Then each names the format's own spelling, in its own place
    #[test]
    fn a_field_in_another_style_names_the_formats_spelling() {
        assert_eq!(
            unknown_in(
                "comp.json",
                r#"{"schema":"competition","id":"l","name":"L","type":"League","scope":"Domestic",
                    "format":{"kind":"LeagueTable","best_third_qualifiers":4},
                    "participants":{"explicit":["a","b"]},"country_id":"ENG"}"#
            ),
            [
                found("country_id", Some("countryId")),
                found(
                    "format.best_third_qualifiers",
                    Some("format.bestThirdQualifiers")
                ),
            ]
        );
    }

    /// Given a name pool whose optional half is spelt as every other entity spells its fields
    /// When its warnings are listed
    /// Then the field is named with the country the author gave, and so is the suggestion
    #[test]
    fn a_name_pool_field_is_reported_under_its_country() {
        let fields = unknown_in(
            "n.json",
            r#"{"schema":"names","version":1,"description":"d",
                "pools":{"ENG":{"first_names":["A"],"last_names":["B"],"firstNames":["C"]}}}"#,
        );

        assert_eq!(
            fields,
            [found("pools.ENG.firstNames", Some("pools.ENG.first_names"))]
        );
    }

    /// Given literal dotted keys and a nested typo, when reported, then only the nested key
    /// suggests a nested field and all three warnings are distinct.
    #[test]
    fn a_dot_in_a_player_key_is_not_a_path_separator() {
        let mut player = serde_json::json!({
            "schema":"player", "id":"p", "name":"Pat", "attributes.pace":99, "attributes.pcae":98,
            "attributes": crate::generator::schema_fields::populated_definition(EntityKind::Player)["attributes"]
        });
        player["attributes"]["pcae"] = 97.into();
        let (package, _) = loaded(&[("p.json", &player.to_string())]);
        assert_eq!(package.players.len(), 1);
        assert_eq!(
            unknown(&package),
            [
                (
                    String::from("p.json"),
                    String::from("attributes.pcae"),
                    Some(String::from("attributes.pace"))
                ),
                (
                    String::from("p.json"),
                    String::from(r"attributes\.pace"),
                    None
                ),
                (
                    String::from("p.json"),
                    String::from(r"attributes\.pcae"),
                    None
                ),
            ]
        );
    }

    /// Given a short unknown field two letters away from a real one
    /// When its warnings are listed
    /// Then nothing is suggested: it would be a guess
    #[test]
    fn a_field_that_is_not_close_to_any_gets_no_suggestion() {
        assert_eq!(
            unknown_in("c.json", &format!("{COUNTRY}\"nome2\":\"x\"}}")),
            [found("nome2", None)]
        );
    }

    /// Given a club written with the older spellings the format still accepts
    /// When its warnings are listed
    /// Then there is none
    #[test]
    fn an_older_spelling_the_format_accepts_is_not_unknown() {
        let (package, errors) = loaded(&[(
            "t.json",
            r##"{"schema":"team","id":"a","name":"A","short_name":"AAA","city":"C","country":"ENG",
                "colors":{"primary":"#000000","secondary":"#ffffff"},"play_style":"Balanced",
                "stadium_name":"Park","reputation_range":[1,2],"finance_range":[1,2],
                "kit_pattern":"Solid"}"##,
        )]);

        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(package.teams[0].short_name, "AAA");
        assert!(unknown(&package).is_empty(), "{:?}", unknown(&package));
    }

    /// Given an unknown field in a berth's rule, which serde reads through its own buffer
    /// When its warnings are listed
    /// Then it is reported like any other
    #[test]
    fn an_unknown_field_of_a_berth_rule_is_reported() {
        assert_eq!(
            unknown_in(
                "comp.json",
                r#"{"schema":"competition","id":"l","name":"L","type":"League","scope":"Domestic",
                    "format":{"kind":"LeagueTable"},"participants":{"explicit":["a","b"]},
                    "berths":[{"target":"cup",
                               "rule":{"kind":"positionRange","from":1,"to":4,"form":2}}]}"#
            ),
            [found("berths.rule.form", Some("berths.rule.from"))]
        );
    }

    /// Given a cup winner with range keys and a typo for one of them
    /// When the cup loads, then all three warn without suggesting a range.
    #[test]
    fn a_cup_winner_neither_accepts_nor_suggests_a_range() {
        let (package, _) = loaded(&[(
            "cup.json",
            r#"{"schema":"competition","id":"c","name":"C","type":"Cup","scope":"Domestic",
            "format":{"kind":"Knockout"},"participants":{"explicit":["a","b"]},
            "berths":[{"target":"other","rule":{"kind":"cupWinner","from":1,"to":4,"form":2}}]}"#,
        )]);
        assert_eq!(package.competitions.len(), 1);
        assert_eq!(
            unknown(&package),
            ["form", "from", "to"]
                .map(|key| { ("cup.json".to_string(), format!("berths.rule.{key}"), None) })
        );
    }

    /// Given each kind of league berth, when loaded, then both endpoints are accepted.
    #[test]
    fn league_berths_accept_both_range_fields() {
        for kind in ["positionRange", "playoffWinner"] {
            let body =
                r#"{"schema":"competition","id":"l","name":"L","type":"League","scope":"Domestic",
                "format":{"kind":"LeagueTable"},"participants":{"explicit":["a","b"]},
                "berths":[{"target":"other","rule":{"kind":"KIND","from":1,"to":2}}]}"#
                    .replace("KIND", kind);
            let (package, _) = loaded(&[("league.json", &body)]);
            assert_eq!(package.competitions.len(), 1, "{kind}");
            assert!(unknown(&package).is_empty(), "{kind}");
        }
    }

    /// Given three countries in one file with the same unknown field, and a fourth in another file
    /// When the warnings are listed
    /// Then each file is reported once, with how many of its countries carry it
    #[test]
    fn a_field_repeated_through_a_list_is_one_warning() {
        let item = |id: &str| format!(r#"{{"id":"{id}","name":"{id}","anthem":"x"}}"#);
        let list = format!(
            r#"{{"schema":"country","items":[{},{},{}]}}"#,
            item("ENG"),
            item("ESP"),
            item("FRA")
        );
        let (package, _) = loaded(&[
            ("a.json", &list),
            (
                "b.json",
                r#"{"schema":"country","id":"ITA","name":"Italy","anthem":"x"}"#,
            ),
        ]);

        let counts: Vec<(String, (String, String))> = package_warnings(&package)
            .into_iter()
            .filter(|w| w.code == UNKNOWN_FIELD)
            .map(|w| (w.file, w.params[1].clone()))
            .collect();

        let entities = |count: &str| ("entities".to_string(), count.to_string());
        assert_eq!(
            counts,
            [
                ("a.json".to_string(), entities("3")),
                ("b.json".to_string(), entities("1"))
            ]
        );
    }

    /// Given either spelling of a club field, when placed beside items and then inside one,
    /// then only the misplaced spelling warns and moving it makes the value take effect.
    #[test]
    fn club_fields_belong_inside_items_under_either_spelling() {
        let team = r##""id":"a","name":"A","city":"C","country":"ENG","colors":{"primary":"#000000","secondary":"#ffffff"}"##;
        for key in ["shortName", "short_name"] {
            let misplaced = format!(r#"{{"schema":"team","{key}":"ABC","items":[{{{team}}}]}}"#);
            let fixed = format!(r#"{{"schema":"team","items":[{{{team},"{key}":"ABC"}}]}}"#);
            let (before, _) = loaded(&[("t.json", &misplaced)]);
            let (after, _) = loaded(&[("t.json", &fixed)]);
            assert!(before.teams[0].short_name.is_empty());
            assert_eq!(
                unknown(&before),
                [("t.json".to_string(), key.to_string(), None)]
            );
            assert!(
                package_warnings(&before)
                    .iter()
                    .any(|w| w.code == "be.warning.package.fieldOutsideItems")
            );
            assert_eq!(after.teams[0].short_name, "ABC");
            assert!(unknown(&after).is_empty());
        }
    }

    /// Given an empty list, when the wrapper has an extra key, then no entity count is claimed.
    #[test]
    fn a_wrapper_warning_has_no_entity_count() {
        let (package, _) = loaded(&[("c.json", r#"{"schema":"country","anthem":"x","items":[]}"#)]);
        let warnings = unknown_field_warnings(&package);
        assert_eq!(warnings.len(), 1);
        assert_eq!(
            warnings[0].params,
            [("field".to_string(), "anthem".to_string())]
        );
    }

    /// Given the same extra key beside and inside items, when reported, then only the item counts.
    #[test]
    fn a_wrapper_key_does_not_inflate_the_item_count() {
        let (package, _) = loaded(&[(
            "c.json",
            r#"{"schema":"country","anthem":"x",
            "items":[{"id":"ENG","name":"England","anthem":"y"}]}"#,
        )]);
        let warnings = unknown_field_warnings(&package);
        assert_eq!(warnings.len(), 2);
        let item = warnings
            .iter()
            .find(|w| w.code == UNKNOWN_FIELD)
            .expect("item");
        assert!(item.params.contains(&("entities".into(), "1".into())));
    }

    /// Given a key beside a file's `items` list, where nothing reads it
    /// When its warnings are listed
    /// Then it is reported, and `schema` and `items` are not
    #[test]
    fn a_key_beside_the_items_list_is_reported() {
        assert_eq!(
            unknown_in(
                "c.json",
                r#"{"schema":"country","season":2026,"items":[{"id":"ENG","name":"England"}]}"#
            ),
            [found("season", None)]
        );
    }

    /// Given a country whose required name is misspelt, so it cannot be read
    /// When the package is loaded
    /// Then the error stands, and the warning beside it names the field that was meant
    #[test]
    fn a_misspelt_required_field_is_named_beside_the_error() {
        let (package, errors) = loaded(&[(
            "c.json",
            r#"{"schema":"country","id":"ENG","nmae":"England"}"#,
        )]);

        assert_eq!(errors.len(), 1, "{errors:?}");
        assert_eq!(
            unknown(&package),
            [(
                "c.json".to_string(),
                "nmae".to_string(),
                Some("name".to_string())
            )]
        );
    }

    /// Given a package with an unknown field stacked with one that has none
    /// When the two are merged
    /// Then the warning is still there
    #[test]
    fn stacking_keeps_the_warning() {
        let (typo, _) = loaded(&[("c.json", &format!("{COUNTRY}\"anthem\":\"x\"}}"))]);
        let (clean, _) = loaded(&[(
            "d.json",
            r#"{"schema":"country","id":"ESP","name":"Spain"}"#,
        )]);

        let (merged, _) = merge_world_packages(vec![typo, clean]);

        assert_eq!(unknown(&merged).len(), 1);
    }

    fn loaded_definition(kind: EntityKind, sentinel: bool) -> WorldPackage {
        let mut entity = crate::generator::schema_fields::populated_definition(kind);
        entity["schema"] = kind.schema_name().into();
        if sentinel {
            entity["unknownSentinel"] = true.into();
        }
        // Populated fixtures include mutually exclusive options to exercise every spelling.
        let (package, errors) =
            loaded_with(&[("e.json", &entity.to_string())], load_world_package_files);
        assert!(errors.is_empty(), "{kind:?}: {errors:?}");
        assert!(
            package.meta.is_some() || !is_unreadable(&package),
            "{kind:?}"
        );
        package
    }

    /// Given an entity of every kind with every field the format has
    /// When it is read back
    /// Then no field is unknown, nested ones included
    #[test]
    fn no_field_of_the_format_is_unknown() {
        for kind in EntityKind::ALL {
            let package = loaded_definition(*kind, false);
            assert!(
                unknown(&package).is_empty(),
                "{kind:?}: {:?}",
                unknown(&package)
            );
        }
    }

    /// Given each populated definition with one extra key, when read, then only that key warns.
    #[test]
    fn every_schema_reports_an_unknown_sentinel() {
        for kind in EntityKind::ALL {
            assert_eq!(
                unknown(&loaded_definition(*kind, true)),
                [("e.json".to_string(), "unknownSentinel".to_string(), None)],
                "{kind:?}"
            );
        }
    }

    /// Given many player files, when looking up their field lists, then all share one allocation.
    #[test]
    fn player_files_reuse_the_same_schema_paths() {
        let first = field_paths_of("player").expect("player schema");
        assert!(!first.is_empty());
        for _ in 0..1000 {
            let next = field_paths_of("player").expect("player schema");
            assert_eq!(first.as_ptr(), next.as_ptr());
        }
    }

    /// Given the example packages the modding guide ships
    /// When each is loaded
    /// Then none has an unknown field
    #[test]
    fn the_shipped_examples_have_no_unknown_field() {
        let examples =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../docs/modding/examples");
        let mut checked = 0;
        for example in std::fs::read_dir(examples).expect("the examples") {
            let path = example.expect("an example").path();
            if path.is_dir() {
                let (package, _) = load_world_package(&path);
                assert!(
                    unknown(&package).is_empty(),
                    "{}: {:?}",
                    path.display(),
                    unknown(&package)
                );
                checked += 1;
            }
        }
        assert!(checked >= 3, "only {checked} examples were found");
    }
}
