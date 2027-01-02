//! Playing a live match on with nobody managing it, for the tests that step one to its end.

use engine::Side;
use engine::live_match::{LiveMatchState, MinuteResult};
use rand::Rng;

/// Plays a minute, after putting an outfielder in goal for a side whose keeper is off: the engine
/// leaves that to whoever manages the side, and does not go on without.
pub fn play_minute<R: Rng>(state: &mut LiveMatchState, rng: &mut R) -> MinuteResult {
    for side in [Side::Home, Side::Away] {
        if state.needs_a_keeper(side)
            && let Some(order) = state.order_a_stand_in(side)
        {
            state.apply_command(order).unwrap();
        }
    }
    state.step_minute(rng).unwrap()
}
