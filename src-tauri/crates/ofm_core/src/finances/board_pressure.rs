//! The board's satisfaction cost of a club's finances, charged to the manager's stint (#1523).
//!
//! One rule for the user and every AI manager:
//! - no weekly charge in a stint's first 13 weeks;
//! - after that, −2 a week at Warning and −4 at Critical, of what the board holds against him
//!   ([`FinanceHealth::held_against_the_manager`](super::FinanceHealth)): cash running short, and
//!   wages past the board's policy that the club cannot carry;
//! - all finance charges of one stint in one season, board support's included, stop at 15.
//!
//! Every manager's satisfaction is cumulative, moved match by match (#1509), so the charge comes
//! off it when it is made.

use super::FinanceHealthLevel;
use crate::game::Game;
use domain::board::{PressureCause, Stint};
use domain::date::Day;

/// A new manager is not judged on the finances he inherits for his first 13 weeks in charge.
const GRACE_DAYS: i64 = 13 * 7;
/// What the board's finance charges may cost one stint in one season, about one bad season of
/// results (maintainer ruling, 2 Dec 2026). Board support counts inside it (D-3).
pub(super) const SEASON_CAP: u32 = 15;
const WARNING_CHARGE: u8 = 2;
const CRITICAL_CHARGE: u8 = 4;

/// What the board charges this week for finances at `status`, before the grace and the cap.
fn weekly_charge(status: FinanceHealthLevel) -> u8 {
    match status {
        FinanceHealthLevel::Critical => CRITICAL_CHARGE,
        FinanceHealthLevel::Warning => WARNING_CHARGE,
        FinanceHealthLevel::Stable | FinanceHealthLevel::Watch => 0,
    }
}

/// What is left of the stint's season envelope.
fn remaining(stint: &Stint) -> u32 {
    SEASON_CAP.saturating_sub(stint.finance_used)
}

/// The most `stint` can be charged today, whatever its club's finances: nothing in the grace,
/// nothing twice on one day, never past the season's envelope. Cheap, so the club's finances are
/// only read when it is above zero.
fn chargeable_today(stint: &Stint, today: Day) -> u32 {
    let today_text = today.to_iso();
    if stint.finance_last_applied.as_deref() == Some(today_text.as_str()) {
        return 0;
    }
    let in_grace = Day::parse_lenient(&stint.started_on)
        .map(|started_on| today.days_since(started_on) < GRACE_DAYS)
        // A stint with no readable start is one the board cannot date; it gets the grace.
        .unwrap_or(true);
    if in_grace { 0 } else { remaining(stint) }
}

/// The weekly charge due from `stint` today for finances at `status`.
fn weekly_charge_due(stint: &Stint, status: FinanceHealthLevel, today: Day) -> u8 {
    let due = u32::from(weekly_charge(status)).min(chargeable_today(stint, today));
    u8::try_from(due).unwrap_or(u8::MAX)
}

fn open_stint_mut<'a>(game: &'a mut Game, club_id: &str) -> Option<&'a mut Stint> {
    game.board
        .stints
        .iter_mut()
        .find(|stint| stint.ended_on.is_none() && stint.club_id == club_id)
}

fn is_users_stint(game: &Game, stint: &Stint) -> bool {
    game.manager.team_id.as_deref() == Some(stint.club_id.as_str())
        && stint.manager_id == game.manager.id
}

/// Charges the open stint of each club whose weekly cash posted, for its finances at the status
/// `status_of` reads. Returns the user's charge, if one was made, with the status it was made at.
pub(super) fn charge_weekly_finances(
    game: &mut Game,
    posted_clubs: &std::collections::HashSet<String>,
    today: Day,
    status_of: impl Fn(&Game, &str) -> Option<FinanceHealthLevel>,
) -> Option<(FinanceHealthLevel, u8)> {
    let mut clubs: Vec<&String> = posted_clubs.iter().collect();
    clubs.sort_unstable();
    let mut users_charge = None;
    for club_id in clubs {
        let chargeable = game
            .board
            .stints
            .iter()
            .find(|stint| stint.ended_on.is_none() && stint.club_id == *club_id)
            .is_some_and(|stint| chargeable_today(stint, today) > 0);
        if !chargeable {
            continue;
        }
        let Some(status) = status_of(game, club_id) else {
            continue;
        };
        let Some(stint) = open_stint_mut(game, club_id) else {
            continue;
        };
        let due = weekly_charge_due(stint, status, today);
        if due == 0 {
            continue;
        }
        stint.finance_used += u32::from(due);
        stint.finance_last_applied = Some(today.to_iso());
        let stint = stint.clone();
        let satisfaction = if is_users_stint(game, &stint) {
            users_charge = Some((status, due));
            Some(&mut game.manager.satisfaction)
        } else {
            game.managers
                .iter_mut()
                .find(|manager| manager.id == stint.manager_id)
                .map(|manager| &mut manager.satisfaction)
        };
        if let Some(satisfaction) = satisfaction {
            let before = *satisfaction;
            *satisfaction = before.saturating_sub(due);
            let after = *satisfaction;
            record_finance_pressure(game, stint.id, before, after);
        }
    }
    users_charge
}

/// Records on stint `stint_id` what a finance charge moved its board by, from `before` to `after`.
fn record_finance_pressure(game: &mut Game, stint_id: u64, before: u8, after: u8) {
    crate::board_state::record_pressure(
        game,
        stint_id,
        PressureCause::Finance,
        i32::from(after) - i32::from(before),
        after,
    );
}

/// What board support costs the manager of `club_id` now: its 12 points, inside what is left of
/// his stint's season envelope. The grace does not waive it: asking for support is his choice.
pub(super) fn board_support_charge(game: &Game, club_id: &str, full_charge: u8) -> u8 {
    game.board
        .stints
        .iter()
        .find(|stint| stint.ended_on.is_none() && stint.club_id == club_id)
        .map_or(full_charge, |stint| {
            u8::try_from(u32::from(full_charge).min(remaining(stint))).unwrap_or(full_charge)
        })
}

/// Records board support's `charge` on the open stint of `club_id`, whose manager's board it moved
/// from `before` to `after`.
pub(super) fn record_board_support_charge(
    game: &mut Game,
    club_id: &str,
    charge: u8,
    (before, after): (u8, u8),
) {
    let Some(stint) = open_stint_mut(game, club_id) else {
        return;
    };
    stint.finance_used += u32::from(charge);
    let stint_id = stint.id;
    record_finance_pressure(game, stint_id, before, after);
}

/// Opens a new season's envelope on every open stint at `clubs`, whose season has just ended.
pub(crate) fn open_new_season_envelopes(
    game: &mut Game,
    clubs: &std::collections::HashSet<String>,
) {
    for stint in game
        .board
        .stints
        .iter_mut()
        .filter(|stint| stint.ended_on.is_none() && clubs.contains(&stint.club_id))
    {
        stint.finance_used = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(text: &str) -> Day {
        Day::parse_lenient(text).unwrap()
    }

    fn stint_started(on: &str, used: u32) -> Stint {
        Stint {
            id: 1,
            manager_id: "m".into(),
            club_id: "c".into(),
            started_on: on.into(),
            finance_used: used,
            ..Stint::default()
        }
    }

    /// Given an unpadded start in a leap year, when thirteen weeks have elapsed, then grace ends.
    #[test]
    fn a_short_stint_date_still_starts_the_grace_period() {
        let stint = stint_started("2024-1-1", 13);
        assert_eq!(chargeable_today(&stint, day("2024-03-31")), 0);
        assert_eq!(chargeable_today(&stint, day("2024-04-01")), 2);
    }

    /// Given the user at "user" and an AI manager at "b", both boards at 40 and past the grace
    /// When a Critical week is charged to both clubs
    /// Then each board loses 4 and each stint's record holds the 4 under finance
    #[test]
    fn a_finance_charge_is_recorded_under_finance_for_the_user_and_the_ai() {
        use crate::test_support::{club_in_442, game_with_user_at_user};
        let mut game = game_with_user_at_user(vec![club_in_442("user"), club_in_442("b")], vec![]);
        game.manager.satisfaction = 40;
        let mut ai = domain::manager::Manager::new(
            "ai".into(),
            "Ai".into(),
            "Manager".into(),
            "1975-01-01".into(),
            "England".into(),
        );
        ai.hire("b".into());
        ai.satisfaction = 40;
        game.managers.push(ai);
        let user_id = game.manager.id.clone();
        crate::board_state::open_stint(&mut game, &user_id, "user", "2026-01-01");
        crate::board_state::open_stint(&mut game, "ai", "b", "2026-01-01");
        let clubs: std::collections::HashSet<String> =
            ["user", "b"].into_iter().map(String::from).collect();

        charge_weekly_finances(&mut game, &clubs, day("2027-01-04"), |_, _| {
            Some(FinanceHealthLevel::Critical)
        });

        assert_eq!(game.manager.satisfaction, 36);
        for stint in &game.board.stints {
            assert_eq!(stint.pressure.finance, -4, "{}", stint.club_id);
        }
    }

    /// Given a stint that started 12 weeks and 6 days ago, at Critical finances
    /// When the weekly charge is worked out
    /// Then nothing is due: the manager is still in his first 13 weeks
    #[test]
    fn a_manager_in_his_first_thirteen_weeks_is_charged_nothing() {
        let stint = stint_started("2026-07-01", 0);

        let due = weekly_charge_due(&stint, FinanceHealthLevel::Critical, day("2026-09-29"));

        assert_eq!(due, 0);
    }

    /// Given a stint that started exactly 13 weeks ago
    /// When the weekly charge is worked out at Warning and at Critical
    /// Then the full weekly charge is due: 2 and 4
    #[test]
    fn the_charge_starts_on_the_first_day_after_thirteen_weeks() {
        let stint = stint_started("2026-07-01", 0);
        let day = day("2026-09-30");

        let due = (
            weekly_charge_due(&stint, FinanceHealthLevel::Warning, day),
            weekly_charge_due(&stint, FinanceHealthLevel::Critical, day),
        );

        assert_eq!(due, (2, 4));
    }

    /// Given a stint past its grace that has used 13 of its 15 this season
    /// When a Critical week is charged
    /// Then only the 2 left are due, and nothing once the 15 are used
    #[test]
    fn the_charge_stops_at_the_seasons_envelope() {
        let day = day("2027-01-04");

        let due = (
            weekly_charge_due(
                &stint_started("2026-07-01", 13),
                FinanceHealthLevel::Critical,
                day,
            ),
            weekly_charge_due(
                &stint_started("2026-07-01", 15),
                FinanceHealthLevel::Critical,
                day,
            ),
        );

        assert_eq!(due, (2, 0));
    }

    /// Given a stint past its grace that was already charged today
    /// When the weekly charge is worked out again the same day
    /// Then nothing more is due
    #[test]
    fn a_stint_is_not_charged_twice_on_one_day() {
        let mut stint = stint_started("2026-07-01", 4);
        stint.finance_last_applied = Some("2027-01-04".into());

        let due = weekly_charge_due(&stint, FinanceHealthLevel::Critical, day("2027-01-04"));

        assert_eq!(due, 0);
    }

    /// Given stable or watched finances past the grace
    /// When the weekly charge is worked out
    /// Then nothing is due
    #[test]
    fn stable_and_watched_finances_cost_nothing() {
        let stint = stint_started("2026-07-01", 0);
        let day = day("2027-01-04");

        let due = (
            weekly_charge_due(&stint, FinanceHealthLevel::Stable, day),
            weekly_charge_due(&stint, FinanceHealthLevel::Watch, day),
        );

        assert_eq!(due, (0, 0));
    }
}
