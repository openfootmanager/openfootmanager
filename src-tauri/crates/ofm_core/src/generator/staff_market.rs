//! The standing staff market: one pool of unattached staff per role, sized to the world and never
//! wiped. It replaces the old rotation (every unattached person deleted every 30 days and twelve
//! dealt in their place), whose pool a world's clubs could not choose from and whose quality ignored
//! who was hiring (#1490). Entrants are drawn on the clubs' own bell, so a club's replacement is not
//! a worse person than the member he replaces.

use domain::staff::{Staff, StaffRole};
use domain::team::Team;
use rand::RngExt;
use std::collections::HashSet;

use super::definitions::NamesDefinition;
use super::generation::names::{canonicalize_generated_nationality, pick_nationality_from_def};
use super::generation::seeded_id;
use super::generation::staff::generate_random_staff_unattached_from_def;
use super::{create_staff_generator_context, team_local_nationality};

/// The fewest candidates a role's pool holds, whatever the world's size: the old standard batch's
/// twelve people over four roles, so a small world keeps the choice it had.
pub(super) const MIN_CANDIDATES_PER_ROLE: usize = 3;

/// A pool of this many clubs' worth of candidates per club: one in four.
const CLUBS_PER_CANDIDATE: usize = 4;

/// The share of each role's pool that leaves at a monthly turnover, in percent.
const TURNOVER_PERCENT: usize = 10;

/// How many unattached staff the market holds for each role in a world of `club_count` clubs.
pub(super) fn market_size_per_role(club_count: usize) -> usize {
    club_count
        .div_ceil(CLUBS_PER_CANDIDATE)
        .max(MIN_CANDIDATES_PER_ROLE)
}

/// Adds unattached staff, role by role, until each pool holds `market_size_per_role(teams.len())`.
/// Never removes anyone; ids are unique among everyone already in `staff`. Names come from the
/// embedded definitions. Returns how many it added.
pub(super) fn top_up_market(
    staff: &mut Vec<Staff>,
    teams: &[Team],
    year: u32,
    rng: &mut impl rand::Rng,
) -> usize {
    fill_roles(
        staff,
        teams,
        year,
        rng,
        market_size_per_role(teams.len()),
        None,
    )
}

/// [`top_up_market`] with the names and countries a world was generated from (a package's own
/// name definitions), not the embedded ones: the market a world opens with is drawn from them.
pub(super) fn top_up_market_with_names(
    staff: &mut Vec<Staff>,
    teams: &[Team],
    year: u32,
    rng: &mut impl rand::Rng,
    names_def: &NamesDefinition,
    country_codes: &[String],
) -> usize {
    fill_roles(
        staff,
        teams,
        year,
        rng,
        market_size_per_role(teams.len()),
        Some((names_def, country_codes)),
    )
}

/// Tops up only the roles the clubs have hired down below half the market's size (an old save's
/// twelve people, or a role bought out): the others wait for the monthly top-up, so the pool is not
/// refilled the day after someone is hired from it. Half is rounded up, so of an odd size of three,
/// a role with one left is refilled and one with two is not. Returns how many it added.
pub(super) fn top_up_depleted_roles(
    staff: &mut Vec<Staff>,
    teams: &[Team],
    year: u32,
    rng: &mut impl rand::Rng,
) -> usize {
    let depleted_below = market_size_per_role(teams.len()).div_ceil(2);
    fill_roles(staff, teams, year, rng, depleted_below, None)
}

/// Fills each role whose pool holds fewer than `fill_below` up to the market's size, and builds
/// nothing at all when none does (the daily upkeep of a market at its size). `names` is the
/// world's own name definitions and country codes, the embedded ones when none.
fn fill_roles(
    staff: &mut Vec<Staff>,
    teams: &[Team],
    year: u32,
    rng: &mut impl rand::Rng,
    fill_below: usize,
    names: Option<(&NamesDefinition, &[String])>,
) -> usize {
    let target = market_size_per_role(teams.len());
    let short: Vec<(StaffRole, usize)> = StaffRole::ALL
        .into_iter()
        .filter_map(|role| {
            let have = staff
                .iter()
                .filter(|member| member.team_id.is_none() && member.role == role)
                .count();
            (have < fill_below).then_some((role, have))
        })
        .collect();
    if short.is_empty() {
        return 0;
    }
    let embedded;
    let (names_def, country_codes) = match names {
        Some(context) => context,
        None => {
            embedded = create_staff_generator_context();
            (&embedded.0, embedded.1.as_slice())
        }
    };
    let fallback_seed = teams
        .first()
        .map(team_local_nationality)
        .unwrap_or("England");
    // An id dealt to anyone in the game, employed or not, is taken: the day's random stream can
    // deal the same ids again to people now on a club's books.
    let mut taken: HashSet<String> = staff.iter().map(|member| member.id.clone()).collect();
    let mut added = 0;
    for (role, have) in short {
        for _ in have..target {
            let nationality = if country_codes.is_empty() {
                canonicalize_generated_nationality(fallback_seed)
            } else {
                let seed_country = teams
                    .get(rng.random_range(0..teams.len().max(1)))
                    .map(team_local_nationality)
                    .unwrap_or(fallback_seed);
                pick_nationality_from_def(seed_country, country_codes, &mut *rng)
            };
            let mut entrant = generate_random_staff_unattached_from_def(
                role.clone(),
                &nationality,
                year,
                names_def,
                &mut *rng,
            );
            while !taken.insert(entrant.id.clone()) {
                entrant.id = seeded_id(&mut *rng);
            }
            staff.push(entrant);
            added += 1;
        }
    }
    added
}

/// Removes the people who leave at a monthly turnover: about a tenth of `target` from each role's
/// pool, and whatever the pool holds above `target`. A role whose pool is below `target` loses
/// nobody (an old save, or a pool the clubs have hired down, grows first). Who leaves is a seeded
/// draw: staff are not dated by when they became unemployed, so the plan's "longest unemployed
/// first" is not available. Returns how many left.
pub(super) fn turn_over_market(
    staff: &mut Vec<Staff>,
    target: usize,
    rng: &mut impl rand::Rng,
) -> usize {
    let mut leaving: HashSet<usize> = HashSet::new();
    for role in StaffRole::ALL {
        let mut pool: Vec<usize> = staff
            .iter()
            .enumerate()
            .filter(|(_, member)| member.team_id.is_none() && member.role == role)
            .map(|(index, _)| index)
            .collect();
        if pool.len() < target {
            continue;
        }
        let leave = (pool.len() - target) + (target * TURNOVER_PERCENT).div_ceil(100);
        for n in 0..leave.min(pool.len()) {
            let pick = rng.random_range(n..pool.len());
            pool.swap(n, pick);
            leaving.insert(pool[n]);
        }
    }
    let before = staff.len();
    let mut index = 0;
    staff.retain(|_| {
        let keep = !leaving.contains(&index);
        index += 1;
        keep
    });
    before - staff.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::staff_rating::staff_rating;
    use rand::SeedableRng;

    fn clubs(count: usize) -> Vec<Team> {
        (0..count)
            .map(|n| {
                let mut team = Team::new(
                    format!("team-{n}"),
                    format!("Club {n}"),
                    "CLB".to_string(),
                    "England".to_string(),
                    "London".to_string(),
                    format!("Ground {n}"),
                    25_000,
                );
                team.football_nation = "ENG".to_string();
                team
            })
            .collect()
    }

    fn rng(seed: u64) -> rand::rngs::StdRng {
        rand::rngs::StdRng::seed_from_u64(seed)
    }

    fn unattached(staff: &[Staff], role: &StaffRole) -> Vec<String> {
        staff
            .iter()
            .filter(|member| member.team_id.is_none() && &member.role == role)
            .map(|member| member.id.clone())
            .collect()
    }

    fn ids(staff: &[Staff]) -> Vec<String> {
        staff.iter().map(|member| member.id.clone()).collect()
    }

    fn an_old_batch_member(id: &str, role: StaffRole) -> Staff {
        let mut member = Staff::new(
            id.to_string(),
            "Pat".to_string(),
            "Staff".to_string(),
            "1980-01-01".to_string(),
            role,
            domain::staff::StaffAttributes {
                coaching: 60,
                judging_ability: 60,
                judging_potential: 60,
                physiotherapy: 60,
            },
        );
        member.nationality = "ENG".to_string();
        member
    }

    /// Given worlds of 8, 12, 13, 440 and 441 clubs
    /// When the market's size per role is asked
    /// Then it is a quarter of the clubs rounded up, and never fewer than three: 3, 3, 4, 110, 111.
    #[test]
    fn the_market_holds_a_quarter_of_the_clubs_per_role_and_at_least_three() {
        let sizes: Vec<usize> = [8, 12, 13, 440, 441]
            .into_iter()
            .map(market_size_per_role)
            .collect();

        assert_eq!(sizes, vec![3, 3, 4, 110, 111]);
    }

    /// Given an empty market in a world of 40 clubs
    /// When it is topped up
    /// Then each of the four roles holds ten unattached people, all of them new.
    #[test]
    fn an_empty_market_is_topped_up_to_the_size_for_each_role() {
        let mut staff = Vec::new();

        let added = top_up_market(&mut staff, &clubs(40), 2026, &mut rng(1));

        assert_eq!(added, 40);
        for role in StaffRole::ALL {
            assert_eq!(unattached(&staff, &role).len(), 10, "{role:?}");
        }
        // Each entrant is a person nobody employs, with a name, a nationality and a wage.
        assert!(staff.iter().all(|member| member.team_id.is_none()));
        assert!(staff.iter().all(|member| member.wage != 0));
        assert!(staff.iter().all(|member| !member.nationality.is_empty()));
    }

    /// Given a world with no clubs at all
    /// When the market is topped up
    /// Then it holds the minimum of three per role and nothing panics (no club to draw a country
    ///      from).
    #[test]
    fn a_world_without_clubs_still_gets_the_minimum_market() {
        let mut staff = Vec::new();

        let added = top_up_market(&mut staff, &[], 2026, &mut rng(15));

        assert_eq!(added, 12);
    }

    /// Hires members of `role` from the pool, in order, until `left` of them are unattached.
    fn hire_down(staff: &mut [Staff], role: StaffRole, left: usize) {
        let mut free = unattached(staff, &role).len();
        for member in staff
            .iter_mut()
            .filter(|member| member.team_id.is_none() && member.role == role)
        {
            if free <= left {
                break;
            }
            member.team_id = Some("team-0".to_string());
            free -= 1;
        }
    }

    /// Given a market of 40 clubs (ten per role) in which the clubs hired coaches down to six and
    ///       scouts down to four
    /// When only the depleted roles are topped up (the daily upkeep between monthly top-ups)
    /// Then the coaches, still above half the size, are left at six, and the scouts, below half, are
    ///      filled back to ten.
    #[test]
    fn only_a_role_hired_down_below_half_is_refilled_between_the_monthly_top_ups() {
        let mut staff = Vec::new();
        top_up_market(&mut staff, &clubs(40), 2026, &mut rng(16));
        hire_down(&mut staff, StaffRole::Coach, 6);
        hire_down(&mut staff, StaffRole::Scout, 4);

        let added = top_up_depleted_roles(&mut staff, &clubs(40), 2026, &mut rng(17));

        assert_eq!(added, 6);
        assert_eq!(unattached(&staff, &StaffRole::Coach).len(), 6);
        assert_eq!(unattached(&staff, &StaffRole::Scout).len(), 10);
    }

    /// Given a world of nine clubs (three per role, an odd size), a role hired down to two, and
    ///       another to one
    /// When only the depleted roles are topped up
    /// Then the role with two (more than half of three) is left, and the one with one (fewer) is
    ///      refilled to three: half is rounded up, not down.
    #[test]
    fn of_an_odd_size_of_three_a_role_with_one_left_is_refilled_and_with_two_is_not() {
        let mut staff = Vec::new();
        top_up_market(&mut staff, &clubs(9), 2026, &mut rng(19));
        hire_down(&mut staff, StaffRole::Coach, 2);
        hire_down(&mut staff, StaffRole::Scout, 1);

        top_up_depleted_roles(&mut staff, &clubs(9), 2026, &mut rng(20));

        assert_eq!(unattached(&staff, &StaffRole::Coach).len(), 2);
        assert_eq!(unattached(&staff, &StaffRole::Scout).len(), 3);
    }

    /// Given a world of 41 clubs (eleven per role), a role hired down to six, and another to five
    /// When only the depleted roles are topped up
    /// Then the role with six (more than half of eleven, 5.5) is left and the one with five is
    ///      refilled to eleven.
    #[test]
    fn of_an_odd_size_of_eleven_five_left_is_refilled_and_six_is_not() {
        let mut staff = Vec::new();
        top_up_market(&mut staff, &clubs(41), 2026, &mut rng(21));
        hire_down(&mut staff, StaffRole::Coach, 6);
        hire_down(&mut staff, StaffRole::Physio, 5);

        top_up_depleted_roles(&mut staff, &clubs(41), 2026, &mut rng(22));

        assert_eq!(unattached(&staff, &StaffRole::Coach).len(), 6);
        assert_eq!(unattached(&staff, &StaffRole::Physio).len(), 11);
    }

    /// Given a world generated from its own name definitions (one name only) and its own country
    /// When its opening market is dealt from those definitions
    /// Then every entrant carries a name from them, not one of the embedded definitions' names.
    #[test]
    fn the_opening_market_is_dealt_from_the_worlds_own_names() {
        let names = NamesDefinition {
            version: 1,
            description: String::new(),
            pools: std::collections::HashMap::from([(
                "ENG".to_string(),
                super::super::definitions::NamePool {
                    first_names: vec!["Sentinel".to_string()],
                    last_names: vec!["Namesake".to_string()],
                },
            )]),
        };
        let mut staff = Vec::new();

        top_up_market_with_names(
            &mut staff,
            &clubs(40),
            2026,
            &mut rng(23),
            &names,
            &["ENG".to_string()],
        );

        assert_eq!(staff.len(), 40);
        assert!(
            staff
                .iter()
                .all(|member| member.first_name == "Sentinel" && member.last_name == "Namesake")
        );
    }

    /// Given a market at its size
    /// When the daily upkeep of depleted roles runs
    /// Then it adds nobody and builds nothing (no role is short).
    #[test]
    fn a_market_at_its_size_needs_no_upkeep() {
        let mut staff = Vec::new();
        top_up_market(&mut staff, &clubs(40), 2026, &mut rng(24));

        assert_eq!(
            top_up_depleted_roles(&mut staff, &clubs(40), 2026, &mut rng(25)),
            0
        );
    }

    /// Given a market at its size of eleven per role (in a world of 41 to 44 clubs)
    /// When a monthly turnover runs
    /// Then two leave from each role: a tenth of eleven rounded up (a pool of ten loses one under
    ///      any rounding, so this one tells them apart).
    #[test]
    fn a_tenth_of_the_pool_is_rounded_up() {
        let mut staff: Vec<Staff> = StaffRole::ALL
            .iter()
            .flat_map(|role| {
                (0..11).map(move |n| an_old_batch_member(&format!("{role:?}-{n}"), role.clone()))
            })
            .collect();

        let left = turn_over_market(&mut staff, 11, &mut rng(18));

        assert_eq!(left, 8);
        for role in StaffRole::ALL {
            assert_eq!(unattached(&staff, &role).len(), 9, "{role:?}");
        }
    }

    /// Given an old save whose market holds the old batch (three coaches, two scouts), in a world
    ///       of 40 clubs
    /// When the market is topped up
    /// Then every one of those people is still there, and each role has grown to ten.
    #[test]
    fn an_old_save_grows_to_the_size_without_losing_anyone() {
        let mut staff = vec![
            an_old_batch_member("old-coach-1", StaffRole::Coach),
            an_old_batch_member("old-coach-2", StaffRole::Coach),
            an_old_batch_member("old-coach-3", StaffRole::Coach),
            an_old_batch_member("old-scout-1", StaffRole::Scout),
            an_old_batch_member("old-scout-2", StaffRole::Scout),
        ];

        top_up_market(&mut staff, &clubs(40), 2026, &mut rng(2));

        for id in [
            "old-coach-1",
            "old-coach-2",
            "old-coach-3",
            "old-scout-1",
            "old-scout-2",
        ] {
            assert!(staff.iter().any(|member| member.id == id), "{id} was lost");
        }
        for role in StaffRole::ALL {
            assert_eq!(unattached(&staff, &role).len(), 10, "{role:?}");
        }
    }

    /// Given a market at its size
    /// When it is topped up again
    /// Then nobody is added: the top-up only fills what is missing.
    #[test]
    fn a_market_at_its_size_is_left_alone() {
        let mut staff = Vec::new();
        top_up_market(&mut staff, &clubs(40), 2026, &mut rng(3));
        let before = staff.clone();
        assert_eq!(before.len(), 40, "the market was filled to its size");

        let added = top_up_market(&mut staff, &clubs(40), 2026, &mut rng(4));

        assert_eq!(added, 0);
        assert_eq!(ids(&staff), ids(&before));
    }

    /// Given a market whose people were hired away, and the same random stream dealt twice
    /// When it is topped up twice from that same stream
    /// Then no id is dealt twice: an entrant never takes the id of someone already in the game (the
    ///      old rotation could reuse ids only because it had deleted the earlier ones).
    #[test]
    fn an_entrant_never_takes_an_id_already_in_the_game() {
        let mut staff = Vec::new();
        top_up_market(&mut staff, &clubs(40), 2026, &mut rng(5));
        let first_ids: HashSet<String> = staff.iter().map(|member| member.id.clone()).collect();
        assert_eq!(first_ids.len(), 40, "the first batch is forty people");
        for member in &mut staff {
            member.team_id = Some("team-0".to_string());
        }

        top_up_market(&mut staff, &clubs(40), 2026, &mut rng(5));

        let all: Vec<&String> = staff.iter().map(|member| &member.id).collect();
        let distinct: HashSet<&String> = all.iter().copied().collect();
        assert_eq!(all.len(), distinct.len(), "an id was dealt twice");
        assert_eq!(staff.len(), first_ids.len() * 2);
    }

    /// Given entrants dealt to a big market, and club staff generated for the same role
    /// When their ratings are averaged
    /// Then the entrants are on the clubs' bell: within 3 of the clubs' mean, per role. The old
    ///      free-agent bell sat 12 to 27 points below it (an assistant's gap, the smallest, is about
    ///      12.6); the means of 300 entrants and of as many club staff differ by 0.53 at one
    ///      standard deviation, so 3 is more than five of them.
    #[test]
    fn entrants_are_drawn_on_the_clubs_bell() {
        let teams = clubs(1_200);
        let mut staff = Vec::new();
        top_up_market(&mut staff, &teams, 2026, &mut rng(6));
        let (names, countries) = create_staff_generator_context();
        for role in StaffRole::ALL {
            let mean = |members: &[Staff]| -> f64 {
                members
                    .iter()
                    .map(|member| f64::from(staff_rating(member)))
                    .sum::<f64>()
                    / members.len() as f64
            };
            let entrants: Vec<Staff> = staff
                .iter()
                .filter(|member| member.role == role)
                .cloned()
                .collect();
            let mut club_rng = rng(7);
            let clubs_staff: Vec<Staff> = (0..entrants.len())
                .map(|_| {
                    super::super::generation::staff::generate_random_staff_from_def(
                        "team-0",
                        role.clone(),
                        &countries[0],
                        2026,
                        &names,
                        &mut club_rng,
                        500,
                    )
                })
                .collect();

            assert_eq!(
                entrants.len(),
                300,
                "{role:?}: the pool is a quarter of 1,200 clubs"
            );
            assert!(
                (mean(&entrants) - mean(&clubs_staff)).abs() < 3.0,
                "{role:?}: entrants {:.1} against clubs {:.1}",
                mean(&entrants),
                mean(&clubs_staff)
            );
        }
    }

    /// Given a market at its size of ten per role
    /// When a monthly turnover runs
    /// Then one person per role leaves (a tenth, rounded up), and the other nine stay.
    #[test]
    fn a_monthly_turnover_removes_a_tenth_of_each_roles_pool() {
        let mut staff = Vec::new();
        top_up_market(&mut staff, &clubs(40), 2026, &mut rng(8));
        let before: HashSet<String> = staff.iter().map(|member| member.id.clone()).collect();

        let left = turn_over_market(&mut staff, 10, &mut rng(9));

        assert_eq!(left, 4);
        for role in StaffRole::ALL {
            assert_eq!(unattached(&staff, &role).len(), 9, "{role:?}");
        }
        assert!(staff.iter().all(|member| before.contains(&member.id)));
    }

    /// Given a role whose pool the clubs have hired down below its size
    /// When a monthly turnover runs
    /// Then that role loses nobody: it grows back first.
    #[test]
    fn a_pool_below_its_size_loses_nobody_at_the_turnover() {
        let mut staff = vec![
            an_old_batch_member("old-coach-1", StaffRole::Coach),
            an_old_batch_member("old-coach-2", StaffRole::Coach),
        ];

        let left = turn_over_market(&mut staff, 10, &mut rng(10));

        assert_eq!(left, 0);
        assert_eq!(staff.len(), 2);
    }

    /// Given a pool above its size (twelve where ten fit) and staff at clubs
    /// When a monthly turnover runs
    /// Then the pool falls to its size less the tenth: the excess leaves first, and nobody at a club
    ///      is ever touched.
    #[test]
    fn a_pool_above_its_size_sheds_the_excess_and_never_touches_a_club() {
        let mut staff: Vec<Staff> = (0..12)
            .map(|n| an_old_batch_member(&format!("free-{n}"), StaffRole::Physio))
            .collect();
        let mut employed = an_old_batch_member("at-club", StaffRole::Physio);
        employed.team_id = Some("team-0".to_string());
        staff.push(employed);

        turn_over_market(&mut staff, 10, &mut rng(11));

        assert!(staff.iter().any(|member| member.id == "at-club"));
        assert_eq!(unattached(&staff, &StaffRole::Physio).len(), 9);
    }

    /// Given the same market and the same stream, and another stream
    /// When a monthly turnover runs
    /// Then the same people leave from the same stream, and others from another.
    #[test]
    fn a_turnover_removes_the_same_people_from_the_same_stream() {
        let market = || {
            let mut staff = Vec::new();
            top_up_market(&mut staff, &clubs(40), 2026, &mut rng(12));
            staff
        };
        let after = |seed: u64| {
            let mut staff = market();
            turn_over_market(&mut staff, 10, &mut rng(seed));
            ids(&staff)
        };

        assert_eq!(after(13), after(13));
        assert_ne!(after(13), after(14));
    }
}
