//! Results of the live match and press conference tools.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::time::Outcome;
use crate::tool_results;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiveMatchStarted {
    /// "<competition>/<fixture>" for an exact fixture, otherwise "Index <n>".
    pub fixture: String,
    pub mode: String,
    pub minute: u8,
    pub home_score: u8,
    pub away_score: u8,
}

impl fmt::Display for LiveMatchStarted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "## Live Match Started\n\n**Fixture**: {}\n**Mode**: {}\n**Minute**: {}\n**Score**: {} - {}\n\nUse `match_step` to advance, `match_command` to issue tactical commands, and `match_finish` to end.",
            self.fixture, self.mode, self.minute, self.home_score, self.away_score
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MatchEventLine {
    pub minute: u8,
    /// "Home" or "Away".
    pub side: String,
    pub event: String,
    pub player_id: Option<String>,
}

impl fmt::Display for MatchEventLine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // No player ends the match, so this one says why it is over instead of naming one.
        if self.event == "MatchAbandoned" {
            return write!(
                f,
                "{}': Match abandoned: {} had fewer than seven players left on the pitch",
                self.minute, self.side
            );
        }
        write!(
            f,
            "{}': {} {} ({})",
            self.minute,
            self.side,
            self.event,
            self.player_id.as_deref().unwrap_or("?")
        )
    }
}

/// A player who has left the pitch and whom nobody has replaced.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerOff {
    /// "Home" or "Away".
    pub side: String,
    pub player_id: String,
    pub name: String,
    /// "sent off" or "injured". Only an injured player can be replaced.
    pub reason: String,
}

impl fmt::Display for PlayerOff {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "- {}: {} [{}], {}",
            self.side, self.name, self.player_id, self.reason
        )
    }
}

/// A player the agent can name in a command.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerChoice {
    pub player_id: String,
    pub name: String,
    pub position: String,
}

/// The players the agent's own side has lost, and what it can do about it before the match goes
/// on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayersLost {
    pub lost: Vec<PlayerOff>,
    /// The agent's side, as a command names it: "Home" or "Away".
    pub side: String,
    /// Nobody is in goal, so the match does not go on until somebody is.
    pub needs_keeper: bool,
    /// The other side has a penalty waiting, and takes it against whoever goes in goal.
    #[serde(default)]
    pub faces_penalty: bool,
    pub on_the_pitch: usize,
    /// The bench players a substitution would bring on now.
    pub can_come_on: Vec<PlayerChoice>,
    /// The players on the pitch who can be put in goal. Empty with a goalkeeper on.
    pub can_go_in_goal: Vec<PlayerChoice>,
}

fn choices(players: &[PlayerChoice]) -> String {
    let named: Vec<String> = players
        .iter()
        .map(|player| {
            format!(
                "{} [{}] ({})",
                player.name, player.player_id, player.position
            )
        })
        .collect();
    named.join(", ")
}

impl fmt::Display for PlayersLost {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "### Your Side Has Lost Players")?;
        for player in &self.lost {
            writeln!(f, "{player}")?;
        }
        if self.needs_keeper {
            writeln!(
                f,
                "\nNobody is in your goal. `match_step` is refused until somebody is."
            )?;
            if self.faces_penalty {
                writeln!(
                    f,
                    "The other side has a penalty to take. Whoever goes in goal faces it in the next minute."
                )?;
            }
        } else {
            writeln!(
                f,
                "\n`match_step` plays on with your {} players.",
                self.on_the_pitch
            )?;
        }
        if !self.can_go_in_goal.is_empty() {
            writeln!(
                f,
                "- Put an outfield player in goal: `match_command` `{{\"PutInGoal\":{{\"side\":\"{}\",\"player_id\":\"<id>\"}}}}` with one of: {}",
                self.side,
                choices(&self.can_go_in_goal)
            )?;
        }
        if self.can_come_on.is_empty() {
            return write!(f, "- No substitution can be made.");
        }
        write!(
            f,
            "- Make a substitution: `match_command` `{{\"Substitute\":{{\"side\":\"{}\",\"player_off_id\":\"<id>\",\"player_on_id\":\"<id>\"}}}}`. An injured player can be taken off this way, a player sent off cannot. Can come on: {}",
            self.side,
            choices(&self.can_come_on)
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MatchAdvanced {
    pub minute: u8,
    pub phase: String,
    pub home_score: u8,
    pub away_score: u8,
    pub events: Vec<MatchEventLine>,
    /// Set when the step ended early because the agent's own side lost players.
    #[serde(default)]
    pub stopped_for: Option<PlayersLost>,
}

impl fmt::Display for MatchAdvanced {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "## Match Advanced\n\n**Minute**: {}\n**Phase**: {}\n**Score**: {} - {}\n\n### Events\n",
            self.minute, self.phase, self.home_score, self.away_score
        )?;
        if self.events.is_empty() {
            write!(f, "No events occurred.")?;
        }
        let lines: Vec<String> = self.events.iter().map(ToString::to_string).collect();
        write!(f, "{}", lines.join("\n"))?;
        match &self.stopped_for {
            Some(lost) => write!(f, "\n\n{lost}"),
            None => Ok(()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandApplied {
    pub minute: u8,
    pub home_score: u8,
    pub away_score: u8,
}

impl fmt::Display for CommandApplied {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "## Command Applied\n\n**Minute**: {}\n**Score**: {} - {}",
            self.minute, self.home_score, self.away_score
        )
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MatchSnapshot {
    pub minute: u8,
    pub home_score: u8,
    pub away_score: u8,
    pub phase: String,
    /// Shares of possession, 0.0 to 1.0.
    pub home_possession: f64,
    pub away_possession: f64,
    /// The agent's own side's order during a shootout. The opponent's is never shown.
    #[serde(default)]
    pub shootout_order: Option<ShootoutOrder>,
    /// Both sides' players who have left the pitch and have not been replaced.
    #[serde(default)]
    pub off_the_pitch: Vec<PlayerOff>,
    /// Set while nobody is in the agent's own goal and the match waits for somebody.
    #[serde(default)]
    pub empty_goal: Option<PlayersLost>,
}

impl fmt::Display for MatchSnapshot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "## Match Snapshot\n\n**Minute**: {}\n**Score**: {} - {}\n**Phase**: {}\n**Possession**: Home {:.0}% / Away {:.0}%",
            self.minute,
            self.home_score,
            self.away_score,
            self.phase,
            self.home_possession * 100.0,
            self.away_possession * 100.0,
        )?;
        if !self.off_the_pitch.is_empty() {
            write!(f, "\n\n### Off The Pitch")?;
            for player in &self.off_the_pitch {
                write!(f, "\n{player}")?;
            }
        }
        if let Some(lost) = &self.empty_goal {
            write!(f, "\n\n{lost}")?;
        }
        match &self.shootout_order {
            Some(order) => write!(f, "\n\n{order}"),
            None => Ok(()),
        }
    }
}

/// A side's shootout order: everyone eligible, in the order they kick. Only the first `kickers`
/// kick; the rest sit out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShootoutOrder {
    pub players: Vec<ShootoutKicker>,
    pub kickers: u8,
    /// Whether the order can still be changed: no kick has been taken yet.
    #[serde(default)]
    pub changeable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShootoutKicker {
    pub player_id: String,
    pub name: String,
}

impl fmt::Display for ShootoutOrder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "### Your Shootout Order")?;
        for (place, kicker) in self.players.iter().enumerate() {
            let sits_out = if place >= usize::from(self.kickers) {
                " (sits out)"
            } else {
                ""
            };
            writeln!(
                f,
                "{}. {} [{}]{sits_out}",
                place + 1,
                kicker.name,
                kicker.player_id
            )?;
        }
        if self.changeable {
            write!(
                f,
                "Change it with match_set_shootout_order before the first kick."
            )?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoundScore {
    pub home_team: String,
    pub home_goals: u8,
    pub away_goals: u8,
    pub away_team: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MatchFinished {
    pub date: String,
    /// What the match came to for the user's club, a shootout deciding a level tie. None for a
    /// match between two other clubs.
    #[serde(default)]
    pub your_outcome: Option<Outcome>,
    /// The rest of the round's results, when the round was summarised.
    pub round_results: Option<Vec<RoundScore>>,
}

impl fmt::Display for MatchFinished {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "## Match Finished\n\n**Date**: {}", self.date)?;
        if let Some(outcome) = self.your_outcome {
            write!(f, "\n\nYour team {} the match.", outcome.verb())?;
        }
        if let Some(results) = &self.round_results {
            let lines: Vec<String> = results
                .iter()
                .map(|r| {
                    format!(
                        "- {} {} - {} {}",
                        r.home_team, r.home_goals, r.away_goals, r.away_team
                    )
                })
                .collect();
            write!(f, "\n\n### Round Results\n{}", lines.join("\n"))?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MoraleChange {
    pub player_id: String,
    pub delta: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TeamTalkApplied {
    pub tone: String,
    pub context: String,
    pub reactions: Vec<MoraleChange>,
}

impl fmt::Display for TeamTalkApplied {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "## Team Talk Applied\n\n**Tone**: {}\n**Context**: {}\n\n### Player Reactions\n",
            self.tone, self.context
        )?;
        if self.reactions.is_empty() {
            return write!(f, "No morale changes.");
        }
        let lines: Vec<String> = self
            .reactions
            .iter()
            .map(|r| {
                let emoji = match r.delta {
                    d if d > 0 => "📈",
                    d if d < 0 => "📉",
                    _ => "➡️",
                };
                format!("- {} {}: morale {:+}", emoji, r.player_id, r.delta)
            })
            .collect();
        write!(f, "{}", lines.join("\n"))
    }
}

/// What a press conference did, once applied: the squad morale it moved and the match it was about.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PressConferenceComplete {
    pub squad_morale_delta: i16,
    /// How many of the user's players actually ended the conference on a different morale, and
    /// how many there were. Both effects clamp, so the delta alone says nothing about movement.
    pub squad_players_moved: usize,
    pub squad_size: usize,
    pub home_team_name: String,
    pub away_team_name: String,
    pub home_score: u8,
    pub away_score: u8,
}

/// The movement count is not decoration: a squad already on 100 absorbs a "+3" entirely, and a
/// `deflect` on a player question moves one player while leaving the squad delta at zero.
impl fmt::Display for PressConferenceComplete {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let emoji = match (self.squad_players_moved, self.squad_morale_delta) {
            (0, _) => "➡️",
            (_, delta) if delta > 0 => "📈",
            (_, delta) if delta < 0 => "📉",
            _ => "➡️",
        };
        write!(
            f,
            "## Press Conference Complete\n\n{} Squad morale {:+}: {} of {} players moved\n**Match**: {} {} - {} {}",
            emoji,
            self.squad_morale_delta,
            self.squad_players_moved,
            self.squad_size,
            self.home_team_name,
            self.home_score,
            self.away_score,
            self.away_team_name
        )
    }
}

tool_results!(
    LiveMatchStarted,
    MatchAdvanced,
    CommandApplied,
    MatchSnapshot,
    MatchFinished,
    TeamTalkApplied,
    PressConferenceComplete,
);

#[cfg(test)]
mod match_finished_tests {
    use super::MatchFinished;
    use crate::time::Outcome;

    fn answer(your_outcome: Option<Outcome>) -> String {
        MatchFinished {
            date: "15 June 2025".to_string(),
            your_outcome,
            round_results: None,
        }
        .to_string()
    }

    /// Given a finished match of the user's club
    /// When an agent reads the answer
    /// Then it says what the match came to for the club
    #[test]
    fn the_answer_says_what_the_match_came_to_for_the_club() {
        assert_eq!(
            answer(Some(Outcome::Won)),
            "## Match Finished\n\n**Date**: 15 June 2025\n\nYour team won the match."
        );
    }

    /// Given a finished match watched between two other clubs
    /// When an agent reads the answer
    /// Then it claims no outcome
    #[test]
    fn the_answer_claims_nothing_for_a_match_of_two_other_clubs() {
        assert_eq!(answer(None), "## Match Finished\n\n**Date**: 15 June 2025");
    }
}

#[cfg(test)]
mod match_event_line_tests {
    use super::MatchEventLine;

    /// Given the event that ends a match the away side was too short to finish,
    /// When an agent reads it,
    /// Then it says the match was abandoned, and because of which side.
    #[test]
    fn an_abandoned_match_says_which_side_fell_short() {
        let line = MatchEventLine {
            minute: 63,
            side: "Away".to_string(),
            event: "MatchAbandoned".to_string(),
            player_id: None,
        };

        assert_eq!(
            line.to_string(),
            "63': Match abandoned: Away had fewer than seven players left on the pitch"
        );
    }
}

#[cfg(test)]
mod players_lost_tests {
    use super::{MatchAdvanced, MatchSnapshot, PlayerChoice, PlayerOff, PlayersLost};

    fn off(side: &str, name: &str, reason: &str) -> PlayerOff {
        PlayerOff {
            side: side.to_string(),
            player_id: format!("{name}-id"),
            name: name.to_string(),
            reason: reason.to_string(),
        }
    }

    fn choice(name: &str, position: &str) -> PlayerChoice {
        PlayerChoice {
            player_id: format!("{name}-id"),
            name: name.to_string(),
            position: position.to_string(),
        }
    }

    fn advanced(stopped_for: Option<PlayersLost>) -> String {
        MatchAdvanced {
            minute: 31,
            phase: "FirstHalf".to_string(),
            home_score: 0,
            away_score: 0,
            events: Vec::new(),
            stopped_for,
        }
        .to_string()
    }

    /// What the agent at home can do with its goalkeeper sent off, for a penalty or not.
    fn empty_goal(faces_penalty: bool) -> PlayersLost {
        PlayersLost {
            lost: vec![off("Home", "Ana", "sent off")],
            side: "Home".to_string(),
            needs_keeper: true,
            faces_penalty,
            on_the_pitch: 10,
            can_come_on: vec![choice("Bo", "Goalkeeper")],
            can_go_in_goal: vec![choice("Cy", "Defender")],
        }
    }

    /// Given a step that ended because the agent's goalkeeper was sent off,
    /// When the agent reads it,
    /// Then it says the match waits, and names who can go in goal and who can come on, each with
    /// the command that does it.
    #[test]
    fn a_step_that_left_an_empty_goal_says_how_to_fill_it() {
        let text = advanced(Some(empty_goal(false)));

        assert!(text.contains("- Home: Ana [Ana-id], sent off"), "{text}");
        assert!(text.contains("`match_step` is refused until"), "{text}");
        assert!(
            text.contains(r#"{"PutInGoal":{"side":"Home","player_id":"<id>"}}"#),
            "{text}"
        );
        assert!(text.contains("Cy [Cy-id] (Defender)"), "{text}");
        assert!(text.contains("Bo [Bo-id] (Goalkeeper)"), "{text}");
    }

    /// Given a goalkeeper sent off for a penalty, and one sent off for another foul,
    /// When the agent reads the step that ended with it,
    /// Then only the first says that whoever goes in goal faces a penalty.
    #[test]
    fn an_empty_goal_says_when_a_penalty_is_waiting() {
        let (penalty, none) = (
            advanced(Some(empty_goal(true))),
            advanced(Some(empty_goal(false))),
        );

        assert!(
            penalty.contains("Whoever goes in goal faces it in the next minute"),
            "{penalty}"
        );
        assert!(!none.contains("penalty"), "{none}");
    }

    /// Given a step that ended because an outfielder was injured with no substitution left,
    /// When the agent reads it,
    /// Then it says the next step plays on, with how many, and offers neither command.
    #[test]
    fn a_step_that_cost_an_outfielder_says_the_match_can_go_on() {
        let text = advanced(Some(PlayersLost {
            lost: vec![off("Away", "Ana", "injured")],
            side: "Away".to_string(),
            needs_keeper: false,
            faces_penalty: false,
            on_the_pitch: 10,
            can_come_on: Vec::new(),
            can_go_in_goal: Vec::new(),
        }));

        assert!(text.contains("plays on with your 10 players"), "{text}");
        assert!(text.contains("No substitution can be made"), "{text}");
        assert!(!text.contains("PutInGoal"), "{text}");
        assert!(!text.contains("\"Substitute\""), "{text}");
    }

    /// Given a step in which the agent's side lost nobody, when the agent reads it, then it says
    /// nothing about lost players.
    #[test]
    fn an_ordinary_step_says_nothing_about_lost_players() {
        let text = advanced(None);

        assert!(text.contains("No events occurred."), "{text}");
        assert!(!text.contains("Lost Players"), "{text}");
    }

    /// Given a match with a player of each side off the pitch,
    /// When an agent reads the snapshot,
    /// Then both are listed with their side and the reason.
    #[test]
    fn a_snapshot_says_who_is_off_the_pitch_and_why() {
        let text = MatchSnapshot {
            minute: 31,
            home_score: 0,
            away_score: 0,
            phase: "FirstHalf".to_string(),
            home_possession: 0.5,
            away_possession: 0.5,
            shootout_order: None,
            off_the_pitch: vec![off("Home", "Ana", "sent off"), off("Away", "Bo", "injured")],
            empty_goal: None,
        }
        .to_string();

        assert!(
            text.contains(
                "### Off The Pitch\n- Home: Ana [Ana-id], sent off\n- Away: Bo [Bo-id], injured"
            ),
            "{text}"
        );
    }
}

#[cfg(test)]
mod shootout_order_tests {
    use super::{MatchSnapshot, ShootoutKicker, ShootoutOrder};

    fn snapshot(shootout_order: Option<ShootoutOrder>) -> MatchSnapshot {
        MatchSnapshot {
            minute: 120,
            home_score: 1,
            away_score: 1,
            phase: "PenaltyShootout".to_string(),
            home_possession: 0.5,
            away_possession: 0.5,
            shootout_order,
            off_the_pitch: Vec::new(),
            empty_goal: None,
        }
    }

    /// Given a match snapshot during a shootout and one outside it,
    /// When an agent reads each,
    /// Then the first shows the score and the agent's order, and the second shows the score
    /// with no order section.
    #[test]
    fn a_snapshot_shows_the_shootout_order_only_when_there_is_one() {
        let order = ShootoutOrder {
            players: vec![kicker("p1", "Ana")],
            kickers: 1,
            changeable: true,
        };
        let during = snapshot(Some(order)).to_string();
        assert!(during.contains("**Score**: 1 - 1"), "{during}");
        assert!(
            during.contains("### Your Shootout Order\n1. Ana [p1]\n"),
            "{during}"
        );
        let outside = snapshot(None).to_string();
        assert!(outside.contains("**Score**: 1 - 1"), "{outside}");
        assert!(!outside.contains("Shootout Order"), "{outside}");
    }

    fn kicker(player_id: &str, name: &str) -> ShootoutKicker {
        ShootoutKicker {
            player_id: player_id.to_string(),
            name: name.to_string(),
        }
    }

    /// Given an order of three players of whom two kick,
    /// When an agent reads it,
    /// Then the first two are listed to kick and the third is shown sitting out.
    #[test]
    fn the_players_past_the_kicker_count_are_shown_sitting_out() {
        let order = ShootoutOrder {
            players: vec![kicker("p1", "Ana"), kicker("p2", "Bo"), kicker("p3", "Cy")],
            kickers: 2,
            changeable: true,
        };
        let text = order.to_string();
        assert!(text.contains("1. Ana [p1]\n"), "{text}");
        assert!(text.contains("2. Bo [p2]\n"), "{text}");
        assert!(text.contains("3. Cy [p3] (sits out)\n"), "{text}");
    }

    /// Given an agent's order before the first kick and after it,
    /// When the agent reads each,
    /// Then only the first says it can be changed, since the engine refuses a change once a kick
    /// has been taken.
    #[test]
    fn the_order_says_it_can_be_changed_only_before_the_first_kick() {
        let order = |changeable| ShootoutOrder {
            players: vec![kicker("p1", "Ana")],
            kickers: 1,
            changeable,
        };
        assert!(order(true).to_string().contains("match_set_shootout_order"));
        let after = order(false).to_string();
        assert!(!after.contains("match_set_shootout_order"), "{after}");
        assert!(after.contains("1. Ana [p1]"), "{after}");
    }
}
