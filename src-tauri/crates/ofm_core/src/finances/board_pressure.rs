//! The board's satisfaction cost of a club's finances, charged to the manager's stint (#1523).
//!
//! One rule for the user and every AI manager:
//! - no weekly charge in a stint's first 13 weeks;
//! - after that, −2 a week at Warning and −4 at Critical;
//! - all finance charges of one stint in one season, board support's included, stop at 15.
//!
//! The user's satisfaction is cumulative, so his charge is taken off it when made. An AI manager's
//! is rebuilt from his results every day (`ai_hiring::update_ai_manager_satisfaction`), so that
//! rebuild subtracts what his stint has been charged this season instead.

use super::FinanceHealthLevel;
use crate::game::Game;
use chrono::NaiveDate;
use domain::board::Stint;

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
fn chargeable_today(stint: &Stint, today: NaiveDate) -> u32 {
    let today_text = today.format("%Y-%m-%d").to_string();
    if stint.finance_last_applied.as_deref() == Some(today_text.as_str()) {
        return 0;
    }
    let in_grace = NaiveDate::parse_from_str(&stint.started_on, "%Y-%m-%d")
        .map(|started_on| (today - started_on).num_days() < GRACE_DAYS)
        // A stint with no readable start is one the board cannot date; it gets the grace.
        .unwrap_or(true);
    if in_grace { 0 } else { remaining(stint) }
}

/// The weekly charge due from `stint` today for finances at `status`.
fn weekly_charge_due(stint: &Stint, status: FinanceHealthLevel, today: NaiveDate) -> u8 {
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
    today: NaiveDate,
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
        stint.finance_last_applied = Some(today.format("%Y-%m-%d").to_string());
        let stint = stint.clone();
        if is_users_stint(game, &stint) {
            game.manager.satisfaction = game.manager.satisfaction.saturating_sub(due);
            users_charge = Some((status, due));
        }
    }
    users_charge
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

/// Records board support's `charge` on the open stint of `club_id`.
pub(super) fn record_board_support_charge(game: &mut Game, club_id: &str, charge: u8) {
    if let Some(stint) = open_stint_mut(game, club_id) {
        stint.finance_used += u32::from(charge);
    }
}

/// What the board's finance charges have cost `manager_id`'s open stint at `club_id` this season.
pub(crate) fn charged_this_season(game: &Game, manager_id: &str, club_id: &str) -> u32 {
    game.board
        .stints
        .iter()
        .find(|stint| {
            stint.ended_on.is_none() && stint.manager_id == manager_id && stint.club_id == club_id
        })
        .map_or(0, |stint| stint.finance_used)
}

/// Opens a new season's envelope on every open stint. Run once, at the season rollover.
pub(crate) fn open_new_season_envelopes(game: &mut Game) {
    for stint in game
        .board
        .stints
        .iter_mut()
        .filter(|stint| stint.ended_on.is_none())
    {
        stint.finance_used = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(text: &str) -> NaiveDate {
        NaiveDate::parse_from_str(text, "%Y-%m-%d").unwrap()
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
