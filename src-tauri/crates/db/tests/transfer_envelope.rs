use chrono::{TimeZone, Utc};
use db::game_database::GameDatabase;
use db::repositories::meta_repo;
use db::save_manager::SaveManager;
use domain::{
    edition_archive::CompletedEdition,
    finance::{CashJournal, CashKind, CashPost},
    league::League,
    manager::Manager,
    stats::StatsState,
    team::Team,
};
use ofm_core::{
    clock::GameClock,
    game::Game,
    transfers::{available_transfer_budget, settled_transfer_spend},
};

fn remaining_after_purchase_game() -> Game {
    let mut buyer = Team::new(
        "buyer".into(),
        "Buyer".into(),
        "BUY".into(),
        "England".into(),
        "Town".into(),
        "Ground".into(),
        10_000,
    );
    buyer.finance = 3_500_000;
    // Pre-v11 remaining after a 1.5m purchase from a 3m limit.
    buyer.transfer_budget = 1_500_000;
    let mut seller = buyer.clone();
    seller.id = "seller".into();
    seller.finance = 6_500_000;
    seller.transfer_budget = 4_500_000;
    let mut manager = Manager::new(
        "manager".into(),
        "Test".into(),
        "Manager".into(),
        "1980-01-01".into(),
        "England".into(),
    );
    manager.hire("buyer".into());
    let mut game = Game::new(
        GameClock::new(Utc.with_ymd_and_hms(2026, 8, 1, 12, 0, 0).unwrap()),
        manager,
        vec![buyer, seller],
        vec![],
        vec![],
        vec![],
    );
    game.cash_journal = CashJournal::from_vec(vec![
        CashPost {
            id: "buy-open".into(),
            club_id: "buyer".into(),
            amount: 5_000_000,
            kind: CashKind::OpeningBalance,
            date: "2026-07-01".into(),
        },
        CashPost {
            id: "buy-out".into(),
            club_id: "buyer".into(),
            amount: -1_500_000,
            kind: CashKind::TransferFeeOut,
            date: "2026-08-01".into(),
        },
        CashPost {
            id: "sell-open".into(),
            club_id: "seller".into(),
            amount: 5_000_000,
            kind: CashKind::OpeningBalance,
            date: "2026-07-01".into(),
        },
        CashPost {
            id: "sell-in".into(),
            club_id: "seller".into(),
            amount: 1_500_000,
            kind: CashKind::TransferFeeIn,
            date: "2026-08-01".into(),
        },
    ]);
    game
}

fn stamp_old_format(dir: &std::path::Path, save_id: &str, version: u32) {
    let db = GameDatabase::open(&dir.join(format!("{save_id}.db"))).unwrap();
    db.conn()
        .execute(
            "UPDATE game_meta SET save_format_version = ?1 WHERE id = 'singleton'",
            [version],
        )
        .unwrap();
}

/// Given a format-10 save that stored remaining after settlement
/// When it is loaded by a format-11 build
/// Then each club's transfer_budget is lifted to the season limit once
#[test]
fn a_pre_v11_save_lifts_remaining_to_the_season_limit() {
    let game = remaining_after_purchase_game();
    let dir = tempfile::tempdir().unwrap();
    let mut writer = SaveManager::init(dir.path()).unwrap();
    let save_id = writer.create_save(&game, "Envelope").unwrap();
    writer
        .save_game_with_stats(&game, &StatsState::default(), &save_id)
        .unwrap();
    drop(writer);

    let db_path = dir.path().join(format!("{save_id}.db"));
    stamp_old_format(dir.path(), &save_id, 10);

    let mut reader = SaveManager::init(dir.path()).unwrap();
    let (loaded, _) = reader.load_career(&save_id).unwrap();
    let buyer = loaded.teams.iter().find(|team| team.id == "buyer").unwrap();
    let seller = loaded
        .teams
        .iter()
        .find(|team| team.id == "seller")
        .unwrap();
    assert_eq!(buyer.transfer_budget, 3_000_000);
    assert_eq!(seller.transfer_budget, 3_000_000);
    assert_eq!(settled_transfer_spend(&loaded, "buyer"), 1_500_000);
    assert_eq!(settled_transfer_spend(&loaded, "seller"), -1_500_000);
    assert_eq!(available_transfer_budget(&loaded, buyer), 1_500_000);
    assert_eq!(available_transfer_budget(&loaded, seller), 4_500_000);

    let db = GameDatabase::open(&db_path).unwrap();
    let meta = meta_repo::load_meta(db.conn()).unwrap().unwrap();
    assert_eq!(
        meta.save_format_version,
        meta_repo::CURRENT_SAVE_FORMAT_VERSION
    );
    drop(db);
    drop(reader);

    let mut reread = SaveManager::init(dir.path()).unwrap();
    let reloaded = reread.load_game(&save_id).unwrap();
    let buyer = reloaded
        .teams
        .iter()
        .find(|team| team.id == "buyer")
        .unwrap();
    let seller = reloaded
        .teams
        .iter()
        .find(|team| team.id == "seller")
        .unwrap();
    assert_eq!(buyer.transfer_budget, 3_000_000);
    assert_eq!(seller.transfer_budget, 3_000_000);
    assert_eq!(available_transfer_budget(&reloaded, buyer), 1_500_000);
    assert_eq!(available_transfer_budget(&reloaded, seller), 4_500_000);
}

fn game_with_completed_edition() -> Game {
    let mut game = remaining_after_purchase_game();
    let clubs = ["buyer".to_string(), "seller".to_string()];
    game.competitions
        .push(League::new("eng-1".into(), "England".into(), 2026, &clubs));
    game.edition_archive.push(CompletedEdition {
        competition_id: "eng-1".into(),
        season: 2025,
        completed_on: "2026-05-30".into(),
        champion_id: "buyer".into(),
        participant_ids: clubs.to_vec(),
        standings: vec![],
        groups: vec![],
        knockout_rounds: vec![],
        fixtures: vec![],
    });
    game
}

/// Given a format-9 remaining save whose journal still has a prior-season fee, and no stored cutoff
/// When it is loaded
/// Then the lift waits for the rollover backfill, so only this season's spend is added
#[test]
fn a_pre_v11_save_lifts_only_this_seasons_spend_after_rollover_backfill() {
    let mut game = game_with_completed_edition();
    let prior = CashPost {
        id: "buy-prior".into(),
        club_id: "buyer".into(),
        amount: -1_000_000,
        kind: CashKind::TransferFeeOut,
        date: "2026-04-01".into(),
    };
    // The old fee precedes the new season in the append-only journal.
    game.cash_journal = CashJournal::from_vec(
        std::iter::once(prior)
            .chain(game.cash_journal.iter().cloned())
            .collect(),
    );

    let dir = tempfile::tempdir().unwrap();
    let mut writer = SaveManager::init(dir.path()).unwrap();
    let save_id = writer.create_save(&game, "Prior season spend").unwrap();
    writer
        .save_game_with_stats(&game, &StatsState::default(), &save_id)
        .unwrap();
    drop(writer);
    stamp_old_format(dir.path(), &save_id, 9);

    let mut reader = SaveManager::init(dir.path()).unwrap();
    let loaded = reader.load_game(&save_id).unwrap();
    let buyer = loaded.teams.iter().find(|team| team.id == "buyer").unwrap();
    assert_eq!(
        loaded.last_season_rollover_on.as_deref(),
        Some("2026-05-30")
    );
    assert_eq!(settled_transfer_spend(&loaded, "buyer"), 1_500_000);
    assert_eq!(buyer.transfer_budget, 3_000_000);
    assert_eq!(available_transfer_budget(&loaded, buyer), 1_500_000);
}

/// Given a format-10 source, when it starts a new career, then both the
/// new career and the next reader of the source see the limit lifted once.
#[test]
fn starting_a_career_from_an_old_save_lifts_the_source_once() {
    let dir = tempfile::tempdir().unwrap();
    let mut manager = SaveManager::init(dir.path()).unwrap();
    let id = manager
        .create_save(&remaining_after_purchase_game(), "Source")
        .unwrap();
    stamp_old_format(dir.path(), &id, 10);

    let fresh = manager.new_game_from_save(&id).unwrap();
    drop(manager);
    let db = GameDatabase::open(&dir.path().join(format!("{id}.db"))).unwrap();
    let meta = meta_repo::load_meta(db.conn()).unwrap().unwrap();
    assert_eq!(
        meta.save_format_version,
        meta_repo::CURRENT_SAVE_FORMAT_VERSION
    );
    assert_eq!(meta.last_season_rollover_journal_len, Some(0));
    drop(db);
    let source = SaveManager::init(dir.path())
        .unwrap()
        .load_game(&id)
        .unwrap();
    for game in [&fresh, &source] {
        let buyer = game.teams.iter().find(|team| team.id == "buyer").unwrap();
        assert_eq!(buyer.transfer_budget, 3_000_000);
        assert_eq!(available_transfer_budget(game, buyer), 1_500_000);
    }
}

fn upgrade_source(dir: &std::path::Path, game: &Game) -> (SaveManager, String) {
    let mut manager = SaveManager::init(dir).unwrap();
    let id = manager.create_save(game, "Format 10").unwrap();
    stamp_old_format(dir, &id, 10);
    (manager, id)
}

/// Given an unemployed manager at upgrade, when a new job backfills the rollover day,
/// then the buyer and seller both keep the room established on first load.
#[test]
fn taking_a_job_after_upgrade_preserves_every_clubs_transfer_room() {
    let mut game = game_with_completed_edition();
    game.manager.fire("2026-08-01");
    game.sync_user_manager_record();
    let mut posts = game.cash_journal.to_vec();
    for post in &mut posts {
        post.date = "2026-05-29".into();
    }
    game.cash_journal = CashJournal::from_vec(posts);
    let dir = tempfile::tempdir().unwrap();
    let (mut manager, id) = upgrade_source(dir.path(), &game);
    let mut loaded = manager.load_game(&id).unwrap();
    assert_eq!(loaded.last_season_rollover_on, None);
    let rooms = |game: &Game| {
        ["buyer", "seller"].map(|id| {
            let team = game.teams.iter().find(|team| team.id == id).unwrap();
            available_transfer_budget(game, team)
        })
    };
    assert_eq!(rooms(&loaded), [1_500_000, 4_500_000]);

    loaded.manager.hire("buyer".into());
    loaded.sync_user_manager_record();
    manager.save_game(&loaded, &id).unwrap();
    drop(manager);
    let reread = SaveManager::init(dir.path())
        .unwrap()
        .load_game(&id)
        .unwrap();

    assert_eq!(
        reread.last_season_rollover_on.as_deref(),
        Some("2026-05-30")
    );
    assert_eq!(rooms(&reread), rooms(&loaded));
}

fn post_purchase(game: &mut Game) {
    let today = game.clock.current_date.date_naive();
    ofm_core::finances::post(game, "buyer", -80_000, CashKind::TransferFeeOut, today).unwrap();
}

/// Given an old save on rollover day, when a fee posts after upgrade,
/// then only that fee counts, even across compaction and reload.
#[test]
fn a_purchase_after_upgrade_counts_on_rollover_day() {
    let mut game = remaining_after_purchase_game();
    game.last_season_rollover_on = Some("2026-08-01".into());
    let dir = tempfile::tempdir().unwrap();
    let (mut manager, id) = upgrade_source(dir.path(), &game);
    let mut loaded = manager.load_game(&id).unwrap();
    assert_eq!(settled_transfer_spend(&loaded, "buyer"), 0);

    post_purchase(&mut loaded);
    manager.save_game(&loaded, &id).unwrap();
    drop(manager);
    let db = GameDatabase::open(&dir.path().join(format!("{id}.db"))).unwrap();
    db.conn().execute_batch("VACUUM").unwrap();
    drop(db);
    let reread = SaveManager::init(dir.path())
        .unwrap()
        .load_game(&id)
        .unwrap();

    assert!(
        reread
            .cash_journal
            .iter()
            .map(|p| &p.id)
            .eq(loaded.cash_journal.iter().map(|p| &p.id))
    );
    assert_eq!(settled_transfer_spend(&reread, "buyer"), 80_000);
    assert_eq!(reread.last_season_rollover_journal_len, Some(4));
}

/// Given a source whose rollover lies after its start date, when the test-only
/// career reset rewinds the clock, then a new fee still reduces the buyer's room.
#[test]
fn a_purchase_after_rewinding_the_career_counts_before_the_old_rollover_day() {
    let mut game = remaining_after_purchase_game();
    game.clock.start_date = Utc.with_ymd_and_hms(2026, 7, 1, 12, 0, 0).unwrap();
    game.last_season_rollover_on = Some("2026-08-01".into());
    let dir = tempfile::tempdir().unwrap();
    let (mut manager, id) = upgrade_source(dir.path(), &game);

    let mut fresh = manager.new_game_from_save(&id).unwrap();
    assert_eq!(fresh.clock.current_date, game.clock.start_date);
    post_purchase(&mut fresh);

    let buyer = fresh.teams.iter().find(|t| t.id == "buyer").unwrap();
    assert_eq!(available_transfer_budget(&fresh, buyer), 1_420_000);
}

/// Given a format-11 save that already stores the season limit
/// When it is loaded
/// Then transfer_budget is not lifted again
#[test]
fn a_v11_save_does_not_lift_the_limit_again() {
    let mut game = remaining_after_purchase_game();
    game.teams[0].transfer_budget = 3_000_000;
    game.teams[1].transfer_budget = 3_000_000;
    let dir = tempfile::tempdir().unwrap();
    let mut writer = SaveManager::init(dir.path()).unwrap();
    let save_id = writer.create_save(&game, "Envelope v11").unwrap();
    writer
        .save_game_with_stats(&game, &StatsState::default(), &save_id)
        .unwrap();
    drop(writer);
    stamp_old_format(dir.path(), &save_id, 11);

    let mut reader = SaveManager::init(dir.path()).unwrap();
    let loaded = reader.load_game(&save_id).unwrap();
    let buyer = loaded.teams.iter().find(|team| team.id == "buyer").unwrap();
    let seller = loaded
        .teams
        .iter()
        .find(|team| team.id == "seller")
        .unwrap();
    assert_eq!(buyer.transfer_budget, 3_000_000);
    assert_eq!(seller.transfer_budget, 3_000_000);
    assert_eq!(available_transfer_budget(&loaded, buyer), 1_500_000);
    assert_eq!(available_transfer_budget(&loaded, seller), 4_500_000);
}
