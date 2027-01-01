use rand::{Rng, RngExt};

use crate::event::{EventDetail, EventType, MatchEvent};
use crate::shared::{
    PlayStylePhase, PlayerSnap, TraitContext, hurt_in_a_foul, pick_assister, pick_shooter,
    play_style_modifier, role_modifier, saved_shot, tactics_buildup_mod, tactics_cross_probability,
    tactics_defensive_conversion_mod, tactics_foul_modifier, tactics_shape_modifier,
    tactics_tempo_progression, tactics_width_versus_shape, trait_bonus,
};
use crate::types::{Position, Side, Zone};

use super::LiveMatchState;
use super::helpers::{danger_band, foul_severity, save_quality};

// ---------------------------------------------------------------------------
// Action resolution
// ---------------------------------------------------------------------------

impl LiveMatchState {
    pub(super) fn resolve_action<R: Rng>(&mut self, minute: u8, rng: &mut R) -> Vec<MatchEvent> {
        let att_side = self.possession;
        let def_side = att_side.opposite();
        let zone = self.ball_zone;

        if zone.is_box_for(att_side) {
            self.resolve_shot(minute, att_side, rng)
        } else if zone == Zone::attacking_third(att_side) {
            self.resolve_attacking_third(minute, att_side, def_side, rng)
        } else if zone == Zone::Midfield {
            self.resolve_midfield(minute, att_side, def_side, rng)
        } else {
            self.resolve_buildup(minute, att_side, def_side, rng)
        }
    }

    fn resolve_buildup<R: Rng>(
        &mut self,
        minute: u8,
        att_side: Side,
        def_side: Side,
        rng: &mut R,
    ) -> Vec<MatchEvent> {
        let mut events = Vec::new();
        let passer = self.snap_player(att_side, Position::Defender, rng);
        let pass_skill = self.condition_adjusted_skill(
            &passer,
            (passer.passing as f64
                + passer.vision as f64
                + passer.composure as f64
                + passer.teamwork as f64)
                / 4.0,
        ) * trait_bonus(&passer, TraitContext::Passing);
        let press = self.effective_press(def_side);
        let ball_zone = self.ball_zone;

        let buildup_mod = tactics_buildup_mod(&self.team_ref(att_side).tactics);
        let success_chance =
            (pass_skill * 1.3 * buildup_mod) / (pass_skill * 1.3 * buildup_mod + press);
        if rng.random_range(0.0..1.0f64) < success_chance {
            let evt = MatchEvent::new(minute, EventType::PassCompleted, att_side, ball_zone)
                .with_player(&passer.id);
            self.events.push(evt.clone());
            events.push(evt);
            self.ball_zone = Zone::Midfield;
        } else {
            let interceptor = self.snap_player(def_side, Position::Midfielder, rng);
            let evt1 = MatchEvent::new(minute, EventType::PassIntercepted, att_side, ball_zone)
                .with_player(&passer.id);
            let evt2 = MatchEvent::new(minute, EventType::Interception, def_side, ball_zone)
                .with_player(&interceptor.id);
            self.events.push(evt1.clone());
            self.events.push(evt2.clone());
            events.push(evt1);
            events.push(evt2);
            self.possession = def_side;
        }
        events
    }

    fn resolve_midfield<R: Rng>(
        &mut self,
        minute: u8,
        att_side: Side,
        def_side: Side,
        rng: &mut R,
    ) -> Vec<MatchEvent> {
        let mut events = Vec::new();
        let attacker = self.snap_player(att_side, Position::Midfielder, rng);
        let defender = self.snap_player(def_side, Position::Midfielder, rng);

        let att_raw = (attacker.dribbling as f64
            + attacker.passing as f64
            + attacker.vision as f64
            + attacker.teamwork as f64)
            / 4.0;
        let def_raw = (defender.tackling as f64
            + defender.positioning as f64
            + defender.decisions as f64
            + defender.teamwork as f64)
            / 4.0;
        let att_rating = self.condition_adjusted_skill(&attacker, att_raw)
            * trait_bonus(&attacker, TraitContext::Midfield);
        let def_rating = self.condition_adjusted_skill(&defender, def_raw)
            * trait_bonus(&defender, TraitContext::Tackling)
            * self.short_handed_cover(def_side);

        let att_mod = play_style_modifier(
            self.team_ref(att_side).play_style,
            PlayStylePhase::Midfield,
            true,
        ) * role_modifier(
            Position::Midfielder,
            attacker.role,
            PlayStylePhase::Midfield,
        );
        let def_mod =
            play_style_modifier(
                self.team_ref(def_side).play_style,
                PlayStylePhase::Midfield,
                false,
            ) * role_modifier(Position::Midfielder, defender.role, PlayStylePhase::Defense);
        let att_eff = att_rating
            * att_mod
            * crate::shared::home_mod(att_side, &self.config)
            * tactics_tempo_progression(&self.team_ref(att_side).tactics);
        let def_eff = def_rating * def_mod * crate::shared::home_mod(def_side, &self.config);
        let success = att_eff / (att_eff + def_eff);

        if rng.random_range(0.0..1.0f64) < success {
            let evt = MatchEvent::new(minute, EventType::PassCompleted, att_side, Zone::Midfield)
                .with_player(&attacker.id);
            self.events.push(evt.clone());
            events.push(evt);
            self.ball_zone = Zone::attacking_third(att_side);
        } else {
            if rng.random_range(0.0..1.0f64) < 0.6 {
                let evt = MatchEvent::new(minute, EventType::Tackle, def_side, Zone::Midfield)
                    .with_player(&defender.id);
                self.events.push(evt.clone());
                events.push(evt);
                let foul_mod = tactics_foul_modifier(&self.team_ref(def_side).tactics);
                let foul_events = self.maybe_foul(
                    minute,
                    def_side,
                    &attacker,
                    &defender,
                    Zone::Midfield,
                    rng,
                    foul_mod,
                );
                let fouled = foul_events.iter().any(|e| e.event_type == EventType::Foul);
                events.extend(foul_events);
                if fouled {
                    // Fouled team (att_side) retains possession for the free kick
                    self.possession = att_side;
                    self.ball_zone = Zone::Midfield;
                    return events;
                }
            } else {
                let evt =
                    MatchEvent::new(minute, EventType::Interception, def_side, Zone::Midfield)
                        .with_player(&defender.id);
                self.events.push(evt.clone());
                events.push(evt);
            }
            self.possession = def_side;
            self.ball_zone = Zone::Midfield;
        }
        events
    }

    fn resolve_attacking_third<R: Rng>(
        &mut self,
        minute: u8,
        att_side: Side,
        def_side: Side,
        rng: &mut R,
    ) -> Vec<MatchEvent> {
        let mut events = Vec::new();
        let attacker = self.snap_player(att_side, Position::Forward, rng);
        let defender = self.snap_player(def_side, Position::Defender, rng);

        let att_raw = (attacker.dribbling as f64
            + attacker.pace as f64
            + attacker.agility as f64
            + attacker.composure as f64)
            / 4.0;
        let def_raw = (defender.defending as f64
            + defender.tackling as f64
            + defender.positioning as f64
            + defender.aerial as f64)
            / 4.0;
        let att_rating = self.condition_adjusted_skill(&attacker, att_raw)
            * trait_bonus(&attacker, TraitContext::Dribbling);
        let def_rating = self.condition_adjusted_skill(&defender, def_raw)
            * trait_bonus(&defender, TraitContext::Tackling)
            * self.short_handed_cover(def_side);

        let att_mod = play_style_modifier(
            self.team_ref(att_side).play_style,
            PlayStylePhase::Attack,
            true,
        ) * role_modifier(Position::Forward, attacker.role, PlayStylePhase::Attack);
        let def_mod = play_style_modifier(
            self.team_ref(def_side).play_style,
            PlayStylePhase::Defense,
            true,
        ) * role_modifier(Position::Defender, defender.role, PlayStylePhase::Defense);
        let att_eff = att_rating * att_mod * crate::shared::home_mod(att_side, &self.config);
        let def_eff = def_rating
            * def_mod
            * crate::shared::home_mod(def_side, &self.config)
            * tactics_shape_modifier(&self.team_ref(def_side).tactics)
            * tactics_width_versus_shape(
                &self.team_ref(att_side).tactics,
                &self.team_ref(def_side).tactics,
            );
        let success = att_eff / (att_eff + def_eff);
        let zone = Zone::attacking_third(att_side);
        let cross_prob = tactics_cross_probability(&self.team_ref(att_side).tactics);

        if rng.random_range(0.0..1.0f64) < success {
            let evt = MatchEvent::new(minute, EventType::Dribble, att_side, zone)
                .with_player(&attacker.id);
            self.events.push(evt.clone());
            events.push(evt);
            if rng.random_range(0.0..1.0f64) < cross_prob {
                let winger_id = attacker.id.clone();
                let cross_evt = MatchEvent::new(minute, EventType::Cross, att_side, zone)
                    .with_player(&winger_id);
                self.events.push(cross_evt.clone());
                events.push(cross_evt);
                let header = self.snap_player(att_side, Position::Forward, rng);
                let def_header = self.snap_player(def_side, Position::Defender, rng);
                let aerial_att = header.aerial as f64;
                let aerial_def = def_header.aerial as f64;
                let aerial_win = aerial_att / (aerial_att + aerial_def);
                if rng.random_range(0.0..1.0f64) < aerial_win {
                    self.ball_zone = Zone::attacking_box(att_side);
                    let shot_events = self.resolve_shot(minute, att_side, rng);
                    events.extend(shot_events);
                } else {
                    let clear_evt = MatchEvent::new(minute, EventType::Clearance, def_side, zone)
                        .with_player(&def_header.id);
                    self.events.push(clear_evt.clone());
                    events.push(clear_evt);
                    self.possession = def_side;
                    self.ball_zone = Zone::defensive_third(att_side);
                }
            } else {
                self.ball_zone = Zone::attacking_box(att_side);
            }
        } else {
            let is_tackle = rng.random_range(0.0..1.0f64) < 0.5;
            let fouled = if is_tackle {
                let evt1 = MatchEvent::new(minute, EventType::DribbleTackled, att_side, zone)
                    .with_player(&attacker.id)
                    .with_secondary(&defender.id);
                let evt2 = MatchEvent::new(minute, EventType::Tackle, def_side, zone)
                    .with_player(&defender.id);
                self.events.push(evt1.clone());
                self.events.push(evt2.clone());
                events.push(evt1);
                events.push(evt2);
                let foul_mod = tactics_foul_modifier(&self.team_ref(def_side).tactics);
                let foul_events =
                    self.maybe_foul(minute, def_side, &attacker, &defender, zone, rng, foul_mod);
                let was_fouled = foul_events.iter().any(|e| e.event_type == EventType::Foul);
                events.extend(foul_events);
                was_fouled
            } else {
                let evt = MatchEvent::new(minute, EventType::Clearance, def_side, zone)
                    .with_player(&defender.id);
                self.events.push(evt.clone());
                events.push(evt);
                false
            };
            if fouled {
                // Fouled team (att_side) retains possession for the free kick in the attacking third
                self.possession = att_side;
                self.ball_zone = zone;
                return events;
            }
            if rng.random_range(0.0..1.0f64) < 0.25 {
                let evt = MatchEvent::new(minute, EventType::Corner, att_side, zone);
                self.events.push(evt.clone());
                events.push(evt);
                if rng.random_range(0.0..1.0f64) < 0.30 {
                    self.ball_zone = Zone::attacking_box(att_side);
                    return events;
                }
            }
            self.possession = def_side;
            self.ball_zone = Zone::defensive_third(att_side);
        }
        events
    }

    fn box_foul_stops_shot<R: Rng>(
        &mut self,
        minute: u8,
        att_side: Side,
        events: &mut Vec<MatchEvent>,
        rng: &mut R,
    ) -> bool {
        let def_side = att_side.opposite();
        let zone = Zone::attacking_box(att_side);

        // The outfield foul setting does not apply in the box.
        if rng.random_range(0.0..1.0f64) < 0.036 {
            let fouler = self.snap_player(def_side, Position::Defender, rng);
            let fouled = self.snap_player(att_side, Position::Forward, rng);
            let foul_evt = MatchEvent::new(minute, EventType::Foul, def_side, zone)
                .with_player(&fouler.id)
                .with_secondary(&fouled.id)
                .with_detail(EventDetail::Foul {
                    severity: foul_severity(fouler.aggression),
                });
            self.events.push(foul_evt.clone());
            events.push(foul_evt);

            let is_penalty = rng.random_range(0.0..1.0f64) < self.config.penalty_probability;
            if is_penalty {
                let pen_evt = MatchEvent::new(minute, EventType::PenaltyAwarded, att_side, zone);
                self.events.push(pen_evt.clone());
                events.push(pen_evt);
            }
            // The card comes before the kick: whoever it sends off is not there for it.
            let card_events = self.maybe_card(minute, def_side, &fouler.id, zone, rng);
            events.extend(card_events);
            if is_penalty {
                let pen_events = self.resolve_in_match_penalty(minute, att_side, rng);
                events.extend(pen_events);
                self.ball_zone = Zone::Midfield;
                self.possession = def_side;
                return true;
            }
        }
        false
    }

    fn resolve_shot<R: Rng>(&mut self, minute: u8, att_side: Side, rng: &mut R) -> Vec<MatchEvent> {
        let mut events = Vec::new();
        let def_side = att_side.opposite();
        let zone = Zone::attacking_box(att_side);

        if self.box_foul_stops_shot(minute, att_side, &mut events, rng) {
            return events;
        }
        // The foul may have cost the side its goalkeeper.
        if self.keeper_on_the_pitch(def_side).is_none() {
            return events;
        }
        let squad = &self.team_ref(att_side).players;
        let shooter =
            pick_shooter(squad, &self.off_the_pitch, rng).unwrap_or_else(PlayerSnap::nobody);
        let assister = pick_assister(squad, &self.off_the_pitch, &shooter.id, rng);
        let goalkeeper = self.goalkeeper_facing(def_side, rng);

        let shoot_raw =
            (shooter.shooting as f64 + shooter.composure as f64 + shooter.decisions as f64) / 3.0;
        let shoot_rating = self.condition_adjusted_skill(&shooter, shoot_raw)
            * trait_bonus(&shooter, TraitContext::Shooting);
        let gk_raw = (goalkeeper.handling as f64
            + goalkeeper.reflexes as f64
            + goalkeeper.positioning as f64)
            / 3.0;
        let gk_rating = self.condition_adjusted_skill(&goalkeeper, gk_raw)
            * trait_bonus(&goalkeeper, TraitContext::Goalkeeping);

        let accuracy =
            (self.config.shot_accuracy_base + (shoot_rating - 50.0) / 200.0).clamp(0.15, 0.85);

        if rng.random_range(0.0..1.0f64) > accuracy {
            let detail = EventDetail::Shot {
                danger: danger_band(shoot_rating),
            };
            if rng.random_range(0.0..1.0f64) < 0.4 {
                let evt = MatchEvent::new(minute, EventType::ShotBlocked, att_side, zone)
                    .with_player(&shooter.id)
                    .with_detail(detail);
                self.events.push(evt.clone());
                events.push(evt);
                self.ball_zone = Zone::Midfield;
                self.possession = def_side;
            } else {
                let evt = MatchEvent::new(minute, EventType::ShotOffTarget, att_side, zone)
                    .with_player(&shooter.id)
                    .with_detail(detail);
                self.events.push(evt.clone());
                events.push(evt);
                let gk_evt = MatchEvent::new(minute, EventType::GoalKick, def_side, zone);
                self.events.push(gk_evt.clone());
                events.push(gk_evt);
                self.ball_zone = Zone::defensive_third(def_side);
                self.possession = def_side;
            }
            return events;
        }

        let def_line_mod = tactics_defensive_conversion_mod(&self.team_ref(def_side).tactics);
        let conversion = (self.config.goal_conversion_base * def_line_mod
            / self.short_handed_cover(def_side)
            + (shoot_rating - gk_rating) / 150.0)
            .clamp(0.10, 0.70);

        if rng.random_range(0.0..1.0f64) < conversion {
            let context = self.goal_context(att_side);
            let mut evt = MatchEvent::new(minute, EventType::Goal, att_side, zone)
                .with_player(&shooter.id)
                .with_detail(EventDetail::Goal { context });
            if let Some(assister) = &assister {
                evt = evt.with_secondary(assister);
            }
            self.events.push(evt.clone());
            events.push(evt);
            self.add_goal(att_side);
            self.ball_zone = Zone::Midfield;
            self.possession = def_side;
        } else {
            let evt = saved_shot(minute, att_side, &shooter, &goalkeeper).with_detail(
                EventDetail::Save {
                    quality: save_quality(gk_rating),
                },
            );
            self.events.push(evt.clone());
            events.push(evt);
            // 40% of saves → corner (keeper parries wide), 60% → goal kick (keeper catches)
            if rng.random_range(0.0..1.0f64) < 0.40 {
                let corner_evt = MatchEvent::new(minute, EventType::Corner, att_side, zone);
                self.events.push(corner_evt.clone());
                events.push(corner_evt);
                self.possession = att_side;
                self.ball_zone = Zone::attacking_box(att_side);
            } else {
                let gk_evt = MatchEvent::new(minute, EventType::GoalKick, def_side, zone);
                self.events.push(gk_evt.clone());
                events.push(gk_evt);
                self.ball_zone = Zone::defensive_third(def_side);
                self.possession = def_side;
            }
        }

        events
    }

    // -----------------------------------------------------------------------
    // Foul / card / penalty
    // -----------------------------------------------------------------------

    // A foul in midfield or the attacking third; `box_foul_stops_shot` has those in the box.
    // Mirrors `engine::fouls::maybe_foul` — foul resolution needs the full context
    // (who, whom, where, when, tactics, RNG), so the argument count is inherent.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn maybe_foul<R: Rng>(
        &mut self,
        minute: u8,
        fouling_side: Side,
        fouled: &PlayerSnap,
        fouler: &PlayerSnap,
        zone: Zone,
        rng: &mut R,
        tactics_mod: f64,
    ) -> Vec<MatchEvent> {
        let mut events = Vec::new();

        let aggression_mod = fouler.aggression as f64 / 100.0;
        let foul_chance = self.config.foul_probability
            * (0.6 + aggression_mod * 0.8)
            * trait_bonus(fouler, TraitContext::Foul)
            * tactics_mod;
        if rng.random_range(0.0..1.0f64) >= foul_chance {
            return events;
        }

        let evt = MatchEvent::new(minute, EventType::Foul, fouling_side, zone)
            .with_player(&fouler.id)
            .with_secondary(&fouled.id)
            .with_detail(EventDetail::Foul {
                severity: foul_severity(fouler.aggression),
            });
        self.events.push(evt.clone());
        events.push(evt);

        let att_side = fouling_side.opposite();

        let evt = MatchEvent::new(minute, EventType::FreeKick, att_side, zone);
        self.events.push(evt.clone());
        events.push(evt);

        let card_events = self.maybe_card(minute, fouling_side, &fouler.id, zone, rng);
        events.extend(card_events);

        let hurt = hurt_in_a_foul(
            self.config.injury_probability,
            (att_side, fouled),
            &self.home.players,
            &self.away.players,
            &self.off_the_pitch,
            rng,
        );
        if let Some((side, player_id)) = hurt {
            let evt =
                MatchEvent::new(minute, EventType::Injury, side, zone).with_player(&player_id);
            self.events.push(evt.clone());
            events.push(evt);
        }

        events
    }

    pub(super) fn maybe_card<R: Rng>(
        &mut self,
        minute: u8,
        side: Side,
        fouler_id: &str,
        zone: Zone,
        rng: &mut R,
    ) -> Vec<MatchEvent> {
        let mut events = Vec::new();

        let aggression_factor = self
            .team_ref(side)
            .players
            .iter()
            .find(|p| p.id == fouler_id)
            .map(|p| p.aggression as f64 / 100.0)
            .unwrap_or(0.5);
        let booked = self.yellows.contains_key(fouler_id);
        let caution = if booked {
            crate::shared::BOOKED_CARD_FACTOR
        } else {
            1.0
        };
        let card_chance = self.config.yellow_card_probability * (0.5 + aggression_factor) * caution;
        if rng.random_range(0.0..1.0f64) >= card_chance {
            return events;
        }

        if rng.random_range(0.0..1.0f64) < self.config.red_card_probability {
            let evt =
                MatchEvent::new(minute, EventType::RedCard, side, zone).with_player(fouler_id);
            self.events.push(evt.clone());
            events.push(evt);
            self.off_the_pitch.insert(fouler_id.to_string());
            return events;
        }

        let current_yellows = self.yellows.entry(fouler_id.to_string()).or_insert(0);
        *current_yellows += 1;

        if *current_yellows >= 2 {
            let evt =
                MatchEvent::new(minute, EventType::SecondYellow, side, zone).with_player(fouler_id);
            self.events.push(evt.clone());
            events.push(evt);
            self.off_the_pitch.insert(fouler_id.to_string());
        } else {
            let evt =
                MatchEvent::new(minute, EventType::YellowCard, side, zone).with_player(fouler_id);
            self.events.push(evt.clone());
            events.push(evt);
        }

        events
    }
}

#[cfg(test)]
mod event_detail_tests {
    use rand::SeedableRng;
    use rand::rngs::StdRng;

    use crate::event::{EventDetail, EventType, GoalContext};
    use crate::live_match::LiveMatchState;
    use crate::test_support::play_minute;
    use crate::types::{MatchConfig, PlayStyle, PlayerData, Position, TeamData};

    fn make_player(id: &str, pos: Position) -> PlayerData {
        PlayerData {
            id: id.to_string(),
            name: id.to_string(),
            position: pos,
            ovr: 70,
            condition: 90,
            fitness: 75,
            injury_risk: 1.0,
            line_familiarity: [1.0; 4],
            morale_factor: 1.0,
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

    fn make_team(id: &str) -> TeamData {
        TeamData {
            id: id.to_string(),
            name: id.to_string(),
            formation: "4-4-2".to_string(),
            play_style: PlayStyle::Balanced,
            tactics: crate::types::TacticsConfig::default(),
            players: vec![
                make_player(&format!("{id}_gk"), Position::Goalkeeper),
                make_player(&format!("{id}_d1"), Position::Defender),
                make_player(&format!("{id}_d2"), Position::Defender),
                make_player(&format!("{id}_d3"), Position::Defender),
                make_player(&format!("{id}_d4"), Position::Defender),
                make_player(&format!("{id}_m1"), Position::Midfielder),
                make_player(&format!("{id}_m2"), Position::Midfielder),
                make_player(&format!("{id}_m3"), Position::Midfielder),
                make_player(&format!("{id}_m4"), Position::Midfielder),
                make_player(&format!("{id}_f1"), Position::Forward),
                make_player(&format!("{id}_f2"), Position::Forward),
            ],
        }
    }

    /// The first goal of any match must be classified as `Opener` because both
    /// scores are 0 at that point.
    #[test]
    fn first_goal_detail_is_opener() {
        // Try multiple seeds and validate the invariant whenever a goal appears.
        let mut saw_any_goal = false;
        for seed in 0u64..500 {
            let mut state = LiveMatchState::new(
                make_team("home"),
                make_team("away"),
                MatchConfig::default(),
                vec![],
                vec![],
                false,
            );
            let mut rng = StdRng::seed_from_u64(seed);

            // Step minute-by-minute until finished or the first scoring event
            // appears. A `PenaltyGoal` can score before any open-play `Goal` and
            // updates the score, so the first open-play goal is only guaranteed
            // to be an `Opener` when nothing scored before it.
            let first_scoring = loop {
                let result = play_minute(&mut state, &mut rng);
                let scoring = result
                    .events
                    .iter()
                    .find(|e| matches!(e.event_type, EventType::Goal | EventType::PenaltyGoal))
                    .cloned();
                if let Some(evt) = scoring {
                    break Some(evt);
                }
                if result.is_finished {
                    break None;
                }
            };

            if let Some(first_evt) = first_scoring
                && first_evt.event_type == EventType::Goal
            {
                assert_eq!(
                    first_evt.detail,
                    Some(EventDetail::Goal {
                        context: GoalContext::Opener
                    }),
                    "seed {seed}: first goal detail should be Opener, got {:?}",
                    first_evt.detail
                );
                saw_any_goal = true;
            }
            // No goal scored in this seed — try the next one.
        }
        assert!(
            saw_any_goal,
            "No goal was scored in 500 seeds; increase seed range or check engine config"
        );
    }
}

#[cfg(test)]
mod stand_in_tests {
    use super::*;
    use crate::event::SaveQuality;
    use crate::live_match::MatchCommand;
    use crate::test_support::{full_side, keeper_match_config, play_minute, player};
    use rand::SeedableRng;
    use rand::rngs::Xoshiro256PlusPlus;

    fn put_in_goal(state: &mut LiveMatchState, player_id: &str) {
        state
            .apply_command(MatchCommand::PutInGoal {
                side: Side::Away,
                player_id: player_id.into(),
            })
            .unwrap();
    }

    /// The away keeper is sent off, and a defender who is half the player in goal goes in.
    fn match_with_a_stand_in() -> LiveMatchState {
        let mut away = full_side("a");
        away.players[1] = player("stand_in", Position::Defender);
        away.players[1].line_familiarity[0] = 0.5;
        let mut state = LiveMatchState::new(
            full_side("h"),
            away,
            keeper_match_config(),
            vec![],
            vec![],
            false,
        );
        state.test_send_off("a_gk");
        put_in_goal(&mut state, "stand_in");
        state
    }

    /// Given a side with a defender in goal from the kick-off, when a live match finishes,
    /// then he gets the minutes and each save at his goalkeeping skill.
    #[test]
    fn one_stand_in_gets_every_live_save_and_the_minutes_in_goal() {
        let mut state = match_with_a_stand_in();
        let mut rng = Xoshiro256PlusPlus::seed_from_u64(1773);
        while !state.is_finished() {
            play_minute(&mut state, &mut rng);
        }
        let report = state.into_report();
        let saves: Vec<_> = report
            .events
            .iter()
            .filter(|event| event.side == Side::Home && event.event_type == EventType::ShotSaved)
            .collect();
        assert!(saves.len() > 1);
        for save in saves {
            assert_eq!(save.secondary_player_id.as_deref(), Some("stand_in"));
            assert!(save.player_id.as_deref().unwrap().starts_with("h_"));
            assert_eq!(
                save.detail,
                Some(EventDetail::Save {
                    quality: SaveQuality::Routine
                })
            );
        }
        assert_eq!(
            report.player_stats["stand_in"].minutes_in_goal,
            Some(report.total_minutes)
        );
        assert_eq!(report.player_stats["stand_in"].shots, 0);
    }

    fn saves_against(state: &mut LiveMatchState) -> Vec<MatchEvent> {
        let mut rng = Xoshiro256PlusPlus::seed_from_u64(1773);
        let saves: Vec<_> = (1..=30)
            .flat_map(|minute| state.resolve_shot(minute, Side::Home, &mut rng))
            .filter(|event| event.event_type == EventType::ShotSaved)
            .collect();
        assert!(saves.len() > 1);
        saves
    }

    /// Given a defender in goal, when he is sent off too and another defender goes in,
    /// then the second defender gets the saves from then on.
    #[test]
    fn the_next_stand_in_gets_the_saves_after_a_second_red_card() {
        let mut state = match_with_a_stand_in();
        for save in saves_against(&mut state) {
            assert_eq!(save.secondary_player_id.as_deref(), Some("stand_in"));
        }
        state.test_send_off("stand_in");
        put_in_goal(&mut state, "a_def1");
        for save in saves_against(&mut state) {
            assert_eq!(save.secondary_player_id.as_deref(), Some("a_def1"));
        }
    }

    /// Given a stand-in, when a substitute keeper comes on for him,
    /// then the new keeper faces the shots and the defender stops getting saves.
    #[test]
    fn a_substitute_keeper_takes_over_from_the_stand_in() {
        let mut state = match_with_a_stand_in();
        state
            .away_bench
            .push(player("reserve", Position::Goalkeeper));
        for save in saves_against(&mut state) {
            assert_eq!(save.secondary_player_id.as_deref(), Some("stand_in"));
        }
        state
            .do_substitution(Side::Away, "stand_in", "reserve")
            .unwrap();
        for save in saves_against(&mut state) {
            assert_eq!(save.secondary_player_id, None);
            assert_eq!(
                save.detail,
                Some(EventDetail::Save {
                    quality: SaveQuality::WorldClass
                })
            );
        }
    }
}

#[cfg(test)]
mod box_foul_tests {
    use rand::SeedableRng;
    use rand::rngs::StdRng;

    use crate::event::EventType;
    use crate::live_match::{LiveMatchState, MinuteResult};
    use crate::test_support::{box_fouls_see_red, full_side};
    use crate::types::{PlayerData, Side, Zone};

    /// A live match in which a player whose id starts with `fouler` has just been sent off for a
    /// foul in the away box that gave a penalty, in `minute` of the first half; and that minute.
    /// `gone` had been sent off before. There is no stoppage time.
    fn sent_off_for_a_penalty(
        fouler: &str,
        minute: u8,
        gone: &[&str],
        away_bench: Vec<PlayerData>,
    ) -> (LiveMatchState, StdRng, MinuteResult) {
        for seed in 0..5_000 {
            let mut state = LiveMatchState::new(
                full_side("h"),
                full_side("a"),
                box_fouls_see_red(),
                vec![],
                away_bench.clone(),
                false,
            );
            let mut rng = StdRng::seed_from_u64(seed);
            state.step_minute(&mut rng).unwrap();
            for player in gone {
                state.test_send_off(player);
            }
            state.current_minute = minute - 1;
            state.possession = Side::Home;
            state.ball_zone = Zone::attacking_box(Side::Home);
            let played = state.step_minute(&mut rng).unwrap();
            let sent_off = played.events.iter().any(|event| {
                event.event_type == EventType::RedCard
                    && event
                        .player_id
                        .as_ref()
                        .is_some_and(|id| id.starts_with(fouler))
            });
            if sent_off {
                return (state, rng, played);
            }
        }
        panic!("nobody was sent off");
    }

    fn event_types(minute: &MinuteResult) -> Vec<EventType> {
        minute
            .events
            .iter()
            .map(|event| event.event_type.clone())
            .collect()
    }

    fn is_a_kick(event: &EventType) -> bool {
        matches!(event, EventType::PenaltyGoal | EventType::PenaltyMiss)
    }

    /// Given a defender who gives a penalty away and is sent off for it in a live match,
    /// When the minute is played,
    /// Then the card comes before the kick, and the kick is taken in that minute: his side still
    ///      has its goalkeeper.
    #[test]
    fn a_defender_sees_red_before_the_penalty_is_taken_live() {
        let (_, _, minute) = sent_off_for_a_penalty("a_def", 10, &[], vec![]);
        let events = event_types(&minute);
        let card = events
            .iter()
            .position(|event| *event == EventType::RedCard)
            .unwrap();
        assert_eq!(
            events[card - 2..card],
            [EventType::Foul, EventType::PenaltyAwarded]
        );
        assert!(is_a_kick(&events[card + 1]));
    }
}
