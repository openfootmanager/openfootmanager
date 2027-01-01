//! What a player settles for when the club that wants to keep him may not pay what he asks.

use domain::date::Day;
use domain::player::Player;
use domain::team::Team;

use super::{MINIMUM_DEFAULT_WAGE, remaining_contract_days};
use crate::contract_wage_policy::ClubWageFacts;

/// A computer club reviews its contracts once a week, so with this many days left there is no
/// review to come: he takes less, or he goes.
const DAYS_LEFT_AT_THE_LAST_REVIEW: i64 = 6;

/// The wage a player who asks for `ask`, more than the board allows `team`, stays for: the most that
/// keeps the club's bill within its limit or, where nothing does, a wage no higher than he has now if
/// the board lets a club past its limit pay that. None before the club's last review of his contract, and when neither is open to it.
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
    facts.most_it_may_pay(team, player, ask).or_else(|| {
        let no_higher = ask.min(player.wage());
        (u64::from(no_higher) >= MINIMUM_DEFAULT_WAGE && facts.allows(team, player, no_higher))
            .then_some(no_higher)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai_contracts::apply_ai_contract_decisions;
    use crate::game::Game;
    use crate::squad_planning::test_fixtures::{contract_end, player, review_day, world};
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
