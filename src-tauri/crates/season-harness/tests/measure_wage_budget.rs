//! Each division's wage bill against its wage budget, per season (#1535): AI clubs and the user's
//! club, with the staff share of the bill, the cash, and the share of clubs the 110% hire cap
//! would refuse.
//!
//! Measurement only: the test is `#[ignore]`d and prints its numbers, so it runs outside the PR
//! gate, in release mode like the shipped game:
//!
//! `cargo test --release -p season-harness --test measure_wage_budget -- --ignored --nocapture`

use ofm_core::end_of_season::EndOfSeasonSummary;
use ofm_core::game::Game;
use season_harness::driver::{RunOptions, SeasonObserver, run_seasons};
use season_harness::staff_distribution::staff_distribution_report;
use season_harness::wage_budget::{
    ClubWages, SeasonWageFlows, WageFlow, WageFlowLog, WageLog, wage_snapshot,
};
use season_harness::worlds::WorldSpec;

const SEASONS: u32 = 20;
/// `contract_wage_policy::WAGE_SOFT_CAP_PCT`: a signing is refused when the bill would pass it.
const HIRE_CAP: f64 = 1.10;

fn percentile(sorted: &[f64], share: f64) -> f64 {
    if sorted.is_empty() {
        return f64::NAN;
    }
    let index = ((sorted.len() - 1) as f64 * share).round() as usize;
    sorted[index]
}

fn sorted(values: impl Iterator<Item = f64>) -> Vec<f64> {
    let mut values: Vec<f64> = values.collect();
    values.sort_by(f64::total_cmp);
    values
}

fn print_group(label: &str, tier: u32, kind: &str, clubs: &[&ClubWages]) {
    if clubs.is_empty() {
        return;
    }
    let ratios = sorted(clubs.iter().map(|club| club.bill_to_budget()));
    let bills = sorted(clubs.iter().map(|club| club.weekly_bill as f64));
    let staff = sorted(clubs.iter().map(|club| club.weekly_staff_bill as f64));
    let budgets = sorted(clubs.iter().map(|club| club.weekly_budget as f64));
    let worth_to_budget = sorted(
        clubs
            .iter()
            .map(|club| club.weekly_worth_bill as f64 / club.weekly_budget.max(1) as f64),
    );
    let bill_to_worth = sorted(
        clubs
            .iter()
            .map(|club| club.weekly_bill as f64 / club.weekly_worth_bill.max(1) as f64),
    );
    let cash = sorted(clubs.iter().map(|club| club.cash as f64));
    let over = clubs
        .iter()
        .filter(|club| club.bill_to_budget() > 1.0)
        .count();
    let refused = clubs
        .iter()
        .filter(|club| club.bill_to_budget() > HIRE_CAP)
        .count();
    let share = |count: usize| count as f64 * 100.0 / clubs.len() as f64;
    eprintln!(
        "{label:>12} | div {tier} {kind:<4} | n {:>3} | bill/budget p10 {:.2} p50 {:.2} p90 {:.2} | over budget {:>5.1}% | over {:.0}% cap {:>5.1}% | worth bill/budget p50 {:.2}, bill/worth bill p50 {:.2} | median bill {:>7.0} (staff {:>5.0}) budget {:>7.0} cash {:>10.0}",
        clubs.len(),
        percentile(&ratios, 0.1),
        percentile(&ratios, 0.5),
        percentile(&ratios, 0.9),
        share(over),
        HIRE_CAP * 100.0,
        share(refused),
        percentile(&worth_to_budget, 0.5),
        percentile(&bill_to_worth, 0.5),
        percentile(&bills, 0.5),
        percentile(&staff, 0.5),
        percentile(&budgets, 0.5),
        percentile(&cash, 0.5),
    );
}

fn print_snapshot(label: &str, rows: &[ClubWages]) {
    let mut tiers: Vec<u32> = rows.iter().map(|club| club.division_priority).collect();
    tiers.sort_unstable();
    tiers.dedup();
    for tier in tiers {
        let ai: Vec<&ClubWages> = rows
            .iter()
            .filter(|club| club.division_priority == tier && !club.is_user)
            .collect();
        let user: Vec<&ClubWages> = rows
            .iter()
            .filter(|club| club.division_priority == tier && club.is_user)
            .collect();
        print_group(label, tier, "AI", &ai);
        print_group(label, tier, "user", &user);
    }
    let everyone: Vec<&ClubWages> = rows.iter().filter(|club| !club.is_user).collect();
    print_group(label, 0, "ALL", &everyone);
}

fn measure(name: &str, spec: WorldSpec) {
    let mut game = spec.build().expect("the world builds");
    eprintln!("{name}");
    let mut log = WageLog {
        opening: wage_snapshot(&game),
        ..WageLog::default()
    };
    print_snapshot("opening", &log.opening);
    run_seasons(&mut game, RunOptions::seasons(SEASONS), &mut log).expect("the run completes");
    for (index, (before, after)) in log
        .before_each_rollover
        .iter()
        .zip(&log.after_each_season)
        .enumerate()
    {
        print_snapshot(&format!("S{} end", index + 1), before);
        print_snapshot(&format!("S{} start", index + 2), after);
    }
}

/// Given the shipped world on seeds 1 and 2
/// When twenty seasons are played
/// Then, at the end of each season and after its rollover, each division's AI clubs and the user's
///      club are printed with bill over budget (p10, median, p90), the share over budget and over
///      the hire cap, and the median bill, staff bill, budget and cash.
#[test]
#[ignore = "measurement, run by hand in release mode"]
fn the_wage_bill_against_the_budget_over_twenty_seasons() {
    for seed in 1..=2 {
        measure(
            &format!("shipped world, seed {seed}"),
            WorldSpec::shipped(seed),
        );
    }
}

fn flow_line(label: &str, flows: &[WageFlow; 2]) -> String {
    format!(
        "{label}: within cap n {} (raised {}) net {:+}; over cap n {} (raised {}) net {:+}; all n {} net {:+}",
        flows[0].count,
        flows[0].raised,
        flows[0].net(),
        flows[1].count,
        flows[1].raised,
        flows[1].net(),
        flows[0].count + flows[1].count,
        flows[0].net() + flows[1].net(),
    )
}

fn print_flows(season: usize, flows: &SeasonWageFlows) {
    eprintln!("FLOW S{season} (weekly wage, all AI clubs summed)");
    eprintln!("  {}", flow_line("renewals      ", &flows.renewals));
    eprintln!(
        "  {}",
        flow_line("signed (club) ", &flows.signings_from_a_club)
    );
    eprintln!(
        "  {}",
        flow_line("signed (none) ", &flows.signings_from_none)
    );
    eprintln!(
        "  {}",
        flow_line("left (to club)", &flows.departures_to_a_club)
    );
    eprintln!(
        "  {}",
        flow_line("left (to none)", &flows.departures_to_none)
    );
    let renewals = &flows.renewals;
    let before = renewals[0].wage_before + renewals[1].wage_before;
    let after = renewals[0].wage_after + renewals[1].wage_after;
    if before > 0 {
        eprintln!(
            "  renewals priced at {:.3} of the wage they replaced",
            after as f64 / before as f64
        );
    }
}

/// Both logs at once, so one run gives the bills against the budgets and where they change.
#[derive(Default)]
struct Both {
    wages: WageLog,
    flows: WageFlowLog,
}

impl SeasonObserver for Both {
    fn on_day_end(&mut self, game: &Game, season: u32, day: u32) {
        self.flows.on_day_end(game, season, day);
    }

    fn on_before_rollover(&mut self, game: &Game, season: u32) {
        self.wages.on_before_rollover(game, season);
    }

    fn on_season_end(&mut self, game: &Game, summary: &EndOfSeasonSummary, season: u32) {
        self.wages.on_season_end(game, summary, season);
        self.flows.on_season_end(game, summary, season);
        let free_agents = game
            .players
            .iter()
            .filter(|player| !player.retired && player.team_id.is_none())
            .count();
        // Printed now and not at the end: a long run shows its progress, and a stopped one keeps it.
        if let (Some(before), Some(after)) = (
            self.wages.before_each_rollover.last(),
            self.wages.after_each_season.last(),
        ) {
            print_world(&format!("S{season} end"), before);
            print_world(&format!("S{} start", season + 1), after);
        }
        let staff: Vec<String> = staff_distribution_report(game)
            .roles
            .iter()
            .map(|role| format!("{:?} {}", role.role, role.at_clubs.count()))
            .collect();
        eprintln!(
            "STAFF after S{season}, members at clubs by role: {}",
            staff.join(", ")
        );
        eprintln!(
            "CENSUS after S{season}: free agents {free_agents}, emergency squad-floor top-ups so far {}",
            game.squad_floor_top_ups.len()
        );
    }
}

fn print_world(label: &str, rows: &[ClubWages]) {
    let everyone: Vec<&ClubWages> = rows.iter().filter(|club| !club.is_user).collect();
    print_group(label, 0, "ALL", &everyone);
}

/// Given the shipped world on seed 1
/// When the seasons named by `OFM_MEASURE_SEASONS` (eight by default) are played
/// Then the world's AI clubs are printed at the end of each season and after its rollover (the bill
///      over the budget, the share over budget and over the cap, the median bill, budget and cash),
///      and for each season the AI clubs' weekly-wage changes by kind (renewals, signings from a
///      club and from none, departures to a club and to none), each split by whether the club was
///      past the 110% hire cap the day before, with the renewal price over the wage it replaced.
#[test]
#[ignore = "measurement, run by hand in release mode"]
fn where_the_wage_bill_grows() {
    let seasons = std::env::var("OFM_MEASURE_SEASONS")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(8);
    let mut game = WorldSpec::shipped(1).build().expect("the world builds");
    let mut log = Both::default();
    log.flows.observe_opening(&game);
    run_seasons(&mut game, RunOptions::seasons(seasons), &mut log).expect("the run completes");
    for (index, flows) in log.flows.seasons.iter().enumerate() {
        print_flows(index + 1, flows);
    }
}
