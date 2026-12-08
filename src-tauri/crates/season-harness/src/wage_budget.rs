//! Each club's weekly wage bill against its weekly wage budget (#1535).
//!
//! Measurement only: nothing here judges the numbers. A snapshot lists every club of a domestic
//! league with its bill, the staff part of it, its budget and its cash, so a change to how budgets
//! are set or refilled can be read as a before and after. The user's own club is marked: the
//! harness plays it with no decisions, so it is the nearest thing to a user-like club.

use std::collections::{HashMap, HashSet};

use ofm_core::end_of_season::EndOfSeasonSummary;
use ofm_core::finances::wage_bills_by_club;
use ofm_core::game::Game;

use crate::driver::SeasonObserver;
use domain::league::{CompetitionScope, CompetitionType};

/// One club on one day.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClubWages {
    /// The club's division by `League::priority`: 1 is the top flight.
    pub division_priority: u32,
    pub is_user: bool,
    pub weekly_bill: i64,
    pub weekly_staff_bill: i64,
    /// What the club's players would be paid at their worth now (`weekly_wage_for_worth`), and its
    /// staff what they are paid: the bill if every player's wage followed ability and age exactly,
    /// with no premium on top.
    pub weekly_worth_bill: i64,
    pub weekly_budget: i64,
    pub cash: i64,
    pub reputation: u32,
}

impl ClubWages {
    /// The bill as a share of the budget; a budget of 0 or less reads as 1 so a ratio always exists.
    pub fn bill_to_budget(&self) -> f64 {
        self.weekly_bill as f64 / self.weekly_budget.max(1) as f64
    }
}

/// Every club that plays in a domestic league, as it stands in `game`.
pub fn wage_snapshot(game: &Game) -> Vec<ClubWages> {
    let bills = wage_bills_by_club(game);
    let mut staff_bills: HashMap<&str, i64> = HashMap::new();
    for member in &game.staff {
        if let Some(team_id) = member.team_id.as_deref() {
            *staff_bills.entry(team_id).or_default() += i64::from(member.wage);
        }
    }
    let on = game.clock.current_date.date_naive();
    // A player on loan counts whole at the club he is registered with; the bill itself splits him
    // between borrower and parent. Loans are few, and this is a diagnostic ratio, not a ledger.
    let mut worth_bills: HashMap<&str, i64> = HashMap::new();
    for player in game.players.iter().filter(|player| !player.retired) {
        if let Some(team_id) = player.team_id.as_deref() {
            let age = domain::age::age_on_or_unknown(on, &player.date_of_birth);
            let worth = ofm_core::contracts::player_worth(u32::from(player.ovr), age);
            *worth_bills.entry(team_id).or_default() +=
                i64::from(ofm_core::contracts::weekly_wage_for_worth(worth));
        }
    }
    // The bill includes the club's staff, so the worth bill does too: they are paid what they are paid.
    for (team_id, staff_bill) in &staff_bills {
        *worth_bills.entry(team_id).or_default() += staff_bill;
    }
    let divisions = game
        .competitions
        .iter()
        .filter(|c| c.kind == CompetitionType::League && c.scope == CompetitionScope::Domestic);
    let mut rows = Vec::new();
    // A club plays in one division at a time, but a split season (Argentina's Apertura and Clausura)
    // lists it in two: one row per club.
    let mut seen: HashSet<&str> = HashSet::new();
    for division in divisions {
        for team_id in &division.participant_ids {
            let Some(team) = game.teams.iter().find(|team| &team.id == team_id) else {
                continue;
            };
            if !seen.insert(team.id.as_str()) {
                continue;
            }
            rows.push(ClubWages {
                division_priority: division.priority,
                is_user: game.manager.team_id.as_deref() == Some(team.id.as_str()),
                weekly_bill: bills.get(&team.id).copied().unwrap_or(0),
                weekly_staff_bill: staff_bills.get(team.id.as_str()).copied().unwrap_or(0),
                weekly_worth_bill: worth_bills.get(team.id.as_str()).copied().unwrap_or(0),
                weekly_budget: team.wage_budget,
                cash: team.finance,
                reputation: team.reputation,
            });
        }
    }
    rows
}

/// The snapshot after each season's rollover, in order, and the one before the first season.
#[derive(Default)]
pub struct WageLog {
    pub opening: Vec<ClubWages>,
    pub after_each_season: Vec<Vec<ClubWages>>,
    /// The snapshot just before each rollover: the end of the season's bills, with its renewals done.
    pub before_each_rollover: Vec<Vec<ClubWages>>,
}

impl SeasonObserver for WageLog {
    fn on_before_rollover(&mut self, game: &Game, _season: u32) {
        self.before_each_rollover.push(wage_snapshot(game));
    }

    fn on_season_end(&mut self, game: &Game, _summary: &EndOfSeasonSummary, _season: u32) {
        self.after_each_season.push(wage_snapshot(game));
    }
}

/// What happened to the AI clubs' weekly wages in one season, by kind of change. A player is
/// followed day to day by id: a changed wage at the same club is a renewal, a new club a signing
/// (from a club, a transfer; from none, a free agent or a youngster), a lost club a departure.
/// Each is split by whether the club's bill was past the 110% hire cap the day before.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WageFlow {
    pub count: u32,
    /// How many of them raised the wage they replace: past the cap only the squad-floor exception
    /// lets a renewal do that.
    pub raised: u32,
    /// The sum of the weekly wages before the change (0 for an arrival).
    pub wage_before: i64,
    /// The sum of the weekly wages after the change (0 for a departure).
    pub wage_after: i64,
}

impl WageFlow {
    fn add(&mut self, before: i64, after: i64) {
        self.count += 1;
        self.raised += u32::from(after > before);
        self.wage_before += before;
        self.wage_after += after;
    }

    pub fn net(&self) -> i64 {
        self.wage_after - self.wage_before
    }
}

/// One season's flows, each as `[club within the cap, club over the cap]`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SeasonWageFlows {
    pub renewals: [WageFlow; 2],
    pub signings_from_a_club: [WageFlow; 2],
    pub signings_from_none: [WageFlow; 2],
    pub departures_to_a_club: [WageFlow; 2],
    pub departures_to_none: [WageFlow; 2],
}

/// A player's club, weekly wage and the end of his contract.
type ClubAndWage = (Option<String>, i64, Option<String>);

/// Watches every day and keeps one [`SeasonWageFlows`] per season.
#[derive(Default)]
pub struct WageFlowLog {
    pub seasons: Vec<SeasonWageFlows>,
    current: SeasonWageFlows,
    /// Player id to his club and weekly wage the day before.
    before: HashMap<String, ClubAndWage>,
    /// Club id to whether its bill was past the cap the day before.
    over_cap: HashMap<String, bool>,
    ai_clubs: Option<std::collections::HashSet<String>>,
}

impl WageFlowLog {
    fn over(&self, team: Option<&str>) -> usize {
        usize::from(team.is_some_and(|id| self.over_cap.get(id).copied().unwrap_or(false)))
    }

    fn record_changes(&mut self, now: &HashMap<String, ClubAndWage>, ai: &HashSet<String>) {
        let in_ai = |team: &Option<String>| team.as_ref().is_some_and(|id| ai.contains(id));
        let has_baseline = !self.before.is_empty();
        for (id, (team, wage, contract_end)) in now {
            let Some((before_team, before_wage, before_end)) = self.before.get(id).cloned() else {
                // A player the day before did not have: a youngster taken in, or one made. The
                // first day has nothing to compare with, so it counts none.
                if has_baseline && in_ai(team) {
                    let over = self.over(team.as_deref());
                    self.current.signings_from_none[over].add(0, *wage);
                }
                continue;
            };
            if &before_team == team {
                // A renewal at the wage he had is still a renewal: his contract now ends later.
                if in_ai(team) && (before_wage != *wage || before_end != *contract_end) {
                    let over = self.over(team.as_deref());
                    self.current.renewals[over].add(before_wage, *wage);
                }
                continue;
            }
            if in_ai(&before_team) {
                let over = self.over(before_team.as_deref());
                let flow = if team.is_some() {
                    &mut self.current.departures_to_a_club[over]
                } else {
                    &mut self.current.departures_to_none[over]
                };
                flow.add(before_wage, 0);
            }
            if in_ai(team) {
                let over = self.over(team.as_deref());
                let flow = if before_team.is_some() {
                    &mut self.current.signings_from_a_club[over]
                } else {
                    &mut self.current.signings_from_none[over]
                };
                flow.add(0, *wage);
            }
        }
        // A player the day before had who is gone from the game (a retirement is archived out of it)
        // left his club for none.
        let gone: Vec<(Option<String>, i64)> = self
            .before
            .iter()
            .filter(|(id, _)| !now.contains_key(*id))
            .map(|(_, (team, wage, _))| (team.clone(), *wage))
            .collect();
        for (team, wage) in gone {
            if in_ai(&team) {
                let over = self.over(team.as_deref());
                self.current.departures_to_none[over].add(wage, 0);
            }
        }
    }
}

impl WageFlowLog {
    /// Take the opening game as the day before, so the changes of the first day are measured
    /// against it and not lost as a baseline.
    pub fn observe_opening(&mut self, game: &Game) {
        self.observe(game);
    }

    /// Compare `game` with the day before, and keep it as the new day before.
    fn observe(&mut self, game: &Game) {
        let ai = self
            .ai_clubs
            .get_or_insert_with(|| ai_club_ids(game))
            .clone();
        let now: HashMap<String, ClubAndWage> = game
            .players
            .iter()
            .map(|player| {
                (
                    player.id.clone(),
                    (
                        player.team_id.clone(),
                        i64::from(player.wage()),
                        player.contract_end().map(str::to_string),
                    ),
                )
            })
            .collect();
        self.record_changes(&now, &ai);
        let bills = wage_bills_by_club(game);
        self.over_cap = game
            .teams
            .iter()
            .map(|team| {
                let bill = bills.get(&team.id).copied().unwrap_or(0);
                (team.id.clone(), bill * 100 > team.wage_budget.max(1) * 110)
            })
            .collect();
        self.before = now;
    }
}

impl SeasonObserver for WageFlowLog {
    fn on_day_end(&mut self, game: &Game, _season: u32, _day: u32) {
        self.observe(game);
    }

    /// The rollover (the squad turnover and the AI's planning) changes wages too: it is observed
    /// before the season is closed, so it belongs to the season that has just ended.
    fn on_season_end(&mut self, game: &Game, _summary: &EndOfSeasonSummary, _season: u32) {
        self.observe(game);
        self.seasons.push(std::mem::take(&mut self.current));
    }
}

/// The ids of the AI clubs of every domestic league: the user's club is left out.
fn ai_club_ids(game: &Game) -> HashSet<String> {
    let user = game.manager.team_id.as_deref();
    game.competitions
        .iter()
        .filter(|c| c.kind == CompetitionType::League && c.scope == CompetitionScope::Domestic)
        .flat_map(|division| division.participant_ids.iter())
        .filter(|id| Some(id.as_str()) != user)
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(entries: &[(&str, Option<&str>, i64)]) -> HashMap<String, ClubAndWage> {
        entries
            .iter()
            .map(|(id, team, wage)| {
                (
                    (*id).to_string(),
                    (
                        team.map(str::to_string),
                        *wage,
                        Some("2027-06-30".to_string()),
                    ),
                )
            })
            .collect()
    }

    fn ai(clubs: &[&str]) -> HashSet<String> {
        clubs.iter().map(|club| (*club).to_string()).collect()
    }

    /// A log whose day before was `before`, with `over_cap` clubs past the cap.
    fn log_after(before: &[(&str, Option<&str>, i64)], over_cap: &[&str]) -> WageFlowLog {
        WageFlowLog {
            before: state(before),
            over_cap: over_cap
                .iter()
                .map(|club| ((*club).to_string(), true))
                .collect(),
            ..WageFlowLog::default()
        }
    }

    /// Given a day with nothing changed
    /// When the day is observed
    /// Then no flow is recorded
    #[test]
    fn an_unchanged_day_records_no_flow() {
        let mut log = log_after(&[("p", Some("a"), 1_000)], &[]);

        log.record_changes(&state(&[("p", Some("a"), 1_000)]), &ai(&["a"]));

        assert_eq!(log.current, SeasonWageFlows::default());
    }

    /// Given a player of an AI club who is renewed at the wage he had, so that only his contract end moves
    /// When the day is observed
    /// Then it is a renewal, with the same wage before and after
    #[test]
    fn a_renewal_at_an_unchanged_wage_is_counted() {
        let mut log = log_after(&[("p", Some("a"), 1_000)], &[]);
        let mut now = state(&[("p", Some("a"), 1_000)]);
        now.get_mut("p").unwrap().2 = Some("2029-06-30".to_string());

        log.record_changes(&now, &ai(&["a"]));

        let renewals = log.current.renewals[0];
        assert_eq!(
            (renewals.count, renewals.wage_before, renewals.wage_after),
            (1, 1_000, 1_000)
        );
    }

    /// Given a player of an AI club whose wage changes at the same club, once in a club within the
    ///       cap and once in a club past it
    /// When the day is observed
    /// Then each is a renewal, in the group of its club, with the wage before and after
    #[test]
    fn a_new_wage_at_the_same_club_is_a_renewal_split_by_the_cap() {
        let mut log = log_after(&[("p", Some("a"), 1_000), ("q", Some("b"), 2_000)], &["b"]);

        log.record_changes(
            &state(&[("p", Some("a"), 1_300), ("q", Some("b"), 2_700)]),
            &ai(&["a", "b"]),
        );

        assert_eq!(
            (log.current.renewals[0], log.current.renewals[1]),
            (
                WageFlow {
                    count: 1,
                    raised: 1,
                    wage_before: 1_000,
                    wage_after: 1_300
                },
                WageFlow {
                    count: 1,
                    raised: 1,
                    wage_before: 2_000,
                    wage_after: 2_700
                }
            )
        );
    }

    /// Given a player who moves from one AI club to another, one who leaves a club for none, and one
    ///       who joins a club from none
    /// When the day is observed
    /// Then the move is a departure to a club and a signing from a club, the leaver a departure to
    ///      none, and the joiner a signing from none
    #[test]
    fn moves_between_clubs_and_to_and_from_none_are_told_apart() {
        let mut log = log_after(
            &[
                ("mover", Some("a"), 1_000),
                ("leaver", Some("a"), 2_000),
                ("joiner", None, 0),
            ],
            &[],
        );

        log.record_changes(
            &state(&[
                ("mover", Some("b"), 1_100),
                ("leaver", None, 2_000),
                ("joiner", Some("b"), 3_000),
            ]),
            &ai(&["a", "b"]),
        );

        let net = |flow: &[WageFlow; 2]| (flow[0].count, flow[0].net());
        assert_eq!(
            (
                net(&log.current.departures_to_a_club),
                net(&log.current.signings_from_a_club),
                net(&log.current.departures_to_none),
                net(&log.current.signings_from_none),
            ),
            ((1, -1_000), (1, 1_100), (1, -2_000), (1, 3_000))
        );
    }

    /// Given a player the day before did not exist, who is taken in by an AI club
    /// When the day is observed
    /// Then he is a signing from no club, and on the very first day, with nothing to compare, none
    #[test]
    fn a_player_made_after_the_first_day_is_a_signing_from_none() {
        let mut log = log_after(&[("p", Some("a"), 1_000)], &[]);
        log.record_changes(
            &state(&[("p", Some("a"), 1_000), ("youth", Some("a"), 500)]),
            &ai(&["a"]),
        );
        let mut first_day = WageFlowLog::default();
        first_day.record_changes(&state(&[("p", Some("a"), 1_000)]), &ai(&["a"]));

        assert_eq!(
            (
                log.current.signings_from_none[0].count,
                first_day.current.signings_from_none[0].count
            ),
            (1, 0)
        );
    }

    /// Given a renewal at the user's club
    /// When the day is observed
    /// Then it is not counted: the flows are the AI clubs'
    #[test]
    fn the_users_club_is_not_counted() {
        let mut log = log_after(&[("p", Some("mine"), 1_000)], &[]);

        log.record_changes(&state(&[("p", Some("mine"), 9_000)]), &ai(&["a"]));

        assert_eq!(log.current, SeasonWageFlows::default());
    }

    /// Given a player of an AI club who is no longer in the game the next day (a retirement)
    /// When the day is observed
    /// Then he is a departure to none, with his wage
    #[test]
    fn a_player_gone_from_the_game_left_his_club_for_none() {
        let mut log = log_after(
            &[("old", Some("a"), 3_000), ("stays", Some("a"), 1_000)],
            &[],
        );

        log.record_changes(&state(&[("stays", Some("a"), 1_000)]), &ai(&["a"]));

        let left = log.current.departures_to_none[0];
        assert_eq!(
            (left.count, left.wage_before, left.wage_after),
            (1, 3_000, 0)
        );
    }

    /// The player's club "user" and the AI club "ai" (budget 50,000) in one division of priority 3,
    /// on 1 August 2026: "ai" has two players rated 60 and 70 at 26 (worth wages of 10,800 and
    /// 14,700) on 2,000 and 3,000 and a coach on 1,000; "user" has one rated 50 (worth wage 7,500)
    /// on 4,000.
    fn small_game() -> Game {
        use chrono::{TimeZone, Utc};
        use domain::league::League;
        use domain::manager::Manager;
        use domain::player::{Player, PlayerAttributes, Position};
        use domain::staff::{Staff, StaffAttributes, StaffRole};
        use domain::team::Team;
        use ofm_core::clock::GameClock;

        let team = |id: &str, budget: i64| {
            let mut team = Team::new(
                id.to_string(),
                id.to_string(),
                id.to_string(),
                "England".to_string(),
                "City".to_string(),
                "Ground".to_string(),
                10_000,
            );
            team.wage_budget = budget;
            team
        };
        let player = |id: &str, club: &str, ovr: u8, wage: u32| {
            let mut player = Player::new(
                id.to_string(),
                id.to_string(),
                id.to_string(),
                "2000-01-01".to_string(),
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
            player.team_id = Some(club.to_string());
            player.ovr = ovr;
            player.stage_wage(wage);
            player
        };
        let mut coach = Staff::new(
            "coach".to_string(),
            "Sam".to_string(),
            "Coach".to_string(),
            "1985-01-01".to_string(),
            StaffRole::Coach,
            StaffAttributes {
                coaching: 50,
                judging_ability: 50,
                judging_potential: 50,
                physiotherapy: 50,
            },
        );
        coach.wage = 1_000;
        coach.team_id = Some("ai".to_string());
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
            vec![team("user", 100_000), team("ai", 50_000)],
            vec![
                player("a", "ai", 60, 2_000),
                player("b", "ai", 70, 3_000),
                player("u", "user", 50, 4_000),
            ],
            vec![coach],
            vec![],
        );
        let mut division = League::new(
            "div".to_string(),
            "div".to_string(),
            2026,
            &["user".to_string(), "ai".to_string()],
        );
        division.priority = 3;
        game.competitions = vec![division];
        game
    }

    /// Given a division of the player's club and an AI club
    /// When the game is snapshotted
    /// Then each club has its division, its bill, its staff share, the bill it would have at its
    ///      players' worth (staff included) and its budget, and only the player's club is the user's
    #[test]
    fn the_snapshot_prices_each_club_as_it_stands() {
        let rows = wage_snapshot(&small_game());

        let summary = |row: &ClubWages| {
            (
                row.division_priority,
                row.is_user,
                row.weekly_bill,
                row.weekly_staff_bill,
                row.weekly_worth_bill,
                row.weekly_budget,
            )
        };
        let user = rows
            .iter()
            .find(|row| row.is_user)
            .expect("the user's club");
        let ai = rows.iter().find(|row| !row.is_user).expect("the AI club");
        assert_eq!(
            (rows.len(), summary(user), summary(ai)),
            (
                2,
                (3, true, 4_000, 0, 7_500, 100_000),
                (3, false, 6_000, 1_000, 26_500, 50_000)
            )
        );
    }

    /// Given a game observed before a rollover, which then changes (a wage moves)
    /// When the log is told of the rollover's end
    /// Then it keeps the snapshot from before and a different one from after, each as the game
    ///      stood when it was told
    #[test]
    fn the_log_keeps_the_snapshots_from_before_and_after_a_rollover() {
        let mut game = small_game();
        let mut log = WageLog::default();
        let before = wage_snapshot(&game);

        log.on_before_rollover(&game, 1);
        game.players[0].stage_wage(2_600);
        let after = wage_snapshot(&game);
        log.on_season_end(&game, &EndOfSeasonSummary::default(), 1);

        assert_eq!(
            (log.before_each_rollover, log.after_each_season),
            (vec![before.clone()], vec![after.clone()])
        );
        assert_ne!(before, after);
    }

    /// Given a split season, in which two divisions list the same two clubs
    /// When the game is snapshotted
    /// Then each club has one row, not two
    #[test]
    fn a_club_listed_in_two_divisions_has_one_row() {
        let mut game = small_game();
        let mut second = game.competitions[0].clone();
        second.id = "div-clausura".to_string();
        game.competitions.push(second);

        let rows = wage_snapshot(&game);

        assert_eq!(rows.len(), 2);
    }

    /// Given the opening game taken as the day before, and a wage that changes on the first day
    /// When the first day is observed
    /// Then the change is a renewal: it is measured against the opening game, not lost as a baseline
    #[test]
    fn the_first_days_changes_are_measured_against_the_opening_game() {
        let mut game = small_game();
        let mut log = WageFlowLog::default();
        log.observe_opening(&game);
        game.players[0].stage_wage(2_600);

        log.observe(&game);

        let renewals = log.current.renewals[0];
        assert_eq!(
            (renewals.count, renewals.wage_before, renewals.wage_after),
            (1, 2_000, 2_600)
        );
    }

    /// Given a club whose budget is 0
    /// When its bill is read against it
    /// Then the ratio is the bill itself, not a division by zero
    #[test]
    fn a_zero_budget_still_has_a_ratio() {
        let club = ClubWages {
            division_priority: 1,
            is_user: false,
            weekly_bill: 500,
            weekly_staff_bill: 0,
            weekly_worth_bill: 0,
            weekly_budget: 0,
            cash: 0,
            reputation: 0,
        };

        assert_eq!(club.bill_to_budget(), 500.0);
    }
}
