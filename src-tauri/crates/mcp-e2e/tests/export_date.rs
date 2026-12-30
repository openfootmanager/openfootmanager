#![cfg(target_os = "linux")]

use mcp_e2e::{career, App, AppConfig};
use std::path::Path;

/// Given a clubless world at the start of a World Cup summer, when exported,
/// then the file name uses the compact game day and the manifest keeps the offset.
#[test]
#[ignore = "requires the built server and a virtual display"]
fn the_export_name_and_snapshot_timestamp_use_the_game_clock() {
    let app = App::launch(&AppConfig::default()).unwrap();
    career::create_world(&app, career::seed(), "seasonStart").unwrap();
    let exported = app.client().game_export_world().unwrap();
    let path = Path::new(&exported.path);
    assert!(path.starts_with(app.data_dir().unwrap()));
    assert!(path.ends_with("world_export_20260601.json"));
    let manifest: serde_json::Value =
        serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    assert_eq!(
        manifest["compatibility"]["snapshot_date"],
        "2026-06-01T00:00:00+00:00"
    );
}
