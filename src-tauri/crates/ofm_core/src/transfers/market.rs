//! The daily sweep: who wants whom, and which of them gets to ask.
//!
//! This is the top of the call graph. It scores every player once, sorts the attractive ones,
//! then walks the buying clubs and lets each open at most one approach — subject to the
//! budget in `lifecycle`, which is what keeps a listed player from being buried in offers.

use super::*;

use crate::squad_floor::group_index as position_group_index;

/// Whether a club has a realistic reason to pursue a target: it isn't far below
/// the player's current club in stature, and it isn't already overloaded in the
/// player's position group.
pub(crate) fn buyer_has_genuine_interest(
    buyer_reputation: u32,
    owner_reputation: u32,
    buyer_position_depth: usize,
) -> bool {
    let reputation_deficit = owner_reputation as i32 - buyer_reputation as i32;
    reputation_deficit <= MAX_BUYER_REPUTATION_DEFICIT
        && buyer_position_depth < POSITION_GROUP_SURPLUS_THRESHOLD
}
/// Current squad depth per club and broad position group, computed once so the
/// market sweep doesn't re-scan every roster. The same count the squad floor
/// keeps, owned so the sweep can go on to move players.
pub(crate) fn squad_position_depths(game: &Game) -> std::collections::HashMap<String, [usize; 4]> {
    crate::squad_floor::registered_by_club(game)
        .into_iter()
        .map(|(team_id, depths)| (team_id.to_string(), depths))
        .collect()
}
pub(crate) fn infer_player_importance(
    player: &domain::player::Player,
    owner_team: &domain::team::Team,
) -> PlayerImportance {
    if owner_team.starting_xi_ids.iter().any(|id| id == &player.id) {
        return PlayerImportance::Key;
    }

    if player.market_value >= 1_500_000 {
        return PlayerImportance::Regular;
    }

    PlayerImportance::Fringe
}
pub(crate) fn minimum_acceptable_fee(
    current_date: Day,
    player: &domain::player::Player,
    owner_team: &domain::team::Team,
    buyer_team: &domain::team::Team,
) -> u64 {
    let mut multiplier: f64 = if player.transfer_listed { 0.8 } else { 1.2 };

    if let Some(days_remaining) = contract_days_remaining(player.contract_end(), current_date) {
        if days_remaining <= 60 {
            multiplier -= 0.25;
        } else if days_remaining <= 180 {
            multiplier -= 0.15;
        } else if days_remaining <= 365 {
            multiplier -= 0.05;
        }
    }

    match infer_player_importance(player, owner_team) {
        PlayerImportance::Key => multiplier += 0.2,
        PlayerImportance::Regular => multiplier += 0.1,
        PlayerImportance::Fringe => {}
    }

    if player.morale <= 40 {
        multiplier -= 0.05;
    }

    let openness_score = player_move_openness_score(current_date, player, owner_team, buyer_team);
    if openness_score >= 60 {
        multiplier -= 0.20;
    } else if openness_score >= 40 {
        multiplier -= 0.10;
    }

    let multiplier = multiplier.clamp(0.55, 1.6);
    ((player.market_value as f64) * multiplier).round() as u64
}
pub(crate) fn player_move_openness_score(
    current_date: Day,
    player: &domain::player::Player,
    owner_team: &domain::team::Team,
    buyer_team: &domain::team::Team,
) -> i32 {
    let mut score = 0;

    if player.morale <= 45 {
        score += 20;
    } else if player.morale <= 60 {
        score += 10;
    }

    if player.stats.appearances <= 2 {
        score += 15;
    } else if player.stats.appearances <= 5 {
        score += 8;
    }

    if let Some(days_remaining) = contract_days_remaining(player.contract_end(), current_date) {
        if days_remaining <= 180 {
            score += 20;
        } else if days_remaining <= 365 {
            score += 10;
        }
    }

    let reputation_gap = buyer_team.reputation as i32 - owner_team.reputation as i32;
    if reputation_gap >= 200 {
        score += 25;
    } else if reputation_gap >= 75 {
        score += 15;
    }

    if player.transfer_listed {
        score += 10;
    }

    score
}
pub(crate) fn apply_blocked_move_consequences(
    player: &mut domain::player::Player,
    openness_score: i32,
) {
    if openness_score < 40 {
        return;
    }

    let morale_drop = if openness_score >= 60 { 10 } else { 6 };
    player.morale = (i16::from(player.morale) - morale_drop).clamp(0, 100) as u8;
    player.morale_core.manager_trust =
        (i16::from(player.morale_core.manager_trust) - 5).clamp(0, 100) as u8;
    player.morale_core.unresolved_issue = Some(domain::player::PlayerIssue {
        category: domain::player::PlayerIssueCategory::Contract,
        severity: if openness_score >= 60 { 75 } else { 60 },
    });
}
pub(crate) fn award_leaderboard_player_ids(game: &Game) -> HashSet<String> {
    let awards = crate::season_awards::compute_season_awards(game);

    awards
        .golden_boot
        .iter()
        .chain(awards.assist_king.iter())
        .chain(awards.player_of_year.iter())
        .chain(awards.clean_sheet_king.iter())
        .chain(awards.most_appearances.iter())
        .chain(awards.young_player.iter())
        .map(|entry| entry.player_id.clone())
        .collect()
}
pub fn evaluate_transfer_market(game: &mut Game) {
    expire_stale_transfer_offers(game);
    expire_stale_loan_offers(game);
    prune_closed_offers(game);
    if !transfer_window_is_open(game) {
        return;
    }
    let mut sweep = MarketSweep::new(game);
    for buyer_id in market_buyer_ids(game) {
        sweep.visit_buyer(game, &buyer_id);
    }
}
fn market_shortlist(
    game: &Game,
    user_team_id: Option<&str>,
    current_date: Day,
    position_depths: &std::collections::HashMap<String, [usize; 4]>,
) -> Vec<MarketTarget> {
    let award_leaderboards = award_leaderboard_player_ids(game);
    let team_reputation: std::collections::HashMap<String, u32> = game
        .teams
        .iter()
        .map(|team| (team.id.clone(), team.reputation))
        .collect();
    let mut shortlist: Vec<MarketTarget> = Vec::new();
    for player in &game.players {
        let Some(owner_team_id) = player.team_id.as_deref() else {
            continue;
        };
        if player_has_pending_registration(player) {
            continue;
        }
        // An AI club at the floor in his group will not sell him, so no buyer
        // should spend its approach on him. `execute_transfer` refuses the sale
        // regardless; this keeps the refusal from costing a buyer its day. The
        // player's own club is left to decide for itself.
        let is_user_owned = Some(owner_team_id) == user_team_id;
        if !is_user_owned
            && player.squad_role == domain::player::SquadRole::Senior
            && position_depths
                .get(owner_team_id)
                .is_some_and(|depths| !crate::squad_floor::can_spare_one(*depths, &player.position))
        {
            continue;
        }
        let mut score = incoming_interest_score(current_date, player);
        if award_leaderboards.contains(&player.id) {
            score += AWARD_LEADERBOARD_INTEREST_BONUS;
        }
        if score < 35 {
            continue;
        }
        shortlist.push(MarketTarget {
            player_id: player.id.clone(),
            owner_team_id: owner_team_id.to_string(),
            is_user_owned,
            score,
            fee: suggested_incoming_fee(current_date, player),
            position_group_index: position_group_index(&player.position),
            owner_reputation: team_reputation.get(owner_team_id).copied().unwrap_or(0),
        });
    }
    // Highest appeal first; a stable sort preserves the original ordering among
    // equally appealing targets, so selection is unchanged.
    shortlist.sort_by_key(|candidate| std::cmp::Reverse(candidate.score));

    shortlist
}

fn market_buyer_ids(game: &Game) -> Vec<String> {
    let clubs = crate::ai_tactics::ai_clubs(game);
    crate::ai_tactics::in_turn(game, clubs, "transfers/buyer-order")
}

struct MarketSweep {
    user_team_id: Option<String>,
    current_date: Day,
    today: String,
    position_depths: std::collections::HashMap<String, [usize; 4]>,
    wage_bills: std::collections::HashMap<String, i64>,
    player_index: std::collections::HashMap<String, usize>,
    completed_ai_transfers: usize,
    moved_player_ids: HashSet<String>,
    new_offers_per_player: std::collections::HashMap<String, usize>,
    new_loan_offers_per_player: std::collections::HashMap<String, usize>,
    new_user_offers_today: usize,
    new_user_loan_offers_today: usize,
    approach_clubs: std::collections::HashMap<String, HashSet<String>>,
    cooled_clubs: std::collections::HashMap<String, HashSet<String>>,
    shortlist: Vec<MarketTarget>,
    reservations_by_club: std::collections::HashMap<String, i64>,
    spent_by_club: std::collections::HashMap<String, i64>,
}
impl MarketSweep {
    fn new(game: &Game) -> Self {
        let user_team_id = game.manager.team_id.clone();

        let current_date = game.clock.today();
        let today = game.clock.today().to_iso();
        let position_depths = squad_position_depths(game);
        // Every club's wage bill, read once: a buyer's check needs its own, and finding one scans
        // every player. The sweep moves players, so the two clubs of a completed transfer are
        // recounted below.
        let wage_bills = crate::finances::wage_bills_by_club(game);
        // Where each target sits in `game.players`, so the buyer's wage check need not search.
        // The sweep moves players between clubs but never adds or removes one.
        let player_index: std::collections::HashMap<String, usize> = game
            .players
            .iter()
            .enumerate()
            .map(|(index, player)| (player.id.clone(), index))
            .collect();

        let completed_ai_transfers = 0_usize;
        let moved_player_ids: HashSet<String> = HashSet::new();
        // New incoming offers opened to user players today, tracked to throttle the
        // inbox: at most one new club per player and a hard squad-wide ceiling.
        let new_offers_per_player: std::collections::HashMap<String, usize> =
            std::collections::HashMap::new();
        let new_loan_offers_per_player: std::collections::HashMap<String, usize> =
            std::collections::HashMap::new();
        let new_user_offers_today = 0_usize;
        let new_user_loan_offers_today = 0_usize;
        // Clubs already in talks for each user player, kept live rather than snapshotted so offers
        // opened earlier in today's sweep count against the ceiling too. One club is one approach,
        // so this both caps the queue and stops a club holding two approaches on the same player.
        let approach_clubs: std::collections::HashMap<String, HashSet<String>> = game
            .players
            .iter()
            .filter(|player| player.team_id.as_deref() == user_team_id.as_deref())
            .map(|player| (player.id.clone(), pending_approach_clubs(player)))
            .collect();
        // Clubs turned away recently. Unlike the queue above this is fixed for the day: a rejection
        // made today already carries its closure date, so it is in here from the next sweep onwards.
        let cooled_clubs: std::collections::HashMap<String, HashSet<String>> = game
            .players
            .iter()
            .filter(|player| player.team_id.as_deref() == user_team_id.as_deref())
            .map(|player| {
                (
                    player.id.clone(),
                    clubs_in_rebid_cooldown(player, current_date),
                )
            })
            .collect();

        let shortlist = market_shortlist(
            game,
            user_team_id.as_deref(),
            current_date,
            &position_depths,
        );
        let reservations_by_club = committed_transfer_fees_by_club(game);
        let spent_by_club = settled_transfer_spend_by_club(game);
        Self {
            user_team_id,
            current_date,
            today,
            position_depths,
            wage_bills,
            player_index,
            completed_ai_transfers,
            moved_player_ids,
            new_offers_per_player,
            new_loan_offers_per_player,
            new_user_offers_today,
            new_user_loan_offers_today,
            approach_clubs,
            cooled_clubs,
            shortlist,
            reservations_by_club,
            spent_by_club,
        }
    }
    fn offer_loan_to_user(&mut self, game: &mut Game, buyer_team: &Team) -> Option<String> {
        let buyer_id = buyer_team.id.as_str();
        let loan_offer_player_id = if let Some(user_team_id) = self.user_team_id.as_deref() {
            if self.new_user_loan_offers_today < MAX_NEW_INCOMING_USER_OFFERS_PER_DAY {
                create_incoming_user_loan_offer_if_any(
                    game,
                    user_team_id,
                    buyer_team,
                    self.wage_bills.get(buyer_id).copied().unwrap_or(0),
                    &self.today,
                    self.current_date,
                    IncomingOfferBudget {
                        new_today: &self.new_loan_offers_per_player,
                        approach_clubs: &self.approach_clubs,
                        cooled_clubs: &self.cooled_clubs,
                    },
                )
            } else {
                None
            }
        } else {
            None
        };
        if let Some(player_id) = loan_offer_player_id.as_ref() {
            *self
                .new_loan_offers_per_player
                .entry(player_id.clone())
                .or_insert(0) += 1;
            self.approach_clubs
                .entry(player_id.clone())
                .or_default()
                .insert(buyer_id.to_string());
            self.new_user_loan_offers_today += 1;
        }

        loan_offer_player_id
    }
    fn candidate_for(
        &self,
        game: &Game,
        buyer_team: &Team,
        loan_offer_player_id: Option<&str>,
    ) -> Option<MarketCandidate> {
        let buyer_id = buyer_team.id.as_str();
        let buyer_depths = self
            .position_depths
            .get(buyer_id)
            .copied()
            .unwrap_or([0; 4]);
        // The list is score-sorted, so the first target clearing this club's
        // filters is its highest-appeal eligible signing.
        // Worked out once for this buyer, and only if a target gets as far as needing it.
        let mut buyer_wage_facts: Option<BuyerWageFacts> = None;
        let committed_fees = self
            .reservations_by_club
            .get(buyer_id)
            .copied()
            .unwrap_or(0);
        let spent = self.spent_by_club.get(buyer_id).copied().unwrap_or(0);
        let chosen = self.shortlist.iter().find(|target| {
            if target.owner_team_id == buyer_id || self.moved_player_ids.contains(&target.player_id)
            {
                return false;
            }
            if loan_offer_player_id == Some(target.player_id.as_str()) {
                return false;
            }
            if target.is_user_owned {
                let budget = IncomingOfferBudget {
                    new_today: &self.new_offers_per_player,
                    approach_clubs: &self.approach_clubs,
                    cooled_clubs: &self.cooled_clubs,
                };
                if !budget.accepts(
                    &target.player_id,
                    buyer_id,
                    MAX_NEW_INCOMING_OFFERS_PER_USER_PLAYER_PER_DAY,
                ) || self.new_user_offers_today >= MAX_NEW_INCOMING_USER_OFFERS_PER_DAY
                {
                    return false;
                }
            } else if self.completed_ai_transfers >= MAX_COMPLETED_AI_TRANSFERS_PER_DAY {
                return false;
            }
            // Clubs only chase players that fit their stature and a position they
            // actually need, so a single star doesn't draw the whole division.
            if !buyer_has_genuine_interest(
                buyer_team.reputation,
                target.owner_reputation,
                buyer_depths[target.position_group_index],
            ) {
                return false;
            }
            can_afford_fee(buyer_team, target.fee, committed_fees, spent)
                && self
                    .player_index
                    .get(&target.player_id)
                    .is_some_and(|&index| {
                        let facts = buyer_wage_facts.get_or_insert_with(|| {
                            BuyerWageFacts::new(
                                WageLimit::of(game, buyer_team),
                                self.wage_bills.get(buyer_id).copied().unwrap_or(0),
                                buyer_depths,
                            )
                        });
                        buyer_can_pay_standard_wage(
                            &game.players[index],
                            buyer_team,
                            facts,
                            self.current_date,
                        )
                    })
        });

        let target = chosen?;
        Some(MarketCandidate {
            player_id: target.player_id.clone(),
            owner_team_id: target.owner_team_id.clone(),
            score: target.score,
            fee: target.fee,
        })
    }
    fn pursue_candidate(&mut self, game: &mut Game, buyer_team: &Team, candidate: MarketCandidate) {
        let buyer_id = buyer_team.id.as_str();

        if Some(candidate.owner_team_id.as_str()) == self.user_team_id.as_deref() {
            create_incoming_user_offer(game, &candidate, buyer_id, &buyer_team.name, &self.today);
            *self
                .new_offers_per_player
                .entry(candidate.player_id.clone())
                .or_insert(0) += 1;
            self.approach_clubs
                .entry(candidate.player_id.clone())
                .or_default()
                .insert(buyer_id.to_string());
            self.new_user_offers_today += 1;
            return;
        }

        if candidate.score <= 60
            || self.completed_ai_transfers >= MAX_COMPLETED_AI_TRANSFERS_PER_DAY
        {
            return;
        }

        if execute_transfer(
            game,
            &candidate.player_id,
            buyer_id,
            &candidate.owner_team_id,
            candidate.fee,
            0,
        )
        .and_then(|()| {
            close_open_offers_after_sale(game, &candidate.player_id, buyer_id, candidate.fee, None)
        })
        .is_ok()
        {
            self.moved_player_ids.insert(candidate.player_id);
            self.completed_ai_transfers += 1;
            // Only the seller is recounted: a club that has just bought has had its turn (each
            // club is a buyer once a sweep), so its new bill is never read again today, while
            // the seller may still buy and is held to the bill it has after the sale.
            self.wage_bills.insert(
                candidate.owner_team_id.clone(),
                calc_wages(game, &candidate.owner_team_id),
            );
            if this_seasons_spend_includes_date(game, &self.today) {
                let fee = i64::try_from(candidate.fee).unwrap_or(i64::MAX);
                let buyer_spent = self
                    .spent_by_club
                    .get(buyer_id)
                    .copied()
                    .unwrap_or(0)
                    .saturating_add(fee);
                let seller_spent = self
                    .spent_by_club
                    .get(&candidate.owner_team_id)
                    .copied()
                    .unwrap_or(0)
                    .saturating_sub(fee);
                self.spent_by_club.insert(buyer_id.to_string(), buyer_spent);
                self.spent_by_club
                    .insert(candidate.owner_team_id.clone(), seller_spent);
            }
        }
    }
    fn visit_buyer(&mut self, game: &mut Game, buyer_id: &str) {
        let Some(buyer_team) = game.teams.iter().find(|team| team.id == buyer_id).cloned() else {
            return;
        };
        let loan_offer_player_id = self.offer_loan_to_user(game, &buyer_team);
        if let Some(candidate) =
            self.candidate_for(game, &buyer_team, loan_offer_player_id.as_deref())
        {
            self.pursue_candidate(game, &buyer_team, candidate);
        }
    }
}
pub fn generate_incoming_transfer_offers(game: &mut Game) {
    evaluate_transfer_market(game);
}

#[cfg(test)]
mod tests {
    use super::{Game, evaluate_transfer_market, market_buyer_ids};
    use crate::transfers::tests::{acceptance_game, bargain, full_squad, make_game, make_team};
    use crate::transfers::{TransferNegotiationDecision, make_transfer_bid};
    use crate::turn::{finish_live_match_day, process_day};
    use domain::player::ActiveLoan;
    use domain::season::TransferWindowStatus;
    use rand::seq::SliceRandom;

    fn borrowing_club(bill: u32) -> Game {
        let mut game = acceptance_game("team1", false);
        game.players[0].stage_wage(10_000);
        let mut paid = game.players[1].clone();
        paid.id = "paid".into();
        paid.team_id = Some("team2".into());
        paid.stage_wage(bill);
        game.players.push(paid);
        game.teams[1].finance = -1;
        game.teams[1].wage_budget = 100_000;
        game
    }

    /// Given a borrower spending 95,000 and a proposed share of 10,000,
    /// when the window opens, then the manager gets the offer only if the borrower is out of debt.
    #[test]
    fn a_borrower_in_debt_does_not_offer_more_than_its_budget() {
        let mut game = borrowing_club(95_000);
        let mut solvent = game.clone();
        solvent.teams[1].finance = 0;

        evaluate_transfer_market(&mut game);
        evaluate_transfer_market(&mut solvent);

        assert!(game.players[0].loan_offers.is_empty());
        assert_eq!(solvent.players[0].loan_offers.len(), 1);
    }

    /// Given a borrower whose proposed share exactly fills its budget,
    /// when the manager accepts the market offer immediately, then the loan starts at that share.
    #[test]
    fn a_loan_at_the_limit_can_be_accepted_at_once() {
        let mut game = borrowing_club(90_000);
        evaluate_transfer_market(&mut game);
        let offer = game.players[0].loan_offers[0].clone();
        assert_eq!(offer.wage_contribution_pct, 100);
        crate::transfers::respond_to_loan_offer(&mut game, "player-award", &offer.id, true)
            .unwrap();
        assert_eq!(game.players[0].team_id.as_deref(), Some("team2"));
        assert_eq!(crate::finances::calc_wages(&game, "team2"), 100_000);
    }

    /// Given two equal players a borrower can afford,
    /// when it picks a loan, then the lower id gets the offer, however the players are listed.
    #[test]
    fn of_two_equal_loan_targets_the_lower_id_gets_the_offer() {
        let mut game = borrowing_club(50_000);
        let mut another = game.players[0].clone();
        another.id = "another".into();
        game.players.push(another);
        let mut reversed = game.clone();
        reversed.players.reverse();

        for mut game in [game, reversed] {
            evaluate_transfer_market(&mut game);
            let wanted: Vec<_> = game
                .players
                .iter()
                .filter(|player| !player.loan_offers.is_empty())
                .map(|player| player.id.as_str())
                .collect();
            assert_eq!(wanted, ["another"]);
        }
    }

    /// Given a costly first choice and a lower rated player whose share fits,
    /// when the borrower picks a loan, then the affordable player gets the offer.
    #[test]
    fn a_borrower_skips_an_unaffordable_first_choice() {
        let mut game = borrowing_club(95_000);
        game.players[0].ovr = 80;
        let mut spare = game.players[0].clone();
        spare.id = "spare".into();
        spare.ovr = 55;
        spare.stage_wage(5_000);
        game.players.push(spare);
        evaluate_transfer_market(&mut game);
        assert_eq!(game.players.last().unwrap().loan_offers.len(), 1);
        assert!(game.players[0].loan_offers.is_empty());
    }

    fn competing_clubs() -> Game {
        let mut game = make_game();
        game.seed = 1712;
        game.teams = vec![
            make_team("team1", "User FC", 700),
            make_team("a", "Atlas FC", 700),
            make_team("b", "Beta FC", 700),
            make_team("c", "Cobra FC", 700),
            make_team("s", "Seller FC", 400),
        ];
        game.players.clear();
        for club in ["a", "b", "c", "s"] {
            game.players.extend(full_squad(club));
        }
        for id in ["first", "second", "third"] {
            game.players.push(bargain(id, "s", 20_000));
        }
        game.league = Some(Default::default());
        game
    }

    fn turns(game: &Game) -> Vec<String> {
        market_buyer_ids(game)
    }

    fn purchases(mut game: Game) -> Vec<(String, String)> {
        evaluate_transfer_market(&mut game);
        game.league
            .unwrap()
            .transfer_log
            .into_iter()
            .map(|sale| (sale.to_team_id, sale.player_id))
            .collect()
    }

    /// Given three equal buyers, when Atlas buys first on different days of the window,
    /// then Beta and Cobra each win the last deal on at least one of those days.
    #[test]
    fn both_rivals_win_the_last_transfer_on_different_days() {
        let mut game = competing_clubs();
        let mut winners = std::collections::HashSet::new();
        for _ in 0..20 {
            let sales = purchases(game.clone());
            assert_eq!(sales.len(), 2);
            if sales[0].0 == "a" {
                winners.insert(sales[1].0.clone());
            }
            game.clock.advance_days(1);
        }
        assert!(winners.contains("b"));
        assert!(winners.contains("c"));
    }

    /// Given the same career seed and date, when the day is replayed,
    /// then the full turn order and the players bought by each club match.
    #[test]
    fn replaying_the_day_repeats_the_turns_and_purchases() {
        let game = competing_clubs();
        let replay = competing_clubs();
        let order = turns(&game);
        let sales = purchases(game);
        assert_eq!(order.len(), 4);
        assert_eq!(sales.len(), 2);
        assert_eq!(order, turns(&replay));
        assert_eq!(sales, purchases(replay));
    }

    /// Given a career seed and a date, when the market's turns are drawn, then they come from the
    /// market's own stream: under another name, a career would replay different sales.
    #[test]
    fn the_market_draws_its_turns_from_its_own_stream() {
        let game = competing_clubs();
        let today = game.clock.today().to_iso();
        let mut drawn = ["a", "b", "c", "s"];
        drawn.shuffle(&mut game.rng_for("transfers/buyer-order", &today));

        assert_eq!(turns(&game), drawn);
    }

    /// Given the same clubs on one date, when the career seed changes,
    /// then the clubs can get different turns.
    #[test]
    fn the_career_seed_affects_the_turn_order() {
        let mut game = competing_clubs();
        let original = turns(&game);
        assert!((0..8).any(|seed| {
            game.seed = seed;
            turns(&game) != original
        }));
    }

    /// Given three competing buyers, when the first buyer moves behind its rivals
    /// in the club list, then the same clubs buy the same players.
    #[test]
    fn moving_a_club_in_the_list_does_not_change_who_buys() {
        let game = competing_clubs();
        let mut reordered = game.clone();
        reordered.teams[1..4].rotate_left(1);
        let sales = purchases(game);
        assert!(!sales.is_empty());
        assert_eq!(sales, purchases(reordered));
    }

    /// Given three buyers and three affordable listings, when the market runs,
    /// then exactly two deals go through.
    #[test]
    fn the_market_stops_at_two_completed_transfers_a_day() {
        assert_eq!(purchases(competing_clubs()).len(), 2);
    }

    /// Given three buyers who prefer the listings to the user's forward,
    /// when two buy, then the remaining buyer can still bid for the forward.
    #[test]
    fn the_third_buyer_can_bid_for_the_users_player_after_two_sales() {
        let mut game = competing_clubs();
        // The seller is too far below the user's club in reputation to bid.
        let mut forward = bargain("user-forward", "team1", 20_000);
        forward.transfer_listed = false;
        game.players.push(forward);

        evaluate_transfer_market(&mut game);

        let sales = &game.league.as_ref().unwrap().transfer_log;
        assert_eq!(sales.len(), 2);
        let bids = &game.players.last().unwrap().transfer_offers;
        assert_eq!(bids.len(), 1);
        let bidder = &bids[0].from_team_id;
        assert!(matches!(bidder.as_str(), "a" | "b" | "c"));
        assert!(sales.iter().all(|sale| &sale.to_team_id != bidder));
    }

    /// Given a managed club and four other clubs, when turns are drawn,
    /// then every other club appears once and the user's club never appears.
    #[test]
    fn every_club_except_the_users_gets_one_turn() {
        let mut clubs = turns(&competing_clubs());
        clubs.sort_unstable();
        assert_eq!(clubs, ["a", "b", "c", "s"]);
    }

    /// Given two clubs after the user's top scorer, when only one new bid can reach him,
    /// then the first club drawn gets the bid and both clubs get opportunities.
    #[test]
    fn the_first_club_drawn_gets_the_days_bid_for_the_users_player() {
        let mut game = make_game();
        game.seed = 1712;
        game.teams.push(make_team("team3", "Gamma FC", 690));
        let mut bidders = std::collections::HashSet::new();
        for _ in 0..20 {
            let mut day = game.clone();
            evaluate_transfer_market(&mut day);
            let offers = &day.players[0].transfer_offers;
            assert_eq!(offers.len(), 1);
            assert_eq!(offers[0].from_team_id, turns(&game)[0]);
            bidders.insert(offers[0].from_team_id.clone());
            game.clock.advance_days(1);
        }
        assert_eq!(bidders.len(), 2);
    }

    /// `game` on 1 January 2026, after `finish` ended the day before. `player-award` is rated 50, so
    /// he is worth 1,500,000, but was stored until then at 100,000. The window is open and nobody
    /// has bid.
    fn new_years_day(mut game: Game, finish: fn(&mut Game)) -> Game {
        let eve = domain::date::Day::from_ymd(2025, 12, 31).unwrap();
        game.clock.current_date = eve.noon();
        game.players[0].ovr = 50;
        game.players[0].market_value = 100_000;

        finish(&mut game);

        game.season_context.transfer_window.status = TransferWindowStatus::Open;
        game.players[0].transfer_offers.clear();
        assert_eq!(game.players[0].id, "player-award");
        game
    }

    /// A rival's player, whom nobody wants on loan.
    fn rivals_player() -> Game {
        let mut game = acceptance_game("team2", false);
        game.players[0].loan_listed = false;
        game
    }

    /// Given a rival's player whose value is updated on 1 January
    /// When the user bids that morning what the old value would have bought him for at the dearest
    /// Then his club turns it down
    #[test]
    fn a_bid_at_the_old_value_fails_on_the_morning_of_an_update_day() {
        let mut game = new_years_day(rivals_player(), process_day);

        let outcome = make_transfer_bid(&mut game, "player-award", 160_000).unwrap();

        assert_eq!(outcome.decision, TransferNegotiationDecision::Rejected);
    }

    /// Given the same player, and a user whose live match was on 31 December
    /// When the user bids the same the next morning
    /// Then his club turns it down then too
    #[test]
    fn a_bid_at_the_old_value_fails_on_the_morning_after_a_live_match() {
        let mut game = new_years_day(rivals_player(), finish_live_match_day);

        let outcome = make_transfer_bid(&mut game, "player-award", 160_000).unwrap();

        assert_eq!(outcome.decision, TransferNegotiationDecision::Rejected);
    }

    /// Given the user's top scorer, whose value is updated on 1 January
    /// When a club bids for him that day
    /// Then it bids what he is worth
    #[test]
    fn a_club_bids_the_new_value_on_an_update_day() {
        let mut game = new_years_day(make_game(), process_day);

        evaluate_transfer_market(&mut game);

        let player = &game.players[0];
        let bids: Vec<u64> = player.transfer_offers.iter().map(|bid| bid.fee).collect();
        assert_eq!(
            bids,
            vec![crate::contracts::worth_on(player, game.clock.today())]
        );
    }

    /// Given the user's player on loan at a rival until 1 January, with an option to buy at
    ///       1,200,000, which is far above his old value and well below his new one, and a league
    ///       that starts on 20 January, so the window is open
    /// When 1 January arrives, which ends the loan
    /// Then the rival buys him
    #[test]
    fn a_loan_that_ends_on_an_update_day_is_judged_at_the_new_value() {
        let mut game = rivals_player();
        game.players[0].active_loan = Some(ActiveLoan {
            parent_team_id: "team1".into(),
            loan_team_id: "team2".into(),
            start_date: "2025-08-01".into(),
            end_date: "2026-01-01".into(),
            wage_contribution_pct: 60,
            buy_option_fee: Some(1_200_000),
            previous_seasons_minutes: 0,
            previous_seasons_appearances: 0,
            loan_start_minutes: 0,
            loan_start_appearances: 0,
            development_reported_minutes: 0,
            development_reported_appearances: 0,
        });
        let clubs = ["team1".to_string(), "team2".to_string()];
        let first_round = domain::date::Day::from_ymd(2026, 1, 20).unwrap().noon();
        let league = crate::schedule::generate_league("League", 2026, &clubs, first_round);
        game.competitions = vec![league];
        game.sync_legacy_league();

        let game = new_years_day(game, process_day);

        assert_eq!(game.players[0].team_id.as_deref(), Some("team2"));
        assert!(game.players[0].active_loan.is_none());
    }
}
