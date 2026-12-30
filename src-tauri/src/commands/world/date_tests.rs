use super::write_database_json_to_dir;

/// Given an imported database, when written to a private directory, then its
/// file name contains the wall date and time through seconds.
#[test]
fn an_imported_world_name_separates_the_date_from_the_time_with_an_underscore() {
    let dir = tempfile::tempdir().unwrap();
    let written =
        write_database_json_to_dir(dir.path(), r#"{"name":"Season","teams":[]}"#).unwrap();
    let name = std::path::Path::new(&written)
        .file_name()
        .unwrap()
        .to_str()
        .unwrap();
    assert_eq!(
        name.replace(|c: char| c.is_ascii_digit(), "0"),
        "imported_00000000_000000.json"
    );
}
