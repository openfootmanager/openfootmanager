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
