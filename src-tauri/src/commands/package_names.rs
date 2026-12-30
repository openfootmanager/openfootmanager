use ofm_core::generator::slugify;
use std::path::{Path, PathBuf};

pub(super) fn world_project_dir(root: &Path, slug: &str) -> Result<PathBuf, String> {
    super::world::validate_package_id(slug)?;
    Ok(root.join("world-editor").join(slug))
}

fn suggest_package_id_internal(name: &str) -> String {
    slugify(name)
}

#[tauri::command]
pub fn suggest_package_id(name: String) -> String {
    suggest_package_id_internal(&name)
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
    use ofm_core::generator::{entity_template, new_package_meta, EntityKind};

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

    /// Given names that yield a slug, when the editor requests ids, then they match
    /// the CLI's new and add commands. The placeholder for an empty slug belongs
    /// only to the CLI template that the author edits by hand.
    #[test]
    fn the_editor_and_cli_give_the_same_id_for_the_same_names() {
        for name in [
            "A.B/C",
            "São José",
            &"a".repeat(120),
            &"b".repeat(300),
            "Лига 2",
        ] {
            let meta = new_package_meta(name, "", "1.0.0", "database", 2037);
            let id = suggest_package_id_internal(name);
            assert!(!id.is_empty());
            assert_eq!(id, meta.id);
            for kind in [
                EntityKind::Team,
                EntityKind::Player,
                EntityKind::Staff,
                EntityKind::Competition,
                EntityKind::Confederation,
            ] {
                assert_eq!(entity_template(kind, Some(name))["id"], id);
            }
        }
        assert_eq!(suggest_package_id("A.B/C".into()), "a-b-c");
        assert_eq!(suggest_package_id_internal("São José"), "s-o-jos");
        assert_eq!(
            suggest_package_id_internal(&"A".repeat(120)),
            "a".repeat(120)
        );
    }

    /// Given a name without usable characters, when asking for an id, then the
    /// editor leaves it blank while the CLI template keeps its placeholder.
    #[test]
    fn template_placeholders_never_become_editor_suggestions() {
        for name in ["!!!", "東京"] {
            assert_eq!(suggest_package_id(name.into()), "");
            assert_eq!(new_package_meta(name, "", "1.0.0", "database", 2037).id, "");
            assert_eq!(
                entity_template(EntityKind::Team, Some(name))["id"],
                "my-team"
            );
            assert_eq!(
                entity_template(EntityKind::Player, Some(name))["id"],
                "my-player"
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
