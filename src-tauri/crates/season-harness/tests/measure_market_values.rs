//! What players are valued at, what clubs pay for them, and what that does to the clubs' money and to
//! where the best players play, season by season (#1539).
//!
//! Compare two builds on the same seeds: one that updates the values and one that does not. Never
//! pool seeds.
//!
//! `OFM_MEASURE_WORLD=shipped OFM_MEASURE_SEED=1 OFM_MEASURE_SEASONS=20 cargo test --release --locked --manifest-path src-tauri/Cargo.toml -p season-harness --test measure_market_values -- --ignored --nocapture`

use domain::finance::CashKind;
use domain::player::AuthoredValue;
use ofm_core::contracts::remember_authored_values;
use ofm_core::end_of_season::EndOfSeasonSummary;
use ofm_core::game::Game;
use season_harness::distribution::distribution_report;
use season_harness::driver::{RunOptions, SeasonObserver, run_seasons};
use season_harness::economy::{ClubSeason, EconomyLog};
use season_harness::market_values::{ORDINARY_FEE, ValueLog, ValueSeason};
use season_harness::worlds::WorldSpec;

/// How many times the formula's figure an author asks for each player in the `authored` world: far
/// enough from it that keeping the price and dropping it give different money.
const AUTHORED_FACTOR: u64 = 4;

/// Nearest rank, as `measure_economy` reads its percentiles.
fn percentile(values: &[f64], share: f64) -> f64 {
    if values.is_empty() {
        return f64::NAN;
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    sorted[((sorted.len() - 1) as f64 * share).round() as usize]
}

/// Gives every player of the opening world a price an author would have set.
fn author_every_player(game: &mut Game) {
    for player in &mut game.players {
        player.market_value *= AUTHORED_FACTOR;
        player.authored_value = Some(AuthoredValue {
            value: player.market_value,
            worth_at_start: 0,
        });
    }
    remember_authored_values(game);
}

fn print_money(label: &str, clubs: &[ClubSeason]) {
    let cash: Vec<f64> = clubs.iter().map(|club| club.closing_cash as f64).collect();
    let below_zero =
        cash.iter().filter(|cash| **cash < 0.0).count() as f64 * 100.0 / clubs.len().max(1) as f64;
    let bill_to_budget: Vec<f64> = clubs
        .iter()
        .filter(|club| club.wage_budget > 0)
        .map(|club| club.weekly_wage_bill as f64 / club.wage_budget as f64)
        .collect();
    let wages: i64 = clubs.iter().map(|club| club.weekly_wage_bill).sum();
    let posted = |kind| clubs.iter().map(|club| club.of(kind)).sum::<i64>();
    eprintln!(
        "{label} MONEY clubs {} | cash<0 {below_zero:.1}% | cash p10 {:.0} p50 {:.0} | bill/budget p50 {:.2} | wages a week {wages} | fees paid {} received {} | transfers {}",
        clubs.len(),
        percentile(&cash, 0.1),
        percentile(&cash, 0.5),
        percentile(&bill_to_budget, 0.5),
        -posted(CashKind::TransferFeeOut),
        posted(CashKind::TransferFeeIn),
        clubs.iter().map(|club| club.transfers_in).sum::<usize>(),
    );
}

fn print_values(label: &str, season: &ValueSeason) {
    let ratios = season.fee_ratios();
    let outside = ratios
        .iter()
        .filter(|ratio| !ORDINARY_FEE.contains(*ratio))
        .count();
    eprintln!(
        "{label} VALUES off the formula {} | opening players {} mean value {:.0} | fee/worth p10 {:.2} p50 {:.2} p90 {:.2}, outside {:.2}-{:.2}: {outside} of {} | bought at 33 or older {} | loan options used {} (runs begin no loans)",
        season.off_formula,
        season.opening_players,
        season.opening_players_mean_value,
        percentile(&ratios, 0.1),
        percentile(&ratios, 0.5),
        percentile(&ratios, 0.9),
        ORDINARY_FEE.start(),
        ORDINARY_FEE.end(),
        ratios.len(),
        season.veterans_bought(),
        season.loan_options_used(),
    );
}

fn print_players(label: &str, game: &Game, season: &ValueSeason) {
    let report = distribution_report(game);
    eprintln!(
        "{label} PLAYERS S {:.2}% A {:.2}% wonderkids {:.2}% | S and A at the ten richest clubs {:.1}%",
        report.senior_ovr_s_share * 100.0,
        report.senior_ovr_a_share * 100.0,
        report.wonderkid_share * 100.0,
        season.top_players_at_the_richest * 100.0,
    );
}

/// Prints each season as it ends, so a long run shows its progress and a stopped one keeps it.
struct Printing {
    run: String,
    economy: EconomyLog,
    values: ValueLog,
}

impl SeasonObserver for Printing {
    fn on_day_end(&mut self, game: &Game, season: u32, day: u32) {
        self.values.on_day_end(game, season, day);
    }

    fn on_before_rollover(&mut self, game: &Game, season: u32) {
        self.economy.on_before_rollover(game, season);
    }

    fn on_season_end(&mut self, game: &Game, summary: &EndOfSeasonSummary, season: u32) {
        self.economy.on_season_end(game, summary, season);
        self.values.on_season_end(game, summary, season);
        let label = format!("{} S{season}", self.run);
        if let (Some(clubs), Some(values)) = (
            self.economy.after_each_season.last(),
            self.values.after_each_season.last(),
        ) {
            print_money(&label, clubs);
            print_values(&label, values);
            print_players(&label, game, values);
        }
    }
}

/// Given the shipped world on seed 1 by default, or with `OFM_MEASURE_WORLD=authored` the same world
///       with an author's price on every opening player
/// When the seasons named by `OFM_MEASURE_SEASONS` (twenty by default) are played
/// Then each season prints the clubs' cash, wages and fees; the players whose value is not the
///      formula's, the opening players' mean value, the fees against worth, the veterans and loan
///      options bought; and the shares of the best players, with how many play for the richest clubs
#[test]
#[ignore = "measurement, run by hand in release mode"]
fn what_players_are_valued_at_and_what_clubs_pay_for_them() {
    let seasons = std::env::var("OFM_MEASURE_SEASONS")
        .map_or(20, |value| value.parse().expect("season count"));
    let seed =
        std::env::var("OFM_MEASURE_SEED").map_or(1, |value| value.parse().expect("world seed"));
    let world = std::env::var("OFM_MEASURE_WORLD").unwrap_or_else(|_| "shipped".to_string());
    let spec = match world.as_str() {
        "gate" => WorldSpec::gate(seed),
        "shipped" | "authored" => WorldSpec::shipped(seed),
        other => panic!("OFM_MEASURE_WORLD must be gate, shipped or authored, not {other}"),
    };
    let mut game = spec.build().expect("the world builds");
    if world == "authored" {
        author_every_player(&mut game);
    }
    let mut printing = Printing {
        run: format!("{world} seed {seed}"),
        economy: EconomyLog::default(),
        values: ValueLog::starting_from(&game),
    };

    run_seasons(&mut game, RunOptions::seasons(seasons), &mut printing)
        .unwrap_or_else(|error| panic!("seed {seed}: {error}"));

    assert_eq!(printing.values.after_each_season.len(), seasons as usize);
}
