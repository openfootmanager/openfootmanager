//! AI clubs renew their own players' contracts.
//!
//! Every contract in the world runs out, and until this module the only club
//! that could renew one was the player's: renewal negotiation, delegated
//! renewals and free-agent signings all start from `game.manager.team_id`. An
//! AI club that did not win players in the transfer market therefore lost its
//! squad a contract at a time and never replaced it.
//!
//! An AI club looks at the contracts running down on its weekly review day, the
//! same day it reviews its tactics, and renews a player when it needs him or
//! wants him and can pay him. The terms are the ones the contracts module says
//! the player expects, judged by the same `evaluate_renewal_offer` and applied
//! by the same `apply_agreed_renewal` as the player's own negotiations, and
//! paid under the same `wage_policy_verdict` — there is no AI-only copy of the
//! wage, contract-length or wage-policy rules. What only an AI club can do is
//! keep a player for less than he asks at its last review of his contract, and,
//! in debt, let one go whose place somebody cheaper takes (`contracts::keeping`).

use domain::date::Day;
use domain::player::Player;
use domain::team::Team;

use crate::club_books::ClubBooks;
use crate::contract_wage_policy::{ClubWageFacts, is_a_computer_club_in_debt};
use crate::contracts::keeping::{
    is_at_his_last_review, settle_the_last_reviews, wage_he_settles_for,
};
use crate::contracts::{
    RENEWAL_HORIZON_DAYS, RenewalDecision, RenewalOffer, apply_agreed_renewal,
    evaluate_renewal_offer, expected_renewal_years, next_renewal_round, remaining_contract_days,
    renewal_ask,
};
use crate::game::Game;
use crate::squad_floor::{group_floor, group_index, senior_counts_among, seniors_besides};
use crate::squad_planning::{
    PLANNING_MARGIN_PER_GROUP, PLANNING_TARGET_SENIORS, PlanningBooks, has_an_open_place,
};

/// A player at least as good as the squad's median, and no older than this, is
/// one the club wants to keep.
const PEAK_AGE_LIMIT: i32 = 32;

/// A player this young is kept as a prospect, whatever his rating today.
const PROSPECT_AGE_LIMIT: i32 = 23;

/// Run every AI club's contract review that falls on this weekday.
pub(crate) fn apply_ai_contract_decisions(game: &mut Game, weekday_num: u32) {
    // Found once for every club reviewing today: a renewal changes a player's terms, never his
    // club, role, position or rating, so neither the books nor a club's squad go stale during the
    // reviews.
    let mut books = PlanningBooks::of(game);
    let mut unsettled = Vec::new();
    for team_id in crate::ai_tactics::ai_clubs_reviewing_on(game, weekday_num) {
        let Some(team) = game.teams.iter().find(|team| team.id == team_id).cloned() else {
            continue;
        };
        books.clubs().debug_assert_current(&game.players, &team_id);
        let set_aside = review_contracts(game, &team, books.clubs());
        if !set_aside.is_empty() {
            unsettled.push((team_id, set_aside));
        }
    }
    settle_the_last_reviews(game, unsettled, &mut books);
}

/// Reviews the contracts of `team` that are running down. Returns where the players stand whom it is
/// too deep in debt to pay at the last review of theirs.
fn review_contracts(game: &mut Game, team: &Team, books: &ClubBooks) -> Vec<usize> {
    let current_date = game.clock.today();
    let squad = SeniorSquad::of(game, &team.id, books);
    // The club's bill and who stays are found for the first verdict and again after a renewal
    // changes them, not for every player refused.
    let mut facts = None;
    let mut set_aside = Vec::new();
    let mut waiting = contracts_running_down(game, &team.id, books, current_date, &squad);
    while !waiting.is_empty() {
        let player_index = waiting.remove(0);
        let player = &game.players[player_index];
        if !keeps(&squad, &team.id, player, current_date)
            && !leaves_a_place_open_in_debt(game, team, player, books)
        {
            continue;
        }
        match renew(game, team, player_index, books, &mut facts) {
            Reviewed::Renewed => {
                // He may have taken the place the next one was needed for.
                let club = books.club(&team.id);
                order_renewals(game, &team.id, club, squad.counts, &mut waiting);
            }
            Reviewed::SetAside => set_aside.push(player_index),
            Reviewed::NoNewContract => {}
        }
    }
    set_aside
}

/// Where the players stand whose contracts with `team_id` are running down, those it has lent out
/// included.
fn contracts_running_down(
    game: &Game,
    team_id: &str,
    books: &ClubBooks,
    current_date: Day,
    squad: &SeniorSquad,
) -> Vec<usize> {
    let mut contracts: Vec<_> = books
        .club(team_id)
        .iter()
        .copied()
        .filter(|&position| {
            let player = &game.players[position];
            player.contract_club_id() == Some(team_id)
                && player.contract_end().is_some()
                && remaining_contract_days(player, current_date) <= RENEWAL_HORIZON_DAYS
        })
        .collect();
    order_renewals(
        game,
        team_id,
        books.club(team_id),
        squad.counts,
        &mut contracts,
    );
    contracts
}

/// Each renewal spends room the next one may need, so protect the squad
/// minimum first, then depth, then the strongest players. Equal claims go by id. Asked again after
/// each renewal: of two keepers for one place, only the first is needed for it.
pub(crate) fn order_renewals(
    game: &Game,
    team_id: &str,
    club: &[usize],
    seniors: [usize; 4],
    contracts: &mut [usize],
) {
    use std::cmp::Reverse;

    if contracts.len() > 1 {
        let staying = crate::squad_floor::StayingSeniors::of(game, team_id, club);
        contracts.sort_unstable_by_key(|&index| {
            let player = &game.players[index];
            (
                !staying.club_needs_him(team_id, player),
                !needed_for_depth(seniors, team_id, player),
                Reverse(player.ovr),
                player.id.as_str(),
            )
        });
    }
}

/// What a club's review asks of the seniors registered to it, counted as the floor counts them.
struct SeniorSquad {
    /// Per group, in the floor's order.
    counts: [usize; 4],
    median_ovr: u8,
}

impl SeniorSquad {
    fn of(game: &Game, team_id: &str, books: &ClubBooks) -> Self {
        Self {
            counts: senior_counts_among(game, team_id, books.club(team_id)),
            median_ovr: squad_median_ovr(game, team_id, books),
        }
    }
}

/// Does the club want this player for another contract?
fn keeps(squad: &SeniorSquad, team_id: &str, player: &Player, current_date: Day) -> bool {
    needed_for_depth(squad.counts, team_id, player) || worth_keeping(squad, player, current_date)
}

/// Whether a club in debt would have a place to fill without `player`, whose contract gets no further
/// review. Its planning has counted on everybody until now, so nobody has signed for the places of
/// those who leave together.
fn leaves_a_place_open_in_debt(
    game: &Game,
    team: &Team,
    player: &Player,
    books: &ClubBooks,
) -> bool {
    is_a_computer_club_in_debt(game, team)
        && is_at_his_last_review(player, game.clock.today())
        && has_an_open_place(game, team, &player.position.to_group_position(), books)
}

/// Letting him go would leave the club under what its squad planning aims for
/// — in his group, or in all — counted as the floor counts. Whether the club
/// may go over its wage policy to keep him is not decided here: `renew` asks
/// the one rule every club answers to.
fn needed_for_depth(seniors: [usize; 4], team_id: &str, player: &Player) -> bool {
    let others = seniors_besides(player, team_id, seniors);
    others[group_index(&player.position)]
        < group_floor(&player.position.to_group_position()) + PLANNING_MARGIN_PER_GROUP
        || others.iter().sum::<usize>() < PLANNING_TARGET_SENIORS
}

/// Good enough and young enough to want.
fn worth_keeping(squad: &SeniorSquad, player: &Player, current_date: Day) -> bool {
    let age = domain::age::age_on_or_unknown(current_date, &player.date_of_birth);
    age <= PROSPECT_AGE_LIMIT || (age <= PEAK_AGE_LIMIT && player.ovr >= squad.median_ovr)
}

/// The median rating of the club's seniors, counted as the floor counts them:
/// an academy of low-rated youngsters is not the standard a senior is held to.
fn squad_median_ovr(game: &Game, team_id: &str, books: &ClubBooks) -> u8 {
    let mut ratings: Vec<u8> = books
        .registered(&game.players, team_id)
        .filter(|(_, player)| player.squad_role == domain::player::SquadRole::Senior)
        .map(|(_, player)| player.ovr)
        .collect();
    if ratings.is_empty() {
        return 0;
    }
    ratings.sort_unstable();
    ratings[ratings.len() / 2]
}

/// What came of a club's review of one contract.
enum Reviewed {
    Renewed,
    /// The club is in debt and can't pay him, and this was the last review of his contract.
    SetAside,
    NoNewContract,
}

/// Offer what the player expects, if the board allows the wage, and if he
/// takes it put it into effect. Where the board does not, he may stay for less
/// ([`wage_he_settles_for`]). A club in debt goes past its budget for nobody
/// here, not even to keep the squad floor: first it looks for somebody cheaper
/// ([`settle_the_last_reviews`]).
fn renew(
    game: &mut Game,
    team: &Team,
    player_index: usize,
    books: &ClubBooks,
    facts: &mut Option<ClubWageFacts>,
) -> Reviewed {
    let current_date = game.clock.today();
    let player = &game.players[player_index];
    if expected_renewal_years(player, current_date).is_none() {
        return Reviewed::NoNewContract;
    }
    let ask = renewal_ask(player, team, current_date);
    let club = facts.get_or_insert_with(|| ClubWageFacts::of(game, team, books));
    let in_debt = club.club_is_in_debt();
    let pays_the_ask = if in_debt {
        club.allows(team, player, ask)
    } else {
        club.verdict(team, player, ask).permits()
    };
    let agreed_wage = if pays_the_ask {
        Some(ask)
    } else {
        wage_he_settles_for(club, team, player, ask, current_date)
    };
    let Some(agreed_wage) = agreed_wage else {
        return if in_debt && is_at_his_last_review(player, current_date) {
            Reviewed::SetAside
        } else {
            Reviewed::NoNewContract
        };
    };
    // His new terms change the club's bill and who stays.
    *facts = None;
    if give_a_new_contract(game, team, player_index, agreed_wage) {
        Reviewed::Renewed
    } else {
        Reviewed::NoNewContract
    }
}

/// Puts a contract at `agreed_wage` into effect, for as long as the player expects. Returns whether he
/// has one.
pub(crate) fn give_a_new_contract(
    game: &mut Game,
    team: &Team,
    player_index: usize,
    agreed_wage: u32,
) -> bool {
    let current_date = game.clock.today();
    let player = &game.players[player_index];
    let Some(contract_years) = expected_renewal_years(player, current_date) else {
        return false;
    };
    let offer = RenewalOffer {
        weekly_wage: renewal_ask(player, team, current_date),
        contract_years,
    };
    // Judged at what he asks: whether he will stay at all, before what he settles for.
    let outcome = evaluate_renewal_offer(player, team, current_date, &offer);
    if outcome.decision != RenewalDecision::Accepted {
        return false;
    }
    let round = next_renewal_round(player, None);
    if let Err(error) = apply_agreed_renewal(
        &mut game.players[player_index],
        team,
        agreed_wage,
        contract_years,
        current_date,
        crate::contracts::RenewalAgreedBy::Manager { round },
    ) {
        log::error!(
            "[ai_contracts] {} could not renew {}: {error}",
            team.id,
            game.players[player_index].id
        );
        return false;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::squad_planning::test_fixtures::{
        TODAY, add_club_reviewing_with_ai, contract_end, player, review_day, today, world,
    };
    use domain::player::Position;
    use domain::staff::{Staff, StaffAttributes, StaffRole};

    fn loan_out(player: &mut Player, parent: &str, borrower: &str) {
        player.team_id = Some(borrower.to_string());
        player.active_loan = Some(domain::player::ActiveLoan {
            parent_team_id: parent.to_string(),
            loan_team_id: borrower.to_string(),
            start_date: "2026-07-01".to_string(),
            end_date: "2027-06-30".to_string(),
            wage_contribution_pct: 100,
            buy_option_fee: None,
            previous_seasons_minutes: 0,
            previous_seasons_appearances: 0,
            loan_start_minutes: 0,
            loan_start_appearances: 0,
            development_reported_minutes: 0,
            development_reported_appearances: 0,
        });
    }

    /// Given a 27-year-old key AI player approaching expiry in August 2026
    /// When the club renews him on its review day
    /// Then his three-year contract ends on 30 June 2029.
    #[test]
    fn a_good_player_running_down_his_contract_is_renewed_on_the_review_day() {
        let mut game = world();
        game.players
            .push(player("star", "ai", Position::Midfielder, 75, 27, 90));
        let before = contract_end(&game, "star");

        apply_ai_contract_decisions(&mut game, review_day());

        assert!(
            contract_end(&game, "star") > before,
            "the club let a player it wants run down"
        );
        // An AI renewal goes through the one renewal writer, so it is in his history.
        let star = game.players.iter().find(|p| p.id == "star").unwrap();
        assert_eq!(star.contract_end(), Some("2029-06-30"));
        let entry = star
            .movement_history
            .last()
            .expect("the renewal is recorded");
        assert_eq!(entry.kind, domain::player::PlayerMovementKind::Renewal);
        assert_eq!(entry.to_team_id.as_deref(), Some("ai"));
        assert_eq!(
            entry.contract.as_ref().map(|c| c.weekly_wage),
            Some(star.wage())
        );
    }

    #[test]
    fn nothing_is_decided_on_another_day() {
        let mut game = world();
        game.players
            .push(player("star", "ai", Position::Midfielder, 75, 27, 90));
        let before = contract_end(&game, "star");

        apply_ai_contract_decisions(&mut game, (review_day() + 1) % 7);

        assert_eq!(contract_end(&game, "star"), before);
    }

    #[test]
    fn the_players_own_club_is_left_to_the_player() {
        let mut game = world();
        game.players.push(player(
            "user_star",
            "user",
            Position::Midfielder,
            75,
            27,
            90,
        ));
        let before = contract_end(&game, "user_star");

        for weekday in 0..7 {
            apply_ai_contract_decisions(&mut game, weekday);
        }

        assert_eq!(contract_end(&game, "user_star"), before);
    }

    /// Past his best, below the squad's standard, and not needed for depth:
    /// the club lets the contract run out.
    #[test]
    fn a_fading_player_the_club_can_spare_is_let_go() {
        let mut game = world();
        game.players
            .push(player("veteran", "ai", Position::Midfielder, 50, 34, 90));
        let before = contract_end(&game, "veteran");

        apply_ai_contract_decisions(&mut game, review_day());

        assert_eq!(contract_end(&game, "veteran"), before);
    }

    /// An AI club of nineteen seniors rated 60, an academy of thirty youngsters
    /// rated 30, and a 29-year-old midfielder rated `rating` whose contract ends
    /// in 90 days. The academy is big enough to pull a median over everyone
    /// down to 55, while the seniors' median stays at 60.
    fn club_with_a_weak_academy_and_a_journeyman(rating: u8) -> Game {
        let mut game = world();
        for i in 0..30 {
            let mut youngster = player(
                &format!("academy{i}"),
                "ai",
                Position::Midfielder,
                30,
                17,
                1_000,
            );
            youngster.squad_role = domain::player::SquadRole::Youth;
            game.players.push(youngster);
        }
        game.players.push(player(
            "journeyman",
            "ai",
            Position::Midfielder,
            rating,
            29,
            90,
        ));
        game
    }

    /// Given an AI club whose academy is full of low-rated youngsters, when a
    /// senior below the seniors' standard runs down his contract, he is judged
    /// against the seniors and let go. Counting the academy would have dragged
    /// the standard down to him and kept him.
    #[test]
    fn the_squad_median_is_the_seniors_median() {
        let mut game = club_with_a_weak_academy_and_a_journeyman(55);
        // The fixture splits the two medians around him — worked out here from
        // the fixture, not by the function under test.
        let median = |seniors_only: bool| {
            let mut ratings: Vec<u8> = game
                .players
                .iter()
                .filter(|p| p.team_id.as_deref() == Some("ai"))
                .filter(|p| !seniors_only || p.squad_role == domain::player::SquadRole::Senior)
                .map(|p| p.ovr)
                .collect();
            ratings.sort_unstable();
            ratings[ratings.len() / 2]
        };
        assert!(55 >= median(false), "a median over everyone would keep him");
        assert!(55 < median(true), "the seniors' median lets him go");
        let before = contract_end(&game, "journeyman");

        apply_ai_contract_decisions(&mut game, review_day());

        assert_eq!(contract_end(&game, "journeyman"), before);
    }

    /// Given a club of nineteen seniors rated 60 that has lent out thirty rated 30
    /// When the contract of a 29-year-old rated 55 runs down
    /// Then he is judged against those who are there, and let go
    #[test]
    fn players_lent_out_do_not_lower_the_squads_standard() {
        let mut game = world();
        for i in 0..30 {
            let id = format!("lent{i}");
            let mut lent = player(&id, "ai", Position::Midfielder, 30, 25, 1_000);
            loan_out(&mut lent, "ai", "user");
            game.players.push(lent);
        }
        game.players
            .push(player("journeyman", "ai", Position::Midfielder, 55, 29, 90));
        let before = contract_end(&game, "journeyman");

        apply_ai_contract_decisions(&mut game, review_day());

        assert_eq!(contract_end(&game, "journeyman"), before);
    }

    /// The same club, the same player at the seniors' standard: he is renewed,
    /// so nothing but the standard he is measured against lets him go above.
    #[test]
    fn a_player_at_the_seniors_standard_is_renewed_at_a_club_with_a_weak_academy() {
        let mut game = club_with_a_weak_academy_and_a_journeyman(60);
        let before = contract_end(&game, "journeyman");

        apply_ai_contract_decisions(&mut game, review_day());

        assert!(contract_end(&game, "journeyman") > before);
    }

    /// The same player, but the club's only other keepers are the floor itself:
    /// letting him go would leave it one injury from a crisis.
    #[test]
    fn a_player_the_club_cannot_do_without_is_renewed_whoever_he_is() {
        let mut game = world();
        game.players.retain(|p| p.id != "ai_Goalkeeper2");
        game.players
            .push(player("old_keeper", "ai", Position::Goalkeeper, 50, 34, 90));
        let before = contract_end(&game, "old_keeper");

        apply_ai_contract_decisions(&mut game, review_day());

        assert!(contract_end(&game, "old_keeper") > before);
    }

    /// An expensive forward running down his contract, at a club whose wage
    /// budget is exactly its current bill — so renewing him on the terms he
    /// expects is over the board's policy — keeping `forwards_besides_him`
    /// other forwards.
    fn over_policy_forward(forwards_besides_him: usize) -> Game {
        let mut game = world();
        game.players.retain(|p| {
            !(p.team_id.as_deref() == Some("ai")
                && p.position == Position::Forward
                && p.id.as_str() >= format!("ai_Forward{forwards_besides_him}").as_str())
        });
        // Everyone else on no wage, so his raise alone decides the verdict.
        for other in game.players.iter_mut() {
            if other.team_id.as_deref() == Some("ai") {
                other.stage_wage(0);
            }
        }
        let mut star = player("costly_fwd", "ai", Position::Forward, 80, 27, 90);
        star.market_value = 40_000_000;
        game.players.push(star);
        let bill = crate::finances::calc_wages(&game, "ai");
        game.teams[1].wage_budget = bill;
        game
    }

    fn verdict_for(game: &Game, id: &str) -> crate::contract_wage_policy::WagePolicyVerdict {
        let team = &game.teams[1];
        let player = game.players.iter().find(|p| p.id == id).unwrap();
        crate::contract_wage_policy::wage_policy_verdict(
            game,
            team,
            player,
            renewal_ask(player, team, today()),
        )
    }

    /// A club past its wage policy whose `keepers` keepers' contracts all end this season, and
    /// whose every other senior is on a long contract and on no wage: each keeper's renewal on the
    /// terms he expects is over the board's policy.
    fn club_whose_keepers_all_expire(keepers: usize) -> Game {
        let mut game = world();
        game.players.retain(|p| {
            !(p.team_id.as_deref() == Some("ai") && p.position == Position::Goalkeeper)
        });
        for other in game.players.iter_mut() {
            if other.team_id.as_deref() == Some("ai") {
                other.stage_wage(0);
            }
        }
        for i in 0..keepers {
            let mut keeper = player(
                &format!("expiring_gk{i}"),
                "ai",
                Position::Goalkeeper,
                80,
                27,
                90,
            );
            keeper.market_value = 40_000_000;
            game.players.push(keeper);
        }
        let bill = crate::finances::calc_wages(&game, "ai");
        game.teams[1].wage_budget = bill;
        game
    }

    fn renewed_keepers(game: &Game, before: &[(String, String)]) -> usize {
        before
            .iter()
            .filter(|(id, end)| contract_end(game, id) > *end)
            .count()
    }

    /// Given an AI club past its wage policy whose four keepers' contracts all end this season
    /// When its review day comes
    /// Then it renews two of them over the policy, the floor's two, and lets the others go: it
    ///      does not let all four walk on the same day and leave the emergency top-up to fill the
    ///      gap (seed 19, Real Barcelona, #1587's diagnosis)
    #[test]
    fn a_club_whose_keepers_all_expire_together_renews_the_floors_two_over_its_wage_policy() {
        let mut game = club_whose_keepers_all_expire(4);
        let before: Vec<(String, String)> = (0..4)
            .map(|i| {
                let id = format!("expiring_gk{i}");
                let end = contract_end(&game, &id);
                (id, end)
            })
            .collect();

        apply_ai_contract_decisions(&mut game, review_day());

        assert_eq!(renewed_keepers(&game, &before), 2);
    }

    /// Given four expiring keepers and money for only the two the board allows,
    /// when the best keeper is listed last, then he and the best remaining tie by id stay.
    #[test]
    fn the_best_keeper_is_renewed_even_when_listed_last() {
        let mut game = club_whose_keepers_all_expire(4);
        game.players
            .iter_mut()
            .find(|p| p.id == "expiring_gk3")
            .unwrap()
            .ovr = 85;

        assert_eq!(
            keepers_renewed_on_review_day(game),
            ["expiring_gk0", "expiring_gk3"]
        );
    }

    /// Given four equal keepers listed in reverse,
    /// when the club renews two, then the lowest ids win the tie.
    #[test]
    fn equal_keepers_are_renewed_by_id() {
        let mut game = club_whose_keepers_all_expire(4);
        game.players.reverse();

        assert_eq!(
            keepers_renewed_on_review_day(game),
            ["expiring_gk0", "expiring_gk1"]
        );
    }

    /// Given two players needed for depth but only the keeper needed for the minimum,
    /// when both ask for the last rise, then the better forward settles for his old wage.
    #[test]
    fn the_squad_minimum_comes_before_cover() {
        use crate::squad_planning::test_fixtures::found;
        let mut game = world();
        game.players.retain(|p| {
            !matches!(
                p.id.as_str(),
                "ai_Goalkeeper1" | "ai_Goalkeeper2" | "ai_Forward2" | "ai_Forward3"
            )
        });
        let defender = game
            .players
            .iter_mut()
            .find(|p| p.id == "ai_Defender0")
            .unwrap();
        defender.stage_wage(90_000);
        game.players
            .push(player("forward", "ai", Position::Forward, 75, 27, 6));
        game.players
            .push(player("keeper", "ai", Position::Goalkeeper, 50, 27, 6));
        game.teams[1].wage_budget = 100_000;
        assert_eq!(crate::finances::calc_wages(&game, "ai"), 106_000);

        apply_ai_contract_decisions(&mut game, review_day());

        assert_eq!(found(&game, "keeper").wage(), 8_000);
        assert_eq!(found(&game, "forward").contract_end(), Some("2029-06-30"));
        assert_eq!(found(&game, "forward").wage(), 1_000);
    }

    /// Given a club one keeper and one defender short of the minimum once the season ends, with two
    /// expiring keepers better than its expiring defender and room for two rises,
    /// when it renews all three, then the rises go to the best keeper and the defender.
    #[test]
    fn two_keepers_do_not_both_claim_the_one_place_the_minimum_lacks() {
        use crate::squad_planning::test_fixtures::found;
        let mut game = world();
        game.players.retain(|p| {
            !matches!(
                p.id.as_str(),
                "ai_Goalkeeper1"
                    | "ai_Goalkeeper2"
                    | "ai_Defender3"
                    | "ai_Defender4"
                    | "ai_Defender5"
            )
        });
        for n in 0..5 {
            let id = format!("cover{n}");
            game.players
                .push(player(&id, "ai", Position::Midfielder, 60, 26, 1_000));
        }
        for (id, position, ovr) in [
            ("best_keeper", Position::Goalkeeper, 70),
            ("second_keeper", Position::Goalkeeper, 65),
            ("defender", Position::Defender, 50),
        ] {
            game.players.push(player(id, "ai", position, ovr, 27, 6));
        }
        let ask = |id: &str| renewal_ask(found(&game, id), &game.teams[1], today());
        let (keepers_ask, defenders_ask) = (ask("best_keeper"), ask("defender"));
        // The wage limit is 110% of the budget: today's bill and the two rises, no more.
        let both_rises = i64::from(keepers_ask) + i64::from(defenders_ask) - 2_000;
        game.teams[1].wage_budget =
            (crate::finances::calc_wages(&game, "ai") + both_rises) * 100 / 110 + 1;

        apply_ai_contract_decisions(&mut game, review_day());

        let wage = |id: &str| found(&game, id).wage();
        assert_eq!(
            (wage("best_keeper"), wage("defender")),
            (keepers_ask, defenders_ask)
        );
        // Rounding the budget up leaves room for a coin or two.
        assert!((1_000..1_010).contains(&wage("second_keeper")));
    }

    /// Given room for one rise, a spare star forward and a third keeper needed for depth,
    /// when the club reviews both lists, then the keeper gets the rise in either order.
    #[test]
    fn the_keeper_needed_for_depth_gets_the_rise_in_either_order() {
        use crate::squad_planning::test_fixtures::found;
        let mut game = world();
        game.players.retain(|p| p.id != "ai_Goalkeeper2");
        let defender = game
            .players
            .iter_mut()
            .find(|p| p.id == "ai_Defender0")
            .unwrap();
        defender.stage_wage(87_000);
        game.players
            .push(player("forward", "ai", Position::Forward, 75, 27, 6));
        game.players
            .push(player("keeper", "ai", Position::Goalkeeper, 50, 27, 6));
        game.teams[1].wage_budget = 100_000;
        assert_eq!(crate::finances::calc_wages(&game, "ai"), 106_000);
        let mut reversed = game.clone();
        reversed.players.reverse();

        let wages = |game: &mut Game| {
            apply_ai_contract_decisions(game, review_day());
            let keeper = found(game, "keeper");
            let forward = found(game, "forward");
            assert_eq!(keeper.contract_end(), Some("2029-06-30"));
            assert_eq!(forward.contract_end(), Some("2029-06-30"));
            (keeper.wage(), forward.wage())
        };
        assert_eq!(wages(&mut game), (5_000, 1_000));
        assert_eq!(wages(&mut reversed), (5_000, 1_000));
    }

    /// Which of the four keepers of [`club_whose_keepers_all_expire`] have a longer contract after
    /// the club's review.
    fn keepers_renewed_on_review_day(mut game: Game) -> Vec<String> {
        let ends: Vec<(String, String)> = (0..4)
            .map(|i| {
                let id = format!("expiring_gk{i}");
                let end = contract_end(&game, &id);
                (id, end)
            })
            .collect();

        apply_ai_contract_decisions(&mut game, review_day());

        ends.into_iter()
            .filter(|(id, end)| contract_end(&game, id) > *end)
            .map(|(id, _)| id)
            .collect()
    }

    /// Given the same club with two other keepers on long contracts
    /// When its review day comes
    /// Then none of the four expiring keepers is renewed over the policy: the floor is met
    #[test]
    fn a_club_whose_floor_is_met_by_keepers_who_stay_keeps_to_its_wage_policy() {
        let mut game = club_whose_keepers_all_expire(4);
        for i in 0..2 {
            let mut stays = player(
                &format!("staying_gk{i}"),
                "ai",
                Position::Goalkeeper,
                60,
                27,
                1_000,
            );
            stays.stage_wage(0);
            game.players.push(stays);
        }
        let bill = crate::finances::calc_wages(&game, "ai");
        game.teams[1].wage_budget = bill;
        let before: Vec<(String, String)> = (0..4)
            .map(|i| {
                let id = format!("expiring_gk{i}");
                let end = contract_end(&game, &id);
                (id, end)
            })
            .collect();

        apply_ai_contract_decisions(&mut game, review_day());

        assert_eq!(renewed_keepers(&game, &before), 0);
    }

    /// One other forward: without him the club is below the floor, so the board
    /// lets the wage policy go — the same rule the player's own renewals use.
    #[test]
    fn a_club_goes_over_its_wage_policy_to_keep_a_player_it_needs_for_the_floor() {
        use crate::contract_wage_policy::WagePolicyVerdict;
        let mut game = over_policy_forward(1);
        assert_eq!(
            verdict_for(&game, "costly_fwd"),
            WagePolicyVerdict::OverPolicyToKeepSquadFloor
        );
        let before = contract_end(&game, "costly_fwd");

        apply_ai_contract_decisions(&mut game, review_day());

        assert!(contract_end(&game, "costly_fwd") > before);
    }

    /// Two other forwards: the club wants him for depth, but letting him go
    /// leaves it at the floor, not below it. The wage policy holds.
    #[test]
    fn a_club_at_the_floor_without_him_keeps_to_its_wage_policy() {
        use crate::contract_wage_policy::WagePolicyVerdict;
        let mut game = over_policy_forward(2);
        let seniors = crate::squad_floor::senior_counts(&game, "ai");
        assert!(needed_for_depth(
            seniors,
            "ai",
            game.players.last().unwrap()
        ));
        assert_eq!(
            verdict_for(&game, "costly_fwd"),
            WagePolicyVerdict::OverPolicy
        );
        let before = contract_end(&game, "costly_fwd");

        apply_ai_contract_decisions(&mut game, review_day());

        assert_eq!(contract_end(&game, "costly_fwd"), before);
    }

    /// Given clubs past their wage policy, one for whom a player is needed for the floor, one for
    ///       whom he is not, that one in debt, and one within it
    /// When a verdict is asked for every player in the world, at several wages, from the club's
    ///      bill and staying count found once
    /// Then each is the verdict of asking the world afresh, and all three verdicts are given
    #[test]
    fn a_verdict_from_the_clubs_facts_found_once_is_the_verdict_of_asking_afresh() {
        use crate::contract_wage_policy::{ClubWageFacts, WagePolicyVerdict, wage_policy_verdict};
        let mut verdicts = Vec::new();
        let mut in_debt = over_policy_forward(2);
        in_debt.teams[1].finance = -1;
        for game in [
            in_debt,
            over_policy_forward(1),
            over_policy_forward(2),
            club_whose_keepers_all_expire(4),
            world(),
        ] {
            let team = &game.teams[1];
            let facts = ClubWageFacts::of(&game, team, &ClubBooks::of(&game));
            for player in &game.players {
                for wage in [0, 500, 1_000, 9_000, 400_000] {
                    let afresh = wage_policy_verdict(&game, team, player, wage);
                    assert_eq!(
                        facts.verdict(team, player, wage),
                        afresh,
                        "{} at {wage}",
                        player.id
                    );
                    if !verdicts.contains(&afresh) {
                        verdicts.push(afresh);
                    }
                }
            }
        }
        for expected in [
            WagePolicyVerdict::WithinPolicy,
            WagePolicyVerdict::OverPolicyToKeepSquadFloor,
            WagePolicyVerdict::OverPolicy,
        ] {
            assert!(verdicts.contains(&expected), "{expected:?} is never given");
        }
    }

    /// Given an AI club with three keepers, one of them out on loan, when its
    /// fading fourth keeper's contract runs down, then he is kept: the keeper
    /// on loan plays for his borrower this week, so the club counts him as the
    /// squad floor does — not at all.
    #[test]
    fn a_keeper_out_on_loan_does_not_count_toward_the_depth_a_club_needs() {
        let mut game = world();
        let loaned = game
            .players
            .iter_mut()
            .find(|p| p.id == "ai_Goalkeeper2")
            .unwrap();
        loan_out(loaned, "ai", "user");
        game.players
            .push(player("old_keeper", "ai", Position::Goalkeeper, 50, 34, 90));
        let before = contract_end(&game, "old_keeper");

        apply_ai_contract_decisions(&mut game, review_day());

        assert!(contract_end(&game, "old_keeper") > before);
    }

    /// Given an AI club with three keepers at home, and a fading fourth out on loan whose contract
    ///       runs down
    /// When its review day comes
    /// Then his contract runs out: he is not one of the three, so none of them is taken off for him
    #[test]
    fn a_fading_keeper_out_on_loan_is_let_go_when_three_are_at_home() {
        let mut game = world();
        let mut keeper = player("old_keeper", "ai", Position::Goalkeeper, 50, 34, 90);
        loan_out(&mut keeper, "ai", "user");
        game.players.push(keeper);
        let before = contract_end(&game, "old_keeper");

        apply_ai_contract_decisions(&mut game, review_day());

        assert_eq!(contract_end(&game, "old_keeper"), before);
    }

    /// Given an AI club that pays its squad, a coach, and its share of a player it has lent and of
    ///       one it has borrowed
    /// When renewing a wanted player would take its bill exactly to its cap
    /// Then he is renewed
    #[test]
    fn a_renewal_that_takes_the_bill_to_the_cap_is_made() {
        assert!(is_star_renewed_with_the_bill_over_the_cap_by(0));
    }

    /// Given the same club
    /// When renewing him would take its bill one over its cap
    /// Then he is not: everyone the club pays is in the bill
    #[test]
    fn a_renewal_is_judged_against_everyone_the_club_pays() {
        assert!(!is_star_renewed_with_the_bill_over_the_cap_by(1));
    }

    fn is_star_renewed_with_the_bill_over_the_cap_by(excess: i64) -> bool {
        const BUDGET: i64 = 1_000_000;
        const CAP: i64 = 1_100_000;
        let mut game = world();
        game.teams[1].wage_budget = BUDGET;
        let star = player("star", "ai", Position::Midfielder, 75, 27, 90);
        let ask = renewal_ask(&star, &game.teams[1], today());
        let raise = i64::from(ask) - i64::from(star.wage());
        game.players.push(star);
        for (id, parent, borrower) in [("lent", "ai", "user"), ("borrowed", "user", "ai")] {
            let mut away = player(id, parent, Position::Midfielder, 60, 26, 1_000);
            loan_out(&mut away, parent, borrower);
            away.active_loan.as_mut().unwrap().wage_contribution_pct = 40;
            game.players.push(away);
        }
        let room = CAP - crate::finances::calc_wages(&game, "ai") - raise;
        game.staff.push(coach_on("ai", room + excess));
        let before = contract_end(&game, "star");

        apply_ai_contract_decisions(&mut game, review_day());

        contract_end(&game, "star") > before
    }

    fn coach_on(club: &str, wage: i64) -> Staff {
        let mut coach = Staff::new(
            "coach".to_string(),
            "Coach".to_string(),
            "Coach".to_string(),
            "1980-01-01".to_string(),
            StaffRole::Coach,
            StaffAttributes {
                coaching: 70,
                judging_ability: 50,
                judging_potential: 50,
                physiotherapy: 30,
            },
        );
        coach.team_id = Some(club.to_string());
        coach.wage = u32::try_from(wage).unwrap();
        coach
    }

    /// Given an AI club whose best player's contract ends today, and today is
    /// the club's review day, when the day is played, then he is renewed and
    /// not released: the club decides before the expiry sweep runs, or the
    /// sweep would have made him a free agent first.
    #[test]
    fn a_day_renews_a_key_player_whose_contract_ends_that_day_before_releasing_him() {
        let mut game = world();
        while game.clock.today().weekday_from_monday() != review_day() {
            game.clock.advance_days(1);
        }
        let day = game.clock.today().to_iso();
        let mut star = player("star", "ai", Position::Midfielder, 80, 27, 0);
        star.stage_contract_end(Some(day.clone()));
        game.players.push(star);

        crate::turn::process_day(&mut game);

        let star = game.players.iter().find(|p| p.id == "star").unwrap();
        assert_eq!(star.team_id.as_deref(), Some("ai"), "he was released");
        assert!(
            star.contract_end() > Some(day.as_str()),
            "his contract was not renewed"
        );
    }

    /// Given two AI clubs that review on the same day, each with a wanted player running down his
    /// contract, when the day's reviews run, then both are renewed: the first club's renewal
    /// leaves the second club's contracts where the review found them.
    #[test]
    fn two_clubs_reviewing_on_one_day_each_renew_their_own_player() {
        let mut game = world();
        let other = add_club_reviewing_with_ai(&mut game);
        game.players
            .push(player("ai_star", "ai", Position::Midfielder, 75, 27, 90));
        game.players.push(player(
            "other_star",
            &other,
            Position::Midfielder,
            75,
            27,
            90,
        ));
        let ai_before = contract_end(&game, "ai_star");
        let other_before = contract_end(&game, "other_star");

        apply_ai_contract_decisions(&mut game, review_day());

        assert!(contract_end(&game, "ai_star") > ai_before);
        assert!(contract_end(&game, "other_star") > other_before);
    }

    /// Given a wanted player on loan from one AI club to another, both reviewing on the same day,
    /// when the reviews run, then the club that holds his contract renews him; the borrower does
    /// not decide on a contract it does not hold.
    #[test]
    fn a_player_out_on_loan_is_renewed_by_the_club_that_holds_his_contract() {
        let mut game = world();
        let borrower = add_club_reviewing_with_ai(&mut game);
        let mut star = player("star", "ai", Position::Midfielder, 75, 27, 90);
        loan_out(&mut star, "ai", &borrower);
        game.players.push(star);
        let before = contract_end(&game, "star");

        apply_ai_contract_decisions(&mut game, review_day());

        let star = game.players.iter().find(|p| p.id == "star").unwrap();
        assert!(star.contract_end().unwrap() > before.as_str());
        let renewal = star.movement_history.last().unwrap();
        assert_eq!(renewal.kind, domain::player::PlayerMovementKind::Renewal);
        assert_eq!(renewal.to_team_id.as_deref(), Some("ai"));
    }

    #[test]
    fn a_contract_with_years_to_run_is_not_touched() {
        let mut game = world();
        game.players
            .push(player("star", "ai", Position::Midfielder, 75, 27, 800));
        let before = contract_end(&game, "star");

        apply_ai_contract_decisions(&mut game, review_day());

        assert_eq!(contract_end(&game, "star"), before);
    }

    /// A young player is kept for what he may become, not what he is.
    #[test]
    fn a_prospect_is_kept_whatever_his_rating() {
        let mut game = world();
        game.players
            .push(player("prospect", "ai", Position::Forward, 45, 20, 90));
        let before = contract_end(&game, "prospect");

        apply_ai_contract_decisions(&mut game, review_day());

        assert!(contract_end(&game, "prospect") > before);
    }

    /// Four years of contracts running out, one day at a time. Both clubs start
    /// alike — contracts ending across the next four years, ages spread from
    /// prospect to veteran — and only the AI club has anyone to renew them:
    /// it must still be at the squad floor at the end, while the player's club,
    /// which nobody renews for here, runs below it. No top-up is involved.
    #[test]
    fn an_ai_club_keeps_its_squad_across_seasons_by_renewing_it() {
        use crate::squad_floor::squad_shortfall;

        let mut game = world();
        for (index, player) in game.players.iter_mut().enumerate() {
            let days_left = 60 + (index as i64 * 97) % 1_400;
            player.stage_contract_end(Some(today().add_days(days_left).to_iso()));
            let age = 19 + (index as i32 * 5) % 15;
            player.date_of_birth = format!("{}-01-01", TODAY.0 - age);
        }

        for _ in 0..4 * 365 {
            let weekday = game.clock.today().weekday_from_monday();
            apply_ai_contract_decisions(&mut game, weekday);
            crate::contracts::process_contract_expiries(&mut game);
            game.clock.advance_days(1);
        }

        assert!(
            squad_shortfall(&game, "ai").is_empty(),
            "the AI club fell below the floor: {:?}",
            squad_shortfall(&game, "ai")
        );
        assert!(
            !squad_shortfall(&game, "user").is_empty(),
            "the club nobody renewed for kept its squad too, so this test proves nothing"
        );
    }

    /// Given an AI club with three keepers on long contracts, and a fourth, 34 and rated 50, whose
    ///       contract ends in 90 days
    /// When its review day comes
    /// Then his contract runs out: three other keepers already meet the planned depth of three
    #[test]
    fn a_fading_keeper_with_three_other_keepers_is_let_go() {
        let mut game = world();
        game.players
            .push(player("old_keeper", "ai", Position::Goalkeeper, 50, 34, 90));
        let before = contract_end(&game, "old_keeper");

        apply_ai_contract_decisions(&mut game, review_day());

        assert_eq!(contract_end(&game, "old_keeper"), before);
    }
    /// Given a needed veteran keeper contracted until June 2027 in December 2026
    /// When his AI club reviews renewals within its normal renewal horizon
    /// Then it chooses two years and records June 2028, rather than the same end.
    #[test]
    fn an_ai_renewal_chooses_the_shortest_length_that_extends() {
        let mut game = world();
        game.clock.current_date = Day::from_ymd(2026, 12, 31).unwrap().noon();
        game.players.retain(|p| p.id != "ai_Goalkeeper2");
        let mut keeper = player("old_keeper", "ai", Position::Goalkeeper, 50, 36, 90);
        keeper.stage_contract_end(Some("2027-06-30".to_string()));
        game.players.push(keeper);
        apply_ai_contract_decisions(&mut game, review_day());
        assert_eq!(contract_end(&game, "old_keeper"), "2028-06-30");
    }
}
