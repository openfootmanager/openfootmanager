//! What a match came to for one of its clubs, decided once for every screen and tool that says it.

use domain::league::deciding_score;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// A match as one of its two clubs sees it. A tie settled by a shootout is won by one club and lost
/// by the other, as `deciding_score` says. The form letters count it as a draw and do not read this.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum MatchOutcome {
    Win,
    Draw,
    Loss,
}

impl MatchOutcome {
    /// What the match came to for `club_id`, or `None` when it was neither side of it. Every pair
    /// is the home side's, then the away side's.
    pub fn for_club(
        club_id: &str,
        club_ids: (&str, &str),
        goals: (u8, u8),
        penalties: (Option<u8>, Option<u8>),
    ) -> Option<Self> {
        let (home, away) = deciding_score(goals, penalties);
        let (own, other) = if club_id == club_ids.0 {
            (home, away)
        } else if club_id == club_ids.1 {
            (away, home)
        } else {
            return None;
        };
        Some(match own.cmp(&other) {
            std::cmp::Ordering::Greater => Self::Win,
            std::cmp::Ordering::Equal => Self::Draw,
            std::cmp::Ordering::Less => Self::Loss,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::MatchOutcome;

    /// What a match between "home" and "away" came to for each of them.
    fn for_both(
        goals: (u8, u8),
        penalties: (Option<u8>, Option<u8>),
    ) -> (Option<MatchOutcome>, Option<MatchOutcome>) {
        let clubs = ("home", "away");
        (
            MatchOutcome::for_club("home", clubs, goals, penalties),
            MatchOutcome::for_club("away", clubs, goals, penalties),
        )
    }

    /// Given a match the home side won 2-1, with no shootout
    /// When each club is asked what the match came to
    /// Then the home side won it and the away side lost it
    #[test]
    fn the_home_side_wins_with_more_goals() {
        assert_eq!(
            for_both((2, 1), (None, None)),
            (Some(MatchOutcome::Win), Some(MatchOutcome::Loss))
        );
    }

    /// Given a match the away side won 3-0, with no shootout
    /// When each club is asked what the match came to
    /// Then the away side won it and the home side lost it
    #[test]
    fn the_away_side_wins_with_more_goals() {
        assert_eq!(
            for_both((0, 3), (None, None)),
            (Some(MatchOutcome::Loss), Some(MatchOutcome::Win))
        );
    }

    /// Given a match level at 1-1, with no shootout
    /// When each club is asked what the match came to
    /// Then it is a draw for both
    #[test]
    fn a_level_match_without_a_shootout_is_a_draw() {
        assert_eq!(
            for_both((1, 1), (None, None)),
            (Some(MatchOutcome::Draw), Some(MatchOutcome::Draw))
        );
    }

    /// Given a tie level at 1-1 that the away side won 4-3 on penalties
    /// When each club is asked what the match came to
    /// Then the away side won it and the home side lost it: it is nobody's draw
    #[test]
    fn a_shootout_decides_a_level_match() {
        assert_eq!(
            for_both((1, 1), (Some(3), Some(4))),
            (Some(MatchOutcome::Loss), Some(MatchOutcome::Win))
        );
    }

    /// Given a match between two other clubs
    /// When a club that was not in it is asked what it came to
    /// Then there is no answer, rather than one side's
    #[test]
    fn a_match_between_two_other_clubs_has_no_outcome_for_a_club() {
        assert_eq!(
            MatchOutcome::for_club("elsewhere", ("home", "away"), (2, 1), (None, None)),
            None
        );
    }
}
