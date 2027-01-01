//! Leaf helpers shared across the contract clusters: owned-player lookups,
//! wage/tenure maths, and contract-date arithmetic. Byte-faithful extraction
//! from the original contracts.rs.

use super::*;
use crate::player_knowledge::{KnowledgeView, VisibleExpectedWage, VisibleValue};
use crate::player_tier::A_TIER_MIN_RATING;
use std::ops::RangeInclusive;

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
/// situation adds or takes off: his age, his morale, the club's standing and how long he has waited
/// for a club ([`share_still_asked`]), rounded to the nearest 500. It can be lower than his wage today.
///
/// There is no premium for how important he is or for how little of his contract is left. The
/// generator prices a player at his worth with neither, so a premium on each renewal re-priced every
/// squad above the budget set from it (#1535), and rounding up added about 4% to an average wage.
pub(crate) fn expected_wage(player: &Player, team: &Team, current_date: Day) -> u32 {
    let worth = worth_on(player, current_date);
    let share = share_still_asked(player, current_date);
    wage_asked_at_worth(worth, share, player, team, current_date)
}

/// [`expected_wage`] as far as the manager's club can tell. The range runs between the asks at the
/// two ends of the range his worth falls in, so it tells the club nothing that range does not. Where
/// the club cannot tell whether waiting brings his ask down, the range holds both answers.
///
/// A current report supplies the rating. An author's price never enters a wage request.
pub(crate) fn visible_expected_wage(
    game: &Game,
    player: &Player,
    team: &Team,
) -> VisibleExpectedWage {
    let today = game.clock.today();
    let worth = KnowledgeView::of(game).visible_worth(player);
    let shares = visible_shares(worth, player, today);
    let asked_at = |worth, share| wage_asked_at_worth(worth, share, player, team, today);
    VisibleExpectedWage {
        from: asked_at(worth.from, *shares.start()),
        to: worth.to.map(|top| asked_at(top, *shares.end())),
    }
}

/// The wage an offer to a free agent opens at: the middle of what he may ask if he holds to as much of
/// it as the club must allow for. Few of those still waiting have come down, because those who do are
/// soon signed.
pub(crate) fn opening_wage(game: &Game, player: &Player, team: &Team) -> u32 {
    let today = game.clock.today();
    let worth = KnowledgeView::of(game).visible_worth(player);
    let share = *visible_shares(worth, player, today).end();
    let asked_at = |worth| wage_asked_at_worth(worth, share, player, team, today);
    VisibleExpectedWage {
        from: asked_at(worth.from),
        to: worth.to.map(asked_at),
    }
    .middle()
}

/// The least and the most of his ask a player may hold to, for a club that sees his worth as `worth`.
/// An A-tier potential brings an ask down, and the club must not learn of one from it.
fn visible_shares(worth: VisibleValue, player: &Player, today: Day) -> RangeInclusive<f32> {
    if worth.to.is_none() {
        let share = share_still_asked(player, today);
        return share..=share;
    }
    let after_waiting = share_after_waiting(player, today);
    let is_surely_a_tier = worth.from >= worth_at_rating(player, today, A_TIER_MIN_RATING);
    after_waiting..=if is_surely_a_tier { after_waiting } else { 1.0 }
}

/// How long an A-tier free agent waits before he asks for no more than the least anyone is paid.
const DAYS_TO_THE_LEAST_ASK: i64 = 365;

/// The share of his ask a player holds to. An A-tier free agent, by rating or potential, comes down
/// in a straight line from the day he lost his club; everyone else holds to all of it.
fn share_still_asked(player: &Player, current_date: Day) -> f32 {
    if !crate::player_tier::is_a_tier(player) {
        return 1.0;
    }
    share_after_waiting(player, current_date)
}

fn share_after_waiting(player: &Player, current_date: Day) -> f32 {
    let waited = crate::without_a_club::days_without_a_club(player, current_date);
    1.0 - waited.min(DAYS_TO_THE_LEAST_ASK) as f32 / DAYS_TO_THE_LEAST_ASK as f32
}

/// What `player` would ask if he were worth `worth` and held to `share` of his ask. More of either never
/// asks less, so what he does ask always lies between the asks at two worths around his own.
fn wage_asked_at_worth(
    worth: u64,
    share: f32,
    player: &Player,
    team: &Team,
    current_date: Day,
) -> u32 {
    let age = domain::age::age_on_or_unknown(current_date.into(), &player.date_of_birth);
    let mut wage = weekly_wage_for_worth(worth) as f32;

    if age <= 27 {
        wage *= 1.05;
    } else if age >= 32 {
        wage *= 0.95;
    }

    if player.morale <= 50 {
        wage *= 1.10;
    }

    if team.reputation < 40 {
        wage *= 1.05;
    }

    round_to_nearest_500(wage * share)
}

/// `wage` to the nearest 500, a half rounding up, and never under the least anyone is paid.
fn round_to_nearest_500(wage: f32) -> u32 {
    let nearest = ((wage / 500.0).round() as u32) * 500;
    nearest.max(MINIMUM_DEFAULT_WAGE as u32)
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
pub(crate) fn renewal_ask(player: &Player, team: &Team, current_date: Day) -> u32 {
    expected_wage(player, team, current_date).max(least_a_player_asks_to_stay(player.wage()))
}

/// The wage talks are measured against: his own, or the one his worth implies when he has none.
pub(crate) fn reference_player_wage(player: &Player, current_date: Day) -> u32 {
    if player.wage() > 0 {
        return player.wage();
    }

    round_up_to_nearest_thousand(weekly_wage_for_worth(worth_on(player, current_date)))
}

pub(crate) fn expected_contract_years(player: &Player, current_date: Day) -> u32 {
    let age = domain::age::age_on_or_unknown(current_date.into(), &player.date_of_birth);

    if age <= 28 {
        return 3;
    }

    if age <= 32 {
        return 2;
    }

    1
}

/// A computer club must count a free agent it signs to fill a gap. In late
/// December the first June can already be inside its renewal horizon.
/// The user's club has no such review, even after an emergency signing.
pub(crate) fn squad_signing_years(
    player: &Player,
    current_date: Day,
    is_users_club: bool,
) -> Option<u32> {
    let expected = expected_contract_years(player, current_date);
    if is_users_club {
        return Some(expected);
    }
    (expected..=MAX_CONTRACT_YEARS).find(|&years| {
        contract_end_after(current_date, years)
            .is_some_and(|end| end.days_since(current_date) > RENEWAL_HORIZON_DAYS)
    })
}

/// Renewals honour the player's preferred length without offering an end that
/// fails to extend the existing deal.
pub(crate) fn expected_renewal_years(player: &Player, current_date: Day) -> Option<u32> {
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

pub(crate) fn remaining_contract_days(player: &Player, current_date: Day) -> i64 {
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
pub(crate) fn parse_contract_date(value: &str) -> Option<Day> {
    Day::parse_lenient(value)
}

pub(crate) fn contract_days_remaining(
    contract_end: Option<&str>,
    current_date: Day,
) -> Option<i64> {
    let contract_end_date = parse_contract_date(contract_end?)?;
    Some(contract_end_date.days_since(current_date))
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

    fn first_of_august() -> Day {
        Day::from_ymd(2026, 8, 1).unwrap()
    }

    /// Given a player just 32 rated 95 (worth 3,610,000, a wage of 18,050 a week), content, 100 days
    ///       from the end of his contract at a club of some standing
    /// When his expected wage is worked out
    /// Then it is 17,000: from 32 his age takes 5% off the 18,050, 17,147, to the nearest 500
    #[test]
    fn a_player_of_thirty_two_or_more_expects_five_percent_less() {
        let veteran = rated_and_paid("1994-01-01", 95, 100_000);

        assert_eq!(
            expected_wage(&veteran, &club_of_standing(), first_of_august()),
            17_000
        );
    }

    /// Given a 31-year-old on the same terms, a year short of the veteran discount
    /// When his expected wage is worked out
    /// Then it is 18,000: between 28 and 31 age neither adds nor takes anything from the 18,050
    #[test]
    fn a_player_in_his_prime_expects_no_age_adjustment() {
        let prime = rated_and_paid("1995-01-01", 95, 100_000);

        assert_eq!(
            expected_wage(&prime, &club_of_standing(), first_of_august()),
            18_000
        );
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
    /// Then he asks 25,000: his worth (80 squared, times 500, times 1.5 under 24, over 200) is
    ///      24,000, +5% under 28, 25,200, to the nearest 500
    #[test]
    fn an_underpaid_young_player_asks_for_what_he_is_worth() {
        let underpaid = rated_and_paid("2004-01-01", 80, 3_000);

        let ask = expected_wage(&underpaid, &club_of_standing(), first_of_august());

        assert_eq!(ask, 25_000);
    }

    /// Given 27-year-olds rated 65, 80 and 50 (worth wages of 12,675, 19,200 and 7,500), content,
    ///       100 days from the end of their contracts at a club of some standing
    /// When each is asked what he expects
    /// Then they ask 13,500, 20,000 and 8,000: the worth and the 5% for his age, to the nearest
    ///      500. No premium for how important he is (the rated 80 is worth over 2,000,000 and would
    ///      have asked 24,000), none for the end of his contract (13,500, not 14,500), and no round up
    ///      to the thousand (14,000, 21,000 and 8,000)
    #[test]
    fn a_27_year_old_asks_his_worth_and_five_percent_to_the_nearest_500() {
        let team = club_of_standing();
        let ask = |ovr| {
            expected_wage(
                &rated_and_paid("1999-01-01", ovr, 100_000),
                &team,
                first_of_august(),
            )
        };

        assert_eq!([ask(65), ask(80), ask(50)], [13_500, 20_000, 8_000]);
    }

    /// A free agent of 27 rated `ovr`, who has been without a club for `days` on 1 August 2026.
    fn free_for(days: i64, ovr: u8, potential: u8) -> Player {
        let mut agent = rated_and_paid("1999-01-01", ovr, 0);
        agent.potential = potential;
        agent.team_id = None;
        agent.free_since = Some(first_of_august().add_days(-days).to_iso());
        agent
    }

    fn asks_after(waits: [i64; 5], ovr: u8, potential: u8) -> [u32; 5] {
        waits.map(|days| {
            expected_wage(
                &free_for(days, ovr, potential),
                &club_of_standing(),
                first_of_august(),
            )
        })
    }

    /// Given a free agent rated 80 who asks 20,000 on the day he loses his club
    /// When he has waited half a year, a year less a day, a year, and two
    /// Then he asks 10,000, and from then on the 500 anyone is paid
    #[test]
    fn an_a_tier_free_agent_asks_half_after_half_a_year() {
        assert_eq!(
            asks_after([0, 182, 364, 365, 730], 80, 80),
            [20_000, 10_000, 500, 500, 500]
        );
    }

    /// Given a free agent rated 65 with a potential of 77, who asks 13,500 at first
    /// When he waits as long
    /// Then his ask falls just the same: a good potential counts like a good rating
    #[test]
    fn a_free_agent_with_a_tier_potential_asks_for_less_too() {
        assert_eq!(
            asks_after([0, 182, 364, 365, 730], 65, 77),
            [13_500, 6_500, 500, 500, 500]
        );
    }

    /// Given a free agent rated 74 with a potential of 74
    /// When a year passes, and another
    /// Then his ask is the one he began with
    #[test]
    fn a_free_agent_without_a_tier_potential_keeps_his_ask() {
        let asks = asks_after([0, 182, 364, 365, 730], 74, 74);

        assert!(asks[0] > 10_000);
        assert_eq!(asks, [asks[0]; 5]);
    }

    /// Given a free agent rated 80 whom a package author made, asking 20,000 at first
    /// When he has waited 182 days
    /// Then he asks 10,000: only the rules that take a player out of the game pass him by
    #[test]
    fn a_package_player_still_asks_for_less() {
        let mut authored = free_for(182, 80, 80);
        authored.protected_from_leaving = true;

        assert_eq!(
            expected_wage(&authored, &club_of_standing(), first_of_august()),
            10_000
        );
    }

    /// Given an unscouted free agent of 27 rated 92 who has waited half a year, worth so much that he
    ///       can only be A tier
    /// When the manager's club asks what he expects
    /// Then the range has come down with his ask and still holds it, all of it under his first ask
    #[test]
    fn the_range_a_sure_star_shows_comes_down_with_his_ask() {
        let asks_after = |days| {
            let star = free_for(days, 92, 92);
            expected_wage(&star, &club_of_standing(), first_of_august())
        };

        let range = range_shown_for(free_for(182, 92, 92));

        let top = range.to.expect("a stranger's ask is a range");
        assert!((range.from..=top).contains(&asks_after(182)), "{range:?}");
        assert!(top < asks_after(0), "{range:?}");
    }

    /// Given two free agents of 27 rated 65 who have waited half a year, one with a potential of 74 who
    ///       still asks 13,500 and one with 77 who asks 6,500
    /// When the manager's club, whose scouts have seen neither, asks what each expects
    /// Then both show one range that holds both asks, and the offer to each opens at 13,000, the middle
    ///      of what they ask without the discount: nothing gives the better potential away
    #[test]
    fn waiting_does_not_give_a_strangers_potential_away() {
        let shown = [74, 77].map(|potential| {
            let game = a_manager_and(free_for(182, 65, potential));
            let id = &game.players[0].id;
            let opening = crate::contracts::free_agent_opening_offer(&game, id);
            (
                range_shown_for(game.players[0].clone()),
                opening.expect("an opening offer").weekly_wage,
            )
        });

        let range = VisibleExpectedWage {
            from: 5_500,
            to: Some(15_500),
        };
        assert_eq!(shown, [(range, 13_000); 2]);
    }

    /// A manager at the club of standing on 1 August 2026, with `player` in the world and no table that
    /// would make a club or a player known to him.
    fn a_manager_and(player: Player) -> Game {
        let mut manager = domain::manager::Manager::new(
            "m".to_string(),
            "A".to_string(),
            "B".to_string(),
            "1980-01-01".to_string(),
            "England".to_string(),
        );
        manager.hire("club".to_string());
        let noon = first_of_august().noon().into();
        let clock = crate::clock::GameClock::new(noon);
        Game::new(
            clock,
            manager,
            vec![club_of_standing()],
            vec![player],
            vec![],
            vec![],
        )
    }

    /// Unscouted players of every rating from 1 to 99 at 16 to 40, unhappy and content, each with his
    /// age.
    fn strangers_of_every_kind() -> impl Iterator<Item = (Player, i32)> {
        (16..=40).flat_map(|age| {
            [40, 75].into_iter().flat_map(move |morale| {
                (1..=99).map(move |ovr| {
                    let mut stranger = rated_and_paid(&format!("{}-01-01", 2026 - age), ovr, 0);
                    stranger.morale = morale;
                    stranger.team_id = None;
                    (stranger, age)
                })
            })
        })
    }

    fn range_shown_for(stranger: Player) -> VisibleExpectedWage {
        let game = a_manager_and(stranger);
        visible_expected_wage(&game, &game.players[0], &club_of_standing())
    }

    /// Given an unscouted player of any rating, age and mood
    /// When the manager's club asks what he expects
    /// Then the range holds what he does ask
    #[test]
    fn a_strangers_expected_range_holds_his_ask() {
        for (stranger, age) in strangers_of_every_kind() {
            let ask = expected_wage(&stranger, &club_of_standing(), first_of_august());
            let ovr = stranger.ovr;

            let range = range_shown_for(stranger);

            let top = range.to.expect("a stranger's ask is a range");
            assert!(
                (range.from..=top).contains(&ask),
                "rated {ovr} at {age}: {ask} outside {range:?}"
            );
        }
    }

    /// Given unscouted players of one age and mood whose worth falls in one range
    /// When the manager's club asks what each expects
    /// Then all show one wage range: it tells their ratings apart no further than their worth does
    #[test]
    fn a_strangers_expected_range_tells_no_more_than_the_range_of_his_worth() {
        use crate::player_knowledge::VisibleValue;
        let mut shown = HashMap::new();
        for (stranger, age) in strangers_of_every_kind() {
            let (ovr, morale) = (stranger.ovr, stranger.morale);
            let worth = VisibleValue::range(player_worth(u32::from(ovr), age));

            let range = range_shown_for(stranger);

            let first = *shown.entry((age, morale, worth.from)).or_insert(range);
            assert_eq!(range, first, "rated {ovr} at {age}");
        }
    }

    /// Given a 27-year-old rated 65 whose contract has 700 days left, and the same player with 100
    /// When each is asked what he expects
    /// Then both ask 13,500: the end of a contract adds nothing to an ask
    #[test]
    fn the_end_of_a_contract_adds_nothing_to_the_ask() {
        let team = club_of_standing();
        let mut far = rated_and_paid("1999-01-01", 65, 100_000);
        far.stage_contract_end(Some("2028-07-01".to_string()));
        let near = rated_and_paid("1999-01-01", 65, 100_000);

        assert_eq!(
            [
                expected_wage(&far, &team, first_of_august()),
                expected_wage(&near, &team, first_of_august()),
            ],
            [13_500, 13_500]
        );
    }

    /// Given the same 27-year-old rated 65 at morale 40, and at a club of reputation 39
    /// When each is asked what he expects
    /// Then the unhappy one asks 14,500 (13,309 and 10%) and the one at the small club 14,000 (13,309
    ///      and 5%): the morale and club-standing premia stay
    #[test]
    fn morale_and_the_clubs_standing_still_move_the_ask() {
        let mut unhappy = rated_and_paid("1999-01-01", 65, 100_000);
        unhappy.morale = 40;
        let content = rated_and_paid("1999-01-01", 65, 100_000);
        let mut small_club = club_of_standing();
        small_club.reputation = 39;

        assert_eq!(
            [
                expected_wage(&unhappy, &club_of_standing(), first_of_august()),
                expected_wage(&content, &small_club, first_of_august()),
            ],
            [14_500, 14_000]
        );
    }

    /// Given the same 27-year-old, when morale crosses 50, then the premium ends at 51.
    #[test]
    fn the_wage_premium_includes_neutral_match_morale() {
        let mut player = rated_and_paid("1999-01-01", 65, 100_000);
        let asks = [49, 50, 51].map(|morale| {
            player.morale = morale;
            expected_wage(&player, &club_of_standing(), first_of_august())
        });
        assert_eq!(asks, [14_500, 14_500, 13_500]);
    }

    /// Given an open renewal, when only morale varies, then tension drops at 41 and 61.
    #[test]
    fn renewal_pressure_keeps_both_of_its_own_steps() {
        let mut player = on_the_books("1999-01-01", 10_000, 100_000);
        player.morale_core.manager_trust = 50;
        let tensions = [40, 41, 60, 61].map(|morale| {
            player.morale = morale;
            crate::contracts::renewals::build_renewal_feedback(
                &player,
                first_of_august(),
                RenewalDecision::Rejected,
                RenewalSessionStatus::Open,
                1,
                10_000,
                false,
            )
            .tension
        });
        assert_eq!(tensions, [62, 50, 50, 38]);
    }

    /// Given wages of 12,249.6 and 12,250 (either side of the halfway point between 12,000 and 12,500)
    ///       and 100
    /// When each is rounded to the nearest 500
    /// Then they come to 12,000, 12,500 and the minimum wage: the value is rounded once, so 12,249.6
    ///      does not round to 12,250 first and then up
    #[test]
    fn rounding_to_the_nearest_500_rounds_once() {
        assert_eq!(
            [
                round_to_nearest_500(12_249.6),
                round_to_nearest_500(12_250.0),
                round_to_nearest_500(100.0)
            ],
            [12_000, 12_500, MINIMUM_DEFAULT_WAGE as u32]
        );
    }

    /// Given a 33-year-old rated 62, worth 3,844 a week, and a 33-year-old rated 20, worth less than
    ///       the least anyone is paid
    /// When each is asked what he expects
    /// Then the first asks 3,500 (3,652 with the age discount) and the second the minimum, 500
    #[test]
    fn a_small_ask_is_rounded_to_the_nearest_500_and_never_below_the_minimum() {
        let team = club_of_standing();
        let ask = |ovr| {
            expected_wage(
                &rated_and_paid("1993-01-01", ovr, 100_000),
                &team,
                first_of_august(),
            )
        };

        assert_eq!([ask(62), ask(20)], [3_500, 500]);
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
            [33_750, 25_000]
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

    fn assert_days_left(today: &str, end: &str, days: Option<i64>) {
        assert_eq!(
            contract_days_remaining(Some(end), Day::parse_lenient(today).unwrap()),
            days,
            "{today} to {end}"
        );
    }

    /// Given contracts ending around February, when counting the days left, then leap day
    /// counts and an expired deal has a negative balance rather than zero.
    #[test]
    fn days_left_count_calendar_days_across_february() {
        for (today, end, days) in [
            ("2024-02-28", "2024-03-01", 2),
            ("2024-02-29", "2024-03-01", 1),
            ("2024-02-29", "2024-02-29", 0),
            ("2024-03-01", "2024-02-28", -2),
            ("2025-02-28", "2025-03-01", 1),
        ] {
            assert_days_left(today, end, Some(days));
        }
    }

    /// Given a contract end that is not in the calendar, when counting the days left,
    /// then there is no answer.
    #[test]
    fn a_contract_end_on_an_impossible_date_has_no_days_left() {
        assert_days_left("2025-02-28", "2025-02-29", None);
    }

    /// Given a contract end saved without padding, when counting the days left,
    /// then it is read as the same day.
    #[test]
    fn an_unpadded_contract_end_from_a_save_is_read_as_a_date() {
        assert_days_left("2026-06-30", "2026-7-1", Some(1));
    }
}
