//! What a player settles for when the club that wants to keep him may not pay what he asks, and when
//! a club in debt lets him go because somebody cheaper takes his place.

use std::collections::VecDeque;

use domain::date::Day;
use domain::player::Player;
use domain::team::Team;

use super::{MINIMUM_DEFAULT_WAGE, RENEWAL_HORIZON_DAYS, remaining_contract_days, renewal_ask};
use crate::club_books::ClubBooks;
use crate::contract_wage_policy::ClubWageFacts;
use crate::game::Game;
use crate::squad_planning::{PlanningBooks, has_an_open_place, minimum_signings, sign};

/// A computer club reviews its contracts once a week, so with this many days left there is no
/// review to come: he takes less, or he goes.
const DAYS_LEFT_AT_THE_LAST_REVIEW: i64 = 6;

/// Whether the contract of `player` is running down and his club will look at it again in another
/// week.
pub(crate) fn has_another_review_to_come(player: &Player, current_date: Day) -> bool {
    let days_left = remaining_contract_days(player, current_date);
    days_left > DAYS_LEFT_AT_THE_LAST_REVIEW && days_left <= RENEWAL_HORIZON_DAYS
}

/// The wage a player who asks for `ask`, more than the board allows `team`, stays for: the most that
/// keeps the club's bill within its limit or, at a club past it, a wage no higher than he has now.
/// None before the club's last review of his contract, and when neither is open to it.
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
    facts
        .most_it_may_pay(team, player, ask)
        .or_else(|| no_more_than_today(player, ask))
}

/// A minimum signing can cover only one departure in this review.
#[derive(Default)]
pub(crate) struct Replacements {
    claimed: Vec<usize>,
    by_group: [Option<VecDeque<usize>>; 4],
}

impl Replacements {
    // Nobody enters the pool during one club's review. Only our own signings leave it.
    fn candidates_for(
        &mut self,
        group: &domain::player::Position,
        search: impl FnOnce() -> Vec<usize>,
    ) -> &mut VecDeque<usize> {
        self.by_group[crate::squad_floor::group_index(group)].get_or_insert_with(|| search().into())
    }

    // A signing can restore the floor while leaving the planning margin open.
    fn already_signed(
        &mut self,
        game: &Game,
        team: &Team,
        player: &Player,
        books: &PlanningBooks,
    ) -> bool {
        let today = game.clock.today();
        let first_review =
            today.add_days(remaining_contract_days(player, today) - RENEWAL_HORIZON_DAYS);
        let group = player.position.to_group_position();
        let mut arrivals = Vec::new();
        for (index, other) in books.clubs().registered(&game.players, &team.id) {
            if other.active_loan.is_none()
                && other.squad_role == domain::player::SquadRole::Senior
                && other.position.to_group_position() == group
                && other.current_contract().is_some_and(|deal| {
                    deal.source == domain::contract_ledger::ContractSource::FreeAgent
                        && u64::from(deal.weekly_wage) == MINIMUM_DEFAULT_WAGE
                })
                && let Some(start) = other.contract_start().and_then(super::parse_contract_date)
                && start >= first_review
                && !self.claimed.contains(&index)
                && crate::squad_floor::stays_past(other, today.add_days(RENEWAL_HORIZON_DAYS))
            {
                arrivals.push((start, index));
            }
        }
        if arrivals.is_empty() {
            return false;
        }
        // Match older signings to departures first. A later arrival cannot have
        // spared the club an earlier renewal.
        arrivals.sort_unstable();
        let mut departures = books
            .recent_expiries(game, &team.id, &group)
            .iter()
            .copied();
        for (start, index) in arrivals {
            if !departures.any(|day| day >= start) {
                self.claimed.push(index);
                return true;
            }
        }
        false
    }
}

/// What a club in debt does about a player it wants to keep.
pub(crate) enum AnswerInDebt {
    Pays(u32),
    /// Somebody on the minimum has taken his place: he goes when his contract ends.
    Replaced,
    /// No offer this week, and none at all if this was the last review of his contract.
    OffersNothing,
}

/// Earlier reviews can wait for planning. At the last one a rival could still sign the
/// replacement before planning, so the club must secure him before passing up a renewal.
pub(crate) fn answer_of_a_club_in_debt(
    game: &mut Game,
    cached: &mut Option<ClubWageFacts>,
    team: &Team,
    player_index: usize,
    ask: u32,
    books: &mut PlanningBooks,
    replacements: &mut Replacements,
) -> AnswerInDebt {
    let today = game.clock.today();
    let facts = cached.get_or_insert_with(|| ClubWageFacts::of(game, team, books.clubs()));
    let player = &game.players[player_index];
    if let Some(wage) = wage_within_the_limit(facts, team, player, ask, today) {
        return AnswerInDebt::Pays(wage);
    }
    let group = player.position.to_group_position();
    if !has_an_open_place(game, team, &group, books.clubs()) {
        return AnswerInDebt::OffersNothing;
    }
    let is_last_review = is_at_his_last_review(player, today);
    let needed = facts.needs_him_for_the_floor(team, player);
    let no_more = no_more_than_today(player, ask);
    if is_last_review && !needed && replacements.already_signed(game, team, player, books) {
        return AnswerInDebt::Replaced;
    }
    let candidates = replacements.candidates_for(&group, || {
        minimum_signings(game, team, &group, books.clubs())
    });
    if !is_last_review && !candidates.is_empty() {
        return AnswerInDebt::OffersNothing;
    }
    while let Some(index) = candidates.pop_front() {
        if sign(game, team, index, MINIMUM_DEFAULT_WAGE as u32, books).is_some() {
            replacements.claimed.push(index);
            *cached = None;
            return AnswerInDebt::Replaced;
        }
    }
    let wage = if needed {
        Some(ask)
    } else {
        no_more.filter(|_| is_last_review)
    };
    wage.map_or(AnswerInDebt::OffersNothing, AnswerInDebt::Pays)
}

/// The wage a player who asks for `ask` stays for with no exception to the club's limit: his ask,
/// or at the last review the most that fits.
fn wage_within_the_limit(
    facts: &ClubWageFacts,
    team: &Team,
    player: &Player,
    ask: u32,
    today: Day,
) -> Option<u32> {
    if facts.allows(team, player, ask) {
        return Some(ask);
    }
    if !is_at_his_last_review(player, today) {
        return None;
    }
    facts.most_it_may_pay(team, player, ask).or_else(|| {
        no_more_than_today(player, ask).filter(|&wage| facts.allows(team, player, wage))
    })
}

fn is_at_his_last_review(player: &Player, today: Day) -> bool {
    remaining_contract_days(player, today) <= DAYS_LEFT_AT_THE_LAST_REVIEW
}

/// Where in `waiting` the player stands who goes instead of `replaced`, who is then asked about again.
/// The better players are reviewed first, so the one replacement a club finds would otherwise cost it
/// the better of two and leave it the other. None when nobody waiting plays in his group, is at his
/// last review and asks for more than fits.
pub(crate) fn who_goes_instead(
    game: &Game,
    cached: &mut Option<ClubWageFacts>,
    team: &Team,
    replaced: usize,
    waiting: &[usize],
    books: &ClubBooks,
) -> Option<usize> {
    let group = game.players[replaced].position.to_group_position();
    let today = game.clock.today();
    let facts = cached.get_or_insert_with(|| ClubWageFacts::of(game, team, books));
    waiting.iter().rposition(|&index| {
        let player = &game.players[index];
        let ask = renewal_ask(player, team, today);
        player.position.to_group_position() == group
            && is_at_his_last_review(player, today)
            && wage_within_the_limit(facts, team, player, ask, today).is_none()
    })
}

/// What `player` asks, or what he has now if that is less. None where that is less than anyone is paid.
fn no_more_than_today(player: &Player, ask: u32) -> Option<u32> {
    let no_more = ask.min(player.wage());
    (u64::from(no_more) >= MINIMUM_DEFAULT_WAGE).then_some(no_more)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai_contracts::apply_ai_contract_decisions;
    use crate::squad_floor::squad_shortfall;
    use crate::squad_planning::apply_ai_squad_planning;
    use crate::squad_planning::test_fixtures::{
        add_club_reviewing_with_ai, contract_end, found, free_agent, player, review_day,
        waiting_for, world,
    };
    use domain::player::Position;

    /// Given two searches for keepers with nobody available,
    /// when a defender is also needed, then each group is searched just once.
    #[test]
    fn an_empty_search_is_reused_only_for_its_own_group() {
        let mut replacements = Replacements::default();
        let mut searches = 0;
        for group in [
            Position::Goalkeeper,
            Position::Defender,
            Position::Goalkeeper,
        ] {
            let candidates = replacements.candidates_for(&group, || {
                searches += 1;
                Vec::new()
            });
            assert!(candidates.is_empty());
        }
        assert_eq!(searches, 2);
    }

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

    /// Given the same two keepers, and the replacement signed by the planning of the week before,
    /// when the club reviews them for the last time, then the better one stays.
    #[test]
    fn the_better_of_two_keepers_stays_when_the_replacement_came_last_week() {
        let mut game = two_keepers_and_one_replacement(13);
        apply_ai_contract_decisions(&mut game, review_day());
        apply_ai_squad_planning(&mut game, review_day());
        assert_eq!(found(&game, "free_keeper").team_id.as_deref(), Some("ai"));
        game.clock.advance_days(7);

        assert_eq!(
            keepers_after_the_last_review(game),
            ["ai_Goalkeeper0", "free_keeper", "keeper"]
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

    /// Given a club in debt past its budget, a keeper it would be short without, with 90 days left,
    ///       and a free keeper who would join for 500
    /// When it reviews its contracts and then plans its squad
    /// Then he gets no new contract and the free keeper signs for 500. Out of debt it pays him the
    ///      8,000 he asks
    #[test]
    fn a_club_in_debt_replaces_a_player_it_cannot_pay() {
        let mut game = club_in_debt_short_without_him(90, 365);
        let mut out_of_debt = game.clone();
        out_of_debt.teams[1].finance = 0;

        assert_eq!(wage_after_the_review(&mut out_of_debt), Some(8_000));
        assert_eq!(wage_after_the_review(&mut game), None);
        apply_ai_squad_planning(&mut game, review_day());

        let signed = found(&game, "free_keeper");
        assert_eq!(signed.team_id.as_deref(), Some("ai"));
        assert_eq!(signed.wage(), 500);
    }

    /// Given the same club, and a free keeper a day short of a year without a club
    /// When it reviews its contracts
    /// Then its own keeper renews at the 8,000 he asks: nobody would take his place for 500
    #[test]
    fn a_club_in_debt_keeps_a_player_nobody_can_replace() {
        let mut game = club_in_debt_short_without_him(90, 364);

        assert_eq!(wage_after_the_review(&mut game), Some(8_000));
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

    /// Given a minimum signing at the previous review that restored the floor,
    /// when the last review finds room for a third keeper, then the old deal still ends.
    #[test]
    fn a_replacement_signed_last_week_still_counts() {
        let mut game = club_in_debt_short_without_him(13, 365);
        game.players
            .iter_mut()
            .find(|p| p.id == "keeper")
            .unwrap()
            .ovr = 70;
        assert_eq!(wage_after_the_review(&mut game), None);
        apply_ai_squad_planning(&mut game, review_day());
        assert_eq!(found(&game, "free_keeper").team_id.as_deref(), Some("ai"));
        game.clock.advance_days(7);

        assert_eq!(wage_after_the_review(&mut game), None);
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

    /// Given two wanted keepers expiring a week apart and one free keeper,
    /// when the first leaves and the second comes up for review, then only one leaves.
    #[test]
    fn a_signing_that_covered_an_earlier_expiry_is_not_used_twice() {
        let mut game = club_in_debt_short_without_him(6, 365);
        game.players
            .iter_mut()
            .find(|p| p.id == "keeper")
            .unwrap()
            .ovr = 70;
        game.players
            .push(player("later", "ai", Position::Goalkeeper, 70, 26, 13));

        apply_ai_contract_decisions(&mut game, review_day());
        finish_loans_and_contracts(&mut game);
        assert_eq!(found(&game, "keeper").team_id, None);
        assert_eq!(found(&game, "free_keeper").team_id.as_deref(), Some("ai"));
        game.clock.advance_days(1);
        apply_ai_contract_decisions(&mut game, review_day());
        finish_loans_and_contracts(&mut game);

        assert_eq!(found(&game, "later").team_id.as_deref(), Some("ai"));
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

    /// Given two loans ending inside the planning period and a free keeper,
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
