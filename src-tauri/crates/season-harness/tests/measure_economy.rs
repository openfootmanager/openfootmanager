//! What a club earns and spends over the seasons, by where it plays (#669, #670): the AI clubs in the
//! player's own league (the one the gate reads), the AI clubs in every other league, and the
//! player's own club, each season. CLUB rows also give each club's six metrics (#524). DEBT rows give
//! the computer clubs below zero and DEBTCLUB rows each of them (#1535). FALLEN follows each
//! from its first negative season end through recovery. The FIRSTDEBT row says when the
//! first one went there and holds one hash of the world week by week until then: two games that
//! differ only in what a club in debt may do print the same row.
//!
//! OFM_CLUB_BOUNDS optionally maps field names to inclusive `[minimum, maximum]` pairs in JSON.
//! Leave it unset until this seed's distribution has been measured. Never pool seeds.
//!
//! `OFM_MEASURE_SEASONS=8 cargo test --release --manifest-path src-tauri/Cargo.toml -p season-harness --test measure_economy -- --ignored --nocapture`

use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::Instant;

use domain::finance::CashKind;
use domain::stats::StatsState;
use ofm_core::end_of_season::EndOfSeasonSummary;
use ofm_core::game::Game;
use season_harness::debt::DebtLog;
use season_harness::driver::{RunOptions, SeasonObserver, run_seasons};
use season_harness::economy::{ClubGroup, ClubSeason, EconomyLog, INCOME_KINDS};
use season_harness::fingerprint::{Cadence, Trail};
use season_harness::invariants::{Invariants, Violation};
use season_harness::worlds::WorldSpec;

/// Nearest rank: on a group of an even size the 50th percentile is its upper middle value, half a
/// place above the textbook median. Every run that is compared with another uses this definition.
fn percentile(values: &mut [f64], share: f64) -> f64 {
    if values.is_empty() {
        return f64::NAN;
    }
    values.sort_by(f64::total_cmp);
    values[((values.len() - 1) as f64 * share).round() as usize]
}

fn median_of(clubs: &[&ClubSeason], value: impl Fn(&ClubSeason) -> i64) -> i64 {
    let mut values: Vec<f64> = clubs.iter().map(|club| value(club) as f64).collect();
    percentile(&mut values, 0.5) as i64
}

fn share_of(clubs: &[&ClubSeason], test: impl Fn(&ClubSeason) -> bool) -> f64 {
    if clubs.is_empty() {
        return f64::NAN;
    }
    clubs.iter().filter(|club| test(club)).count() as f64 * 100.0 / clubs.len() as f64
}

fn kind_name(kind: CashKind) -> &'static str {
    match kind {
        CashKind::Matchday => "gate",
        CashKind::Sponsorship => "sponsor",
        CashKind::CommercialIncome => "commercial",
        CashKind::CommercialCampaign => "campaign",
        CashKind::PrizeMoney => "prize",
        CashKind::Other => "other",
        CashKind::TransferFeeIn => "sales",
        CashKind::BoardSupport => "bailout",
        _ => "?",
    }
}

/// The median tier the calendar names among the clubs that have one, `-` when none has.
fn median_tier(clubs: &[&ClubSeason]) -> String {
    let mut tiers: Vec<f64> = clubs
        .iter()
        .filter_map(|c| c.division_tier.map(f64::from))
        .collect();
    if tiers.is_empty() {
        "-".to_string()
    } else {
        format!("{}", percentile(&mut tiers, 0.5))
    }
}

fn print_group(label: &str, group: &str, clubs: &[&ClubSeason]) {
    if clubs.is_empty() {
        return;
    }
    let incomes: Vec<String> = INCOME_KINDS
        .iter()
        .map(|kind| {
            format!(
                "{} {:>9}",
                kind_name(*kind),
                median_of(clubs, |c| c.of(*kind))
            )
        })
        .collect();
    let mut ratios: Vec<f64> = clubs.iter().filter_map(|c| c.wage_to_revenue()).collect();
    let (p50, p90) = (percentile(&mut ratios, 0.5), percentile(&mut ratios, 0.9));
    eprintln!(
        "{label:>4} {group:<16} n {:>3} | median per club, season totals: {} | wages {:>9} upkeep {:>8} | operating {:>9} (income {:>9}) | wage/revenue p50 {p50:.2} p90 {p90:.2} | no gate {:>5.1}% | no sponsor {:>5.1}% | operating-negative {:>5.1}% | cash<0 {:>5.1}% | median cash {:>11}",
        clubs.len(),
        incomes.join(" "),
        median_of(clubs, |c| c.wages()),
        median_of(clubs, |c| c.upkeep()),
        median_of(clubs, |c| c.operating_result()),
        median_of(clubs, |c| c.operating_income()),
        share_of(clubs, |c| c.of(CashKind::Matchday) <= 0),
        share_of(clubs, |c| c.of(CashKind::Sponsorship) <= 0),
        share_of(clubs, |c| c.operating_result() < 0),
        share_of(clubs, |c| c.closing_cash < 0),
        median_of(clubs, |c| c.closing_cash),
    );
}

/// The AI clubs in ten groups by reputation, the smallest first: what each group's clubs earn and
/// pay, which is what a commercial income that grows with reputation has to be fitted to.
fn print_reputation_deciles(season: usize, rows: &[ClubSeason]) {
    let mut ai: Vec<&ClubSeason> = rows
        .iter()
        .filter(|row| row.group != ClubGroup::User)
        .collect();
    ai.sort_by_key(|row| row.reputation);
    for decile in 0..10 {
        let from = ai.len() * decile / 10;
        let to = ai.len() * (decile + 1) / 10;
        let group = &ai[from..to];
        let mut ratios: Vec<f64> = group.iter().filter_map(|c| c.wage_to_revenue()).collect();
        eprintln!(
            "REP S{season} d{decile} n {:>3} | reputation {:>4}-{:>4} median {:>4} | tier p50 {} priority p50 {} | gate {:>9} commercial {:>9} prize {:>8} wages {:>9} | wage/revenue p50 {:.2} p90 {:.2} | median closing cash {:>10}",
            group.len(),
            group.first().map_or(0, |c| c.reputation),
            group.last().map_or(0, |c| c.reputation),
            median_of(group, |c| i64::from(c.reputation)),
            median_tier(group),
            median_of(group, |c| i64::from(c.division_priority)),
            median_of(group, |c| c.of(CashKind::Matchday)),
            median_of(group, |c| c.of(CashKind::CommercialIncome)),
            median_of(group, |c| c.of(CashKind::PrizeMoney)),
            median_of(group, |c| c.wages()),
            percentile(&mut ratios, 0.5),
            percentile(&mut ratios, 0.9),
            median_of(group, |c| c.closing_cash),
        );
    }
}

/// Every AI club of the world in one group: the figures the income is calibrated against (the
/// median wage over revenue about 0.65, the 90th percentile under 1.2), and how many clubs are
/// over 1.2 and over 2.
fn print_world(season: usize, rows: &[ClubSeason]) {
    let ai: Vec<&ClubSeason> = rows
        .iter()
        .filter(|row| row.group != ClubGroup::User)
        .collect();
    let ratios: Vec<f64> = ai.iter().filter_map(|c| c.wage_to_revenue()).collect();
    let over = |limit: f64| {
        ratios.iter().filter(|ratio| **ratio > limit).count() as f64 * 100.0
            / ratios.len().max(1) as f64
    };
    let (over_12, over_2) = (over(1.2), over(2.0));
    let mut bill_over_budget: Vec<f64> = ai
        .iter()
        .filter(|c| c.wage_budget > 0)
        .map(|c| c.weekly_wage_bill as f64 / c.wage_budget as f64)
        .collect();
    let over_cap = bill_over_budget.iter().filter(|r| **r > 1.10).count() as f64 * 100.0
        / bill_over_budget.len().max(1) as f64;
    let (budget_p50, budget_p90) = (
        percentile(&mut bill_over_budget.clone(), 0.5),
        percentile(&mut bill_over_budget, 0.9),
    );
    eprintln!(
        "WORLD S{season} AI clubs {:>3} | wage/revenue p50 {:.2} p90 {:.2} | over 1.2 {over_12:>5.1}% over 2 {over_2:>5.1}% | bill/budget p50 {budget_p50:.2} p90 {budget_p90:.2} over the 110% cap {over_cap:>5.1}% | median commercial {:>9} median closing cash {:>11}",
        ai.len(),
        percentile(&mut ratios.clone(), 0.5),
        percentile(&mut ratios.clone(), 0.9),
        median_of(&ai, |c| c.of(CashKind::CommercialIncome)),
        median_of(&ai, |c| c.closing_cash),
    );
}

fn print_season(season: usize, rows: &[ClubSeason]) {
    print_world(season, rows);
    if season <= 2 || season.is_multiple_of(4) {
        print_reputation_deciles(season, rows);
    }
    let label = format!("S{season}");
    let of_group = |group: ClubGroup| -> Vec<&ClubSeason> {
        rows.iter().filter(|row| row.group == group).collect()
    };
    print_group(&label, "user's club", &of_group(ClubGroup::User));
    print_group(
        &label,
        "AI, user league",
        &of_group(ClubGroup::AiInUsersLeague),
    );
    print_group(&label, "AI, elsewhere", &of_group(ClubGroup::AiElsewhere));
}

/// Prints each season as it ends, so a long run shows its progress.
struct Printing {
    world: &'static str,
    log: EconomyLog,
    debt: DebtLog,
    /// What happened before any computer club was in debt. None once one is.
    before_any_debt: Option<Trail>,
    started: Instant,
}

impl Printing {
    fn new(world: &'static str, bounds: std::collections::BTreeMap<String, [i64; 2]>) -> Self {
        Self {
            world,
            log: EconomyLog::with_bounds(bounds),
            debt: DebtLog::default(),
            before_any_debt: Some(Trail::new(Cadence::Weekly)),
            started: Instant::now(),
        }
    }

    fn print_debt(&self, seed: u64, season: u32) {
        let Some(debt) = self.debt.after_each_season.last() else {
            return;
        };
        let world = self.world;
        eprintln!("DEBT world={world} seed={seed} season={season} {debt}");
        for club in &debt.clubs {
            eprintln!("DEBTCLUB world={world} seed={seed} season={season} {club}");
        }
        for club in &debt.fallen {
            eprintln!("{}", club.line(world, seed, season));
        }
    }
}

impl SeasonObserver for Printing {
    fn on_stats_captured(&mut self, stats: &StatsState) {
        if let Some(trail) = &mut self.before_any_debt {
            trail.on_stats_captured(stats);
        }
    }

    fn on_day_end(&mut self, game: &Game, season: u32, day: u32) {
        self.debt.on_day_end(game, season, day);
        let Some(first_day) = self.debt.first_day else {
            if let Some(trail) = &mut self.before_any_debt {
                trail.on_day_end(game, season, day);
            }
            return;
        };
        if let Some(trail) = self.before_any_debt.take() {
            let text = trail.text();
            let mut hasher = DefaultHasher::new();
            text.hash(&mut hasher);
            eprintln!(
                "FIRSTDEBT world={} seed={} day={first_day} weeks={} hash={:016x}",
                self.world,
                game.seed,
                text.lines().count(),
                hasher.finish()
            );
        }
    }

    fn check_season(&self, season: u32) -> Result<(), Violation> {
        self.log.check_season(season)
    }

    fn on_before_rollover(&mut self, game: &Game, season: u32) {
        self.log.on_before_rollover(game, season);
        self.debt.on_before_rollover(game, season);
    }

    fn on_season_end(&mut self, game: &Game, summary: &EndOfSeasonSummary, season: u32) {
        self.log.on_season_end(game, summary, season);
        self.debt.on_season_end(game, summary, season);
        let elapsed = self.started.elapsed();
        if let Some(rows) = self.log.after_each_season.last() {
            assert_eq!(rows.len(), game.teams.len(), "season {season}");
            eprintln!(
                "TIME world={} seed={} season={season} clubs={} ms={}",
                self.world,
                game.seed,
                rows.len(),
                elapsed.as_millis()
            );
            for row in rows {
                eprintln!("{}", row.line(self.world, game.seed, season));
            }
            print_season(season as usize, rows);
            self.print_debt(game.seed, season);
        }
        self.started = Instant::now();
    }
}

/// Given a bound on the printed report, when the first club exceeds it,
/// then the observer passes the violation back to the driver.
#[test]
fn printing_the_report_preserves_the_bound_failure() {
    let game = WorldSpec::gate(1).build().expect("the world builds");
    let mut printing = Printing::new(
        "gate",
        std::collections::BTreeMap::from([("contracts_expiring".into(), [i64::MIN, -1])]),
    );
    printing.on_before_rollover(&game, 1);
    printing.on_season_end(&game, &EndOfSeasonSummary::default(), 1);

    assert_eq!(
        printing.check_season(1).unwrap_err().rule,
        "contracts_expiring"
    );
}

/// Given the shipped world on seed 1 by default
/// When the seasons named by `OFM_MEASURE_SEASONS` (eight by default) are played
/// Then, each season, the AI clubs in the player's league, the AI clubs elsewhere and the player's
///      club are printed with their median income by kind, wages, upkeep, operating result, wage
///      over revenue (median and 90th percentile), the share with no gate or no sponsor income, the
///      share whose football lost money, the share with cash below zero and their median cash. The
///      computer clubs below zero are printed one by one.
#[test]
#[ignore = "measurement, run by hand in release mode"]
fn what_clubs_earn_over_the_seasons() {
    let seasons = std::env::var("OFM_MEASURE_SEASONS")
        .map_or(8, |value| value.parse().expect("season count"));
    assert!(seasons > 0, "a measurement needs at least one season");
    let seed =
        std::env::var("OFM_MEASURE_SEED").map_or(1, |value| value.parse().expect("world seed"));
    let (world, spec) = match std::env::var("OFM_MEASURE_WORLD").as_deref() {
        Ok("gate") => ("gate", WorldSpec::gate(seed)),
        Ok("shipped") | Err(std::env::VarError::NotPresent) => {
            ("shipped", WorldSpec::shipped(seed))
        }
        _ => panic!("OFM_MEASURE_WORLD must be gate or shipped"),
    };
    let bounds = std::env::var_os("OFM_CLUB_BOUNDS").map_or_else(Default::default, |value| {
        serde_json::from_str(value.to_str().expect("UTF-8 bounds"))
            .expect("OFM_CLUB_BOUNDS must map metrics to pairs of integers")
    });
    let mut game = spec.build().expect("the world builds");
    let mut invariants = Invariants::new(&game);
    let mut printing = Printing::new(world, bounds);
    run_seasons(
        &mut game,
        RunOptions::seasons(seasons),
        &mut (&mut invariants, &mut printing),
    )
    .unwrap_or_else(|error| panic!("seed {seed}: {error}"));
    assert_eq!(printing.log.after_each_season.len(), seasons as usize);
    assert!(
        invariants.is_clean(),
        "seed {seed}: {}",
        invariants.report()
    );
}
