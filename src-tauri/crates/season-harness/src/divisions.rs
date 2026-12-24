//! The domestic divisions of a running world, and how far apart the clubs of each are (#1524).

use std::collections::{BTreeMap, HashMap, HashSet};

use domain::league::League;
use domain::team::Team;
use ofm_core::club_rating::{Availability, club_ovr};
use ofm_core::game::Game;
use ofm_core::world::ladder::is_ladder_table;

/// A division: the nation whose league it is, its place in the pyramid (1 is the top), its league and its clubs.
pub struct Division<'a> {
    pub nation: String,
    pub tier: u32,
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
        let Some(first) = clubs.first() else { continue };
        let nation = league
            .country_id
            .clone()
            .unwrap_or_else(|| first.football_nation.clone());
        let tier = tiers.entry(nation.clone()).or_insert(0);
        *tier += 1;
        divisions.push(Division {
            nation,
            tier: *tier,
            league,
            clubs,
        });
    }
    divisions
}

/// The squares of `ratings` about their own mean, summed, and their degrees of freedom.
fn squares_about_the_mean(ratings: &[f64]) -> (f64, usize) {
    let mean = ratings.iter().sum::<f64>() / ratings.len().max(1) as f64;
    let squares = ratings.iter().map(|rating| (rating - mean).powi(2)).sum();
    (squares, ratings.len().saturating_sub(1))
}

/// How far apart the clubs of a division are in `worlds`, as the standard deviation of their
/// full-strength Club OVR about their own division's mean: in the nations with one division, and
/// in the nations with more. One world at a time, so many can be read without holding them all.
/// `None` for a kind of nation the worlds do not have.
pub fn spread_by_division_count(
    worlds: impl IntoIterator<Item = Game>,
) -> (Option<f64>, Option<f64>) {
    // One division, more than one: the squares about each division's mean and their freedom.
    let mut sums = [(0.0, 0_usize); 2];
    for game in worlds {
        let divisions = divisions(&game);
        let mut counts: HashMap<&str, usize> = HashMap::new();
        for division in &divisions {
            *counts.entry(division.nation.as_str()).or_default() += 1;
        }
        for division in &divisions {
            let ratings: Vec<f64> = division
                .clubs
                .iter()
                .filter_map(|club| club_ovr(&game, &club.id, Availability::FullStrength))
                .collect();
            let (squares, freedom) = squares_about_the_mean(&ratings);
            let sum = &mut sums[usize::from(counts[division.nation.as_str()] > 1)];
            sum.0 += squares;
            sum.1 += freedom;
        }
    }
    let [one, more] =
        sums.map(|(squares, freedom)| (freedom > 0).then(|| (squares / freedom as f64).sqrt()));
    (one, more)
}
