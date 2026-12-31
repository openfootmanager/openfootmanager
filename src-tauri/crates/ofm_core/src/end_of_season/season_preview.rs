//! The season preview the rollover writes, and the division metadata (tier and phase) it shares
//! with the promotion and relegation notice: both name a generated division in the player's
//! language from the same parts.

use crate::game::Game;
use crate::news::PreviewDivision;
use domain::league::League;

use super::user_division;

/// Writes the preview of the user's division as the new season has it: the clubs in the race with
/// their Club OVR at full strength (`club_rating`), and the division's name, key, country, edition,
/// tier and phase. A club that cannot field eleven is listed unrated, never favourite over a rated
/// club. Nothing is written for a user with no division.
pub(super) fn publish(game: &mut Game) {
    let preview_date = game.clock.current_date.to_rfc3339();
    let Some(division) = user_division(game) else {
        return;
    };
    let clubs: Vec<crate::news::PreviewClub> = division
        .participant_ids
        .iter()
        .filter_map(|club_id| game.teams.iter().find(|team| &team.id == club_id))
        .map(|team| crate::news::PreviewClub {
            name: team.name.clone(),
            strength: crate::club_rating::club_ovr(
                game,
                &team.id,
                crate::club_rating::Availability::FullStrength,
            ),
        })
        .collect();
    let preview = crate::news::season_preview_article(
        &PreviewDivision::from(division),
        &clubs,
        &preview_date,
    );
    game.news.push(preview);
}

impl<'a> From<&'a League> for PreviewDivision<'a> {
    fn from(division: &'a League) -> Self {
        Self {
            name: &division.name,
            name_key: division.name_key.as_deref(),
            country_id: division.country_id.as_deref(),
            season: division.season,
            tier: division_tier(division),
            phase: division_phase(division),
        }
    }
}

/// The tier of a generated division (1 is the top flight), or `None` for a hand-made one, which has
/// no calendar identity: what lets the frontend name a third tier or lower in the player's language.
pub fn division_tier(division: &League) -> Option<u32> {
    division
        .calendar
        .as_ref()
        .and_then(|calendar| calendar.season.division.as_ref())
        .map(|identity| identity.tier)
        .filter(|tier| *tier > 0)
}

/// `"opening"` or `"closing"` for a division that plays a split season (Apertura / Clausura), `None`
/// for an annual one.
pub fn division_phase(division: &League) -> Option<&'static str> {
    division
        .calendar
        .as_ref()
        .and_then(|calendar| calendar.season.division.as_ref())
        .and_then(|identity| identity.phase.division_phase_name())
}
