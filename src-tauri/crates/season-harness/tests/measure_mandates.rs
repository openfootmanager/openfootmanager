//! What the board asks of each club's league season, and how often it is met (#1510).
//!
//! One run per seed of the gate world for [`SEASONS`] seasons. For every league edition the board
//! sets mandates for, it prints:
//!
//! * `MANDATE`, one per club: its Club OVR rank among the edition's rated clubs, the place and the
//!   points the board asks for, the points it asked before the floor, the wins milestone, the
//!   board's ambition, and, once the edition is over, where the club finished, its points and
//!   whether the mandate was met (the place or the points).
//! * `MANDATE_EDITION`, one per edition: its clubs, how many were asked for the title, and the
//!   targets in OVR-rank order.
//!
//! * `MANDATE_MISSING`, once per edition the board forecast but set no mandates for.
//!
//! and at the end of the seeds, `MANDATE_SUMMARY`: the editions with no title demand and with one
//! (never more, by the rule), the mean of target minus OVR rank, and the share of mandates met, by
//! season of the run and by OVR-rank fifth of the league.
//!
//! `MANDATE_SEEDS`: an inclusive range, `21-24` by default; `21-21` is one seed, and a reversed
//! range is refused rather than run as no seeds at all.
//!
//! Measurement only: the test is `#[ignore]`d and prints its rows, so it runs outside the PR gate,
//! in release mode, from the repository root:
//!
//! `cargo test --release --manifest-path src-tauri/Cargo.toml -p season-harness --test measure_mandates -- --ignored --nocapture`

use std::collections::{BTreeMap, HashSet};

use domain::board::{MandateKind, SeasonMandate};
use domain::league::standings_in_order;
use ofm_core::game::Game;
use season_harness::driver::{RunOptions, SeasonObserver, run_seasons};
use season_harness::played::{Edition, editions};
use season_harness::worlds::{Scope, WorldSpec};

const SEASONS: u32 = 3;

/// A league edition: its competition and its season.
type EditionKey = (String, u32);

#[derive(Default)]
struct Tally {
    mandates: u32,
    met: u32,
    target_minus_rank: i64,
}

impl Tally {
    fn add(&mut self, met: Option<bool>, target_minus_rank: Option<i64>) {
        self.mandates += 1;
        self.met += u32::from(met == Some(true));
        self.target_minus_rank += target_minus_rank.unwrap_or(0);
    }

    fn line(&self) -> String {
        let share = |part: u32| f64::from(part) / f64::from(self.mandates.max(1));
        format!(
            "mandates {} met {:.3} mean_target_minus_rank {:.2}",
            self.mandates,
            share(self.met),
            self.target_minus_rank as f64 / f64::from(self.mandates.max(1))
        )
    }
}

#[derive(Default)]
struct Summary {
    editions_by_titles: BTreeMap<usize, u32>,
    /// League editions the board forecast but set no mandates for.
    editions_without_mandates: u32,
    by_run_season: BTreeMap<u32, Tally>,
    by_rank_fifth: BTreeMap<u32, Tally>,
}

struct MandateRows<'a> {
    seed: u64,
    run_season: u32,
    seen: HashSet<EditionKey>,
    /// Editions forecast with no mandates, reported once.
    without_mandates: HashSet<EditionKey>,
    reported: HashSet<EditionKey>,
    summary: &'a mut Summary,
}

fn edition_mandates<'g>(game: &'g Game, league: &Edition<'_>) -> Vec<&'g SeasonMandate> {
    game.board
        .mandates
        .iter()
        .filter(|mandate| {
            mandate.kind == MandateKind::FullEdition
                && mandate.competition_id == league.id
                && mandate.season == league.season
        })
        .collect()
}

fn ovr_rank(game: &Game, mandate: &SeasonMandate) -> Option<u32> {
    game.board
        .forecasts
        .iter()
        .find(|forecast| {
            forecast.club_id == mandate.club_id
                && forecast.competition_id == mandate.competition_id
                && forecast.season == mandate.season
        })
        .map(|forecast| forecast.ovr_rank)
}

impl<'a> MandateRows<'a> {
    fn new(seed: u64, summary: &'a mut Summary) -> Self {
        Self {
            seed,
            run_season: 1,
            seen: HashSet::new(),
            without_mandates: HashSet::new(),
            reported: HashSet::new(),
            summary,
        }
    }

    // The board drops old mandates with their forecasts, even between user rollovers.
    fn read_editions(&mut self, game: &Game, season: u32) {
        self.run_season = season;
        for league in editions(game).filter(Edition::is_league) {
            let edition = (league.id.to_owned(), league.season);
            if self.reported.contains(&edition) {
                continue;
            }
            let finished = league.is_finished_league();
            if !finished && self.seen.contains(&edition) {
                continue;
            }
            let mandates = edition_mandates(game, &league);
            if mandates.is_empty() {
                self.report_missing_mandates(game, &league, edition);
                continue;
            }
            if self.seen.insert(edition.clone()) {
                self.read_new_edition(game, &league, &mandates);
            }
            if finished {
                self.read_completed_edition(game, &league, mandates);
                self.reported.insert(edition);
            }
        }
    }

    /// Prints each edition's mandates the first day they are seen.
    fn read_new_edition(&mut self, game: &Game, league: &Edition<'_>, mandates: &[&SeasonMandate]) {
        let mut by_rank: Vec<(u32, Option<u32>)> = mandates
            .iter()
            .map(|mandate| {
                (
                    ovr_rank(game, mandate).unwrap_or(0),
                    mandate.position_target,
                )
            })
            .collect();
        by_rank.sort();
        let titles = mandates
            .iter()
            .filter(|mandate| mandate.position_target == Some(1))
            .count();
        *self.summary.editions_by_titles.entry(titles).or_default() += 1;
        // The title margin is set in expected places; a six-point lead is about one.
        let mut requests: Vec<f64> = mandates
            .iter()
            .map(|mandate| mandate.requested_points)
            .collect();
        requests.sort_by(|left, right| right.total_cmp(left));
        let lead = match requests.as_slice() {
            [first, second, ..] => first - second,
            _ => 0.0,
        };
        let targets: Vec<String> = by_rank
            .iter()
            .map(|(_, target)| target.map_or("-".into(), |place| place.to_string()))
            .collect();
        println!(
            "MANDATE_EDITION seed {} run_season {} league {} season {} clubs {} titles {} lead_points {:.1} targets_by_rank {}",
            self.seed,
            self.run_season,
            league.id,
            league.season,
            mandates.len(),
            titles,
            lead,
            targets.join(",")
        );
    }

    /// Prints an edition the board forecast but set no mandates for, once: every club should
    /// have one, so a row here is a gap in the rule.
    fn report_missing_mandates(&mut self, game: &Game, league: &Edition<'_>, edition: EditionKey) {
        let forecast = game.board.forecasts.iter().any(|forecast| {
            forecast.competition_id == league.id && forecast.season == league.season
        });
        if !forecast || !self.without_mandates.insert(edition) {
            return;
        }
        self.summary.editions_without_mandates += 1;
        println!(
            "MANDATE_MISSING seed {} run_season {} league {} season {} started {}",
            self.seed,
            self.run_season,
            league.id,
            league.season,
            league.has_started()
        );
    }

    /// Prints each club's mandate of the editions just completed, with its outcome.
    fn read_completed_edition(
        &mut self,
        game: &Game,
        league: &Edition<'_>,
        mandates: Vec<&SeasonMandate>,
    ) {
        let finishing = standings_in_order(league.standings);
        let clubs = finishing.len() as u32;
        for mandate in mandates {
            let finished = finishing
                .iter()
                .position(|entry| entry.team_id == mandate.club_id)
                .map(|index| index as u32 + 1);
            let points = finishing
                .iter()
                .find(|entry| entry.team_id == mandate.club_id)
                .map(|entry| entry.points);
            let met = finished.zip(points).map(|(place, points)| {
                mandate
                    .position_target
                    .is_some_and(|target| place <= target)
                    || points >= mandate.points_floor
            });
            let rank = ovr_rank(game, mandate);
            let ambition: f64 = mandate.ambition.iter().map(|factor| factor.points).sum();
            let target_minus_rank = rank
                .zip(mandate.position_target)
                .map(|(rank, target)| i64::from(target) - i64::from(rank));
            self.summary
                .by_run_season
                .entry(self.run_season)
                .or_default()
                .add(met, target_minus_rank);
            if let Some(rank) = rank {
                let fifth = ((rank - 1) * 5 / clubs.max(1)) + 1;
                self.summary
                    .by_rank_fifth
                    .entry(fifth)
                    .or_default()
                    .add(met, target_minus_rank);
            }
            println!(
                "MANDATE seed {} run_season {} league {} season {} clubs {} club {} rank {} target {} floor {} requested {:.1} games {} wins {} ambition {:.2} finished {} points {} met {}",
                self.seed,
                self.run_season,
                league.id,
                league.season,
                clubs,
                mandate.club_id,
                rank.map_or("-".into(), |rank| rank.to_string()),
                mandate
                    .position_target
                    .map_or("-".into(), |target| target.to_string()),
                mandate.points_floor,
                mandate.requested_points,
                mandate.games,
                mandate.expected_wins,
                ambition,
                finished.map_or("-".into(), |place| place.to_string()),
                points.map_or("-".into(), |points| points.to_string()),
                met.map_or("-".into(), |met| met.to_string()),
            );
        }
    }
}

impl SeasonObserver for MandateRows<'_> {
    fn on_day_end(&mut self, game: &Game, season: u32, _day: u32) {
        self.read_editions(game, season);
    }

    fn on_before_rollover(&mut self, game: &Game, season: u32) {
        self.read_editions(game, season);
    }
}

fn seeds() -> std::ops::RangeInclusive<u64> {
    let range = std::env::var("MANDATE_SEEDS").unwrap_or_else(|_| "21-24".into());
    seed_range(&range).unwrap_or_else(|refused| panic!("MANDATE_SEEDS={range}: {refused}"))
}

/// The seeds of `first-last`, both included. A reversed range would run nothing and still print
/// an empty summary that reads as a clean run, so it is refused.
fn seed_range(range: &str) -> Result<std::ops::RangeInclusive<u64>, String> {
    let (first, last) = range
        .split_once('-')
        .ok_or_else(|| "expected first-last".to_string())?;
    let first: u64 = first
        .trim()
        .parse()
        .map_err(|_| format!("{first:?} is not a seed"))?;
    let last: u64 = last
        .trim()
        .parse()
        .map_err(|_| format!("{last:?} is not a seed"))?;
    if first > last {
        return Err(format!("{first} comes after {last}: no seed would run"));
    }
    Ok(first..=last)
}

/// Given a seed range written forwards, as one seed, and backwards
/// When it is read
/// Then the first two are the seeds they name, and the reversed one is refused, not run as none
#[test]
fn a_reversed_seed_range_is_refused() {
    assert_eq!(seed_range("21-24"), Ok(21..=24));
    assert_eq!(seed_range("21-21"), Ok(21..=21));
    assert!(seed_range("24-21").is_err());
}

/// Given the gate world on each seed
/// When it plays three seasons, the board setting every league edition's mandates
/// Then the rows and the summary are printed for the calibration report (measurement only)
#[test]
#[ignore = "measurement: run in release with --ignored --nocapture"]
fn measure_mandates() {
    let mut summary = Summary::default();
    for seed in seeds() {
        let mut game = WorldSpec::gate(seed)
            .with_scope(Scope::Followed)
            .build()
            .expect("the world builds");
        let mut rows = MandateRows::new(seed, &mut summary);
        rows.read_editions(&game, 1);
        run_seasons(&mut game, RunOptions::seasons(SEASONS), &mut rows).expect("the run");
    }
    println!(
        "MANDATE_SUMMARY editions_without_mandates {}",
        summary.editions_without_mandates
    );
    for (titles, editions) in &summary.editions_by_titles {
        println!("MANDATE_SUMMARY editions_with_title_demands {titles} count {editions}");
    }
    for (season, tally) in &summary.by_run_season {
        println!("MANDATE_SUMMARY run_season {season} {}", tally.line());
    }
    for (fifth, tally) in &summary.by_rank_fifth {
        println!("MANDATE_SUMMARY ovr_rank_fifth {fifth} {}", tally.line());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::board::ClubEditionForecast;
    use domain::edition_archive::CompletedEdition;
    use domain::league::{League, StandingEntry};
    use domain::manager::Manager;
    use ofm_core::clock::GameClock;

    /// Given a renewed league whose old mandate was met by place alone
    /// When the daily read sees its archive before the board drops the mandate
    /// Then two rollovers leave one title demand and one success in the season it finished.
    #[test]
    fn an_archived_mandate_is_scored_once_before_it_expires() {
        let clock = GameClock::new("2026-09-01T00:00:00Z".parse().unwrap());
        let manager = Manager::new(
            "manager".into(),
            "A".into(),
            "B".into(),
            "1980-01-01".into(),
            "ENG".into(),
        );
        let mut game = Game::new(clock, manager, vec![], vec![], vec![], vec![]);
        let clubs = vec!["beta".into(), "alpha".into()];
        game.competitions.push(League::new(
            "division".into(),
            "Division".into(),
            2027,
            &clubs,
        ));
        let mut winner = StandingEntry::new("alpha".into());
        winner.record_result(1, 0);
        game.edition_archive.push(CompletedEdition {
            competition_id: "division".into(),
            season: 2026,
            completed_on: "2026-09-01".into(),
            champion_id: "alpha".into(),
            participant_ids: clubs,
            standings: vec![winner, StandingEntry::new("beta".into())],
            fixtures: vec![],
            groups: vec![],
            knockout_rounds: vec![],
        });
        game.board.mandates.push(SeasonMandate {
            club_id: "alpha".into(),
            competition_id: "division".into(),
            season: 2026,
            kind: MandateKind::FullEdition,
            position_target: Some(1),
            points_floor: 5,
            ..Default::default()
        });
        game.board.forecasts.push(ClubEditionForecast {
            club_id: "alpha".into(),
            competition_id: "division".into(),
            season: 2026,
            ovr_rank: 2,
            ..Default::default()
        });
        let mut summary = Summary::default();
        let mut rows = MandateRows::new(1, &mut summary);

        rows.on_day_end(&game, 1, 1);
        rows.on_day_end(&game, 1, 2);
        game.board.mandates.clear();
        game.board.forecasts.clear();
        rows.on_before_rollover(&game, 1);
        rows.on_before_rollover(&game, 2);

        assert_eq!(summary.editions_by_titles.get(&1), Some(&1));
        assert_eq!(summary.by_run_season.len(), 1);
        let tally = &summary.by_run_season[&1];
        assert_eq!(
            (tally.mandates, tally.met, tally.target_minus_rank),
            (1, 1, -1)
        );
    }
}
