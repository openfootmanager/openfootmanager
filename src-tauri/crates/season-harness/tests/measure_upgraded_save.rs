//! An upgraded save under the board's one wage rule (#1535): AI clubs whose bills are far past
//! their budgets, as a save made before the rule has them, and what the rule does to their youth
//! intake and their bills over the seasons that follow.
//!
//! The world plays three seasons under the current rules; then each AI player's wage is scaled by
//! 1.28 (the bill/worth ratio the develop baseline reaches by its sixth season is about 1.3), through
//! a recorded renewal movement, as a renewal does (a recorded contract cannot be staged over), and
//! each AI club's budget is set to a 1.65th of its bill (the baseline's bill over budget from S6). It
//! simulates a save from develop or 0.3.x in season four or later: it does not load one. Measurement only: `#[ignore]`d, release mode:
//!
//! `OFM_MEASURE_SEASONS=8 cargo test --release -p season-harness --test measure_upgraded_save -- --ignored --nocapture`

use std::collections::{HashMap, HashSet};

use domain::contract_ledger::{ContractRecord, ContractSource};
use domain::player::{PlayerMovementEntry, PlayerMovementKind, SquadRole};
use ofm_core::end_of_season::EndOfSeasonSummary;
use ofm_core::finances::calc_wages;
use ofm_core::game::Game;
use season_harness::driver::{RunOptions, SeasonObserver, run_seasons};
use season_harness::worlds::WorldSpec;

/// How much more than its worth an old-rule squad's wages come to.
const OLD_RULE_WAGE_FACTOR: f64 = 1.28;
/// The old-rule bill over its budget.
const OLD_RULE_BILL_OVER_BUDGET: f64 = 1.65;

fn ai_clubs(game: &Game) -> Vec<String> {
    let user = game.manager.team_id.as_deref();
    game.teams
        .iter()
        .filter(|team| Some(team.id.as_str()) != user)
        .map(|team| team.id.clone())
        .collect()
}

struct Nothing;
impl SeasonObserver for Nothing {}

/// Prints, at each season's end, the AI clubs' bill over budget and how many took no youngster.
#[derive(Default)]
struct Intake {
    before: HashSet<String>,
}

fn ratios_p90(values: &[f64]) -> f64 {
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    sorted[(sorted.len() - 1) * 9 / 10]
}

fn median(values: &mut [f64]) -> f64 {
    values.sort_by(f64::total_cmp);
    values[values.len() / 2]
}

impl SeasonObserver for Intake {
    fn on_before_rollover(&mut self, game: &Game, _season: u32) {
        self.before = game
            .players
            .iter()
            .map(|player| player.id.clone())
            .collect();
    }

    fn on_season_end(&mut self, game: &Game, _summary: &EndOfSeasonSummary, season: u32) {
        let clubs = ai_clubs(game);
        let took_someone = |club: &str| {
            game.players.iter().any(|player| {
                !self.before.contains(&player.id)
                    && player.squad_role == SquadRole::Youth
                    && player.contract_club_id() == Some(club)
            })
        };
        let without = clubs.iter().filter(|club| !took_someone(club)).count();
        let mut ratios: Vec<f64> = clubs
            .iter()
            .filter_map(|id| {
                let team = game.teams.iter().find(|team| &team.id == id)?;
                Some(calc_wages(game, id) as f64 / team.wage_budget.max(1) as f64)
            })
            .collect();
        let over_cap = ratios.iter().filter(|ratio| **ratio > 1.10).count();
        let p90 = ratios_p90(&ratios);
        eprintln!(
            "UPGRADED after season {season}: AI clubs {} | took no youngster {} ({:.1}%) | median bill/budget {:.2} p90 {:.2} | over the 110% cap {} ({:.1}%)",
            clubs.len(),
            without,
            without as f64 * 100.0 / clubs.len() as f64,
            median(&mut ratios),
            p90,
            over_cap,
            over_cap as f64 * 100.0 / clubs.len() as f64,
        );
    }
}

/// Given the shipped world after three seasons under the current rules, then every AI club's
///       contracts re-priced to 1.28 times and its budget set to a 1.65th of its bill
/// When the seasons named by `OFM_MEASURE_SEASONS` (eight by default) are played on
/// Then, each season, the number of AI clubs that took no youngster and the median bill over budget
///      are printed
#[test]
#[ignore = "measurement, run by hand in release mode"]
fn an_upgraded_save_over_its_cap_and_its_youth_intake() {
    let seasons = std::env::var("OFM_MEASURE_SEASONS")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(8);
    let mut game = WorldSpec::shipped(1).build().expect("the world builds");
    run_seasons(&mut game, RunOptions::seasons(3), &mut Nothing).expect("the lead-in completes");

    let clubs: HashSet<String> = ai_clubs(&game).into_iter().collect();
    let bill_before: i64 = clubs.iter().map(|id| calc_wages(&game, id)).sum();
    let today = game.clock.current_date.date_naive().to_string();
    let names: HashMap<String, String> = game
        .teams
        .iter()
        .map(|team| (team.id.clone(), team.name.clone()))
        .collect();
    for player in &mut game.players {
        let Some(club) = player.team_id.clone().filter(|id| clubs.contains(id)) else {
            continue;
        };
        // A recorded contract is changed by recording a movement, as a renewal does; the dates stay.
        let wage = (f64::from(player.wage()) * OLD_RULE_WAGE_FACTOR).round() as u32;
        let record = ContractRecord {
            start: player.contract_start().map(str::to_string),
            end: player.contract_end().map(str::to_string),
            weekly_wage: wage,
            source: ContractSource::Renewal,
        };
        let entry = PlayerMovementEntry {
            to_team_name: names.get(&club).cloned(),
            to_team_id: Some(club),
            contract: Some(record),
            ..PlayerMovementEntry::new(today.clone(), PlayerMovementKind::Renewal)
        };
        player
            .record_movement(entry)
            .expect("the renewal is recorded");
    }
    let bill_after: i64 = clubs.iter().map(|id| calc_wages(&game, id)).sum();
    let inflation = bill_after as f64 / bill_before as f64;
    eprintln!(
        "UPGRADED setup: the AI clubs' wage bill {bill_before} -> {bill_after} ({inflation:.3} times)"
    );
    assert!(
        (1.22..=1.30).contains(&inflation),
        "the player wages were not scaled by 1.28 (the bill, staff included, rose {inflation} times)"
    );
    let bills: Vec<(String, i64)> = clubs
        .iter()
        .map(|id| (id.clone(), calc_wages(&game, id)))
        .collect();
    for (id, bill) in bills {
        if let Some(team) = game.teams.iter_mut().find(|team| team.id == id) {
            team.wage_budget = (bill as f64 / OLD_RULE_BILL_OVER_BUDGET) as i64;
        }
    }

    run_seasons(
        &mut game,
        RunOptions::seasons(seasons),
        &mut Intake::default(),
    )
    .expect("the run completes");
}
