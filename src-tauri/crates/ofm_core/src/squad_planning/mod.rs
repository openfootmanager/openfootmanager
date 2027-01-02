//! How a computer club plans its squad: who it promotes and signs before it runs short.
//!
//! The squad floor ([`crate::squad_floor`]) says what a club must never fall below and repairs it in
//! an emergency. Planning keeps a club clear of that floor, so the emergency has nothing to do.

mod filling_a_place;
mod planning_books;
mod signing_terms;
#[cfg(test)]
pub(crate) mod test_fixtures;
mod weekly_search;

use std::collections::HashSet;

use domain::date::Day;
use domain::player::Position;
use domain::team::Team;

use crate::club_books::ClubBooks;
use crate::contract_wage_policy::is_a_computer_club_in_debt;
use crate::contracts::RENEWAL_HORIZON_DAYS;
use crate::contracts::keeping::last_day_before_the_next_review;
use crate::end_of_season::RunAt;
use crate::game::Game;
use crate::squad_floor::{MIN_PLAYERS_PER_GROUP, group_floor, groups_thinnest_first};

pub(crate) use filling_a_place::{
    BroughtIn, bring_in_one, has_someone_to_bring_in, sign_for_the_minimum,
};
pub(crate) use planning_books::PlanningBooks;
pub(crate) use weekly_search::look_for_free_agents;

/// What an AI club's ordinary squad planning keeps above the floor: one more
/// than the minimum in each group, and this many seniors in all. Three over
/// [`MIN_SENIOR_PLAYERS`] because a season's end can retire two or three of a
/// club's players at once, and planning only acts on the club's review day —
/// a margin of one would put clubs below the floor every summer.
///
/// [`MIN_SENIOR_PLAYERS`]: crate::squad_floor::MIN_SENIOR_PLAYERS
pub(crate) const PLANNING_MARGIN_PER_GROUP: usize = 1;
pub(crate) const PLANNING_TARGET_SENIORS: usize = 18;

/// Run every AI club's squad planning that falls on this weekday.
///
/// Ordinary management, so the squad floor's emergency top-up has nothing to
/// do: a club keeps one senior above the minimum in each position group and
/// [`PLANNING_TARGET_SENIORS`] in all, each place going to its best youngster
/// or to a man it can sign ([`bring_in_one`], the same source
/// the emergency uses). Runs after the day's departures so it sees the squad the
/// club actually has.
pub(crate) fn apply_ai_squad_planning(game: &mut Game, weekday_num: u32) {
    let clubs = crate::ai_tactics::ai_clubs_reviewing_on(game, weekday_num);
    let books = PlanningBooks::of(game);
    plan_squads(game, clubs, "squads/weekly-planning-order", books);
}

/// Every AI club plans its squad at once, whatever its review day: what clubs
/// do at a season's end, when retirements can take several players from one
/// club overnight and a week is too long to wait.
pub(crate) fn plan_every_ai_squad(game: &mut Game, at: RunAt) {
    let clubs = crate::ai_tactics::ai_clubs(game);
    let books = PlanningBooks::between_reviews(game, at.last_day_played(game.clock.today()));
    plan_squads(game, clubs, "squads/season-end-planning-order", books);
}

/// The AI clubs among `clubs` plan their squads at once: what a club does the day retirements put off
/// until its league ended take players from it.
pub(crate) fn plan_squads_after_departures(game: &mut Game, clubs: &HashSet<String>, at: RunAt) {
    let mut ai_clubs = crate::ai_tactics::ai_clubs(game);
    ai_clubs.retain(|club| clubs.contains(club));
    let books = PlanningBooks::between_reviews(game, at.last_day_played(game.clock.today()));
    plan_squads(game, ai_clubs, "squads/departures-planning-order", books);
}

/// The plannings can fall on one date, so each has its own `stream`: from one stream the club that
/// came first in one would come first in the other too.
///
/// `books` are found once for every club planning today. A signing moves a player, and finds him
/// again.
fn plan_squads(game: &mut Game, clubs: Vec<String>, stream: &str, mut books: PlanningBooks) {
    let clubs = crate::ai_tactics::in_turn(game, clubs, stream);
    for team_id in &clubs {
        let Some(team) = game.teams.iter().find(|team| &team.id == team_id).cloned() else {
            continue;
        };
        books.clubs().debug_assert_current(&game.players, team_id);
        plan_squad_depth(game, &team, &mut books);
    }
}

/// Whether `team` is among the third of the AI's clubs with the lowest reputation, equal ones in the
/// order of their ids: the clubs the good players without a club, and the youngsters others let go,
/// are a step up for.
fn is_a_lower_club(game: &Game, team: &Team) -> bool {
    let users_club = game.manager.team_id.as_deref();
    if users_club == Some(team.id.as_str()) {
        return false;
    }
    let (mut clubs, mut below) = (0, 0);
    for other in &game.teams {
        if Some(other.id.as_str()) != users_club {
            clubs += 1;
            below += usize::from((other.reputation, &other.id) < (team.reputation, &team.id));
        }
    }
    below * 3 < clubs
}

/// Fill each group to one above its minimum, then the squad to the planning
/// target, thinnest group first, for as long as a source has someone.
///
/// A senior whose contract runs out within the renewal horizon is not counted:
/// the club has had its chance to renew him, and if he is still on the old
/// contract he may walk. Generated contracts share an end date, so several can
/// leave a group on the same day — planning replaces them before they go, not
/// after. A club in debt replaces its own at their last review instead
/// (`contracts::keeping`), so it counts them until then.
fn plan_squad_depth(game: &mut Game, team: &Team, books: &mut PlanningBooks) {
    let reviewed_until = books.reviewed_until(game, &team.id);
    for (group, floor) in MIN_PLAYERS_PER_GROUP {
        while seniors_in(game, team, books.clubs(), Some(&group), reviewed_until)
            < floor + PLANNING_MARGIN_PER_GROUP
        {
            if bring_in_one(game, team, &group, books).is_none() {
                break;
            }
        }
    }
    while seniors_in(game, team, books.clubs(), None, reviewed_until) < PLANNING_TARGET_SENIORS {
        let brought = groups_thinnest_first(game, &team.id, books.clubs().club(&team.id))
            .iter()
            .find_map(|group| bring_in_one(game, team, group, books));
        if brought.is_none() {
            break;
        }
    }
}

/// Whether `team`, which reviews its contracts today, has fewer seniors than its planning aims for, in
/// `group` or in all, as [`plan_squad_depth`] counts.
pub(crate) fn has_an_open_place(
    game: &Game,
    team: &Team,
    group: &Position,
    books: &ClubBooks,
) -> bool {
    let reviewed_until = last_day_before_the_next_review(game.clock.today());
    let seniors = |group| seniors_in(game, team, books, group, reviewed_until);
    seniors(Some(group)) < group_floor(group) + PLANNING_MARGIN_PER_GROUP
        || seniors(None) < PLANNING_TARGET_SENIORS
}

/// Seniors registered to the club, in one group or in all, who will still be under contract past the
/// renewal horizon or, at a club in debt, past `reviewed_until`: the last reviews of contracts that end
/// later are still to come, and it may keep those players.
fn seniors_in(
    game: &Game,
    team: &Team,
    books: &ClubBooks,
    group: Option<&Position>,
    reviewed_until: Day,
) -> usize {
    let current_date = game.clock.today();
    let in_debt = is_a_computer_club_in_debt(game, team);
    books
        .registered(&game.players, &team.id)
        .map(|(_, player)| player)
        .filter(|player| player.squad_role == domain::player::SquadRole::Senior)
        // No end date is a contract the expiry sweep never ends: he stays.
        .filter(|player| {
            if in_debt {
                return crate::squad_floor::stays_past(player, reviewed_until);
            }
            crate::contracts::contract_days_remaining(player.contract_end(), current_date)
                .is_none_or(|days| days > RENEWAL_HORIZON_DAYS)
        })
        .filter(|player| group.is_none_or(|group| player.position.to_group_position() == *group))
        .count()
}

#[cfg(test)]
mod tests {
    use super::test_fixtures::{
        DAILY, WEEKLY, assert_each_club_signs_him_some_day, assert_list_order_changes_no_signing,
        assert_replaying_repeats_the_signings, contract_end, free_agent, lend, review_day,
        signings_on_20_days, today, two_clubs_with_keepers, waiting_for, world,
    };
    use super::*;
    use crate::clock::GameClock;
    use crate::contracts::RenewalDecision;
    use domain::player::Player;

    fn academy(id: &str, team_id: &str, position: Position, age: i32) -> Player {
        super::test_fixtures::academy(id, team_id, position, (55, 55), age)
    }

    fn role(game: &Game, id: &str) -> domain::player::SquadRole {
        game.players.iter().find(|p| p.id == id).unwrap().squad_role
    }

    fn club_of<'a>(game: &'a Game, id: &str) -> Option<&'a str> {
        game.players
            .iter()
            .find(|p| p.id == id)
            .and_then(|p| p.team_id.as_deref())
    }

    /// Given an AI club with exactly two senior keepers and an academy keeper,
    /// on its review day the academy keeper is promoted: one above the floor.
    #[test]
    fn an_ai_club_at_the_floor_promotes_youth_to_keep_a_margin() {
        let mut game = world();
        game.players.retain(|p| p.id != "ai_Goalkeeper2");
        game.players
            .push(academy("young_keeper", "ai", Position::Goalkeeper, 18));

        apply_ai_squad_planning(&mut game, review_day());

        assert_eq!(
            role(&game, "young_keeper"),
            domain::player::SquadRole::Senior
        );
    }

    /// Given an AI club with exactly two senior keepers, no academy keeper, and
    /// a free-agent keeper within its wage policy
    /// When the club plans its squad
    /// Then he is signed until 30 June 2029.
    #[test]
    fn an_ai_club_at_the_floor_signs_a_free_agent_it_can_afford() {
        let mut game = world();
        game.players.retain(|p| p.id != "ai_Goalkeeper2");
        game.players
            .push(free_agent("free_keeper", Position::Goalkeeper, 70));

        apply_ai_squad_planning(&mut game, review_day());

        assert_eq!(club_of(&game, "free_keeper"), Some("ai"));
        let keeper = game.players.iter().find(|p| p.id == "free_keeper").unwrap();
        assert_eq!(keeper.contract_end(), Some("2029-06-30"));
        let entry = keeper
            .movement_history
            .last()
            .expect("the signing is recorded");
        assert_eq!(
            entry.kind,
            domain::player::PlayerMovementKind::FreeAgentSigning
        );
        assert_eq!(entry.to_team_id.as_deref(), Some("ai"));
    }

    /// Given two equal clubs, one the user's, and a keeper of 80 free for 100 days, whom the user has
    ///       had scouted
    /// When the user asks for his terms, and the computer club with a gap signs him
    /// Then both hear 14,500: his 20,160 less 100 parts in 365
    #[test]
    fn the_user_and_a_computer_club_hear_the_same_ask() {
        let mut game = world();
        game.players.retain(|p| p.id != "ai_Goalkeeper2");
        let keeper = free_agent("free_keeper", Position::Goalkeeper, 80);
        game.players.push(waiting_for(100, keeper));
        game.scouted_players.push(crate::game::ScoutedPlayer {
            player_id: "free_keeper".to_string(),
            scouted_on: "2026-08-01".to_string(),
            attributes: crate::test_support::uniform_attributes(80),
            potential: None,
            scout_name: None,
        });
        let asked_of_the_user =
            crate::contracts::free_agent_opening_offer(&game, "free_keeper").unwrap();

        apply_ai_squad_planning(&mut game, review_day());

        assert_eq!(asked_of_the_user.weekly_wage, 14_500);
        assert_eq!(club_of(&game, "free_keeper"), Some("ai"));
        let keeper = game.players.iter().find(|p| p.id == "free_keeper").unwrap();
        assert_eq!(keeper.wage(), 14_500);
    }

    /// Given two clubs reviewing on one day, each a keeper short, and two free keepers of 70
    /// When they plan
    /// Then the club whose turn comes first signs the one with the lower id, though he is listed
    ///      last, and the other signs the one who is left: each counts its own new keeper and wants
    ///      no second
    #[test]
    fn of_two_equal_free_keepers_each_club_signs_one_the_lower_id_first() {
        let mut game = two_clubs_with_keepers(2);
        game.players
            .push(free_agent("another_keeper", Position::Goalkeeper, 70));
        let clubs = vec![game.teams[1].id.clone(), game.teams[2].id.clone()];
        let turns = crate::ai_tactics::in_turn(&game, clubs, "squads/weekly-planning-order");

        apply_ai_squad_planning(&mut game, review_day());

        assert_eq!(club_of(&game, "another_keeper"), Some(turns[0].as_str()));
        assert_eq!(club_of(&game, "free_keeper"), Some(turns[1].as_str()));
    }

    /// Given a club whose third keeper is out on loan, and a free keeper it can afford
    /// When it plans its squad
    /// Then it signs him: a player it has lent out does not count as one of its own
    #[test]
    fn a_keeper_lent_out_leaves_a_gap_to_fill() {
        let mut game = two_clubs_with_keepers(3);
        let lent = game.players.iter_mut().find(|p| p.id == "ai_Goalkeeper2");
        let ends_on = domain::date::Day::from_ymd(2027, 6, 30).unwrap();
        lend(lent.unwrap(), "user", ends_on);

        apply_ai_squad_planning(&mut game, review_day());

        assert_eq!(club_of(&game, "free_keeper"), Some("ai"));
    }

    fn signed_by_ai(game: &Game, ids: &[&str]) -> usize {
        ids.iter()
            .filter(|id| club_of(game, id) == Some("ai"))
            .count()
    }

    const VETERANS: [(&str, u8, &str); 3] = [
        ("reserve", 65, "1989-01-01"),
        ("best", 80, "1991-01-01"),
        ("backup", 70, "1990-01-01"),
    ];

    fn veteran_keepers_available_on(date: &str) -> Game {
        let mut game = world();
        game.clock = GameClock::new(format!("{date}T12:00:00Z").parse().unwrap());
        for (id, rating, born) in VETERANS {
            let mut keeper = free_agent(id, Position::Goalkeeper, rating);
            keeper.date_of_birth = born.to_string();
            game.players.push(keeper);
        }
        game
    }

    fn assert_one_veteran_signed(game: &Game, end: &str) {
        let date = game.clock.today();
        let ids = VETERANS.map(|(id, _, _)| id);
        assert_eq!(signed_by_ai(game, &ids), 1, "{date}");
        let keeper = game.players.iter().find(|p| p.id == "best").unwrap();
        assert_eq!(keeper.team_id.as_deref(), Some("ai"));
        assert_eq!(keeper.wage(), 6_000);
        assert_eq!(keeper.contract_end(), Some(end), "{date}");
    }

    fn fill_one_keeper_gap_on(date: &str) -> Game {
        let mut game = veteran_keepers_available_on(date);
        game.players.retain(|p| p.id != "ai_Goalkeeper2");
        apply_ai_squad_planning(&mut game, review_day());
        game
    }

    /// Given one keeper gap and three affordable veterans on 30 December,
    /// when the club plans twice a week apart, then one signing covers both reviews.
    #[test]
    fn one_december_signing_fills_the_keeper_gap_through_next_week() {
        let mut game = fill_one_keeper_gap_on("2024-12-30");
        assert_one_veteran_signed(&game, "2026-06-30");
        let books = PlanningBooks::of(&game);
        assert_eq!(
            seniors_in(
                &game,
                &game.teams[1],
                books.clubs(),
                Some(&Position::Goalkeeper),
                books.reviewed_until(&game, "ai"),
            ),
            3
        );

        game.clock.advance_days(7);
        apply_ai_squad_planning(&mut game, review_day());

        assert_one_veteran_signed(&game, "2026-06-30");
    }

    /// Given an ordinary February ahead, when a veteran fills a gap,
    /// then only 29 through 31 December need a second year.
    #[test]
    fn a_veteran_needs_two_years_from_december_29_until_new_year() {
        for (date, end) in [
            ("2026-12-28", "2027-06-30"),
            ("2026-12-29", "2028-06-30"),
            ("2026-12-30", "2028-06-30"),
            ("2026-12-31", "2028-06-30"),
            ("2027-01-01", "2028-06-30"),
        ] {
            assert_one_veteran_signed(&fill_one_keeper_gap_on(date), end);
        }
    }

    /// Given a leap February ahead, when a veteran fills a gap,
    /// then the extra day keeps 29 December outside the renewal horizon.
    #[test]
    fn a_leap_day_moves_the_cutoff_to_december_30() {
        for (date, end) in [
            ("2027-12-29", "2028-06-30"),
            ("2027-12-30", "2029-06-30"),
            ("2027-12-31", "2029-06-30"),
        ] {
            assert_one_veteran_signed(&fill_one_keeper_gap_on(date), end);
        }
    }

    /// Given all groups covered but only seventeen seniors, when the club plans
    /// on 31 December, then one veteran fills the overall squad gap.
    #[test]
    fn a_december_signing_also_counts_toward_the_squad_target() {
        let mut game = veteran_keepers_available_on("2026-12-31");
        game.players
            .retain(|p| p.id != "ai_Defender5" && p.id != "ai_Forward3");

        apply_ai_squad_planning(&mut game, review_day());

        assert_one_veteran_signed(&game, "2028-06-30");
    }

    /// Given a computer club below the keeper floor, when it signs in December,
    /// then the emergency deal ends beyond the renewal horizon.
    #[test]
    fn an_emergency_keeper_for_a_computer_club_is_signed_past_the_horizon() {
        let mut game = veteran_keepers_available_on("2026-12-30");
        game.players
            .retain(|p| p.id != "ai_Goalkeeper2" && p.id != "ai_Goalkeeper1");

        crate::squad_floor::restore_minimum_squad(&mut game, "ai");

        assert_one_veteran_signed(&game, "2028-06-30");
    }

    /// Given a 28-year-old free agent, when he fills a gap on 30 December,
    /// then the club keeps all three years he expects.
    #[test]
    fn a_december_signing_keeps_a_longer_preferred_term() {
        let mut game = world();
        game.clock.current_date = Day::from_ymd(2026, 12, 30).unwrap().noon();
        game.players.retain(|p| p.id != "ai_Goalkeeper2");
        let mut keeper = free_agent("keeper", Position::Goalkeeper, 80);
        keeper.date_of_birth = "1998-01-01".to_string();
        game.players.push(keeper);

        apply_ai_squad_planning(&mut game, review_day());

        assert_eq!(contract_end(&game, "keeper"), "2029-06-30");
    }

    /// Given a keeper gap outside the December cutoff, when the club plans,
    /// then it signs the best veteran at his usual wage for one year.
    #[test]
    fn november_and_january_keep_the_same_keeper_wage_and_term() {
        for (date, end) in [("2026-11-01", "2027-06-30"), ("2027-01-02", "2028-06-30")] {
            assert_one_veteran_signed(&fill_one_keeper_gap_on(date), end);
        }
    }

    /// Given a long-serving keeper with 100 days left, when the club plans,
    /// then it signs a replacement and leaves his old deal alone.
    #[test]
    fn a_keeper_with_one_hundred_days_left_is_replaced() {
        let mut game = veteran_keepers_available_on("2026-11-01");
        let keeper = game
            .players
            .iter_mut()
            .find(|p| p.id == "ai_Goalkeeper2")
            .unwrap();
        keeper.stage_contract_start(Some("2022-07-01".to_string()));
        keeper.stage_contract_end(Some("2027-02-09".to_string()));

        apply_ai_squad_planning(&mut game, review_day());

        assert_eq!(contract_end(&game, "ai_Goalkeeper2"), "2027-02-09");
        assert_one_veteran_signed(&game, "2027-06-30");
    }

    /// Given a scouted free veteran on 30 December, when the user accepts his asking terms,
    /// then the one-year offer still ends the coming June.
    #[test]
    fn the_user_can_sign_a_veteran_for_one_year_in_late_december() {
        let mut game = veteran_keepers_available_on("2026-12-30");
        game.scouted_players.push(crate::game::ScoutedPlayer {
            player_id: "best".to_string(),
            scouted_on: "2026-12-20".to_string(),
            attributes: crate::test_support::uniform_attributes(80),
            potential: None,
            scout_name: None,
        });
        let offer = crate::contracts::free_agent_opening_offer(&game, "best").unwrap();
        assert_eq!(offer.contract_years, 1);

        let result = crate::contracts::offer_free_agent_contract(&mut game, "best", offer).unwrap();

        assert_eq!(result.decision, RenewalDecision::Accepted);
        assert_eq!(club_of(&game, "best"), Some("user"));
        assert_eq!(contract_end(&game, "best"), "2027-06-30");
    }

    /// Given no user keeper on 30 December, when kick-off forces a signing,
    /// then the user's club still gives the veteran his usual one-year deal.
    #[test]
    fn an_emergency_keeper_for_the_users_club_keeps_his_one_year_deal() {
        let mut game = veteran_keepers_available_on("2026-12-30");
        game.players
            .retain(|p| !p.id.starts_with("user_Goalkeeper"));
        let seniors = crate::squad_floor::senior_counts(&game, "user");

        assert!(crate::squad_floor::ready_for_kick_off(
            &mut game, "user", seniors
        ));

        assert_eq!(club_of(&game, "best"), Some("user"));
        assert_eq!(contract_end(&game, "best"), "2027-06-30");
    }

    /// Given an AI club one keeper below its margin and three affordable free-agent keepers, when
    /// it plans its squad, then it signs exactly one: the signing is counted before it asks again.
    #[test]
    fn a_club_one_keeper_below_its_margin_signs_exactly_one_of_three_free_keepers() {
        let mut game = world();
        game.players.retain(|p| p.id != "ai_Goalkeeper2");
        let keepers = ["free_keeper_a", "free_keeper_b", "free_keeper_c"];
        for id in keepers {
            game.players.push(free_agent(id, Position::Goalkeeper, 70));
        }

        apply_ai_squad_planning(&mut game, review_day());

        assert_eq!(signed_by_ai(&game, &keepers), 1);
    }

    /// Given an AI club whose groups all meet their margin but whose squad is two short of the
    /// planning target, and five affordable free-agent midfielders, when it plans its squad, then
    /// it signs exactly two: each signing is counted toward the squad before it asks again.
    #[test]
    fn a_club_two_below_its_squad_target_signs_exactly_two_of_five_free_players() {
        let mut game = world();
        game.players.retain(|p| {
            !["ai_Defender5", "ai_Midfielder5", "ai_Forward3"].contains(&p.id.as_str())
        });
        let agents = ["free_a", "free_b", "free_c", "free_d", "free_e"];
        for id in agents {
            game.players.push(free_agent(id, Position::Midfielder, 70));
        }

        apply_ai_squad_planning(&mut game, review_day());

        assert_eq!(signed_by_ai(&game, &agents), 2);
    }

    /// The same, but paying him would break the wage policy: he is not signed,
    /// because the club is at its keeper minimum, not below it.
    #[test]
    fn an_ai_club_does_not_break_its_wage_policy_for_a_margin() {
        let mut game = world();
        game.players.retain(|p| p.id != "ai_Goalkeeper2");
        for other in game.players.iter_mut() {
            if other.team_id.as_deref() == Some("ai") {
                other.stage_wage(0);
            }
        }
        let mut costly = free_agent("costly_keeper", Position::Goalkeeper, 85);
        costly.market_value = 40_000_000;
        game.players.push(costly);
        game.teams[1].wage_budget = crate::finances::calc_wages(&game, "ai");

        apply_ai_squad_planning(&mut game, review_day());

        assert_eq!(club_of(&game, "costly_keeper"), None);
    }

    /// Given the player's club at its keeper minimum with an academy keeper,
    /// its review day brings nobody in: the manager decides.
    #[test]
    fn the_players_club_is_never_planned_for() {
        let mut game = world();
        game.players.retain(|p| p.id != "user_Goalkeeper2");
        game.players.push(academy(
            "user_young_keeper",
            "user",
            Position::Goalkeeper,
            18,
        ));
        let user_day = crate::ai_tactics::review_weekday("user");

        apply_ai_squad_planning(&mut game, user_day);

        assert_eq!(
            role(&game, "user_young_keeper"),
            domain::player::SquadRole::Youth
        );
    }

    fn plan_at_the_seasons_end(game: &mut Game) {
        plan_every_ai_squad(game, RunAt::SeasonEnd);
    }

    /// Plans for the clubs whose review day the game's date is, as the daily loop does.
    fn plan_todays_clubs(game: &mut Game) {
        let weekday = game.clock.today().weekday_from_monday();
        apply_ai_squad_planning(game, weekday);
    }

    /// Two clubs one keeper below their margin and one free keeper, on the clubs' review day.
    fn two_clubs_on_their_review_day() -> Game {
        let mut game = two_clubs_with_keepers(2);
        while game.clock.today().weekday_from_monday() != review_day() {
            game.clock.advance_days(1);
        }
        game
    }

    /// Given two clubs that review their squads on the day a season ends
    /// When the weekly planning and the season's end each plan for them on twenty such days
    /// Then the two are drawn apart: the same club does not come first in both every time
    #[test]
    fn weekly_planning_and_the_seasons_end_draw_their_own_turns() {
        let game = two_clubs_on_their_review_day();

        assert_ne!(
            signings_on_20_days(&game, WEEKLY, plan_todays_clubs),
            signings_on_20_days(&game, WEEKLY, plan_at_the_seasons_end)
        );
    }

    /// Given two clubs one keeper below their margin and one free keeper, listed one way and the other
    /// When the clubs plan on each of twenty review days
    /// Then the same club gets him
    #[test]
    fn moving_a_club_in_the_list_changes_no_signing_in_weekly_planning() {
        assert_list_order_changes_no_signing(
            &two_clubs_on_their_review_day(),
            WEEKLY,
            plan_todays_clubs,
        );
    }

    /// Given two clubs one keeper below their margin and one free keeper, in one save
    /// When the clubs plan twice on each of twenty review days
    /// Then the same club gets him both times
    #[test]
    fn replaying_a_day_repeats_the_signings_in_weekly_planning() {
        assert_replaying_repeats_the_signings(
            &two_clubs_on_their_review_day(),
            WEEKLY,
            plan_todays_clubs,
        );
    }

    /// Given two clubs one keeper below their margin and one free keeper
    /// When the clubs plan on each of twenty review days
    /// Then each club comes first, and gets him, at least once
    #[test]
    fn each_club_gets_the_first_turn_some_day_in_weekly_planning() {
        assert_each_club_signs_him_some_day(
            &two_clubs_on_their_review_day(),
            WEEKLY,
            plan_todays_clubs,
        );
    }

    /// Given two clubs one keeper below their margin and one free keeper, listed one way and the other
    /// When every club is planned for on each of twenty days
    /// Then the same club gets him
    #[test]
    fn moving_a_club_in_the_list_changes_no_signing_at_the_seasons_end() {
        assert_list_order_changes_no_signing(
            &two_clubs_with_keepers(2),
            DAILY,
            plan_at_the_seasons_end,
        );
    }

    /// Given two clubs one keeper below their margin and one free keeper, in one save
    /// When every club is planned for twice on each of twenty days
    /// Then the same club gets him both times
    #[test]
    fn replaying_a_day_repeats_the_signings_at_the_seasons_end() {
        assert_replaying_repeats_the_signings(
            &two_clubs_with_keepers(2),
            DAILY,
            plan_at_the_seasons_end,
        );
    }

    /// Given two clubs one keeper below their margin and one free keeper
    /// When every club is planned for on each of twenty days
    /// Then each club comes first, and gets him, at least once
    #[test]
    fn each_club_gets_the_first_turn_some_day_at_the_seasons_end() {
        assert_each_club_signs_him_some_day(
            &two_clubs_with_keepers(2),
            DAILY,
            plan_at_the_seasons_end,
        );
    }

    /// Given an AI club with no gap and academy players of 21 and 22
    /// When its review day comes
    /// Then both stay in the academy: who is too old for it is settled once a year
    #[test]
    fn the_weekly_review_moves_nobody_up_for_his_age() {
        let mut game = world();
        for (id, age) in [("twenty_one", 21), ("twenty_two", 22)] {
            game.players
                .push(academy(id, "ai", Position::Midfielder, age));
        }

        apply_ai_squad_planning(&mut game, review_day());

        for id in ["twenty_one", "twenty_two"] {
            assert_eq!(role(&game, id), domain::player::SquadRole::Youth);
        }
    }

    /// Given an AI club with three senior keepers, one of whose contracts ends in exactly 183
    ///       days (the renewal horizon), and an 18-year-old academy keeper
    /// When its review day comes
    /// Then the academy keeper is promoted: a keeper whose contract ends on the horizon is not
    ///      counted toward the depth the club plans for
    #[test]
    fn a_senior_whose_contract_ends_on_the_renewal_horizon_does_not_count_toward_planned_depth() {
        let mut game = world();
        let horizon = today().add_days(RENEWAL_HORIZON_DAYS).to_iso();
        game.players
            .iter_mut()
            .find(|p| p.id == "ai_Goalkeeper2")
            .unwrap()
            .stage_contract_end(Some(horizon));
        game.players
            .push(academy("young_keeper", "ai", Position::Goalkeeper, 18));

        apply_ai_squad_planning(&mut game, review_day());

        assert_eq!(
            role(&game, "young_keeper"),
            domain::player::SquadRole::Senior
        );
    }

    /// Given an AI club with three senior keepers, one of whose contracts ends 184 days away, a day
    ///       past the renewal horizon, and an 18-year-old academy keeper
    /// When its review day comes
    /// Then the academy keeper stays in the academy: that keeper still counts toward planned depth
    #[test]
    fn a_senior_whose_contract_ends_a_day_past_the_horizon_counts_toward_planned_depth() {
        let mut game = world();
        let past_horizon = today().add_days(RENEWAL_HORIZON_DAYS + 1).to_iso();
        game.players
            .iter_mut()
            .find(|p| p.id == "ai_Goalkeeper2")
            .unwrap()
            .stage_contract_end(Some(past_horizon));
        game.players
            .push(academy("young_keeper", "ai", Position::Goalkeeper, 18));

        apply_ai_squad_planning(&mut game, review_day());

        assert_eq!(
            role(&game, "young_keeper"),
            domain::player::SquadRole::Youth
        );
    }
}
