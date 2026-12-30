//! Club OVR: one rating of a club's squad, the number every judgement of a club reads (maintainer,
//! 2 Dec 2026: "reputation is a creator's guide, never a measure").
//!
//! The rating is the mean slot rating of the eleven the club would pick if nobody were tired
//! (`turn::squad::first_choice_eleven`), each player rated in the formation slot he would play,
//! out-of-position penalty included (`player_rating::positional_fit_for_assignment`).
//!
//! Two things are left out on purpose:
//! - **Condition.** A tired squad is the manager's to manage. Measured on the season harness, a
//!   condition-weighted rating of one club read 68.9 at world creation and 51.3 after the summer
//!   rollover while its best eleven barely moved, and lost almost all its power to predict the
//!   season.
//! - **The user's saved lineup.** A judgement that read the side a manager chose would let a human
//!   lower his own expectation by fielding reserves, which an AI manager cannot do (#676: one rule
//!   for both).
//!
//! Scorelines settled without the match engine keep simulating the side actually fielded, tired
//! legs and all (`catchup::club_strength`, maintainer ruling D-1). That is simulation, not a
//! judgement of the club, and it shares this module's slot reduction.

use crate::game::Game;
use domain::player::{Player, Position};

/// A rating needs a full side: a club that cannot put eleven players out is unrated, never a
/// made-up number.
const STARTING_ELEVEN: usize = 11;

/// The formation a club with none lines up in, as kick-off picks it (`turn::squad`).
const DEFAULT_FORMATION: &str = "4-4-2";

/// Which of a club's players count.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Availability {
    /// Every player the club can call on over a season, injured or not: what a season is
    /// expected from.
    FullStrength,
    /// The players available today, the shared match-day pool: what one match is expected from.
    Today,
}

/// Club OVR of `club_id`, or `None` when it cannot field eleven players. Public for the season
/// harness, which fits the board's model on it (`season-harness/tests/measure_board_fit.rs`).
pub fn club_ovr(game: &Game, club_id: &str, availability: Availability) -> Option<f64> {
    let squad = crate::match_day_eligibility::club_players(&game.players, club_id);
    club_ovr_among(game, club_id, &squad, availability)
}

/// [`club_ovr`] of `club_id` from `squad`, its players as the caller has already found them: a
/// match day finds each club's once, where [`club_ovr`] would scan every player again.
pub(crate) fn club_ovr_among(
    game: &Game,
    club_id: &str,
    squad: &[&Player],
    availability: Availability,
) -> Option<f64> {
    let formation = game
        .teams
        .iter()
        .find(|team| team.id == club_id)
        .map_or(DEFAULT_FORMATION, |team| team.formation.as_str());
    squad_ovr(squad, formation, availability)
}

/// Club OVR of a club whose players are `squad`, lining up in `formation`. It takes the players
/// rather than a game, so a world still being built can be rated too.
pub(crate) fn squad_ovr(
    squad: &[&Player],
    formation: &str,
    availability: Availability,
) -> Option<f64> {
    let eleven = match availability {
        // Every player counts as fit, so the best eleven is picked from all of them.
        Availability::FullStrength => crate::turn::squad::first_choice_eleven(
            &crate::match_day_eligibility::full_strength_among(squad),
            formation,
        ),
        // The healthy first, the injured only for a slot no healthy player fills.
        Availability::Today => crate::turn::squad::first_choice_eleven_fielded(
            &crate::match_day_eligibility::eligible_among(squad),
            formation,
        ),
    };
    if eleven.len() < STARTING_ELEVEN {
        return None;
    }
    let slots = crate::player_rating::formation_slots(formation);
    mean_slot_rating(
        &slots,
        &eleven,
        crate::player_rating::positional_fit_for_assignment,
    )
}

/// Club OVR as the player reads it: a whole number.
pub(crate) fn displayed(ovr: f64) -> u8 {
    ovr.round().clamp(0.0, f64::from(u8::MAX)) as u8
}

/// [`squad_ovr`] at full strength, as the player reads it; `None` for a club that cannot field
/// eleven.
pub(crate) fn displayed_squad_ovr(squad: &[&Player], formation: &str) -> Option<u8> {
    squad_ovr(squad, formation, Availability::FullStrength).map(displayed)
}

/// The mean of `rate` over `eleven`, entry `i` in slot `i` of `slots` (a player beyond the slots
/// is rated in his natural position); `None` for nobody. Club OVR rates with the condition-free
/// slot fit; the fielded strength a scoreline is drawn from rates with condition.
pub(crate) fn mean_slot_rating(
    slots: &[Position],
    eleven: &[&Player],
    rate: impl Fn(&Player, &Position) -> f64,
) -> Option<f64> {
    if eleven.is_empty() {
        return None;
    }
    let total: f64 = eleven
        .iter()
        .enumerate()
        .map(|(index, player)| match slots.get(index) {
            Some(slot) => rate(player, slot),
            None => rate(player, &player.natural_position),
        })
        .sum();
    Some(total / eleven.len() as f64)
}

#[cfg(test)]
mod tests {
    use super::{Availability, club_ovr};
    use crate::player_rating::{formation_slots, positional_fit_for_assignment};
    use crate::test_support::{club_in_442, game_with_user_at_user, natural_eleven, rated_player};
    use domain::player::{Injury, Player, Position};

    fn injured(mut player: Player) -> Player {
        player.injury = Some(Injury {
            name: "Hamstring".into(),
            days_remaining: 14,
        });
        player
    }

    /// Given a club of eleven naturals rated 70, all of them exhausted (condition 40)
    /// When its Club OVR is worked out
    /// Then it is their fit in their slots, about 70, not the 28 a condition-weighted rating gives:
    ///      a tired squad is the manager's to manage, not a weaker club
    #[test]
    fn a_tired_squad_is_rated_as_if_rested() {
        let mut players = natural_eleven("xi", "ai", 70);
        let rested: f64 = players
            .iter()
            .zip(formation_slots("4-4-2"))
            .map(|(player, slot)| positional_fit_for_assignment(player, &slot))
            .sum::<f64>()
            / 11.0;
        for player in &mut players {
            player.condition = 40;
        }
        let game = game_with_user_at_user(vec![club_in_442("user"), club_in_442("ai")], players);

        let rating = club_ovr(&game, "ai", Availability::FullStrength);

        assert_eq!(rating, Some(rested));
        assert!(rested > 60.0, "{rested}");
    }

    /// Given the user's club with eleven naturals rated 80 and eleven more rated 60, the 60s saved
    ///      as the starting eleven
    /// When its Club OVR is worked out
    /// Then it rates the 80s, the side the club would pick: a manager cannot lower what his club is
    ///      expected to do by saving a weak lineup
    #[test]
    fn the_users_saved_lineup_does_not_lower_the_club_ovr() {
        let reserves = natural_eleven("res", "user", 60);
        let mut team = club_in_442("user");
        team.starting_xi_ids = reserves.iter().map(|player| player.id.clone()).collect();
        let mut players = reserves;
        players.extend(natural_eleven("best", "user", 80));
        let game = game_with_user_at_user(vec![team], players);

        let rating = club_ovr(&game, "user", Availability::FullStrength)
            .expect("a club of twenty-two is rated");

        assert!(rating > 75.0, "{rating}: the saved reserves were rated");
    }

    /// Given a club whose eleven 80s include an injured striker, with a 50-rated striker in reserve
    /// When its Club OVR is worked out at full strength and for today
    /// Then full strength counts the injured star and today does not: a season is expected from
    ///      the whole squad, a match from who can play in it
    #[test]
    fn an_injured_star_counts_at_full_strength_but_not_today() {
        let mut players = natural_eleven("xi", "ai", 80);
        let striker = players.len() - 1;
        players[striker] = injured(players[striker].clone());
        players.push(rated_player("reserve", "ai", Position::Forward, 50));
        let game = game_with_user_at_user(vec![club_in_442("user"), club_in_442("ai")], players);

        let full =
            club_ovr(&game, "ai", Availability::FullStrength).expect("the full squad is rated");
        let today = club_ovr(&game, "ai", Availability::Today)
            .expect("today's eleven, with the reserve in, is rated");

        assert!(full > today, "{full} against {today}");
    }

    /// Given Club OVRs just above and just below a half-point
    /// When they are written as the player reads them
    /// Then each rounds to the nearest whole number: 70.6 is 71 and 70.4 is 70, never truncated
    #[test]
    fn a_club_ovr_is_shown_rounded_to_the_nearest_whole_number() {
        assert_eq!(super::displayed(70.6), 71);
        assert_eq!(super::displayed(70.4), 70);
    }

    /// Given a club with ten healthy players rated 60 and a whole injured eleven rated 90
    /// When its Club OVR for today is worked out
    /// Then it rates the ten healthy players and one injured player called up for the empty slot,
    ///      as kick-off would field them, not the injured eleven: the injured play only where no
    ///      healthy player can
    #[test]
    fn today_fields_the_healthy_players_before_the_injured() {
        let mut players: Vec<Player> = natural_eleven("fit", "ai", 60)
            .into_iter()
            .take(10)
            .collect();
        players.extend(natural_eleven("hurt", "ai", 90).into_iter().map(injured));
        let game = game_with_user_at_user(vec![club_in_442("user"), club_in_442("ai")], players);

        let today = club_ovr(&game, "ai", Availability::Today)
            .expect("ten healthy players and the treatment room make eleven");

        assert!(today < 70.0, "{today}: the injured eleven was rated");
    }

    /// Given a club with eleven naturals rated 70, and the same club with its goalkeeper replaced by
    ///      a second striker rated 70
    /// When their Club OVRs are worked out
    /// Then the club without a keeper rates lower: each player is rated in the slot he would play,
    ///      out-of-position penalty included
    #[test]
    fn a_player_out_of_position_is_rated_as_he_would_play_there() {
        let rating = |players: Vec<Player>| {
            let game =
                game_with_user_at_user(vec![club_in_442("user"), club_in_442("ai")], players);
            club_ovr(&game, "ai", Availability::FullStrength)
                .expect("eleven players are rated, keeper or not")
        };
        let balanced = natural_eleven("xi", "ai", 70);
        let mut no_keeper = balanced.clone();
        no_keeper[0] = rated_player("extra", "ai", Position::Forward, 70);

        assert!(rating(no_keeper) < rating(balanced));
    }

    /// Given a club with ten players, and a club with none
    /// When their Club OVRs are worked out
    /// Then both are unrated, not a neutral 50: a club that cannot field a side has no rating to
    ///      judge it by
    #[test]
    fn a_club_that_cannot_field_eleven_is_unrated() {
        let ten: Vec<Player> = natural_eleven("xi", "ai", 70)
            .into_iter()
            .take(10)
            .collect();
        let game = game_with_user_at_user(vec![club_in_442("user"), club_in_442("ai")], ten);

        assert_eq!(club_ovr(&game, "ai", Availability::FullStrength), None);
        assert_eq!(club_ovr(&game, "user", Availability::FullStrength), None);
    }
}
