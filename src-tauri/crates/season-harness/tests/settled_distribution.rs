//! The settled world keeps the tiers and the rare wonderkids the maintainer set (#869, #965).
//!
//! After the opening cohort has aged out, a world is made by its youth intake. Twenty seasons of the
//! shipped world are played on each of two seeds, and the senior S and A shares and the wonderkid
//! share are read at seasons 10, 15 and 20.
//!
//! The S and A shares are read among the players of 21 or more WITH A CLUB. Counting everyone ties
//! them to how many free agents the world holds, so a rule that retires free agents would move them
//! without a single club getting better.
//!
//! # Where the limits come from
//!
//! They are the limits the maintainer set for everyone of 21 or more, converted. Those were S 1.0 to
//! 1.8% and A 5.9 to 8.2% (#965), with three floors lowered on 3 and 4 Nov 2026, after generated
//! worlds began to put their stars in clubs (#1078): S 0.7% at season 10, S 0.9% at season 15 and A
//! 5.3% at season 10. Each was multiplied by how much higher the share reads among players with a club
//! than among everyone, on develop at the same season:
//!
//! new limit = old limit x (share among those with a club) / (share among everyone)
//!
//! Both shares are averages of seeds 1 and 2 over twenty seasons of develop at d221cce91 (Dec 2026).
//! To convert again, run this test on develop, put the averages it prints in
//! `the_limits_are_the_old_ones_converted` below, and correct the limits until that test passes. Use
//! a develop WITHOUT the change being judged, or the change sets its own limits.
//!
//! Wonderkids are counted as before, among all players with or without a club: no more common than
//! 0.20% of everyone (develop settled at 0.06 to 0.13%).
//!
//! The gate is the AVERAGE of the seeds at each checkpoint, not each world on its own: one world's
//! share moves by about 0.05 points with any change to the match engine or to ratings (the same
//! constants read 5.50 and 5.45 on two develop states, and 0.74 and 0.92 on two seeds), which is
//! noise, not a change in what the game makes. The numbers of every seed are still printed, for
//! diagnosis.
//!
//! The same worlds say whether the clubs can still find a player. Free agents are fewest around
//! season ten, when the players of 23 to 26 a world opens with retire together (#869). Eight worlds
//! (seeds 1 to 8, twelve seasons, Jan 2027) had 1 052 left at that season end on average, from 974 to
//! 1 108, and no fewer at any other. The limit is two per club, 880 for 440 clubs: about four times
//! the spread between worlds under that average. It is read in each world after every season, not on
//! average: a world short of players is short whatever the other one holds.
//!
//! And they say whether the computer clubs still get out of debt (#1535). Four worlds (seeds 1 to 4,
//! Jan 2027) were played for twenty seasons without the rules for clubs in debt and with them. Of 439
//! computer clubs 32, 31, 27 and 32 were below zero at the end without the rules, and 9, 10, 7 and 5
//! with them. The limit is 16 in each world: room for another seed, and well under the fewest without
//! the rules. The clubs are counted on the last day before the rollover.
//!
//! They also say whether matches still have goals in them late in a career (#1739): goals a league
//! match, in each world and each season on its own.
//!
//! Twenty seasons of 440 clubs take about forty minutes a seed in release mode, so the tests
//! share the worlds, are `#[ignore]`d and run in the nightly workflow (`harness-nightly` in
//! `nightly-e2e.yml`, its own step), not on a pull request:
//!
//! `cargo test --release -p season-harness --test settled_distribution -- --ignored --nocapture`

use std::ops::RangeInclusive;
use std::sync::LazyLock;

use ofm_core::game::Game;
use season_harness::debt::{DebtLog, DebtSeason};
use season_harness::distribution::{DistributionLog, DistributionReport, distribution_report};
use season_harness::driver::{RunOptions, SeasonObserver, run_seasons};
use season_harness::played::PlayedMatches;
use season_harness::worlds::WorldSpec;

const SEEDS: [u64; 2] = [1, 2];

/// The limits of the S and A shares at one checkpoint season, see the module comment.
struct Band {
    season: usize,
    s: RangeInclusive<f64>,
    a: RangeInclusive<f64>,
}

const BANDS: [Band; 3] = [
    Band {
        season: 10,
        s: 0.0110..=0.0283,
        a: 0.0833..=0.1288,
    },
    Band {
        season: 15,
        s: 0.0140..=0.0280,
        a: 0.0919..=0.1277,
    },
    Band {
        season: 20,
        s: 0.0146..=0.0263,
        a: 0.0863..=0.1199,
    },
];

const MAX_WONDERKID_SHARE: f64 = 0.0020;

/// See the module comment.
const MIN_FREE_AGENTS_PER_CLUB: usize = 2;

/// See the module comment.
const MAX_CLUBS_BELOW_ZERO: usize = 16;

/// With the change of #1739, seeds 1 and 2 ran from 2.54 (season 12) to 3.13 (season 1) over twenty
/// seasons; before it they fell to 2.2. The real leagues the engine is calibrated on have 2.55 to
/// 3.12. About a tenth more at either end leaves room for other seeds and for a changed rule
/// elsewhere, and is still clear of the old late seasons.
const LEAGUE_GOALS_PER_MATCH: RangeInclusive<f64> = 2.40..=3.25;
/// A season with fewer league matches than this for each club has lost some of its divisions, and
/// the rate of the others says nothing about the world. A full one has nineteen, 38 for two clubs, and
/// the shortest, the first, had eighteen.
const MIN_LEAGUE_MATCHES_PER_CLUB: usize = 15;
const SEASONS: usize = 20;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct LeagueScoring {
    matches: u32,
    goals: u32,
}

#[derive(Default)]
struct GoalLog {
    played: PlayedMatches,
    seasons: Vec<LeagueScoring>,
}

impl SeasonObserver for GoalLog {
    fn on_before_rollover(&mut self, game: &Game, _season: u32) {
        let mut scoring = LeagueScoring::default();
        for fixture in self.played.since_last(game) {
            // A match awarded because a side had no players was never played.
            if fixture.counts_for_league_standings()
                && let Some(result) = &fixture.result
                && result.unplayed.is_none()
            {
                scoring.matches += 1;
                scoring.goals += u32::from(result.home_goals) + u32::from(result.away_goals);
            }
        }
        self.seasons.push(scoring);
    }
}

/// One world after its twenty seasons.
struct Settled {
    seed: u64,
    clubs: usize,
    after_each_season: Vec<DistributionReport>,
    /// How many computer clubs each season left below zero.
    clubs_below_zero: Vec<usize>,
    scoring: Vec<LeagueScoring>,
}

impl Settled {
    /// The report at each checkpoint of [`BANDS`].
    fn checkpoints(&self) -> Vec<(usize, DistributionReport)> {
        BANDS
            .iter()
            .map(|Band { season, .. }| (*season, self.after_each_season[season - 1]))
            .collect()
    }

    fn scoring_outside_the_band(&self) -> Vec<String> {
        let mut outside = Vec::new();
        for season in 1..=SEASONS {
            let label = format!("seed {} season {season}", self.seed);
            let scoring = self.scoring.get(season - 1).copied().unwrap_or_default();
            if (scoring.matches as usize) < self.clubs * MIN_LEAGUE_MATCHES_PER_CLUB {
                outside.push(format!("{label}: only {} league matches", scoring.matches));
                continue;
            }
            let rate = f64::from(scoring.goals) / f64::from(scoring.matches);
            let line = format!(
                "{label}: {rate:.3} goals per league match ({} in {})",
                scoring.goals, scoring.matches
            );
            eprintln!("{line}");
            if !LEAGUE_GOALS_PER_MATCH.contains(&rate) {
                outside.push(format!("{line}, expected {LEAGUE_GOALS_PER_MATCH:?}"));
            }
        }
        outside
    }

    /// The seasons that ended with too few free agents, as a line for each.
    fn seasons_short_of_free_agents(&self) -> Vec<String> {
        let least = self.clubs * MIN_FREE_AGENTS_PER_CLUB;
        (1..)
            .zip(&self.after_each_season)
            .filter(|(_, report)| report.free_agents < least)
            .map(|(season, report)| {
                format!(
                    "seed {} season {season}: {} free agents for {} clubs (at least {least})",
                    self.seed, report.free_agents, self.clubs
                )
            })
            .collect()
    }
}

/// The worlds that end their last season with too many computer clubs below zero, as a line for each.
/// A world without a count for every season is named too: its last count is not the end it stands for.
fn worlds_deep_in_debt(worlds: &[Settled]) -> Vec<String> {
    worlds
        .iter()
        .filter_map(|world| {
            let seed = world.seed;
            match world.clubs_below_zero[..] {
                [.., at_the_end] if world.clubs_below_zero.len() == SEASONS => {
                    (at_the_end > MAX_CLUBS_BELOW_ZERO).then(|| {
                        format!("seed {seed}: {at_the_end} clubs (at most {MAX_CLUBS_BELOW_ZERO})")
                    })
                }
                _ => Some(format!(
                    "seed {seed}: clubs in debt counted in {} of {SEASONS} seasons",
                    world.clubs_below_zero.len()
                )),
            }
        })
        .collect()
}

/// The tests share these worlds. Playing the seeds one after the other would
/// come close to the nightly job's time limit.
static WORLDS: LazyLock<Vec<Settled>> = LazyLock::new(|| {
    std::thread::scope(|scope| {
        let playing = SEEDS.map(|seed| scope.spawn(move || settle(seed)));
        playing
            .into_iter()
            .map(|world| world.join().expect("the world plays to the end"))
            .collect()
    })
});

/// What the seeds of `worlds` (each world's report at each checkpoint) read on average at `season`.
fn average(
    worlds: &[Vec<(usize, DistributionReport)>],
    season: usize,
    read: fn(&DistributionReport) -> f64,
) -> f64 {
    let shares: Vec<f64> = worlds
        .iter()
        .filter_map(|world| world.iter().find(|(at, _)| *at == season))
        .map(|(_, report)| read(report))
        .collect();
    shares.iter().sum::<f64>() / shares.len() as f64
}

/// The checkpoints at which the average of `worlds` is outside the band, as a line for each.
fn checkpoints_outside_the_band(worlds: &[Vec<(usize, DistributionReport)>]) -> Vec<String> {
    let mut outside = Vec::new();
    for Band { season, s, a } in &BANDS {
        let s_share = average(worlds, *season, |report| report.club_senior_ovr_s_share);
        let a_share = average(worlds, *season, |report| report.club_senior_ovr_a_share);
        let wonderkids = average(worlds, *season, |report| report.wonderkid_share);
        if !s.contains(&s_share) || !a.contains(&a_share) || wonderkids > MAX_WONDERKID_SHARE {
            outside.push(format!(
                "season {season}, average of {} worlds: S {:.2}% (limits {:.2}-{:.2}%) \
                 A {:.2}% (limits {:.2}-{:.2}%) wonderkids {:.2}% (at most {:.2}%)",
                worlds.len(),
                s_share * 100.0,
                s.start() * 100.0,
                s.end() * 100.0,
                a_share * 100.0,
                a.start() * 100.0,
                a.end() * 100.0,
                wonderkids * 100.0,
                MAX_WONDERKID_SHARE * 100.0,
            ));
        }
    }
    outside
}

/// Plays twenty seasons of the shipped world of `seed` and prints it at each checkpoint.
fn settle(seed: u64) -> Settled {
    let mut game = WorldSpec::shipped(seed).build().expect("the world builds");
    eprintln!("seed {seed} opening: {:?}", distribution_report(&game));
    let mut logs = (
        (DistributionLog::default(), DebtLog::default()),
        GoalLog::default(),
    );
    run_seasons(&mut game, RunOptions::seasons(SEASONS as u32), &mut logs)
        .expect("the seasons play");
    let ((distribution, debt), goals) = logs;

    let world = Settled {
        seed,
        clubs: game.teams.len(),
        after_each_season: distribution.after_each_season,
        clubs_below_zero: debt
            .after_each_season
            .iter()
            .map(DebtSeason::clubs_below_zero)
            .collect(),
        scoring: goals.seasons,
    };
    for (season, report) in world.checkpoints() {
        eprintln!(
            "seed {seed} season {season}: with a club S {:.2}% A {:.2}%, everyone S {:.2}% \
             A {:.2}%, mean {:.2} wonderkids {:.2}%",
            report.club_senior_ovr_s_share * 100.0,
            report.club_senior_ovr_a_share * 100.0,
            report.senior_ovr_s_share * 100.0,
            report.senior_ovr_a_share * 100.0,
            report.mean_senior_ovr,
            report.wonderkid_share * 100.0
        );
    }
    let free_agents: Vec<usize> = world
        .after_each_season
        .iter()
        .map(|report| report.free_agents)
        .collect();
    eprintln!("seed {seed} free agents after each season: {free_agents:?}");
    eprintln!(
        "seed {seed} computer clubs below zero at each season's end: {:?}",
        world.clubs_below_zero
    );
    world
}

/// Given the shipped world on each of two seeds,
/// When twenty seasons are played,
/// Then at seasons 10, 15 and 20 the average S and A shares of the seniors with a club are inside
///      the band and the average wonderkid share is rare.
#[test]
#[ignore = "nightly tier: twenty seasons of the shipped world"]
fn the_settled_world_stays_inside_its_band() {
    let worlds: Vec<_> = WORLDS.iter().map(Settled::checkpoints).collect();
    for Band { season, .. } in &BANDS {
        eprintln!(
            "average season {season}: with a club S {:.3}% A {:.3}%, everyone S {:.3}% A {:.3}%",
            average(&worlds, *season, |report| report.club_senior_ovr_s_share) * 100.0,
            average(&worlds, *season, |report| report.club_senior_ovr_a_share) * 100.0,
            average(&worlds, *season, |report| report.senior_ovr_s_share) * 100.0,
            average(&worlds, *season, |report| report.senior_ovr_a_share) * 100.0,
        );
    }

    let outside = checkpoints_outside_the_band(&worlds);
    assert!(
        outside.is_empty(),
        "the average is outside the band:\n{}",
        outside.join("\n")
    );
}

/// Given the shipped world on each of two seeds,
/// When twenty seasons are played,
/// Then no season of either ends with fewer than two free agents per club, so a club that is short
///      of players finds one.
#[test]
#[ignore = "nightly tier: twenty seasons of the shipped world"]
fn a_full_size_world_never_runs_short_of_free_agents() {
    let short: Vec<String> = WORLDS
        .iter()
        .flat_map(Settled::seasons_short_of_free_agents)
        .collect();

    assert!(
        short.is_empty(),
        "too few free agents:\n{}",
        short.join("\n")
    );
}

/// Given the shipped world on each of two seeds,
/// When twenty seasons are played,
/// Then neither ends the last one with more than sixteen computer clubs below zero: a club that falls
///      into debt gets out again.
#[test]
#[ignore = "nightly tier: twenty seasons of the shipped world"]
fn few_computer_clubs_are_in_debt_after_twenty_seasons() {
    let deep = worlds_deep_in_debt(&WORLDS);

    assert!(
        deep.is_empty(),
        "too many computer clubs below zero after twenty seasons:\n{}",
        deep.join("\n")
    );
}

/// Given the shipped world on each seed, When twenty seasons are played,
/// Then every season stays in range for league goals per match on its own.
#[test]
#[ignore = "nightly tier: twenty seasons of the shipped world"]
fn league_scoring_holds_up_in_every_season() {
    let outside: Vec<_> = WORLDS
        .iter()
        .flat_map(Settled::scoring_outside_the_band)
        .collect();
    assert!(
        outside.is_empty(),
        "league scoring outside the band:\n{}",
        outside.join("\n")
    );
}

#[cfg(test)]
mod gate {
    use super::*;

    use domain::edition_archive::CompletedEdition;
    use domain::league::{
        Fixture, FixtureCompetition, FixtureStatus, League, MatchResult, UnplayedReason,
    };

    fn played(
        id: &str,
        competition: FixtureCompetition,
        home_goals: u8,
        away_goals: u8,
    ) -> Fixture {
        Fixture {
            id: id.into(),
            date: "2099-01-01".into(),
            competition,
            status: FixtureStatus::Completed,
            result: Some(MatchResult {
                home_goals,
                away_goals,
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    /// Given a running division and one already archived, When the next season adds a result,
    /// Then both divisions count and each match belongs to exactly one season.
    #[test]
    fn each_divisions_matches_count_once_even_after_archiving() {
        let mut game = WorldSpec::gate(1).build().unwrap();
        let mut first = League::new("first".into(), "First".into(), 2099, &[]);
        first.fixtures = vec![
            played("one", FixtureCompetition::League, 2, 1),
            played("two", FixtureCompetition::League, 0, 0),
        ];
        game.competitions = vec![
            first,
            League::new("second".into(), "Second".into(), 2100, &[]),
        ];
        game.edition_archive = vec![CompletedEdition {
            competition_id: "second".into(),
            season: 2099,
            completed_on: "2099-01-02".into(),
            champion_id: String::new(),
            participant_ids: vec![],
            standings: vec![],
            groups: vec![],
            knockout_rounds: vec![],
            fixtures: vec![played("three", FixtureCompetition::League, 4, 2)],
        }]
        .into();
        let mut log = GoalLog::default();

        log.on_before_rollover(&game, 1);
        game.competitions[1]
            .fixtures
            .push(played("four", FixtureCompetition::League, 1, 1));
        log.on_before_rollover(&game, 2);

        assert_eq!(
            log.seasons,
            [
                LeagueScoring {
                    matches: 3,
                    goals: 9
                },
                LeagueScoring {
                    matches: 1,
                    goals: 2
                }
            ]
        );
    }

    /// Given a league calendar with a friendly and a cup tie, When its goals are counted,
    /// Then only the league result contributes to either total.
    #[test]
    fn friendlies_and_cups_do_not_count_towards_league_scoring() {
        let mut game = WorldSpec::gate(1).build().unwrap();
        let mut league = League::new("first".into(), "First".into(), 2099, &[]);
        league.fixtures = vec![
            played("friendly", FixtureCompetition::Friendly, 8, 1),
            played("cup", FixtureCompetition::Cup, 4, 5),
            played("league", FixtureCompetition::League, 1, 2),
        ];
        game.competitions = vec![league];
        game.edition_archive = Default::default();
        let mut log = GoalLog::default();

        log.on_before_rollover(&game, 1);

        assert_eq!(
            log.seasons,
            [LeagueScoring {
                matches: 1,
                goals: 3
            }]
        );
    }

    /// Given a match played and one awarded because a side had no players,
    /// When the goals are counted, Then the award is no match.
    #[test]
    fn a_match_awarded_without_being_played_does_not_count() {
        let mut game = WorldSpec::gate(1).build().unwrap();
        let mut league = League::new("first".into(), "First".into(), 2099, &[]);
        let mut awarded = played("awarded", FixtureCompetition::League, 3, 0);
        awarded.result.as_mut().unwrap().unplayed = Some(UnplayedReason::NoSideToField);
        league.fixtures = vec![awarded, played("played", FixtureCompetition::League, 1, 1)];
        game.competitions = vec![league];
        game.edition_archive = Default::default();
        let mut log = GoalLog::default();

        log.on_before_rollover(&game, 1);

        assert_eq!(
            log.seasons,
            [LeagueScoring {
                matches: 1,
                goals: 2
            }]
        );
    }

    fn scoring_world() -> Settled {
        Settled {
            seed: 7,
            clubs: 440,
            after_each_season: Vec::new(),
            clubs_below_zero: Vec::new(),
            scoring: vec![
                LeagueScoring {
                    matches: 8_000,
                    goals: 22_000
                };
                20
            ],
        }
    }

    /// Given one poor season between good ones, When the career is checked,
    /// Then the old scoring rate fails and names the seed and season.
    #[test]
    fn a_single_season_back_at_two_point_two_goals_is_named() {
        let mut world = scoring_world();
        world.scoring[11].goals = 17_600;

        let outside = world.scoring_outside_the_band();
        assert_eq!(outside.len(), 1);
        assert!(
            outside[0].starts_with("seed 7 season 12: 2.200"),
            "{outside:?}"
        );
    }

    /// Given a sharp rise in the last season, When the career is checked,
    /// Then the last season is named.
    #[test]
    fn too_many_goals_in_the_twentieth_season_are_noticed() {
        let mut world = scoring_world();
        world.scoring[19].goals = 28_000;

        let outside = world.scoring_outside_the_band();
        assert_eq!(outside.len(), 1);
        assert!(
            outside[0].starts_with("seed 7 season 20: 3.500"),
            "{outside:?}"
        );
    }

    /// Given a season that counted one division at a normal rate, When the career is checked,
    /// Then it fails all the same: the other divisions' matches are missing.
    #[test]
    fn a_season_that_lost_most_of_its_matches_is_named() {
        let mut world = scoring_world();
        world.scoring[0] = LeagueScoring {
            matches: 380,
            goals: 1_045,
        };

        assert_eq!(
            world.scoring_outside_the_band(),
            ["seed 7 season 1: only 380 league matches"]
        );
    }

    /// Given the measured extremes with room for another seed, When each season is checked,
    /// Then both ends of the range are accepted.
    #[test]
    fn both_ends_of_the_scoring_range_are_included() {
        let mut world = scoring_world();
        world.scoring[0].goals = 26_000;
        world.scoring[11].goals = 19_200;

        assert!(world.scoring_outside_the_band().is_empty());
    }

    /// A season end whose seniors with a club read `s` and `a`. Among everyone, and by potential, it
    /// reads zero, which no limit allows: a check that read those shares would always fail.
    fn report(s: f64, a: f64) -> DistributionReport {
        DistributionReport {
            players: 14_000,
            free_agents: 1_500,
            seniors: 9_000,
            mean_senior_ovr: 69.0,
            senior_ovr_s_share: 0.0,
            senior_ovr_a_share: 0.0,
            club_senior_ovr_s_share: s,
            club_senior_ovr_a_share: a,
            senior_ceiling_s_share: 0.0,
            senior_ceiling_a_share: 0.0,
            youth_share: 0.3,
            wonderkid_share: 0.0012,
        }
    }

    /// A world that reads `s` and `a` at every checkpoint.
    fn world(s: f64, a: f64) -> Vec<(usize, DistributionReport)> {
        BANDS
            .iter()
            .map(|band| (band.season, report(s, a)))
            .collect()
    }

    /// A world of 440 clubs with these free agents after its first seasons.
    fn world_with_free_agents(after_each_season: &[usize]) -> Settled {
        Settled {
            seed: 1,
            clubs: 440,
            scoring: Vec::new(),
            after_each_season: after_each_season
                .iter()
                .map(|&free_agents| DistributionReport {
                    free_agents,
                    ..report(0.020, 0.100)
                })
                .collect(),
            clubs_below_zero: Vec::new(),
        }
    }

    /// A world that had no club in debt until its last seasons, which ended with `last_seasons`.
    fn world_with_clubs_below_zero(seed: u64, last_seasons: &[usize]) -> Settled {
        let mut clubs_below_zero = vec![0; SEASONS - last_seasons.len()];
        clubs_below_zero.extend(last_seasons);
        Settled {
            seed,
            clubs: 440,
            after_each_season: Vec::new(),
            clubs_below_zero,
            scoring: Vec::new(),
        }
    }

    /// Given two worlds that end with sixteen computer clubs below zero and with none, the first after a
    ///       worse season,
    /// When their debts are checked,
    /// Then neither is too deep in debt: only the last season counts.
    #[test]
    fn sixteen_clubs_below_zero_at_the_end_are_allowed() {
        let worlds = [
            world_with_clubs_below_zero(1, &[17, 16]),
            world_with_clubs_below_zero(2, &[3, 0]),
        ];

        assert_eq!(worlds_deep_in_debt(&worlds), Vec::<String>::new());
    }

    /// Given one world that ends with seventeen computer clubs below zero and one with none,
    /// When their debts are checked,
    /// Then the first is named: the good world does not make up for it.
    #[test]
    fn seventeen_clubs_below_zero_at_the_end_are_named() {
        let worlds = [
            world_with_clubs_below_zero(1, &[3, 17]),
            world_with_clubs_below_zero(2, &[3, 0]),
        ];

        assert_eq!(
            worlds_deep_in_debt(&worlds),
            ["seed 1: 17 clubs (at most 16)"]
        );
    }

    /// Given a world whose debts were never counted and one counted for nineteen seasons of twenty,
    /// When their debts are checked,
    /// Then both are named: nothing shows how they ended.
    #[test]
    fn a_world_without_a_count_for_every_season_is_named() {
        let mut never_counted = world_with_clubs_below_zero(1, &[]);
        never_counted.clubs_below_zero.clear();
        let mut stopped_early = world_with_clubs_below_zero(2, &[]);
        stopped_early.clubs_below_zero.pop();

        assert_eq!(
            worlds_deep_in_debt(&[never_counted, stopped_early]),
            [
                "seed 1: clubs in debt counted in 0 of 20 seasons",
                "seed 2: clubs in debt counted in 19 of 20 seasons",
            ]
        );
    }

    /// Given a world of 440 clubs that ends a season with 880 free agents, two per club,
    /// When its seasons are checked,
    /// Then it is not short of them.
    #[test]
    fn two_free_agents_per_club_are_enough() {
        let world = world_with_free_agents(&[1_500, 880, 1_400]);

        assert_eq!(world.seasons_short_of_free_agents(), Vec::<String>::new());
    }

    /// Given the same world with 879 free agents after its second season only,
    /// When its seasons are checked,
    /// Then that season is named: the good years around it do not hide it.
    #[test]
    fn one_season_short_of_free_agents_is_named() {
        let world = world_with_free_agents(&[1_500, 879, 1_400]);

        assert_eq!(
            world.seasons_short_of_free_agents(),
            ["seed 1 season 2: 879 free agents for 440 clubs (at least 880)"]
        );
    }

    /// The checkpoints that fail when both seeds read `s` and `a`.
    fn failing_seasons(s: f64, a: f64) -> Vec<usize> {
        failing_seasons_of(&[world(s, a), world(s, a)])
    }

    fn failing_seasons_of(worlds: &[Vec<(usize, DistributionReport)>]) -> Vec<usize> {
        let outside = checkpoints_outside_the_band(worlds);
        BANDS
            .iter()
            .map(|band| band.season)
            .filter(|season| {
                let line = format!("season {season},");
                outside.iter().any(|failed| failed.starts_with(&line))
            })
            .collect()
    }

    /// Given the maintainer's limits for everyone of 21 or more, and the averages of the run the
    ///       module comment names, in percent,
    /// When each limit is multiplied by the share with a club over the share of everyone,
    /// Then it is the limit in `BANDS`, to the hundredth of a point.
    #[test]
    fn the_limits_are_the_old_ones_converted() {
        struct Conversion {
            old_limits: (f64, f64),
            with_a_club: f64,
            everyone: f64,
        }
        let of = |old_limits, with_a_club, everyone| Conversion {
            old_limits,
            with_a_club,
            everyone,
        };
        let s = [
            of((0.7, 1.8), 1.208, 0.769),
            of((0.9, 1.8), 1.765, 1.135),
            of((1.0, 1.8), 2.049, 1.403),
        ];
        let a = [
            of((5.3, 8.2), 8.696, 5.535),
            of((5.9, 8.2), 9.763, 6.269),
            of((5.9, 8.2), 10.449, 7.147),
        ];

        for (band, (s, a)) in BANDS.iter().zip(s.iter().zip(&a)) {
            for (tier, limits, conversion) in [("S", &band.s, s), ("A", &band.a, a)] {
                let ratio = conversion.with_a_club / conversion.everyone;
                let (floor, cap) = conversion.old_limits;
                for (limit, old) in [(limits.start(), floor), (limits.end(), cap)] {
                    let converted = old * ratio;
                    assert!(
                        (limit * 100.0 - converted).abs() < 0.0051,
                        "season {} {tier}: {:.2}% should be {converted:.2}%",
                        band.season,
                        limit * 100.0
                    );
                }
            }
        }
    }

    /// Given two worlds that are each inside the band,
    /// When the band is checked,
    /// Then their average is inside it too.
    #[test]
    fn two_worlds_inside_the_band_average_inside_it() {
        let outside = checkpoints_outside_the_band(&[world(0.016, 0.100), world(0.024, 0.110)]);

        assert!(outside.is_empty(), "{outside:?}");
    }

    /// Given one world under every S floor (0.9%) and one inside (2.5%), whose average S of 1.7% is
    ///       inside the band,
    /// When the band is checked,
    /// Then it passes: judging each world on its own would fail the first, the average does not.
    #[test]
    fn a_world_outside_the_band_is_forgiven_by_an_average_inside_it() {
        let outside = checkpoints_outside_the_band(&[world(0.009, 0.100), world(0.025, 0.100)]);

        assert!(outside.is_empty(), "{outside:?}");
    }

    /// Given one world inside the band and one far under the A floor, so that the average A of
    ///       8.0% is under it too,
    /// When the band is checked,
    /// Then all three checkpoints fail although the first world is inside on its own.
    #[test]
    fn an_average_outside_the_band_fails_although_one_world_is_inside() {
        let outside = checkpoints_outside_the_band(&[world(0.020, 0.100), world(0.020, 0.060)]);

        assert_eq!(outside.len(), 3, "{outside:?}");
    }

    /// Given two worlds that are both under the A floor at every checkpoint,
    /// When the band is checked,
    /// Then the average is outside it at all three checkpoints.
    #[test]
    fn two_low_worlds_average_outside_the_band() {
        let outside = checkpoints_outside_the_band(&[world(0.020, 0.080), world(0.020, 0.082)]);

        assert_eq!(outside.len(), 3, "{outside:?}");
    }

    /// Given worlds inside the band except for 3.0% S at season 15,
    /// When the band is checked,
    /// Then season 15 alone fails: each checkpoint is read at its own season.
    #[test]
    fn each_checkpoint_reads_its_own_season() {
        let mut world = world(0.020, 0.100);
        for (season, report) in &mut world {
            if *season == 15 {
                report.club_senior_ovr_s_share = 0.030;
            }
        }

        assert_eq!(failing_seasons_of(&[world.clone(), world]), [15]);
    }

    /// Given worlds with 1.2% S, over the floor of season 10 only,
    /// When the band is checked,
    /// Then seasons 15 and 20 fail.
    #[test]
    fn s_1_2_is_too_few_from_season_15() {
        assert_eq!(failing_seasons(0.012, 0.100), [15, 20]);
    }

    /// Given worlds with 2.7% S, over the cap of season 20 only,
    /// When the band is checked,
    /// Then season 20 fails.
    #[test]
    fn s_2_7_is_too_many_at_season_20() {
        assert_eq!(failing_seasons(0.027, 0.100), [20]);
    }

    /// Given worlds with 8.5% A, over the floor of season 10 only,
    /// When the band is checked,
    /// Then seasons 15 and 20 fail.
    #[test]
    fn a_8_5_is_too_few_from_season_15() {
        assert_eq!(failing_seasons(0.020, 0.085), [15, 20]);
    }

    /// Given worlds with 9.0% A, under the floor of season 15 only,
    /// When the band is checked,
    /// Then season 15 fails.
    #[test]
    fn a_9_0_is_too_few_at_season_15() {
        assert_eq!(failing_seasons(0.020, 0.090), [15]);
    }

    /// Given worlds with 12.5% A, over the cap of season 20 only,
    /// When the band is checked,
    /// Then season 20 fails.
    #[test]
    fn a_12_5_is_too_many_at_season_20() {
        assert_eq!(failing_seasons(0.020, 0.125), [20]);
    }

    fn world_with_wonderkids(share: f64) -> Vec<(usize, DistributionReport)> {
        let mut world = world(0.020, 0.100);
        for (_, report) in &mut world {
            report.wonderkid_share = share;
        }
        world
    }

    /// Given a world with good tiers in which 0.21% of all players are wonderkids,
    /// When the band is checked,
    /// Then all three checkpoints fail.
    #[test]
    fn too_many_wonderkids_are_outside_the_band() {
        let outside = checkpoints_outside_the_band(&[world_with_wonderkids(0.0021)]);

        assert_eq!(outside.len(), 3, "{outside:?}");
    }

    /// Given a world with good tiers in which 0.20% of all players are wonderkids, the most allowed,
    /// When the band is checked,
    /// Then no checkpoint fails.
    #[test]
    fn the_most_wonderkids_allowed_are_inside_the_band() {
        let outside = checkpoints_outside_the_band(&[world_with_wonderkids(0.0020)]);

        assert!(outside.is_empty(), "{outside:?}");
    }
}
