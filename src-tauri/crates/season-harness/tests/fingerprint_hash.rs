//! One hash of everything fixed runs did, so a change that is meant to alter nothing can show it altered nothing: run this on
//! the base commit and on the change, and compare the lines.
//!
//! `cargo test --release -p season-harness --test fingerprint_hash -- --ignored --nocapture --test-threads=1`
//!
//! The hash is `DefaultHasher` with its fixed keys, so it is stable for one toolchain; compare runs from the same one.
//!
//! It covers the whole game, so a change that adds a field moves every line. Run such a change with
//! `OFM_FINGERPRINT_WITHOUT=Player.the_field` (`Game.the_field` for one of the game itself; names separated by commas) and
//! its base without: the field is left out as if it had never been added, so the hashes are the same if nothing else
//! changed. Each line says how often each name was left out, and the run fails if one never was: it is misspelt, or on the
//! base.
//!
//! Set `OFM_FINGERPRINT_TRAILS` to a folder to also write each run's trail there. When two hashes differ, `diff` the two
//! trails: the first line that differs names the day, and its hashes name the part of the game.

use std::collections::BTreeMap;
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

/// Plays one run and prints its line. Adds to `left_out` how often each field was left out of it.
fn play(
    name: &str,
    spec: &WorldSpec,
    seasons: u32,
    cadence: Cadence,
    left_out: &mut BTreeMap<String, usize>,
) {
    let mut game = spec.build().expect("the world builds");
    let mut invariants = Invariants::new(&game);
    let mut trail = Trail::new(cadence).without(left_out.keys().cloned().collect());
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
    let mut note = String::new();
    for (field, count) in trail.left_out() {
        note.push_str(&format!(" without {field} ({count})"));
        *left_out.entry(field.to_string()).or_default() += count;
    }
    eprintln!("FINGERPRINT {name} {:016x}{note}", hash_of(&text));
}

/// The fields this run is to be blind to, from `OFM_FINGERPRINT_WITHOUT`, none left out yet.
fn fields_to_leave_out() -> BTreeMap<String, usize> {
    std::env::var("OFM_FINGERPRINT_WITHOUT")
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(|name| (name.to_string(), 0))
        .collect()
}

/// Given fixed seeds,
/// When each world is played its seasons,
/// Then one line per run shows the hash of the run, day by day in the small worlds and week by week in the shipped one.
#[test]
#[ignore = "prints hashes to compare across commits; run by hand in release mode"]
fn the_fingerprint_hash_of_fixed_runs() {
    let mut left_out = fields_to_leave_out();
    for seed in [1, 2, 3] {
        play(
            &format!("gate seed {seed} two seasons"),
            &WorldSpec::gate(seed),
            2,
            Cadence::Daily,
            &mut left_out,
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
        &mut left_out,
    );
    // A followed season settles most of the world by scoreline, so the full day every other club
    // plays is only covered by a run with every competition followed.
    play(
        "shipped seed 1 one season every match real",
        &WorldSpec::shipped(1).with_scope(Scope::Everything),
        1,
        Cadence::Weekly,
        &mut left_out,
    );
    let never: Vec<&String> = left_out
        .iter()
        .filter(|(_, count)| **count == 0)
        .map(|(name, _)| name)
        .collect();
    assert!(
        never.is_empty(),
        "no world has {never:?} to leave out: a name is `Type.field`, and the base does not have a new one"
    );
}
