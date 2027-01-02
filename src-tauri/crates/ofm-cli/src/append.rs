use colored::Colorize;
use ofm_core::generator::{append_package_entity, EntityKind};
use std::path::Path;

pub(super) fn append_to_file(
    dir: &Path,
    sub: &str,
    filename: &str,
    kind: EntityKind,
    name: Option<&str>,
) -> i32 {
    if filename.is_empty() || filename.contains(['/', '\\']) || filename.contains("..") {
        eprintln!(
            "{} --append-to must be a plain filename inside {sub}/",
            "error:".red().bold()
        );
        return 1;
    }
    let target = dir.join(sub).join(filename);
    if !target.exists() {
        eprintln!(
            "{} File not found: {}",
            "error:".red().bold(),
            target.display()
        );
        return 1;
    }
    if let Err(error) = append_package_entity(&target, kind, name) {
        eprintln!("{} {error}", "error:".red().bold());
        return 1;
    }
    println!(
        "{} Appended {} to {}",
        "✓".green().bold(),
        kind.schema_name(),
        target.display()
    );
    0
}

#[cfg(test)]
mod tests {
    use crate::tests::scratch_dir;
    use crate::{cmd_add, EntityKind};
    use ofm_core::generator::{
        load_world_package, new_package_meta, package_warnings, scaffold_package, WorldPackage,
    };
    use serde_json::{json, Value};
    use std::fs;
    use std::path::{Path, PathBuf};

    fn package_with(file: &str, text: &str) -> PathBuf {
        let dir = scratch_dir(&format!("append-{:?}", std::thread::current().id()));
        let meta = new_package_meta("Package A", "Author A", "1.0.0", "database", 2037);
        scaffold_package(&dir, &meta).unwrap();
        fs::write(dir.join(file), text).unwrap();
        dir
    }

    fn reload(dir: &Path) -> WorldPackage {
        let (package, errors) = load_world_package(dir);
        assert!(errors.is_empty(), "{errors:?}");
        package
    }

    fn add_player(dir: &Path, file: &str) -> i32 {
        cmd_add(
            &EntityKind::Player,
            Some("Player B"),
            Some(dir),
            Some(file),
            "json",
        )
    }

    /// Given a single JSON player, when another is added, then both load and
    /// every original field stays on the first player in the author's order.
    #[test]
    fn appending_to_one_json_player_keeps_both_players_and_their_fields() {
        let dir = package_with(
            "players/a.json",
            r#"{"schema":"player","name":"Player A","id":"a","overall":83,"extra":{"z":1,"a":2}}"#,
        );
        assert_eq!(add_player(&dir, "a.json"), 0);
        let package = reload(&dir);
        let text = fs::read_to_string(dir.join("players/a.json")).unwrap();
        fs::remove_dir_all(dir).unwrap();

        assert_eq!(package.players.len(), 2);
        assert_eq!(package.players[0].name, "Player A");
        assert_eq!(package.players[0].overall, Some(83));
        assert_eq!(package.players[1].id, "player-b");
        assert!(!package_warnings(&package)
            .iter()
            .any(|warning| warning.code == "be.warning.package.fieldOutsideItems"));
        let file: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(file.as_object().unwrap().len(), 2);
        assert_eq!(file["schema"], "player");
        assert_eq!(
            file["items"][0],
            json!({"name":"Player A","id":"a","overall":83,"extra":{"z":1,"a":2}})
        );
        assert_eq!(file["items"][1]["id"], "player-b");
        assert!(text.find("\"name\"").unwrap() < text.find("\"id\"").unwrap());
        assert!(text.find("\"z\"").unwrap() < text.find("\"a\":").unwrap());
    }

    /// Given a list in a different order from the loader's, when a player is
    /// appended, then only the last entry is new and file fields stay in place.
    #[test]
    fn appending_to_a_list_keeps_the_file_fields_and_item_order() {
        for (filename, original) in [
            (
                "list.json",
                r#"{"schema":"player","items":[{"id":"z","extra":7},{"id":"a"}],"note":"keep"}"#,
            ),
            (
                "list.yml",
                "schema: player\nitems:\n- id: z\n  extra: 7\n- id: a\nnote: keep\n",
            ),
        ] {
            let path = format!("players/{filename}");
            let dir = package_with(&path, original);
            assert_eq!(add_player(&dir, filename), 0);
            let package = reload(&dir);
            let text = fs::read_to_string(dir.join(path)).unwrap();
            fs::remove_dir_all(dir).unwrap();

            assert_eq!(package.players.len(), 3);
            let mut file: Value = serde_yaml::from_str(&text).unwrap();
            let items = file["items"].as_array_mut().unwrap();
            assert_eq!(items.pop().unwrap()["id"], "player-b");
            assert_eq!(file, serde_yaml::from_str::<Value>(original).unwrap());
            assert!(text.find("schema").unwrap() < text.find("items").unwrap());
            assert!(text.find("items").unwrap() < text.find("note").unwrap());
        }
    }

    /// Given a file with its own pools, when names are appended, then the
    /// original pools stay at the top and the loader reads both sets.
    #[test]
    fn appending_names_keeps_top_level_pools_and_loads_the_new_pool() {
        let json = r#"{"schema":"names","description":"Pool A","pools":{"AAA":{"first_names":["Ari"],"last_names":["Vale"]}}}"#;
        let yaml = "schema: names
description: Pool A
pools:
  AAA:
    first_names: [Ari]
    last_names: [Vale]
";
        for (filename, original) in [("a.json", json), ("a.yaml", yaml)] {
            let path = format!("names/{filename}");
            let dir = package_with(&path, original);
            assert_eq!(
                cmd_add(
                    &EntityKind::Names,
                    Some("Pool B"),
                    Some(&dir),
                    Some(filename),
                    "json"
                ),
                0
            );
            let names = reload(&dir).names.unwrap();
            let text = fs::read_to_string(dir.join(path)).unwrap();
            fs::remove_dir_all(dir).unwrap();

            assert_eq!(names.description, "Pool A");
            assert_eq!(names.pools.len(), 2);
            assert_eq!(names.pools["AAA"].first_names, ["Ari"]);
            assert_eq!(names.pools["AAA"].last_names, ["Vale"]);
            assert!(names.pools["ENG"].is_usable());
            let file: Value = serde_yaml::from_str(&text).unwrap();
            assert_eq!(
                file["pools"],
                serde_yaml::from_str::<Value>(original).unwrap()["pools"]
            );
            assert_eq!(file["items"].as_array().unwrap().len(), 1);
            assert_eq!(file["items"][0]["description"], "Pool B name pools");
        }
    }

    /// Given a country file in the players folder, when a player is added,
    /// then the command refuses and the same country still loads.
    #[test]
    fn appending_a_different_kind_leaves_the_file_byte_for_byte() {
        for (filename, original) in [
            (
                "a.json",
                r#"{"schema":"country","items":[{"id":"AAA","name":"Country A"}]}"#,
            ),
            ("a.yml", "schema: country\nid: AAA\nname: Country A\n"),
        ] {
            let path = format!("players/{filename}");
            let dir = package_with(&path, original);
            assert_eq!(add_player(&dir, filename), 1);
            assert_eq!(fs::read_to_string(dir.join(path)).unwrap(), original);
            let package = reload(&dir);
            fs::remove_dir_all(dir).unwrap();
            assert_eq!(package.countries[0].id, "AAA");
            assert!(package.players.is_empty());
        }
    }

    /// Given a YAML player, when the default JSON command appends a player,
    /// then both load and the file keeps YAML syntax and field order.
    #[test]
    fn appending_to_one_yaml_player_keeps_both_players_in_readable_yaml() {
        let dir = package_with(
            "players/a.yaml",
            "schema: player\nname: Player A\nid: a\nextra: '007'\noverall: 86\n",
        );
        assert_eq!(add_player(&dir, "a.yaml"), 0);
        let package = reload(&dir);
        let text = fs::read_to_string(dir.join("players/a.yaml")).unwrap();
        fs::remove_dir_all(dir).unwrap();

        assert_eq!(package.players.len(), 2);
        assert_eq!(package.players[0].overall, Some(86));
        assert_eq!(package.players[1].id, "player-b");
        assert!(
            text.starts_with("schema: player\nitems:\n- name: Player A\n  id: a\n"),
            "{text}"
        );
        let file: Value = serde_yaml::from_str(&text).unwrap();
        assert_eq!(
            file["items"][0],
            json!({"name":"Player A","id":"a","extra":"007","overall":86})
        );
        assert_eq!(file["items"][1]["id"], "player-b");
    }

    /// Given a blocked staging path, when a write fails, then the original
    /// player file stays intact and still loads.
    #[test]
    fn a_failed_append_leaves_the_original_player_file_intact() {
        let original = "schema: player\nid: a\nname: Player A\n";
        let dir = package_with("players/a.yml", original);
        fs::create_dir(dir.join("players/a.yml.tmp")).unwrap();
        assert_eq!(add_player(&dir, "a.yml"), 1);
        assert_eq!(
            fs::read_to_string(dir.join("players/a.yml")).unwrap(),
            original
        );
        let package = reload(&dir);
        fs::remove_dir_all(dir).unwrap();
        assert_eq!(package.players.len(), 1);
        assert_eq!(package.players[0].id, "a");
    }

    /// Given a staging file a crash left behind, when a player is added, then both players load and
    /// the leftover is gone.
    #[test]
    fn an_append_replaces_a_leftover_staging_file() {
        let original = r#"{"schema":"player","id":"a","name":"Player A"}"#;
        let dir = package_with("players/a.json", original);
        let staging = dir.join("players/a.json.tmp");
        fs::write(&staging, "{").unwrap();
        assert_eq!(add_player(&dir, "a.json"), 0);
        assert!(!staging.exists());
        assert_eq!(reload(&dir).players.len(), 2);
        fs::remove_dir_all(dir).unwrap();
    }

    /// Given no schema, when a player is appended, then the command leaves the file alone.
    #[test]
    fn appending_without_a_schema_is_refused() {
        let original = r#"{"id":"a","name":"Player A"}"#;
        let dir = package_with("players/a.json", original);
        assert_eq!(add_player(&dir, "a.json"), 1);
        assert_eq!(
            fs::read_to_string(dir.join("players/a.json")).unwrap(),
            original
        );
        let (package, errors) = load_world_package(&dir);
        assert!(package.players.is_empty());
        assert!(errors
            .iter()
            .any(|error| error.code == "be.error.package.missingSchema"));
        fs::remove_dir_all(dir).unwrap();
    }

    /// Given a malformed list, when a player is appended, then the author can still repair it.
    #[test]
    fn appending_to_a_broken_list_leaves_it_unchanged() {
        let original = r#"{"schema":"player","id":"a","items":{"id":"z"}}"#;
        let dir = package_with("players/a.json", original);
        assert_eq!(add_player(&dir, "a.json"), 1);
        assert_eq!(
            fs::read_to_string(dir.join("players/a.json")).unwrap(),
            original
        );
        assert_eq!(reload(&dir).players[0].id, "a");
        fs::remove_dir_all(dir).unwrap();
    }

    /// Given a tagged YAML list the loader does not read as items, when names
    /// are appended, then the command refuses to replace that list.
    #[test]
    fn appending_names_leaves_a_tagged_yaml_list_unchanged() {
        let original =
            "schema: names\ndescription: Pool A\npools: {}\nitems: !custom [{pools: {}}]\n";
        let dir = package_with("names/a.yml", original);
        assert_eq!(
            cmd_add(
                &EntityKind::Names,
                Some("Pool B"),
                Some(&dir),
                Some("a.yml"),
                "json"
            ),
            1
        );
        assert_eq!(
            fs::read_to_string(dir.join("names/a.yml")).unwrap(),
            original
        );
        assert_eq!(reload(&dir).names.unwrap().description, "Pool A");
        fs::remove_dir_all(dir).unwrap();
    }
}
