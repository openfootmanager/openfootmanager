use super::deterministic_u32;
use crate::game::Game;
use domain::league::StandingEntry;
use domain::world_history::WorldRivalry;

/// Makes rivals of the clubs that finished first and second, or renews their rivalry. One of the
/// `authored` ones, which arrived with the world, stays as it is.
pub(super) fn update_historical_rivalries(
    game: &mut Game,
    season: u32,
    standings: &[StandingEntry],
    authored: &[WorldRivalry],
) {
    let [first, second, ..] = standings else {
        return;
    };
    let (team_a, team_b) = (&first.team_id, &second.team_id);
    if authored
        .iter()
        .any(|rivalry| is_between(rivalry, team_a, team_b))
    {
        return;
    }
    let existing = game
        .world_history
        .rivalries
        .iter()
        .find(|rivalry| is_between(rivalry, team_a, team_b));
    let started_season = existing
        .and_then(|rivalry| rivalry.started_season)
        .map(|existing_start| existing_start.min(season))
        .or(Some(season));
    let intensity = existing
        .map(|rivalry| rivalry.intensity)
        .unwrap_or(55)
        .max(55 + deterministic_u32(&format!("{team_a}/{team_b}/{season}/rivalry"), 36) as u8);
    game.world_history
        .upsert_rivalry(team_a.clone(), team_b.clone(), intensity, started_season);
}

fn is_between(rivalry: &WorldRivalry, one: &str, other: &str) -> bool {
    (rivalry.team_a_id == one && rivalry.team_b_id == other)
        || (rivalry.team_a_id == other && rivalry.team_b_id == one)
}

#[cfg(test)]
mod tests {
    use crate::game::Game;
    use crate::history::tests::make_game;

    fn top_two(first: &str, second: &str) -> Vec<domain::league::StandingEntry> {
        vec![
            domain::league::StandingEntry::new(first.to_string()),
            domain::league::StandingEntry::new(second.to_string()),
        ]
    }

    /// The rivalry between two clubs on record, whichever way round it is stored.
    fn rivalry<'a>(
        game: &'a Game,
        one: &str,
        other: &str,
    ) -> &'a domain::world_history::WorldRivalry {
        game.world_history
            .rivalries
            .iter()
            .find(|rivalry| {
                (rivalry.team_a_id == one && rivalry.team_b_id == other)
                    || (rivalry.team_a_id == other && rivalry.team_b_id == one)
            })
            .expect("the rivalry is on record")
    }

    fn with_rivalry(one: &str, other: &str, intensity: u8, since: u32) -> Game {
        let mut game = make_game();
        game.world_history
            .upsert_rivalry(one, other, intensity, Some(since));
        game
    }

    /// Given a rivalry between team-3 and team-4 since 2020
    /// When team-3 and team-4 finish first and second in 2025
    /// Then the rivalry still dates from 2020
    #[test]
    fn a_rivalry_renewed_in_the_same_order_keeps_its_first_season() {
        let mut game = with_rivalry("team-3", "team-4", 60, 2020);

        super::update_historical_rivalries(&mut game, 2025, &top_two("team-3", "team-4"), &[]);

        assert_eq!(
            rivalry(&game, "team-3", "team-4").started_season,
            Some(2020)
        );
    }

    /// Given a rivalry between team-3 and team-4 since 2020
    /// When team-4 and team-3 finish first and second in 2025, the other way round
    /// Then the rivalry still dates from 2020
    #[test]
    fn a_rivalry_renewed_the_other_way_round_keeps_its_first_season() {
        let mut game = with_rivalry("team-3", "team-4", 60, 2020);

        super::update_historical_rivalries(&mut game, 2025, &top_two("team-4", "team-3"), &[]);

        assert_eq!(
            rivalry(&game, "team-3", "team-4").started_season,
            Some(2020)
        );
    }

    /// Given a world file that has every pair of its clubs as mild rivals since 1950
    /// When past seasons are generated
    /// Then each rivalry is as it was: winning ahead of a rival does not raise it
    #[test]
    fn an_authored_rivalry_is_left_alone() {
        let mut game = make_game();
        for (one, other) in [(1, 2), (1, 3), (1, 4), (2, 3), (2, 4), (3, 4)] {
            game.world_history.upsert_rivalry(
                format!("team-{one}"),
                format!("team-{other}"),
                10,
                Some(1950),
            );
        }
        let authored = game.world_history.rivalries.clone();

        crate::history::generate_past_world_history(&mut game, 2032, 3);

        assert_eq!(game.world_history.rivalries, authored);
    }

    /// Given team-1's rivalry with team-9, since 2010
    /// When team-1 and team-2 finish first and second in 2025
    /// Then their new rivalry starts in 2025: it does not borrow team-1's other rivalry
    #[test]
    fn a_new_rivalry_does_not_borrow_another_pairs_history() {
        let mut game = with_rivalry("team-1", "team-9", 90, 2010);

        super::update_historical_rivalries(&mut game, 2025, &top_two("team-1", "team-2"), &[]);

        assert_eq!(
            rivalry(&game, "team-1", "team-2").started_season,
            Some(2025)
        );
    }

    /// Given team-1's rivalry with team-9, since 2010
    /// When team-2 and team-1 finish first and second in 2025, team-1 second this time
    /// Then their new rivalry starts in 2025: it does not borrow team-1's other rivalry
    #[test]
    fn a_new_rivalry_the_other_way_round_does_not_borrow_another_pairs_history() {
        let mut game = with_rivalry("team-1", "team-9", 90, 2010);

        super::update_historical_rivalries(&mut game, 2025, &top_two("team-2", "team-1"), &[]);

        assert_eq!(
            rivalry(&game, "team-1", "team-2").started_season,
            Some(2025)
        );
    }

    /// Given team-1 and team-2 first and second in 2025, in 2026 and in 2031, from a clean slate each
    ///       time
    /// When their rivalry is recorded
    /// Then its intensities are the ones written here: a new toolchain does not change a world's past
    #[test]
    fn a_new_rivalrys_intensity_is_pinned_to_its_number() {
        let intensities = [2025, 2026, 2031].map(|season| {
            let mut game = make_game();
            super::update_historical_rivalries(
                &mut game,
                season,
                &top_two("team-1", "team-2"),
                &[],
            );
            rivalry(&game, "team-1", "team-2").intensity
        });

        assert_eq!(intensities, [82, 73, 89]);
    }

    /// Given the same two clubs first and second in each of twenty seasons, from a clean slate
    ///       each time
    /// When their rivalry is recorded
    /// Then its intensity varies with the season, and rises above the floor of 55 at least once
    #[test]
    fn a_new_rivalrys_intensity_varies_with_the_season() {
        let intensities: Vec<u8> = (2000..2020)
            .map(|season| {
                let mut game = make_game();
                super::update_historical_rivalries(
                    &mut game,
                    season,
                    &top_two("team-1", "team-2"),
                    &[],
                );
                rivalry(&game, "team-1", "team-2").intensity
            })
            .collect();

        let distinct: std::collections::BTreeSet<u8> = intensities.iter().copied().collect();
        assert!(
            distinct.len() > 1 && intensities.iter().any(|&intensity| intensity > 55),
            "{intensities:?}"
        );
    }
}
