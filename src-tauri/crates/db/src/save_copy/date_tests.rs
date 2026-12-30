use super::played_later;

/// Given a save and its copy, when comparing play times, then a different UTC
/// spelling alone never signals more play but one extra second does.
#[test]
fn save_copy_recency_compares_instants_across_both_utc_spellings() {
    for (there, here) in [("Z", "+00:00"), ("+00:00", "Z")] {
        let copied = format!("2026-07-01T00:00:00{here}");
        assert!(!played_later(
            &format!("2026-07-01T00:00:00{there}"),
            &copied
        ));
        assert!(played_later(
            &format!("2026-07-01T00:00:01{there}"),
            &copied
        ));
    }
}

/// Given the source index has the planned instant, when the plan is verified,
/// then changing only the UTC suffix still makes the plan stale.
#[test]
fn verifying_a_save_copy_requires_the_original_index_spelling() {
    use super::tests::{career, play_on};
    use crate::save_manager::SaveManager;

    let dir = tempfile::tempdir().unwrap();
    let mut manager = SaveManager::init(dir.path()).unwrap();
    let id = manager.create_save(&career(), "Career").unwrap();
    let path = manager.save_db_path(&id).unwrap();
    let filename = path.file_name().unwrap().to_str().unwrap();
    for (written, other) in [("Z", "+00:00"), ("+00:00", "Z")] {
        let time = format!("2026-07-01T00:00:00{written}");
        play_on(dir.path(), filename, &time);
        let mut plan = super::plan_save_copy(dir.path()).copyable.remove(0);
        assert_eq!(
            super::verified_play_time(dir.path(), &plan, &path),
            Ok(Some(time))
        );
        plan.last_played_at = format!("2026-07-01T00:00:00{other}");
        assert_eq!(super::verified_play_time(dir.path(), &plan, &path), Err(()));
    }
}
