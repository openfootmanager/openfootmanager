use domain::league::{CompetitionScope::Domestic, CompetitionType::Cup};
use ofm_core::group_stage::{
    GroupStageConfig, generate_group_knockout_cup, generate_group_knockout_cup_with_groups,
};
use ofm_core::schedule::generate_knockout_cup;
use ofm_core::seed::derived_id;

const START: &str = "2026-07-01T00:00:00+00:00";

/// Given a knockout draw, when the cup and first tie receive ids, then both
/// use the offset timestamp even though the fixture itself only stores the day.
#[test]
fn the_knockout_cup_and_its_tie_use_the_full_start_timestamp() {
    let cup = generate_knockout_cup(
        "Cup",
        2026,
        &["a".into(), "b".into()],
        "2026-07-01T00:00:00Z".parse().unwrap(),
        Cup,
        Domestic,
    );
    let id = derived_id(&["knockout", "Cup", "2026", START, "a", "b"]);
    assert_eq!(cup.id, id);
    assert_eq!(
        cup.fixtures[0].id,
        derived_id(&["tie", &id, "2026", START, "1", "a", "b"])
    );
    assert_eq!(cup.fixtures[0].date, "2026-07-01");
}

/// Given seeded and explicit groups, when the competition keys are formed,
/// then both draw paths include the offset spelling of the opener.
#[test]
fn both_group_draws_use_the_numeric_offset_in_their_identity() {
    let teams = ["a", "b", "c", "d"].map(String::from);
    let start = "2026-07-01T00:00:00Z".parse().unwrap();
    let seeded = generate_group_knockout_cup("Cup", 2026, &teams, start, Cup, Domestic);
    let drawn = generate_group_knockout_cup_with_groups(
        "Cup",
        2026,
        &[teams.into()],
        start,
        Cup,
        Domestic,
        &GroupStageConfig::default(),
    );
    assert_eq!(
        seeded.id,
        derived_id(&["group-cup", "Cup", "2026", START, "a", "b", "c", "d"])
    );
    assert_eq!(
        drawn.id,
        derived_id(&[
            "group-cup-with-groups",
            "Cup",
            "2026",
            START,
            "4",
            "a",
            "b",
            "c",
            "d"
        ])
    );
}
