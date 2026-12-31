use crate::game::Game;
use chrono::{DateTime, Datelike, Duration, Utc};

pub(super) struct WorldCupCycle {
    pub kickoff: DateTime<Utc>,
    pub world_cup_due: bool,
    pub qualified_field: Option<Vec<String>>,
}

pub(super) fn finish_world_cup_cycle(game: &mut Game) -> WorldCupCycle {
    // Read the World Cup field from this cycle's qualifying before competitions
    // are retired below.
    let earliest_kickoff = game.clock.current_date + Duration::days(2);
    let world_cup_due = crate::world_cup::is_world_cup_summer(earliest_kickoff.year());
    // A club season can finish in spring; the finals still begin in the summer break.
    let kickoff = if world_cup_due {
        crate::world::start_date_for_year(earliest_kickoff.year())
            .map_or(earliest_kickoff, |summer| earliest_kickoff.max(summer))
    } else {
        earliest_kickoff
    };
    let qualified_field = if world_cup_due {
        // The club season can finish before the campaign's June dates play
        // out; settle whatever remains (the last matchday, the playoff) so the
        // field is derived from a finished campaign, not a truncated one.
        // Seeded per year so a reloaded save settles to the same field.
        crate::world_cup::settle_outstanding_qualifying(game);
        let host = crate::world_cup::host_for_year(game, kickoff.year());
        crate::world_cup::qualified_field_from_game(
            game,
            crate::world_cup::FORMAT_48.field,
            host.as_deref(),
        )
    } else {
        None
    };

    // World Cups and their qualifying are one-shot competitions: retire last
    // cycle's editions instead of regenerating them, and stage new ones when the
    // calendar says so. A full qualifying campaign spans two seasons, so an
    // in-progress campaign (its cup still ahead) survives the intermediate
    // rollover and is re-anchored below.
    let kickoff_year = kickoff.year().max(0) as u32;
    game.competitions.retain(|competition| {
        if !crate::world_cup::is_world_cup_competition(competition) {
            return true;
        }
        (crate::world_cup::is_world_cup_qualifying(competition)
            || crate::world_cup::is_world_cup_playoff(competition))
            && competition.season > kickoff_year
    });
    let remaining_ids: std::collections::HashSet<String> = game
        .competitions
        .iter()
        .map(|competition| competition.id.clone())
        .collect();
    game.active_competition_ids
        .retain(|competition_id| remaining_ids.contains(competition_id));

    WorldCupCycle {
        kickoff,
        world_cup_due,
        qualified_field,
    }
}
