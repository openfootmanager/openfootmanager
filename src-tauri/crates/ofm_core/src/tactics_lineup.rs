//! The side the manager's club will field, as the Tactics screen shows it: the eleven slot by slot
//! with the role each plays and how he stands there, the bench, and everyone else. Read from the
//! match's own selection (`turn::squad::match_day_selection`), so the screen never picks a second
//! eleven of its own. The players' own details (number, morale, condition, rating) are the squad
//! projection's (`get_squad`); this only says who goes where.

use std::collections::HashSet;

use domain::player::Position;
use domain::team::{PitchSpot, PlayerRole};
use serde::Serialize;
use ts_rs::TS;

use crate::game::Game;
use crate::match_day_eligibility::club_players;
use crate::player_rating::{
    Familiarity, familiarity, formation_slots, positions_of_line, team_slots_for,
};
use crate::turn::squad::{effective_role, match_day_selection};

const NO_TEAM_ERROR: &str = "be.error.noTeamAssigned";
const MANAGED_TEAM_NOT_FOUND_ERROR: &str = "be.error.managedTeamNotFound";

/// One slot of the eleven.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct LineupSlot {
    /// The position the slot is, from the formation.
    pub position: Position,
    pub player_id: String,
    /// The role he plays there: the one he was given if the slot admits it, else the standard one.
    pub role: PlayerRole,
    /// How he stands at the slot: natural, can play, or out of position.
    pub familiarity: Familiarity,
    /// The positions the slot may take: those of its own line, the slot's current one included. The
    /// one list a screen offers a manager moving the slot, so no screen holds the line rule itself.
    pub can_become: Vec<Position>,
}

/// Where the manager stood one slot, and what it does in a match from there.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct SlotPlacement {
    pub spot: PitchSpot,
    /// The share of the defence's work the slot does from there; the three shares add up to one
    /// (`pitch_spot::line_presence`).
    pub defence: f64,
    /// The share of the midfield's work.
    pub midfield: f64,
    /// The share of the attack's work.
    pub attack: f64,
}

/// The manager's club's side for its next match.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct TacticsLineup {
    pub formation: String,
    /// The eleven the match would field, slot by slot in the formation's order. Short when the club
    /// has fewer than eleven players: only the slots it has a player for.
    pub eleven: Vec<LineupSlot>,
    /// The position of every slot of the formation, in its order, a vacant slot included and a moved
    /// one as the manager moved it: the one list the screens read a slot's position from, so a slot
    /// no player stands in still shows where the manager put it.
    pub slot_positions: Vec<Position>,
    /// Where the manager stood each slot of the formation, in its order: `None` for a slot left
    /// where the formation draws it, which does its own line's work alone. The one place a screen
    /// reads what a placed slot does in a match, so no screen holds that rule itself.
    pub slot_placements: Vec<Option<SlotPlacement>>,
    /// The bench as the match builds it: every other player available, best first.
    pub substitutes: Vec<String>,
    /// Everyone else at the club (injured, or a youth not called up), in squad order.
    pub reserves: Vec<String>,
}

/// The side the manager's club would field now. Fails with a translation key when the manager
/// has no club.
pub fn tactics_lineup(game: &Game) -> Result<TacticsLineup, String> {
    let team_id = game.manager.team_id.as_deref().ok_or(NO_TEAM_ERROR)?;
    let team = game
        .teams
        .iter()
        .find(|team| team.id == team_id)
        .ok_or(MANAGED_TEAM_NOT_FOUND_ERROR)?;
    let club = club_players(&game.players, team_id);
    let selection = match_day_selection(game, team_id, &club, None);
    // The club's slots (a moved one as the manager moved it), and what each may become: its own
    // line's positions, taken from the formation's own slot so a move does not change the list.
    let own = formation_slots(&selection.formation);
    let positions = team_slots_for(Some(team), &selection.formation);
    let eleven: Vec<LineupSlot> = selection
        .eleven
        .iter()
        .zip(&positions)
        .zip(&own)
        .map(|((player, position), own_slot)| LineupSlot {
            position: position.clone(),
            player_id: player.id.clone(),
            role: effective_role(Some(&team.player_roles), player, position),
            familiarity: familiarity(player, position),
            can_become: positions_of_line(own_slot),
        })
        .collect();
    let substitutes: Vec<String> = selection.bench.iter().map(|p| p.id.clone()).collect();
    let placed: HashSet<&str> = eleven
        .iter()
        .map(|slot| slot.player_id.as_str())
        .chain(substitutes.iter().map(String::as_str))
        .collect();
    let reserves = club
        .iter()
        .filter(|player| !placed.contains(player.id.as_str()))
        .map(|player| player.id.clone())
        .collect();
    Ok(TacticsLineup {
        formation: selection.formation.clone(),
        eleven,
        slot_positions: positions,
        slot_placements: selection
            .spots
            .iter()
            .map(|spot| spot.map(placement_at))
            .collect(),
        substitutes,
        reserves,
    })
}

/// What a slot stood at `spot` does in a match, as the screens are told it.
fn placement_at(spot: PitchSpot) -> SlotPlacement {
    let [_, defence, midfield, attack] = crate::pitch_spot::line_presence(spot);
    SlotPlacement {
        spot,
        defence,
        midfield,
        attack,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::GameClock;
    use crate::player_rating::formation_slots;
    use crate::test_support::uniform_attributes;
    use crate::world::test_fixtures::{manager_for, nation_team};
    use chrono::{TimeZone, Utc};
    use domain::player::{Injury, Player};

    const CLUB: &str = "alpha";

    fn player(id: &str, natural: Position, level: u8) -> Player {
        let mut player = Player::new(
            id.to_string(),
            id.to_string(),
            id.to_string(),
            "1998-01-01".to_string(),
            "England".to_string(),
            natural.clone(),
            uniform_attributes(level),
        );
        player.natural_position = natural;
        player.team_id = Some(CLUB.to_string());
        player
    }

    /// The eleven "s0".."s10" in 4-4-2's own positions, a bench of five weaker players, and the
    /// injured "hurt"; the club plays 4-4-2 with "s0".."s10" saved as its eleven.
    fn game() -> Game {
        let positions = formation_slots("4-4-2");
        let mut players: Vec<Player> = positions
            .iter()
            .enumerate()
            .map(|(slot, position)| player(&format!("s{slot}"), position.clone(), 70))
            .collect();
        for (n, position) in [
            Position::CentralMidfielder,
            Position::CenterBack,
            Position::Striker,
            Position::Goalkeeper,
            Position::LeftBack,
        ]
        .into_iter()
        .enumerate()
        {
            players.push(player(&format!("b{n}"), position, 50 + n as u8));
        }
        let mut hurt = player("hurt", Position::Striker, 80);
        hurt.injury = Some(Injury {
            name: "Hamstring".into(),
            days_remaining: 10,
        });
        players.push(hurt);
        let mut team = nation_team(CLUB, "England", 50);
        team.formation = "4-4-2".into();
        team.starting_xi_ids = (0..11).map(|n| format!("s{n}")).collect();
        let clock = GameClock::new(Utc.with_ymd_and_hms(2031, 8, 1, 12, 0, 0).unwrap());
        Game::new(
            clock,
            manager_for(CLUB),
            vec![team],
            players,
            vec![],
            vec![],
        )
    }

    fn ids(lineup: &TacticsLineup) -> Vec<&str> {
        lineup
            .eleven
            .iter()
            .map(|slot| slot.player_id.as_str())
            .collect()
    }

    /// Given a club that stood its first central-midfield slot (index 6) halfway between midfield
    ///       and attack, and left every other slot where 4-4-2 draws it
    /// When its lineup is read
    /// Then that slot is listed with its spot and its shares of each line's work (half midfield,
    ///      half attack, no defence), and every other slot of the eleven is listed as unplaced.
    #[test]
    fn a_placed_slot_is_listed_with_its_spot_and_what_it_does_from_there() {
        let mut game = game();
        let spot = PitchSpot {
            depth: 68,
            lateral: 37,
        };
        crate::pitch_spot::set_slot_spot(&mut game.teams[0], 6, Some(spot)).unwrap();

        let lineup = tactics_lineup(&game).unwrap();

        assert_eq!(lineup.slot_placements.len(), 11);
        let placed = lineup.slot_placements[6]
            .as_ref()
            .expect("the placed slot is listed");
        assert_eq!(placed.spot, spot);
        assert!((placed.defence - 0.0).abs() < 1e-9);
        assert!((placed.midfield - 0.5).abs() < 1e-9);
        assert!((placed.attack - 0.5).abs() < 1e-9);
        let unplaced = lineup
            .slot_placements
            .iter()
            .filter(|placement| placement.is_none())
            .count();
        assert_eq!(unplaced, 10);
    }

    /// Given a club that placed nobody
    /// When its lineup is read
    /// Then every slot of the formation is listed, each unplaced.
    #[test]
    fn a_club_that_placed_nobody_lists_every_slot_unplaced() {
        let lineup = tactics_lineup(&game()).unwrap();

        assert_eq!(lineup.slot_placements, vec![None; 11]);
    }

    /// Given a club whose saved eleven fills 4-4-2's slots
    /// When its lineup is read
    /// Then the eleven is the saved one, slot by slot, each at the formation's position and
    ///      natural there.
    #[test]
    fn the_eleven_is_the_saved_one_slot_by_slot() {
        let game = game();

        let lineup = tactics_lineup(&game).unwrap();

        let expected: Vec<String> = (0..11).map(|n| format!("s{n}")).collect();
        assert_eq!(
            ids(&lineup),
            expected.iter().map(String::as_str).collect::<Vec<_>>()
        );
        assert_eq!(
            lineup
                .eleven
                .iter()
                .map(|slot| slot.position.clone())
                .collect::<Vec<_>>(),
            formation_slots("4-4-2")
        );
        assert!(
            lineup
                .eleven
                .iter()
                .all(|slot| slot.familiarity == Familiarity::Natural)
        );
        assert_eq!(lineup.formation, "4-4-2");
    }

    /// Given the striker "s9" saved in the left-back slot, the centre-back "s2" given a stopper's
    ///       role, and "s3" given a striker's role his centre-back slot doesn't admit
    /// When the lineup is read
    /// Then "s9" is out of position at left-back, "s2" plays as a stopper, and "s3" plays the
    ///      standard role: the role the match will play, not the one stored.
    #[test]
    fn each_slot_carries_the_role_played_and_how_its_player_stands_there() {
        let mut game = game();
        let team = &mut game.teams[0];
        team.starting_xi_ids.swap(1, 9);
        team.player_roles.insert("s2".into(), PlayerRole::Stopper);
        team.player_roles.insert("s3".into(), PlayerRole::Poacher);

        let lineup = tactics_lineup(&game).unwrap();

        assert_eq!(lineup.eleven[1].player_id, "s9");
        assert_eq!(lineup.eleven[1].familiarity, Familiarity::OutOfPosition);
        assert_eq!(lineup.eleven[2].role, PlayerRole::Stopper);
        assert_eq!(lineup.eleven[3].role, PlayerRole::Standard);
    }

    /// Given the centre midfielder "s6" in the slot the manager moved from centre midfield to
    ///       defensive midfield
    /// When the lineup is read
    /// Then that slot is a defensive midfielder's, he stands there as "can play" (same line, not
    ///      his own position), and every other slot is the formation's own.
    #[test]
    fn a_slot_the_manager_moved_within_its_line_shows_its_new_position() {
        let mut game = game();
        let mut moved = formation_slots("4-4-2");
        moved[6] = Position::DefensiveMidfielder;
        game.teams[0].slot_positions = moved;

        let lineup = tactics_lineup(&game).unwrap();

        assert_eq!(lineup.eleven[6].player_id, "s6");
        assert_eq!(lineup.eleven[6].position, Position::DefensiveMidfielder);
        assert_eq!(lineup.eleven[6].familiarity, Familiarity::CanPlay);
        let mut expected = formation_slots("4-4-2");
        expected[6] = Position::DefensiveMidfielder;
        assert_eq!(
            lineup
                .eleven
                .iter()
                .map(|slot| slot.position.clone())
                .collect::<Vec<_>>(),
            expected
        );
    }

    /// Given 4-4-2, and the same club with a centre-midfield slot moved to defensive midfield
    /// When the lineup is read
    /// Then each slot lists the positions of its own line (a goalkeeper's only the goalkeeper; a
    ///      midfield slot every midfield position, defensive midfield included), the list the same
    ///      whether the slot is moved or not, and no slot offers another line's position.
    #[test]
    fn each_slot_lists_the_positions_of_its_own_line() {
        // The line's granular positions: the legacy bucket (`Midfielder`) is not one a slot can take.
        let midfield: Vec<Position> = Position::ALL
            .iter()
            .filter(|position| {
                position.to_group_position() == Position::CentralMidfielder.to_group_position()
                    && **position != Position::Midfielder
            })
            .cloned()
            .collect();
        let mut moved_game = game();
        let mut moved = formation_slots("4-4-2");
        moved[6] = Position::DefensiveMidfielder;
        moved_game.teams[0].slot_positions = moved;

        for game in [game(), moved_game] {
            let lineup = tactics_lineup(&game).unwrap();

            assert_eq!(lineup.eleven[0].can_become, vec![Position::Goalkeeper]);
            assert_eq!(lineup.eleven[6].can_become, midfield);
            assert!(midfield.contains(&Position::DefensiveMidfielder));
            assert!(!lineup.eleven[1].can_become.contains(&Position::Striker));
            assert!(lineup.eleven[1].can_become.contains(&Position::LeftBack));
        }
    }

    /// Given a club of nine players in 4-4-2, the vacant tenth slot moved off striker to left winger
    /// When the lineup is read
    /// Then the eleven holds the nine, and the slot positions are all eleven, the vacant slot at
    ///      left winger and the last still the formation's striker.
    #[test]
    fn a_vacant_slot_the_manager_moved_still_shows_its_new_position() {
        let mut game = game();
        game.players
            .retain(|player| (0..9).any(|n| player.id == format!("s{n}")));
        game.teams[0].starting_xi_ids.truncate(9);
        let mut moved = formation_slots("4-4-2");
        moved[9] = Position::LeftWinger;
        game.teams[0].slot_positions = moved.clone();

        let lineup = tactics_lineup(&game).unwrap();

        assert_eq!(lineup.eleven.len(), 9);
        assert_eq!(lineup.slot_positions, moved);
    }

    /// Given a club whose eleven fills 4-4-2, with no slot moved
    /// When the lineup is read
    /// Then the slot positions are the formation's own, one per slot.
    #[test]
    fn the_slot_positions_are_the_formations_own_when_nothing_moved() {
        let lineup = tactics_lineup(&game()).unwrap();

        assert_eq!(lineup.slot_positions, formation_slots("4-4-2"));
    }

    /// Given a club with no saved eleven (a new career, or the page harness's world)
    /// When its lineup is read
    /// Then it holds the eleven the match picks for it: eleven different players.
    #[test]
    fn with_no_saved_eleven_the_lineup_is_the_one_the_match_picks() {
        let mut game = game();
        game.teams[0].starting_xi_ids.clear();

        let lineup = tactics_lineup(&game).unwrap();

        let picked: HashSet<&str> = ids(&lineup).into_iter().collect();
        assert_eq!(lineup.eleven.len(), 11);
        assert_eq!(picked.len(), 11);
    }

    fn injure(game: &mut Game, id: &str) {
        let player = game.players.iter_mut().find(|p| p.id == id).unwrap();
        player.injury = Some(Injury {
            name: "Knock".into(),
            days_remaining: 7,
        });
    }

    /// The club's side in each of the cases the match's own selection handles differently.
    fn side_cases() -> Vec<(&'static str, Game)> {
        let mut no_saved = game();
        no_saved.teams[0].starting_xi_ids.clear();
        let mut injured = game();
        injure(&mut injured, "s4");
        // Fewer than eleven fit players: the match tops the side up from the treatment room.
        let mut short = game();
        for id in ["s1", "s2", "s3", "s5", "s6", "s7", "b0", "b1", "b2", "b4"] {
            injure(&mut short, id);
        }
        // Both keepers out: someone else has to go in goal.
        let mut no_keeper = game();
        injure(&mut no_keeper, "s0");
        injure(&mut no_keeper, "b3");
        // Too few of the saved eleven left: the match rebuilds a fresh, slot-aligned side.
        let mut few_saved = game();
        few_saved.teams[0].starting_xi_ids.truncate(7);
        vec![
            ("saved eleven", game()),
            ("no saved eleven", no_saved),
            ("an injured starter", injured),
            ("a squad too short to field eleven fit players", short),
            ("no fit keeper", no_keeper),
            ("fewer than eight saved", few_saved),
        ]
    }

    /// Given a club's side in each case the match's selection handles differently (its eleven
    ///       saved or not, an injured starter, too few fit players, no fit keeper, too few saved)
    /// When its lineup is read, and its next match's side is built
    /// Then the eleven and the bench are the same players in the same order: the screen shows
    ///      the side that will play.
    #[test]
    fn the_lineup_is_the_side_the_match_fields() {
        for (case, game) in side_cases() {
            let lineup = tactics_lineup(&game).unwrap();
            let (side, bench) = crate::turn::squad::build_team_with_bench(&game, CLUB);

            let fielded: Vec<&str> = side.players.iter().map(|p| p.id.as_str()).collect();
            let benched: Vec<&str> = bench.iter().map(|p| p.id.as_str()).collect();
            assert_eq!(ids(&lineup), fielded, "{case}");
            assert_eq!(
                lineup
                    .substitutes
                    .iter()
                    .map(String::as_str)
                    .collect::<Vec<_>>(),
                benched,
                "{case}"
            );
        }
    }

    /// Given an injured striker saved in the eleven, and five fit players on the bench
    /// When the lineup is read
    /// Then he is not in it (the match puts a fit player in his slot) and he waits among the
    ///      reserves; the eleven and the bench hold every fit player.
    #[test]
    fn an_injured_starter_waits_among_the_reserves() {
        let mut game = game();
        game.teams[0].starting_xi_ids[10] = "hurt".into();

        let lineup = tactics_lineup(&game).unwrap();

        assert!(!ids(&lineup).contains(&"hurt"));
        assert_eq!(lineup.reserves, vec!["hurt".to_string()]);
        assert_eq!(lineup.eleven.len() + lineup.substitutes.len(), 16);
    }

    /// Given a manager without a club
    /// When the lineup is read
    /// Then it is refused with the no-team key.
    #[test]
    fn a_manager_without_a_club_has_no_lineup() {
        let mut game = game();
        game.manager.team_id = None;

        assert_eq!(tactics_lineup(&game), Err(NO_TEAM_ERROR.to_string()));
    }
}
