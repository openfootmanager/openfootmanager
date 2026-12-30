use ofm_core::generator::{scaffold::suggested_id, EntityKind};
use std::path::{Path, PathBuf};

pub(super) fn world_project_dir(root: &Path, slug: &str) -> Result<PathBuf, String> {
    super::world::validate_package_id(slug)?;
    Ok(root.join("world-editor").join(slug))
}

fn suggest_package_id_internal(kind: &str, name: &str) -> Result<String, String> {
    let kind = EntityKind::ALL
        .iter()
        .find(|entry| entry.schema_name() == kind)
        .ok_or_else(|| "be.error.invalidPath".to_string())?;
    let template = match kind {
        EntityKind::World => None,
        EntityKind::Team
        | EntityKind::Player
        | EntityKind::Competition
        | EntityKind::Confederation
        | EntityKind::Staff => Some(*kind),
        EntityKind::Country | EntityKind::Names => return Err("be.error.invalidPath".to_string()),
    };
    Ok(suggested_id(name, template))
}

#[tauri::command]
pub fn suggest_package_id(kind: String, name: String) -> Result<String, String> {
    suggest_package_id_internal(&kind, &name)
}

fn default_archive_name_internal(id: &str) -> String {
    ofm_core::generator::scaffold::default_archive_name(Some(id), "package")
}

#[tauri::command]
pub fn default_archive_name(id: String) -> String {
    default_archive_name_internal(&id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ofm_core::generator::{entity_template, new_package_meta};

    /// Given a draft id, when naming an archive, then only an installable id
    /// reaches the dialog and the author's spelling is preserved.
    #[test]
    fn the_default_archive_name_uses_only_a_valid_package_id() {
        for id in [
            "",
            ".",
            ".hidden",
            "assets",
            "NUL",
            "../escape",
            "club ",
            &"x".repeat(252),
        ] {
            assert_eq!(default_archive_name_internal(id), "package.ofm", "{id}");
        }
        assert_eq!(default_archive_name("São Paulo".into()), "São Paulo.ofm");
    }

    /// Given names with punctuation, accents, length extremes or no ASCII letters,
    /// when the editor requests ids, then they match the CLI's new and add commands.
    #[test]
    fn the_editor_and_cli_give_the_same_id_for_the_same_names() {
        for name in [
            "A.B/C",
            "São José",
            &"a".repeat(120),
            &"b".repeat(300),
            "!!!",
            "東京",
            "Лига 2",
        ] {
            let meta = new_package_meta(name, "", "1.0.0", "database");
            assert_eq!(suggest_package_id_internal("world", name).unwrap(), meta.id);
            for kind in [
                EntityKind::Team,
                EntityKind::Player,
                EntityKind::Staff,
                EntityKind::Competition,
                EntityKind::Confederation,
            ] {
                let id = suggest_package_id_internal(kind.schema_name(), name).unwrap();
                assert_eq!(entity_template(kind, Some(name))["id"], id);
            }
        }
        assert_eq!(
            suggest_package_id("world".into(), "A.B/C".into()).unwrap(),
            "a-b-c"
        );
        assert_eq!(
            suggest_package_id_internal("team", "東京").unwrap(),
            "my-team"
        );
        assert_eq!(
            suggest_package_id_internal("world", "São José").unwrap(),
            "s-o-jos"
        );
        assert_eq!(
            suggest_package_id_internal("world", &"A".repeat(120)).unwrap(),
            "a".repeat(120)
        );
        assert_eq!(suggest_package_id_internal("world", "東京").unwrap(), "");
    }

    /// Given an unknown schema, when an id is requested, then no suggestion is invented.
    #[test]
    fn an_unknown_kind_cannot_receive_an_id() {
        for kind in ["unknown", "country", "names"] {
            assert_eq!(
                suggest_package_id_internal(kind, "Brazil").unwrap_err(),
                "be.error.invalidPath"
            );
        }
    }

    /// Given a reserved slug, when choosing the new project's folder, then it is refused.
    #[test]
    fn new_world_folders_require_a_package_id() {
        let root = std::path::Path::new("root");
        assert_eq!(
            world_project_dir(root, "league").unwrap(),
            root.join("world-editor/league")
        );
        for slug in [".", "assets", "NUL", "league."] {
            assert!(world_project_dir(root, slug).is_err(), "{slug}");
        }
    }
}
