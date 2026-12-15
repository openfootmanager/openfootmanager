//! What each club earns and spends in a season, read from the cash journal (#669, #670).
//!
//! Measurement only: nothing here judges the numbers. Money is read only from `Game::cash_journal`,
//! the append-only record of every movement, so the report cannot agree with a bug by sharing its
//! arithmetic. A season's rows are the posts made since the last season ended (the rollover's prize
//! money belongs to the season it closes), per club and per kind. The clubs are grouped by whether
//! they play in the player's own league, because the gate is read from that league alone (#669), and
//! the player's own club is a row of its own.

use std::collections::HashMap;

use domain::finance::CashKind;
use domain::league::{CompetitionScope, CompetitionType};
use ofm_core::end_of_season::EndOfSeasonSummary;
use ofm_core::game::Game;

use crate::driver::SeasonObserver;

/// The kinds of money in, in the order the report lists them. `TransferFeeIn` and `BoardSupport` are
/// not earnings: a sale of a player and a bail-out.
pub const INCOME_KINDS: [CashKind; 8] = [
    CashKind::Matchday,
    CashKind::Sponsorship,
    CashKind::CommercialIncome,
    CashKind::CommercialCampaign,
    CashKind::PrizeMoney,
    CashKind::Other,
    CashKind::TransferFeeIn,
    CashKind::BoardSupport,
];

/// Where a club plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClubGroup {
    /// The player's own club.
    User,
    /// An AI club in the player's own league, the one the gate reads.
    AiInUsersLeague,
    /// An AI club in any other league.
    AiElsewhere,
}

/// One club's season in the journal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClubSeason {
    pub club_id: String,
    pub group: ClubGroup,
    /// Every post of the season, summed by kind (income positive, expense negative).
    pub by_kind: HashMap<CashKind, i64>,
    /// Its cash when the season ended.
    pub closing_cash: i64,
    /// Its reputation when the season ended.
    pub reputation: u32,
    /// Its division's `priority`: a running counter across the world's competitions, which tells
    /// divisions apart and is NOT the tier (the tier is the rank of the priority within a country).
    pub division_priority: u32,
}

impl ClubSeason {
    pub fn of(&self, kind: CashKind) -> i64 {
        self.by_kind.get(&kind).copied().unwrap_or(0)
    }

    /// What the club earned from playing and selling: the gate, sponsors, campaigns, prize money and
    /// the rest, with no transfer fee and no bail-out in it.
    pub fn operating_income(&self) -> i64 {
        [
            CashKind::Matchday,
            CashKind::Sponsorship,
            CashKind::CommercialIncome,
            CashKind::PrizeMoney,
            CashKind::Other,
        ]
        .iter()
        .map(|kind| self.of(*kind).max(0))
        .sum::<i64>()
            + self.of(CashKind::CommercialCampaign)
    }

    /// What it paid its players and staff, positive.
    pub fn wages(&self) -> i64 {
        -(self.of(CashKind::PlayerWages) + self.of(CashKind::StaffWages))
    }

    /// What it paid to keep the ground and the facilities, positive.
    pub fn upkeep(&self) -> i64 {
        -(self.of(CashKind::Facilities) + self.of(CashKind::Upkeep))
    }

    /// Operating income less wages and upkeep: what the club made from football itself.
    pub fn operating_result(&self) -> i64 {
        self.operating_income() - self.wages() - self.upkeep()
    }

    /// The wage bill over the operating income; `None` for a club with no income.
    pub fn wage_to_revenue(&self) -> Option<f64> {
        let income = self.operating_income();
        (income > 0).then(|| self.wages() as f64 / income as f64)
    }
}

/// The league the player's club plays in, as the ids of its clubs; empty with no such league.
fn users_league(game: &Game) -> Vec<&str> {
    let Some(user) = game.manager.team_id.as_deref() else {
        return Vec::new();
    };
    game.competitions
        .iter()
        .filter(|c| c.kind == CompetitionType::League && c.scope == CompetitionScope::Domestic)
        .find(|c| c.participant_ids.iter().any(|id| id == user))
        .map(|c| c.participant_ids.iter().map(String::as_str).collect())
        .unwrap_or_default()
}

/// Where each club played and in which group, as `(club id, group, division priority)`, in the
/// order the divisions list them. Taken before a rollover, which moves clubs between divisions: a
/// promoted club's season is the old division's, and so is its row.
pub struct Membership(Vec<(String, ClubGroup, u32)>);

/// Every club in a domestic league, as it is now.
pub fn membership(game: &Game) -> Membership {
    let user = game.manager.team_id.as_deref();
    let in_users_league = users_league(game);
    let mut members = Vec::new();
    let mut seen: std::collections::HashSet<&str> = std::collections::HashSet::new();
    for division in game
        .competitions
        .iter()
        .filter(|c| c.kind == CompetitionType::League && c.scope == CompetitionScope::Domestic)
    {
        for team_id in &division.participant_ids {
            if !game.teams.iter().any(|team| &team.id == team_id) || !seen.insert(team_id.as_str())
            {
                continue;
            }
            let group = if user == Some(team_id.as_str()) {
                ClubGroup::User
            } else if in_users_league.contains(&team_id.as_str()) {
                ClubGroup::AiInUsersLeague
            } else {
                ClubGroup::AiElsewhere
            };
            members.push((team_id.clone(), group, division.priority));
        }
    }
    Membership(members)
}

/// Every club in a domestic league, with the journal's posts from `from` on summed by kind.
pub fn season_rows(game: &Game, from: usize) -> Vec<ClubSeason> {
    season_rows_in(game, from, &membership(game))
}

/// [`season_rows`] for the clubs and divisions of `membership`, which is read from the game before a
/// rollover, with the posts, cash and reputation read from the game after it.
pub fn season_rows_in(game: &Game, from: usize, membership: &Membership) -> Vec<ClubSeason> {
    let mut by_club: HashMap<&str, HashMap<CashKind, i64>> = HashMap::new();
    for post in game.cash_journal.iter().skip(from) {
        if post.kind != CashKind::OpeningBalance {
            *by_club
                .entry(post.club_id.as_str())
                .or_default()
                .entry(post.kind)
                .or_default() += post.amount;
        }
    }
    let mut rows = Vec::new();
    for (team_id, group, division_priority) in &membership.0 {
        let Some(team) = game.teams.iter().find(|team| &team.id == team_id) else {
            continue;
        };
        rows.push(ClubSeason {
            club_id: team.id.clone(),
            group: *group,
            by_kind: by_club.remove(team.id.as_str()).unwrap_or_default(),
            closing_cash: team.finance,
            reputation: team.reputation,
            division_priority: *division_priority,
        });
    }
    rows
}

/// The rows after each season's rollover, in order.
#[derive(Default)]
pub struct EconomyLog {
    pub after_each_season: Vec<Vec<ClubSeason>>,
    /// How many posts of the journal earlier seasons have already used.
    seen: usize,
    /// Who played where, taken before the rollover.
    membership: Option<Membership>,
}

impl SeasonObserver for EconomyLog {
    fn on_before_rollover(&mut self, game: &Game, _season: u32) {
        self.membership = Some(membership(game));
    }

    fn on_season_end(&mut self, game: &Game, _summary: &EndOfSeasonSummary, _season: u32) {
        let played_in = self.membership.take().unwrap_or_else(|| membership(game));
        self.after_each_season
            .push(season_rows_in(game, self.seen, &played_in));
        self.seen = game.cash_journal.len();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{NaiveDate, TimeZone, Utc};
    use domain::league::League;
    use domain::manager::Manager;
    use domain::team::Team;
    use ofm_core::clock::GameClock;
    use ofm_core::finances::post;

    fn day() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 9, 5).unwrap()
    }

    /// Clubs "user" and "mate" in the player's division, "far" and "away" in another.
    fn game() -> Game {
        let team = |id: &str| {
            let mut team = Team::new(
                id.to_string(),
                id.to_string(),
                id.to_string(),
                "England".to_string(),
                "City".to_string(),
                "Ground".to_string(),
                10_000,
            );
            team.finance = 100_000;
            team
        };
        let mut manager = Manager::new(
            "mgr".to_string(),
            "Una".to_string(),
            "User".to_string(),
            "1980-01-01".to_string(),
            "England".to_string(),
        );
        manager.hire("user".to_string());
        let mut game = Game::new(
            GameClock::new(Utc.with_ymd_and_hms(2026, 8, 1, 12, 0, 0).unwrap()),
            manager,
            vec![team("user"), team("mate"), team("far"), team("away")],
            vec![],
            vec![],
            vec![],
        );
        game.competitions = vec![
            League::new(
                "one".to_string(),
                "one".to_string(),
                2026,
                &["user".to_string(), "mate".to_string()],
            ),
            League::new(
                "two".to_string(),
                "two".to_string(),
                2026,
                &["far".to_string(), "away".to_string()],
            ),
        ];
        game
    }

    /// Given clubs in the player's league and in another, with gate, sponsor and wage posts
    /// When the season's rows are read
    /// Then each club has its posts summed by kind, in the group of its league
    #[test]
    fn each_club_is_summed_by_kind_in_the_group_of_its_league() {
        let mut game = game();
        post(&mut game, "user", 9_000, CashKind::Matchday, day()).unwrap();
        post(&mut game, "mate", 7_000, CashKind::Matchday, day()).unwrap();
        post(&mut game, "mate", 3_000, CashKind::Sponsorship, day()).unwrap();
        post(&mut game, "mate", -4_000, CashKind::PlayerWages, day()).unwrap();
        post(&mut game, "far", -6_000, CashKind::PlayerWages, day()).unwrap();

        let rows = season_rows(&game, 0);

        let row = |id: &str| rows.iter().find(|row| row.club_id == id).unwrap();
        assert_eq!(
            (
                row("user").group,
                row("user").of(CashKind::Matchday),
                row("mate").group,
                row("mate").of(CashKind::Matchday),
                row("mate").of(CashKind::Sponsorship),
                row("mate").wages(),
                row("far").group,
                row("far").of(CashKind::Matchday),
                row("far").wages(),
                rows.len()
            ),
            (
                ClubGroup::User,
                9_000,
                ClubGroup::AiInUsersLeague,
                7_000,
                3_000,
                4_000,
                ClubGroup::AiElsewhere,
                0,
                6_000,
                4
            )
        );
    }

    /// Given a club with a gate and a wage bill
    /// When its operating income, wage bill and wage-to-revenue are read
    /// Then the income leaves out transfer fees and bail-outs, and a club with no income has no ratio
    #[test]
    fn a_clubs_earnings_leave_out_transfers_and_bail_outs() {
        let mut game = game();
        post(&mut game, "mate", 8_000, CashKind::Matchday, day()).unwrap();
        post(&mut game, "mate", 50_000, CashKind::TransferFeeIn, day()).unwrap();
        post(&mut game, "mate", 20_000, CashKind::BoardSupport, day()).unwrap();
        post(&mut game, "mate", -4_000, CashKind::PlayerWages, day()).unwrap();
        post(&mut game, "far", -4_000, CashKind::PlayerWages, day()).unwrap();

        let rows = season_rows(&game, 0);

        let row = |id: &str| rows.iter().find(|row| row.club_id == id).unwrap();
        assert_eq!(
            (
                row("mate").operating_income(),
                row("mate").wage_to_revenue(),
                row("far").operating_income(),
                row("far").wage_to_revenue()
            ),
            (8_000, Some(0.5), 0, None)
        );
    }

    /// Given a club paid its standing commercial income and a gate
    /// When its operating income and wage-to-revenue are read
    /// Then the standing income is part of what it earned
    #[test]
    fn a_clubs_standing_commercial_income_is_part_of_what_it_earned() {
        let mut game = game();
        post(&mut game, "mate", 6_000, CashKind::Matchday, day()).unwrap();
        post(&mut game, "mate", 2_000, CashKind::CommercialIncome, day()).unwrap();
        post(&mut game, "mate", -4_000, CashKind::PlayerWages, day()).unwrap();

        let rows = season_rows(&game, 0);

        let mate = rows.iter().find(|row| row.club_id == "mate").unwrap();
        assert_eq!(
            (mate.operating_income(), mate.wage_to_revenue()),
            (8_000, Some(0.5))
        );
    }

    /// Given a club promoted from the second division to the player's by the rollover
    /// When the log is told of the season before the rollover and after it
    /// Then its row is the second division's: its group and division are the ones it played in
    #[test]
    fn a_promoted_clubs_season_is_the_division_it_played_in() {
        let mut game = game();
        game.competitions[1].priority = 1;
        post(&mut game, "far", 5_000, CashKind::Matchday, day()).unwrap();
        let mut log = EconomyLog::default();

        log.on_before_rollover(&game, 1);
        game.competitions[1]
            .participant_ids
            .retain(|id| id != "far");
        game.competitions[0].participant_ids.push("far".to_string());
        log.on_season_end(&game, &EndOfSeasonSummary::default(), 1);

        let far = log.after_each_season[0]
            .iter()
            .find(|row| row.club_id == "far")
            .unwrap();
        assert_eq!(
            (far.group, far.division_priority, far.of(CashKind::Matchday)),
            (ClubGroup::AiElsewhere, 1, 5_000)
        );
    }

    /// Given two seasons' posts in the journal
    /// When the log is told of each season's end
    /// Then the second season holds only the posts made after the first ended
    #[test]
    fn a_season_holds_only_the_posts_since_the_last_season_ended() {
        let mut game = game();
        let mut log = EconomyLog::default();
        post(&mut game, "mate", 7_000, CashKind::Matchday, day()).unwrap();
        log.on_season_end(&game, &EndOfSeasonSummary::default(), 1);
        post(&mut game, "mate", 2_000, CashKind::Matchday, day()).unwrap();
        log.on_season_end(&game, &EndOfSeasonSummary::default(), 2);

        let gate = |season: usize| {
            log.after_each_season[season]
                .iter()
                .find(|row| row.club_id == "mate")
                .unwrap()
                .of(CashKind::Matchday)
        };
        assert_eq!((gate(0), gate(1)), (7_000, 2_000));
    }
}
