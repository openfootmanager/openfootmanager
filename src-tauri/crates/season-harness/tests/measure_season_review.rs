//! How the board's season review moves its managers, by Club OVR decile, and who it sacks (#1514).
//!
//! One run per seed of the gate world for [`SEASONS`] seasons. It prints:
//!
//! * `REVIEW`, one per stint and league edition the board reviewed: the club's OVR decile in its
//!   edition, the verdict and what it moved the board by.
//! * `DEPARTURE`, one per stint that ended without a sacking: a stand-in replaced, a contract run
//!   out, a move.
//! * `SACKING`, one per manager the board sacked (the dismissal it records): the club's OVR
//!   decile, and where the stint stood against its mandate: `met` when the last edition it
//!   answered for was complete and its mandate met, read after the day's results; `on_pace`, the
//!   evening before, when the edition in play had its place or the floor's points pace; and
//!   `on_course` when the off-course guard holds the
//!   ended stint on course on the day of the sacking, after that day's results, as the board read
//!   it (its stored xP less the mandate's tolerance pro rata). The design's target for it is zero.
//!
//! and at the end, `REVIEW_SUMMARY` lines per decile: reviews by verdict and their mean change,
//! sackings, and the sackings of managers who had met their mandate or were on course. That last
//! pair is the design's first band: a manager who meets the board's expectations is never sacked.
//!
//! The measurement before the review is this file on the same tree with the review's call taken
//! out of the daily pass and the rollover's objective count restored for mandate seasons.
//!
//! `REVIEW_SEEDS`: an inclusive range, `21-24` by default. Measurement only, in release mode, from
//! the repository root:
//!
//! `cargo test --release --manifest-path src-tauri/Cargo.toml -p season-harness --test measure_season_review -- --ignored --nocapture`

use std::collections::{BTreeMap, HashMap, HashSet};

use domain::board::{MandateKind, ReviewVerdict, SeasonMandate, Stint};
use domain::league::{CompetitionType, League, StandingEntry};
use ofm_core::end_of_season::{EndOfSeasonSummary, is_league_complete};
use ofm_core::game::Game;
use season_harness::driver::{RunOptions, SeasonObserver, run_seasons};
use season_harness::worlds::{Scope, WorldSpec};

const SEASONS: u32 = 3;

/// Where a stint stood against its mandates, as last seen.
#[derive(Clone, Copy, Default)]
struct Standing {
    decile: Option<u32>,
    /// The last complete edition it answered for: whether its mandate was met.
    met: Option<bool>,
    /// The edition in play: whether it had its place or the floor's points pace.
    on_pace: Option<bool>,
}

#[derive(Default)]
struct DecileTally {
    reviews: BTreeMap<&'static str, u32>,
    change: i64,
    sackings: u32,
    sacked_after_meeting: u32,
    sacked_on_pace: u32,
    sacked_on_course: u32,
}

#[derive(Default)]
struct Observer {
    seed: u64,
    run_season: u32,
    reviews_seen: HashMap<u64, usize>,
    ended: HashSet<u64>,
    standings: HashMap<u64, Standing>,
    by_decile: BTreeMap<u32, DecileTally>,
}

fn verdict_name(verdict: ReviewVerdict) -> &'static str {
    match verdict {
        ReviewVerdict::Met => "met",
        ReviewVerdict::NearMiss => "near_miss",
        ReviewVerdict::Missed => "missed",
    }
}

/// The club's OVR decile in an edition, 1 the strongest, from the board's forecast.
fn decile(game: &Game, club_id: &str, competition_id: &str, season: u32) -> Option<u32> {
    game.board
        .forecasts
        .iter()
        .find(|forecast| {
            forecast.club_id == club_id
                && forecast.competition_id == competition_id
                && forecast.season == season
        })
        .map(|forecast| (forecast.ovr_rank - 1) * 10 / forecast.clubs.max(1) + 1)
}

fn answers_for(stint: &Stint, date: &str) -> bool {
    let day = date.get(..10).unwrap_or(date);
    let started = stint.started_on.as_str();
    day > started || (day == started && !stint.opened_after_the_days_matches)
}

/// The points and the matches the stint answered for in `league`.
fn answered(league: &League, stint: &Stint) -> (u32, u32) {
    let club = stint.club_id.as_str();
    league
        .fixtures
        .iter()
        .filter(|fixture| {
            fixture.counts_for_league_standings() && answers_for(stint, &fixture.date)
        })
        .filter_map(|fixture| {
            let result = fixture.result.as_ref()?;
            let (scored, conceded) = if fixture.home_team_id == club {
                (result.home_goals, result.away_goals)
            } else if fixture.away_team_id == club {
                (result.away_goals, result.home_goals)
            } else {
                return None;
            };
            Some(domain::league::league_points(scored, conceded))
        })
        .fold((0, 0), |(points, games), won| (points + won, games + 1))
}

fn mandate_of<'g>(game: &'g Game, league: &League, stint: &Stint) -> Option<&'g SeasonMandate> {
    let of_edition = |mandate: &&SeasonMandate| {
        mandate.club_id == stint.club_id
            && mandate.competition_id == league.id
            && mandate.season == league.season
    };
    let mandates = || game.board.mandates.iter().filter(of_edition);
    mandates()
        .find(|mandate| {
            mandate.kind == MandateKind::Remaining && mandate.stint_id == Some(stint.id)
        })
        .or_else(|| mandates().find(|mandate| mandate.kind == MandateKind::FullEdition))
}

fn place_in<'a>(league: &'a League, club_id: &str) -> Option<(u32, &'a StandingEntry)> {
    let table = league.sorted_standings();
    let index = table.iter().position(|entry| entry.team_id == club_id)?;
    league
        .standings
        .iter()
        .find(|entry| entry.team_id == club_id)
        .map(|entry| (index as u32 + 1, entry))
}

/// Where `stint` stands against the mandates of the league editions it answered for.
fn standing_of(game: &Game, stint: &Stint) -> Standing {
    let mut standing = Standing::default();
    for league in game
        .competitions
        .iter()
        .filter(|league| league.kind == CompetitionType::League)
    {
        let Some(mandate) = mandate_of(game, league, stint) else {
            continue;
        };
        let Some((place, entry)) = place_in(league, &stint.club_id) else {
            continue;
        };
        let (answered_points, answered_games) = answered(league, stint);
        if answered_games == 0 {
            continue;
        }
        let at_the_place = mandate.kind == MandateKind::FullEdition
            && mandate
                .position_target
                .is_some_and(|target| place <= target);
        standing.decile = decile(game, &stint.club_id, &league.id, league.season);
        if is_league_complete(league) {
            let points = match mandate.kind {
                MandateKind::FullEdition => entry.points,
                MandateKind::Remaining => answered_points,
            };
            standing.met = Some(at_the_place || points >= mandate.points_floor);
        } else {
            let on_pace = answered_points * mandate.games >= mandate.points_floor * answered_games;
            standing.on_pace = Some(at_the_place || on_pace);
        }
    }
    standing
}

/// Whether the board sacked the manager of a stint that just ended: the dismissal it records for
/// that club on that day, news of an AI manager's (`managerial_change_`) or the user's letter
/// (`board_fired_`), as `firing` writes them. A stand-in replaced, a contract run out or a move to
/// another club is a departure, not a sacking; so is the user's takeover of the club, which
/// displaces its manager through the same record (`career::bootstrap`).
fn was_sacked(game: &Game, stint: &Stint) -> bool {
    let Some(day) = stint.ended_on.as_deref() else {
        return false;
    };
    if game.manager.team_id.as_deref() == Some(stint.club_id.as_str())
        && game.manager.id != stint.manager_id
    {
        return false;
    }
    let news = format!("managerial_change_{}_{day}", stint.club_id);
    let letter = format!("board_fired_{}_{day}", stint.club_id);
    game.news.iter().any(|article| article.id == news)
        || game.messages.iter().any(|message| message.id == letter)
}

/// Where a stint that ended today stood. Whether its mandate was met is read now, after the day's
/// results, so a dismissal on the day the last match completes an edition counts against what that
/// match settled; the pace is the evening before's, as the board saw it going into the day.
fn departure_standing(game: &Game, stint: &Stint, before: Standing) -> Standing {
    let now = standing_of(game, stint);
    Standing {
        decile: now.decile.or(before.decile),
        met: now.met.or(before.met),
        on_pace: before.on_pace,
    }
}

impl Observer {
    fn read_reviews(&mut self, game: &Game) {
        for stint in &game.board.stints {
            let seen = self.reviews_seen.entry(stint.id).or_default();
            for review in &stint.reviews[*seen..] {
                let decile = decile(game, &stint.club_id, &review.competition_id, review.season);
                let name = verdict_name(review.verdict);
                println!(
                    "REVIEW seed {} run_season {} club {} league {} season {} decile {} verdict {} points_short {} change {}",
                    self.seed,
                    self.run_season,
                    stint.club_id,
                    review.competition_id,
                    review.season,
                    decile.map_or("-".into(), |decile| decile.to_string()),
                    name,
                    review.points_short,
                    review.change,
                );
                let tally = self.by_decile.entry(decile.unwrap_or(0)).or_default();
                *tally.reviews.entry(name).or_default() += 1;
                tally.change += i64::from(review.change);
            }
            *seen = stint.reviews.len();
        }
    }

    fn read_departures(&mut self, game: &Game) {
        for stint in &game.board.stints {
            if stint.ended_on.is_none() || !self.ended.insert(stint.id) {
                continue;
            }
            let before = self.standings.get(&stint.id).copied().unwrap_or_default();
            let standing = departure_standing(game, stint, before);
            let on_course = ofm_core::firing::on_course_for_the_mandate(game, stint);
            if !was_sacked(game, stint) {
                println!(
                    "DEPARTURE seed {} run_season {} club {} on {} decile {} on_course {}",
                    self.seed,
                    self.run_season,
                    stint.club_id,
                    stint.ended_on.as_deref().unwrap_or("-"),
                    standing
                        .decile
                        .map_or("-".into(), |decile| decile.to_string()),
                    on_course,
                );
                continue;
            }
            println!(
                "SACKING seed {} run_season {} club {} on {} decile {} met {} on_pace {} on_course {}",
                self.seed,
                self.run_season,
                stint.club_id,
                stint.ended_on.as_deref().unwrap_or("-"),
                standing
                    .decile
                    .map_or("-".into(), |decile| decile.to_string()),
                standing.met.map_or("-".into(), |met| met.to_string()),
                standing
                    .on_pace
                    .map_or("-".into(), |on_pace| on_pace.to_string()),
                on_course,
            );
            let tally = self
                .by_decile
                .entry(standing.decile.unwrap_or(0))
                .or_default();
            tally.sackings += 1;
            tally.sacked_after_meeting += u32::from(standing.met == Some(true));
            tally.sacked_on_pace += u32::from(standing.on_pace == Some(true));
            tally.sacked_on_course += u32::from(on_course);
        }
    }

    fn read_open_stints(&mut self, game: &Game) {
        for stint in game
            .board
            .stints
            .iter()
            .filter(|stint| stint.ended_on.is_none())
        {
            self.standings.insert(stint.id, standing_of(game, stint));
        }
    }

    fn read(&mut self, game: &Game) {
        self.read_reviews(game);
        self.read_departures(game);
        self.read_open_stints(game);
    }
}

impl SeasonObserver for Observer {
    fn on_day_end(&mut self, game: &Game, season: u32, _day: u32) {
        self.run_season = season;
        self.read(game);
    }

    fn on_before_rollover(&mut self, game: &Game, season: u32) {
        self.run_season = season;
        self.read(game);
    }

    fn on_season_end(&mut self, game: &Game, _summary: &EndOfSeasonSummary, season: u32) {
        self.run_season = season;
        self.read_departures(game);
    }
}

fn seeds() -> std::ops::RangeInclusive<u64> {
    let range = std::env::var("REVIEW_SEEDS").unwrap_or_else(|_| "21-24".into());
    let (first, last) = range.split_once('-').expect("REVIEW_SEEDS is first-last");
    let (first, last): (u64, u64) = (
        first.parse().expect("a seed"),
        last.parse().expect("a seed"),
    );
    assert!(first <= last, "REVIEW_SEEDS={range}: no seed would run");
    first..=last
}

/// Given the gate world on each seed
/// When it plays three seasons, the board reviewing every league edition against its mandate
/// Then the reviews, the sackings and the summary by OVR decile are printed (measurement only)
#[test]
#[ignore = "measurement: run in release with --ignored --nocapture"]
fn measure_season_review() {
    let mut by_decile: BTreeMap<u32, DecileTally> = BTreeMap::new();
    for seed in seeds() {
        let mut game = WorldSpec::gate(seed)
            .with_scope(Scope::Followed)
            .build()
            .expect("the world builds");
        let mut observer = Observer {
            seed,
            run_season: 1,
            ..Observer::default()
        };
        observer.read_open_stints(&game);
        run_seasons(&mut game, RunOptions::seasons(SEASONS), &mut observer).expect("the run");
        for (decile, tally) in observer.by_decile {
            let total = by_decile.entry(decile).or_default();
            for (verdict, count) in tally.reviews {
                *total.reviews.entry(verdict).or_default() += count;
            }
            total.change += tally.change;
            total.sackings += tally.sackings;
            total.sacked_after_meeting += tally.sacked_after_meeting;
            total.sacked_on_pace += tally.sacked_on_pace;
            total.sacked_on_course += tally.sacked_on_course;
        }
    }
    for (decile, tally) in &by_decile {
        let reviews: u32 = tally.reviews.values().sum();
        let count = |verdict: &str| tally.reviews.get(verdict).copied().unwrap_or(0);
        println!(
            "REVIEW_SUMMARY decile {} reviews {} met {} near_miss {} missed {} mean_change {:.2} sackings {} sacked_after_meeting {} sacked_on_pace {} sacked_on_course {}",
            if *decile == 0 {
                "-".to_string()
            } else {
                decile.to_string()
            },
            reviews,
            count("met"),
            count("near_miss"),
            count("missed"),
            tally.change as f64 / f64::from(reviews.max(1)),
            tally.sackings,
            tally.sacked_after_meeting,
            tally.sacked_on_pace,
            tally.sacked_on_course,
        );
    }
}

/// Given a stint at a club whose league edition of two matches its last match completed today,
///       with 4 points against a floor of 3, and the manager dismissed on that day, where the
///       evening before the edition was still in play and nothing was yet met
/// When the measurement reads the departure
/// Then it counts the sacking as one after the mandate was met, read after the day's results
#[test]
fn a_sacking_on_the_day_the_last_match_meets_the_mandate_counts_as_after_meeting_it() {
    use chrono::{TimeZone, Utc};
    use domain::league::{Fixture, FixtureCompetition, FixtureStatus, MatchResult};
    use domain::manager::Manager;
    use ofm_core::clock::GameClock;

    let mut league = League::new(
        "league".to_string(),
        "League".to_string(),
        2026,
        &["club".to_string(), "rival".to_string()],
    );
    let fixture = |date: &str, home: &str, away: &str, goals: (u8, u8)| Fixture {
        id: format!("league-{date}"),
        competition_id: "league".to_string(),
        matchday: 1,
        date: date.to_string(),
        home_team_id: home.to_string(),
        away_team_id: away.to_string(),
        competition: FixtureCompetition::League,
        status: FixtureStatus::Completed,
        result: Some(MatchResult {
            home_goals: goals.0,
            away_goals: goals.1,
            ..MatchResult::default()
        }),
        postponement: None,
    };
    league.fixtures = vec![
        fixture("2026-08-10", "club", "rival", (2, 0)),
        fixture("2026-11-08", "rival", "club", (1, 1)),
    ];
    for entry in &mut league.standings {
        entry.played = 2;
        entry.points = if entry.team_id == "club" { 4 } else { 1 };
    }
    assert!(is_league_complete(&league));
    let mut game = Game::new(
        GameClock::new(Utc.with_ymd_and_hms(2026, 11, 8, 20, 0, 0).unwrap()),
        Manager::new(
            "user".to_string(),
            "Alex".to_string(),
            "Boss".to_string(),
            "1980-01-01".to_string(),
            "England".to_string(),
        ),
        vec![],
        vec![],
        vec![],
        vec![],
    );
    game.competitions.push(league);
    game.board.mandates.push(SeasonMandate {
        club_id: "club".to_string(),
        competition_id: "league".to_string(),
        season: 2026,
        kind: MandateKind::FullEdition,
        position_target: None,
        points_floor: 3,
        games: 2,
        ..SeasonMandate::default()
    });
    let stint = Stint {
        id: 7,
        manager_id: "ai".to_string(),
        club_id: "club".to_string(),
        started_on: "2026-08-01".to_string(),
        ended_on: Some("2026-11-08".to_string()),
        ..Stint::default()
    };
    let the_evening_before = Standing {
        decile: None,
        met: None,
        on_pace: Some(true),
    };

    let standing = departure_standing(&game, &stint, the_evening_before);

    assert_eq!(standing.met, Some(true));
    assert_eq!(standing.on_pace, Some(true));
}
