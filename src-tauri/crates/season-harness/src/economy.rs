//! Each club's cash flows, squad and transfer activity (#669, #670, #524).
//!
//! Money moving in or out is read only from `Game::cash_journal`,
//! the append-only record of every movement, so the report cannot agree with a bug by sharing its
//! arithmetic. A season's rows are the posts made since the last season ended (the rollover's prize
//! money belongs to the season it closes), per club and per kind. The clubs are grouped by whether
//! they play in the player's own league, because the gate is read from that league alone (#669), and
//! the player's own club is a row of its own.

use std::collections::{BTreeMap, HashMap};

use domain::contract_ledger::ContractSource;
use domain::finance::CashKind;
use domain::league::{CompetitionScope, CompetitionType, League};
use ofm_core::end_of_season::EndOfSeasonSummary;
use ofm_core::game::Game;

use crate::driver::SeasonObserver;
use crate::invariants::Violation;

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
    /// divisions apart. Clubs outside the tables sort last with `u32::MAX`.
    pub division_priority: u32,
    /// Its division's tier as the calendar names it (1 is the top flight), `None` for a division
    /// that has none.
    pub division_tier: Option<u32>,
    /// Its weekly wage budget when the season ended, after the rollover set it.
    pub wage_budget: i64,
    /// Its weekly wage bill when the season ended.
    pub weekly_wage_bill: i64,
    pub squad_size: usize,
    /// Available after rollover, including any board refill.
    pub transfer_budget: i64,
    pub transfers_in: usize,
    pub transfers_out: usize,
    /// Contracts in a warning stage at the close, attributed to the employer.
    pub contracts_expiring: usize,
}

impl ClubSeason {
    fn metrics(&self) -> [(&'static str, i64); 6] {
        [
            ("squad_size", self.squad_size as i64),
            ("weekly_wage_bill", self.weekly_wage_bill),
            ("transfer_budget", self.transfer_budget),
            ("transfers_in", self.transfers_in as i64),
            ("transfers_out", self.transfers_out as i64),
            ("contracts_expiring", self.contracts_expiring as i64),
        ]
    }

    pub fn line(&self, world: &str, seed: u64, season: u32) -> String {
        let fields = self
            .metrics()
            .map(|(name, value)| format!("{name}={value}"));
        format!(
            "CLUB world={world} seed={seed} season={season} club={} {}",
            self.club_id,
            fields.join(" ")
        )
    }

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
pub struct Membership(Vec<Member>);

struct Member {
    club_id: String,
    group: ClubGroup,
    division_priority: u32,
    division_tier: Option<u32>,
    transfers: Transfers,
}

#[derive(Default)]
struct Transfers {
    incoming: usize,
    outgoing: usize,
}

/// Read before retirement removes players and regeneration replaces competition logs.
/// A zero-fee purchase has no cash post. The ledger records it as a transfer all the same.
fn completed_transfers(game: &Game) -> HashMap<&str, Transfers> {
    let opening = game.clock.start_date.day().to_iso();
    let since = ofm_core::end_of_season::last_rollover_on(game).unwrap_or(&opening);
    let mut transfers = HashMap::<&str, Transfers>::new();
    for entry in game
        .players
        .iter()
        .flat_map(|player| &player.movement_history)
    {
        if entry.date.as_str() < since
            || entry.contract.as_ref().map(|deal| deal.source) != Some(ContractSource::Transfer)
        {
            continue;
        }
        if let (Some(from), Some(to)) = (entry.from_team_id.as_deref(), entry.to_team_id.as_deref())
        {
            transfers.entry(from).or_default().outgoing += 1;
            transfers.entry(to).or_default().incoming += 1;
        }
    }
    transfers
}

/// The tier the calendar gives a division, None for one that has none.
pub(crate) fn division_tier(division: &League) -> Option<u32> {
    let identity = division.calendar.as_ref()?.season.division.as_ref()?;
    (identity.tier > 0).then_some(identity.tier)
}

/// Every club, with its division and deals before rollover.
pub fn membership(game: &Game) -> Membership {
    let mut transfers = completed_transfers(game);
    let user = game.manager.team_id.as_deref();
    let in_users_league = users_league(game);
    let listed = game
        .competitions
        .iter()
        .filter(|c| c.kind == CompetitionType::League && c.scope == CompetitionScope::Domestic)
        .flat_map(|division| {
            division
                .participant_ids
                .iter()
                .map(move |id| (id, Some(division)))
        });
    // Preserve division order for the income report, then include any unlisted clubs.
    let all = game.teams.iter().map(|team| (&team.id, None));
    let mut seen = std::collections::HashSet::new();
    let mut members = Vec::new();
    for (team_id, division) in listed.chain(all) {
        if !seen.insert(team_id) {
            continue;
        }
        let group = if user == Some(team_id.as_str()) {
            ClubGroup::User
        } else if in_users_league.contains(&team_id.as_str()) {
            ClubGroup::AiInUsersLeague
        } else {
            ClubGroup::AiElsewhere
        };
        members.push(Member {
            club_id: team_id.clone(),
            group,
            division_priority: division.map_or(u32::MAX, |league| league.priority),
            division_tier: division.and_then(division_tier),
            transfers: transfers.remove(team_id.as_str()).unwrap_or_default(),
        });
    }
    Membership(members)
}

/// Registrations include the academy and belong to the borrower during a loan.
pub fn squad_sizes(game: &Game) -> HashMap<&str, usize> {
    let mut squads = HashMap::new();
    for club in game
        .players
        .iter()
        .filter_map(|player| player.team_id.as_deref())
    {
        *squads.entry(club).or_default() += 1;
    }
    squads
}

fn expiring_contracts(game: &Game) -> HashMap<&str, usize> {
    let today = game.clock.today();
    let mut counts = HashMap::new();
    for player in &game.players {
        if let Some(club) = player.contract_club_id()
            && ofm_core::contracts::contract_warning_stage(player.contract_end(), today).is_some()
        {
            *counts.entry(club).or_default() += 1;
        }
    }
    counts
}

/// Every club, with the journal's posts from `from` on summed by kind.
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
    let wage_bills = ofm_core::finances::wage_bills_by_club(game);
    let transfer_budgets = ofm_core::transfers::available_transfer_budgets_by_club(game);
    let squads = squad_sizes(game);
    let expiring = expiring_contracts(game);
    let mut rows = Vec::new();
    for member in &membership.0 {
        let Some(team) = game.teams.iter().find(|team| team.id == member.club_id) else {
            continue;
        };
        rows.push(ClubSeason {
            club_id: team.id.clone(),
            group: member.group,
            by_kind: by_club.remove(team.id.as_str()).unwrap_or_default(),
            closing_cash: team.finance,
            reputation: team.reputation,
            division_priority: member.division_priority,
            division_tier: member.division_tier,
            wage_budget: team.wage_budget,
            weekly_wage_bill: wage_bills.get(&team.id).copied().unwrap_or(0),
            squad_size: squads.get(team.id.as_str()).copied().unwrap_or_default(),
            transfer_budget: transfer_budgets[team.id.as_str()],
            transfers_in: member.transfers.incoming,
            transfers_out: member.transfers.outgoing,
            contracts_expiring: expiring.get(team.id.as_str()).copied().unwrap_or_default(),
        });
    }
    rows
}

/// The rows after each season's rollover, in order.
#[derive(Default)]
pub struct EconomyLog {
    pub after_each_season: Vec<Vec<ClubSeason>>,
    bounds: BTreeMap<String, [i64; 2]>,
    /// How many posts of the journal earlier seasons have already used.
    seen: usize,
    /// Who played where, taken before the rollover.
    membership: Option<Membership>,
}

impl EconomyLog {
    /// Inclusive limits from one measured world's percentiles. An absent limit only records.
    pub fn with_bounds(bounds: BTreeMap<String, [i64; 2]>) -> Self {
        Self {
            bounds,
            ..Self::default()
        }
    }
}

impl SeasonObserver for EconomyLog {
    fn check_season(&self, season: u32) -> Result<(), Violation> {
        let Some(rows) = self.after_each_season.last() else {
            return Ok(());
        };
        for (name, &[low, high]) in &self.bounds {
            for row in rows {
                let Some((rule, value)) = row
                    .metrics()
                    .into_iter()
                    .find(|(key, _)| *key == name.as_str())
                else {
                    return Err(Violation {
                        season,
                        day: None,
                        rule: "unknown-metric",
                        message: name.clone(),
                    });
                };
                if !(low..=high).contains(&value) {
                    return Err(Violation {
                        season,
                        day: None,
                        rule,
                        message: format!("club {} has {value} outside {low}..={high}", row.club_id),
                    });
                }
            }
        }
        Ok(())
    }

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
    use domain::contract_ledger::ContractRecord;
    use domain::date::Day;
    use domain::manager::Manager;
    use domain::player::{ActiveLoan, Player, PlayerMovementEntry, PlayerMovementKind, Position};
    use domain::team::Team;
    use ofm_core::clock::GameClock;
    use ofm_core::finances::post;

    fn day() -> Day {
        Day::from_ymd(2026, 9, 5).unwrap()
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
            GameClock::new(Day::from_ymd(2026, 8, 1).unwrap().noon()),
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

    /// A player's attributes, all alike: the row under test does not read them.
    fn attrs() -> domain::player::PlayerAttributes {
        domain::player::PlayerAttributes {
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
            handling: 60,
            reflexes: 60,
            aerial: 60,
        }
    }

    fn player(id: &str, club: &str) -> Player {
        let mut player = Player::new(
            id.into(),
            id.into(),
            id.into(),
            "2000-01-01".into(),
            "England".into(),
            Position::Midfielder,
            attrs(),
        );
        player.team_id = Some(club.into());
        player
    }

    /// Given a 100,000 limit, a 30,000 purchase after rollover and 20,000 reserved,
    /// when the club row is read, then it reports the 50,000 still available.
    #[test]
    fn the_club_row_deducts_settled_and_reserved_fees() {
        let mut game = game();
        game.teams[0].transfer_budget = 100_000;
        post(&mut game, "user", -10_000, CashKind::TransferFeeOut, day()).unwrap();
        game.last_season_rollover_journal_len = Some(game.cash_journal.len() as u32);
        post(&mut game, "user", -30_000, CashKind::TransferFeeOut, day()).unwrap();
        let mut signing = player("signing", "mate");
        signing.transfer_offers.push(
            serde_json::from_value(serde_json::json!({
                "id": "agreed", "from_team_id": "user", "fee": 20_000, "wage_offered": 500,
                "date": "2026-09-05", "status": "PendingRegistration"
            }))
            .unwrap(),
        );
        game.players.push(signing);

        let rows = season_rows(&game, 0);

        let user = rows.iter().find(|row| row.club_id == "user").unwrap();
        assert_eq!(user.transfer_budget, 50_000);
    }

    /// Given a loan and a long deal, when the season closes, then the borrower registers
    /// the player, both clubs pay their shares and only the parent faces an expiry.
    #[test]
    fn a_loan_counts_in_the_borrowers_squad_and_the_parents_expiries() {
        let mut game = game();
        let mut borrowed = player("loan", "user");
        borrowed.stage_contract(None, Some("2027-06-30".into()), 1_000);
        borrowed.active_loan = Some(ActiveLoan {
            parent_team_id: "mate".into(),
            loan_team_id: "user".into(),
            start_date: "2026-07-01".into(),
            end_date: "2027-01-01".into(),
            wage_contribution_pct: 30,
            buy_option_fee: None,
            previous_seasons_minutes: 0,
            previous_seasons_appearances: 0,
            loan_start_minutes: 0,
            loan_start_appearances: 0,
            development_reported_minutes: 0,
            development_reported_appearances: 0,
        });
        let mut permanent = player("long", "user");
        permanent.stage_contract(None, Some("2028-06-30".into()), 500);
        game.players = vec![borrowed, permanent];
        game.teams[0].transfer_budget = 12_345;

        let rows = season_rows(&game, 0);

        let user = rows.iter().find(|row| row.club_id == "user").unwrap();
        assert_eq!(
            user.metrics(),
            [
                ("squad_size", 2),
                ("weekly_wage_bill", 800),
                ("transfer_budget", 12_345),
                ("transfers_in", 0),
                ("transfers_out", 0),
                ("contracts_expiring", 0),
            ]
        );
        let parent = rows.iter().find(|row| row.club_id == "mate").unwrap();
        assert!(parent.line("test", 1, 1).ends_with("contracts_expiring=1"));
        assert_eq!(
            (
                parent.squad_size,
                parent.weekly_wage_bill,
                parent.contracts_expiring
            ),
            (0, 700, 1)
        );
    }

    /// Given two purchases including a zero-fee move, when a buyer sells again next season,
    /// then each season counts its own deals even if a player retires at rollover.
    #[test]
    fn each_season_counts_only_its_completed_transfers() {
        let mut game = game();
        let mut log = EconomyLog::default();
        let purchase = |date: &str, kind, from: &str, to: &str, fee| PlayerMovementEntry {
            from_team_id: Some(from.into()),
            to_team_id: Some(to.into()),
            fee: Some(fee),
            contract: Some(ContractRecord {
                start: Some(date.into()),
                end: Some("2029-06-30".into()),
                weekly_wage: 700,
                source: ContractSource::Transfer,
            }),
            ..PlayerMovementEntry::new(date, kind)
        };
        let mut first = player("first", "user");
        first
            .record_movement(purchase(
                "2026-08-01",
                PlayerMovementKind::PermanentTransfer,
                "far",
                "user",
                0,
            ))
            .unwrap();
        let mut second = player("second", "user");
        second
            .record_movement(PlayerMovementEntry {
                from_team_id: Some("mate".into()),
                to_team_id: Some("user".into()),
                ..PlayerMovementEntry::new("2026-08-02", PlayerMovementKind::LoanStart)
            })
            .unwrap();
        second
            .record_movement(purchase(
                "2026-08-03",
                PlayerMovementKind::LoanToBuy,
                "mate",
                "user",
                9_000,
            ))
            .unwrap();
        game.players = vec![first, second];
        game.clock.advance_days(300);
        log.on_before_rollover(&game, 1);
        game.players.truncate(1);
        game.last_season_rollover_on = Some("2027-05-28".into());
        log.on_season_end(&game, &EndOfSeasonSummary::default(), 1);

        game.players[0].team_id = Some("mate".into());
        game.players[0]
            .record_movement(purchase(
                "2027-05-28",
                PlayerMovementKind::PermanentTransfer,
                "user",
                "mate",
                3_000,
            ))
            .unwrap();
        game.clock.advance_days(365);
        log.on_before_rollover(&game, 2);
        log.on_season_end(&game, &EndOfSeasonSummary::default(), 2);

        let deals = |season: usize, club: &str| {
            let row = log.after_each_season[season]
                .iter()
                .find(|row| row.club_id == club)
                .unwrap();
            (row.transfers_in, row.transfers_out)
        };
        assert_eq!(deals(0, "user"), (2, 0));
        let buyer = &log.after_each_season[0][0];
        assert!(
            buyer
                .line("test", 1, 1)
                .contains("transfers_in=2 transfers_out=0")
        );
        assert_eq!(deals(0, "far"), (0, 1));
        assert_eq!(deals(0, "mate"), (0, 1));
        assert_eq!(deals(1, "user"), (0, 1));
        assert_eq!(deals(1, "mate"), (1, 0));
        assert_eq!(deals(1, "far"), (0, 0));
    }

    /// Given a split division and a club outside the tables, when the log closes a season,
    /// then every club has one row even with no players or cash posts.
    #[test]
    fn every_club_has_one_row_even_without_a_league_or_a_squad() {
        let mut game = game();
        game.competitions[1].participant_ids = vec!["mate".into(), "far".into()];

        let rows = season_rows(&game, 0);

        let mut clubs: Vec<_> = rows.iter().map(|row| row.club_id.as_str()).collect();
        clubs.sort_unstable();
        assert_eq!(clubs, ["away", "far", "mate", "user"]);
    }

    /// Given no bounds, when the season ends, then the row retains even the zero metrics.
    #[test]
    fn a_club_without_bounds_still_reports_every_metric() {
        let mut game = game();
        game.teams[0].transfer_budget = 12_345;
        let mut log = EconomyLog::default();
        log.on_season_end(&game, &EndOfSeasonSummary::default(), 1);

        assert_eq!(
            log.after_each_season[0][0].line("test", 42, 1),
            "CLUB world=test seed=42 season=1 club=user squad_size=0 weekly_wage_bill=0 transfer_budget=12345 transfers_in=0 transfers_out=0 contracts_expiring=0"
        );
        assert!(log.check_season(1).is_ok());
    }

    /// Given an inclusive range, when a club reaches either endpoint, then the run continues.
    #[test]
    fn both_limits_are_inside_the_bound() {
        let mut game = game();
        game.players.push(player("only", "mate"));
        let mut log = EconomyLog::with_bounds(BTreeMap::from([("squad_size".into(), [0, 1])]));
        log.on_season_end(&game, &EndOfSeasonSummary::default(), 1);

        assert!(log.check_season(1).is_ok());
    }

    /// Given a lower limit, when a later club falls short in season two, then the violation
    /// identifies that season, club, value and limit.
    #[test]
    fn a_shortfall_names_the_season_and_the_club() {
        let mut game = game();
        let mut log =
            EconomyLog::with_bounds(BTreeMap::from([("transfer_budget".into(), [0, i64::MAX])]));
        log.on_season_end(&game, &EndOfSeasonSummary::default(), 1);
        assert!(log.check_season(1).is_ok());
        game.teams[2].transfer_budget = -17;
        log.on_season_end(&game, &EndOfSeasonSummary::default(), 2);

        let failure = log.check_season(2).unwrap_err();
        assert_eq!(failure.season, 2);
        assert_eq!(failure.rule, "transfer_budget");
        assert!(failure.message.contains("far"));
        assert!(failure.message.contains("-17"));
        assert!(failure.message.contains("0..="));
    }

    /// Given a misspelt metric, when the first rows are checked, then the bound cannot pass silently.
    #[test]
    fn a_bound_on_an_unknown_metric_is_rejected() {
        let mut log = EconomyLog::with_bounds(BTreeMap::from([("sqaud_size".into(), [0, 1])]));
        log.on_season_end(&game(), &EndOfSeasonSummary::default(), 1);

        assert!(
            log.check_season(1)
                .unwrap_err()
                .message
                .contains("sqaud_size")
        );
    }

    /// A calendar naming a second division.
    fn second_division() -> domain::competition_calendar::CalendarMetadata {
        domain::competition_calendar::CalendarMetadata {
            season: domain::competition_calendar::SeasonCalendar {
                division: Some(domain::competition_calendar::DivisionIdentity {
                    family_id: "family".to_string(),
                    tier: 2,
                    phase: Default::default(),
                }),
                ..Default::default()
            },
            ..Default::default()
        }
    }

    /// Given a club with a wage budget of 1,500 and a player on 1,000 a week, in a division the
    ///       calendar names the second
    /// When the season's rows are read
    /// Then its row carries the budget, the weekly bill and the calendar's tier
    #[test]
    fn a_clubs_row_carries_its_wage_budget_its_bill_and_its_calendar_tier() {
        let mut game = game();
        game.teams
            .iter_mut()
            .find(|t| t.id == "mate")
            .unwrap()
            .wage_budget = 1_500;
        let mut player = player("p", "mate");
        player.stage_wage(1_000);
        game.players.push(player);
        game.competitions[0].calendar = Some(second_division());

        let rows = season_rows(&game, 0);

        let mate = rows.iter().find(|row| row.club_id == "mate").unwrap();
        assert_eq!(
            (mate.wage_budget, mate.weekly_wage_bill, mate.division_tier),
            (1_500, 1_000, Some(2))
        );
        let far = rows.iter().find(|row| row.club_id == "far").unwrap();
        assert_eq!(far.division_tier, None);
    }

    /// Given a club promoted from the second division to the player's by the rollover
    /// When the log is told of the season before the rollover and after it
    /// Then its row is the second division's: its group and division are the ones it played in
    #[test]
    fn a_promoted_clubs_season_is_the_division_it_played_in() {
        let mut game = game();
        game.competitions[1].priority = 1;
        game.competitions[1].calendar = Some(second_division());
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
            (
                far.group,
                far.division_priority,
                far.division_tier,
                far.of(CashKind::Matchday)
            ),
            (ClubGroup::AiElsewhere, 1, Some(2), 5_000)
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
