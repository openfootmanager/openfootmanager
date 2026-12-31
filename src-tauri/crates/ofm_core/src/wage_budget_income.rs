//! A club's wage budget follows what the club earns (#669, part c).
//!
//! The budget an AI club carried was set from what its squad is worth (`ai_wage_budget`), and the
//! player's was the player's to set, so neither answered to income: wages rose about 6% a year
//! against income that did not, and the clubs of low reputation ran their cash down without limit.
//!
//! Once for each league season a club finishes, at the rollover that follows it, its budget is now
//! `min(ceiling, max(trailing income x WAGE_SHARE, previous budget x 90%))`: the ceiling is what the
//! squad is worth for an AI club and the budget it has for the player's (so income only ever trims
//! the player's budget, never raises it), and the glide keeps a club that is far above its income
//! from falling by more than a tenth of its budget a season. Nothing here prices a renewal or a
//! signing: the board's 110% cap on a budget that follows income does that work.

use std::collections::HashMap;

use domain::date::{Day, Moment};
use domain::finance::CashKind;
use domain::league::{CompetitionFormat, League};
use domain::message::{ActionType, InboxMessage, MessageCategory, MessagePriority};

use crate::end_of_season::{RunAt, is_league_season_ended};
use crate::game::Game;

/// The share of a club's weekly income its wage budget is set to. The board's 110% cap then sits
/// at 93.5% of income. The maintainer's ruling after the harness runs of 15 Dec 2026: 70% put 28% of the
/// opening world over its cap on day one, and 95% locked the fewest clubs but left the poorest
/// decile 3M deeper in debt at season 8.
pub(crate) const WAGE_SHARE_PERCENT: i64 = 85;

/// What a budget keeps of itself each season while it is above what income supports.
pub(crate) const GLIDE_KEEPS_PERCENT: i64 = 90;

/// The trailing window, in whole weeks, and the fewest weeks of history a club's income is read
/// from: a world that has not played half a season has no income to follow.
pub(crate) const WINDOW_WEEKS: i64 = 52;
pub(crate) const SHORTEST_HISTORY_WEEKS: i64 = 26;

/// The budget `weekly_income` supports.
pub(crate) fn income_budget(weekly_income: i64) -> i64 {
    weekly_income.saturating_mul(WAGE_SHARE_PERCENT) / 100
}

/// A club's budget for the coming season: never above `ceiling`, never below what its income
/// supports nor below `GLIDE_KEEPS_PERCENT` of `previous`. With no income to read (`None`) it is
/// the ceiling.
pub(crate) fn trimmed_budget(ceiling: i64, previous: i64, weekly_income: Option<i64>) -> i64 {
    let Some(weekly_income) = weekly_income else {
        return ceiling;
    };
    let glide_floor = previous.saturating_mul(GLIDE_KEEPS_PERCENT) / 100;
    ceiling.min(glide_floor.max(income_budget(weekly_income)))
}

/// Each club's weekly income over the trailing window: the gate, prize money, sponsor deals,
/// marketing campaigns (net) and other income its journal holds for the weeks, plus its standing
/// commercial income at the rule's value now for each of them (a save upgraded mid-season has no
/// such posts for its early weeks). Empty when the game is less than half a season old, or its
/// journal does not yet hold a whole window.
pub(crate) fn weekly_income_by_club(game: &Game) -> HashMap<String, i64> {
    weekly_income_by_club_at(game, RunAt::SeasonEnd)
}

/// [`weekly_income_by_club`], also for a league that ends in the middle of the season's days.
pub(crate) fn weekly_income_by_club_at(game: &Game, at: RunAt) -> HashMap<String, i64> {
    let today = game.clock.today();
    let weeks = (today.days_since(Moment::from(game.clock.start_date).day()) / 7).min(WINDOW_WEEKS);
    if weeks < SHORTEST_HISTORY_WEEKS || !journal_covers_a_window(game, today) {
        return HashMap::new();
    }
    // Weekly finances run before the clock moves, so at a season end today's payday has not happened
    // yet: the `weeks * 7` days before today hold exactly `weeks` paydays. What is dated today is the
    // rollover's own settlement of the home gates, and counts. A league that closes at the end of a
    // day has had that day's payday, so the same days end with today.
    let first_day = match at {
        RunAt::SeasonEnd => today.add_days(-weeks * 7),
        RunAt::MidSeason => today.add_days(1 - weeks * 7),
    };
    let mut earned: HashMap<&str, i64> = HashMap::new();
    // The whole journal is read: a journal backfilled from a legacy save's ledgers is ordered club
    // by club, not by date, so an old post says nothing about what follows it.
    for post in game.cash_journal.iter() {
        let Some(date) = Day::parse_lenient(&post.date) else {
            continue;
        };
        if date < first_day || date > today {
            continue;
        }
        if let Some(amount) = earned_amount(post.kind, post.amount) {
            *earned.entry(post.club_id.as_str()).or_default() += amount;
        }
    }
    let standing = crate::finances::commercial::weekly_commercial_by_club(game);
    game.teams
        .iter()
        .map(|team| {
            let posted = earned.get(team.id.as_str()).copied().unwrap_or(0);
            let standing = standing.get(&team.id).copied().unwrap_or(0);
            (team.id.clone(), posted / weeks + standing)
        })
        .collect()
}

/// Whether the journal can be trusted for a whole window: always, unless this save's was only
/// complete from a later day than its career's first, and that day is under a window ago.
fn journal_covers_a_window(game: &Game, today: Day) -> bool {
    game.board
        .income_history_from
        .as_deref()
        .and_then(Day::parse_lenient)
        .is_none_or(|from| today.days_since(from) >= WINDOW_WEEKS * 7)
}

/// What a post adds to a club's earnings: the gate, prize money, sponsor deals and other income
/// as they came in, a marketing campaign net of its cost. The standing income is the rule's value
/// (not its posts) and a transfer, a loan, a bail-out or a wage is not earnings.
fn earned_amount(kind: CashKind, amount: i64) -> Option<i64> {
    match kind {
        CashKind::Matchday | CashKind::PrizeMoney | CashKind::Sponsorship | CashKind::Other => {
            Some(amount.max(0))
        }
        CashKind::CommercialCampaign => Some(amount),
        // Named one by one: a new kind of account is an earnings decision, not a silent no.
        CashKind::OpeningBalance
        | CashKind::PlayerWages
        | CashKind::StaffWages
        | CashKind::CommercialIncome
        | CashKind::TransferFeeOut
        | CashKind::TransferFeeIn
        | CashKind::LoanFee
        | CashKind::ContractTermination
        | CashKind::BoardSupport
        | CashKind::Facilities
        | CashKind::Upkeep => None,
    }
}

/// The clubs whose budget this rollover sets, each with the season it answers for: a club with a
/// league season that has finished and has not had a budget set for that year. The two halves of
/// a split season carry one year, so they set one budget between them. Even in older saves with
/// overlapping halves, a half still running cannot hold back a finished one. Read before the
/// rollover regenerates the competitions. A club in no league table answers to the calendar year.
pub(crate) fn clubs_due_a_budget(game: &Game) -> HashMap<String, u32> {
    let tables: Vec<&League> = if game.competitions.is_empty() {
        game.league.iter().collect()
    } else {
        game.competitions
            .iter()
            .filter(|competition| competition.rules.format == CompetitionFormat::LeagueTable)
            .collect()
    };
    let year = game.clock.today().year().unsigned_abs();
    game.teams
        .iter()
        .filter_map(|team| {
            let mut entered = tables
                .iter()
                .filter(|table| Game::club_takes_part_in(table, &team.id))
                .peekable();
            let season = if entered.peek().is_none() {
                year
            } else {
                entered
                    .filter(|table| is_league_season_ended(table))
                    .map(|table| table.season)
                    .max()?
            };
            let judged = game.board.wage_budgets_judged.get(&team.id);
            judged
                .is_none_or(|&judged| season > judged)
                .then(|| (team.id.clone(), season))
        })
        .collect()
}

/// The player's club has its wage budget trimmed to what its income supports, down only and by
/// the glide, and the board says so.
pub(crate) fn trim_users_wage_budget(game: &mut Game) {
    let Some(user_id) = game.manager.team_id.clone() else {
        return;
    };
    let Some(&season) = clubs_due_a_budget(game).get(&user_id) else {
        return;
    };
    game.board
        .wage_budgets_judged
        .insert(user_id.clone(), season);
    let income = weekly_income_by_club(game);
    let Some(&weekly_income) = income.get(&user_id) else {
        return;
    };
    let Some(team) = game.teams.iter_mut().find(|team| team.id == user_id) else {
        return;
    };
    let previous = team.wage_budget;
    let trimmed = trimmed_budget(previous, previous, Some(weekly_income));
    if trimmed >= previous {
        return;
    }
    team.wage_budget = trimmed;
    let today = game.clock.today().to_iso();
    let message =
        wage_budget_trimmed_message(&today, previous, trimmed, income_budget(weekly_income));
    crate::inbox::emit(game, message);
}

fn wage_budget_trimmed_message(
    today: &str,
    previous: i64,
    trimmed: i64,
    supported: i64,
) -> InboxMessage {
    let mut params = HashMap::new();
    params.insert("previousWageBudget".to_string(), previous.to_string());
    params.insert("wageBudget".to_string(), trimmed.to_string());
    params.insert("incomeSupports".to_string(), supported.to_string());
    InboxMessage::new(
        format!("wage_budget_trim_{today}"),
        String::new(),
        String::new(),
        String::new(),
        today.to_string(),
    )
    .with_category(MessageCategory::BoardDirective)
    .with_priority(MessagePriority::High)
    .with_sender_role("")
    .with_i18n(
        "be.msg.wageBudgetTrimmed.subject",
        "be.msg.wageBudgetTrimmed.body",
        params,
    )
    .with_sender_i18n("be.sender.boardOfDirectors", "be.role.chairman")
    .with_action(crate::finances::action(
        "view_finances",
        "",
        "be.msg.action.viewFinances",
        ActionType::NavigateTo {
            route: "/dashboard?tab=Finances".to_string(),
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::GameClock;
    use crate::finances::commercial::weekly_commercial;
    use crate::finances::post;
    use crate::world::test_fixtures::{manager_for, nation_team};
    use domain::finance::CashKind;

    // --- The rule -------------------------------------------------------------------------

    /// Given a club whose income supports far more than its squad is worth
    /// When its budget is set
    /// Then it is the ceiling: income never gives a club more than its squad (or, for the
    ///      player, the budget he has)
    #[test]
    fn income_never_raises_a_budget_past_its_ceiling() {
        assert_eq!(trimmed_budget(100_000, 100_000, Some(400_000)), 100_000);
    }

    /// Given a club whose income supports 42,500 against a budget of 100,000
    /// When its budget is set season after season
    /// Then it falls by a tenth each time: 90,000, then 81,000
    #[test]
    fn a_budget_above_what_income_supports_falls_a_tenth_a_season() {
        assert_eq!(trimmed_budget(100_000, 100_000, Some(50_000)), 90_000);
        assert_eq!(trimmed_budget(100_000, 90_000, Some(50_000)), 81_000);
    }

    /// Given a budget a little above what income supports (44,000 against 42,500), and one below it
    /// When it is set
    /// Then the first falls to what income supports (42,500, not the glide's 39,600 below it) and
    ///      the second is set to what income supports: the rule trims, it does not hold a budget down
    #[test]
    fn a_budget_comes_down_to_what_income_supports_and_no_lower() {
        assert_eq!(trimmed_budget(100_000, 44_000, Some(50_000)), 42_500);
        assert_eq!(trimmed_budget(100_000, 30_000, Some(50_000)), 42_500);
    }

    /// Given a squad ceiling below the glide
    /// When the budget is set
    /// Then the ceiling wins: a club whose squad is worth less is not held up by its old budget
    #[test]
    fn a_ceiling_below_the_glide_wins() {
        assert_eq!(trimmed_budget(60_000, 100_000, Some(50_000)), 60_000);
    }

    /// Given no income to read
    /// When the budget is set
    /// Then it is the ceiling
    #[test]
    fn with_no_income_to_read_the_budget_is_the_ceiling() {
        assert_eq!(trimmed_budget(77_000, 100_000, None), 77_000);
    }

    // --- The trailing income ---------------------------------------------------------------

    fn day(year: i32, month: u32, date: u32) -> Day {
        Day::from_ymd(year, month, date).unwrap()
    }

    /// Two clubs of reputation 600, "user" (the player's) and "ai", with a journal of a year: the
    /// game started on 1 July 2025 and it is 30 June 2026, 52 weeks on.
    fn a_year_in() -> Game {
        let clock = GameClock::new(Day::from_ymd(2025, 7, 1).unwrap().noon().into());
        let mut game = Game::new(
            clock,
            manager_for("user"),
            vec![
                nation_team("user", "England", 600),
                nation_team("ai", "England", 600),
            ],
            vec![],
            vec![],
            vec![],
        );
        game.clock.current_date = Day::from_ymd(2026, 6, 30).unwrap().noon().into();
        game
    }

    fn standing_per_week() -> i64 {
        weekly_commercial(600, None).total()
    }

    /// Given a club's gate, prize money, sponsor deal and a marketing campaign over the year, and
    ///       a transfer fee, a wage and a bail-out
    /// When its weekly income is read
    /// Then it is those four over 52 weeks plus its standing income at the rule's value; the
    ///      transfer, the wage and the bail-out are not income
    #[test]
    fn a_clubs_weekly_income_is_what_it_earned_and_not_what_it_sold_or_was_lent() {
        let mut game = a_year_in();
        post(
            &mut game,
            "ai",
            520_000,
            CashKind::Matchday,
            day(2026, 3, 1),
        )
        .unwrap();
        post(
            &mut game,
            "ai",
            104_000,
            CashKind::PrizeMoney,
            day(2026, 6, 1),
        )
        .unwrap();
        post(
            &mut game,
            "ai",
            52_000,
            CashKind::Sponsorship,
            day(2026, 1, 5),
        )
        .unwrap();
        post(
            &mut game,
            "ai",
            52_000,
            CashKind::CommercialCampaign,
            day(2026, 2, 2),
        )
        .unwrap();
        post(
            &mut game,
            "ai",
            -26_000,
            CashKind::CommercialCampaign,
            day(2026, 2, 2),
        )
        .unwrap();
        post(
            &mut game,
            "ai",
            9_999_999,
            CashKind::TransferFeeIn,
            day(2026, 2, 3),
        )
        .unwrap();
        post(
            &mut game,
            "ai",
            5_000_000,
            CashKind::BoardSupport,
            day(2026, 2, 4),
        )
        .unwrap();
        post(
            &mut game,
            "ai",
            -400_000,
            CashKind::PlayerWages,
            day(2026, 2, 5),
        )
        .unwrap();

        let income = weekly_income_by_club(&game);

        // (520,000 + 104,000 + 52,000 + 26,000) / 52 = 13,500
        assert_eq!(income["ai"], 13_500 + standing_per_week());
    }

    /// "user" with a sponsor paying 52,000 every Monday, played day by day from the career's
    /// first day until the clock reads `until`, a day not yet processed.
    fn played_until(until: Day) -> Game {
        let mut game = a_year_in();
        game.clock.current_date = game.clock.start_date;
        game.teams[0].sponsorship = Some(domain::team::Sponsorship {
            sponsor_name: "Sponsor".to_string(),
            base_value: 52_000,
            remaining_weeks: 100,
            bonus_criteria: Vec::new(),
        });
        while game.clock.today() < until {
            crate::turn::process_day(&mut game);
        }
        game
    }

    fn sponsor_income(game: &Game) -> i64 {
        let standing = crate::finances::commercial::weekly_commercial_by_club(game)["user"];
        weekly_income_by_club(game)["user"] - standing
    }

    /// Given a sponsor paid every Monday for more than a year, the last day processed a Sunday
    /// When the weekly income is read on the Monday, before that day's payments
    /// Then the 52 paydays behind it are all counted
    #[test]
    fn a_monday_rollover_reads_52_paydays() {
        let game = played_until(day(2026, 7, 6));

        assert_eq!(sponsor_income(&game), 52_000);
    }

    /// Given the same sponsor, the last day processed a Monday
    /// When the weekly income is read on the Tuesday
    /// Then it is still 52 paydays, not 53
    #[test]
    fn a_tuesday_rollover_reads_52_paydays() {
        let game = played_until(day(2026, 7, 7));

        assert_eq!(sponsor_income(&game), 52_000);
    }

    /// Given the same sponsor, and a Monday whose payments have been made
    /// When the weekly income is read at the end of that day
    /// Then it is still 52 paydays, not 53
    #[test]
    fn the_end_of_a_monday_reads_52_paydays() {
        let mut game = played_until(day(2026, 7, 7));
        game.clock.current_date = day(2026, 7, 6).noon().into();
        let standing = crate::finances::commercial::weekly_commercial_by_club(&game)["user"];

        let income = weekly_income_by_club_at(&game, RunAt::MidSeason);

        assert_eq!(income["user"] - standing, 52_000);
    }

    /// Given a home gate the rollover itself settles, dated the day it runs
    /// When the weekly income is read
    /// Then it counts
    #[test]
    fn the_gate_settled_at_the_rollover_counts() {
        let mut game = a_year_in();
        post(&mut game, "ai", 5_200, CashKind::Matchday, day(2026, 6, 30)).unwrap();

        let income = weekly_income_by_club(&game);

        assert_eq!(income["ai"], 100 + standing_per_week());
    }

    // --- How far back the journal can be trusted -----------------------------------------------

    /// Given a career a year old whose journal is only known to be complete for 363 days
    /// When the weekly income is read
    /// Then there is none to read: a partial year would read low and cut a budget for nothing
    #[test]
    fn under_a_year_of_reliable_journal_is_no_income_to_follow() {
        let mut game = a_year_in();
        game.board.income_history_from = Some("2025-07-02".to_string());

        assert!(weekly_income_by_club(&game).is_empty());
    }

    /// Given the same career with 364 days of reliable journal
    /// When the weekly income is read
    /// Then it is read
    #[test]
    fn a_year_of_reliable_journal_is_enough() {
        let mut game = a_year_in();
        game.board.income_history_from = Some("2025-07-01".to_string());

        assert_eq!(weekly_income_by_club(&game)["ai"], standing_per_week());
    }

    /// Given a journal where another club's old post comes after this club's recent gate, as a
    ///       journal backfilled from a legacy save's ledgers is ordered club by club
    /// When the weekly income is read
    /// Then the recent gate still counts
    #[test]
    fn an_old_post_after_a_recent_one_does_not_hide_it() {
        let mut game = a_year_in();
        post(&mut game, "ai", 5_200, CashKind::Matchday, day(2026, 3, 1)).unwrap();
        post(&mut game, "user", 1, CashKind::Matchday, day(2024, 1, 1)).unwrap();

        let income = weekly_income_by_club(&game);

        assert_eq!(income["ai"], 100 + standing_per_week());
    }

    /// Given a club's standing income posted for some weeks of the journal
    /// When the weekly income is read
    /// Then those posts are not counted: the rule's value stands for every week, so a save
    ///      upgraded mid-season is not read short
    #[test]
    fn the_standing_income_is_the_rules_value_not_the_posts() {
        let mut game = a_year_in();
        post(
            &mut game,
            "ai",
            77_777,
            CashKind::CommercialIncome,
            day(2026, 6, 1),
        )
        .unwrap();

        let income = weekly_income_by_club(&game);

        assert_eq!(income["ai"], standing_per_week());
    }

    /// Given a game that has been played for 25 weeks, and one for 26
    /// When the weekly income is read
    /// Then the first has none to read and the second has
    #[test]
    fn a_game_under_half_a_season_old_has_no_income_to_follow() {
        let mut young = a_year_in();
        young.clock.start_date = Day::from_ymd(2026, 1, 1).unwrap().noon().into();
        young.clock.current_date = Day::from_ymd(2026, 6, 25).unwrap().noon().into();
        let mut older = a_year_in();
        older.clock.start_date = Day::from_ymd(2026, 1, 1).unwrap().noon().into();
        older.clock.current_date = Day::from_ymd(2026, 7, 2).unwrap().noon().into();

        assert!(weekly_income_by_club(&young).is_empty());
        assert_eq!(weekly_income_by_club(&older)["ai"], standing_per_week());
    }

    // --- The player's club -----------------------------------------------------------------

    fn users_budget(game: &Game) -> i64 {
        game.teams
            .iter()
            .find(|t| t.id == "user")
            .unwrap()
            .wage_budget
    }

    fn trim_messages(game: &Game) -> Vec<&domain::message::InboxMessage> {
        game.messages
            .iter()
            .filter(|m| m.id.starts_with("wage_budget_trim_"))
            .collect()
    }

    /// Given the player's club on a budget of 200,000 a week whose income supports far less
    /// When the rollover trims it
    /// Then it falls a tenth, to 180,000, and the board says what it was, what it is and what
    ///      income supports
    #[test]
    fn the_players_budget_above_what_income_supports_falls_a_tenth_and_the_board_says_so() {
        let mut game = a_year_in();
        game.teams[0].wage_budget = 200_000;
        post(
            &mut game,
            "user",
            520_000,
            CashKind::Matchday,
            day(2026, 3, 1),
        )
        .unwrap();

        trim_users_wage_budget(&mut game);

        assert_eq!(users_budget(&game), 180_000);
        let messages = trim_messages(&game);
        assert_eq!(messages.len(), 1);
        let message = messages[0];
        assert_eq!(
            message.subject_key.as_deref(),
            Some("be.msg.wageBudgetTrimmed.subject")
        );
        assert_eq!(
            message.body_key.as_deref(),
            Some("be.msg.wageBudgetTrimmed.body")
        );
        assert_eq!(
            message.category,
            domain::message::MessageCategory::BoardDirective
        );
        let supports = income_budget(10_000 + standing_per_week());
        assert_eq!(message.i18n_params["previousWageBudget"], "200000");
        assert_eq!(message.i18n_params["wageBudget"], "180000");
        assert_eq!(message.i18n_params["incomeSupports"], supports.to_string());
    }

    /// Given the player's club whose income supports more than its budget
    /// When the rollover trims it
    /// Then nothing changes and no message is sent: income never raises the player's budget
    #[test]
    fn the_players_budget_is_never_raised_and_a_club_that_can_afford_it_is_not_told() {
        let mut game = a_year_in();
        game.teams[0].wage_budget = 10_000;
        post(
            &mut game,
            "user",
            52_000_000,
            CashKind::Matchday,
            day(2026, 3, 1),
        )
        .unwrap();

        trim_users_wage_budget(&mut game);

        assert_eq!(users_budget(&game), 10_000);
        assert!(trim_messages(&game).is_empty());
    }

    /// Given a manager with no club
    /// When the rollover trims the player's budget
    /// Then no club's budget changes
    #[test]
    fn with_no_club_there_is_no_budget_to_trim() {
        let mut game = a_year_in();
        game.manager.team_id = None;
        game.teams[0].wage_budget = 200_000;
        game.teams[1].wage_budget = 200_000;

        trim_users_wage_budget(&mut game);

        assert_eq!(game.teams[0].wage_budget, 200_000);
        assert_eq!(game.teams[1].wage_budget, 200_000);
    }

    /// Given a game under half a season old
    /// When the rollover trims the player's budget
    /// Then it is untouched and nothing is said
    #[test]
    fn a_young_game_does_not_trim_the_players_budget() {
        let mut game = a_year_in();
        game.clock.start_date = Day::from_ymd(2026, 5, 1).unwrap().noon().into();
        game.teams[0].wage_budget = 200_000;

        trim_users_wage_budget(&mut game);

        assert_eq!(users_budget(&game), 200_000);
        assert!(trim_messages(&game).is_empty());
    }
}
