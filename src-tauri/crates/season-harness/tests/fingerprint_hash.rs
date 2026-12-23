//! One hash of everything fixed runs did, so a change that is meant to alter nothing can show it altered nothing: run this on
//! the base commit and on the change, and compare the lines.
//!
//! `cargo test --release -p season-harness --test fingerprint_hash -- --ignored --nocapture --test-threads=1`
//!
//! The hash is `DefaultHasher` with its fixed keys, so it is stable for one toolchain; compare runs from the same one.
//!
//! It covers the whole game, so a change that adds a field moves every line. Compare such a change with
//! `OFM_FINGERPRINT_WITHOUT=the_field` (names separated by commas) set on both sides. It leaves the field out of that run
//! only, and each line says what was left out and how often: never on the base, and never at all if the name is misspelt.
//!
//! Set `OFM_FINGERPRINT_TRAILS` to a folder to also write each run's trail there. When two hashes differ, `diff` the two
//! trails: the first line that differs names the day, and its hashes name the part of the game.

use std::hash::{DefaultHasher, Hash, Hasher};

use season_harness::driver::{RunOptions, run_seasons};
use season_harness::fingerprint::{Cadence, Trail};
use season_harness::invariants::Invariants;
use season_harness::worlds::{Scope, WorldSpec};

fn hash_of(text: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

fn play(name: &str, spec: &WorldSpec, seasons: u32, cadence: Cadence) {
    let mut game = spec.build().expect("the world builds");
    let mut invariants = Invariants::new(&game);
    let without = fields_to_leave_out();
    let mut trail = Trail::new(cadence).without(without.clone());
    run_seasons(
        &mut game,
        RunOptions::seasons(seasons),
        &mut (&mut invariants, &mut trail),
    )
    .expect("the seasons play");
    let text = trail.text();
    if let Some(folder) = std::env::var_os("OFM_FINGERPRINT_TRAILS") {
        let file = std::path::Path::new(&folder).join(format!("{}.txt", name.replace(' ', "-")));
        std::fs::write(file, &text).expect("the trail is written");
    }
    let note = if without.is_empty() {
        String::new()
    } else {
        format!(" without {without:?}: {} left out", trail.left_out())
    };
    eprintln!("FINGERPRINT {name} {:016x}{note}", hash_of(&text));
}

/// The fields this run is to be blind to, from `OFM_FINGERPRINT_WITHOUT`.
fn fields_to_leave_out() -> Vec<String> {
    std::env::var("OFM_FINGERPRINT_WITHOUT")
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_string)
        .collect()
}

/// Given fixed seeds,
/// When each world is played its seasons,
/// Then one line per run shows the hash of the run, day by day in the small worlds and week by week in the shipped one.
#[test]
#[ignore = "prints hashes to compare across commits; run by hand in release mode"]
fn the_fingerprint_hash_of_fixed_runs() {
    for seed in [1, 2, 3] {
        play(
            &format!("gate seed {seed} two seasons"),
            &WorldSpec::gate(seed),
            2,
            Cadence::Daily,
        );
    }
    // Every club squad in this package is authored, so the bell draws nothing for them: this line
    // must be the same before and after a change to the bell. The free agents the world adds around
    // the clubs are generated and are left out on purpose.
    let authored = WorldSpec::authored_only_package(1)
        .build()
        .expect("the package builds");
    let mut club_squads: Vec<String> = authored
        .players
        .iter()
        .filter(|player| player.team_id.is_some())
        .map(|player| {
            format!(
                "{} {:?} {} {}",
                player.id, player.team_id, player.ovr, player.potential
            )
        })
        .collect();
    club_squads.sort_unstable();
    eprintln!(
        "FINGERPRINT authored-only club squads {:016x}",
        hash_of(&club_squads.join("\n"))
    );
    play(
        "shipped seed 1 one season",
        &WorldSpec::shipped(1),
        1,
        Cadence::Weekly,
    );
    // A followed season settles most of the world by scoreline, so the full day every other club
    // plays is only covered by a run with every competition active.
    play(
        "shipped seed 1 one season every match real",
        &WorldSpec::shipped(1).with_scope(Scope::Everything),
        1,
        Cadence::Weekly,
    );
}
