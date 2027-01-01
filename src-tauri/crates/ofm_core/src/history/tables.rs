use crate::end_of_season::club_records::season_record;
use crate::game::Game;
use crate::schedule::league_table_legs;
use crate::seed::{rng_for_seed, standard_normal};
use crate::slices::teams::league_member_ids;
use crate::world::ladder::is_ladder_table;
use domain::league::{League, StandingEntry};
use rand::{Rng, RngExt};
use std::collections::{HashMap, HashSet};

/// One league's table for one past season, best club first.
pub(super) struct PastTable {
    /// The competition a club's record of the season names.
    pub(super) competition_id: String,
    pub(super) standings: Vec<StandingEntry>,
}

/// The clubs of one domestic league, and how they meet.
struct LeagueGroup {
    /// The id its stream of randomness is keyed on.
    key: String,
    /// The competition its tables are filed under.
    competition_id: String,
    team_ids: Vec<String>,
    /// How many times two clubs meet in the season, or in the half of it the tables are of.
    legs: u8,
}

/// The leagues of the world's pyramids (`is_ladder_table`), the ones a career season files a club's
/// record under. A club in none of them has no past table: a place in one would be in no league.
///
/// A club is in one group only. A second league over the same clubs (a Clausura after its Apertura)
/// is not a second table, because a club has one record per season: like a career's, it is that of
/// the half the year ends on.
fn historical_league_groups(game: &Game) -> Vec<LeagueGroup> {
    let clubs: HashSet<&str> = game.teams.iter().map(|team| team.id.as_str()).collect();
    let mut placed: HashSet<&str> = HashSet::new();
    let mut groups: Vec<LeagueGroup> = Vec::new();
    // The league each group is filed under, in step with `groups`.
    let mut filed_under: Vec<&League> = Vec::new();

    for league in game.competitions.iter().filter(|c| is_ladder_table(c)) {
        let roster = roster_of(league);
        let half = filed_under
            .iter()
            .position(|other| roster_of(other) == roster);
        if let Some(index) = half {
            // The lowest id keeps the shipped Apertura's seed and club order in either listing.
            let group = &mut groups[index];
            if league.id < group.key {
                group.key.clone_from(&league.id);
                group.team_ids = league_member_ids(league)
                    .into_iter()
                    .filter(|id| group.team_ids.iter().any(|member| member.as_str() == *id))
                    .map(str::to_string)
                    .collect();
            }
            let previous = filed_under[index];
            if (last_match_day(league), &league.id) > (last_match_day(previous), &previous.id) {
                group.competition_id.clone_from(&league.id);
                group.legs = league_table_legs(league);
                filed_under[index] = league;
            }
            continue;
        }
        let members: Vec<&str> = league_member_ids(league)
            .into_iter()
            .filter(|id| clubs.contains(id) && !placed.contains(id))
            .collect();
        if members.len() < 2 {
            continue;
        }
        placed.extend(&members);
        groups.push(LeagueGroup {
            key: league.id.clone(),
            competition_id: league.id.clone(),
            team_ids: members.into_iter().map(str::to_string).collect(),
            legs: league_table_legs(league),
        });
        filed_under.push(league);
    }

    groups
}

fn roster_of(league: &League) -> HashSet<&str> {
    league_member_ids(league).into_iter().collect()
}

pub(super) fn last_match_day(league: &League) -> Option<&str> {
    league
        .fixtures
        .iter()
        .map(|fixture| fixture.date.as_str())
        .max()
}

// The one parameter set the past is tuned with, against real leagues: over twelve to twenty
// seasons a top flight sees 3 to 7 champions, its favourite (the best-reputation club) wins
// 30 to 50% of the titles, and the champion's points run 75 to 100 with a real spread.
//
/// How many goals of log-ratio a standard deviation of reputation is worth: the pull of
/// reputation on a club's strength.
const STRENGTH_PER_REPUTATION_SD: f64 = 0.5;

/// The spread of a club's form around what its reputation says.
const FORM_SD: f64 = 0.2;

/// How much of a club's form carries into the next season: dynasties form and break.
const FORM_PERSISTENCE: f64 = 0.7;

/// The chance in a season that a club's form is knocked by something (a manager, a takeover, an
/// injury crisis), and how hard.
const SHOCK_CHANCE: f64 = 0.03;

const SHOCK_SD: f64 = 0.4;

/// Goals a home and an away side score when the clubs are level: the home edge.
const HOME_GOALS: f64 = 1.50;

const AWAY_GOALS: f64 = 1.15;

/// A Poisson draw of mean `mean` (Knuth): the goals a side scores.
fn poisson(rng: &mut impl Rng, mean: f64) -> u32 {
    let limit = (-mean).exp();
    let mut goals = 0;
    let mut product: f64 = rng.random_range(0.0..1.0);
    while product > limit {
        goals += 1;
        product *= rng.random_range(0.0..1.0);
    }
    goals
}

/// A club's strength this season, in log-goals: what its reputation says, relative to its league,
/// plus its form.
fn strengths_of(reputations: &[f64], form: &[f64]) -> Vec<f64> {
    let count = reputations.len() as f64;
    let mean = reputations.iter().sum::<f64>() / count;
    let spread = (reputations.iter().map(|r| (r - mean).powi(2)).sum::<f64>() / count).sqrt();
    reputations
        .iter()
        .zip(form)
        .map(|(reputation, form)| {
            let standard = if spread > 0.0 {
                (reputation - mean) / spread
            } else {
                0.0
            };
            STRENGTH_PER_REPUTATION_SD * standard + form
        })
        .collect()
}

/// Plays every fixture of a season in which clubs of these `strengths` meet `legs` times, and
/// returns the table, best first. Each pair of legs is played home and away; in an odd one every
/// club is at home for about half its matches.
fn play_season(
    team_ids: &[String],
    strengths: &[f64],
    legs: u8,
    rng: &mut impl Rng,
) -> Vec<StandingEntry> {
    let mut table: Vec<StandingEntry> = team_ids
        .iter()
        .map(|id| StandingEntry::new(id.clone()))
        .collect();
    let clubs = table.len();
    for _ in 0..legs / 2 {
        for home in 0..clubs {
            for away in (0..clubs).filter(|away| *away != home) {
                play_match(&mut table, strengths, (home, away), rng);
            }
        }
    }
    if legs % 2 == 1 {
        for one in 0..clubs {
            for other in one + 1..clubs {
                let pairing = if (one + other).is_multiple_of(2) {
                    (one, other)
                } else {
                    (other, one)
                };
                play_match(&mut table, strengths, pairing, rng);
            }
        }
    }
    order_table(&mut table);
    table
}

fn play_match(
    table: &mut [StandingEntry],
    strengths: &[f64],
    (home, away): (usize, usize),
    rng: &mut impl Rng,
) {
    let edge = strengths[home] - strengths[away];
    let home_goals = poisson(rng, HOME_GOALS * (edge / 2.0).exp());
    let away_goals = poisson(rng, AWAY_GOALS * (-edge / 2.0).exp());
    record_result(&mut table[home], home_goals, away_goals);
    record_result(&mut table[away], away_goals, home_goals);
}

/// Best first: points, then goal difference, then goals scored, then the club's id so the order
/// is the same on every run.
fn order_table(table: &mut [StandingEntry]) {
    table.sort_by(|left, right| {
        right
            .points
            .cmp(&left.points)
            .then_with(|| goal_difference(right).cmp(&goal_difference(left)))
            .then_with(|| right.goals_for.cmp(&left.goals_for))
            .then_with(|| left.team_id.cmp(&right.team_id))
    });
}

fn goal_difference(entry: &StandingEntry) -> i64 {
    i64::from(entry.goals_for) - i64::from(entry.goals_against)
}

fn record_result(entry: &mut StandingEntry, scored: u32, conceded: u32) {
    entry.played += 1;
    entry.goals_for += scored;
    entry.goals_against += conceded;
    match scored.cmp(&conceded) {
        std::cmp::Ordering::Greater => {
            entry.won += 1;
            entry.points += 3;
        }
        std::cmp::Ordering::Equal => {
            entry.drawn += 1;
            entry.points += 1;
        }
        std::cmp::Ordering::Less => entry.lost += 1,
    }
}

/// Moves every club's form on one season: part of last season's carries over (so a good run
/// lasts, and a dynasty can break), the rest is new, and now and then something knocks it
/// (a manager, a takeover, an injury crisis). The spread of a club's form stays `form_sd` (plus
/// the shocks).
fn advance_form(form: &mut [f64], form_sd: f64, rng: &mut impl Rng) {
    let carried = (1.0 - FORM_PERSISTENCE * FORM_PERSISTENCE).sqrt();
    for club_form in form.iter_mut() {
        *club_form = FORM_PERSISTENCE * *club_form + carried * form_sd * standard_normal(rng);
        if rng.random_range(0.0..1.0) < SHOCK_CHANCE {
            *club_form += SHOCK_SD * standard_normal(rng);
        }
    }
}

/// The tables of one league over `seasons` seasons, oldest first. Its clubs' form carries from
/// one season to the next, and the draws come from a stream of the world's seed and the league
/// alone: the same world has the same past, another world another.
fn simulate_league_past(
    world_seed: u64,
    group: &LeagueGroup,
    reputations: &[f64],
    seasons: usize,
) -> Vec<Vec<StandingEntry>> {
    simulate_league_with_form(world_seed, group, reputations, seasons, FORM_SD)
}

/// [`simulate_league_past`] with the spread of the clubs' form given (a test reads the model
/// without its form to see what the form adds).
fn simulate_league_with_form(
    world_seed: u64,
    group: &LeagueGroup,
    reputations: &[f64],
    seasons: usize,
    form_sd: f64,
) -> Vec<Vec<StandingEntry>> {
    let mut rng = rng_for_seed(world_seed, &format!("history/{}", group.key), "-");
    let mut form: Vec<f64> = reputations
        .iter()
        .map(|_| form_sd * standard_normal(&mut rng))
        .collect();
    (0..seasons)
        .map(|_| {
            advance_form(&mut form, form_sd, &mut rng);
            let strengths = strengths_of(reputations, &form);
            play_season(&group.team_ids, &strengths, group.legs, &mut rng)
        })
        .collect()
}

/// Every league's table for each of the `seasons` seasons before the career: one entry per season,
/// oldest first, holding one table per league.
pub(super) fn simulate_past_tables(game: &Game, seasons: usize) -> Vec<Vec<PastTable>> {
    let reputation_of: HashMap<&str, f64> = game
        .teams
        .iter()
        .map(|team| (team.id.as_str(), f64::from(team.reputation)))
        .collect();
    let mut past: Vec<Vec<PastTable>> = (0..seasons).map(|_| Vec::new()).collect();
    for group in historical_league_groups(game) {
        let reputations: Vec<f64> = group
            .team_ids
            .iter()
            .map(|id| reputation_of.get(id.as_str()).copied().unwrap_or(0.0))
            .collect();
        let tables = simulate_league_past(game.seed, &group, &reputations, seasons);
        for (season, standings) in past.iter_mut().zip(tables) {
            season.push(PastTable {
                competition_id: group.competition_id.clone(),
                standings,
            });
        }
    }
    past
}

/// Each club's place in its own league's table and its row, for the season whose tables these are.
fn positions_by_team(tables: &[PastTable]) -> HashMap<&str, (u32, &StandingEntry)> {
    tables
        .iter()
        .flat_map(|table| (1..).zip(&table.standings))
        .map(|(position, standing)| (standing.team_id.as_str(), (position, standing)))
        .collect()
}

pub(super) fn upsert_team_history(game: &mut Game, season: u32, tables: &[PastTable]) {
    let competition_of: HashMap<&str, &str> = tables
        .iter()
        .flat_map(|table| {
            table
                .standings
                .iter()
                .map(move |standing| (standing.team_id.as_str(), table.competition_id.as_str()))
        })
        .collect();
    let standings_by_team = positions_by_team(tables);

    for team in game.teams.iter_mut() {
        let Some((league_position, standing)) = standings_by_team.get(team.id.as_str()) else {
            continue;
        };

        let competition_id = competition_of
            .get(team.id.as_str())
            .copied()
            .unwrap_or_default();
        team.history.push(season_record(
            standing,
            *league_position,
            season,
            competition_id,
        ));
        team.history.sort_by_key(|record| record.season);
    }
}

#[cfg(test)]
mod tests {
    use crate::history::generate_past_tables;
    use crate::history::tests::{make_game, make_team};
    use crate::{clock::GameClock, game::Game};
    use domain::date::Day;
    use domain::{league::League, manager::Manager, team::TeamSeasonRecord};

    #[test]
    fn historical_standings_use_per_league_match_counts() {
        use domain::league::{League, StandingEntry};

        let clock = GameClock::new(Day::from_ymd(2032, 7, 1).unwrap().midnight());
        let manager = Manager::new(
            "mgr".to_string(),
            "Alex".to_string(),
            "Manager".to_string(),
            "1980-01-01".to_string(),
            "England".to_string(),
        );
        let teams = (0..12).map(make_team).collect::<Vec<_>>();
        let mut game = Game::new(clock, manager, teams, vec![], vec![], vec![]);

        let division = |id: &str, range: std::ops::Range<usize>| League {
            id: id.to_string(),
            name: id.to_string(),
            season: 2031,
            standings: range
                .map(|index| StandingEntry::new(format!("team-{}", index + 1)))
                .collect(),
            ..League::default()
        };
        // Two 6-team domestic leagues, not one 12-team mega-league.
        game.competitions = vec![division("league-a", 0..6), division("league-b", 6..12)];

        let tables = super::simulate_past_tables(&game, 1);
        let standings: Vec<_> = tables[0]
            .iter()
            .flat_map(|table| &table.standings)
            .collect();

        assert_eq!(standings.len(), 12);
        // A 6-team double round robin is (6-1)*2 = 10 matches — not the
        // (12-1)*2 = 22 a single combined table would produce.
        assert!(
            standings.iter().all(|entry| entry.played == 10),
            "expected per-league 10-match seasons, got {:?}",
            standings
                .iter()
                .map(|entry| entry.played)
                .collect::<Vec<_>>()
        );
    }

    /// Given a world of two domestic leagues of two clubs each,
    /// When its past seasons are generated,
    /// Then every club's records name the league the club plays in.
    #[test]
    fn generated_past_records_name_their_league() {
        let mut game = make_game();
        let ids: Vec<String> = game.teams.iter().map(|team| team.id.clone()).collect();
        game.competitions.clear();
        for (league_id, clubs) in [("div-a", &ids[..2]), ("div-b", &ids[2..])] {
            game.competitions.push(League::new(
                league_id.to_string(),
                league_id.to_string(),
                2032,
                clubs,
            ));
        }

        generate_past_tables(&mut game, 2032, 3);

        for (index, team) in game.teams.iter().enumerate() {
            let expected = if index < 2 { "div-a" } else { "div-b" };
            assert!(
                team.history
                    .iter()
                    .all(|record| record.competition_id == expected),
                "{}: {:?}",
                team.id,
                team.history
            );
            assert_eq!(team.history.len(), 3);
        }
    }

    fn league_of(count: usize) -> (super::LeagueGroup, Vec<f64>) {
        let group = super::LeagueGroup {
            key: "league".to_string(),
            competition_id: "league".to_string(),
            team_ids: (0..count).map(|index| format!("club-{index:02}")).collect(),
            legs: 2,
        };
        // What a generated division looks like: reputation falling in even steps down the table.
        let reputations = (0..count)
            .map(|index| 850.0 - 10.8 * index as f64)
            .collect();
        (group, reputations)
    }

    /// Given a 20-club league,
    /// When one past season is played,
    /// Then every club played 38, wins draws and losses add up to that, the goals scored equal the
    ///      goals conceded, points are three a win and one a draw, and the table is in points order.
    #[test]
    fn a_past_season_is_a_double_round_robin_whose_numbers_tally() {
        let (group, reputations) = league_of(20);

        let table = &super::simulate_league_past(9, &group, &reputations, 1)[0];

        assert_eq!(table.len(), 20);
        for entry in table {
            assert_eq!(entry.played, 38);
            assert_eq!(entry.won + entry.drawn + entry.lost, 38);
            assert_eq!(entry.points, entry.won * 3 + entry.drawn);
        }
        let scored: u32 = table.iter().map(|entry| entry.goals_for).sum();
        let conceded: u32 = table.iter().map(|entry| entry.goals_against).sum();
        assert_eq!(scored, conceded);
        assert_eq!(
            table.iter().map(|entry| entry.won).sum::<u32>(),
            table.iter().map(|entry| entry.lost).sum::<u32>()
        );
        assert!(
            table
                .windows(2)
                .all(|pair| pair[0].points >= pair[1].points)
        );
    }

    /// Given the same league in the same world twice, and in other worlds,
    /// When the past is played,
    /// Then the same world has the same past, and the other worlds do not all crown the same
    ///      champions.
    #[test]
    fn a_pasts_champions_follow_the_worlds_seed() {
        let (group, reputations) = league_of(20);
        let champions = |seed: u64| -> Vec<String> {
            super::simulate_league_past(seed, &group, &reputations, 12)
                .iter()
                .map(|table| table[0].team_id.clone())
                .collect()
        };

        assert_eq!(champions(3), champions(3));
        let others: std::collections::HashSet<Vec<String>> = (10..20).map(champions).collect();
        assert!(
            others.len() > 5,
            "{} different pasts in ten worlds",
            others.len()
        );
    }

    /// Given many 20-club leagues of generated reputations over twelve seasons,
    /// When the champions are counted,
    /// Then they are those of a typical top league: 3 to 7 different champions, the
    ///      best-reputation club winning 30 to 50% of the titles, a champion on 75 to 100 points
    ///      with a real spread from year to year.
    #[test]
    fn a_past_has_the_variety_of_a_typical_top_league() {
        let (group, reputations) = league_of(20);
        let (mut distinct, mut favourite, mut points) = (Vec::new(), Vec::new(), Vec::new());
        for seed in 0..60 {
            let past = super::simulate_league_past(seed, &group, &reputations, 12);
            let champions: Vec<&str> = past.iter().map(|table| table[0].team_id.as_str()).collect();
            let unique: std::collections::HashSet<&str> = champions.iter().copied().collect();
            distinct.push(unique.len() as f64);
            favourite.push(champions.iter().filter(|id| **id == "club-00").count() as f64 / 12.0);
            points.extend(past.iter().map(|table| f64::from(table[0].points)));
        }
        let mean = |values: &[f64]| values.iter().sum::<f64>() / values.len() as f64;
        let points_mean = mean(&points);
        let points_spread = (points
            .iter()
            .map(|p| (p - points_mean).powi(2))
            .sum::<f64>()
            / points.len() as f64)
            .sqrt();
        assert!(
            (3.5..=6.5).contains(&mean(&distinct)),
            "distinct {}",
            mean(&distinct)
        );
        assert!(
            (0.30..=0.50).contains(&mean(&favourite)),
            "favourite {}",
            mean(&favourite)
        );
        assert!((78.0..=95.0).contains(&points_mean), "points {points_mean}");
        assert!(points_spread > 3.0, "points spread {points_spread}");
    }

    /// Given a world of two 6-club leagues,
    /// When its past is generated,
    /// Then every club's recorded place is within its own league (1 to 6) and each league has one
    ///      club in each place every season.
    #[test]
    fn a_clubs_place_in_the_past_is_its_place_in_its_own_league() {
        use domain::league::League;
        let clock = GameClock::new(Day::from_ymd(2032, 7, 1).unwrap().midnight());
        let manager = Manager::new(
            "mgr".to_string(),
            "Alex".to_string(),
            "Manager".to_string(),
            "1980-01-01".to_string(),
            "England".to_string(),
        );
        let teams = (0..12).map(make_team).collect::<Vec<_>>();
        let mut game = Game::new(clock, manager, teams, vec![], vec![], vec![]);
        let division = |id: &str, range: std::ops::Range<usize>| League {
            id: id.to_string(),
            name: id.to_string(),
            season: 2031,
            participant_ids: range.map(|index| format!("team-{}", index + 1)).collect(),
            ..League::default()
        };
        game.competitions = vec![division("league-a", 0..6), division("league-b", 6..12)];

        generate_past_tables(&mut game, 2032, 3);

        for (members, name) in [(0..6, "league-a"), (6..12, "league-b")] {
            for season in 2029..2032 {
                let mut places: Vec<u32> = game.teams[members.clone()]
                    .iter()
                    .map(|team| {
                        team.history
                            .iter()
                            .find(|record| record.season == season)
                            .unwrap_or_else(|| panic!("{name} {season}"))
                            .league_position
                    })
                    .collect();
                places.sort_unstable();
                assert_eq!(places, vec![1, 2, 3, 4, 5, 6], "{name} {season}");
            }
        }
    }

    fn entry(team: &str, points: u32, scored: u32, conceded: u32) -> domain::league::StandingEntry {
        let mut entry = domain::league::StandingEntry::new(team.to_string());
        entry.points = points;
        entry.goals_for = scored;
        entry.goals_against = conceded;
        entry
    }

    /// Given clubs level on points, then on goal difference, then on goals scored,
    /// When the table is ordered,
    /// Then points come first, goal difference breaks a tie, goals scored breaks the next, and the
    ///      club id the last.
    #[test]
    fn a_table_is_ordered_by_points_goal_difference_goals_scored_then_id() {
        let mut table = vec![
            entry("e", 60, 50, 40),
            entry("d", 60, 55, 45),
            entry("c", 60, 60, 45),
            entry("b", 70, 20, 60),
            entry("a", 60, 55, 45),
        ];

        super::order_table(&mut table);

        let order: Vec<&str> = table.iter().map(|entry| entry.team_id.as_str()).collect();
        // b: most points. c: +15. then a, d (+10, 55 scored, by id), then e (+10, 50 scored).
        assert_eq!(order, ["b", "c", "a", "d", "e"]);
    }

    /// Given clubs level on points whose goal difference and goals scored disagree
    ///       (the best difference scored the fewest, another conceded nothing's worth of ratio),
    /// When the table is ordered,
    /// Then goal difference decides, not goals scored and not the ratio of the two.
    #[test]
    fn goal_difference_decides_a_points_tie_before_goals_scored() {
        let mut table = vec![
            entry("r", 60, 55, 50),
            entry("q", 60, 20, 9),
            entry("p", 60, 50, 30),
        ];

        super::order_table(&mut table);

        let order: Vec<&str> = table.iter().map(|entry| entry.team_id.as_str()).collect();
        // p +20, q +11, r +5: by goals scored it would be r, p, q; by the ratio q, r, p.
        assert_eq!(order, ["p", "q", "r"]);

        let mut conceding_nothing = vec![entry("x", 60, 10, 0), entry("y", 60, 30, 12)];
        super::order_table(&mut conceding_nothing);
        assert_eq!(conceding_nothing[0].team_id, "y", "+18 beats +10");
    }

    /// Given two clubs whose strengths are 0.5 and -0.5 (an edge of one),
    /// When many seasons of the pair are played,
    /// Then the stronger club's goals a season are the home and away means scaled by half the
    ///      edge (about 4.4): the goal model is pinned, not just the shape of its output.
    #[test]
    fn the_edge_between_two_clubs_scales_their_goals_by_half_the_gap() {
        use rand::SeedableRng;
        let mut rng = rand_chacha::ChaCha12Rng::seed_from_u64(7);
        let ids = vec!["strong".to_string(), "weak".to_string()];
        let seasons = 4000;
        let mut strong_goals = 0u32;
        let mut weak_goals = 0u32;
        for _ in 0..seasons {
            let table = super::play_season(&ids, &[0.5, -0.5], 2, &mut rng);
            strong_goals += table
                .iter()
                .find(|row| row.team_id == "strong")
                .unwrap()
                .goals_for;
            weak_goals += table
                .iter()
                .find(|row| row.team_id == "weak")
                .unwrap()
                .goals_for;
        }
        let strong = f64::from(strong_goals) / f64::from(seasons);
        let weak = f64::from(weak_goals) / f64::from(seasons);

        let half_edge = 0.5_f64.exp();
        let expected_strong = super::HOME_GOALS * half_edge + super::AWAY_GOALS * half_edge;
        let expected_weak = super::HOME_GOALS / half_edge + super::AWAY_GOALS / half_edge;
        assert!(
            (strong - expected_strong).abs() < 0.15,
            "strong {strong}, expected {expected_strong}"
        );
        assert!(
            (weak - expected_weak).abs() < 0.15,
            "weak {weak}, expected {expected_weak}"
        );
    }

    /// Given three clubs of reputation 100, 200 and 300 and no form,
    /// When their strengths are read,
    /// Then they are the standardised reputation times the pull of reputation, level at the
    ///      middle, and form is added as it is.
    #[test]
    fn a_clubs_strength_is_its_standardised_reputation_plus_its_form() {
        let level = super::strengths_of(&[100.0, 200.0, 300.0], &[0.0, 0.0, 0.0]);
        // The population spread of 100, 200 and 300 is sqrt(20000 / 3).
        let expected = super::STRENGTH_PER_REPUTATION_SD * 100.0 / (20_000.0_f64 / 3.0).sqrt();
        assert!((level[0] + expected).abs() < 1e-9, "{level:?}");
        assert!(level[1].abs() < 1e-9);
        assert!((level[2] - expected).abs() < 1e-9);

        let formed = super::strengths_of(&[100.0, 200.0, 300.0], &[0.1, -0.2, 0.3]);
        assert!((formed[0] - (level[0] + 0.1)).abs() < 1e-9);
        assert!((formed[1] - (level[1] - 0.2)).abs() < 1e-9);
        assert!((formed[2] - (level[2] + 0.3)).abs() < 1e-9);
        // A league of equals has no pull to read.
        assert_eq!(
            super::strengths_of(&[500.0, 500.0], &[0.0, 0.0]),
            vec![0.0, 0.0]
        );
    }

    /// Given many clubs' form moved on for many seasons,
    /// When the spread of the form and its correlation with last season's are read,
    /// Then the spread stays what the model sets (with the shocks) and about the persistence of
    ///      it carries over.
    #[test]
    fn form_keeps_its_spread_and_carries_over_by_the_persistence() {
        use rand::SeedableRng;
        let mut rng = rand_chacha::ChaCha12Rng::seed_from_u64(5);
        let mut form = vec![0.0; 2000];
        for _ in 0..30 {
            super::advance_form(&mut form, super::FORM_SD, &mut rng);
        }
        let previous = form.clone();
        super::advance_form(&mut form, super::FORM_SD, &mut rng);

        let n = form.len() as f64;
        let spread = (form.iter().map(|f| f * f).sum::<f64>() / n).sqrt();
        let correlation = form.iter().zip(&previous).map(|(f, p)| f * p).sum::<f64>()
            / (n * spread * (previous.iter().map(|p| p * p).sum::<f64>() / n).sqrt());
        // 0.2 of ordinary form, plus a shock 3% of the time, 0.4 wide and fading by the persistence.
        assert!((0.205..0.245).contains(&spread), "spread {spread}");
        assert!(
            (0.62..0.78).contains(&correlation),
            "correlation {correlation}"
        );
    }

    /// Given a 20-club league over twelve seasons, with and without clubs' form,
    /// When a club's points are correlated with its points the season before (each against the
    ///      club's own average),
    /// Then with form they follow each other (good and bad spells), and without it they do not.
    #[test]
    fn a_clubs_good_and_bad_spells_come_from_its_form() {
        let (group, reputations) = league_of(20);
        let autocorrelation = |form_sd: f64| {
            let (mut numerator, mut left, mut right) = (0.0, 0.0, 0.0);
            for seed in 0..40 {
                let past =
                    super::simulate_league_with_form(seed, &group, &reputations, 12, form_sd);
                for id in &group.team_ids {
                    let points: Vec<f64> = past
                        .iter()
                        .map(|table| {
                            f64::from(table.iter().find(|row| &row.team_id == id).unwrap().points)
                        })
                        .collect();
                    let mean = points.iter().sum::<f64>() / points.len() as f64;
                    for pair in points.windows(2) {
                        numerator += (pair[0] - mean) * (pair[1] - mean);
                        left += (pair[0] - mean).powi(2);
                        right += (pair[1] - mean).powi(2);
                    }
                }
            }
            numerator / (left * right).sqrt()
        };

        let with_form = autocorrelation(super::FORM_SD);
        let without = autocorrelation(0.0);

        assert!(with_form > 0.07, "with form {with_form}");
        assert!(
            with_form > without + 0.08,
            "with {with_form}, without {without}"
        );
    }

    fn domestic_league(id: &str, team_ids: &[&str]) -> League {
        League {
            id: id.to_string(),
            name: id.to_string(),
            participant_ids: team_ids.iter().map(|id| id.to_string()).collect(),
            ..League::default()
        }
    }

    fn group_members(game: &Game) -> Vec<(String, Vec<String>)> {
        super::historical_league_groups(game)
            .into_iter()
            .map(|group| (group.key, group.team_ids))
            .collect()
    }

    /// Given a league of three clubs, and a fourth club in no league
    /// When three past seasons are generated
    /// Then the three have a record for each, and the fourth has none: a place in no league's table
    ///      would count as a title when it came first
    #[test]
    fn a_club_in_no_league_has_no_past_table() {
        let mut game = make_game();
        game.competitions = vec![domestic_league("league", &["team-1", "team-2", "team-3"])];

        generate_past_tables(&mut game, 2032, 3);

        let seasons: Vec<usize> = game.teams.iter().map(|team| team.history.len()).collect();
        assert_eq!(seasons, vec![3, 3, 3, 0]);
    }

    /// One half of a split season over the four clubs of `make_game`, each pair meeting once, its
    /// last match on `last_day`.
    fn half_season(id: &str, last_day: &str) -> League {
        let mut half = domestic_league(id, &["team-1", "team-2", "team-3", "team-4"]);
        half.fixtures.push(domain::league::Fixture {
            date: last_day.to_string(),
            ..Default::default()
        });
        half.calendar = Some(domain::competition_calendar::CalendarMetadata {
            league_legs: Some(1),
            ..Default::default()
        });
        half
    }

    /// Given two halves listing the same clubs in opposite orders, when the file lists the
    /// closing half first, then every older table still uses the opening half's draw.
    #[test]
    fn reversing_the_halves_keeps_the_same_past_tables() {
        let mut game = make_game();
        let opening = half_season("apertura", "2032-06-20");
        let mut closing = half_season("clausura", "2032-12-20");
        closing.participant_ids.reverse();
        game.competitions = vec![opening, closing];
        let mut reversed = game.clone();
        reversed.competitions.reverse();

        generate_past_tables(&mut game, 2032, 9);
        generate_past_tables(&mut reversed, 2032, 9);

        assert_eq!(group_members(&reversed), group_members(&game));
        assert_eq!(group_members(&game)[0].0, "apertura");
        assert_eq!(game.teams[0].history.len(), 9);
        for (club, other) in game.teams.iter().zip(&reversed.teams) {
            assert_eq!(club.history, other.history);
        }
    }

    /// Given halves with the same last day, when their order changes,
    /// then the same competition gets the final table.
    #[test]
    fn halves_ending_together_have_one_stable_final_table() {
        let mut game = make_game();
        game.competitions = vec![
            half_season("one", "2032-12-20"),
            half_season("two", "2032-12-20"),
        ];
        let mut reversed = game.clone();
        reversed.competitions.reverse();

        generate_past_tables(&mut game, 2032, 1);
        generate_past_tables(&mut reversed, 2032, 1);

        assert_eq!(
            game.teams[0].history[0].competition_id,
            reversed.teams[0].history[0].competition_id
        );
    }

    /// Given an Apertura that ends in June and a Clausura that ends in December, over the same clubs
    ///       and each a single round robin, listed in either order
    /// When a past season is generated
    /// Then each club has one record, of three matches, filed under the Clausura: the half the year
    ///      ends on, as in a career
    #[test]
    fn a_split_season_is_filed_under_the_half_the_year_ends_on() {
        let apertura = || half_season("apertura", "2032-06-20");
        let clausura = || half_season("clausura", "2032-12-20");
        for halves in [vec![apertura(), clausura()], vec![clausura(), apertura()]] {
            let mut game = make_game();
            game.competitions = halves;

            generate_past_tables(&mut game, 2032, 1);

            for team in &game.teams {
                let records: Vec<(&str, u32)> = team
                    .history
                    .iter()
                    .map(|record| (record.competition_id.as_str(), record.played))
                    .collect();
                assert_eq!(records, vec![("clausura", 3)], "{}", team.id);
            }
        }
    }

    /// Given five clubs that meet once, then three times
    /// When a season is played
    /// Then every club plays the others that many times
    #[test]
    fn clubs_meet_as_often_as_their_league_has_legs() {
        use rand::SeedableRng;
        let mut rng = rand_chacha::ChaCha12Rng::seed_from_u64(7);
        let ids: Vec<String> = (0..5).map(|index| format!("club-{index}")).collect();
        for legs in [1, 3] {
            let table = super::play_season(&ids, &[0.0; 5], legs, &mut rng);

            assert!(
                table.iter().all(|row| row.played == 4 * u32::from(legs)),
                "{legs} legs"
            );
        }
    }

    /// Given a domestic cup over every club, listed before the league they play in
    /// When the past's league groups are formed
    /// Then the cup forms none: only the league is a history group
    #[test]
    fn a_cup_listed_first_forms_no_history_group() {
        let mut game = make_game();
        let clubs = ["team-1", "team-2", "team-3", "team-4"];
        let cup = League {
            kind: domain::league::CompetitionType::Cup,
            ..domestic_league("cup", &clubs)
        };
        game.competitions = vec![cup, domestic_league("league", &clubs)];

        let keys: Vec<String> = group_members(&game)
            .into_iter()
            .map(|(key, _)| key)
            .collect();

        assert_eq!(keys, vec!["league".to_string()]);
    }

    /// Given two leagues, the second listing a club already in the first and an id with no club
    /// When the past's league groups are formed
    /// Then each group holds only its own clubs that exist
    #[test]
    fn a_history_group_holds_only_real_clubs_not_already_placed() {
        let mut game = make_game();
        game.competitions = vec![
            domestic_league("league-a", &["team-1", "team-2"]),
            domestic_league("league-b", &["team-2", "team-3", "team-4", "team-gone"]),
        ];

        let groups = group_members(&game);

        let ids = |names: &[&str]| names.iter().map(|name| name.to_string()).collect();
        assert_eq!(
            groups,
            vec![
                ("league-a".to_string(), ids(&["team-1", "team-2"])),
                ("league-b".to_string(), ids(&["team-3", "team-4"])),
            ]
        );
    }

    /// Given a club with a record from a later season, 2035, already on file
    /// When the three seasons before 2032 are generated
    /// Then its history is in season order: 2029, 2030, 2031, then 2035
    #[test]
    fn backfilled_seasons_land_in_season_order_around_a_later_record() {
        let mut game = make_game();
        game.teams[0].history.push(TeamSeasonRecord {
            season: 2035,
            league_position: 3,
            played: 6,
            won: 2,
            drawn: 2,
            lost: 2,
            goals_for: 8,
            goals_against: 8,
            competition_id: String::new(),
        });

        generate_past_tables(&mut game, 2032, 3);

        let seasons: Vec<u32> = game.teams[0]
            .history
            .iter()
            .map(|record| record.season)
            .collect();
        assert_eq!(seasons, vec![2029, 2030, 2031, 2035]);
    }
}
