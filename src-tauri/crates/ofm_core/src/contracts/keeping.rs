//! What a player settles for when the club that wants to keep him may not pay what he asks.

use domain::date::Day;
use domain::player::Player;
use domain::team::Team;

use super::{MINIMUM_DEFAULT_WAGE, RENEWAL_HORIZON_DAYS, remaining_contract_days};
use crate::club_books::ClubBooks;
use crate::contract_wage_policy::ClubWageFacts;
use crate::game::Game;
use crate::squad_planning::{has_an_open_place, someone_joins_for_the_minimum};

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
    if remaining_contract_days(player, current_date) > DAYS_LEFT_AT_THE_LAST_REVIEW {
        return None;
    }
    facts
        .most_it_may_pay(team, player, ask)
        .or_else(|| no_more_than_today(player, ask))
}

/// The wage `team`, a computer club in debt, renews `player` for, who asks for `ask`. None when it
/// waits for its next review, or lets him go.
///
/// Where his ask does not fit, the club looks for somebody to take his place before it goes past its
/// limit for him. Its squad planning signs that man the same day, months before this contract ends,
/// so until the last review nothing is lost by waiting: if another club got there first, the next
/// review finds nobody and he is kept under the rules of every club. At the last review only a place
/// that has been filled counts. Several clubs may have had their eye on one free agent, and the ones
/// that did not get him keep their own.
pub(crate) fn wage_at_a_club_in_debt(
    game: &Game,
    facts: &ClubWageFacts,
    team: &Team,
    player: &Player,
    ask: u32,
    books: &ClubBooks,
) -> Option<u32> {
    if facts.allows(team, player, ask) {
        return Some(ask);
    }
    let group = player.position.to_group_position();
    let is_last_review =
        remaining_contract_days(player, game.clock.today()) <= DAYS_LEFT_AT_THE_LAST_REVIEW;
    if is_last_review && let Some(most) = facts.most_it_may_pay(team, player, ask) {
        return Some(most);
    }
    let no_more = no_more_than_today(player, ask);
    if !has_an_open_place(game, team, &group, books) {
        return no_more.filter(|&wage| is_last_review && facts.allows(team, player, wage));
    }
    if !is_last_review && someone_joins_for_the_minimum(game, team, &group, books) {
        return None;
    }
    if facts.needs_him_for_the_floor(team, player) {
        return Some(ask);
    }
    no_more.filter(|_| is_last_review)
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

    /// Given the same club at its last review, and a free keeper who would join for 500 but has not
    ///       been signed
    /// When it reviews its contracts
    /// Then its own keeper renews: another club may sign the free one first today
    #[test]
    fn at_the_last_review_a_free_agent_still_to_be_signed_does_not_count() {
        let mut game = club_in_debt_short_without_him(6, 365);

        assert_eq!(wage_after_the_review(&mut game), Some(8_000));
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
