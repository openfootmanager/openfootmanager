//! Who comes first of two players with as many goals, or as many assists. Every list and award that
//! ranks scorers asks here, so they all name the same one.

use std::cmp::Ordering;

use domain::player::{Player, PlayerSeasonStats};

/// What a player did in the matches he is ranked by.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ScoringRecord<'a> {
    pub goals: u32,
    pub assists: u32,
    /// Zero when no record of them was kept: nobody scores or assists without playing.
    pub minutes_played: u32,
    /// The name he goes by in a match, whichever one the list shows.
    pub match_name: &'a str,
    pub player_id: &'a str,
}

impl<'a> ScoringRecord<'a> {
    /// `player`'s record over the matches `stats` counts.
    pub(crate) fn of(player: &'a Player, stats: &PlayerSeasonStats) -> Self {
        Self::new(&player.id, &player.match_name, stats)
    }

    pub(crate) fn new(player_id: &'a str, match_name: &'a str, stats: &PlayerSeasonStats) -> Self {
        Self {
            goals: stats.goals,
            assists: stats.assists,
            minutes_played: stats.minutes_played,
            match_name,
            player_id,
        }
    }

    /// Fewer minutes first, and after them all the players whose minutes are not known. Then the
    /// name, and the id for two of one name.
    fn then_by_minutes_and_name(&self, other: &Self) -> Ordering {
        let minutes = |record: &Self| (record.minutes_played == 0, record.minutes_played);
        minutes(self)
            .cmp(&minutes(other))
            .then_with(|| self.match_name.cmp(other.match_name))
            .then_with(|| self.player_id.cmp(other.player_id))
    }
}

/// The order of a list of scorers, the best first: more goals, more assists, fewer minutes, the name
/// (maintainer, 1 Jan 2027).
pub(crate) fn by_goals(left: &ScoringRecord, right: &ScoringRecord) -> Ordering {
    (right.goals, right.assists)
        .cmp(&(left.goals, left.assists))
        .then_with(|| left.then_by_minutes_and_name(right))
}

/// The same for a list of assists: more assists, more goals, fewer minutes, the name.
pub(crate) fn by_assists(left: &ScoringRecord, right: &ScoringRecord) -> Ordering {
    (right.assists, right.goals)
        .cmp(&(left.assists, left.goals))
        .then_with(|| left.then_by_minutes_and_name(right))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record<'a>(
        player_id: &'a str,
        match_name: &'a str,
        [goals, assists, minutes_played]: [u32; 3],
    ) -> ScoringRecord<'a> {
        ScoringRecord {
            goals,
            assists,
            minutes_played,
            match_name,
            player_id,
        }
    }

    fn ranked<'a>(
        mut records: Vec<ScoringRecord<'a>>,
        order: fn(&ScoringRecord, &ScoringRecord) -> Ordering,
    ) -> Vec<&'a str> {
        records.sort_by(order);
        records.iter().map(|record| record.player_id).collect()
    }

    /// Given scorers listed worst first, each pair apart on one thing alone: goals, assists, minutes,
    ///       name, id
    /// When they are put in the order of goals
    /// Then more goals come first, then more assists, then fewer minutes, then the name, then the id
    #[test]
    fn scorers_level_on_goals_go_by_assists_then_minutes_then_name_then_id() {
        let scorers = vec![
            record("fewer-goals", "Abel", [9, 9, 1]),
            record("b-id", "Zico", [10, 4, 900]),
            record("a-id", "Zico", [10, 4, 900]),
            record("earlier-name", "Yates", [10, 4, 900]),
            record("fewer-minutes", "Zola", [10, 4, 899]),
            record("more-assists", "Zubi", [10, 5, 2000]),
            record("more-goals", "Zzz", [11, 0, 3000]),
        ];

        assert_eq!(
            ranked(scorers, by_goals),
            [
                "more-goals",
                "more-assists",
                "fewer-minutes",
                "earlier-name",
                "a-id",
                "b-id",
                "fewer-goals",
            ]
        );
    }

    /// Given two scorers level on goals and assists, and the minutes of the first by name not kept
    /// When they are put in order
    /// Then the one whose minutes are known is first, however many they are
    #[test]
    fn unknown_minutes_come_after_known_ones() {
        let scorers = vec![
            record("not-kept", "Abel", [10, 4, 0]),
            record("known", "Zico", [10, 4, 3420]),
        ];

        assert_eq!(ranked(scorers, by_goals), ["known", "not-kept"]);
    }

    /// Given players level on assists, with different goals and minutes
    /// When they are put in the order of assists
    /// Then more assists come first, then more goals, then fewer minutes
    #[test]
    fn players_level_on_assists_go_by_goals_then_minutes() {
        let providers = vec![
            record("more-goals-fewer-assists", "Abel", [30, 7, 1]),
            record("more-minutes", "Abel", [2, 8, 901]),
            record("fewer-minutes", "Zico", [2, 8, 900]),
            record("more-goals", "Zola", [3, 8, 2000]),
        ];

        assert_eq!(
            ranked(providers, by_assists),
            [
                "more-goals",
                "fewer-minutes",
                "more-minutes",
                "more-goals-fewer-assists",
            ]
        );
    }
}
