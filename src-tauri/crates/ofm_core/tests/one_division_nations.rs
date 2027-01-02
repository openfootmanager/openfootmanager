//! A generated nation with one division is not moved by what its neighbours' divisions are (#1524).

use std::collections::{BTreeMap, HashSet};

use ofm_core::generator::{self, clubs::WorldGenConfig, definitions::DefinitionSources};

const SEED: u64 = 1_524;
const OPENING_YEAR: u32 = 2026;

/// The digest of the clubs and players of every nation with one division, recorded with the stretch
/// of #1524 taken out of the generator.
///
/// Recorded again after #869, which changed the ages and the lift every club opens with. With both
/// put back the generator still gives the value recorded before, 14_845_190_545_798_478_922.
///
/// And again after #1739, which gives every club a first goalkeeper in his prime. With him drawn like
/// any other senior it is still 2_104_923_493_688_498_485, and without the stretch it is the same.
///
/// Recorded again with the larger name pools, which move every draw after a name. With the old pools,
/// and no second name or lending nation, the value is still the one recorded after #1739,
/// 12_403_576_092_880_487_064.
const ONE_DIVISION_NATIONS: u64 = 8_401_924_008_150_700_350;

/// FNV-1a, whose answer does not depend on the toolchain.
fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

/// Given a world generated from a seed for a fixed year
/// When the clubs and players of its one-division nations are digested
/// Then the digest is the one recorded without the stretch: only a nation with more divisions moves
#[test]
fn a_one_division_nation_is_generated_as_it_was_before_the_stretch() {
    let sources = DefinitionSources::embedded_only();
    let tiers: BTreeMap<String, usize> = WorldGenConfig::standard_from(&sources)
        .nations
        .iter()
        .map(|nation| (nation.code.clone(), nation.tiers))
        .collect();
    let (teams, players, _) =
        generator::generate_world_seeded_in(SEED, Some(OPENING_YEAR), &sources);
    let clubs: Vec<_> = teams
        .iter()
        .filter(|team| tiers.get(&team.football_nation) == Some(&1))
        .collect();
    let ids: HashSet<&str> = clubs.iter().map(|team| team.id.as_str()).collect();
    assert!(ids.len() > 100, "the one-division nations: {}", ids.len());

    let projection = serde_json::json!({
        "clubs": clubs.iter().map(|team| serde_json::json!([
            team.id, team.reputation, team.finance, team.wage_budget,
        ])).collect::<Vec<_>>(),
        "players": players.iter()
            .filter(|player| player.team_id.as_deref().is_some_and(|club| ids.contains(club)))
            .map(|player| serde_json::json!([
                player.id, player.date_of_birth, player.attributes, player.potential,
            ])).collect::<Vec<_>>(),
    });

    assert_eq!(
        fnv1a(projection.to_string().as_bytes()),
        ONE_DIVISION_NATIONS
    );
}
