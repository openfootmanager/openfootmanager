use rand::Rng;

use crate::event::{DangerBand, FoulSeverity, GoalContext, SaveQuality};
use crate::shared::{
    PlayStylePhase, PlayerSnap, condition_factor, forward_press_factor, home_mod,
    play_style_modifier, role_fatigue, tactics_pressing_fatigue, tactics_pressing_press,
};
use crate::types::{PlayerData, Position, Side, TeamData};

/// The ground each missing player adds to what the rest of a side must cover when it defends.
const SHORT_HANDED_COST: f64 = 0.7;

use super::{LiveMatchState, SetPieceTakers};

// ---------------------------------------------------------------------------
// Stamina system
// ---------------------------------------------------------------------------

impl LiveMatchState {
    pub(super) fn deplete_stamina_tick(&mut self) {
        let base_rate = self.config.fatigue_per_minute;
        // Aggressive pressing tires a side faster; neutral (Medium) is ×1.0.
        let home_rate = base_rate * tactics_pressing_fatigue(&self.home.tactics);
        let away_rate = base_rate * tactics_pressing_fatigue(&self.away.tactics);
        // Iterate over all on-pitch players, each with their team's fatigue rate.
        let players = self
            .home
            .players
            .iter()
            .map(|p| (p, home_rate))
            .chain(self.away.players.iter().map(|p| (p, away_rate)));
        for (p, fatigue_rate) in players {
            if self.sent_off.contains(&p.id) {
                continue;
            }
            let stamina_factor = p.stamina as f64 / 100.0;
            let fitness_factor = p.fitness as f64 / 100.0;
            // Higher stamina → less depletion; higher fitness → less depletion.
            // Fitness scales the base depletion more aggressively (unfit players tire much faster).
            let depletion = fatigue_rate
                * role_fatigue(p.role, p.position)
                * (1.0 - stamina_factor * 0.5)
                * (1.3 - fitness_factor * 0.6);
            if let Some(cond) = self.player_conditions.get_mut(&p.id) {
                *cond = (*cond - depletion).max(5.0);
            }
        }
    }

    /// Adjust a skill value based on the player's current in-match condition.
    pub(super) fn condition_adjusted_skill(&self, player: &PlayerSnap, base_skill: f64) -> f64 {
        let condition = self
            .player_conditions
            .get(&player.id)
            .copied()
            .unwrap_or(50.0);
        // Out of position, he plays like a weaker player (`PlayerData::line_familiarity`), and a
        // happier one like a stronger (`PlayerData::morale_factor`): one factor for both.
        base_skill
            * condition_factor(condition)
            * crate::shared::rating_factor(player.familiarity, player.morale_factor)
    }

    // -----------------------------------------------------------------------
    // Player selection helpers
    // -----------------------------------------------------------------------

    pub(super) fn snap_player<R: Rng>(
        &self,
        side: Side,
        preferred: Position,
        rng: &mut R,
    ) -> PlayerSnap {
        let team = self.team_ref(side);
        crate::shared::snap_from_squad(&team.players, &self.sent_off, preferred, rng)
            .unwrap_or_else(PlayerSnap::nobody)
    }

    pub(super) fn snap_player_by_id(&self, player_id: &str, side: Side) -> PlayerSnap {
        let team = self.team_ref(side);
        team.players
            .iter()
            .find(|player| player.id == player_id)
            .or_else(|| team.players.first())
            .map(PlayerSnap::from)
            .unwrap_or_else(PlayerSnap::nobody)
    }

    /// Who stands in goal for `side` right now: its goalkeeper, or with none left on the pitch
    /// the first player who is, who keeps his own attributes but plays out of position.
    pub(super) fn goalkeeper_in_goal(&self, side: Side) -> Option<&PlayerData> {
        self.keeper_on_the_pitch(side).or_else(|| {
            self.team_ref(side)
                .players
                .iter()
                .find(|p| !self.sent_off.contains(&p.id))
        })
    }

    pub(super) fn pick_goalkeeper(&self, side: Side) -> PlayerSnap {
        match self.goalkeeper_in_goal(side) {
            Some(keeper) if keeper.position == Position::Goalkeeper => PlayerSnap::from(keeper),
            Some(outfielder) => PlayerSnap::playing_in(outfielder, Position::Goalkeeper),
            // Everyone is sent off, or there is nobody at all. `create_live_match`
            // refuses a side with no players, so the latter should not reach here —
            // but a blank name in an event is a bug worth reporting, and indexing
            // an empty squad is a window that stops responding.
            None => self
                .team_ref(side)
                .players
                .first()
                .map(|p| PlayerSnap::playing_in(p, Position::Goalkeeper))
                .unwrap_or_else(PlayerSnap::nobody),
        }
    }

    // -----------------------------------------------------------------------
    // Rating helpers
    // -----------------------------------------------------------------------

    pub(super) fn effective_midfield(&self, side: Side) -> f64 {
        let base = self.team_ref(side).midfield_rating_on_the_pitch(
            &|id| !self.is_on_the_pitch(side, id),
            self.midfield_slots(side),
        );
        let modifier = play_style_modifier(
            self.team_ref(side).play_style,
            PlayStylePhase::Midfield,
            true,
        );
        base * modifier * home_mod(side, &self.config)
    }

    pub(super) fn effective_press(&self, pressing_side: Side) -> f64 {
        let team = self.team_ref(pressing_side);
        let base = team.line_strength(
            Position::Midfielder,
            |p| ((p.stamina as u16 + p.tackling as u16 + p.pace as u16) / 3) as u8,
            &|id| !self.is_on_the_pitch(pressing_side, id),
            self.midfield_slots(pressing_side),
        );
        let modifier = play_style_modifier(team.play_style, PlayStylePhase::Press, true);
        let forwards = team.players.iter().filter(|p| {
            p.position == Position::Forward && self.is_on_the_pitch(pressing_side, &p.id)
        });
        base * modifier
            * forward_press_factor(forwards)
            * self.short_handed_cover(pressing_side)
            * tactics_pressing_press(&team.tactics)
            * home_mod(pressing_side, &self.config)
    }

    /// The midfield slots in `side`'s current shape.
    fn midfield_slots(&self, side: Side) -> usize {
        Self::parse_formation(&self.team_ref(side).formation).1
    }

    /// How well a side short of players still covers the ground when it defends: each player it
    /// is missing adds `SHORT_HANDED_COST` to the ground the rest must cover. It weakens the
    /// side's press and tackles and leaves the chances against it cleaner; its attacking is left
    /// alone, as the literature finds a side down to ten concedes far more but scores about as
    /// often (`tests/short_handed_tests.rs`).
    pub(super) fn short_handed_cover(&self, side: Side) -> f64 {
        let missing = self
            .team_ref(side)
            .players
            .iter()
            .filter(|p| !self.is_on_the_pitch(side, &p.id))
            .count();
        1.0 / (1.0 + SHORT_HANDED_COST * missing as f64)
    }

    // -----------------------------------------------------------------------
    // Internal accessors
    // -----------------------------------------------------------------------

    pub(super) fn team_ref(&self, side: Side) -> &TeamData {
        match side {
            Side::Home => &self.home,
            Side::Away => &self.away,
        }
    }

    pub(super) fn team_mut(&mut self, side: Side) -> &mut TeamData {
        match side {
            Side::Home => &mut self.home,
            Side::Away => &mut self.away,
        }
    }

    pub(super) fn set_pieces_ref(&self, side: Side) -> &SetPieceTakers {
        match side {
            Side::Home => &self.home_set_pieces,
            Side::Away => &self.away_set_pieces,
        }
    }

    pub(super) fn set_pieces_mut(&mut self, side: Side) -> &mut SetPieceTakers {
        match side {
            Side::Home => &mut self.home_set_pieces,
            Side::Away => &mut self.away_set_pieces,
        }
    }

    /// Classify a goal about to be scored by `side`, using the CURRENT (pre-increment) score.
    /// This side's goals, then the opponent's.
    pub(crate) fn score_for(&self, side: Side) -> (u8, u8) {
        match side {
            Side::Home => (self.home_score, self.away_score),
            Side::Away => (self.away_score, self.home_score),
        }
    }

    /// Whether `player_id` is on `side`'s pitch: in the side's players and not sent off. A
    /// substituted-off player is no longer in the side's players. The one test for being on the
    /// pitch: a player who has left it leaves an empty slot in their line and their side
    /// short-handed, so any other way of leaving it belongs here.
    pub(super) fn is_on_the_pitch(&self, side: Side, player_id: &str) -> bool {
        !self.sent_off.contains(player_id)
            && self
                .team_ref(side)
                .players
                .iter()
                .any(|player| player.id == player_id)
    }

    /// The goalkeeper this side still has on the pitch: one who has not been
    /// sent off. The one answer to "is anybody in goal", for choosing who
    /// faces a shot, for putting a keeper on, and for the AI deciding it must.
    pub(crate) fn keeper_on_the_pitch(&self, side: Side) -> Option<&PlayerData> {
        self.team_ref(side)
            .players
            .iter()
            .find(|p| p.position == Position::Goalkeeper && !self.sent_off.contains(&p.id))
    }

    pub(super) fn goal_context(&self, side: Side) -> GoalContext {
        let (own, opp) = self.score_for(side);
        let own_new = own + 1;
        if own == 0 && opp == 0 {
            GoalContext::Opener
        } else if own_new == opp {
            GoalContext::Equaliser
        } else if own_new > opp {
            GoalContext::Extends
        } else {
            GoalContext::Consolation
        }
    }

    pub(super) fn add_goal(&mut self, side: Side) {
        match side {
            Side::Home => self.home_score += 1,
            Side::Away => self.away_score += 1,
        }
    }
}

/// Map a shooter's effective rating to a danger band for shot commentary.
pub(super) fn danger_band(shoot_rating: f64) -> DangerBand {
    if shoot_rating >= 68.0 {
        DangerBand::BigChance
    } else if shoot_rating >= 50.0 {
        DangerBand::Decent
    } else {
        DangerBand::Speculative
    }
}

/// Map a keeper's effective rating to a save-quality band.
pub(super) fn save_quality(gk_rating: f64) -> SaveQuality {
    if gk_rating >= 68.0 {
        SaveQuality::WorldClass
    } else if gk_rating >= 50.0 {
        SaveQuality::Strong
    } else {
        SaveQuality::Routine
    }
}

/// Map a fouler's aggression (0-100) to a foul-severity band.
pub(super) fn foul_severity(aggression: u8) -> FoulSeverity {
    if aggression >= 70 {
        FoulSeverity::Reckless
    } else if aggression >= 40 {
        FoulSeverity::Hard
    } else {
        FoulSeverity::Soft
    }
}

#[cfg(test)]
mod commentary_detail_tests {
    use super::*;
    use crate::event::GoalContext;

    #[test]
    fn danger_band_thresholds() {
        assert_eq!(danger_band(40.0), DangerBand::Speculative);
        assert_eq!(danger_band(49.9), DangerBand::Speculative);
        assert_eq!(danger_band(50.0), DangerBand::Decent);
        assert_eq!(danger_band(55.0), DangerBand::Decent);
        assert_eq!(danger_band(67.9), DangerBand::Decent);
        assert_eq!(danger_band(68.0), DangerBand::BigChance);
        assert_eq!(danger_band(75.0), DangerBand::BigChance);
    }

    #[test]
    fn save_quality_thresholds() {
        assert_eq!(save_quality(40.0), SaveQuality::Routine);
        assert_eq!(save_quality(49.9), SaveQuality::Routine);
        assert_eq!(save_quality(50.0), SaveQuality::Strong);
        assert_eq!(save_quality(55.0), SaveQuality::Strong);
        assert_eq!(save_quality(67.9), SaveQuality::Strong);
        assert_eq!(save_quality(68.0), SaveQuality::WorldClass);
        assert_eq!(save_quality(75.0), SaveQuality::WorldClass);
    }

    #[test]
    fn foul_severity_thresholds() {
        assert_eq!(foul_severity(20), FoulSeverity::Soft);
        assert_eq!(foul_severity(39), FoulSeverity::Soft);
        assert_eq!(foul_severity(40), FoulSeverity::Hard);
        assert_eq!(foul_severity(55), FoulSeverity::Hard);
        assert_eq!(foul_severity(69), FoulSeverity::Hard);
        assert_eq!(foul_severity(70), FoulSeverity::Reckless);
        assert_eq!(foul_severity(85), FoulSeverity::Reckless);
    }

    fn make_test_player(id: &str, pos: crate::types::Position) -> crate::types::PlayerData {
        crate::types::PlayerData {
            id: id.to_string(),
            name: id.to_string(),
            position: pos,
            ovr: 70,
            condition: 90,
            fitness: 75,
            injury_risk: 1.0,
            line_familiarity: [1.0; 4],
            morale_factor: 1.0,
            line_presence: None,
            pitch_spot: None,
            pace: 70,
            stamina: 70,
            strength: 70,
            agility: 70,
            passing: 70,
            shooting: 70,
            tackling: 70,
            dribbling: 70,
            defending: 70,
            positioning: 70,
            vision: 70,
            decisions: 70,
            composure: 70,
            aggression: 70,
            teamwork: 70,
            leadership: 70,
            handling: 70,
            reflexes: 70,
            aerial: 70,
            traits: vec![],
            role: crate::types::PlayerRole::Standard,
        }
    }

    fn make_test_state() -> LiveMatchState {
        use crate::types::{MatchConfig, PlayStyle, Position, TeamData};
        let make_team = |id: &str| TeamData {
            id: id.to_string(),
            name: id.to_string(),
            formation: "4-4-2".to_string(),
            play_style: PlayStyle::Balanced,
            players: vec![
                make_test_player(&format!("{}_gk", id), Position::Goalkeeper),
                make_test_player(&format!("{}_d1", id), Position::Defender),
                make_test_player(&format!("{}_d2", id), Position::Defender),
                make_test_player(&format!("{}_d3", id), Position::Defender),
                make_test_player(&format!("{}_d4", id), Position::Defender),
                make_test_player(&format!("{}_m1", id), Position::Midfielder),
                make_test_player(&format!("{}_m2", id), Position::Midfielder),
                make_test_player(&format!("{}_m3", id), Position::Midfielder),
                make_test_player(&format!("{}_m4", id), Position::Midfielder),
                make_test_player(&format!("{}_f1", id), Position::Forward),
                make_test_player(&format!("{}_f2", id), Position::Forward),
            ],
            tactics: crate::types::TacticsConfig::default(),
        };
        LiveMatchState::new(
            make_team("home"),
            make_team("away"),
            MatchConfig::default(),
            vec![],
            vec![],
            false,
        )
    }

    #[test]
    fn goal_context_classifies_correctly() {
        let mut state = make_test_state();
        // 0-0, Home about to score -> Opener
        state.home_score = 0;
        state.away_score = 0;
        assert_eq!(state.goal_context(Side::Home), GoalContext::Opener);
        // 0-1, Home about to score -> Equaliser (0+1 == 1)
        state.home_score = 0;
        state.away_score = 1;
        assert_eq!(state.goal_context(Side::Home), GoalContext::Equaliser);
        // 1-0, Home about to score -> Extends (1+1 > 0)
        state.home_score = 1;
        state.away_score = 0;
        assert_eq!(state.goal_context(Side::Home), GoalContext::Extends);
        // 0-2, Home about to score -> Consolation (0+1 < 2)
        state.home_score = 0;
        state.away_score = 2;
        assert_eq!(state.goal_context(Side::Home), GoalContext::Consolation);
        // Away-side flip: 1-0, Away about to score -> Equaliser
        state.home_score = 1;
        state.away_score = 0;
        assert_eq!(state.goal_context(Side::Away), GoalContext::Equaliser);
    }

    /// Once any goal has been scored — including a penalty, which reaches the
    /// scoreboard through `add_goal` exactly like an open-play goal — no later
    /// goal can be an `Opener`. This pins the cross-path invariant that
    /// `first_goal_detail_is_opener` depends on: that test deliberately skips
    /// seeds where a `PenaltyGoal` scores first, so the penalty-before-goal
    /// case is verified here instead.
    #[test]
    fn goal_after_a_prior_goal_is_never_opener() {
        let mut state = make_test_state();
        // Simulate a converted penalty for the home side via the real scoring API.
        state.add_goal(Side::Home);
        assert_eq!(state.home_score, 1);

        // The scoreboard has moved, so neither side's next goal opens the scoring.
        assert_ne!(state.goal_context(Side::Home), GoalContext::Opener);
        assert_ne!(state.goal_context(Side::Away), GoalContext::Opener);
        // Specifically: home extends the lead, away equalises.
        assert_eq!(state.goal_context(Side::Home), GoalContext::Extends);
        assert_eq!(state.goal_context(Side::Away), GoalContext::Equaliser);
    }
}

#[cfg(test)]
mod empty_squad_tests {
    use crate::live_match::LiveMatchState;
    use crate::types::{MatchConfig, PlayStyle, Side, TacticsConfig, TeamData};

    fn empty_team(id: &str) -> TeamData {
        TeamData {
            id: id.to_string(),
            name: id.to_string(),
            formation: "4-4-2".to_string(),
            play_style: PlayStyle::Balanced,
            tactics: TacticsConfig::default(),
            players: vec![],
        }
    }

    /// The batch engine refuses a match with an empty side, but the live,
    /// spectator and delegated paths build `LiveMatchState` directly and never
    /// reach that guard. Goalkeeper selection ended by indexing `players[0]`,
    /// so a shootout with an empty XI panicked out of the Tauri command and
    /// left the window with no response.
    #[test]
    fn picking_a_goalkeeper_from_nobody_does_not_panic() {
        let state = LiveMatchState::new(
            empty_team("home"),
            empty_team("away"),
            MatchConfig::default(),
            vec![],
            vec![],
            true,
        );

        let keeper = state.pick_goalkeeper(Side::Home);

        assert!(keeper.id.is_empty(), "nobody is available to keep goal");
    }
}

#[cfg(test)]
mod emergency_keeper_tests {
    use crate::live_match::LiveMatchState;
    use crate::types::{
        MatchConfig, PlayStyle, PlayerData, PlayerRole, Position, Side, TacticsConfig, TeamData,
    };

    fn player(id: &str, position: Position) -> PlayerData {
        PlayerData {
            id: id.to_string(),
            name: id.to_string(),
            position,
            ovr: 70,
            condition: 100,
            fitness: 100,
            injury_risk: 1.0,
            // Natural in his own line; in goal, half the player he is (a factor no real cost
            // reaches, so only the goalkeeping entry can produce it).
            line_familiarity: [0.5, 1.0, 1.0, 1.0],
            morale_factor: 1.0,
            line_presence: None,
            pitch_spot: None,
            pace: 70,
            stamina: 70,
            strength: 70,
            agility: 70,
            passing: 70,
            shooting: 70,
            tackling: 70,
            dribbling: 70,
            defending: 70,
            positioning: 70,
            vision: 70,
            decisions: 70,
            composure: 70,
            aggression: 70,
            teamwork: 70,
            leadership: 70,
            handling: 70,
            reflexes: 70,
            aerial: 70,
            traits: vec![],
            role: PlayerRole::Standard,
        }
    }

    fn side(prefix: &str) -> TeamData {
        let mut players = vec![player(&format!("{prefix}_gk"), Position::Goalkeeper)];
        players[0].line_familiarity = [1.0; 4];
        players.push(player(&format!("{prefix}_d1"), Position::Defender));
        players.push(player(&format!("{prefix}_d2"), Position::Defender));
        TeamData {
            id: prefix.to_string(),
            name: prefix.to_string(),
            formation: "4-4-2".to_string(),
            play_style: PlayStyle::Balanced,
            tactics: TacticsConfig::default(),
            players,
        }
    }

    /// Given a replacement keeper standing in an outfield index, when another keeper replaces
    /// him, then the destination admits goalkeeper roles rather than defender roles.
    #[test]
    fn a_second_replacement_goalkeeper_keeps_his_goalkeeper_role() {
        let first = player("h_sub_gk1", Position::Goalkeeper);
        let mut second = player("h_sub_gk2", Position::Goalkeeper);
        second.role = PlayerRole::SweeperKeeper;
        let mut state = LiveMatchState::new(
            side("h"),
            side("a"),
            MatchConfig::default(),
            vec![first, second],
            vec![],
            false,
        );
        state.set_slot_roles(
            Side::Home,
            vec![
                vec![PlayerRole::Standard, PlayerRole::SweeperKeeper],
                vec![PlayerRole::Standard],
                vec![PlayerRole::Standard],
            ],
        );
        state.test_send_off("h_gk");
        state
            .apply_command(crate::live_match::MatchCommand::Substitute {
                side: Side::Home,
                player_off_id: "h_d1".into(),
                player_on_id: "h_sub_gk1".into(),
            })
            .unwrap();
        state
            .apply_command(crate::live_match::MatchCommand::Substitute {
                side: Side::Home,
                player_off_id: "h_sub_gk1".into(),
                player_on_id: "h_sub_gk2".into(),
            })
            .unwrap();
        assert_eq!(
            state
                .team(Side::Home)
                .players
                .iter()
                .find(|p| p.id == "h_sub_gk2")
                .unwrap()
                .role,
            PlayerRole::SweeperKeeper
        );
    }

    /// Given a live match whose home goalkeeper has been sent off, the rest of the side
    /// defenders who are half the player in goal,
    /// When a shot or a penalty asks for the home goalkeeper,
    /// Then the defender who goes in plays at his goalkeeping factor.
    #[test]
    fn a_keeper_from_the_outfield_plays_at_his_goalkeeping_factor_in_a_live_match() {
        let mut state = LiveMatchState::new(
            side("h"),
            side("a"),
            MatchConfig::default(),
            vec![],
            vec![],
            false,
        );
        state.test_send_off("h_gk");

        let keeper = state.pick_goalkeeper(Side::Home);

        assert_eq!(keeper.id, "h_d1");
        assert_eq!(keeper.familiarity, 0.5);
    }
}

#[cfg(test)]
mod short_handed_line_tests {
    use crate::live_match::LiveMatchState;
    use crate::shared::{PlayStylePhase, home_mod, play_style_modifier, tactics_pressing_press};
    use crate::types::{
        MatchConfig, PlayStyle, PlayerData, PlayerRole, Position, Side, TacticsConfig, TeamData,
    };

    fn player(id: &str, position: Position) -> PlayerData {
        PlayerData {
            id: id.to_string(),
            name: id.to_string(),
            position,
            ovr: 70,
            condition: 100,
            fitness: 100,
            injury_risk: 1.0,
            line_familiarity: [1.0; 4],
            morale_factor: 1.0,
            line_presence: None,
            pitch_spot: None,
            pace: 70,
            stamina: 70,
            strength: 70,
            agility: 70,
            passing: 70,
            shooting: 70,
            tackling: 70,
            dribbling: 70,
            defending: 70,
            positioning: 70,
            vision: 70,
            decisions: 70,
            composure: 70,
            aggression: 70,
            teamwork: 70,
            leadership: 70,
            handling: 70,
            reflexes: 70,
            aerial: 70,
            traits: vec![],
            role: PlayerRole::Standard,
        }
    }

    /// A 4-4-2 whose midfielders, `{prefix}_m1` .. `{prefix}_m4`, have stamina 60, tackling 70
    /// and pace 80, so a press that read the wrong mix of them would not come to 70.
    fn side(prefix: &str) -> TeamData {
        let mut players = vec![player(&format!("{prefix}_gk"), Position::Goalkeeper)];
        players.extend((1..=4).map(|n| player(&format!("{prefix}_d{n}"), Position::Defender)));
        players.extend((1..=4).map(|n| {
            let mut midfielder = player(&format!("{prefix}_m{n}"), Position::Midfielder);
            midfielder.stamina = 60;
            midfielder.pace = 80;
            midfielder
        }));
        players.extend((1..=2).map(|n| player(&format!("{prefix}_f{n}"), Position::Forward)));
        TeamData {
            id: prefix.to_string(),
            name: prefix.to_string(),
            formation: "4-4-2".to_string(),
            play_style: PlayStyle::Balanced,
            tactics: TacticsConfig::default(),
            players,
        }
    }

    fn kick_off() -> LiveMatchState {
        LiveMatchState::new(
            side("h"),
            side("a"),
            MatchConfig::default(),
            vec![],
            vec![],
            false,
        )
    }

    /// Given a home defender at condition 50 who carries 0.9 in defence,
    /// When his skill of 70 is read for a duel,
    /// Then it is 70 x 0.8 (half fit: 0.6 + 0.4 x 0.5) x 0.9 (his familiarity with his line).
    #[test]
    fn a_duel_reads_a_players_condition_and_his_familiarity_with_his_line() {
        let mut home = side("h");
        home.players[1].condition = 50;
        home.players[1].line_familiarity[1] = 0.9;
        let defender = crate::shared::PlayerSnap::from(&home.players[1]);
        let state = LiveMatchState::new(
            home,
            side("a"),
            MatchConfig::default(),
            vec![],
            vec![],
            false,
        );
        let skill = state.condition_adjusted_skill(&defender, 70.0);
        assert!((skill - 70.0 * 0.8 * 0.9).abs() < 1e-9, "{skill}");
    }

    /// Given a full side whose midfielders have stamina 60, tackling 70 and pace 80,
    /// When its press is read,
    /// Then it is the midfield's average of the three, 70, times the side's press modifiers.
    #[test]
    fn the_press_reads_its_midfielders_stamina_tackling_and_pace() {
        let state = kick_off();
        let modifiers = play_style_modifier(PlayStyle::Balanced, PlayStylePhase::Press, true)
            * tactics_pressing_press(&TacticsConfig::default())
            * home_mod(Side::Home, &MatchConfig::default());
        assert!((state.effective_press(Side::Home) - 70.0 * modifiers).abs() < 1e-9);
    }

    /// Given a full four-man midfield,
    /// When one midfielder is sent off,
    /// Then the side's midfield is three quarters of what it was: his slot is empty.
    #[test]
    fn a_midfielder_sent_off_leaves_the_midfield_three_quarters_strong() {
        let mut state = kick_off();
        let full = state.effective_midfield(Side::Home);
        state.test_send_off("h_m1");
        let ratio = state.effective_midfield(Side::Home) / full;
        assert!(
            (ratio - 0.75).abs() < 1e-12,
            "the midfield kept {ratio} of its strength"
        );
    }

    /// Given a full four-man midfield,
    /// When one midfielder is sent off,
    /// Then the side's press keeps three quarters for his empty slot, and of that the cover a
    /// side one short keeps, 1 / (1 + 0.7).
    #[test]
    fn a_midfielder_sent_off_costs_the_press_his_slot_and_the_sides_cover() {
        let mut state = kick_off();
        let full = state.effective_press(Side::Home);
        state.test_send_off("h_m1");
        let ratio = state.effective_press(Side::Home) / full;
        assert!(
            (ratio - 0.75 / 1.7).abs() < 1e-12,
            "the press kept {ratio} of its strength"
        );
    }
}

#[cfg(test)]
mod press_and_fatigue_tests {
    use crate::live_match::LiveMatchState;
    use crate::shared::{role_fatigue, tactics_pressing_fatigue};
    use crate::test_support::{full_side, same};
    use crate::types::{
        MatchConfig, PlayStyle, PlayerRole, Position, PressingIntensity, Side, TeamData,
    };

    fn match_between(home: TeamData, away: TeamData) -> LiveMatchState {
        LiveMatchState::new(home, away, MatchConfig::default(), vec![], vec![], false)
    }

    /// The Away side's press, with `change` made to its team: the ratio against the unchanged
    /// team isolates what the change multiplies it by (Away, so the home advantage is not in it).
    fn press_ratio(change: impl FnOnce(&mut TeamData)) -> f64 {
        let mut changed = full_side("a");
        change(&mut changed);
        let plain = match_between(full_side("h"), full_side("a")).effective_press(Side::Away);
        match_between(full_side("h"), changed).effective_press(Side::Away) / plain
    }

    fn forwards_on(team: &mut TeamData, role: PlayerRole) {
        for player in team
            .players
            .iter_mut()
            .filter(|player| player.position == Position::Forward)
        {
            player.role = role;
        }
    }

    /// Given a side whose forwards are Pressing Forwards,
    /// When its press is read against the same side on Standard,
    /// Then it is 7.5% stronger.
    #[test]
    fn pressing_forwards_strengthen_the_live_press_by_their_share() {
        assert!(same(
            press_ratio(|team| forwards_on(team, PlayerRole::PressingForward)),
            1.075
        ));
    }

    /// Given a High Press side against a Balanced one,
    /// When its press is read,
    /// Then it is multiplied by the style's Press entry, 1.20.
    #[test]
    fn a_high_press_style_multiplies_the_live_press_by_its_entry() {
        assert!(same(
            press_ratio(|team| team.play_style = PlayStyle::HighPress),
            1.20
        ));
    }

    /// Given an aggressive pressing dial against a medium one,
    /// When the press is read,
    /// Then it is multiplied by 1.06.
    #[test]
    fn an_aggressive_dial_multiplies_the_live_press_by_its_figure() {
        assert!(same(
            press_ratio(|team| team.tactics.pressing_intensity = PressingIntensity::Aggressive),
            1.06
        ));
    }

    /// Given the same two sides,
    /// When the home side's press is read against the away side's,
    /// Then it is multiplied by the home advantage.
    #[test]
    fn the_home_side_presses_by_the_home_advantage_more_live() {
        let state = match_between(full_side("h"), full_side("h"));

        assert!(same(
            state.effective_press(Side::Home) / state.effective_press(Side::Away),
            MatchConfig::default().home_advantage
        ));
    }

    /// Given a side with a defender sent off (a midfield and a front line untouched),
    /// When its press is read against the same side with eleven,
    /// Then it is multiplied by what a side a man short covers (`short_handed_cover`).
    #[test]
    fn a_side_a_man_short_presses_by_its_cover() {
        let mut ten = match_between(full_side("h"), full_side("a"));
        let eleven = match_between(full_side("h"), full_side("a")).effective_press(Side::Away);
        ten.test_send_off("a_def0");

        let cover = ten.short_handed_cover(Side::Away);

        assert!(cover < 1.0, "a man short covers less");
        assert!(same(ten.effective_press(Side::Away) / eleven, cover));
    }

    /// Given Pressing Forward on a midfielder,
    /// When the press is read,
    /// Then it does not change: the press reads the front line by position.
    #[test]
    fn a_midfielder_on_the_forwards_role_adds_nothing_live() {
        assert!(same(
            press_ratio(|team| {
                for player in team
                    .players
                    .iter_mut()
                    .filter(|player| player.position == Position::Midfielder)
                {
                    player.role = PlayerRole::PressingForward;
                }
            }),
            1.0
        ));
    }

    /// Given both forwards Pressing Forwards and one of them sent off,
    /// When the press is read,
    /// Then only the one still on the pitch adds: 3.75%, not 7.5%.
    #[test]
    fn a_forward_sent_off_adds_nothing_to_the_live_press() {
        let mut pressing = full_side("a");
        forwards_on(&mut pressing, PlayerRole::PressingForward);
        let mut state = match_between(full_side("h"), pressing);
        state.test_send_off("a_fwd0");
        let standard = match_between(full_side("h"), full_side("a")).effective_press(Side::Away);
        let cover = state.short_handed_cover(Side::Away);

        // The side is a man short as well: that cover is read out so the front line's share is
        // what is left.
        assert!(same(
            state.effective_press(Side::Away) / standard / cover,
            1.0375
        ));
    }

    /// Given a player of stamina 80 and fitness 70 on the Pressing Forward role in a side with an
    /// aggressive pressing dial,
    /// When a minute's stamina is spent,
    /// Then he loses fatigue x dial x role x (1 - stamina / 2) x (1.3 - fitness x 0.6), with
    /// every one of those distinct from 1.0 so each factor has to be there.
    #[test]
    fn a_minute_costs_each_factor_of_the_depletion() {
        let mut home = full_side("h");
        home.tactics.pressing_intensity = PressingIntensity::Aggressive;
        for player in home.players.iter_mut().filter(|p| p.id == "h_fwd0") {
            player.role = PlayerRole::PressingForward;
            player.stamina = 80;
            player.fitness = 70;
        }
        let mut state = match_between(home, full_side("a"));
        let config = MatchConfig::default();
        let expected = config.fatigue_per_minute
            * tactics_pressing_fatigue(&state.home.tactics)
            * role_fatigue(PlayerRole::PressingForward, Position::Forward)
            * (1.0 - 0.80 * 0.5)
            * (1.3 - 0.70 * 0.6);

        state.deplete_stamina_tick();

        assert!(expected > 0.0 && !same(expected, config.fatigue_per_minute));
        assert!(same(100.0 - state.player_conditions["h_fwd0"], expected));
    }

    /// The condition a minute costs `h_fwd0`, with his role and the line he plays in.
    fn minute_cost_of(role: PlayerRole, position: Position) -> f64 {
        let mut home = full_side("h");
        for player in home.players.iter_mut().filter(|p| p.id == "h_fwd0") {
            player.role = role;
            player.position = position;
        }
        let mut state = match_between(home, full_side("a"));
        state.deplete_stamina_tick();
        100.0 - state.player_conditions["h_fwd0"]
    }

    /// Given a Pressing Forward in the front line, and one a change of shape has moved into
    /// midfield (where he no longer presses),
    /// When a minute's stamina is spent against a Standard player in the same line,
    /// Then the one up front pays 1.08 of the Standard cost and the one moved pays no more than
    /// Standard: a role the line does not admit costs nothing.
    #[test]
    fn a_pressing_forward_pays_for_the_role_only_up_front() {
        let up_front = minute_cost_of(PlayerRole::PressingForward, Position::Forward)
            / minute_cost_of(PlayerRole::Standard, Position::Forward);
        let moved = minute_cost_of(PlayerRole::PressingForward, Position::Midfielder)
            / minute_cost_of(PlayerRole::Standard, Position::Midfielder);

        assert!(same(up_front, 1.08));
        assert!(same(moved, 1.0));
    }
}
