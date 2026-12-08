//! Leaf helpers shared across the contract clusters: owned-player lookups,
//! wage/tenure maths, and contract-date arithmetic. Byte-faithful extraction
//! from the original contracts.rs.

use super::*;

/// The manager's club: the one a contract the manager offers is with.
pub(crate) fn managed_team(game: &Game) -> Result<&Team, String> {
    let manager_team_id = game
        .manager
        .team_id
        .as_deref()
        .ok_or(ERR_NO_TEAM_ASSIGNED.to_string())?;
    game.teams
        .iter()
        .find(|candidate| candidate.id == manager_team_id)
        .ok_or(ERR_MANAGED_TEAM_NOT_FOUND.to_string())
}

pub(crate) fn owned_player<'a>(game: &'a Game, player_id: &str) -> Result<&'a Player, String> {
    let manager_team_id = game
        .manager
        .team_id
        .as_deref()
        .ok_or(ERR_NO_TEAM_ASSIGNED.to_string())?;
    let player = game
        .players
        .iter()
        .find(|candidate| candidate.id == player_id)
        .ok_or(ERR_PLAYER_NOT_FOUND.to_string())?;

    if player.contract_club_id() != Some(manager_team_id) {
        return Err(ERR_PLAYER_NOT_OWNED_BY_CLUB.to_string());
    }

    Ok(player)
}

pub(crate) fn owned_player_index(game: &Game, player_id: &str) -> Result<usize, String> {
    let manager_team_id = game
        .manager
        .team_id
        .as_deref()
        .ok_or(ERR_NO_TEAM_ASSIGNED.to_string())?;
    let player_index = game
        .players
        .iter()
        .position(|candidate| candidate.id == player_id)
        .ok_or(ERR_PLAYER_NOT_FOUND.to_string())?;

    if game.players[player_index].contract_club_id() != Some(manager_team_id) {
        return Err(ERR_PLAYER_NOT_OWNED_BY_CLUB.to_string());
    }

    Ok(player_index)
}

pub(crate) fn backend_text_with_param(key: &str, param_name: &str, param_value: &str) -> String {
    let mut message = String::with_capacity(key.len() + param_name.len() + param_value.len() + 2);
    message.push_str(key);
    message.push('?');
    message.push_str(param_name);
    message.push('=');
    message.push_str(param_value);
    message
}

/// What a player asks a week to be kept or signed: the wage his worth now implies (rating and age,
/// never the wage he has, so asking again after a renewal gives the same ask) with what his
/// situation adds or takes off. It can be lower than his wage today.
pub(crate) fn expected_wage(player: &Player, team: &Team, current_date: NaiveDate) -> u32 {
    let age = domain::age::age_on_or_unknown(current_date, &player.date_of_birth);
    let worth = player_worth(u32::from(player.ovr), age);
    let mut wage = weekly_wage_for_worth(worth) as f32;
    let remaining_days = remaining_contract_days(player, current_date);

    if age <= 27 {
        wage *= 1.05;
    } else if age >= 32 {
        wage *= 0.95;
    }

    if player.morale <= 50 {
        wage *= 1.10;
    }

    wage *= importance_wage_multiplier(worth);

    if team.reputation < 40 {
        wage *= 1.05;
    }

    if remaining_days <= 180 {
        wage *= 1.10;
    } else if remaining_days <= 365 {
        wage *= 1.05;
    }

    round_up_to_nearest_thousand(wage.ceil() as u32)
}

/// The least a player asks to stay at his club: three quarters of the wage he has. A player
/// resists a big cut, so what he is worth now cannot take his ask lower than that in one renewal;
/// wages come down by steps, and nothing about it compounds upward.
fn least_a_player_asks_to_stay(current_wage: u32) -> u32 {
    u32::try_from((u64::from(current_wage) * 3).div_ceil(4)).unwrap_or(u32::MAX)
}

/// What a player asks to be kept: what he is worth now ([`expected_wage`]), never under three
/// quarters of his current wage. The one ask for the manager's renewals, the assistant's, and an AI
/// club's. An offer below it is refused, and a player not kept leaves for free agency when his
/// contract ends.
pub(crate) fn renewal_ask(player: &Player, team: &Team, current_date: NaiveDate) -> u32 {
    expected_wage(player, team, current_date).max(least_a_player_asks_to_stay(player.wage()))
}

pub(crate) fn reference_player_wage(player: &Player) -> u32 {
    if player.wage() > 0 {
        return player.wage();
    }

    let derived_wage = (player.market_value / MARKET_VALUE_TO_WAGE_RATIO).max(MINIMUM_DEFAULT_WAGE);

    round_up_to_nearest_thousand(derived_wage.min(u32::MAX as u64) as u32)
}

/// How much a player of `worth` asks above or below the going rate for being important to a club.
pub(crate) fn importance_wage_multiplier(worth: u64) -> f32 {
    if worth >= 2_000_000 {
        return 1.18;
    }

    if worth >= 750_000 {
        return 1.10;
    }

    if worth <= 150_000 {
        return 0.95;
    }

    1.0
}

pub(crate) fn expected_contract_years(player: &Player, current_date: NaiveDate) -> u32 {
    let age = domain::age::age_on_or_unknown(current_date, &player.date_of_birth);

    if age <= 28 {
        return 3;
    }

    if age <= 32 {
        return 2;
    }

    1
}

/// Renewals honour the player's preferred length without offering an end that
/// fails to extend the existing deal. New signings keep the age-only model.
pub(crate) fn expected_renewal_years(player: &Player, current_date: NaiveDate) -> Option<u32> {
    minimum_renewal_years(current_date, player.contract_end())
        .map(|minimum| expected_contract_years(player, current_date).max(minimum))
}

pub(crate) fn minimum_acceptable_wage(current_wage: u32) -> u32 {
    ((current_wage as f32) * 0.85).floor() as u32
}

/// An offer under two thirds of what he asks is an insult. The yardstick is his ask alone: a
/// player paid more than he is worth does not call an offer at his ask an insult.
pub(crate) fn is_insulting_wage_offer(expected_wage: u32, offered_wage: u32) -> bool {
    let insulting_floor = ((expected_wage as f32) * 0.65).floor() as u32;

    offered_wage < insulting_floor
}

pub(crate) fn remaining_contract_days(player: &Player, current_date: NaiveDate) -> i64 {
    contract_days_remaining(player.contract_end(), current_date)
        .unwrap_or(0)
        .max(0)
}

pub(crate) fn round_up_to_nearest_thousand(value: u32) -> u32 {
    if value == 0 {
        return 0;
    }

    value.div_ceil(1000) * 1000
}

/// A contract date as stored: `"YYYY-MM-DD"`, or nothing if it is not one.
///
/// Dates are plain strings on the wire and in saves, so every reader parses them;
/// this is the one place that says how.
pub(crate) fn parse_contract_date(value: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(value, "%Y-%m-%d").ok()
}

pub(crate) fn contract_days_remaining(
    contract_end: Option<&str>,
    current_date: NaiveDate,
) -> Option<i64> {
    let contract_end_date = parse_contract_date(contract_end?)?;
    Some((contract_end_date - current_date).num_days())
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::player::{PlayerAttributes, Position};

    fn on_the_books(born: &str, weekly_wage: u32, market_value: u64) -> Player {
        let mut player = Player::new(
            "p".to_string(),
            "P".to_string(),
            "P".to_string(),
            born.to_string(),
            "England".to_string(),
            Position::Midfielder,
            PlayerAttributes {
                pace: 60,
                stamina: 60,
                strength: 60,
                agility: 60,
                passing: 60,
                shooting: 60,
                tackling: 60,
                dribbling: 60,
                defending: 60,
                positioning: 60,
                vision: 60,
                decisions: 60,
                composure: 60,
                aggression: 60,
                teamwork: 60,
                leadership: 60,
                handling: 30,
                reflexes: 30,
                aerial: 60,
            },
        );
        player.stage_wage(weekly_wage);
        // A hundred days left on 2026-08-01: inside the six months that add a tenth.
        player.stage_contract_end(Some("2026-11-09".to_string()));
        player.market_value = market_value;
        player.morale = 75;
        player
    }

    fn club_of_standing() -> Team {
        let mut team = Team::new(
            "club".to_string(),
            "Club".to_string(),
            "CLB".to_string(),
            "England".to_string(),
            "Town".to_string(),
            "Ground".to_string(),
            20_000,
        );
        team.reputation = 50;
        team
    }

    fn first_of_august() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 8, 1).unwrap()
    }

    /// Given a player just 32 rated 95 (worth 3,610,000, a wage of 18,050 a week), content, 100 days
    ///       from the end of his contract at a club of some standing
    /// When his expected wage is worked out
    /// Then it is 23,000: from 32 his age takes 5% off, and his worth adds 18% and the tenth his
    ///      expiring contract adds
    #[test]
    fn a_player_of_thirty_two_or_more_expects_five_percent_less() {
        let veteran = rated_and_paid("1994-01-01", 95, 100_000);

        assert_eq!(
            expected_wage(&veteran, &club_of_standing(), first_of_august()),
            23_000
        );
    }

    /// Given a 31-year-old on the same terms, a year short of the veteran discount
    /// When his expected wage is worked out
    /// Then it is 24,000: between 28 and 31 age neither adds nor takes anything
    #[test]
    fn a_player_in_his_prime_expects_no_age_adjustment() {
        let prime = rated_and_paid("1995-01-01", 95, 100_000);

        assert_eq!(
            expected_wage(&prime, &club_of_standing(), first_of_august()),
            24_000
        );
    }

    /// Given squad players valued 400,000, 150,000 and 150,001
    /// When their importance to the club is weighed for wage demands
    /// Then the 400,000 and 150,001 players carry no premium or discount, and the 150,000 one
    ///      takes 5% less
    #[test]
    fn a_squad_player_valued_between_150k_and_750k_carries_no_importance_premium_or_discount() {
        let multiplier = importance_wage_multiplier;

        assert_eq!(
            [
                multiplier(400_000),
                multiplier(150_001),
                multiplier(150_000)
            ],
            [1.0, 1.0, 0.95]
        );
    }

    /// Given squad players valued 750,000 and 749,999
    /// When their importance to the club is weighed for wage demands
    /// Then the 750,000 player is an important one, asking 10% more, and the 749,999 one is not
    #[test]
    fn a_player_valued_750k_or_more_carries_a_ten_percent_importance_premium() {
        let multiplier = importance_wage_multiplier;

        assert_eq!([multiplier(750_000), multiplier(749_999)], [1.10, 1.0]);
    }

    /// A player of `ovr` born on `born`, content, 100 days from the end of his contract on 2026-08-01
    /// and paid `weekly_wage`. His stored market value is left at 0 on purpose: a renewal reads
    /// what he is worth now, from his rating and age.
    fn rated_and_paid(born: &str, ovr: u8, weekly_wage: u32) -> Player {
        let mut player = on_the_books(born, weekly_wage, 0);
        player.ovr = ovr;
        player
    }

    /// Given two players of the same rating and age, one paid 5,000 a week and one paid 80,000
    /// When each is asked what he expects at renewal
    /// Then both ask the same: the ask is worked from what he is worth, not from the wage he has
    #[test]
    fn a_renewal_ask_does_not_depend_on_the_wage_the_player_has() {
        let underpaid = rated_and_paid("1996-01-01", 70, 5_000);
        let overpaid = rated_and_paid("1996-01-01", 70, 80_000);

        let asks = [
            expected_wage(&underpaid, &club_of_standing(), first_of_august()),
            expected_wage(&overpaid, &club_of_standing(), first_of_august()),
        ];

        assert_eq!(asks[0], asks[1]);
    }

    /// Given a player who is renewed at exactly what he asked
    /// When he is asked again on the same terms (a year later his rating and age are the same)
    /// Then he asks the same wage: a renewal does not raise the next ask
    #[test]
    fn asking_again_after_a_renewal_gives_the_same_ask() {
        let mut player = rated_and_paid("1996-01-01", 70, 12_000);
        let first = expected_wage(&player, &club_of_standing(), first_of_august());

        player.stage_wage(first);
        let second = expected_wage(&player, &club_of_standing(), first_of_august());

        assert_eq!(second, first);
    }

    /// Given a 30-year-old rated 60 paid 100,000 a week, far above what he is worth
    /// When he is asked what he is worth
    /// Then it is less than he is paid now: a worth can fall as well as rise
    #[test]
    fn an_overpaid_player_asks_less_than_he_has() {
        let overpaid = rated_and_paid("1996-01-01", 60, 100_000);

        let ask = expected_wage(&overpaid, &club_of_standing(), first_of_august());

        assert!(ask < 100_000, "he asked {ask}");
    }

    /// Given a 22-year-old rated 80 paid 3,000 a week, far below what he is worth
    /// When he is asked what he expects at renewal
    /// Then he asks 33,000: his worth (80 squared, times 500, times 1.5 under 24, over 200) is
    ///      24,000, +5% under 28, +18% for a value of 2,000,000 or more, +10% with under 180 days
    ///      left, rounded up to the thousand
    #[test]
    fn an_underpaid_young_player_asks_for_what_he_is_worth() {
        let underpaid = rated_and_paid("2004-01-01", 80, 3_000);

        let ask = expected_wage(&underpaid, &club_of_standing(), first_of_august());

        assert_eq!(ask, 33_000);
    }

    /// Given a 30-year-old rated 60 paid 100,000 a week, whose ask (three quarters of that) is
    ///       below what he has
    /// When he is offered exactly what he asks, for the length he expects
    /// Then he accepts: no pay-cut floor is set above what he himself asks
    #[test]
    fn a_player_accepts_an_offer_at_his_ask_even_when_it_is_below_his_wage() {
        let player = rated_and_paid("1996-01-01", 60, 100_000);
        let team = club_of_standing();
        let ask = renewal_ask(&player, &team, first_of_august());
        let years = expected_renewal_years(&player, first_of_august()).expect("he can extend");
        let offer = crate::contracts::RenewalOffer {
            weekly_wage: ask,
            contract_years: years,
        };

        let outcome =
            crate::contracts::evaluate_renewal_offer(&player, &team, first_of_august(), &offer);

        assert_eq!(
            outcome.decision,
            crate::contracts::RenewalDecision::Accepted
        );
    }

    /// Given a 33-year-old rated 62 on 45,000 a week, far more than he is worth (his worth asks
    ///       about 5,000), 100 days from the end of his contract
    /// When he is asked what he wants to stay
    /// Then it is 33,750, three quarters of his wage, and a player worth more than that asks his worth
    #[test]
    fn a_player_asks_at_least_three_quarters_of_his_wage_to_stay() {
        let overpaid = rated_and_paid("1993-01-01", 62, 45_000);
        let underpaid = rated_and_paid("2004-01-01", 80, 3_000);
        let team = club_of_standing();

        assert_eq!(
            [
                renewal_ask(&overpaid, &team, first_of_august()),
                renewal_ask(&underpaid, &team, first_of_august()),
            ],
            [33_750, 33_000]
        );
    }

    /// Given a 33-year-old rated 62 on 45,000 a week, far more than he is worth (his worth asks
    ///       about 5,000), 100 days from the end of his contract
    /// When he is offered 20,000 for the year he expects
    /// Then he turns it down as an insult and does not stay: a player resists a big cut, and asks at
    ///      least three quarters of what he has (33,750), so 20,000 is under two thirds of his ask
    #[test]
    fn a_player_resists_a_big_pay_cut_at_renewal() {
        let player = rated_and_paid("1993-01-01", 62, 45_000);
        let offer = crate::contracts::RenewalOffer {
            weekly_wage: 20_000,
            contract_years: 1,
        };

        let outcome = crate::contracts::evaluate_renewal_offer(
            &player,
            &club_of_standing(),
            first_of_august(),
            &offer,
        );

        assert_eq!(
            outcome.decision,
            crate::contracts::RenewalDecision::Rejected
        );
    }

    /// Given the same 33-year-old on 45,000
    /// When he is offered 33,750, three quarters of his wage, for the year he expects
    /// Then he accepts: a cut he can bear is a cut he takes, and nothing asks him for more
    #[test]
    fn a_player_takes_a_cut_to_three_quarters_of_his_wage_at_renewal() {
        let player = rated_and_paid("1993-01-01", 62, 45_000);
        let offer = crate::contracts::RenewalOffer {
            weekly_wage: 33_750,
            contract_years: 1,
        };

        let outcome = crate::contracts::evaluate_renewal_offer(
            &player,
            &club_of_standing(),
            first_of_august(),
            &offer,
        );

        assert_eq!(
            outcome.decision,
            crate::contracts::RenewalDecision::Accepted
        );
    }
}
