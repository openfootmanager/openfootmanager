//! Who takes an open place in a club's senior squad: one of its own youngsters, a free agent, or, at
//! a lower club, a youngster another club is about to let go.

use domain::date::Day;
use domain::player::{Player, Position, SquadRole};
use domain::team::Team;

use super::planning_books::PlanningBooks;
use super::signing_terms::{minimum_he_joins_for, wage_for_the_floor, wage_to_join};
use super::{is_a_lower_club, seniors_in};
use crate::club_books::ClubBooks;
use crate::contract_wage_policy::{ClubWageFacts, is_a_computer_club_in_debt};
use crate::contracts::ContractReleaseReason;
use crate::game::Game;
use crate::leaving_the_game::{has_outgrown_the_academy, moves_up_by_himself};
use crate::squad_floor::{MIN_SENIOR_PLAYERS, Shortage, group_floor};

/// A computer club promotes and signs nobody younger, unless it would otherwise be under the squad
/// floor.
const YOUNGEST_FOR_A_PLACE: i32 = 16;

/// How one player came into a club's senior squad.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum BroughtIn {
    Promoted(String),
    Signed(String),
}

/// Bring one senior of `group` into `team`'s squad from where the rules allow,
/// or `None` when nowhere has anyone.
///
/// A computer club compares its best youngster with the best man who joins for
/// what it may pay ([`wage_to_join`]), and gives the place to the youngster
/// unless the other is better now and no less promising. When neither is there,
/// a club below the floor promotes a youngster who is too young, then pays the
/// best man there is what he asks ([`wage_for_the_floor`]), and last of all
/// signs a free agent who is too young. A club in debt pays nobody what he asks before the week it
/// would be short in.
///
/// The user's club comes here only in an emergency. Who is worth a place is its
/// manager's call, so its own academy comes first, whatever the ages. The shared
/// source for the emergency top-up and an AI club's ordinary squad planning.
///
/// Whoever signs is found again in `books`, so they are right for the next place and the next club.
pub(crate) fn bring_in_one(
    game: &mut Game,
    team: &Team,
    group: &Position,
    books: &mut PlanningBooks,
) -> Option<BroughtIn> {
    let is_users_club = is_users_club(game, team);
    let youngest = if is_users_club {
        0
    } else {
        YOUNGEST_FOR_A_PLACE
    };
    let candidates = who_can_be_signed(game, team, group, youngest, books);
    if let Some(youngster) = best_academy_player(game, &team.id, group, youngest, books)
        && (is_users_club || !someone_better_joins(game, team, youngster, &candidates, books))
    {
        return Some(promote(game, youngster));
    }
    if let Some(signed) = sign_the_first_at(game, team, &candidates, wage_to_join, books) {
        return Some(signed);
    }
    let is_short = is_below_the_floor(game, &team.id, group, books);
    if is_short && let Some(youngster) = best_academy_player(game, &team.id, group, 0, books) {
        return Some(promote(game, youngster));
    }
    if !is_short && can_wait_for_its_next_review(game, team, group, books) {
        return None;
    }
    if let Some(signed) = sign_the_first_at(game, team, &candidates, wage_for_the_floor, books) {
        return Some(signed);
    }
    if !is_short {
        return None;
    }
    let of_any_age = who_can_be_signed(game, team, group, 0, books);
    sign_the_first_at(game, team, &of_any_age, wage_to_join, books)
        .or_else(|| sign_the_first_at(game, team, &of_any_age, wage_for_the_floor, books))
}

fn is_users_club(game: &Game, team: &Team) -> bool {
    game.manager.team_id.as_deref() == Some(team.id.as_str())
}

fn is_below_the_floor(game: &Game, team_id: &str, group: &Position, books: &PlanningBooks) -> bool {
    crate::squad_floor::squad_shortfall_among(game, team_id, books.clubs().club(team_id))
        .iter()
        .any(|(shortage, _)| match shortage {
            Shortage::Group(short_of) => short_of == group,
            Shortage::Seniors => true,
        })
}

/// Whether `team` is in debt and keeps its squad minimum until its next review. Until then it may
/// still keep a man of its own, who costs it no more than a stranger at what the stranger asks.
fn can_wait_for_its_next_review(
    game: &Game,
    team: &Team,
    group: &Position,
    books: &PlanningBooks,
) -> bool {
    let reviewed_until = books.reviewed_until(game, &team.id);
    let seniors = |group| seniors_in(game, team, books.clubs(), group, reviewed_until);
    is_a_computer_club_in_debt(game, team)
        && seniors(Some(group)) >= group_floor(group)
        && seniors(None) >= MIN_SENIOR_PLAYERS
}

fn promote(game: &mut Game, index: usize) -> BroughtIn {
    let player = &mut game.players[index];
    player.squad_role = SquadRole::Senior;
    BroughtIn::Promoted(player.id.clone())
}

/// Whether the first of `candidates` to join takes the place from `youngster`: he is rated higher,
/// and the youngster has no more potential than he has.
fn someone_better_joins(
    game: &Game,
    team: &Team,
    youngster: usize,
    candidates: &[usize],
    books: &PlanningBooks,
) -> bool {
    let today = game.clock.today();
    let club = ClubWageFacts::of(game, team, books.clubs());
    let youngster = &game.players[youngster];
    candidates
        .iter()
        .map(|&index| &game.players[index])
        .find(|candidate| wage_to_join(&club, team, candidate, today).is_some())
        .is_some_and(|candidate| {
            candidate.ovr > youngster.ovr && candidate.potential >= youngster.potential
        })
}

/// Signs the first of `candidates` who has a wage under `terms`, for that wage.
fn sign_the_first_at(
    game: &mut Game,
    team: &Team,
    candidates: &[usize],
    terms: fn(&ClubWageFacts, &Team, &Player, Day) -> Option<u32>,
    books: &mut PlanningBooks,
) -> Option<BroughtIn> {
    let today = game.clock.today();
    // A club past its cap is refused every free agent in the pool: its bill and who stays are
    // found once, and again only if a signing that failed may have changed them.
    let mut club = ClubWageFacts::of(game, team, books.clubs());
    for &index in candidates {
        let Some(wage) = terms(&club, team, &game.players[index], today) else {
            continue;
        };
        if let Some(signed) = sign(game, team, index, wage, books) {
            return Some(signed);
        }
        club = ClubWageFacts::of(game, team, books.clubs());
    }
    None
}

/// Signs `game.players[index]` as a senior. A youngster still at another club leaves it for nothing
/// first, and has left it even if the signing then fails.
pub(super) fn sign(
    game: &mut Game,
    team: &Team,
    index: usize,
    wage: u32,
    books: &mut PlanningBooks,
) -> Option<BroughtIn> {
    let today = game.clock.today();
    let years = crate::contracts::squad_signing_years(
        &game.players[index],
        today,
        is_users_club(game, team),
    )?;
    if game.players[index].team_id.is_some() {
        crate::contracts::release_player_contract(
            game,
            index,
            ContractReleaseReason::ManagerTermination { severance_cost: 0 },
        );
    }
    let shirts_worn = books
        .clubs()
        .registered(&game.players, &team.id)
        .filter_map(|(_, player)| player.jersey_number);
    let shirt = crate::roster::jersey_among(shirts_worn, game.players[index].jersey_number);
    let signed = crate::contracts::sign_free_agent(game, index, team, wage, years, today, shirt);
    books.find_again(&game.players, index);
    let player = &mut game.players[index];
    if let Err(error) = signed {
        log::error!(
            "[squad_planning] could not sign {} for {}: {error}",
            player.id,
            team.id
        );
        return None;
    }
    player.squad_role = SquadRole::Senior;
    Some(BroughtIn::Signed(player.id.clone()))
}

/// Whether [`bring_in_one`] would find a player of `group` to try for `team`, whatever the board says
/// of his wage.
pub(crate) fn has_someone_to_bring_in(
    game: &Game,
    team: &Team,
    group: &Position,
    books: &PlanningBooks,
) -> bool {
    best_academy_player(game, &team.id, group, 0, books).is_some()
        || !who_can_be_signed(game, team, group, 0, books).is_empty()
}

/// Signs the best free agent of `group` who would join `team` for the least anyone is paid.
pub(crate) fn sign_for_the_minimum(
    game: &mut Game,
    team: &Team,
    group: &Position,
    books: &mut PlanningBooks,
) -> Option<BroughtIn> {
    let mut candidates: Vec<usize> =
        free_agents(game, group, YOUNGEST_FOR_A_PLACE, books.clubs()).collect();
    rank_candidates(game, &mut candidates);
    sign_the_first_at(game, team, &candidates, minimum_he_joins_for, books)
}

/// The club's academy player of this group it would promote first, of those at least `youngest`
/// years old: the best rated, then the oldest, then the lowest id, so the answer does not depend
/// on the order players are stored in.
fn best_academy_player(
    game: &Game,
    team_id: &str,
    group: &Position,
    youngest: i32,
    books: &PlanningBooks,
) -> Option<usize> {
    let today = game.clock.today();
    books
        .clubs()
        .registered(&game.players, team_id)
        .filter(|(_, player)| player.squad_role == SquadRole::Youth && books.may_promote(player))
        .filter(|(_, player)| player.position.to_group_position() == *group)
        .filter(|(_, player)| is_at_least(youngest, player, today))
        .max_by(|(_, left), (_, right)| {
            left.ovr
                .cmp(&right.ovr)
                .then_with(|| right.date_of_birth.cmp(&left.date_of_birth))
                .then_with(|| right.id.cmp(&left.id))
        })
        .map(|(index, _)| index)
}

fn is_at_least(youngest: i32, player: &Player, today: Day) -> bool {
    domain::age::age_on_or_unknown(today, &player.date_of_birth) >= youngest
}

/// Whether a computer club that is not short may bring `player` into its first team.
pub(super) fn is_old_enough_for_a_place(player: &Player, today: Day) -> bool {
    is_at_least(YOUNGEST_FOR_A_PLACE, player, today)
}

/// The players of this group and at least `youngest` years old `team` could sign, in the order it
/// would try to: fit before injured, then the highest rating, then the lowest id.
fn who_can_be_signed(
    game: &Game,
    team: &Team,
    group: &Position,
    youngest: i32,
    books: &PlanningBooks,
) -> Vec<usize> {
    let today = game.clock.today();
    let mut candidates: Vec<usize> = free_agents(game, group, youngest, books.clubs()).collect();
    if is_a_lower_club(game, team) {
        let leavers = books.academy_leavers(game);
        let rule = LastAcademySeason::of(game, team, group, leavers.ends_on, books);
        candidates.extend(leavers.positions.iter().copied().filter(|&index| {
            let player = &game.players[index];
            is_asked_for(player, group, youngest, today) && rule.lets_the_club_take(player)
        }));
    }
    rank_candidates(game, &mut candidates);
    candidates
}

fn rank_candidates(game: &Game, candidates: &mut [usize]) {
    // No two players share an id, so the order does not depend on which list they came from.
    candidates.sort_by(|left, right| {
        let (left, right) = (&game.players[*left], &game.players[*right]);
        right
            .injury
            .is_none()
            .cmp(&left.injury.is_none())
            .then(right.ovr.cmp(&left.ovr))
            .then_with(|| left.id.cmp(&right.id))
    });
}

/// Where the players of this group and at least `youngest` years old who have no club stand.
fn free_agents<'a>(
    game: &'a Game,
    group: &'a Position,
    youngest: i32,
    books: &'a ClubBooks,
) -> impl Iterator<Item = usize> + 'a {
    let today = game.clock.today();
    books
        .without_a_club()
        .iter()
        .copied()
        .filter(move |&index| {
            let player = &game.players[index];
            is_asked_for(player, group, youngest, today) && is_a_free_agent(player)
        })
}

fn is_asked_for(player: &Player, group: &Position, youngest: i32, today: Day) -> bool {
    player.position.to_group_position() == *group && is_at_least(youngest, player, today)
}

/// Retiring archives a player at once, so no free agent should be retired; the check keeps the
/// answer honest if one ever is (the same check free-agent signing makes).
pub(super) fn is_a_free_agent(player: &Player) -> bool {
    player.team_id.is_none() && !player.retired
}

/// Which youngsters of other computer clubs a lower club may take for a place in one group: those
/// who would leave the game when the world next turns a year older, and who are better than the
/// weakest senior it has there.
struct LastAcademySeason<'a> {
    users_club: Option<&'a str>,
    club: &'a str,
    ends_on: Day,
    weakest_senior: Option<u8>,
}

impl<'a> LastAcademySeason<'a> {
    fn of(
        game: &'a Game,
        team: &'a Team,
        group: &Position,
        ends_on: Day,
        books: &PlanningBooks,
    ) -> Self {
        Self {
            users_club: game.manager.team_id.as_deref(),
            club: &team.id,
            ends_on,
            weakest_senior: weakest_senior(game, &team.id, group, books),
        }
    }

    fn lets_the_club_take(&self, player: &Player) -> bool {
        let Some(his_club) = player.team_id.as_deref() else {
            return false;
        };
        his_club != self.club
            && Some(his_club) != self.users_club
            && player.active_loan.is_none()
            && has_outgrown_the_academy(player, self.ends_on)
            && !moves_up_by_himself(player)
            && is_better_than(player, self.weakest_senior)
            && !crate::transfers::player_has_pending_registration(player)
    }
}

/// Whether `player` would improve a group whose worst senior is rated `weakest`: anyone does where
/// there is none.
pub(super) fn is_better_than(player: &Player, weakest: Option<u8>) -> bool {
    weakest.is_none_or(|rating| player.ovr > rating)
}

/// The rating of the club's worst senior in this group.
pub(super) fn weakest_senior(
    game: &Game,
    team_id: &str,
    group: &Position,
    books: &PlanningBooks,
) -> Option<u8> {
    books
        .clubs()
        .registered(&game.players, team_id)
        .map(|(_, player)| player)
        .filter(|player| player.squad_role == SquadRole::Senior)
        .filter(|player| player.position.to_group_position() == *group)
        .map(|player| player.ovr)
        .min()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::end_of_season::RunAt;
    use crate::squad_planning::test_fixtures::{
        academy, add_club_of_reputation, aged, found, free_agent, review_day, waiting_for, world,
    };
    use crate::squad_planning::{
        apply_ai_squad_planning, plan_every_ai_squad, plan_squads_after_departures,
    };
    use std::collections::HashSet;

    /// "ai", with `keepers` senior keepers of the three it plans for and the two of the floor.
    fn club_with_keepers(keepers: usize) -> Game {
        let mut game = world();
        for missing in keepers..3 {
            let id = format!("ai_Goalkeeper{missing}");
            game.players.retain(|p| p.id != id);
        }
        game
    }

    fn young_keeper(ratings: (u8, u8), age: i32) -> Player {
        academy("youngster", "ai", Position::Goalkeeper, ratings, age)
    }

    /// A free keeper of 72 with a potential of 72, last seen in an academy.
    fn free_keeper() -> Player {
        let mut keeper = free_agent("free_keeper", Position::Goalkeeper, 72);
        keeper.potential = 72;
        keeper.squad_role = SquadRole::Youth;
        waiting_for(0, keeper)
    }

    /// Given a gap in goal, a youngster rated 60 with a potential of 70 and a free keeper of 72 the
    ///       club can pay
    /// When the club fills the gap
    /// Then the free keeper is signed as a senior, and the youngster stays in the academy
    #[test]
    fn the_better_free_agent_takes_the_place() {
        let mut game = club_with_keepers(2);
        game.players.push(young_keeper((60, 70), 18));
        game.players.push(free_keeper());

        apply_ai_squad_planning(&mut game, review_day());

        let signed = found(&game, "free_keeper");
        assert_eq!(signed.team_id.as_deref(), Some("ai"));
        assert_eq!(signed.squad_role, SquadRole::Senior);
        assert_eq!(found(&game, "youngster").squad_role, SquadRole::Youth);
    }

    /// Given a club with one keeper, who wears number 1, and two free keepers who wore it at their clubs
    /// When it signs them both on one day
    /// Then they get numbers 2 and 3
    #[test]
    fn two_keepers_signed_on_one_day_get_shirts_nobody_wears() {
        let mut game = club_with_keepers(1);
        let second = free_agent("second", Position::Goalkeeper, 70);
        game.players.extend([free_keeper(), second]);
        for player in &mut game.players {
            if player.position == Position::Goalkeeper {
                player.jersey_number = Some(1);
            }
        }

        apply_ai_squad_planning(&mut game, review_day());

        let shirts = ["ai_Goalkeeper0", "free_keeper", "second"].map(|id| {
            let keeper = found(&game, id);
            (keeper.team_id.as_deref(), keeper.jersey_number)
        });
        assert_eq!(shirts, [1, 2, 3].map(|number| (Some("ai"), Some(number))));
    }

    /// Given the same gap and free keeper, and a youngster with a potential of 80, or one already
    ///       rated 72
    /// When the club fills the gap
    /// Then the youngster is promoted
    #[test]
    fn the_youngster_with_more_potential_keeps_it() {
        for ratings in [(60, 80), (72, 72)] {
            let mut game = club_with_keepers(2);
            game.players.push(young_keeper(ratings, 18));
            game.players.push(free_keeper());

            apply_ai_squad_planning(&mut game, review_day());

            let role = found(&game, "youngster").squad_role;
            assert_eq!(role, SquadRole::Senior, "{ratings:?}");
            assert_eq!(found(&game, "free_keeper").team_id, None, "{ratings:?}");
        }
    }

    /// Given the same youngster and a better free keeper the club may not pay
    /// When the club fills the gap
    /// Then the youngster is promoted: he is compared with a man who can come
    #[test]
    fn a_free_agent_the_club_can_not_pay_takes_no_place() {
        let mut game = club_with_keepers(2);
        game.players.push(young_keeper((60, 70), 18));
        game.players.push(free_keeper());
        game.teams[1].wage_budget = 1_000;

        apply_ai_squad_planning(&mut game, review_day());

        assert_eq!(found(&game, "youngster").squad_role, SquadRole::Senior);
        assert_eq!(found(&game, "free_keeper").team_id, None);
    }

    /// Given a club past its budget with two keepers, one of whom has `days_left`, and a free keeper
    ///       who asks for far more than the minimum
    /// When it plans its squad
    /// Then in debt it signs him only once no review of its own keeper's contract is left: until then
    ///      it may still keep that one. Out of debt it signs him at once
    #[test]
    fn a_club_in_debt_pays_no_strangers_ask_while_it_may_keep_its_own() {
        let is_signed = |cash: i64, days_left: i64| {
            let mut game = club_with_keepers(2);
            let own = game.players.iter_mut().find(|p| p.id == "ai_Goalkeeper1");
            let end = game.clock.today().add_days(days_left).to_iso();
            own.unwrap().stage_contract_end(Some(end));
            game.players.push(free_keeper());
            game.teams[1].wage_budget = 1_000;
            game.teams[1].finance = cash;

            apply_ai_squad_planning(&mut game, review_day());

            found(&game, "free_keeper").team_id.is_some()
        };

        assert_eq!(
            [(-1, 183), (-1, 7), (-1, 6), (0, 183)].map(|(cash, days)| is_signed(cash, days)),
            [false, false, true, true]
        );
    }

    /// Given a club in debt, past its budget, with two keepers, and a free keeper who asks for more than
    ///       the minimum
    /// When all clubs plan together, or those that lost a player do, some days after the club's own
    ///      review day, and one of its keepers has `days_left`
    /// Then it signs the free keeper only if its last review of that contract is over. At a season's
    ///      end the reviews of the day on the clock are still to come, and mid-season they are not
    #[test]
    fn a_club_in_debt_replaces_nobody_before_his_last_review() {
        type Planning = fn(&mut Game, RunAt);
        let after_departures: Planning = |game, at| {
            plan_squads_after_departures(game, &HashSet::from(["ai".to_string()]), at);
        };
        let is_signed = |plan: Planning, at: RunAt, days_since_review: i64, days_left: i64| {
            let mut game = club_with_keepers(2);
            while game.clock.today().weekday_from_monday() != review_day() {
                game.clock.advance_days(1);
            }
            game.clock.advance_days(days_since_review);
            let own = game.players.iter_mut().find(|p| p.id == "ai_Goalkeeper1");
            let end = game.clock.today().add_days(days_left).to_iso();
            own.unwrap().stage_contract_end(Some(end));
            game.players.push(free_keeper());
            game.teams[1].wage_budget = 1_000;
            game.teams[1].finance = -1;

            plan(&mut game, at);

            found(&game, "free_keeper").team_id.is_some()
        };

        for (at, days_since_review, days_left, signs) in [
            (RunAt::SeasonEnd, 1, 5, true),
            (RunAt::SeasonEnd, 1, 6, false),
            (RunAt::SeasonEnd, 6, 0, true),
            (RunAt::SeasonEnd, 6, 1, false),
            (RunAt::SeasonEnd, 0, 0, false),
            (RunAt::MidSeason, 0, 6, true),
            (RunAt::MidSeason, 0, 7, false),
            (RunAt::MidSeason, 3, 4, false),
        ] {
            for (planning, plan) in [
                ("every club", plan_every_ai_squad as Planning),
                ("after departures", after_departures),
            ] {
                assert_eq!(
                    is_signed(plan, at, days_since_review, days_left),
                    signs,
                    "{planning}, {at:?}, {days_since_review} days after the review, {days_left} days left"
                );
            }
        }
    }

    /// Given a gap above the squad floor, a youngster of 15, or of 16, and nobody else
    /// When the club plans
    /// Then the gap stays open at 15, and is his at 16
    #[test]
    fn nobody_under_16_is_promoted() {
        for (age, role) in [(15, SquadRole::Youth), (16, SquadRole::Senior)] {
            let mut game = club_with_keepers(2);
            game.players.push(young_keeper((60, 80), age));

            apply_ai_squad_planning(&mut game, review_day());

            assert_eq!(found(&game, "youngster").squad_role, role, "{age}");
        }
    }

    /// Given a club under the squad floor in goal, with a youngster of 15 and nobody else
    /// When its squad is repaired
    /// Then he is promoted
    #[test]
    fn a_club_short_of_its_floor_may_promote_a_15_year_old() {
        let mut game = club_with_keepers(1);
        game.players.push(young_keeper((60, 80), 15));

        crate::squad_floor::restore_minimum_squad(&mut game, "ai");

        assert_eq!(found(&game, "youngster").squad_role, SquadRole::Senior);
    }

    /// Given the same club and youngster, and a free keeper it can sign
    /// When its squad is repaired
    /// Then the free keeper comes, and the 15-year-old stays where he is
    #[test]
    fn a_15_year_old_is_promoted_only_when_nobody_else_comes() {
        let mut game = club_with_keepers(1);
        game.players.push(young_keeper((60, 80), 15));
        game.players.push(free_keeper());

        crate::squad_floor::restore_minimum_squad(&mut game, "ai");

        assert_eq!(found(&game, "youngster").squad_role, SquadRole::Youth);
        assert_eq!(found(&game, "free_keeper").team_id.as_deref(), Some("ai"));
    }

    /// Given a gap above the squad floor and a free keeper of 15, or of 16, the club can pay
    /// When the club plans
    /// Then the gap stays open at 15, and is his at 16
    #[test]
    fn no_free_agent_under_16_takes_a_place() {
        for (age, club) in [(15, None), (16, Some("ai"))] {
            let mut game = club_with_keepers(2);
            game.players.push(aged(age, free_keeper()));

            apply_ai_squad_planning(&mut game, review_day());

            let signed_by = found(&game, "free_keeper").team_id.as_deref();
            assert_eq!(signed_by, club, "{age}");
        }
    }

    /// Given a club under the squad floor in goal, with no youngster, and a free keeper of 15
    /// When its squad is repaired
    /// Then he is signed as a senior
    #[test]
    fn a_club_short_of_its_floor_may_sign_a_free_agent_of_15() {
        let mut game = club_with_keepers(1);
        game.players.push(aged(15, free_keeper()));

        crate::squad_floor::restore_minimum_squad(&mut game, "ai");

        let signed = found(&game, "free_keeper");
        assert_eq!(signed.team_id.as_deref(), Some("ai"));
        assert_eq!(signed.squad_role, SquadRole::Senior);
    }

    /// Given the same club, a free keeper of 15 rated 72 and one of 27 rated 50
    /// When its squad is repaired
    /// Then the one of 27 is signed, and the one of 15 is left alone
    #[test]
    fn a_free_agent_of_15_is_signed_only_when_nobody_older_comes() {
        let mut game = club_with_keepers(1);
        game.players.push(aged(15, free_keeper()));
        let older = free_agent("older", Position::Goalkeeper, 50);
        game.players.push(waiting_for(0, older));

        crate::squad_floor::restore_minimum_squad(&mut game, "ai");

        assert_eq!(found(&game, "older").team_id.as_deref(), Some("ai"));
        assert_eq!(found(&game, "free_keeper").team_id, None);
    }

    /// "ai", the smaller of two computer clubs, with a gap in goal, and the other's youngster: a
    /// keeper rated 66 with a potential of 70, who is 21 on the day the world next turns a year
    /// older, 3 August 2027. "ai"'s weakest keeper is rated 60.
    fn lower_club_with_a_gap() -> Game {
        let mut game = club_with_keepers(2);
        add_club_of_reputation(&mut game, "big", 900);
        let mut youngster = academy("released", "big", Position::Goalkeeper, (66, 70), 20);
        youngster.date_of_birth = "2006-08-03".to_string();
        game.players.push(youngster);
        game
    }

    fn season_ending_in_may() -> Game {
        use domain::league::{Fixture, FixtureStatus, League};

        let mut game = lower_club_with_a_gap();
        game.clock.advance_days(241);
        let keeper = game
            .players
            .iter_mut()
            .find(|p| p.id == "released")
            .unwrap();
        keeper.date_of_birth = "2006-06-01".into();
        game.competitions.push(League {
            id: "home".into(),
            participant_ids: vec!["user".into(), "ai".into()],
            fixtures: vec![
                Fixture {
                    date: game.clock.today().to_iso(),
                    home_team_id: "ai".into(),
                    away_team_id: "user".into(),
                    status: FixtureStatus::Scheduled,
                    ..Default::default()
                },
                Fixture {
                    date: "2027-05-31".into(),
                    home_team_id: "user".into(),
                    away_team_id: "ai".into(),
                    status: FixtureStatus::Scheduled,
                    ..Default::default()
                },
            ],
            ..Default::default()
        });
        game.sync_legacy_league();
        game
    }

    /// Given a keeper turning 21 in June after the May finish,
    /// when the only league moves into simulation, then both markets leave him in the academy.
    #[test]
    fn simulating_the_league_does_not_make_a_keeper_available_early() {
        let mut game = season_ending_in_may();
        let market = |game: &Game| {
            who_can_be_signed(
                game,
                &game.teams[1],
                &Position::Goalkeeper,
                0,
                &PlanningBooks::of(game),
            )
        };
        let watched = market(&game);
        assert!(watched.is_empty());

        game.league = Some(std::mem::take(&mut game.competitions[0]));

        assert_eq!(market(&game), watched);
    }

    /// Given another country finishing in July,
    /// when the manager's league is simulated, then its May finish still decides the academy deadline.
    #[test]
    fn simulation_does_not_hand_the_academy_deadline_to_another_country() {
        let mut game = season_ending_in_may();
        let mut other = game.competitions[0].clone();
        other.id = "abroad".into();
        other.participant_ids = vec!["big".into(), "rival".into()];
        other.fixtures.truncate(1);
        other.fixtures[0].home_team_id = "big".into();
        other.fixtures[0].away_team_id = "rival".into();
        other.fixtures[0].date = "2027-07-01".into();
        game.competitions.push(other);
        game.league = Some(std::mem::take(&mut game.competitions[0]));

        assert_eq!(
            PlanningBooks::of(&game)
                .academy_leavers(&game)
                .ends_on
                .to_iso(),
            "2027-05-31"
        );
    }

    fn emergency_with_another_clubs_match(status: domain::league::FixtureStatus) -> Game {
        use domain::league::{CompetitionType, Fixture, FixtureCompetition, League};

        let mut game = lower_club_with_a_gap();
        game.players.retain(|p| p.id != "ai_Goalkeeper1");
        assert!(crate::squad_floor::a_kick_off_may_bring_someone_in(
            &game, "ai"
        ));
        game.competitions.push(League {
            id: "cup".into(),
            kind: CompetitionType::Cup,
            fixtures: vec![Fixture {
                date: game.clock.today().to_iso(),
                home_team_id: "user".into(),
                away_team_id: "big".into(),
                competition: FixtureCompetition::Cup,
                status,
                ..Default::default()
            }],
            ..Default::default()
        });
        game
    }

    /// Given the keeper's club is playing the manager's club today,
    /// when another club needs a keeper at kick-off, then he stays with his club.
    #[test]
    fn a_live_opponent_keeps_its_academy_keeper() {
        let mut game = emergency_with_another_clubs_match(domain::league::FixtureStatus::Scheduled);
        game.sync_legacy_league();

        crate::squad_floor::restore_minimum_squad(&mut game, "ai");

        assert_eq!(found(&game, "released").team_id.as_deref(), Some("big"));
    }

    /// Given the keeper's club has played in the competition being simulated,
    /// when a later match needs a keeper, then he cannot play for a second club today.
    #[test]
    fn a_club_that_already_played_today_keeps_its_academy_keeper() {
        let mut game = emergency_with_another_clubs_match(domain::league::FixtureStatus::Completed);
        game.league = Some(std::mem::take(&mut game.competitions[0]));

        crate::squad_floor::restore_minimum_squad(&mut game, "ai");

        assert_eq!(found(&game, "released").team_id.as_deref(), Some("big"));
    }

    /// Given a keeper whose club finished its cup match on the lower club's review day,
    /// when the lower club plans after the matches, then it can sign him.
    #[test]
    fn a_weekly_review_can_sign_a_keeper_after_his_match() {
        let mut game = emergency_with_another_clubs_match(domain::league::FixtureStatus::Completed);
        game.clock.advance_days(i64::from(review_day()));
        game.competitions[0].fixtures[0].date = game.clock.today().to_iso();

        apply_ai_squad_planning(&mut game, review_day());

        assert_eq!(found(&game, "released").team_id.as_deref(), Some("ai"));
    }

    /// Given a keeper who turns 21 on the day his club plays and the world turns a year older,
    /// when the clubs have their last chance to sign him, then he stays in the game as a senior.
    #[test]
    fn a_match_on_the_years_last_day_does_not_cost_a_keeper_his_last_chance() {
        use crate::end_of_season::run_the_worlds_year;

        let mut game = emergency_with_another_clubs_match(domain::league::FixtureStatus::Completed);
        let keeper = game
            .players
            .iter_mut()
            .find(|p| p.id == "released")
            .unwrap();
        keeper.date_of_birth = "2005-08-03".into();
        let today = game.clock.today();

        run_the_worlds_year(&mut game, today, 2026, RunAt::SeasonEnd);

        let signed = found(&game, "released");
        assert_eq!(signed.team_id.as_deref(), Some("ai"));
        assert_eq!(signed.squad_role, SquadRole::Senior);
    }

    /// Given a lower club with a gap in goal and another computer club's youngster in his last academy
    ///       season, better than its weakest keeper
    /// When it fills the gap
    /// Then he joins it as a senior, and no money changes hands
    #[test]
    fn a_lower_club_takes_a_youngster_in_his_last_academy_season() {
        let mut game = lower_club_with_a_gap();
        let money = |game: &Game| game.teams.iter().map(|t| t.finance).collect::<Vec<_>>();
        let before = money(&game);

        apply_ai_squad_planning(&mut game, review_day());

        let signed = found(&game, "released");
        assert_eq!(signed.team_id.as_deref(), Some("ai"));
        assert_eq!(signed.squad_role, SquadRole::Senior);
        assert_eq!(money(&game), before);
    }

    /// Given the same lower club, and the same man but the user's, A tier in potential, marked, bought
    ///       once, no better than its weakest keeper, 20 until the day after, or a senior
    /// When it fills the gap
    /// Then he stays where he is
    #[test]
    fn a_lower_club_takes_no_other_youngster() {
        fn bought() -> domain::player::PlayerMovementEntry {
            domain::player::PlayerMovementEntry::new(
                "2025-07-01".to_string(),
                domain::player::PlayerMovementKind::PermanentTransfer,
            )
        }
        type Change = fn(&mut Player);
        let cases: [(&str, Change); 7] = [
            ("the user's", |p| p.team_id = Some("user".to_string())),
            ("A tier", |p| p.potential = 77),
            ("marked", |p| p.protected_from_leaving = true),
            ("bought", |p| p.record_movement(bought()).unwrap()),
            ("no better", |p| p.ovr = 60),
            ("20 until the day after", |p| {
                p.date_of_birth = "2006-08-04".to_string();
            }),
            ("a senior", |p| p.squad_role = SquadRole::Senior),
        ];
        for (case, change) in cases {
            let mut game = lower_club_with_a_gap();
            let youngster = game.players.iter_mut().find(|p| p.id == "released");
            change(youngster.unwrap());
            let club = found(&game, "released").team_id.clone();

            apply_ai_squad_planning(&mut game, review_day());

            assert_eq!(found(&game, "released").team_id, club, "{case}");
        }
    }

    /// Given a club with one keeper, no youngster and no free agent anywhere, and another computer
    ///       club's keeper in his last academy season
    /// When it is asked whether a kick-off may bring someone in, for a lower club and for a higher one
    /// Then it may for the lower one, which can sign him, and not for the other
    #[test]
    fn a_kick_off_may_bring_a_lower_club_another_clubs_youngster() {
        let mut game = lower_club_with_a_gap();
        game.players.retain(|p| p.id != "ai_Goalkeeper1");
        let may = |game: &Game| crate::squad_floor::a_kick_off_may_bring_someone_in(game, "ai");

        assert!(may(&game));
        game.teams[1].reputation = 901;
        assert!(!may(&game));
    }

    /// Given the same lower club, and the youngster's club with a match today
    /// When it is asked whether a kick-off may bring someone in
    /// Then it may: he stays with his club today, and can come on another day
    #[test]
    fn a_kick_off_may_bring_a_youngster_whose_club_plays_today() {
        let game = emergency_with_another_clubs_match(domain::league::FixtureStatus::Scheduled);

        assert!(crate::squad_floor::a_kick_off_may_bring_someone_in(
            &game, "ai"
        ));
    }

    /// Given the same gap and youngster at a club that is not among the lowest third
    /// When it fills the gap
    /// Then he stays where he is
    #[test]
    fn a_higher_club_takes_nobodys_youngster() {
        let mut game = lower_club_with_a_gap();
        game.teams[1].reputation = 901;

        apply_ai_squad_planning(&mut game, review_day());

        assert_eq!(found(&game, "released").team_id.as_deref(), Some("big"));
    }

    /// Given the same clubs, the bigger one with a gap in goal of its own
    /// When every club plans on each of twenty days, now one first and now the other
    /// Then he fills the gap of whichever plans first, and the other plans without him
    #[test]
    fn the_club_he_leaves_plans_without_him() {
        let mut game = lower_club_with_a_gap();
        game.players.retain(|p| p.id != "big_Goalkeeper2");
        let clubs: Vec<_> = (0..20)
            .map(|days| {
                let mut day = game.clone();
                day.clock.advance_days(days);
                plan_every_ai_squad(&mut day, RunAt::MidSeason);
                let youngster = found(&day, "released");
                assert_eq!(youngster.squad_role, SquadRole::Senior);
                youngster.team_id.clone().unwrap()
            })
            .collect();

        assert!(clubs.contains(&"ai".to_string()), "{clubs:?}");
        assert!(clubs.contains(&"big".to_string()), "{clubs:?}");
    }
}
