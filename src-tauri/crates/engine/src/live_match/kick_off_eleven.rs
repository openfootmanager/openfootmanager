//! The eleven a host fields while the match waits at kick-off, set as a whole.

use std::collections::HashSet;

use super::{LiveMatchState, MatchPhase};
use crate::types::{Position, Side};

/// One player of an eleven the host fields: entry `i` of the eleven plays formation slot `i`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldedPlayer {
    pub player_id: String,
    /// The line he plays in, his slot's.
    pub line: Position,
    /// Whether he is a goalkeeper by trade, which the line he is fielded in does not say.
    pub is_a_goalkeeper: bool,
}

impl LiveMatchState {
    /// Field `eleven` for `side` before kick-off, in its order; whoever is left out goes to the
    /// bench. Every player named has to be in the match already, each once, and as many as start
    /// now; otherwise, and once the match has kicked off, it is refused and nothing changes.
    /// Roles and familiarities are the host's to set again: it knows the slots.
    pub fn field_before_kick_off(
        &mut self,
        side: Side,
        eleven: &[FieldedPlayer],
    ) -> Result<(), String> {
        self.refuse_to_field(side, eleven)?;
        let (team, bench) = match side {
            Side::Home => (&mut self.home, &mut self.home_bench),
            Side::Away => (&mut self.away, &mut self.away_bench),
        };
        let mut left_out = std::mem::take(bench);
        left_out.append(&mut team.players);
        for fielded in eleven {
            let Some(index) = left_out.iter().position(|p| p.id == fielded.player_id) else {
                continue;
            };
            let mut player = left_out.remove(index);
            player.position = fielded.line;
            if fielded.is_a_goalkeeper && fielded.line != Position::Goalkeeper {
                self.goalkeepers_in_the_outfield.insert(player.id.clone());
            } else {
                self.goalkeepers_in_the_outfield.remove(&player.id);
            }
            self.player_conditions
                .insert(player.id.clone(), f64::from(player.condition));
            team.players.push(player);
        }
        *bench = left_out;
        self.clear_formation_slots(side);
        Ok(())
    }

    fn refuse_to_field(&self, side: Side, eleven: &[FieldedPlayer]) -> Result<(), String> {
        if self.phase != MatchPhase::PreKickOff {
            return Err("be.error.liveMatch.preMatchSwapTooLate".into());
        }
        if eleven.len() != self.team_ref(side).players.len() {
            return Err("be.error.startingXiWrongSize".into());
        }
        let in_the_match: HashSet<&str> = self.squad(side).map(|p| p.id.as_str()).collect();
        let mut named = HashSet::new();
        for fielded in eleven {
            if !in_the_match.contains(fielded.player_id.as_str()) {
                return Err("be.error.startingXiPlayerNotEligible".into());
            }
            if !named.insert(fielded.player_id.as_str()) {
                return Err("be.error.startingXiDuplicatePlayer".into());
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use rand::SeedableRng;
    use rand::rngs::StdRng;

    use super::FieldedPlayer;
    use crate::live_match::LiveMatchState;
    use crate::test_support::{full_side, keeper_match_config, player};
    use crate::types::{Position, Side};

    /// A 4-4-2 on each side; the home bench has a goalkeeper and a defender.
    fn waiting() -> LiveMatchState {
        LiveMatchState::new(
            full_side("h"),
            full_side("a"),
            keeper_match_config(),
            vec![
                player("h_sub_gk", Position::Goalkeeper),
                player("h_sub_def", Position::Defender),
            ],
            vec![],
            false,
        )
    }

    /// The home eleven as it stands, to field again with a change.
    fn as_it_stands(state: &LiveMatchState) -> Vec<FieldedPlayer> {
        let players = &state.team(Side::Home).players;
        players
            .iter()
            .map(|player| FieldedPlayer {
                player_id: player.id.clone(),
                line: player.position,
                is_a_goalkeeper: player.position == Position::Goalkeeper,
            })
            .collect()
    }

    fn lineup(state: &LiveMatchState) -> Vec<(String, Position)> {
        let team = &state.team(Side::Home).players;
        team.iter()
            .map(|player| (player.id.clone(), player.position))
            .collect()
    }

    fn bench(state: &LiveMatchState) -> Vec<String> {
        let bench = state.bench(Side::Home);
        bench.iter().map(|player| player.id.clone()).collect()
    }

    /// Given a match waiting at kick-off,
    /// When an eleven is fielded with two starters in each other's place and the reserve
    ///      goalkeeper up front,
    /// Then each plays where he is named, in that line, the striker left out is on the bench, and
    ///      the match still knows the goalkeeper up front as one.
    #[test]
    fn an_eleven_is_fielded_in_the_order_it_is_given() {
        let mut state = waiting();
        let mut eleven = as_it_stands(&state);
        eleven[1].player_id = "h_mid0".into();
        eleven[5].player_id = "h_def0".into();
        eleven[10].player_id = "h_sub_gk".into();
        eleven[10].is_a_goalkeeper = true;

        state.field_before_kick_off(Side::Home, &eleven).unwrap();

        let fielded = lineup(&state);
        assert_eq!(fielded.len(), 11);
        assert_eq!(fielded[1], ("h_mid0".to_string(), Position::Defender));
        assert_eq!(fielded[5], ("h_def0".to_string(), Position::Midfielder));
        assert_eq!(fielded[10], ("h_sub_gk".to_string(), Position::Forward));
        assert_eq!(bench(&state), ["h_sub_def", "h_fwd1"]);
        assert!(state.goalkeepers_in_the_outfield.contains("h_sub_gk"));
        assert!(state.player_conditions.contains_key("h_sub_gk"));
    }

    /// The home eleven with `change` made to it is refused for `reason`, and the side stays as it was.
    fn assert_refused(change: impl FnOnce(&mut Vec<FieldedPlayer>), reason: &str) {
        let mut state = waiting();
        let before = (lineup(&state), bench(&state));
        let mut eleven = as_it_stands(&state);
        change(&mut eleven);

        let refused = state.field_before_kick_off(Side::Home, &eleven).err();

        assert_eq!(refused.as_deref(), Some(reason));
        assert_eq!((lineup(&state), bench(&state)), before);
    }

    /// Given a match waiting at kick-off,
    /// When an eleven is fielded that names a player of the other side,
    /// Then it is refused and nothing changes.
    #[test]
    fn an_eleven_with_somebody_who_is_not_in_the_side_is_refused() {
        assert_refused(
            |eleven| eleven[3].player_id = "a_def0".into(),
            "be.error.startingXiPlayerNotEligible",
        );
    }

    /// Given a match waiting at kick-off,
    /// When an eleven is fielded that names a player twice,
    /// Then it is refused and nothing changes.
    #[test]
    fn an_eleven_that_names_a_player_twice_is_refused() {
        assert_refused(
            |eleven| eleven[3].player_id = "h_def0".into(),
            "be.error.startingXiDuplicatePlayer",
        );
    }

    /// Given a match waiting at kick-off with eleven on the side,
    /// When ten are fielded,
    /// Then it is refused and nothing changes.
    #[test]
    fn an_eleven_of_ten_is_refused() {
        assert_refused(|eleven| eleven.truncate(10), "be.error.startingXiWrongSize");
    }

    /// Given a match that has kicked off,
    /// When an eleven is fielded,
    /// Then it is refused as too late, and the side stays as it was.
    #[test]
    fn no_eleven_is_fielded_after_kick_off() {
        let mut state = waiting();
        state.step_minute(&mut StdRng::seed_from_u64(1)).unwrap();
        let before = lineup(&state);
        let mut eleven = as_it_stands(&state);
        eleven[10].player_id = "h_sub_def".into();

        let refused = state.field_before_kick_off(Side::Home, &eleven).err();

        assert_eq!(
            refused.as_deref(),
            Some("be.error.liveMatch.preMatchSwapTooLate")
        );
        assert_eq!(lineup(&state), before);
    }
}
