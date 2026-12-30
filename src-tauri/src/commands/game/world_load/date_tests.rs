use super::{game_clock_for_world, StartupOptions};
use ofm_core::career::StartPhase;
use ofm_core::generator::{WorldDataKind, WorldDataMetadata};

/// Given a historical world, when its clock is built, then an instant is converted
/// to UTC and a bare or malformed date silently falls back to the opening phase.
#[test]
fn a_snapshot_needs_a_timestamp_to_override_the_opening_day() {
    let options = StartupOptions {
        start_year: 2032,
        start_phase: StartPhase::SeasonStart,
        history_depth_years: 0,
    };
    let opening = "2032-07-01T00:00:00Z";
    for (text, expected) in [
        ("2024-02-29T00:00:00Z", "2024-02-29T00:00:00Z"),
        ("2024-02-29T00:00:00+00:00", "2024-02-29T00:00:00Z"),
        ("2024-03-01T01:30:00+02:00", "2024-02-29T23:30:00Z"),
        ("2026-02-29T00:00:00Z", opening),
        ("2026-7-1", opening),
        (" 2026-07-01 ", opening),
        ("2024-02-29", opening),
        ("2026-02-29", opening),
        ("2026-13-01", opening),
        ("0000-01-01", opening),
        ("10000-01-01", opening),
        ("-0001-01-01", opening),
        ("", opening),
    ] {
        let metadata = WorldDataMetadata {
            kind: WorldDataKind::HistoricalSnapshot,
            snapshot_date: Some(text.into()),
            ..Default::default()
        };
        let clock = game_clock_for_world(&options, &metadata).unwrap();
        assert_eq!(
            serde_json::to_value(clock).unwrap()["current_date"],
            expected,
            "{text:?}"
        );
    }
}
