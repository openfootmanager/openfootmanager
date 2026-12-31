//! Who leaves the game because no club wants him: a youngster who outgrows the academy.

use chrono::NaiveDate;
use domain::age::age_on_or_unknown;
use domain::player::{Player, PlayerMovementKind, SquadRole};

use crate::roster::YOUTH_ACADEMY_MAX_AGE;

/// Whether `player` is in an academy and, on `date`, has the age it keeps nobody past.
pub(crate) fn has_outgrown_the_academy(player: &Player, date: NaiveDate) -> bool {
    player.squad_role == SquadRole::Youth
        && !player.retired
        && age_on_or_unknown(date, &player.date_of_birth) >= YOUTH_ACADEMY_MAX_AGE
}

/// Whether a youngster who outgrows the academy becomes a senior though his club never promoted him:
/// he is A tier or can be, another club paid for him, or he may never leave the game.
pub(crate) fn moves_up_by_himself(player: &Player) -> bool {
    player.protected_from_leaving || crate::player_tier::is_a_tier(player) || was_bought(player)
}

fn was_bought(player: &Player) -> bool {
    player.movement_history.iter().any(|entry| {
        matches!(
            entry.kind,
            PlayerMovementKind::PermanentTransfer | PlayerMovementKind::LoanToBuy
        )
    })
}
