//! Disciplinary rules: cautions per competition, the bans they and sendings-off carry, and the
//! matches a banned player sits out.
//!
//! The rules follow the ordinary shape of a domestic disciplinary table: a caution tally runs per
//! competition and a ban is imposed when the threshold is reached; a dismissal from a second
//! caution in one match costs one match, and a straight red card costs two. The engine counts all
//! of a player's cautions in a match, including the second that gets him sent off, so a red card
//! alongside two cautions is the second-caution dismissal. A match that ends in a dismissal does
//! not also add its cautions to the season's tally; the dismissal is the punishment.

use domain::player::{PlayerDiscipline, PlayerSuspension};

/// Cautions in one competition that cost a player a one-match ban.
pub const YELLOW_BAN_THRESHOLD: u8 = 5;
/// Matches missed for reaching the caution threshold.
pub const YELLOW_BAN_MATCHES: u32 = 1;
/// Matches missed for a dismissal from a second caution in one match.
pub const SECOND_YELLOW_BAN_MATCHES: u32 = 1;
/// Matches missed for a straight red card.
pub const STRAIGHT_RED_BAN_MATCHES: u32 = 2;

/// What the cards a player took in one match did to his record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CardOutcome {
    /// He took no card, or no card that changed his record.
    None,
    /// A caution added to his tally, which is still below the threshold.
    Booked {
        competition_id: String,
        yellow_cards: u8,
    },
    /// A ban was imposed: reaching the caution threshold, a second caution, or a straight red.
    Suspended {
        competition_id: String,
        matches: u32,
        straight_red: bool,
    },
}

/// Records the cards `yellow_cards` and `red_cards` a player took in one match of
/// `competition_id`, adding any ban they carry to the one he may already be serving.
pub fn record_match_cards(
    discipline: &mut PlayerDiscipline,
    competition_id: &str,
    yellow_cards: u8,
    red_cards: u8,
) -> CardOutcome {
    if yellow_cards == 0 && red_cards == 0 {
        return CardOutcome::None;
    }
    if red_cards > 0 {
        let straight_red = yellow_cards < 2;
        let matches = if straight_red {
            STRAIGHT_RED_BAN_MATCHES
        } else {
            SECOND_YELLOW_BAN_MATCHES
        };
        add_suspension(discipline, matches);
        return CardOutcome::Suspended {
            competition_id: competition_id.to_string(),
            matches,
            straight_red,
        };
    }

    let tally = discipline
        .yellow_cards
        .entry(competition_id.to_string())
        .or_insert(0);
    *tally = tally.saturating_add(yellow_cards);
    if *tally < YELLOW_BAN_THRESHOLD {
        return CardOutcome::Booked {
            competition_id: competition_id.to_string(),
            yellow_cards: *tally,
        };
    }

    // The ban consumes the threshold; anything above it stays on the new tally.
    *tally -= YELLOW_BAN_THRESHOLD;
    if *tally == 0 {
        discipline.yellow_cards.remove(competition_id);
    }
    add_suspension(discipline, YELLOW_BAN_MATCHES);
    CardOutcome::Suspended {
        competition_id: competition_id.to_string(),
        matches: YELLOW_BAN_MATCHES,
        straight_red: false,
    }
}

/// Serves one match of a ban already being served: called after each competitive match the
/// player's club has completed. A ban that reaches zero is cleared. A player with no ban is left
/// alone, so the first match of a new ban is never counted as served on the day it was imposed.
pub fn serve_match(discipline: &mut PlayerDiscipline) {
    let Some(suspension) = discipline.suspension.as_mut() else {
        return;
    };
    suspension.matches_remaining = suspension.matches_remaining.saturating_sub(1);
    if suspension.matches_remaining == 0 {
        discipline.suspension = None;
    }
}

fn add_suspension(discipline: &mut PlayerDiscipline, matches: u32) {
    let remaining = discipline
        .suspension
        .as_ref()
        .map_or(0, |suspension| suspension.matches_remaining);
    discipline.suspension = Some(PlayerSuspension {
        matches_remaining: remaining.saturating_add(matches),
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Given a player booked in each of his first four league matches,
    /// When each match's cards are recorded,
    /// Then he is booked each time, his tally is four, and he is not suspended.
    #[test]
    fn four_cautions_in_one_competition_do_not_ban_a_player() {
        let mut discipline = PlayerDiscipline::default();

        for match_number in 1..=4u8 {
            assert_eq!(
                record_match_cards(&mut discipline, "premier-league", 1, 0),
                CardOutcome::Booked {
                    competition_id: "premier-league".to_string(),
                    yellow_cards: match_number,
                }
            );
        }

        assert_eq!(discipline.yellow_cards.get("premier-league"), Some(&4));
        assert!(!discipline.suspension.is_some());
    }

    /// Given a player already on four league cautions,
    /// When he is booked once more in the league,
    /// Then he is suspended for one match and his league tally starts again from zero.
    #[test]
    fn a_fifth_caution_in_one_competition_imposes_a_one_match_ban() {
        let mut discipline = PlayerDiscipline::default();
        for _ in 0..4 {
            record_match_cards(&mut discipline, "premier-league", 1, 0);
        }

        let outcome = record_match_cards(&mut discipline, "premier-league", 1, 0);

        assert_eq!(
            outcome,
            CardOutcome::Suspended {
                competition_id: "premier-league".to_string(),
                matches: YELLOW_BAN_MATCHES,
                straight_red: false,
            }
        );
        assert_eq!(
            discipline.suspension,
            Some(PlayerSuspension {
                matches_remaining: YELLOW_BAN_MATCHES
            })
        );
        assert_eq!(discipline.yellow_cards.get("premier-league"), None);
    }

    /// Given four cautions in the league and four in the cup,
    /// When the player is booked once more in the cup,
    /// Then the cup caution bans him and the league tally is untouched.
    #[test]
    fn cautions_are_counted_separately_for_each_competition() {
        let mut discipline = PlayerDiscipline::default();
        for _ in 0..4 {
            record_match_cards(&mut discipline, "premier-league", 1, 0);
            record_match_cards(&mut discipline, "fa-cup", 1, 0);
        }
        assert!(!discipline.suspension.is_some());

        let outcome = record_match_cards(&mut discipline, "fa-cup", 1, 0);

        assert_eq!(
            outcome,
            CardOutcome::Suspended {
                competition_id: "fa-cup".to_string(),
                matches: YELLOW_BAN_MATCHES,
                straight_red: false,
            }
        );
        assert_eq!(discipline.yellow_cards.get("premier-league"), Some(&4));
        assert_eq!(discipline.yellow_cards.get("fa-cup"), None);
    }

    /// Given the engine's record of a player sent off for a second caution (two cautions and a
    ///       red card in the match) when he already had four cautions,
    /// When the match's cards are recorded,
    /// Then he is banned for one match, the caution tally is not advanced, and the dismissal is
    ///      not treated as a straight red.
    #[test]
    fn a_second_caution_is_a_one_match_ban_and_leaves_the_tally_alone() {
        let mut discipline = PlayerDiscipline::default();
        for _ in 0..4 {
            record_match_cards(&mut discipline, "premier-league", 1, 0);
        }

        let outcome = record_match_cards(&mut discipline, "premier-league", 2, 1);

        assert_eq!(
            outcome,
            CardOutcome::Suspended {
                competition_id: "premier-league".to_string(),
                matches: SECOND_YELLOW_BAN_MATCHES,
                straight_red: false,
            }
        );
        assert_eq!(discipline.yellow_cards.get("premier-league"), Some(&4));
    }

    /// Given a player sent off without a caution in the match,
    /// When the match's cards are recorded,
    /// Then he is banned for two matches.
    #[test]
    fn a_straight_red_card_imposes_a_two_match_ban() {
        let mut discipline = PlayerDiscipline::default();

        let outcome = record_match_cards(&mut discipline, "premier-league", 0, 1);

        assert_eq!(
            outcome,
            CardOutcome::Suspended {
                competition_id: "premier-league".to_string(),
                matches: STRAIGHT_RED_BAN_MATCHES,
                straight_red: true,
            }
        );
        assert_eq!(
            discipline.suspension,
            Some(PlayerSuspension {
                matches_remaining: STRAIGHT_RED_BAN_MATCHES
            })
        );
    }

    /// Given a player serving a two-match ban,
    /// When his club completes one match and then another,
    /// Then the first reduces the ban to one match and the second clears it.
    #[test]
    fn serving_a_ban_one_match_at_a_time_clears_it_at_zero() {
        let mut discipline = PlayerDiscipline::default();
        record_match_cards(&mut discipline, "premier-league", 0, 1);

        serve_match(&mut discipline);
        assert_eq!(
            discipline.suspension,
            Some(PlayerSuspension {
                matches_remaining: 1
            })
        );

        serve_match(&mut discipline);
        assert_eq!(discipline.suspension, None);

        // Serving again with no ban does nothing rather than underflowing.
        serve_match(&mut discipline);
        assert_eq!(discipline.suspension, None);
    }

    /// Given a player already serving a ban,
    /// When he is sent off again and gets another two-match ban,
    /// Then the two bans add up rather than replacing one another.
    #[test]
    fn a_new_ban_extends_one_already_being_served() {
        let mut discipline = PlayerDiscipline::default();
        record_match_cards(&mut discipline, "premier-league", 0, 1);
        serve_match(&mut discipline);

        record_match_cards(&mut discipline, "fa-cup", 0, 1);

        assert_eq!(
            discipline.suspension,
            Some(PlayerSuspension {
                matches_remaining: 3
            })
        );
    }
}
