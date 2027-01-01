#![cfg(unix)]
//! The smoke subset: the scenarios that run first in the nightly. A failure here stops the rest.
//!
//! Every test needs a built `--features mcp` binary and a display. Reproduce one with
//! `OFM_E2E_SEED=<seed> xvfb-run cargo test -p mcp-e2e --test smoke <scenario> -- --ignored --nocapture`.

use domain::contract_ledger::ContractSource;
use domain::date::Day;
use domain::player::{PlayerMovementEntry, PlayerMovementKind};
use mcp_e2e::career::{self, begin, fixtures, game_state, today, Career};
use mcp_e2e::results::time::SkipToMatchDay;
use mcp_e2e::{assert_refusal_changes_nothing, App, AppConfig, CallError, Mode, Snapshot};
use serde_json::{json, Value};

fn is_mine(fixture: &Value, club: &str) -> bool {
    fixture["home_team_id"] == club || fixture["away_team_id"] == club
}

/// Given a seeded English pyramid and `seasonStart`
/// When a manager is created and the highest-reputation English club selected
/// Then the career opens on its first day, no fixture is Completed, contracts start on or before
/// today, and a save exists under the temp data root.
#[test]
#[ignore = "needs a built MCP binary and a display; run via --ignored by the nightly"]
fn northern_season_start_opens_on_the_clubs_first_day() {
    let app = App::launch(&AppConfig::default()).unwrap();

    let career = begin(&app, career::seed(), "seasonStart", "ENG").unwrap();

    let game = game_state(&app).unwrap();
    assert_eq!(game["manager"]["team_id"], json!(career.club_id));
    assert_eq!(game["clock"]["current_date"], game["clock"]["start_date"]);
    assert!(fixtures(&game)
        .iter()
        .all(|(_, f)| f["status"] != "Completed"));
    let opening = today(&game);
    let late_contracts: Vec<&str> = game["players"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| p["team_id"] == json!(career.club_id))
        .filter(|p| {
            p["contract_start"]
                .as_str()
                .is_some_and(|start| start > opening.as_str())
        })
        .filter_map(|p| p["id"].as_str())
        .collect();
    assert!(
        late_contracts.is_empty(),
        "contracts dated after today: {late_contracts:?}"
    );
    let saves = app
        .saves_dir()
        .expect("a saves directory under the temp data root");
    assert!(std::fs::read_dir(saves)
        .unwrap()
        .flatten()
        .any(|entry| entry.path().extension().is_some_and(|ext| ext == "db")));
}

/// The most days an agent walks to its first match: the skip's own limit.
const DAYS_TO_THE_FIRST_MATCH: usize = 60;

/// Today's date as `YYYY-MM-DD` when my club has a match to play today, else `None`.
fn match_day_today(app: &App) -> Option<String> {
    let summary = app.client().info_game_summary().unwrap();
    let match_day = summary.next_match?.date;
    // The summary spells its date out ("15 August 2026"), a match is dated `YYYY-MM-DD`.
    let is_today = Day::parse_strict(&match_day).unwrap().to_english_padded() == summary.date;
    is_today.then_some(match_day)
}

/// Advances a day the way an agent does: it asks, and when a warning stops it, it reads what stands
/// and asks to continue anyway. Returns the warnings that stopped it, by id.
fn advance_a_day(app: &App) -> Vec<String> {
    match app.client().time_advance() {
        Ok(_) => Vec::new(),
        Err(CallError::Refused(refusal)) => {
            let warnings = app.client().time_check_blockers().unwrap().blockers;
            assert!(
                !warnings.is_empty(),
                "refused with no warning standing: {refusal:?}"
            );
            app.client().time_advance_anyway().unwrap();
            warnings.into_iter().map(|warning| warning.id).collect()
        }
        Err(error) => panic!("{error}"),
    }
}

/// Goes to my club's next match day and returns its date. The skip does not go past a warning, so
/// where one stops it the agent walks on a day at a time, never past a match of its own.
fn go_to_match_day(app: &App) -> String {
    for _ in 0..DAYS_TO_THE_FIRST_MATCH {
        let outcome = app.client().time_skip_to_match_day().unwrap();
        let today = match_day_today(app);
        match (outcome, today) {
            (
                SkipToMatchDay::MatchDayToday {}
                | SkipToMatchDay::Skipped { .. }
                | SkipToMatchDay::Blocked { .. },
                Some(today),
            ) => return today,
            (SkipToMatchDay::Blocked { .. }, None) => {
                assert!(
                    !advance_a_day(app).is_empty(),
                    "a warning stopped the skip, and time_advance went past it unasked"
                );
            }
            (outcome, today) => panic!("no match day reached: {outcome:?}, match today: {today:?}"),
        }
    }
    panic!("no match day within {DAYS_TO_THE_FIRST_MATCH} days");
}

/// The delegated matchday scenario in the world `seed` makes.
fn assert_a_delegated_matchday_plays_everything(seed: u64) {
    let app = App::launch(&AppConfig::default()).unwrap();
    let career = begin(&app, seed, "seasonStart", "ENG").unwrap();
    assert_the_first_matchday_plays_everything(&app, &career);
}

/// The delegated matchday scenario in a career just opened, up to the first match day past any
/// warning on the way. Returns the warnings that stopped the match day itself.
fn assert_the_first_matchday_plays_everything(app: &App, career: &Career) -> Vec<String> {
    let match_day = go_to_match_day(app);

    let warnings = advance_a_day(app);

    let game = game_state(app).unwrap();
    let all = fixtures(&game);
    let mine_completed = all
        .iter()
        .filter(|(_, f)| is_mine(f, &career.club_id) && f["status"] == "Completed")
        .count();
    assert_eq!(
        mine_completed, 1,
        "my fixture should be Completed exactly once"
    );
    let stranded: Vec<String> = all
        .iter()
        .filter(|(_, f)| {
            f["status"] == "Scheduled" && f["date"].as_str().unwrap_or("9999") <= match_day.as_str()
        })
        .map(|(competition, f)| format!("{competition}/{}", f["id"]))
        .collect();
    assert!(
        stranded.is_empty(),
        "still Scheduled on or before {match_day}: {stranded:?}"
    );
    let next_day = Day::parse_strict(&match_day)
        .unwrap()
        .next_day()
        .unwrap()
        .to_iso();
    assert_eq!(today(&game), next_day, "the date should move one day");
    warnings
}

/// Given the first match day of the night's world
/// When `time_advance` is called, and asked to continue if a warning stands
/// Then my fixture is Completed once, no fixture dated that day or earlier is Scheduled in any
/// competition, and the date is one day later.
#[test]
#[ignore = "needs a built MCP binary and a display; run via --ignored by the nightly"]
fn a_delegated_matchday_plays_everything_dated_today() {
    assert_a_delegated_matchday_plays_everything(career::seed());
}

/// The same matchday in worlds that are the same every night, whatever `OFM_E2E_SEED` says: the
/// night's own seed changes daily, so a world that once failed would not come round for a year.
///
/// Given the first match day of world 7
/// When `time_advance` is called, and asked to continue if a warning stands
/// Then the day plays as it does in the night's world.
#[test]
#[ignore = "needs a built MCP binary and a display; run via --ignored by the nightly"]
fn a_delegated_matchday_plays_everything_in_world_7() {
    assert_a_delegated_matchday_plays_everything(7);
}

/// Ends every contract at my club ten months after the career opens, in the save, and loads it again.
/// A generated world warns of a contract only by luck, and each change to generation moves that luck.
fn run_my_clubs_contracts_out(app: &App, career: &Career) {
    app.client().game_save().unwrap();
    app.client().game_exit().unwrap();

    let mut saves = db::save_manager::SaveManager::init(&app.saves_dir().unwrap()).unwrap();
    let mut game = saves.load_game(&career.save_id).unwrap();
    let today = game.clock.today();
    let my_players = game
        .players
        .iter_mut()
        .filter(|player| player.team_id.as_deref() == Some(career.club_id.as_str()));
    for player in my_players {
        let mut terms = player.current_contract().expect("a contract").clone();
        terms.end = Some(today.add_days(300).to_iso());
        terms.source = ContractSource::Renewal;
        player
            .record_movement(PlayerMovementEntry {
                contract: Some(terms),
                ..PlayerMovementEntry::new(today.to_iso(), PlayerMovementKind::Renewal)
            })
            .unwrap();
    }
    saves.save_game(&game, &career.save_id).unwrap();

    app.client().game_load_save(&career.save_id).unwrap();
}

/// Given a club whose key players' contracts run out within the year
/// When `time_advance` is called on the first match day
/// Then it is refused on that warning, and once asked to continue the day plays as in any other.
#[test]
#[ignore = "needs a built MCP binary and a display; run via --ignored by the nightly"]
fn a_delegated_matchday_plays_everything_past_a_contract_warning() {
    let app = App::launch(&AppConfig::default()).unwrap();
    let career = begin(&app, career::seed(), "seasonStart", "ENG").unwrap();
    run_my_clubs_contracts_out(&app, &career);

    let warnings = assert_the_first_matchday_plays_everything(&app, &career);

    assert!(
        warnings.iter().any(|id| id == "key_contract_risk"),
        "no contract warning on the match day: {warnings:?}"
    );
}

/// Given the night after the first match day, with the ids `info_game_state` has for a match between
/// two other clubs that was played, and for one still to play
/// When `info_match_report` is called with each match's ids
/// Then the played match's report, which `info_game_state` leaves out, is the one the game holds,
/// and the other match has none.
#[test]
#[ignore = "needs a built MCP binary and a display; run via --ignored by the nightly"]
fn a_match_report_is_read_by_the_ids_of_the_game_state() {
    let app = App::launch(&AppConfig::default()).unwrap();
    let career = begin(&app, career::seed(), "seasonStart", "ENG").unwrap();
    go_to_match_day(&app);
    advance_a_day(&app);

    let sent = fixtures(&app.client().info_game_state().unwrap().game);
    let of_other_clubs = |status: &str| {
        sent.iter()
            .find(|(_, f)| !is_mine(f, &career.club_id) && f["status"] == status)
            .unwrap_or_else(|| panic!("no {status} match between two other clubs"))
    };
    let report_of = |(competition, fixture): &(String, Value)| {
        let fixture_id = fixture["id"].as_str().unwrap();
        let reply = app.client().info_match_report(competition, fixture_id);
        reply.unwrap().report
    };

    let played = of_other_clubs("Completed");
    assert_eq!(played.1["result"]["report"], Value::Null);
    let held = fixtures(&game_state(&app).unwrap())
        .into_iter()
        .find(|(competition, f)| *competition == played.0 && f["id"] == played.1["id"])
        .map(|(_, fixture)| fixture["result"]["report"].clone())
        .unwrap();
    assert!(held.is_object(), "the game holds no report of {played:?}");
    assert_eq!(report_of(played), held);

    assert_eq!(report_of(of_other_clubs("Scheduled")), Value::Null);
}

/// Given a new career
/// When `time_check_blockers` is called
/// Then its reply has the game's own blocker shape: every blocker has an id, a screen and a severity
/// that stops time (never an informational one), and no live match is flagged.
#[test]
#[ignore = "needs a built MCP binary and a display; run via --ignored by the nightly"]
fn the_blocker_check_replies_in_the_games_own_shape() {
    let app = App::launch(&AppConfig::default()).unwrap();
    begin(&app, career::seed(), "seasonStart", "ENG").unwrap();

    let reply = app.client().time_check_blockers().unwrap();

    assert!(!reply.live_match_in_progress);
    for blocker in &reply.blockers {
        assert!(
            !blocker.id.is_empty() && !blocker.tab.is_empty(),
            "{blocker:?}"
        );
        assert_ne!(blocker.severity, "info", "{blocker:?}");
    }
}

/// Given a saved game
/// When the `.db` is opened with the `db` crate
/// Then it equals `dev_full_game_state` (catches a field with no column).
#[test]
#[ignore = "needs a built MCP binary and a display; run via --ignored by the nightly"]
fn the_file_on_disk_holds_what_the_game_holds() {
    let app = App::launch(&AppConfig::default()).unwrap();
    let career = begin(&app, career::seed(), "seasonStart", "ENG").unwrap();
    app.client().game_save().unwrap();
    let live = by_national_team_id(game_state(&app).unwrap());

    let mut saves = db::save_manager::SaveManager::init(&app.saves_dir().unwrap()).unwrap();
    let on_disk = saves.load_game(&career.save_id).unwrap();

    // The truthful form, as `dev_full_game_state` gives the live game: a reader's copy has no
    // potentials, and the comparison must still see that column.
    let on_disk = by_national_team_id(ofm_core::wire::truthful_value(&on_disk).unwrap());
    let unexplained = unexplained_differences(&live, &on_disk);
    assert!(
        unexplained.is_empty(),
        "{} places differ after a save and load, first ten:\n{}{}",
        unexplained.len(),
        unexplained
            .iter()
            .take(10)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n"),
        shapes(&unexplained)
    );
}

/// The save does not keep national teams in the order the live game holds them, and nothing reads
/// that order, so the comparison puts both in the same one.
fn by_national_team_id(mut game: Value) -> Value {
    if let Some(teams) = game["national_teams"].as_array_mut() {
        teams.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
    }
    game
}

fn shapes(paths: &[String]) -> String {
    let mut shapes: std::collections::BTreeMap<String, usize> = Default::default();
    for path in paths {
        let path = path.split(": ").next().unwrap_or(path);
        let mut shape = String::new();
        let mut in_index = false;
        for c in path.chars() {
            match c {
                '[' => {
                    in_index = true;
                    shape.push_str("[]");
                }
                ']' => in_index = false,
                _ if !in_index => shape.push(c),
                _ => {}
            }
        }
        *shapes.entry(shape).or_default() += 1;
    }
    format!("\nshapes:\n{shapes:#?}")
}

/// Fields of the live game that a save deliberately does not hold, each with the reason. A path
/// listed here is skipped exactly: a field of the same name anywhere else is still compared.
const NOT_SAVED: &[(&str, &str)] = &[
    (
        "game.career_token",
        "session identity: install_career stamps a fresh one on every load, the screen reads it from the \
         game JSON, and it is never written to the save",
    ),
    (
        "game.revision",
        "write ordering: every write raises the live game's revision before its checks, and a \
         refused or loaded game never carries the value into a save, which starts it at zero",
    ),
];

/// Where the live game and the one loaded from the save differ, minus the fields in [`NOT_SAVED`].
fn unexplained_differences(live: &Value, on_disk: &Value) -> Vec<String> {
    let mut differing = Vec::new();
    json_differences("game", live, on_disk, &mut differing);
    differing.retain(|difference| {
        let path = difference.split(": ").next().unwrap_or(difference);
        !NOT_SAVED.iter().any(|(skipped, _)| *skipped == path)
    });
    differing
}

/// Where two JSON documents differ, as paths.
fn json_differences(path: &str, live: &Value, on_disk: &Value, found: &mut Vec<String>) {
    match (live, on_disk) {
        (Value::Object(a), Value::Object(b)) => {
            for key in a.keys().chain(b.keys().filter(|k| !a.contains_key(*k))) {
                json_differences(
                    &format!("{path}.{key}"),
                    a.get(key).unwrap_or(&Value::Null),
                    b.get(key).unwrap_or(&Value::Null),
                    found,
                );
            }
        }
        (Value::Array(a), Value::Array(b)) => {
            if a.len() != b.len() {
                found.push(format!(
                    "{path}: live has {} items / on disk {}",
                    a.len(),
                    b.len()
                ));
            }
            for (i, (x, y)) in a.iter().zip(b).enumerate() {
                json_differences(&format!("{path}[{i}]"), x, y, found);
            }
        }
        _ if live != on_disk => found.push(format!("{path}: live {live} / on disk {on_disk}")),
        _ => {}
    }
}

/// Given a sandbox with no game
/// When `time_advance` or a squad mutation is called
/// Then the no-active-game key is returned, ping still works, creation still works.
#[test]
#[ignore = "needs a built MCP binary and a display; run via --ignored by the nightly"]
fn a_call_before_any_game_is_refused_and_the_service_survives() {
    let app = App::launch(&AppConfig::default()).unwrap();

    assert_refusal_changes_nothing(&app, "be.error.noActiveGameSession", || {
        app.client().time_advance()
    });
    assert_refusal_changes_nothing(&app, "be.error.noActiveGameSession", || {
        app.client().squad_set_formation("4-4-2")
    });

    app.client().ping().unwrap();
    career::create_world(&app, career::seed(), "seasonStart").unwrap();
}

/// Given required fixtures still to play
/// When `season_advance` is called
/// Then it is refused with season-not-complete and nothing changes.
#[test]
#[ignore = "needs a built MCP binary and a display; run via --ignored by the nightly"]
fn rolling_over_before_completion_is_refused() {
    let app = App::launch(&AppConfig::default()).unwrap();
    begin(&app, career::seed(), "seasonStart", "ENG").unwrap();

    assert_refusal_changes_nothing(&app, "be.error.seasonNotComplete", || {
        app.client().season_advance()
    });
}

/// Given a player with a focus of their own
/// When `training_set_player_focus` is called with a number for the focus
/// Then it is refused and the focus stays, instead of being cleared as if it had been left out.
#[test]
#[ignore = "needs a built MCP binary and a display; run via --ignored by the nightly"]
fn a_numeric_player_focus_is_refused_and_keeps_the_stored_one() {
    let app = App::launch(&AppConfig::default()).unwrap();
    let career = begin(&app, career::seed(), "seasonStart", "ENG").unwrap();
    let game = game_state(&app).unwrap();
    let player = game["players"]
        .as_array()
        .and_then(|players| {
            players
                .iter()
                .find(|player| player["team_id"] == json!(career.club_id))
        })
        .and_then(|player| player["id"].as_str())
        .expect("the chosen club has a player");
    app.client()
        .training_set_player_focus(player, Some("Technical"))
        .unwrap();

    assert_refusal_changes_nothing(&app, "be.error.unknownTrainingFocus", || {
        app.client().call_value(
            "training_set_player_focus",
            json!({"player_id": player, "focus": 0}),
        )
    });
}

/// Starts a competition-mode app whose manager already manages `club_id`.
fn competition_app() -> App {
    let club_id = {
        let sandbox = App::launch(&AppConfig::default()).unwrap();
        let game = career::create_world(&sandbox, career::seed(), "seasonStart").unwrap();
        career::top_club_of(&game, "ENG").unwrap()
    };
    App::launch(&AppConfig {
        mode: Mode::Competition,
        extra_args: vec![
            "--mcp-auto-start".to_string(),
            format!("random,{club_id}"),
            "--mcp-seed".to_string(),
            career::seed().to_string(),
            "--mcp-history-depth-years".to_string(),
            "0".to_string(),
        ],
        ..AppConfig::default()
    })
    .unwrap()
}

/// Given two careers in the competition app's saves folder,
/// when the agent asks to delete the other career by id,
/// then the tool is absent, the call fails and both saves stay intact.
#[test]
#[ignore = "needs a built MCP binary and a display; run via --ignored by the nightly"]
fn a_competition_agent_cannot_delete_another_career() {
    let app = competition_app();
    let directory = app.saves_dir().unwrap();
    let mut saves = db::save_manager::SaveManager::init(&directory).unwrap();
    let active = saves.list_saves()[0].id.clone();
    let game = saves.load_game(&active).unwrap();
    let other = saves.create_save(&game, "Other career").unwrap();
    assert_ne!(active, other);
    // A full save refreshes the app's index after another writer added the second career.
    assert_eq!(app.client().game_save().unwrap().save_id, active);
    let visible = app.client().game_list_saves().unwrap().saves;
    assert!(visible.iter().any(|entry| entry.id == active));
    assert!(visible.iter().any(|entry| entry.id == other));
    let before = Snapshot::take(&app).unwrap();

    let listed = app.client().list_tools().unwrap();
    let outcome = app.client().game_delete_save(&other);

    assert!(listed.iter().all(|tool| tool["name"] != "game_delete_save"));
    assert!(
        matches!(&outcome, Err(CallError::Transport(detail)) if detail.contains("tools/call")),
        "{outcome:?}"
    );
    assert_eq!(Snapshot::take(&app).unwrap(), before);
    let fresh = db::save_manager::SaveManager::init(&directory).unwrap();
    for id in [active, other] {
        assert!(fresh.save_db_path(&id).unwrap().is_file());
    }
}

/// Given competition mode
/// When tools are listed, and the lifecycle tool is called directly
/// Then it is absent, and the direct call is an unknown-tool error with state and saves unchanged.
fn assert_lifecycle_tool_is_hidden(tool: &str) {
    let app = competition_app();

    let listed = app.client().list_tools().unwrap();
    assert!(
        listed.iter().all(|t| t["name"] != tool),
        "{tool} should be absent in competition mode"
    );

    let before = Snapshot::take(&app).unwrap();
    let outcome: Result<Value, CallError> = app.client().call_value(tool, json!({}));
    let after = Snapshot::take(&app).unwrap();
    assert!(
        matches!(&outcome, Err(CallError::Transport(detail)) if detail.contains("tools/call")),
        "{tool} should be an unknown-tool protocol error, got {outcome:?}"
    );
    assert!(
        before.differences(&after).is_empty(),
        "{:?}",
        before.differences(&after)
    );
}

macro_rules! hidden_in_competition_mode {
    ($($test:ident => $tool:literal),+ $(,)?) => {$(
        #[test]
        #[ignore = "needs a built MCP binary and a display; run via --ignored by the nightly"]
        fn $test() {
            assert_lifecycle_tool_is_hidden($tool);
        }
    )+};
}

hidden_in_competition_mode!(
    competition_omits_and_rejects_game_new => "game_new",
    competition_omits_and_rejects_game_preview_team => "game_preview_team",
    competition_omits_and_rejects_game_select_team => "game_select_team",
    competition_omits_and_rejects_game_export_world => "game_export_world",
    competition_omits_and_rejects_game_exit => "game_exit",
    competition_omits_and_rejects_game_load_save => "game_load_save",
    competition_omits_and_rejects_info_game_state => "info_game_state",
    competition_omits_and_rejects_dev_full_game_state => "dev_full_game_state",
    competition_omits_and_rejects_info_match_report => "info_match_report",
);

/// Given a live game carrying a career token (session identity) and a save that has none
/// When they are compared
/// Then the token is not a difference: a save never holds it, and a loaded game is stamped anew.
#[test]
fn a_field_that_is_session_identity_is_not_a_difference() {
    let live = json!({ "career_token": 2, "clock": { "current_date": "2026-08-01" } });
    let on_disk = json!({ "career_token": 0, "clock": { "current_date": "2026-08-01" } });

    assert_eq!(
        unexplained_differences(&live, &on_disk),
        Vec::<String>::new()
    );
}

/// Given a live game whose write-ordering revision moved and an on-disk game whose loaded copy
///       starts at zero
/// When they are compared
/// Then the revision is not a difference, while the same field under a team still is.
#[test]
fn the_write_ordering_revision_is_not_a_difference() {
    let live = json!({
        "revision": 4,
        "clock": { "current_date": "2026-08-01" },
        "teams": [{ "revision": 4 }],
    });
    let on_disk = json!({
        "revision": 0,
        "clock": { "current_date": "2026-08-01" },
        "teams": [{ "revision": 0 }],
    });

    let found = unexplained_differences(&live, &on_disk);

    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].starts_with("game.teams[0].revision"));
}

/// Given a save that lost a real field, and the same field name under another path
/// When they are compared
/// Then both are differences: only the exact path in the not-saved list is skipped.
#[test]
fn a_real_difference_is_still_reported_and_an_exception_is_exact() {
    let live = json!({
        "career_token": 2,
        "teams": [{ "finance": 100, "career_token": 5 }],
    });
    let on_disk = json!({
        "career_token": 0,
        "teams": [{ "finance": 90, "career_token": 6 }],
    });

    let found = unexplained_differences(&live, &on_disk);

    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found.iter().any(|d| d.starts_with("game.teams[0].finance")));
    assert!(found
        .iter()
        .any(|d| d.starts_with("game.teams[0].career_token")));
}

/// Given the fields the comparison skips
/// When each entry is read
/// Then it names one exact path under `game` and gives a real reason: a field added to the list
///      without saying why a save does not hold it fails here.
#[test]
fn every_field_the_save_does_not_hold_names_an_exact_path_and_a_reason() {
    assert!(!NOT_SAVED.is_empty());
    for (path, reason) in NOT_SAVED {
        assert!(
            path.starts_with("game."),
            "{path} must be a path under game"
        );
        assert!(
            !path.contains(['*', '[', ']']),
            "{path} must be one exact path, not a pattern"
        );
        assert!(
            reason.split_whitespace().count() >= 8,
            "{path} needs a reason a reviewer can weigh, not a label: {reason:?}"
        );
    }
}
