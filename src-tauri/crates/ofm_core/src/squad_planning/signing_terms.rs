//! What a club pays a free agent it brings into its squad without its manager's say.

use domain::date::Day;
use domain::player::Player;
use domain::team::Team;

use crate::contract_wage_policy::ClubWageFacts;
use crate::contracts::{MINIMUM_DEFAULT_WAGE, expected_wage};
use crate::without_a_club::days_without_a_club;

/// How long a free agent waits before he joins a club that is over its wage budget for the least
/// anyone is paid. A club within its budget still pays him what he asks.
const DAYS_TO_THE_MINIMUM_WAGE: i64 = 365;

/// The wage `player` takes from `team`, before the board is asked, or None when the club may not
/// offer him enough: over its wage budget it signs only for the least anyone is paid.
pub(super) fn wage_he_takes(
    club: &ClubWageFacts,
    team: &Team,
    player: &Player,
    today: Day,
) -> Option<u32> {
    let least = MINIMUM_DEFAULT_WAGE as u32;
    let ask = expected_wage(player, team, today);
    if !club.over_budget(team) || ask <= least {
        return Some(ask);
    }
    (days_without_a_club(player, today) >= DAYS_TO_THE_MINIMUM_WAGE).then_some(least)
}

/// The wage `player` joins `team` for, or None when he and the board cannot both agree to one.
pub(super) fn wage_to_join(
    club: &ClubWageFacts,
    team: &Team,
    player: &Player,
    today: Day,
) -> Option<u32> {
    wage_he_takes(club, team, player, today)
        .filter(|&wage| club.verdict(team, player, wage).permits())
}

/// What a club that would be below the squad floor without `player` pays him: what he asks, however
/// large its bill. None for a club that would not.
pub(super) fn wage_for_the_floor(
    club: &ClubWageFacts,
    team: &Team,
    player: &Player,
    today: Day,
) -> Option<u32> {
    club.needs_him_for_the_floor(team, player)
        .then(|| expected_wage(player, team, today))
}

#[cfg(test)]
mod tests {
    use crate::game::Game;
    use crate::squad_planning::apply_ai_squad_planning;
    use crate::squad_planning::test_fixtures::{found, free_agent, review_day, waiting_for, world};
    use domain::player::Position;

    /// "ai" with `keepers` senior keepers and a bill of 104% of its wage budget, well under the 110%
    /// the board stops at, and one keeper of 74 who has just lost his club.
    fn club_over_its_budget(keepers: usize) -> Game {
        let mut game = world();
        for surplus in keepers..3 {
            let id = format!("ai_Goalkeeper{surplus}");
            game.players.retain(|p| p.id != id);
        }
        let paid = game.players.iter_mut().find(|p| p.id == "ai_Defender0");
        paid.unwrap().stage_wage(10_000_000);
        let bill = crate::finances::calc_wages(&game, "ai");
        game.teams[1].wage_budget = bill * 100 / 104;
        let keeper = free_agent("asks_much", Position::Goalkeeper, 74);
        game.players.push(waiting_for(0, keeper));
        game
    }

    /// Given a club at 104% of its wage budget with a gap in goal, a free keeper of 74 asking for far
    ///       more than the minimum, and one of 68 without a club for a year
    /// When it plans its squad
    /// Then it signs the second, for 500
    #[test]
    fn a_club_over_its_budget_signs_only_for_500() {
        let mut game = club_over_its_budget(2);
        let keeper = free_agent("waited_a_year", Position::Goalkeeper, 68);
        game.players.push(waiting_for(365, keeper));

        apply_ai_squad_planning(&mut game, review_day());

        assert_eq!(found(&game, "asks_much").team_id, None);
        let signed = found(&game, "waited_a_year");
        assert_eq!(signed.team_id.as_deref(), Some("ai"));
        assert_eq!(signed.wage(), 500);
    }

    /// Given the same club, and a keeper of 68 a day short of a year without a club
    /// When it plans its squad
    /// Then the gap stays open: neither man takes the minimum, and the club is at the floor
    #[test]
    fn a_free_agent_holds_out_for_a_year_against_a_club_over_its_budget() {
        let mut game = club_over_its_budget(2);
        let keeper = free_agent("waited_364_days", Position::Goalkeeper, 68);
        game.players.push(waiting_for(364, keeper));

        apply_ai_squad_planning(&mut game, review_day());

        assert_eq!(found(&game, "asks_much").team_id, None);
        assert_eq!(found(&game, "waited_364_days").team_id, None);
    }

    /// Given a club within its budget and a keeper of 68 without a club for a year
    /// When it signs him
    /// Then it pays what he asks: he takes less only where the club has no more
    #[test]
    fn a_club_within_its_budget_pays_the_man_who_waited_what_he_asks() {
        let mut game = world();
        game.players.retain(|p| p.id != "ai_Goalkeeper2");
        let keeper = free_agent("waited_a_year", Position::Goalkeeper, 68);
        game.players.push(waiting_for(365, keeper));

        apply_ai_squad_planning(&mut game, review_day());

        let signed = found(&game, "waited_a_year");
        assert_eq!(signed.team_id.as_deref(), Some("ai"));
        assert!(signed.wage() > 10_000, "{}", signed.wage());
    }

    /// Given a club over its budget and under the squad floor in goal, with no youngster and only the
    ///       keeper of 74 to be had
    /// When its squad is repaired
    /// Then it signs him at what he asks
    #[test]
    fn the_squad_floor_comes_first() {
        let mut game = club_over_its_budget(1);
        let ask = crate::contracts::expected_wage(
            found(&game, "asks_much"),
            &game.teams[1],
            game.clock.today(),
        );

        crate::squad_floor::restore_minimum_squad(&mut game, "ai");

        let signed = found(&game, "asks_much");
        assert_eq!(signed.team_id.as_deref(), Some("ai"));
        assert!(ask > 10_000);
        assert_eq!(signed.wage(), ask);
    }
}
