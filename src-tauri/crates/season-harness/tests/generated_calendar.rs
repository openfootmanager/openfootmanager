//! The PR-gate guard for the generated calendar: one season, its rollover and one reload, a few
//! seconds. The four-season version is in `nightly.rs`.

use ofm_core::calendar_booking::MIN_GAP_DAYS;
use season_harness::calendar::{reloaded, unplayed_clashes};
use season_harness::driver::{RunOptions, run_seasons};
use season_harness::invariants::Invariants;
use season_harness::worlds::WorldSpec;

/// Given a generated world played through one season, saved and reloaded,
/// When the rollover has generated the next season's calendar,
/// Then no club has two matches to play within the minimum rest in it, and neither has the
///      calendar the world was built with.
#[test]
fn a_rollover_generates_a_clash_free_calendar_that_survives_a_reload() {
    assert_eq!(MIN_GAP_DAYS, 3, "the rule this test states");
    let mut game = WorldSpec::gate(1).build().expect("the world builds");
    assert_eq!(
        unplayed_clashes(&game),
        Vec::<String>::new(),
        "the built world"
    );
    let mut invariants = Invariants::new(&game);

    run_seasons(&mut game, RunOptions::seasons(1), &mut invariants)
        .unwrap_or_else(|error| panic!("{error}"));

    assert_eq!(
        unplayed_clashes(&game),
        Vec::<String>::new(),
        "the generated next season"
    );
    assert_eq!(
        unplayed_clashes(&reloaded(&game)),
        Vec::<String>::new(),
        "after a reload"
    );
}

/// Given a generated world whose players have potentials
/// When it is saved and reloaded the way the harness does between seasons
/// Then every player keeps his potential: a reload that zeroed them would make training treat each
///      player as already at his ceiling.
#[test]
fn a_reload_keeps_every_players_potential() {
    let game = WorldSpec::gate(1).build().expect("the world builds");
    assert!(
        game.players.iter().any(|player| player.potential > 0),
        "the world has players with a potential to keep"
    );

    let reloaded = reloaded(&game);

    let potentials = |game: &ofm_core::game::Game| -> Vec<(String, u8)> {
        game.players
            .iter()
            .map(|player| (player.id.clone(), player.potential))
            .collect()
    };
    assert_eq!(potentials(&reloaded), potentials(&game));
}

/// Given two purchases on rollover day, when the harness reloads the game,
/// then only the second purchase counts against the new limit.
#[test]
fn a_reload_keeps_the_journal_and_its_rollover_cutoff() {
    use ofm_core::finances::{CashKind, post};
    use ofm_core::transfers::available_transfer_budget;

    let mut game = WorldSpec::gate(1).build().expect("the world builds");
    let club = game.teams[0].id.clone();
    let today = game.clock.current_date.date_naive();
    post(
        &mut game,
        &club,
        -10_000,
        CashKind::TransferFeeOut,
        today.into(),
    )
    .unwrap();
    game.last_season_rollover_on = Some(today.to_string());
    game.last_season_rollover_journal_len = Some(game.cash_journal.len() as u32);
    game.teams[0].transfer_budget = 100_000;
    post(
        &mut game,
        &club,
        -30_000,
        CashKind::TransferFeeOut,
        today.into(),
    )
    .unwrap();

    let loaded = reloaded(&game);

    assert_eq!(available_transfer_budget(&loaded, &loaded.teams[0]), 70_000);
}

/// Given a player who has waited a rollover for his retirement review,
/// when the harness reloads the season, then he still has a review due.
#[test]
fn a_reload_remembers_a_deferred_retirement_review() {
    let mut game = WorldSpec::gate(1).build().expect("the world builds");
    game.players[0].season_stints.retirement_deferred = true;
    assert!(reloaded(&game).players[0].season_stints.retirement_deferred);
}
