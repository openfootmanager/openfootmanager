use super::deterministic_u32;
use crate::game::Game;
use domain::league::StandingEntry;
use domain::world_history::WorldRivalry;

/// The clubs that finished first and second in the table `standings`, which is how a season makes
/// rivals.
pub(super) fn first_and_second(standings: &[StandingEntry]) -> Option<(&str, &str)> {
    match standings {
        [first, second, ..] => Some((first.team_id.as_str(), second.team_id.as_str())),
        _ => None,
    }
}

/// Makes rivals of the clubs that finished first and second, or renews their rivalry. One of the
/// `authored` ones, which arrived with the world, stays as it is.
pub(super) fn update_historical_rivalries(
    game: &mut Game,
    season: u32,
    (team_a, team_b): (&str, &str),
    authored: &[WorldRivalry],
) {
    if authored
        .iter()
        .any(|rivalry| is_between(rivalry, team_a, team_b))
    {
        return;
    }
    game.world_history.generated_rivalry_finishes.push((
        season,
        team_a.to_string(),
        team_b.to_string(),
    ));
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
        .upsert_rivalry(team_a, team_b, intensity, started_season);
}

/// The stored intensity is the strongest finish. Removing one needs the others in their
/// original order, including which of the two clubs won each time.
pub(super) fn forget_open_finishes(game: &mut Game, is_open: impl Fn(&str, u32) -> bool) {
    let finishes = std::mem::take(&mut game.world_history.generated_rivalry_finishes);
    game.world_history.rivalries.retain(|rivalry| {
        !finishes
            .iter()
            .any(|(_, first, second)| is_between(rivalry, first, second))
    });
    for (season, first, second) in finishes {
        if !is_open(&first, season) && !is_open(&second, season) {
            update_historical_rivalries(game, season, (&first, &second), &[]);
        }
    }
}

fn is_between(rivalry: &WorldRivalry, one: &str, other: &str) -> bool {
    (rivalry.team_a_id == one && rivalry.team_b_id == other)
        || (rivalry.team_a_id == other && rivalry.team_b_id == one)
}

#[cfg(test)]
mod tests {
    use crate::game::Game;
    use crate::history::tests::make_game;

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

        super::update_historical_rivalries(&mut game, 2025, ("team-3", "team-4"), &[]);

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

        super::update_historical_rivalries(&mut game, 2025, ("team-4", "team-3"), &[]);

        assert_eq!(
            rivalry(&game, "team-3", "team-4").started_season,
            Some(2020)
        );
    }

    /// Given a rivalry strengthened in 2031, when that season reopens,
    /// then its strength and start year are those of the earlier finish.
    #[test]
    fn reopening_undoes_a_renewal_without_losing_the_original_rivalry() {
        let mut game = make_game();
        game.competitions[0].season = 2031;
        super::update_historical_rivalries(&mut game, 2026, ("team-1", "team-2"), &[]);
        let before = game.world_history.rivalries.clone();
        super::update_historical_rivalries(&mut game, 2031, ("team-1", "team-2"), &[]);
        assert_ne!(before, game.world_history.rivalries);

        crate::history::forget_seasons_still_open(&mut game);

        assert_eq!(game.world_history.rivalries, before);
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

        crate::history::generate_past_tables(&mut game, 2032, 3);

        assert_eq!(game.world_history.rivalries, authored);
    }

    /// Given team-1's rivalry with team-9, since 2010
    /// When team-1 and team-2 finish first and second in 2025
    /// Then their new rivalry starts in 2025: it does not borrow team-1's other rivalry
    #[test]
    fn a_new_rivalry_does_not_borrow_another_pairs_history() {
        let mut game = with_rivalry("team-1", "team-9", 90, 2010);

        super::update_historical_rivalries(&mut game, 2025, ("team-1", "team-2"), &[]);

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

        super::update_historical_rivalries(&mut game, 2025, ("team-2", "team-1"), &[]);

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
            super::update_historical_rivalries(&mut game, season, ("team-1", "team-2"), &[]);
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
                super::update_historical_rivalries(&mut game, season, ("team-1", "team-2"), &[]);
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
