//! The domestic divisions of a running world, and how far apart the clubs of each are (#1524).

use std::collections::{BTreeMap, HashMap, HashSet};

use domain::league::League;
use domain::team::Team;
use ofm_core::club_rating::{Availability, club_ovr};
use ofm_core::game::Game;
use ofm_core::world::ladder::{LadderTable, is_ladder_table, ladder_levels};

/// A division: a league table of a nation, and its clubs.
pub struct Division<'a> {
    /// The country whose league it is, or the league itself for one that names no country: the game
    /// treats that as a top flight of its own.
    pub nation: String,
    /// Which of its nation's tables it is, from the top down, 1 first. Parallel regional groups are
    /// each a table.
    pub tier: u32,
    /// How far down the pyramid, the lower the higher up. Parallel regional groups share a level.
    pub level: u32,
    pub league: &'a League,
    pub clubs: Vec<&'a Team>,
}

/// Every domestic division, a nation's from the top down. A club is in the first league that lists
/// it: a split season is two competitions with the same clubs.
pub fn divisions(game: &Game) -> Vec<Division<'_>> {
    let teams: HashMap<&str, &Team> = game
        .teams
        .iter()
        .map(|team| (team.id.as_str(), team))
        .collect();
    let mut leagues: Vec<&League> = game
        .competitions
        .iter()
        .filter(|league| is_ladder_table(league))
        .collect();
    leagues.sort_by_key(|league| league.priority);
    let levels = ladder_levels(
        &leagues
            .iter()
            .map(|league| LadderTable::from(*league))
            .collect::<Vec<_>>(),
    );
    let mut seen: HashSet<&str> = HashSet::new();
    let mut tiers: BTreeMap<String, u32> = BTreeMap::new();
    let mut divisions = Vec::new();
    for league in leagues {
        let clubs: Vec<&Team> = league
            .participant_ids
            .iter()
            .filter(|club| seen.insert(club.as_str()))
            .filter_map(|club| teams.get(club.as_str()).copied())
            .collect();
        if clubs.is_empty() {
            continue;
        }
        let nation = league
            .country_id
            .clone()
            .unwrap_or_else(|| league.id.clone());
        let tier = tiers.entry(nation.clone()).or_insert(0);
        *tier += 1;
        divisions.push(Division {
            nation,
            tier: *tier,
            level: levels[league.id.as_str()],
            league,
            clubs,
        });
    }
    divisions
}

/// The variance of a division's clubs about their own mean: of these clubs, not an estimate for a
/// larger set, since they are all the clubs it has.
fn table_variance(ratings: &[f64]) -> f64 {
    let count = ratings.len() as f64;
    let mean = ratings.iter().sum::<f64>() / count;
    ratings
        .iter()
        .map(|rating| (rating - mean).powi(2))
        .sum::<f64>()
        / count
}

/// The spread of a kind of division: the root of its tables' mean variance, every table counting
/// the same whatever its size. `pooled_sd` in `scripts/division_spread.py` is the same figure, the
/// one #1524's target of 2.45 is stated in.
fn spread_of_tables(variances: &[f64]) -> Option<f64> {
    (!variances.is_empty()).then(|| (variances.iter().sum::<f64>() / variances.len() as f64).sqrt())
}

/// How far apart the clubs of a division are in `worlds`, by full-strength Club OVR: in the nations
/// whose pyramid has one level, and in the nations with more. One world at a time, so many can be
/// read without holding them all. `None` for a kind of nation the worlds do not have.
pub fn spread_by_division_count(
    worlds: impl IntoIterator<Item = Game>,
) -> (Option<f64>, Option<f64>) {
    // One level, more than one.
    let mut variances = [Vec::new(), Vec::new()];
    for game in worlds {
        let divisions = divisions(&game);
        let mut levels: HashMap<&str, HashSet<u32>> = HashMap::new();
        for division in &divisions {
            levels
                .entry(division.nation.as_str())
                .or_default()
                .insert(division.level);
        }
        for division in &divisions {
            let ratings: Vec<f64> = division
                .clubs
                .iter()
                .filter_map(|club| club_ovr(&game, &club.id, Availability::FullStrength))
                .collect();
            if ratings.is_empty() {
                continue;
            }
            let many_levels = levels[division.nation.as_str()].len() > 1;
            variances[usize::from(many_levels)].push(table_variance(&ratings));
        }
    }
    let [one, more] = variances;
    (spread_of_tables(&one), spread_of_tables(&more))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::worlds::WorldSpec;
    use domain::league::{Berth, BerthRule};

    /// Given a table of four clubs rated 60, 64, 66 and 70 and one of two rated 50 and 52,
    /// When their spread is taken,
    /// Then it is the root of the mean of their variances, 13 and 1: neither divided by one club
    ///      less, nor weighed by how many clubs a table has.
    #[test]
    fn a_spread_is_the_root_of_the_tables_mean_variance() {
        let tables = [vec![60.0, 64.0, 66.0, 70.0], vec![50.0, 52.0]];

        let variances: Vec<f64> = tables.iter().map(|table| table_variance(table)).collect();

        assert_eq!(variances, [13.0, 1.0]);
        assert_eq!(spread_of_tables(&variances), Some(7.0_f64.sqrt()));
        assert_eq!(spread_of_tables(&[]), None);
    }

    /// Given England's two divisions, first as they are and then with both sending their champion
    ///       to Portugal's league,
    /// When the divisions are listed,
    /// Then they are two levels, and then two groups of one level, each still a table of its own.
    #[test]
    fn parallel_groups_are_two_tables_of_one_level() {
        let mut game = WorldSpec::gate(1).build().expect("the world builds");
        let english = |game: &Game| -> Vec<(u32, u32)> {
            divisions(game)
                .iter()
                .filter(|division| division.nation == "ENG")
                .map(|division| (division.tier, division.level))
                .collect()
        };
        let apart = english(&game);
        let portugal = game
            .competitions
            .iter()
            .find(|league| is_ladder_table(league) && league.country_id.as_deref() == Some("PT"))
            .map(|league| league.id.clone())
            .expect("Portugal has a league");

        for league in &mut game.competitions {
            if is_ladder_table(league) && league.country_id.as_deref() == Some("ENG") {
                league.berths = vec![Berth {
                    target: portugal.clone(),
                    rule: BerthRule::PositionRange { from: 1, to: 1 },
                    fallback_to: None,
                }];
            }
        }
        let grouped = english(&game);

        assert_eq!(apart.len(), 2);
        assert_ne!(apart[0].1, apart[1].1);
        assert_eq!(grouped, [(1, apart[0].1), (2, apart[0].1)]);
    }
}
