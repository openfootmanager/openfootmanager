//! What a player settles for when the club that wants to keep him may not pay what he asks, and when
//! a club in debt lets him go because somebody cheaper takes his place.

use domain::date::Day;
use domain::player::{Player, Position};
use domain::team::Team;

use super::{MINIMUM_DEFAULT_WAGE, RENEWAL_HORIZON_DAYS, remaining_contract_days, renewal_ask};
use crate::ai_contracts::{give_a_new_contract, order_renewals};
use crate::club_books::ClubBooks;
use crate::contract_wage_policy::ClubWageFacts;
use crate::game::Game;
use crate::squad_floor::{StayingSeniors, club_needs_him_given, senior_counts_among, stays_past};
use crate::squad_planning::{PlanningBooks, has_an_open_place, sign_for_the_minimum};

/// A computer club reviews its contracts once a week, so with this many days left there is no
/// review to come: he takes less, or he goes.
const DAYS_LEFT_AT_THE_LAST_REVIEW: i64 = 6;

/// Whoever's contract ends by this day has had his last review once `today`'s is over.
pub(crate) fn last_day_before_the_next_review(today: Day) -> Day {
    today.add_days(DAYS_LEFT_AT_THE_LAST_REVIEW)
}

pub(crate) fn is_at_his_last_review(player: &Player, today: Day) -> bool {
    remaining_contract_days(player, today) <= DAYS_LEFT_AT_THE_LAST_REVIEW
}

/// The wage a player who asks for `ask`, more than the board allows `team`, stays for: the most that
/// keeps the club's bill within its limit or, at a club past it, a wage no higher than he has now.
/// In debt a club may pay him that only if it is the least anyone is paid. None before the club's last
/// review of his contract, and when neither is open to it.
pub(crate) fn wage_he_settles_for(
    facts: &ClubWageFacts,
    team: &Team,
    player: &Player,
    ask: u32,
    current_date: Day,
) -> Option<u32> {
    if !is_at_his_last_review(player, current_date) {
        return None;
    }
    facts.most_it_may_pay(team, player, ask).or_else(|| {
        no_more_than_today(player, ask).filter(|&wage| facts.allows(team, player, wage))
    })
}

/// What `player` asks, or what he has now if that is less. None where that is less than anyone is paid.
fn no_more_than_today(player: &Player, ask: u32) -> Option<u32> {
    let no_more = ask.min(player.wage());
    (u64::from(no_more) >= MINIMUM_DEFAULT_WAGE).then_some(no_more)
}

/// Decides about the players whom clubs in debt want and could not pay at the last review of their
/// contracts: each club's id, with where they stand.
///
/// The clubs compete for the same free agents, so they take turns, once every other contract due
/// today has been reviewed: nobody else's review depends on the draw.
pub(crate) fn settle_the_last_reviews(
    game: &mut Game,
    clubs: Vec<(String, Vec<usize>)>,
    books: &mut PlanningBooks,
) {
    for (team_id, undecided) in crate::ai_tactics::in_turn(game, clubs, "contracts/last-reviews") {
        let Some(team) = game.teams.iter().find(|team| team.id == team_id).cloned() else {
            continue;
        };
        settle_one_club(game, &team, undecided, books);
    }
}

/// One player at a time, counting afresh who stays: a player goes when his place is filled without
/// him, or in the step that signs his replacement.
fn settle_one_club(
    game: &mut Game,
    team: &Team,
    mut undecided: Vec<usize>,
    books: &mut PlanningBooks,
) {
    while !undecided.is_empty() {
        let club = books.clubs().club(&team.id);
        let seniors = senior_counts_among(game, &team.id, club);
        order_renewals(game, &team.id, club, seniors, &mut undecided);
        let player = &game.players[undecided[0]];
        let group = player.position.to_group_position();
        if !has_an_open_place(game, team, &group, books.clubs())
            && !is_needed_for_the_floor(game, team, player, books.clubs())
        {
            undecided.remove(0);
        } else if sign_for_the_minimum(game, team, &group, books).is_some()
            && let Some(weakest) = weakest_of(game, &group, &undecided)
        {
            let is_spared = can_do_without(game, team, weakest, &undecided, books.clubs());
            undecided.retain(|&index| index != weakest);
            if !is_spared {
                keep(game, team, weakest, books.clubs());
            }
        } else {
            let kept = undecided.remove(0);
            keep(game, team, kept, books.clubs());
        }
    }
}

fn is_needed_for_the_floor(game: &Game, team: &Team, player: &Player, books: &ClubBooks) -> bool {
    StayingSeniors::of(game, &team.id, books.club(&team.id)).club_needs_him(&team.id, player)
}

/// Where the lowest rated of `undecided` in `group` stands; of equal ones, the later id.
fn weakest_of(game: &Game, group: &Position, undecided: &[usize]) -> Option<usize> {
    undecided
        .iter()
        .copied()
        .filter(|&index| game.players[index].position.to_group_position() == *group)
        .min_by(|&left, &right| {
            let (left, right) = (&game.players[left], &game.players[right]);
            left.ovr
                .cmp(&right.ovr)
                .then_with(|| right.id.cmp(&left.id))
        })
}

/// Whether `team` keeps its squad minimum without the player at `leaver`, if the rest of `undecided`
/// stay. It may not although somebody has just signed: a borrowed player leaves a place too when his
/// loan ends, and the new man has filled that one. So only a loan that lasts as long as a renewal is
/// planned ahead counts.
fn can_do_without(
    game: &Game,
    team: &Team,
    leaver: usize,
    undecided: &[usize],
    books: &ClubBooks,
) -> bool {
    let today = game.clock.today();
    let stays = |index: &usize| {
        let player = &game.players[*index];
        let day = if player.active_loan.is_some() {
            today.add_days(RENEWAL_HORIZON_DAYS)
        } else {
            last_day_before_the_next_review(today)
        };
        undecided.contains(index) || stays_past(player, day)
    };
    let may_stay: Vec<usize> = books.club(&team.id).iter().copied().filter(stays).collect();
    let seniors = senior_counts_among(game, &team.id, &may_stay);
    !club_needs_him_given(seniors, &team.id, &game.players[leaver])
}

/// Keeps a player nobody replaces: for what he asks where the squad minimum needs him, and otherwise
/// for no more than he has now.
fn keep(game: &mut Game, team: &Team, index: usize, books: &ClubBooks) {
    let player = &game.players[index];
    let ask = renewal_ask(player, team, game.clock.today());
    let wage = if is_needed_for_the_floor(game, team, player, books) {
        Some(ask)
    } else {
        no_more_than_today(player, ask)
    };
    if let Some(wage) = wage {
        give_a_new_contract(game, team, index, wage);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai_contracts::apply_ai_contract_decisions;
    use crate::squad_floor::squad_shortfall;
    use crate::squad_planning::apply_ai_squad_planning;
    use crate::squad_planning::test_fixtures::{
        add_club_reviewing_with_ai, contract_end, found, free_agent, lend, player, review_day,
        today, waiting_for, world,
    };
    use domain::player::SquadRole;

    /// Given two wanted keepers at their last review and only one replacement,
    /// when the club signs him, then the other incumbent stays.
    #[test]
    fn one_free_keeper_cannot_replace_two_players_in_one_review() {
        let mut game = club_in_debt_short_without_him(6, 365);
        game.players
            .push(player("other", "ai", Position::Goalkeeper, 70, 26, 6));
        game.players
            .iter_mut()
            .find(|p| p.id == "keeper")
            .unwrap()
            .ovr = 70;

        apply_ai_contract_decisions(&mut game, review_day());
        finish_loans_and_contracts(&mut game);

        let keepers = keepers_of(&game, "ai");
        assert_eq!(keepers.len(), 3);
        assert!(keepers.iter().any(|id| id == "free_keeper"));
        assert_eq!(
            keepers
                .iter()
                .filter(|id| matches!(id.as_str(), "keeper" | "other"))
                .count(),
            1
        );
    }

    /// Given two keepers to replace and two willing free agents,
    /// when the club fills both places, then the second signing uses the next player.
    #[test]
    fn two_places_go_to_two_different_free_keepers() {
        let mut game = club_in_debt_short_without_him(6, 365);
        game.players
            .push(player("other", "ai", Position::Goalkeeper, 70, 26, 6));
        game.players
            .iter_mut()
            .find(|p| p.id == "keeper")
            .unwrap()
            .ovr = 70;
        game.players.push(waiting_for(
            365,
            free_agent("second", Position::Goalkeeper, 65),
        ));

        apply_ai_contract_decisions(&mut game, review_day());
        finish_loans_and_contracts(&mut game);

        assert_eq!(
            keepers_of(&game, "ai"),
            ["ai_Goalkeeper0", "free_keeper", "second"]
        );
        assert_eq!(found(&game, "second").wage(), 500);
    }

    /// The club of [`club_in_debt_short_without_him`] with two wanted keepers who have `days_left`,
    /// "keeper" of 80 and "other" of 70, and one free keeper.
    fn two_keepers_and_one_replacement(days_left: i64) -> Game {
        let mut game = club_in_debt_short_without_him(days_left, 365);
        let best = game.players.iter_mut().find(|p| p.id == "keeper");
        best.unwrap().ovr = 80;
        game.players.push(player(
            "other",
            "ai",
            Position::Goalkeeper,
            70,
            26,
            days_left,
        ));
        game
    }

    fn keepers_after_the_last_review(mut game: Game) -> Vec<String> {
        apply_ai_contract_decisions(&mut game, review_day());
        finish_loans_and_contracts(&mut game);
        let mut keepers = keepers_of(&game, "ai");
        keepers.sort();
        keepers
    }

    /// Given two keepers a club in debt can't pay, of 80 and 70, and one replacement for 500,
    /// when it reviews them for the last time, then the better one stays, whoever is listed first.
    #[test]
    fn the_better_of_two_keepers_stays_when_there_is_one_replacement() {
        let game = two_keepers_and_one_replacement(6);
        let mut reversed = game.clone();
        reversed.players.reverse();

        let expected = ["ai_Goalkeeper0", "free_keeper", "keeper"];
        assert_eq!(keepers_after_the_last_review(game), expected);
        assert_eq!(keepers_after_the_last_review(reversed), expected);
    }

    /// Given three keepers a club in debt can't pay, of 80, 70 and 65, no other keeper, and one
    ///       replacement for 500,
    /// when it reviews them for the last time, then the weakest of the three goes.
    #[test]
    fn the_weakest_of_three_keepers_goes_when_there_is_one_replacement() {
        let mut game = two_keepers_and_one_replacement(6);
        game.players.retain(|p| p.id != "ai_Goalkeeper0");
        game.players
            .push(player("weakest", "ai", Position::Goalkeeper, 65, 26, 6));

        assert_eq!(
            keepers_after_the_last_review(game),
            ["free_keeper", "keeper", "other"]
        );
    }

    /// Given the same two keepers with two weeks left,
    /// when the club reviews and plans this week and the next, then it signs the replacement only at
    /// the last review, and the better one stays.
    #[test]
    fn nobody_signs_for_a_keepers_place_while_he_has_another_review() {
        let mut game = two_keepers_and_one_replacement(13);

        play_a_week(&mut game);
        assert_eq!(found(&game, "free_keeper").team_id, None);

        assert_eq!(
            keepers_after_the_last_review(game),
            ["ai_Goalkeeper0", "free_keeper", "keeper"]
        );
    }

    /// Given a club in debt with one keeper who stays, a senior of 60 and an academy player of 80 it
    ///       can't pay, and one replacement for 500,
    /// when it reviews the two for the last time, then the senior goes and the academy player stays.
    #[test]
    fn a_better_academy_keeper_stays_and_the_senior_goes() {
        let mut game = club_in_debt_short_without_him(6, 365);
        let senior = game.players.iter_mut().find(|p| p.id == "keeper");
        senior.unwrap().ovr = 60;
        let mut youngster = player("academy", "ai", Position::Goalkeeper, 80, 18, 6);
        youngster.squad_role = SquadRole::Youth;
        game.players.push(youngster);

        assert_eq!(
            keepers_after_the_last_review(game),
            ["academy", "ai_Goalkeeper0", "free_keeper"]
        );
    }

    /// Given the same two keepers, the weaker of them on 500,
    /// when the club reviews them for the last time, then the better one goes: nobody costs less than
    /// the weaker one.
    #[test]
    fn a_keeper_on_500_does_not_go_instead_of_a_better_one() {
        let mut game = two_keepers_and_one_replacement(6);
        let other = game.players.iter_mut().find(|p| p.id == "other");
        other.unwrap().stage_wage(500);

        assert_eq!(
            keepers_after_the_last_review(game),
            ["ai_Goalkeeper0", "free_keeper", "other"]
        );
    }

    /// Given the same two keepers at a club that has two others on long contracts,
    /// when the replacement takes the one open place, then both go.
    #[test]
    fn neither_keeper_stays_when_the_replacement_takes_the_last_place() {
        let mut game = two_keepers_and_one_replacement(6);
        let mut second = player("second", "ai", Position::Goalkeeper, 60, 26, 1_000);
        second.stage_wage(0);
        game.players.push(second);

        assert_eq!(
            keepers_after_the_last_review(game),
            ["ai_Goalkeeper0", "free_keeper", "second"]
        );
    }

    /// The club's review day with what follows it, and the six days until its next one.
    fn play_a_week(game: &mut Game) {
        apply_ai_contract_decisions(game, review_day());
        crate::contracts::process_contract_expiries(game);
        apply_ai_squad_planning(game, review_day());
        finish_loans_and_contracts(game);
        assert!(squad_shortfall(game, "ai").is_empty());
        game.clock.advance_days(1);
    }

    /// What 110% of the club's wage budget comes to in these tests.
    const CAP: u32 = 110_000;

    /// "ai", whose other players are paid `others_are_paid` in all, with a third keeper rated 50 who
    /// asks 8,000: it wants him, one over the floor in his group, and would not be short without him.
    fn club_with_a_wanted_keeper(others_are_paid: u32, his_wage: u32, days_left: i64) -> Game {
        let mut game = world();
        game.players.retain(|p| p.id != "ai_Goalkeeper2");
        for other in &mut game.players {
            if other.team_id.as_deref() == Some("ai") {
                other.stage_wage(if other.id == "ai_Defender0" {
                    others_are_paid
                } else {
                    0
                });
            }
        }
        let mut keeper = player("keeper", "ai", Position::Goalkeeper, 50, 27, days_left);
        keeper.stage_wage(his_wage);
        game.players.push(keeper);
        game.teams[1].wage_budget = 100_000;
        game
    }

    fn wage_after_the_review(game: &mut Game) -> Option<u32> {
        let before = contract_end(game, "keeper");
        apply_ai_contract_decisions(game, review_day());
        let keeper = game.players.iter().find(|p| p.id == "keeper").unwrap();
        (contract_end(game, "keeper") > before).then(|| keeper.wage())
    }

    /// Given a wanted keeper asking 8,000, a club with room for 5,000 within its cap, and 6 days left
    ///       on his contract
    /// When the club reviews its contracts
    /// Then he renews at 5,000. With 7 days left there is one more review, and nothing happens yet
    #[test]
    fn a_wanted_player_stays_for_what_the_club_can_pay() {
        let with_days_left = |days| club_with_a_wanted_keeper(CAP - 5_000, 1_000, days);

        assert_eq!(wage_after_the_review(&mut with_days_left(7)), None);
        assert_eq!(wage_after_the_review(&mut with_days_left(6)), Some(5_000));
    }

    /// Given a wanted keeper asking 8,000 and a club with room for 9,000
    /// When it reviews his contract, with 6 days left
    /// Then he is paid what he asks: he settles for less only where the club can't pay it
    #[test]
    fn a_player_the_club_can_pay_gets_what_he_asks() {
        let mut game = club_with_a_wanted_keeper(CAP - 9_000, 1_000, 6);

        assert_eq!(wage_after_the_review(&mut game), Some(8_000));
    }

    /// Given a club past its cap and a wanted keeper on 500 with 6 days left
    /// When it reviews its contracts
    /// Then he renews at 500
    #[test]
    fn a_wanted_player_stays_when_his_wage_does_not_rise() {
        let mut game = club_with_a_wanted_keeper(CAP + 10_000, 500, 6);

        assert_eq!(wage_after_the_review(&mut game), Some(500));
    }

    /// Given a club in debt with room for 5,000 within its budget, and a wanted keeper asking 8,000
    ///       with 6 days left
    /// When it reviews its contracts
    /// Then he renews at 5,000: the room a club out of debt has above its budget is not there
    #[test]
    fn at_a_club_in_debt_he_stays_for_what_fits_its_budget() {
        let mut game = club_with_a_wanted_keeper(95_000, 1_000, 6);
        game.teams[1].finance = -1;

        assert_eq!(wage_after_the_review(&mut game), Some(5_000));
    }

    /// Given a club in debt past its budget and a wanted keeper on 500 with 6 days left
    /// When it reviews its contracts
    /// Then he renews at 500
    #[test]
    fn at_a_club_in_debt_a_player_on_500_stays() {
        let mut game = club_with_a_wanted_keeper(CAP + 10_000, 500, 6);
        game.teams[1].finance = -1;

        assert_eq!(wage_after_the_review(&mut game), Some(500));
    }

    /// The club of [`club_with_a_wanted_keeper`] in debt and past its budget, with one keeper besides
    /// the wanted one, so it would be short without him, and a free keeper of 68 who lost his club
    /// `days_free` ago: after a year he joins for 500, and until then he asks for far more.
    fn club_in_debt_short_without_him(days_left: i64, days_free: i64) -> Game {
        let mut game = club_with_a_wanted_keeper(CAP + 10_000, 1_000, days_left);
        game.players.retain(|p| p.id != "ai_Goalkeeper1");
        game.teams[1].finance = -1;
        let free = free_agent("free_keeper", Position::Goalkeeper, 68);
        game.players.push(waiting_for(days_free, free));
        game
    }

    /// Given a club in debt past its budget with three keepers, one of whom it can't pay, and a free
    ///       keeper who would join for 500
    /// When it reviews its contracts and plans its squad, with 90, 7 and 6 days left
    /// Then he gets no offer on any of them, and the free keeper signs, for 500, only on the last
    #[test]
    fn a_club_in_debt_replaces_a_player_it_cannot_pay_at_his_last_review() {
        let signs_with = |days_left: i64| {
            let mut game = club_with_a_wanted_keeper(CAP + 10_000, 1_000, days_left);
            game.teams[1].finance = -1;
            let free = free_agent("free_keeper", Position::Goalkeeper, 68);
            game.players.push(waiting_for(365, free));
            assert_eq!(wage_after_the_review(&mut game), None, "{days_left}");
            apply_ai_squad_planning(&mut game, review_day());
            let free = found(&game, "free_keeper");
            free.team_id.clone().map(|club| (club, free.wage()))
        };

        assert_eq!(
            [90, 7, 6].map(signs_with),
            [None, None, Some(("ai".to_string(), 500))]
        );
    }

    /// Given a club in debt that would be short without a keeper, and a free keeper a day short of a
    ///       year without a club
    /// When it reviews its contracts, with 90 days left and with 6
    /// Then its own keeper gets no offer yet, and at the last review the 8,000 he asks: nobody would
    ///      take his place for 500
    #[test]
    fn a_club_in_debt_keeps_a_player_nobody_can_replace() {
        assert_eq!(
            [90, 6]
                .map(|days| wage_after_the_review(&mut club_in_debt_short_without_him(days, 364))),
            [None, Some(8_000)]
        );
    }

    /// Given a free keeper who first takes 500 with six days left,
    /// when the last review and planning run, then only the replacement gets a new deal.
    #[test]
    fn the_last_review_signs_the_replacement_instead_of_renewing_both() {
        let mut game = club_in_debt_short_without_him(6, 365);

        assert_eq!(wage_after_the_review(&mut game), None);
        assert_eq!(found(&game, "free_keeper").team_id.as_deref(), Some("ai"));
        apply_ai_squad_planning(&mut game, review_day());
        game.clock.advance_days(6);
        crate::contracts::process_contract_expiries(&mut game);

        assert_eq!(keepers_of(&game, "ai"), ["ai_Goalkeeper0", "free_keeper"]);
        assert_eq!(found(&game, "free_keeper").wage(), 500);
        assert_eq!(crate::finances::calc_wages(&game, "ai"), 120_500);
    }

    /// Given a club in debt with two keepers where it plans for three, and a free keeper,
    /// when its planning signs him for the third place and the contract of one of the two comes to its
    /// last review a week later, then that one stays on his wage: the signing was not for his place.
    #[test]
    fn a_signing_for_another_place_does_not_replace_him() {
        let mut game = club_in_debt_short_without_him(13, 365);
        let keeper = game.players.iter_mut().find(|p| p.id == "keeper");
        keeper.unwrap().ovr = 70;

        play_a_week(&mut game);
        assert_eq!(found(&game, "free_keeper").team_id.as_deref(), Some("ai"));

        assert_eq!(wage_after_the_review(&mut game), Some(1_000));
    }

    /// Given a keeper available for 500 only on expiry day and two loans ending,
    /// when the club reviews before expiry, then it secures permanent cover for 500.
    #[test]
    fn a_free_keeper_can_replace_the_incumbent_on_expiry_day() {
        let mut game = with_borrowed_keepers(70);
        game.clock.advance_days(6);
        let mut free = free_agent("late", Position::Goalkeeper, 68);
        free.free_since = Some(game.clock.today().add_days(-365).to_iso());
        game.players.push(free);

        assert_eq!(wage_after_the_review(&mut game), None);
        assert_eq!(found(&game, "late").team_id.as_deref(), Some("ai"));
        crate::transfers::process_loan_returns(&mut game);
        crate::contracts::process_contract_expiries(&mut game);
        apply_ai_squad_planning(&mut game, review_day());

        assert_eq!(keepers_of(&game, "ai"), ["ai_Goalkeeper0", "late"]);
        assert_eq!(found(&game, "late").wage(), 500);
    }

    /// A club in debt with one keeper who stays and two of 70 it can't pay, "keeper" with one review left
    /// and "later" with two, and one free keeper.
    fn two_keepers_a_week_apart() -> Game {
        let mut game = club_in_debt_short_without_him(6, 365);
        let keeper = game.players.iter_mut().find(|p| p.id == "keeper");
        keeper.unwrap().ovr = 70;
        game.players
            .push(player("later", "ai", Position::Goalkeeper, 70, 26, 13));
        game
    }

    /// Given two keepers a club in debt can't pay, whose contracts end a week apart, and two free
    ///       keepers,
    /// when both weeks are played, then each goes in the week his own replacement signs.
    #[test]
    fn two_keepers_a_week_apart_are_replaced_by_two_signings() {
        let mut game = two_keepers_a_week_apart();
        let second = free_agent("second", Position::Goalkeeper, 65);
        game.players.push(waiting_for(365, second));

        play_a_week(&mut game);
        assert_eq!(
            keepers_of(&game, "ai"),
            ["ai_Goalkeeper0", "free_keeper", "later"]
        );
        play_a_week(&mut game);

        assert_eq!(
            keepers_of(&game, "ai"),
            ["ai_Goalkeeper0", "free_keeper", "second"]
        );
    }

    /// Given the same two keepers and one free keeper, and the first of them retired once he has gone,
    /// when the second comes to his last review, then he stays: the one signing has had its departure.
    #[test]
    fn a_retirement_does_not_make_one_signing_cover_two_departures() {
        let mut game = two_keepers_a_week_apart();

        play_a_week(&mut game);
        let gone = game.players.iter_mut().find(|p| p.id == "keeper").unwrap();
        assert_eq!(gone.team_id, None);
        gone.retired = true;
        let retired_on = game.clock.today().to_iso();
        crate::retirees::archive_retired_players(&mut game, &retired_on, 2026);
        play_a_week(&mut game);

        assert_eq!(
            keepers_of(&game, "ai"),
            ["ai_Goalkeeper0", "free_keeper", "later"]
        );
        assert_eq!(found(&game, "later").wage(), 1_000);
    }

    /// A club in debt past its budget whose only keepers are these, rated under its median and with
    /// `days_left`.
    fn club_whose_keepers_all_leave(ratings: &[(&str, u8)], days_left: i64) -> Game {
        let mut game = club_with_a_wanted_keeper(CAP + 10_000, 1_000, days_left);
        game.teams[1].finance = -1;
        game.players
            .retain(|p| p.team_id.as_deref() != Some("ai") || p.position != Position::Goalkeeper);
        for &(id, ovr) in ratings {
            game.players
                .push(player(id, "ai", Position::Goalkeeper, ovr, 26, days_left));
        }
        game
    }

    /// Given three keepers under the median whose contracts end together in two weeks, and one
    ///       replacement for 500,
    /// when both weeks are played, then only the weakest goes, and the club is never short.
    #[test]
    fn one_replacement_does_not_let_three_keepers_go() {
        let mut game =
            club_whose_keepers_all_leave(&[("best", 52), ("next", 51), ("weakest", 50)], 13);
        let free = free_agent("free_keeper", Position::Goalkeeper, 68);
        game.players.push(waiting_for(365, free));

        play_a_week(&mut game);
        play_a_week(&mut game);

        assert_eq!(keepers_of(&game, "ai"), ["best", "next", "free_keeper"]);
    }

    /// Given four keepers under the median, none of whom the club would miss alone, whose contracts
    ///       end together, and nobody to replace them,
    /// when they come to their last review, then three stay, as many as its planning aims for.
    #[test]
    fn keepers_nobody_would_miss_alone_do_not_all_leave_together() {
        let mut game =
            club_whose_keepers_all_leave(&[("a", 53), ("b", 52), ("c", 51), ("d", 50)], 6);

        play_a_week(&mut game);

        assert_eq!(keepers_of(&game, "ai"), ["a", "b", "c"]);
    }

    /// Given three clubs after the same keeper on their last review,
    /// when their order in the save changes, then the same club signs him.
    #[test]
    fn the_last_review_does_not_favour_the_first_club_in_the_save() {
        let (mut game, _) = three_clubs_and_one_free_keeper(2);
        game.clock.advance_days(7);
        let mut reversed = game.clone();
        reversed.teams.reverse();

        apply_ai_contract_decisions(&mut game, review_day());
        apply_ai_contract_decisions(&mut reversed, review_day());

        let winner = found(&game, "free_keeper").team_id.as_ref().unwrap();
        assert_eq!(
            found(&reversed, "free_keeper").team_id.as_ref(),
            Some(winner)
        );
    }

    /// Given three clubs counting on one free keeper who first accepts 500 today,
    /// when all make their last decision, then the two who miss out renew their own.
    #[test]
    fn clubs_that_miss_the_last_free_keeper_keep_their_own() {
        let (mut game, clubs) = three_clubs_and_one_free_keeper(2);
        game.clock.advance_days(7);
        let free = game
            .players
            .iter_mut()
            .find(|p| p.id == "free_keeper")
            .unwrap();
        free.free_since = Some(game.clock.today().add_days(-365).to_iso());

        apply_ai_contract_decisions(&mut game, review_day());
        let winner = found(&game, "free_keeper").team_id.clone().unwrap();
        assert!(clubs.contains(&winner));
        apply_ai_squad_planning(&mut game, review_day());
        finish_loans_and_contracts(&mut game);

        for club in clubs {
            let own = found(&game, &format!("{club}_own"));
            assert_eq!(own.team_id.is_some(), club != winner);
            assert_eq!(keepers_of(&game, &club).len(), 2);
            assert!(squad_shortfall(&game, &club).is_empty());
        }
    }

    /// Given a club in debt past its budget, wanting a third keeper it would not be short without
    /// When it reviews his contract for the last time
    /// Then he stays for the 1,000 he has: nobody has taken his place
    #[test]
    fn a_club_in_debt_keeps_a_player_whose_place_is_still_open_on_his_wage() {
        let mut game = club_with_a_wanted_keeper(CAP + 10_000, 1_000, 6);
        game.teams[1].finance = -1;

        assert_eq!(wage_after_the_review(&mut game), Some(1_000));
    }

    /// Given a club past its budget with three other keepers, and one of 70 on `wage` it wants to keep
    fn club_with_a_fourth_keeper(finance: i64, wage: u32) -> Game {
        let mut game = club_with_a_wanted_keeper(CAP + 10_000, wage, 6);
        let keeper = game.players.iter_mut().find(|p| p.id == "keeper").unwrap();
        keeper.ovr = 70;
        let mut third = player("third", "ai", Position::Goalkeeper, 60, 26, 1_000);
        third.stage_wage(0);
        game.players.push(third);
        game.teams[1].finance = finance;
        game
    }

    /// Given a club past its budget that wants to keep a fourth keeper, on 1,000, at his last review
    /// When it reviews its contracts
    /// Then out of debt it keeps him for the 1,000, and in debt it lets him go: his place is filled
    #[test]
    fn a_club_in_debt_lets_go_of_a_player_whose_place_is_filled() {
        assert_eq!(
            [0, -1].map(|cash| wage_after_the_review(&mut club_with_a_fourth_keeper(cash, 1_000))),
            [Some(1_000), None]
        );
    }

    /// Given the same club in debt, and the fourth keeper on 500
    /// When it reviews its contracts
    /// Then he stays for 500
    #[test]
    fn a_club_in_debt_keeps_a_player_on_500_whose_place_is_filled() {
        assert_eq!(
            wage_after_the_review(&mut club_with_a_fourth_keeper(-1, 500)),
            Some(500)
        );
    }

    /// Three clubs that review on one day, far in debt and past their budgets, each with `keepers`
    /// keepers, the last of whom has 13 days left, so two reviews. One free keeper would join for 500.
    fn three_clubs_and_one_free_keeper(keepers: usize) -> (Game, Vec<String>) {
        let mut game = world();
        let clubs = vec![
            "ai".to_string(),
            add_club_reviewing_with_ai(&mut game),
            add_club_reviewing_with_ai(&mut game),
        ];
        for club in &clubs {
            for surplus in keepers - 1..3 {
                let id = format!("{club}_Goalkeeper{surplus}");
                game.players.retain(|p| p.id != id);
            }
            let own = player(
                &format!("{club}_own"),
                club,
                Position::Goalkeeper,
                60,
                26,
                13,
            );
            game.players.push(own);
        }
        for team in &mut game.teams[1..] {
            team.finance = -1_000_000_000;
            team.wage_budget = 1_000;
        }
        let free = free_agent("free_keeper", Position::Goalkeeper, 68);
        game.players.push(waiting_for(365, free));
        (game, clubs)
    }

    fn keepers_of(game: &Game, club: &str) -> Vec<String> {
        game.players
            .iter()
            .filter(|p| p.team_id.as_deref() == Some(club))
            .filter(|p| p.position == Position::Goalkeeper)
            .map(|p| p.id.clone())
            .collect()
    }

    /// Given three clubs in debt, each with two keepers, one of them with two weeks left, and one free
    ///       keeper all three count on
    /// When two weeks are played
    /// Then every day ends with every club at the squad floor, no emergency was needed, and one club
    ///      has the free keeper
    #[test]
    fn three_clubs_that_count_on_one_free_keeper_are_never_short() {
        let (mut game, clubs) = three_clubs_and_one_free_keeper(2);

        for _ in 0..14 {
            crate::turn::process_day(&mut game);
            for club in &clubs {
                assert!(squad_shortfall(&game, club).is_empty(), "{club}");
            }
        }

        assert!(game.squad_floor_top_ups.is_empty());
        let signed_by = found(&game, "free_keeper").team_id.as_ref();
        assert!(signed_by.is_some_and(|club| clubs.contains(club)));
    }

    /// Given the same three clubs with a third keeper each, whose contract is the one that ends
    /// When two weeks are played
    /// Then the club that signed the free keeper has let its own go, and the other two have kept theirs
    #[test]
    fn of_three_clubs_only_the_one_that_signs_the_free_keeper_lets_its_own_go() {
        let (mut game, clubs) = three_clubs_and_one_free_keeper(3);

        for _ in 0..14 {
            crate::turn::process_day(&mut game);
        }

        let signed_by = found(&game, "free_keeper").team_id.clone();
        for club in &clubs {
            let third = if signed_by.as_ref() == Some(club) {
                "free_keeper".to_string()
            } else {
                format!("{club}_own")
            };
            let mut expected = vec![
                format!("{club}_Goalkeeper0"),
                format!("{club}_Goalkeeper1"),
                third,
            ];
            let mut keepers = keepers_of(&game, club);
            expected.sort();
            keepers.sort();
            assert_eq!(keepers, expected);
        }
    }

    fn with_borrowed_keepers(rating: u8) -> Game {
        let mut game = club_in_debt_short_without_him(6, 365);
        game.players.retain(|p| p.id != "free_keeper");
        let end = Day::from_ymd(2027, 6, 30).unwrap();
        game.clock
            .advance_days(end.days_since(game.clock.today()) - 6);
        let own = game.players.iter_mut().find(|p| p.id == "keeper").unwrap();
        own.stage_contract_end(Some(end.to_iso()));
        own.ovr = rating;
        for id in ["first", "second"] {
            let mut loan = player(id, "user", Position::Goalkeeper, 60, 26, 1_000);
            crate::squad_planning::test_fixtures::lend(&mut loan, "ai", end);
            game.players.push(loan);
        }
        game
    }

    fn finish_loans_and_contracts(game: &mut Game) {
        game.clock.advance_days(6);
        crate::transfers::process_loan_returns(game);
        crate::contracts::process_contract_expiries(game);
    }

    /// Given two borrowed keepers due back on 30 June and no free keeper,
    /// when the loans and a wanted keeper's deal end together, then he stays off the market.
    #[test]
    fn borrowed_keepers_do_not_take_the_place_of_a_wanted_keeper() {
        let mut game = with_borrowed_keepers(70);
        apply_ai_contract_decisions(&mut game, review_day());
        finish_loans_and_contracts(&mut game);

        assert_eq!(keepers_of(&game, "ai"), ["ai_Goalkeeper0", "keeper"]);
        assert!(squad_shortfall(&game, "ai").is_empty());
    }

    /// Given a below average keeper needed only after two loans end,
    /// when contracts are reviewed, then the club keeps him for depth.
    #[test]
    fn borrowed_keepers_do_not_hide_the_need_for_cover() {
        let mut game = with_borrowed_keepers(50);
        apply_ai_contract_decisions(&mut game, review_day());
        finish_loans_and_contracts(&mut game);

        assert_eq!(found(&game, "keeper").team_id.as_deref(), Some("ai"));
    }

    /// Given a club in debt with one keeper who stays, two borrowed for two more months, and one of its own
    ///       at his last review whom nobody would replace for 500,
    /// when it reviews its contracts, then he stays: without him it would be short once the loans end.
    #[test]
    fn keepers_borrowed_for_two_more_months_do_not_let_a_needed_one_go() {
        let mut game = club_in_debt_short_without_him(6, 364);
        let keeper = game.players.iter_mut().find(|p| p.id == "keeper");
        keeper.unwrap().ovr = 70;
        for id in ["first", "second"] {
            let mut loan = player(id, "user", Position::Goalkeeper, 60, 26, 1_000);
            lend(&mut loan, "ai", today().add_days(60));
            game.players.push(loan);
        }

        assert!(wage_after_the_review(&mut game).is_some());
    }

    /// Given two loans ending this week and a free keeper,
    /// when the club plans, then only the club in debt looks past those loans.
    #[test]
    fn only_a_club_in_debt_plans_to_replace_borrowed_keepers() {
        let mut game = with_borrowed_keepers(70);
        game.players.push(waiting_for(
            365,
            free_agent("free", Position::Goalkeeper, 68),
        ));
        let mut solvent = game.clone();
        solvent.teams[1].finance = 0;
        apply_ai_squad_planning(&mut game, review_day());
        apply_ai_squad_planning(&mut solvent, review_day());

        assert_eq!(found(&game, "free").team_id.as_deref(), Some("ai"));
        assert_eq!(found(&solvent, "free").team_id, None);
    }

    /// Given a club in debt with two keepers, one borrowed until the day the contract of the other ends,
    ///       and a free keeper,
    /// when it reviews its contracts, then its own keeper stays beside the new one, who has taken the
    /// borrowed one's place: with one keeper the club would be short.
    #[test]
    fn a_signing_for_a_borrowed_keepers_place_does_not_let_another_go() {
        let mut game = with_borrowed_keepers(70);
        game.players
            .retain(|p| p.id != "ai_Goalkeeper0" && p.id != "second");
        let free = free_agent("free", Position::Goalkeeper, 68);
        game.players.push(waiting_for(365, free));

        apply_ai_contract_decisions(&mut game, review_day());
        finish_loans_and_contracts(&mut game);

        assert_eq!(keepers_of(&game, "ai"), ["keeper", "free"]);
        assert!(squad_shortfall(&game, "ai").is_empty());
    }

    /// Given a club in debt whose only keeper of its own is at his last review, two keepers borrowed for
    ///       nine more days, and a free keeper,
    /// when it reviews its contracts, then its own keeper stays beside the new one: in nine days the
    /// two borrowed ones are gone.
    #[test]
    fn keepers_borrowed_for_another_week_do_not_let_the_only_other_one_go() {
        let mut game = club_in_debt_short_without_him(6, 365);
        game.players.retain(|p| p.id != "ai_Goalkeeper0");
        for id in ["first", "second"] {
            let mut loan = player(id, "user", Position::Goalkeeper, 60, 26, 1_000);
            lend(&mut loan, "ai", today().add_days(9));
            game.players.push(loan);
        }

        apply_ai_contract_decisions(&mut game, review_day());
        finish_loans_and_contracts(&mut game);

        for id in ["keeper", "free_keeper"] {
            assert_eq!(found(&game, id).team_id.as_deref(), Some("ai"), "{id}");
        }
    }

    /// "ai", in debt, has lent "lent" to a solvent club and can pay his rise, all of which falls on the
    /// borrower. That takes the room the borrower has for its own "star". A third club past its budget
    /// has `cash`, a keeper at his last review and a gap without him. All three review today.
    fn solvent_club_between_two_others(cash: i64) -> Game {
        let mut game = world();
        let solvent = add_club_reviewing_with_ai(&mut game);
        let third = add_club_reviewing_with_ai(&mut game);
        let mut lent = player("lent", "ai", Position::Midfielder, 70, 27, 90);
        lend(&mut lent, &solvent, today().add_days(60));
        let star = player("star", &solvent, Position::Midfielder, 70, 27, 90);
        let own = player("third_keeper", &third, Position::Goalkeeper, 70, 26, 6);
        game.players
            .retain(|p| p.id != format!("{third}_Goalkeeper2"));
        game.players.extend([lent, star, own]);
        let free = free_agent("free_keeper", Position::Goalkeeper, 68);
        game.players.push(waiting_for(365, free));
        game.teams[1].finance = -1;
        game.teams[3].finance = cash;
        game.teams[3].wage_budget = 1_000;
        let star = found(&game, "star");
        let rise = i64::from(renewal_ask(star, &game.teams[2], today()) - star.wage());
        // The limit is 110% of the budget, and the budget is rounded up.
        game.teams[2].wage_budget =
            (crate::finances::calc_wages(&game, &solvent) + rise) * 100 / 110 + 1;
        game
    }

    fn star_is_renewed(game: &mut Game) -> bool {
        let before = contract_end(game, "star");
        apply_ai_contract_decisions(game, review_day());
        contract_end(game, "star") > before
    }

    /// Given a solvent club whose borrowed player gets a rise from his own club, in debt, which reviews
    ///       before it, and a third club that is in debt or not,
    /// when they review on one day, under twenty seeds, then the solvent club has no room for its own
    /// player either way, though it would have if it came first.
    #[test]
    fn clubs_in_debt_do_not_change_a_solvent_clubs_renewals() {
        let mut solvent_first = solvent_club_between_two_others(-1);
        solvent_first.teams.swap(1, 2);
        assert!(star_is_renewed(&mut solvent_first));

        for seed in 0..20 {
            for cash in [-1, 0] {
                let mut game = solvent_club_between_two_others(cash);
                game.seed = seed;
                assert!(!star_is_renewed(&mut game), "seed {seed}, cash {cash}");
                assert!(found(&game, "lent").wage() > 1_000);
                let signed = found(&game, "free_keeper").team_id.is_some();
                assert_eq!(signed, cash < 0);
            }
        }
    }

    /// Given a club past its cap and a keeper of 34 on 500 with 6 days left, whom it neither needs
    ///       nor wants
    /// When it reviews its contracts, and his own runs out
    /// Then he gets no new one and leaves
    #[test]
    fn a_player_his_club_does_not_want_still_leaves() {
        let mut game = club_with_a_wanted_keeper(CAP + 10_000, 500, 6);
        let spare = player("spare", "ai", Position::Goalkeeper, 60, 26, 1_000);
        game.players.push(spare);
        let keeper = game.players.iter_mut().find(|p| p.id == "keeper").unwrap();
        keeper.date_of_birth = "1992-01-01".to_string();

        assert_eq!(wage_after_the_review(&mut game), None);
        game.clock.advance_days(7);
        crate::contracts::process_contract_expiries(&mut game);

        let keeper = game.players.iter().find(|p| p.id == "keeper").unwrap();
        assert_eq!(keeper.team_id, None);
    }

    /// Given a keeper asking 8,000 and clubs with more and more room for him within their cap
    /// When the most each may pay him is worked out
    /// Then it is all of the room, his ask at most, and nothing where 500 does not fit
    #[test]
    fn the_most_a_club_may_pay_is_the_room_under_its_cap() {
        let most = |room: u32| {
            let game = club_with_a_wanted_keeper(CAP - room, 1_000, 6);
            let keeper = game.players.iter().find(|p| p.id == "keeper").unwrap();
            let books = crate::club_books::ClubBooks::of(&game);
            ClubWageFacts::of(&game, &game.teams[1], &books).most_it_may_pay(
                &game.teams[1],
                keeper,
                8_000,
            )
        };

        assert_eq!(
            [499, 500, 501, 7_999, 8_000, 20_000].map(most),
            [
                None,
                Some(500),
                Some(501),
                Some(7_999),
                Some(8_000),
                Some(8_000)
            ]
        );
    }
}
