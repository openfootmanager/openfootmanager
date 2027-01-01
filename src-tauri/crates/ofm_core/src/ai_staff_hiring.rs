//! An AI club that has lost a member of staff hires another (the AI staff management plan, slice 3).
//!
//! Staff retire at a season's end (`staff_retirement`), so a club can be left without a coach,
//! physio, scout or assistant. On its weekly review day, and for every club at a season's end, an
//! AI club that has no one in a role hires the best candidate on the market it can attract
//! (`staff_signing`: its reputation caps the tier). It hires only into an empty role, never
//! replaces a member it has, and never touches the player's club: the player fills their own
//! vacancies.
//!
//! TEMPORARY exemption (#1571): see [`AI_HIRES_EXEMPT_FROM_THE_WAGE_CAP`]. The board's wage cap
//! (`contract_wage_policy`), which the player's own hire meets, is not asked of an AI club.
//!
//! The assistant who stands in as an AI club's interim manager keeps his staff record
//! (`ai_hiring`), so his club is not missing an assistant and hires none.
//!
//! No chance is rolled: of the candidates a club may sign and afford, the best rated is hired, so
//! the same world fills the same vacancies. Clubs go in order of reputation, the best first, as the
//! tier cap already ranks them, and clubs of equal reputation in an order drawn for the day; a
//! candidate is hired once.

use std::cmp::Reverse;
use std::collections::HashMap;

use domain::staff::{Staff, StaffRole};

use crate::contract_wage_policy::hire_wage_policy_allows;
use crate::finances::calc_wages;
use crate::game::Game;
use crate::staff_rating::staff_rating;
use crate::staff_signing::signing_refusal;
use crate::staff_tier::staff_tier;

/// TEMPORARY, AI clubs only, until #1571 is fixed: an AI club fills an empty role whatever its wage
/// budget. The "one rule for the user and the AI" ruling says the AI should meet the same hire cap
/// as the player. With the board's one cap and each AI club's budget following its squad (#1535) the
/// AI bills sit at 0.83-0.95 of their budgets and the cap is rarely met, but with the exemption off
/// one club of 440 stays without a coach from season 7 on (`season-harness`, `measure_staff_churn`,
/// 20 seasons; the other 1,759 posts stay filled), so the cap cannot yet be applied here. Removing
/// the exemption is this one line: set the constant to `false` (the cap then applies, as the
/// `without_the_exemption_*` tests show) once #1571 explains and fixes that club.
const AI_HIRES_EXEMPT_FROM_THE_WAGE_CAP: bool = true;

/// Run every AI club's staff review that falls on this weekday.
pub(crate) fn apply_ai_staff_hiring(game: &mut Game, weekday_num: u32) {
    let clubs = crate::ai_tactics::ai_clubs_reviewing_on(game, weekday_num);
    let clubs = best_known_first(game, clubs, "staff/weekly-hiring-order");
    fill_empty_roles(game, &clubs, !AI_HIRES_EXEMPT_FROM_THE_WAGE_CAP);
}

/// Every AI club reviews its staff at once, whatever its review day: what clubs do at a season's
/// end, when retirements have just emptied roles and a week is too long to go without a coach.
pub(crate) fn hire_for_every_ai_club(game: &mut Game) {
    let clubs = crate::ai_tactics::ai_clubs(game);
    let clubs = best_known_first(game, clubs, "staff/season-end-hiring-order");
    fill_empty_roles(game, &clubs, !AI_HIRES_EXEMPT_FROM_THE_WAGE_CAP);
}

/// `clubs` with the highest reputation first. Between equals today's draw decides, so the club
/// stored first does not always have first pick.
fn best_known_first(game: &Game, clubs: Vec<String>, stream: &str) -> Vec<String> {
    let reputations: HashMap<&str, u32> = game
        .teams
        .iter()
        .map(|team| (team.id.as_str(), team.reputation))
        .collect();
    let mut clubs = crate::ai_tactics::in_turn(game, clubs, stream);
    // A stable sort: it keeps the draw between equals.
    clubs.sort_by_key(|club| Reverse(reputations.get(club.as_str()).copied()));
    clubs
}

/// Fills each of `club_ids`' empty roles, club by club in that order; `wage_cap_applies` holds each
/// hire to the board's wage cap, as the player's own hire is.
fn fill_empty_roles(game: &mut Game, club_ids: &[String], wage_cap_applies: bool) {
    for club in club_ids {
        for role in &StaffRole::ALL {
            let has_one = game.staff.iter().any(|member| {
                member.team_id.as_deref() == Some(club.as_str()) && &member.role == role
            });
            if has_one {
                continue;
            }
            if let Some(position) = best_candidate(game, club, role, wage_cap_applies) {
                game.staff[position].team_id = Some(club.clone());
            }
        }
    }
}

/// Where in `game.staff` the best market candidate of `role` stands whom `club` may sign (and, when
/// `wage_cap_applies`, pay within the board's cap): the highest rated, the cheaper and then the
/// lower id between equals.
fn best_candidate(
    game: &Game,
    club: &str,
    role: &StaffRole,
    wage_cap_applies: bool,
) -> Option<usize> {
    let team = game.teams.iter().find(|team| team.id == club)?;
    let bill = if wage_cap_applies {
        calc_wages(game, club)
    } else {
        0
    };
    game.staff
        .iter()
        .enumerate()
        .filter(|(_, candidate)| candidate.team_id.is_none() && &candidate.role == role)
        .filter(|(_, candidate)| may_sign(game, club, candidate))
        .filter(|(_, candidate)| {
            !wage_cap_applies
                || hire_wage_policy_allows(team, bill.saturating_add(i64::from(candidate.wage)))
        })
        .max_by(|(_, a), (_, b)| {
            staff_rating(a)
                .cmp(&staff_rating(b))
                .then(b.wage.cmp(&a.wage))
                .then(b.id.cmp(&a.id))
        })
        .map(|(position, _)| position)
}

/// Whether the club's reputation puts `candidate`'s tier within its reach.
fn may_sign(game: &Game, club: &str, candidate: &Staff) -> bool {
    let tier = staff_tier(&candidate.role, staff_rating(candidate));
    signing_refusal(&game.teams, club, tier).is_none()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai_tactics::review_weekday;
    use crate::clock::GameClock;
    use crate::squad_planning::test_fixtures::{DAILY, WEEKLY};
    use domain::date::Day;
    use domain::manager::Manager;
    use domain::staff::{Staff, StaffAttributes, StaffRole};
    use domain::team::Team;

    fn club(id: &str, reputation: u32, wage_budget: i64) -> Team {
        let mut team = Team::new(
            id.to_string(),
            id.to_string(),
            id.to_string(),
            "England".to_string(),
            "City".to_string(),
            "Ground".to_string(),
            10_000,
        );
        team.reputation = reputation;
        team.wage_budget = wage_budget;
        team
    }

    /// A member of staff rated `rating` in his role, paid `wage` a week, at `club_id` or on the
    /// market. Coaches are rated by coaching, physios by physiotherapy, scouts by the mean of the
    /// two judging attributes, assistants by the blend `staff_rating` reads.
    fn member(id: &str, role: StaffRole, rating: u8, wage: u32, club_id: Option<&str>) -> Staff {
        let mut staff = Staff::new(
            id.to_string(),
            "Sam".to_string(),
            format!("Staff {id}"),
            "1985-01-01".to_string(),
            role,
            StaffAttributes {
                coaching: rating,
                judging_ability: rating,
                judging_potential: rating,
                physiotherapy: rating,
            },
        );
        staff.wage = wage;
        staff.team_id = club_id.map(str::to_string);
        staff
    }

    /// The staff of a club that needs nothing: one of each role.
    fn full_staff(club_id: &str) -> Vec<Staff> {
        StaffRole::ALL
            .iter()
            .map(|role| {
                member(
                    &format!("{club_id}-{role:?}"),
                    role.clone(),
                    60,
                    100,
                    Some(club_id),
                )
            })
            .collect()
    }

    /// Three clubs: the player's "user", the best AI club "top" (reputation 900) and the lowest
    /// "low" (100). Of three clubs one is in the top tenth (it can sign S) and two in the top two
    /// in five (A), so "low" can sign tier B and below only.
    fn game_of(staff: Vec<Staff>) -> Game {
        let clock = GameClock::new(Day::from_ymd(2030, 10, 1).unwrap().noon().into());
        let mut manager = Manager::new(
            "mgr".to_string(),
            "Una".to_string(),
            "User".to_string(),
            "1980-01-01".to_string(),
            "England".to_string(),
        );
        manager.hire("user".to_string());
        Game::new(
            clock,
            manager,
            vec![
                club("user", 500, 1_000_000),
                club("top", 900, 1_000_000),
                club("low", 100, 1_000_000),
            ],
            vec![],
            staff,
            vec![],
        )
    }

    fn holder_of<'a>(game: &'a Game, id: &str) -> Option<&'a str> {
        game.staff
            .iter()
            .find(|staff| staff.id == id)
            .and_then(|staff| staff.team_id.as_deref())
    }

    /// Given the club "low" without a coach, and three coaches on the market rated 60, 72 and 68
    /// When every AI club reviews its staff
    /// Then it hires the best rated of them, and the other two stay on the market.
    #[test]
    fn a_club_without_a_coach_hires_the_best_one_it_may_sign() {
        let mut staff = full_staff("top");
        staff.extend(full_staff("user"));
        staff.extend(
            full_staff("low")
                .into_iter()
                .filter(|member| member.role != StaffRole::Coach),
        );
        staff.push(member("c60", StaffRole::Coach, 60, 100, None));
        staff.push(member("c72", StaffRole::Coach, 72, 100, None));
        staff.push(member("c68", StaffRole::Coach, 68, 100, None));
        let mut game = game_of(staff);

        hire_for_every_ai_club(&mut game);

        assert_eq!(holder_of(&game, "c72"), Some("low"));
        assert_eq!(holder_of(&game, "c60"), None);
        assert_eq!(holder_of(&game, "c68"), None);
    }

    /// Given every club fully staffed, and better staff on the market
    /// When every AI club reviews its staff
    /// Then nobody moves: a club never replaces a member it has.
    #[test]
    fn a_club_with_every_role_filled_hires_nobody() {
        let mut staff = full_staff("top");
        staff.extend(full_staff("low"));
        staff.extend(full_staff("user"));
        staff.push(member("better", StaffRole::Coach, 70, 100, None));
        let mut game = game_of(staff);

        hire_for_every_ai_club(&mut game);

        assert_eq!(holder_of(&game, "better"), None);
        assert_eq!(
            game.staff.iter().filter(|s| s.team_id.is_some()).count(),
            12
        );
    }

    /// Given "low", which cannot sign the top tiers, without a coach, and an S-tier coach (95) and
    ///       a B-tier one (76) on the market
    /// When every AI club reviews its staff
    /// Then it hires the B-tier one: the best it may sign, not the best there is.
    #[test]
    fn a_club_hires_within_the_tier_its_reputation_reaches() {
        let mut staff = full_staff("top");
        staff.extend(full_staff("user"));
        staff.extend(
            full_staff("low")
                .into_iter()
                .filter(|member| member.role != StaffRole::Coach),
        );
        staff.push(member("s-tier", StaffRole::Coach, 95, 100, None));
        staff.push(member("b-tier", StaffRole::Coach, 76, 100, None));
        let mut game = game_of(staff);

        hire_for_every_ai_club(&mut game);

        assert_eq!(holder_of(&game, "b-tier"), Some("low"));
        assert_eq!(holder_of(&game, "s-tier"), None);
    }

    /// Given the best club "top" and "low" both without a coach, and ONE B-tier coach on the market
    ///       that either may sign
    /// When every AI club reviews its staff
    /// Then "top" has him and "low" none: the better club picks first, and he is hired once.
    #[test]
    fn the_better_club_picks_first_and_a_candidate_is_hired_once() {
        let mut staff = full_staff("user");
        for club_id in ["top", "low"] {
            staff.extend(
                full_staff(club_id)
                    .into_iter()
                    .filter(|member| member.role != StaffRole::Coach),
            );
        }
        staff.push(member("only", StaffRole::Coach, 76, 100, None));
        let mut game = game_of(staff);

        hire_for_every_ai_club(&mut game);

        assert_eq!(holder_of(&game, "only"), Some("top"));
        assert!(
            !game
                .staff
                .iter()
                .any(|staff| staff.role == StaffRole::Coach
                    && staff.team_id.as_deref() == Some("low"))
        );
    }

    /// The review of the clubs whose day it is, as the daily loop runs it.
    fn weekly_review(game: &mut Game) {
        let weekday = game.clock.today().weekday_from_monday();
        apply_ai_staff_hiring(game, weekday);
    }

    /// A club whose weekly review falls on the same day as that of "top".
    fn rival() -> String {
        (0..)
            .map(|number| format!("rival{number}"))
            .find(|id| review_weekday(id) == review_weekday("top"))
            .expect("one of them shares the day")
    }

    /// The club that hires the only coach on the market if `review` runs today and on nineteen
    /// later days, each time from the same world: "top" and its rival, equally well known, are both
    /// without a coach, and today is their review day.
    fn hirers_on_20_days(
        stored_in_reverse: bool,
        days_apart: i64,
        review: fn(&mut Game),
    ) -> Vec<String> {
        let rival = rival();
        let mut staff = full_staff("user");
        for club_id in ["top", rival.as_str()] {
            staff.extend(
                full_staff(club_id)
                    .into_iter()
                    .filter(|member| member.role != StaffRole::Coach),
            );
        }
        staff.push(member("only", StaffRole::Coach, 60, 100, None));
        let mut game = game_of(staff);
        game.teams[2].id = rival;
        for team in &mut game.teams {
            team.reputation = 500;
        }
        if stored_in_reverse {
            game.teams.reverse();
        }
        while game.clock.today().weekday_from_monday() != review_weekday("top") {
            game.clock.advance_days(1);
        }
        (0..20)
            .map(|turn| {
                let mut day = game.clone();
                day.clock.advance_days(turn * days_apart);
                review(&mut day);
                holder_of(&day, "only")
                    .expect("a club hires him")
                    .to_string()
            })
            .collect()
    }

    fn assert_each_club_hires_him_some_day(hirers: &[String]) {
        for club in ["top".to_string(), rival()] {
            assert!(hirers.contains(&club), "{club} never");
        }
    }

    /// Given two equally well known clubs without a coach and one coach, stored one way and the
    ///       other
    /// When every AI club reviews its staff on each of twenty days
    /// Then the same club hires him
    #[test]
    fn moving_a_club_in_the_list_changes_no_hire() {
        assert_eq!(
            hirers_on_20_days(false, DAILY, hire_for_every_ai_club),
            hirers_on_20_days(true, DAILY, hire_for_every_ai_club)
        );
    }

    /// Given two equally well known clubs without a coach and one coach
    /// When every AI club reviews its staff on each of twenty days
    /// Then each club comes first, and hires him, at least once
    #[test]
    fn equally_known_clubs_each_get_the_first_turn_some_day() {
        assert_each_club_hires_him_some_day(&hirers_on_20_days(
            false,
            DAILY,
            hire_for_every_ai_club,
        ));
    }

    /// Given the same two clubs, which share their review day, stored one way and the other
    /// When the weekly review runs on each of twenty weeks
    /// Then the same club hires him
    #[test]
    fn moving_a_club_in_the_list_changes_no_weekly_hire() {
        assert_eq!(
            hirers_on_20_days(false, WEEKLY, weekly_review),
            hirers_on_20_days(true, WEEKLY, weekly_review)
        );
    }

    /// Given the same two clubs, which share their review day
    /// When the weekly review runs on each of twenty weeks
    /// Then each club comes first, and hires him, at least once
    #[test]
    fn equally_known_clubs_each_get_the_first_turn_some_week() {
        assert_each_club_hires_him_some_day(&hirers_on_20_days(false, WEEKLY, weekly_review));
    }

    /// Given the same two clubs on the same twenty review days
    /// When the weekly review runs, and when every AI club reviews its staff at a season's end
    /// Then the two do not share their draws
    #[test]
    fn the_weekly_review_and_the_seasons_end_draw_their_own_turns() {
        assert_ne!(
            hirers_on_20_days(false, WEEKLY, weekly_review),
            hirers_on_20_days(false, WEEKLY, hire_for_every_ai_club)
        );
    }

    /// Given "low" without a coach, a wage bill far over its wage budget, and two coaches on the
    ///       market (rated 74 and 60, the better one dearer)
    /// When every AI club reviews its staff, as shipped
    /// Then it hires the better one: the temporary exemption (#1571) fills an empty role whatever
    ///      the budget.
    #[test]
    fn a_club_over_its_wage_budget_still_fills_an_empty_role() {
        let mut game = game_without_a_coach_and_over_budget();

        hire_for_every_ai_club(&mut game);

        assert_eq!(holder_of(&game, "dear"), Some("low"));
        assert_eq!(holder_of(&game, "cheap"), None);
    }

    /// Given the same world, with the exemption taken away (the wage cap applies)
    /// When "low" fills its empty roles
    /// Then it hires the one its board lets it pay, not the better one.
    #[test]
    fn without_the_exemption_a_club_hires_what_its_board_lets_it_pay() {
        let mut game = game_without_a_coach_and_over_budget();
        let clubs = vec!["low".to_string()];

        fill_empty_roles(&mut game, &clubs, true);

        assert_eq!(holder_of(&game, "cheap"), Some("low"));
        assert_eq!(holder_of(&game, "dear"), None);
    }

    /// Given the same world with only a coach the board would refuse, the cap applying
    /// When "low" fills its empty roles
    /// Then the role stays empty.
    #[test]
    fn without_the_exemption_a_club_that_can_pay_nobody_stays_without_the_role() {
        let mut game = game_without_a_coach_and_over_budget();
        game.staff.retain(|staff| staff.id != "cheap");
        let clubs = vec!["low".to_string()];

        fill_empty_roles(&mut game, &clubs, true);

        assert_eq!(holder_of(&game, "dear"), None);
    }

    /// "low" without a coach, its wage budget (1,000) far under its bill, and two coaches on the
    /// market: "dear" (74, 500,000 a week) and "cheap" (60, 100).
    fn game_without_a_coach_and_over_budget() -> Game {
        let mut staff = full_staff("top");
        staff.extend(full_staff("user"));
        staff.extend(
            full_staff("low")
                .into_iter()
                .filter(|member| member.role != StaffRole::Coach),
        );
        staff.push(member("dear", StaffRole::Coach, 74, 500_000, None));
        staff.push(member("cheap", StaffRole::Coach, 60, 100, None));
        let mut game = game_of(staff);
        game.teams[2].wage_budget = 1_000;
        game
    }

    /// Given "low" without a coach and two equally rated coaches on the market, one asking more
    /// When every AI club reviews its staff
    /// Then it hires the cheaper.
    #[test]
    fn between_equals_a_club_hires_the_cheaper() {
        let mut staff = full_staff("top");
        staff.extend(full_staff("user"));
        staff.extend(
            full_staff("low")
                .into_iter()
                .filter(|member| member.role != StaffRole::Coach),
        );
        staff.push(member("a-asks-more", StaffRole::Coach, 70, 900, None));
        staff.push(member("z-asks-less", StaffRole::Coach, 70, 400, None));
        let mut game = game_of(staff);

        hire_for_every_ai_club(&mut game);

        assert_eq!(holder_of(&game, "z-asks-less"), Some("low"));
        assert_eq!(holder_of(&game, "a-asks-more"), None);
    }

    /// Given the player's own club without a coach, and a coach on the market
    /// When every AI club reviews its staff
    /// Then the player's club is left alone: its vacancy is the player's to fill.
    #[test]
    fn the_players_club_is_never_hired_for() {
        let mut staff = full_staff("top");
        staff.extend(full_staff("low"));
        staff.extend(
            full_staff("user")
                .into_iter()
                .filter(|member| member.role != StaffRole::Coach),
        );
        staff.push(member("free", StaffRole::Coach, 70, 100, None));
        let mut game = game_of(staff);

        hire_for_every_ai_club(&mut game);

        assert_eq!(holder_of(&game, "free"), None);
    }

    /// Given "low" without a coach, a coach on the market, and a weekday that is not its review day
    /// When the weekly review runs
    /// Then nobody is hired; on its own review day it hires him.
    #[test]
    fn the_weekly_review_hires_only_for_the_clubs_whose_day_it_is() {
        let mut staff = full_staff("top");
        staff.extend(full_staff("user"));
        staff.extend(
            full_staff("low")
                .into_iter()
                .filter(|member| member.role != StaffRole::Coach),
        );
        staff.push(member("free", StaffRole::Coach, 70, 100, None));
        let mut game = game_of(staff);
        let own_day = crate::ai_tactics::review_weekday("low");

        apply_ai_staff_hiring(&mut game, (own_day + 1) % 7);
        assert_eq!(holder_of(&game, "free"), None);

        apply_ai_staff_hiring(&mut game, own_day);
        assert_eq!(holder_of(&game, "free"), Some("low"));
    }

    /// Given "low" without any staff, and a candidate of each role on the market
    /// When every AI club reviews its staff
    /// Then it hires one of each role, each into his own.
    #[test]
    fn a_club_without_staff_fills_every_role() {
        let mut staff = full_staff("top");
        staff.extend(full_staff("user"));
        for role in StaffRole::ALL {
            staff.push(member(&format!("free-{role:?}"), role, 60, 100, None));
        }
        let mut game = game_of(staff);

        hire_for_every_ai_club(&mut game);

        for role in StaffRole::ALL {
            assert_eq!(holder_of(&game, &format!("free-{role:?}")), Some("low"));
        }
    }

    /// Given a world with two clubs short of staff and a market to choose from
    /// When the review is run on two copies of it
    /// Then both copies make the same hires.
    #[test]
    fn the_same_world_makes_the_same_hires() {
        let build = || {
            let mut staff = full_staff("user");
            for club_id in ["top", "low"] {
                staff.extend(
                    full_staff(club_id)
                        .into_iter()
                        .filter(|member| member.role != StaffRole::Physio),
                );
            }
            for n in 0..6 {
                staff.push(member(
                    &format!("p{n}"),
                    StaffRole::Physio,
                    60 + n,
                    100,
                    None,
                ));
            }
            game_of(staff)
        };
        let (mut first, mut second) = (build(), build());

        hire_for_every_ai_club(&mut first);
        hire_for_every_ai_club(&mut second);

        let hired = |game: &Game| -> Vec<Option<String>> {
            game.staff.iter().map(|s| s.team_id.clone()).collect()
        };
        assert_eq!(hired(&first), hired(&second));
        assert!(
            first
                .staff
                .iter()
                .filter(|s| s.id.starts_with('p'))
                .any(|s| s.team_id.is_some())
        );
    }

    /// Given "low" without a coach, a coach on the market, and the review day of "low"
    /// When the game processes that day
    /// Then the daily loop has run the review: "low" has the coach.
    #[test]
    fn the_daily_loop_runs_the_weekly_review() {
        let mut staff = full_staff("top");
        staff.extend(full_staff("user"));
        staff.extend(
            full_staff("low")
                .into_iter()
                .filter(|member| member.role != StaffRole::Coach),
        );
        staff.push(member("free", StaffRole::Coach, 70, 100, None));
        let mut game = game_of(staff);
        let own_day = crate::ai_tactics::review_weekday("low");
        for _ in 0..7 {
            let weekday = game.clock.today().weekday_from_monday();
            if weekday == own_day {
                break;
            }
            game.clock.advance_days(1);
        }

        crate::turn::process_day(&mut game);

        assert_eq!(holder_of(&game, "free"), Some("low"));
    }
}
