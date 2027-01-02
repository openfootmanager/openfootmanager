//! A new world sizes every club's ground by its reputation (#678), and nothing else about the
//! world changes: the capacity is still drawn at the same point of the seeded stream, so every
//! club, player and staff member built after it comes out as it always did.

use std::sync::OnceLock;

use domain::team::Team;
use ofm_core::generator::{self, definitions::DefinitionSources};
use ofm_core::stadium_capacity::{CAPACITY_MAX, CAPACITY_MIN, capacity_for};

const SEED: u64 = 20_260_820;

/// The digest of what the seed generates, taken over the fields below and not over the whole
/// serialized world, so that a PR which adds a field to `Team`, `Player` or `Staff` does not move
/// it: only a change to a seeded draw does. Recorded from the generator at `813cb40f3` (develop
/// with #1564, the last commit before the rule), three runs agreeing. `generate_world_seeded_in`
/// did not exist there: it was ported back to that commit for the recording, and nothing else was.
///
/// Recorded again after #1524, which moves the players of every nation with two divisions on
/// purpose. With that change's stretch taken out the generator still gives the value recorded
/// before the rule, 6_747_672_831_437_171_120, so nothing but the stretch moved it; and giving
/// every ground the same size leaves the new value as it is.
///
/// Recorded again after #869, which draws the ages of a new world from a table and lifts the clubs'
/// players to pay for it. With even ages, the old lift and no difference for grown players the
/// generator still gives the value recorded before, 1_812_905_030_515_560_469.
///
/// And again after #1739, which gives every club a first goalkeeper in his prime. With him drawn like
/// any other senior it is still 5_969_404_423_490_976_011.
///
/// Recorded again with the larger name pools, which move every draw after a name. With the old pools,
/// and no second name or lending nation, the value is still the one recorded after #1739,
/// 90_254_146_393_102_894.
const SEEDED_FIELDS: u64 = 6_703_403_381_060_121_252;

/// The year the pinned world opens in. A world opens in the real calendar year unless told, so
/// ages and contract dates would move the digest every 1 January.
const OPENING_YEAR: u32 = 2026;

fn world() -> &'static (Vec<Team>, u64) {
    static WORLD: OnceLock<(Vec<Team>, u64)> = OnceLock::new();
    WORLD.get_or_init(|| {
        let (teams, players, staff) = generator::generate_world_seeded_in(
            SEED,
            Some(OPENING_YEAR),
            &DefinitionSources::embedded_only(),
        );
        // The fields a seeded draw decides: who a club is and what it starts with, and who a
        // person is and how good he is. Not the ground, the one field the rule changes.
        let projection = serde_json::json!({
            "teams": teams.iter().map(|t| serde_json::json!([
                t.id, t.name, t.reputation, t.finance, t.wage_budget, t.transfer_budget,
                t.founded_year,
            ])).collect::<Vec<_>>(),
            "players": players.iter().map(|p| serde_json::json!([
                p.id, p.date_of_birth, p.attributes, p.team_id,
            ])).collect::<Vec<_>>(),
            "staff": staff.iter().map(|s| serde_json::json!([s.id, s.attributes])).collect::<Vec<_>>(),
        });
        (teams, fnv1a(projection.to_string().as_bytes()))
    })
}

/// FNV-1a: a hash whose answer does not depend on the toolchain, which `DefaultHasher` does not
/// promise.
fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// Given a world generated from a seed for a fixed year
/// When the fields a seeded draw decides are digested (clubs, ages, attributes, budgets)
/// Then the digest is the recorded one: the ground's size moves no other field
#[test]
fn the_rule_changes_no_field_but_capacity() {
    assert_eq!(
        world().1,
        SEEDED_FIELDS,
        "a seeded field moved (the digest is the left-hand value). Re-record the constant only when a \
         change meant to move it did so, after showing that the generator without that change still \
         gives the recorded value; never to make this pass"
    );
}

/// Given a generated world
/// When each club's ground is read
/// Then it lies between the smallest and the largest the rule gives its reputation
#[test]
fn every_new_club_has_the_ground_its_reputation_gives() {
    let (teams, _) = world();
    assert!(teams.len() > 100, "a whole world");
    for team in teams {
        let (smallest, largest) = (
            capacity_for(team.reputation, 0.0),
            capacity_for(team.reputation, 1.0),
        );
        assert!(
            (smallest..=largest).contains(&team.stadium_capacity),
            "{} (reputation {}) has {} seats, the rule gives {smallest} to {largest}",
            team.name,
            team.reputation,
            team.stadium_capacity
        );
        assert!((CAPACITY_MIN..=CAPACITY_MAX).contains(&team.stadium_capacity));
    }
}

/// Given a generated world
/// When reputation and capacity are correlated across its clubs
/// Then they are strongly and positively correlated (it was about zero when capacity was a
///      uniform draw)
#[test]
fn a_new_worlds_reputation_and_capacity_move_together() {
    let (teams, _) = world();
    let n = teams.len() as f64;
    let reputation: Vec<f64> = teams.iter().map(|t| f64::from(t.reputation)).collect();
    let capacity: Vec<f64> = teams
        .iter()
        .map(|t| f64::from(t.stadium_capacity))
        .collect();
    let mean = |values: &[f64]| values.iter().sum::<f64>() / n;
    let (mean_r, mean_c) = (mean(&reputation), mean(&capacity));
    let covariance: f64 = reputation
        .iter()
        .zip(&capacity)
        .map(|(r, c)| (r - mean_r) * (c - mean_c))
        .sum();
    let spread = |values: &[f64], mean: f64| values.iter().map(|v| (v - mean).powi(2)).sum::<f64>();
    let correlation = covariance / (spread(&reputation, mean_r) * spread(&capacity, mean_c)).sqrt();
    assert!(correlation > 0.9, "correlation {correlation:.3}");
}

/// Given the same seed generated twice
/// When the grounds are compared
/// Then every club's capacity is the same
#[test]
fn the_same_seed_sizes_every_ground_the_same() {
    let again = generator::generate_world_seeded_in(
        SEED,
        Some(OPENING_YEAR),
        &DefinitionSources::embedded_only(),
    )
    .0;
    let first = &world().0;
    assert_eq!(first.len(), again.len());
    for (a, b) in first.iter().zip(&again) {
        assert_eq!((&a.id, a.stadium_capacity), (&b.id, b.stadium_capacity));
    }
}
