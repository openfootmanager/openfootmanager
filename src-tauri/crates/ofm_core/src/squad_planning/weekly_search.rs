//! The lower clubs' weekly look at the free agents: one good enough to improve a small squad is not
//! left without a club until somebody has a gap.

use domain::date::Day;
use domain::player::Player;
use domain::team::Team;

use super::filling_a_place::{
    is_a_free_agent, is_better_than, is_old_enough_for_a_place, sign, weakest_senior,
};
use super::is_a_lower_club;
use super::planning_books::PlanningBooks;
use super::signing_terms::wage_he_takes;
use crate::contract_wage_policy::{ClubWageFacts, WagePolicyVerdict};
use crate::game::Game;
use crate::player_tier::is_a_tier;
use crate::squad_floor::{MIN_PLAYERS_PER_GROUP, group_index, senior_counts_among};
use crate::without_a_club::days_without_a_club;

/// A club with this many seniors has enough of them.
const SENIORS_ENOUGH: usize = 22;
/// How long a free agent is left to the clubs with a gap.
const DAYS_LEFT_ALONE: i64 = 30;

/// Every lower club that reviews its squad on this weekday looks for one free agent.
pub(crate) fn look_for_free_agents(game: &mut Game, weekday_num: u32) {
    let clubs = crate::ai_tactics::ai_clubs_reviewing_on(game, weekday_num);
    // Found once for every club looking today. A signing moves a player, and finds him again.
    let mut books = PlanningBooks::of(game);
    for team_id in crate::ai_tactics::in_turn(game, clubs, "squads/weekly-search-order") {
        let Some(team) = game.teams.iter().find(|team| team.id == team_id).cloned() else {
            continue;
        };
        books.clubs().debug_assert_current(&game.players, &team_id);
        if can_look(game, &team, &books)
            && let Some((index, wage)) = the_best_to_be_had(game, &team, &books)
        {
            sign(game, &team, index, wage, &mut books);
        }
    }
}

fn can_look(game: &Game, team: &Team, books: &PlanningBooks) -> bool {
    let seniors = senior_counts_among(game, &team.id, books.clubs().club(&team.id));
    team.finance >= 0
        && is_a_lower_club(game, team)
        && seniors.iter().sum::<usize>() < SENIORS_ENOUGH
}

/// Where the free agent `team` would sign stands in `game.players`, and what for: one better than
/// its weakest senior in his group, or one who is A tier or can be.
fn the_best_to_be_had(game: &Game, team: &Team, books: &PlanningBooks) -> Option<(usize, u32)> {
    let today = game.clock.today();
    let club = ClubWageFacts::of(game, &team.id, books.clubs());
    let weakest = MIN_PLAYERS_PER_GROUP
        .each_ref()
        .map(|(group, _)| weakest_senior(game, &team.id, group, books));
    books
        .clubs()
        .without_a_club()
        .iter()
        .map(|&index| (index, &game.players[index]))
        .filter(|(_, player)| is_a_free_agent(player))
        .filter(|(_, player)| is_old_enough_for_a_place(player, today))
        .filter(|(_, player)| days_without_a_club(player, today) >= DAYS_LEFT_ALONE)
        .filter(|(_, player)| {
            is_a_tier(player) || is_better_than(player, weakest[group_index(&player.position)])
        })
        .filter_map(|(index, player)| {
            let wage = wage_within_the_policy(&club, team, player, today)?;
            Some((index, player, wage))
        })
        .max_by(|(_, left, _), (_, right, _)| {
            worth_to_the_club(left)
                .cmp(&worth_to_the_club(right))
                .then_with(|| right.id.cmp(&left.id))
        })
        .map(|(index, _, wage)| (index, wage))
}

/// The A tier first, by rating or potential, then the fit, the better and the more promising.
fn worth_to_the_club(player: &Player) -> (bool, bool, u8, u8) {
    (
        is_a_tier(player),
        player.injury.is_none(),
        player.ovr,
        player.potential,
    )
}

/// What `player` joins for with real room for it: nobody here fills a gap, so the exception for a
/// club under the squad floor is not for them.
fn wage_within_the_policy(
    club: &ClubWageFacts,
    team: &Team,
    player: &Player,
    today: Day,
) -> Option<u32> {
    wage_he_takes(club, team, player, today)
        .filter(|&wage| club.verdict(team, player, wage) == WagePolicyVerdict::WithinPolicy)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::squad_planning::test_fixtures::{
        DAILY, add_club_of_reputation, aged, assert_each_club_signs_him_some_day,
        assert_list_order_changes_no_signing, assert_replaying_repeats_the_signings, found,
        free_agent, player, review_day, two_clubs_with_keepers, waiting_for, world,
    };
    use domain::player::{Position, SquadRole};

    /// "ai", the lowest of the computer clubs, with `seniors` seniors, all rated 60, and money.
    fn lower_club_with(seniors: usize) -> Game {
        let mut game = world();
        for extra in 19..seniors {
            let id = format!("ai_extra{extra}");
            game.players
                .push(player(&id, "ai", Position::Midfielder, 60, 26, 1_000));
        }
        game
    }

    fn add_forward(game: &mut Game, id: &str, (ovr, potential): (u8, u8), days_free: i64) {
        let mut agent = free_agent(id, Position::Forward, ovr);
        agent.potential = potential;
        game.players.push(waiting_for(days_free, agent));
    }

    fn signs_a_forward_of_70(mut game: Game) -> bool {
        add_forward(&mut game, "free", (70, 70), 40);
        look_for_free_agents(&mut game, review_day());
        found(&game, "free").team_id.is_some()
    }

    /// Given a lower club with 20 seniors and money, and two free forwards better than its weakest
    /// When its review day comes
    /// Then it signs the better one only, as a senior
    #[test]
    fn a_lower_club_signs_one_better_than_its_weakest_senior() {
        let mut game = lower_club_with(20);
        add_forward(&mut game, "good", (65, 65), 40);
        add_forward(&mut game, "better", (70, 70), 40);

        look_for_free_agents(&mut game, review_day());

        let signed = found(&game, "better");
        assert_eq!(signed.team_id.as_deref(), Some("ai"));
        assert_eq!(signed.squad_role, SquadRole::Senior);
        assert_eq!(found(&game, "good").team_id, None);
    }

    /// Given a free forward no better than the club's weakest, and one worse
    /// When it looks
    /// Then it signs neither
    #[test]
    fn it_signs_nobody_who_would_not_improve_it() {
        let mut game = lower_club_with(20);
        add_forward(&mut game, "equal", (60, 76), 40);
        add_forward(&mut game, "worse", (55, 60), 40);

        look_for_free_agents(&mut game, review_day());

        assert_eq!(found(&game, "equal").team_id, None);
        assert_eq!(found(&game, "worse").team_id, None);
    }

    /// Given a free forward rated under the club's weakest with a potential of 78, and a better one
    ///       without it
    /// When it looks
    /// Then it signs the one with the potential
    #[test]
    fn it_signs_a_weaker_one_with_a_tier_potential() {
        let mut game = lower_club_with(20);
        add_forward(&mut game, "promising", (55, 78), 40);
        add_forward(&mut game, "better", (70, 70), 40);

        look_for_free_agents(&mut game, review_day());

        assert_eq!(found(&game, "promising").team_id.as_deref(), Some("ai"));
        assert_eq!(found(&game, "better").team_id, None);
    }

    /// Given a free forward of 15, or of 16, better than the club's weakest
    /// When it looks
    /// Then it signs nobody at 15, and him at 16
    #[test]
    fn it_signs_nobody_under_16() {
        for (age, club) in [(15, None), (16, Some("ai"))] {
            let mut game = lower_club_with(20);
            let agent = free_agent("young", Position::Forward, 70);
            game.players.push(waiting_for(40, aged(age, agent)));

            look_for_free_agents(&mut game, review_day());

            assert_eq!(found(&game, "young").team_id.as_deref(), club, "{age}");
        }
    }

    /// Given a lower club with 21 seniors, and one with 22
    /// When the review day comes
    /// Then only the first signs anyone
    #[test]
    fn a_club_with_22_seniors_does_not_look() {
        assert!(signs_a_forward_of_70(lower_club_with(21)));
        assert!(!signs_a_forward_of_70(lower_club_with(22)));
    }

    /// Given a lower club with nothing in the bank, and one with less than nothing
    /// When the review day comes
    /// Then only the first signs anyone
    #[test]
    fn a_club_with_less_than_nothing_does_not_look() {
        let with_cash = |cash| {
            let mut game = lower_club_with(20);
            game.teams[1].finance = cash;
            game
        };

        assert!(signs_a_forward_of_70(with_cash(0)));
        assert!(!signs_a_forward_of_70(with_cash(-1)));
    }

    /// Given a free forward who lost his club 29 days ago
    /// When a lower club looks that day, and the day after
    /// Then he is left alone the first time and signed the second
    #[test]
    fn it_leaves_a_man_free_for_29_days() {
        let mut game = lower_club_with(20);
        add_forward(&mut game, "free", (70, 70), 29);

        look_for_free_agents(&mut game, review_day());
        assert_eq!(found(&game, "free").team_id, None);

        game.clock.advance_days(1);
        look_for_free_agents(&mut game, review_day());
        assert_eq!(found(&game, "free").team_id.as_deref(), Some("ai"));
    }

    /// Given a lower club with one keeper of the floor's two, and a free keeper whose wage takes its
    ///       bill past 110% of its budget
    /// When it looks
    /// Then it signs nobody, though the board would let it pay him to keep the floor
    #[test]
    fn it_never_uses_the_squad_floor_exception() {
        let mut game = lower_club_with(20);
        game.players
            .retain(|p| p.id != "ai_Goalkeeper1" && p.id != "ai_Goalkeeper2");
        let keeper = free_agent("free_keeper", Position::Goalkeeper, 70);
        game.players.push(waiting_for(40, keeper));
        game.teams[1].wage_budget = crate::finances::calc_wages(&game, "ai");
        let team = &game.teams[1];
        let keeper = found(&game, "free_keeper");
        let club = ClubWageFacts::of(&game, "ai", PlanningBooks::of(&game).clubs());
        let ask = wage_he_takes(&club, team, keeper, game.clock.today()).unwrap();
        assert_eq!(
            club.verdict(team, keeper, ask),
            WagePolicyVerdict::OverPolicyToKeepSquadFloor
        );

        look_for_free_agents(&mut game, review_day());

        assert_eq!(found(&game, "free_keeper").team_id, None);
    }

    /// Given a club second from the bottom of three, and of four
    /// When the review day comes
    /// Then only the one of four is among the lowest third, and signs someone
    #[test]
    fn a_club_above_the_lowest_third_does_not_look() {
        let mut second_of_three = lower_club_with(20);
        add_club_of_reputation(&mut second_of_three, "small", 300);
        add_club_of_reputation(&mut second_of_three, "big", 900);
        let mut second_of_four = second_of_three.clone();
        add_club_of_reputation(&mut second_of_four, "bigger", 901);
        // The small club may review on the same day: without money it leaves him to "ai".
        for game in [&mut second_of_three, &mut second_of_four] {
            game.teams[2].finance = -1;
        }

        assert!(!signs_a_forward_of_70(second_of_three));
        assert!(signs_a_forward_of_70(second_of_four));
    }

    /// Given a marked free agent better than a lower club's weakest senior
    /// When it looks
    /// Then it signs him: the mark keeps him in the game, not out of a club
    #[test]
    fn a_lower_club_can_sign_a_package_player() {
        let mut game = lower_club_with(20);
        add_forward(&mut game, "authored", (70, 70), 40);
        let authored = game.players.iter_mut().find(|p| p.id == "authored");
        authored.unwrap().protected_from_leaving = true;

        look_for_free_agents(&mut game, review_day());

        assert_eq!(found(&game, "authored").team_id.as_deref(), Some("ai"));
    }

    /// Given a lower club with no gap and a free forward who would improve it
    /// When a week of days is played
    /// Then he has joined it: the day runs the search
    #[test]
    fn a_week_brings_the_search() {
        let mut game = lower_club_with(20);
        add_forward(&mut game, "free", (70, 70), 40);

        for _ in 0..7 {
            crate::turn::process_day(&mut game);
        }

        assert_eq!(found(&game, "free").team_id.as_deref(), Some("ai"));
    }

    /// Two lower clubs, equal and reviewing on the same day, and one free keeper both would sign.
    fn two_lower_clubs() -> Game {
        let mut game = two_clubs_with_keepers(3);
        add_club_of_reputation(&mut game, "big", 900);
        add_club_of_reputation(&mut game, "bigger", 901);
        let keeper = game.players.iter_mut().find(|p| p.id == "free_keeper");
        keeper.unwrap().free_since = Some("2026-06-01".to_string());
        game
    }

    /// Given the same two clubs, and a second free keeper as good, listed first and with a lower id
    /// When they look
    /// Then the club whose turn comes first signs the lower id, and the other the one who is left
    #[test]
    fn of_two_equal_free_keepers_the_lower_id_is_signed_first() {
        let mut game = two_lower_clubs();
        let another = free_agent("another_keeper", Position::Goalkeeper, 70);
        game.players.insert(0, waiting_for(60, another));
        let lower = [game.teams[1].id.clone(), game.teams[2].id.clone()];
        let looking = crate::ai_tactics::ai_clubs_reviewing_on(&game, review_day());
        let mut turns = crate::ai_tactics::in_turn(&game, looking, "squads/weekly-search-order");
        turns.retain(|club| lower.contains(club));

        look_for_free_agents(&mut game, review_day());

        let club_of = |id| found(&game, id).team_id.clone();
        assert_eq!(club_of("another_keeper").as_ref(), Some(&turns[0]));
        assert_eq!(club_of("free_keeper").as_ref(), Some(&turns[1]));
    }

    fn search_on_the_review_day(game: &mut Game) {
        look_for_free_agents(game, review_day());
    }

    /// Given two lower clubs that would sign one free keeper, listed one way and the other
    /// When they look on each of twenty days
    /// Then the same club signs him
    #[test]
    fn moving_a_club_in_the_list_changes_no_signing_in_the_weekly_search() {
        assert_list_order_changes_no_signing(&two_lower_clubs(), DAILY, search_on_the_review_day);
    }

    /// Given two lower clubs that would sign one free keeper, in one save
    /// When they look twice on each of twenty days
    /// Then the same club signs him both times
    #[test]
    fn replaying_a_day_repeats_the_signings_in_the_weekly_search() {
        assert_replaying_repeats_the_signings(&two_lower_clubs(), DAILY, search_on_the_review_day);
    }

    /// Given two lower clubs that would sign one free keeper
    /// When they look on each of twenty days
    /// Then each comes first, and signs him, at least once
    #[test]
    fn each_club_gets_the_first_turn_some_day_in_the_weekly_search() {
        assert_each_club_signs_him_some_day(&two_lower_clubs(), DAILY, search_on_the_review_day);
    }
}
