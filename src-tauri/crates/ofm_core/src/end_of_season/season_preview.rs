//! The season preview the rollover writes, and the division metadata (tier and phase) it shares
//! with the promotion and relegation notice: both name a generated division in the player's
//! language from the same parts.

use crate::game::Game;
use domain::league::League;

use super::user_division;

/// Writes the preview of the user's division as the new season has it: the clubs in the race with
/// their strength under the game's one rule (`catchup::club_strengths`: the side each would field),
/// and the division's name, key, country, edition, tier and phase. Nothing is written for a user
/// with no division.
pub(super) fn publish(game: &mut Game) {
    let preview_date = game.clock.current_date.to_rfc3339();
    let Some(division) = user_division(game) else {
        return;
    };
    let participant_ids = division.participant_ids.clone();
    let strengths =
        crate::catchup::club_strengths(game, participant_ids.iter().map(String::as_str));
    let clubs: Vec<crate::news::PreviewClub> = participant_ids
        .iter()
        .filter_map(|club_id| game.teams.iter().find(|team| &team.id == club_id))
        .map(|team| crate::news::PreviewClub {
            name: team.name.clone(),
            strength: crate::catchup::strength_in(&strengths, &team.id),
        })
        .collect();
    let preview = crate::news::season_preview_article(
        &crate::news::PreviewDivision {
            name: &division.name,
            name_key: division.name_key.as_deref(),
            country_id: division.country_id.as_deref(),
            season: division.season,
            tier: division_tier(division),
            phase: division_phase(division),
        },
        &clubs,
        &preview_date,
    );
    game.news.push(preview);
}

/// The tier of a generated division (1 is the top flight), or `None` for a hand-made one, which has
/// no calendar identity: what lets the frontend name a third tier or lower in the player's language.
pub(super) fn division_tier(division: &League) -> Option<u32> {
    division
        .calendar
        .as_ref()
        .and_then(|calendar| calendar.season.division.as_ref())
        .map(|identity| identity.tier)
        .filter(|tier| *tier > 0)
}

/// `"opening"` or `"closing"` for a division that plays a split season (Apertura / Clausura), `None`
/// for an annual one.
pub(super) fn division_phase(division: &League) -> Option<&'static str> {
    division
        .calendar
        .as_ref()
        .and_then(|calendar| calendar.season.division.as_ref())
        .and_then(|identity| identity.phase.division_phase_name())
}
