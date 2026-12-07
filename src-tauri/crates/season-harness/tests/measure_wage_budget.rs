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
    for (index, flows) in log.flows.seasons.iter().enumerate() {
        print_flows(index + 1, flows);
    }
}
