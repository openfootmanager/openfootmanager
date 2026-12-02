
// ---- Appended by scripts/generate-v020-save-fixture.sh to a disposable v0.2.0 checkout ----------
//
// Writes a career save with v0.2.0's own code, so the current build can be tested against a save a
// player of the last stable release really has (#583, slice F). Never part of a shipped build.
#[cfg(test)]
mod write_v020_save_fixture {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Mutex;

    /// The seeded stream that stands in for the operating system's randomness. v0.2.0 draws from
    /// `rand`'s thread RNG (and `uuid` v4), both seeded through `getrandom`; built with
    /// `--cfg getrandom_backend="custom"`, `getrandom` calls this function instead of the OS.
    static STREAM: Mutex<Option<u64>> = Mutex::new(None);
    static BYTES_DRAWN: AtomicUsize = AtomicUsize::new(0);

    fn seed() -> u64 {
        std::env::var("OFM_FIXTURE_SEED")
            .expect("OFM_FIXTURE_SEED is set by the script")
            .parse()
            .expect("OFM_FIXTURE_SEED is a number")
    }

    /// splitmix64: small, and the same on every machine.
    fn next(state: &mut u64) -> u64 {
        *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = *state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// `getrandom`'s custom backend (0.3 and 0.4 share the symbol). The error type is a
    /// single non-zero i32 on this target, so this signature has its layout.
    #[unsafe(no_mangle)]
    unsafe extern "Rust" fn __getrandom_v03_custom(
        dest: *mut u8,
        len: usize,
    ) -> Result<(), core::num::NonZeroI32> {
        let mut stream = STREAM.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let state = stream.get_or_insert_with(seed);
        // `dest` may be uninitialised, so no `&mut [u8]` is ever made over it: each byte is
        // written through the pointer. Same bytes, in the same order, as before.
        for offset in 0..len {
            unsafe { dest.add(offset).write(next(state) as u8) };
        }
        BYTES_DRAWN.fetch_add(len, Ordering::SeqCst);
        Ok(())
    }

    fn played_for(game: &Game, club_id: &str) -> Vec<domain::league::Fixture> {
        game.league
            .as_ref()
            .map(|league| {
                league
                    .fixtures
                    .iter()
                    // League matches: a preseason friendly is not the matchday the save must hold.
                    .filter(|fixture| {
                        fixture.status == domain::league::FixtureStatus::Completed
                            && fixture.competition == domain::league::FixtureCompetition::League
                            && (fixture.home_team_id == club_id || fixture.away_team_id == club_id)
                    })
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    }

    #[test]
    #[ignore = "writes the v0.2.0 save fixture; run by scripts/generate-v020-save-fixture.sh"]
    fn write_v020_save_fixture() {
        let out = PathBuf::from(std::env::var("OFM_FIXTURE_OUT").expect("OFM_FIXTURE_OUT"));

        // A fixed year: the default is this year, which would make the save depend on the date.
        let startup = normalize_startup_options(Some(RawStartupOptions {
            start_year: Some(2026),
            start_phase: Some("seasonStart".to_string()),
            ..Default::default()
        }))
        .expect("startup options");
        let world = load_world_data(None).expect("a generated world");
        let clock = game_clock_for_world(&startup, &world.metadata).expect("a clock");
        // Synthetic: nothing about a real person goes into a file committed to a public repo.
        let manager = Manager::new(
            "mgr_user".to_string(),
            "Fixture".to_string(),
            "Manager".to_string(),
            "1980-01-01".to_string(),
            "England".to_string(),
        );
        let (mut game, stats_state) = build_game_from_world_data(clock, manager, &startup, world);
        // v0.2.0 has one league of every club, scheduled when the club is chosen.
        let club_id = game
            .teams
            .iter()
            .map(|team| team.id.clone())
            .min()
            .expect("a club");

        // As the game does it: select_team creates the save, playing on saves over it.
        let start_phase = start_phase_for_game(&game);
        let stats_state = bootstrap_team_selection(&mut game, &club_id, start_phase, stats_state)
            .expect("the club is taken over");
        let mut save_manager = SaveManager::init(&out.join("saves")).expect("a save manager");
        let save_id = create_new_save(&mut save_manager, &game, &stats_state, "Fixture Career")
            .expect("the career is saved");

        let state = StateManager::new();
        state.set_game(game);
        state.set_stats_state(stats_state);
        let mut days = 0;
        while played_for(&state.get_game(|g| g.clone()).expect("a game"), &club_id).is_empty() {
            assert!(days < 400, "no competitive match for the club in 400 days");
            crate::application::time_advancement::advance_time_with_mode(&state, "delegate")
                .expect("a day advances");
            days += 1;
        }
        let game = state.get_game(|g| g.clone()).expect("a game");
        let stats_state = state.get_stats_state(|s| s.clone()).unwrap_or_default();
        save_manager
            .save_game_with_stats(&game, &stats_state, &save_id)
            .expect("the career is saved again after the matchday");

        let drawn = BYTES_DRAWN.load(Ordering::SeqCst);
        assert!(drawn > 0, "the seeded randomness was never used: is the custom backend on?");

        let club = game.teams.iter().find(|team| team.id == club_id).expect("the club");
        let squad = game
            .players
            .iter()
            .filter(|player| player.team_id.as_deref() == Some(club_id.as_str()))
            .count();
        let played: Vec<serde_json::Value> = played_for(&game, &club_id)
            .iter()
            .map(|fixture| {
                let result = fixture.result.as_ref().expect("a played match has a result");
                serde_json::json!({
                    "id": fixture.id,
                    "date": fixture.date,
                    "matchday": fixture.matchday,
                    "home_team_id": fixture.home_team_id,
                    "away_team_id": fixture.away_team_id,
                    "home_goals": result.home_goals,
                    "away_goals": result.away_goals,
                })
            })
            .collect();
        let league_played = game
            .league
            .as_ref()
            .map(|league| {
                league
                    .fixtures
                    .iter()
                    .filter(|fixture| {
                        fixture.status == domain::league::FixtureStatus::Completed
                            && fixture.competition == domain::league::FixtureCompetition::League
                    })
                    .count()
            })
            .unwrap_or(0);
        let facts = serde_json::json!({
            "save_id": save_id,
            "save_name": "Fixture Career",
            "manager_name": format!("{} {}", game.manager.first_name, game.manager.last_name),
            "club_id": club_id,
            "club_name": club.name,
            "date": game.clock.current_date.format("%Y-%m-%d").to_string(),
            "days_advanced": days,
            "squad_count": squad,
            "team_count": game.teams.len(),
            "player_count": game.players.len(),
            "message_count": game.messages.len(),
            "league_matches_played": league_played,
            "club_matches_played": played,
            "user_version": db::migrations::MIGRATION_COUNT,
            "random_bytes_drawn": drawn,
        });
        std::fs::write(
            out.join("facts.json"),
            serde_json::to_string_pretty(&facts).expect("facts serialise") + "\n",
        )
        .expect("facts are written");
    }
}
