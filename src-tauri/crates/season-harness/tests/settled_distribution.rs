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
//! Twenty seasons of 440 clubs take about forty minutes a seed in release mode, so the test is
//! `#[ignore]`d and runs in the nightly workflow (`harness-nightly` in `nightly-e2e.yml`, its own
//! step), not on a pull request:
//!
//! `cargo test --release -p season-harness --test settled_distribution -- --ignored --nocapture`

use std::ops::RangeInclusive;

use season_harness::distribution::{DistributionLog, DistributionReport, distribution_report};
use season_harness::driver::{RunOptions, run_seasons};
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

/// Plays twenty seasons of the shipped world of `seed` and reports it at each checkpoint.
fn settle(seed: u64) -> Vec<(usize, DistributionReport)> {
    let mut game = WorldSpec::shipped(seed).build().expect("the world builds");
    eprintln!("seed {seed} opening: {:?}", distribution_report(&game));
    let mut log = DistributionLog::default();
    run_seasons(&mut game, RunOptions::seasons(20), &mut log).expect("the seasons play");

    BANDS
        .iter()
        .map(|Band { season, .. }| {
            let report = log.after_each_season[season - 1];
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
            (*season, report)
        })
        .collect()
}

/// Given the shipped world on each of two seeds,
/// When twenty seasons are played,
/// Then at seasons 10, 15 and 20 the average S and A shares of the seniors with a club are inside
///      the band and the average wonderkid share is rare.
#[test]
#[ignore = "nightly tier: twenty seasons of the shipped world"]
fn the_settled_world_stays_inside_its_band() {
    // At the same time: one after the other they come close to the nightly job's time limit.
    let worlds: Vec<_> = std::thread::scope(|scope| {
        let playing = SEEDS.map(|seed| scope.spawn(move || settle(seed)));
        playing
            .into_iter()
            .map(|world| world.join().expect("the world plays to the end"))
            .collect()
    });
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

#[cfg(test)]
mod gate {
    use super::*;

    /// A world whose seniors with a club read `s` and `a` at every checkpoint. Among everyone,
    /// and by potential, it reads zero, which no limit allows: a check that read those shares would
    /// always fail.
    fn world(s: f64, a: f64) -> Vec<(usize, DistributionReport)> {
        BANDS
            .iter()
            .map(|band| {
                (
                    band.season,
                    DistributionReport {
                        players: 14_000,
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
                    },
                )
            })
            .collect()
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
