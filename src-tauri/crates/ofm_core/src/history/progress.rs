//! How far the past has got while its seasons are played side by side.

use crate::turn::missed_days::Progress;
use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};

/// Adds up the days of seasons played on several threads, and tells one listener.
///
/// The listener hears one length from start to end. The seasons before a career have the same calendars
/// but for a few days, so each is counted as being as long as the first to start.
pub(super) struct PastProgress<'a> {
    seasons: usize,
    so_far: Mutex<SoFar<'a>>,
}

struct SoFar<'a> {
    days_in_a_season: Option<usize>,
    days_played: BTreeMap<i32, usize>,
    on_progress: &'a mut (dyn FnMut(Progress) + Send),
}

impl<'a> PastProgress<'a> {
    pub(super) fn of(seasons: usize, on_progress: &'a mut (dyn FnMut(Progress) + Send)) -> Self {
        Self {
            seasons,
            so_far: Mutex::new(SoFar {
                days_in_a_season: None,
                days_played: BTreeMap::new(),
                on_progress,
            }),
        }
    }

    /// The season of `year` has got to day `day` of its `days`.
    pub(super) fn reached(&self, year: i32, day: usize, days: usize) {
        // A listener that panicked takes its own thread down; the count it leaves is whole.
        let mut so_far = self.so_far.lock().unwrap_or_else(PoisonError::into_inner);
        let in_a_season = *so_far.days_in_a_season.get_or_insert(days);
        let day = if day >= days {
            in_a_season
        } else {
            day.min(in_a_season)
        };
        so_far.days_played.insert(year, day);
        let progress = Progress {
            days_played: so_far.days_played.values().sum(),
            days: in_a_season * self.seasons,
        };
        (so_far.on_progress)(progress);
    }
}

#[cfg(test)]
mod tests {
    use super::PastProgress;

    /// Given two seasons, the first to start 100 days long and the other 110
    /// When each is played to its end, a few days at a time
    /// Then the count is always out of 200, never falls, and ends on 200
    #[test]
    fn seasons_of_two_lengths_add_up_to_one() {
        let mut heard = Vec::new();
        let mut listener = |progress: crate::turn::missed_days::Progress| heard.push(progress);
        let progress = PastProgress::of(2, &mut listener);

        for (year, day, days) in [
            (2032, 1, 100),
            (2031, 50, 110),
            (2032, 100, 100),
            (2031, 105, 110),
            (2031, 110, 110),
        ] {
            progress.reached(year, day, days);
        }
        drop(progress);

        assert!(heard.iter().all(|progress| progress.days == 200));
        let played: Vec<usize> = heard.iter().map(|progress| progress.days_played).collect();
        assert_eq!(played, [1, 51, 150, 200, 200]);
    }
}
