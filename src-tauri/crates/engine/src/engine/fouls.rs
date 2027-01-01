use rand::{Rng, RngExt};

use crate::event::{EventType, MatchEvent};
use crate::shared::{PlayerSnap, TraitContext, hurt_in_a_foul, pick_penalty_taker, trait_bonus};
use crate::types::{Position, Side, Zone};

use super::MatchContext;
use super::snap_player;

/// `fouled_snap` is the player who was fouled; `fouler_snap` committed the foul.
/// `fouling_side` is the side that committed the foul.
/// `tactics_mod` is a pre-computed multiplier from the fouling team's pressing/marking settings.
/// Returns `true` if a foul was committed.
// Foul resolution genuinely depends on all of these: who fouled whom, where, when,
// with which side's tactics, and the RNG. Grouping them into a struct would only
// move the argument list to the call site.
#[allow(clippy::too_many_arguments)]
pub(super) fn maybe_foul<R: Rng>(
    ctx: &mut MatchContext,
    minute: u8,
    fouling_side: Side,
    fouled_snap: &PlayerSnap,
    fouler_snap: &PlayerSnap,
    zone: Zone,
    rng: &mut R,
    tactics_mod: f64,
) -> bool {
    let aggression_mod = fouler_snap.aggression as f64 / 100.0;
    let foul_chance = ctx.config.foul_probability
        * (0.6 + aggression_mod * 0.8)
        * trait_bonus(fouler_snap, TraitContext::Foul)
        * tactics_mod;
    if rng.random_range(0.0..1.0f64) >= foul_chance {
        return false;
    }

    ctx.emit(
        MatchEvent::new(minute, EventType::Foul, fouling_side, zone)
            .with_player(&fouler_snap.id)
            .with_secondary(&fouled_snap.id),
    );

    let att_side = fouling_side.opposite();

    if zone.is_box_for(att_side) && rng.random_range(0.0..1.0f64) < ctx.config.penalty_probability {
        ctx.emit(MatchEvent::new(
            minute,
            EventType::PenaltyAwarded,
            att_side,
            zone,
        ));
        resolve_penalty(ctx, minute, att_side, rng);
    } else {
        ctx.emit(MatchEvent::new(minute, EventType::FreeKick, att_side, zone));
    }

    maybe_card(ctx, minute, fouling_side, &fouler_snap.id, zone, rng);

    let hurt = hurt_in_a_foul(
        ctx.config.injury_probability,
        (att_side, fouled_snap),
        &ctx.home.players,
        &ctx.away.players,
        &ctx.sent_off,
        rng,
    );
    if let Some((side, player_id)) = hurt {
        ctx.emit(MatchEvent::new(minute, EventType::Injury, side, zone).with_player(&player_id));
    }

    true
}

pub(super) fn maybe_card<R: Rng>(
    ctx: &mut MatchContext,
    minute: u8,
    side: Side,
    fouler_id: &str,
    zone: Zone,
    rng: &mut R,
) {
    let aggression_factor = ctx
        .team(side)
        .players
        .iter()
        .find(|p| p.id == fouler_id)
        .map(|p| p.aggression as f64 / 100.0)
        .unwrap_or(0.5);
    let booked = ctx.yellows.contains_key(fouler_id);
    let caution = if booked {
        crate::shared::BOOKED_CARD_FACTOR
    } else {
        1.0
    };
    let card_chance = ctx.config.yellow_card_probability * (0.5 + aggression_factor) * caution;
    if rng.random_range(0.0..1.0f64) >= card_chance {
        return;
    }

    if rng.random_range(0.0..1.0f64) < ctx.config.red_card_probability {
        ctx.emit(MatchEvent::new(minute, EventType::RedCard, side, zone).with_player(fouler_id));
        ctx.sent_off.insert(fouler_id.to_string());
        return;
    }

    let current_yellows = ctx.yellows.entry(fouler_id.to_string()).or_insert(0);
    *current_yellows += 1;

    if *current_yellows >= 2 {
        ctx.emit(
            MatchEvent::new(minute, EventType::SecondYellow, side, zone).with_player(fouler_id),
        );
        ctx.sent_off.insert(fouler_id.to_string());
    } else {
        ctx.emit(MatchEvent::new(minute, EventType::YellowCard, side, zone).with_player(fouler_id));
    }
}

pub(super) fn resolve_penalty<R: Rng>(
    ctx: &mut MatchContext,
    minute: u8,
    att_side: Side,
    rng: &mut R,
) {
    let taker = pick_penalty_taker(
        &ctx.team(att_side).players,
        &ctx.sent_off,
        &[Position::Forward],
        rng,
    );
    let gk = snap_player(ctx, att_side.opposite(), Position::Goalkeeper, rng);

    let shoot_skill = (taker.shooting as f64 + taker.decisions as f64) / 2.0;
    let gk_skill = (gk.positioning as f64 + gk.decisions as f64) / 2.0;
    let conversion = (0.75 + (shoot_skill - gk_skill) / 300.0).clamp(0.55, 0.92);
    let zone = Zone::attacking_box(att_side);

    if rng.random_range(0.0..1.0f64) < conversion {
        ctx.emit(
            MatchEvent::new(minute, EventType::PenaltyGoal, att_side, zone).with_player(&taker.id),
        );
        ctx.add_goal(att_side);
    } else {
        ctx.emit(
            MatchEvent::new(minute, EventType::PenaltyMiss, att_side, zone).with_player(&taker.id),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::full_side;
    use crate::types::MatchConfig;
    use rand::SeedableRng;
    use rand::rngs::StdRng;

    /// Given a dismissed keeper and one defender as good as him in goal,
    /// when the away side takes penalties, then it faces that defender every time.
    #[test]
    fn the_stand_in_faces_every_instant_penalty() {
        let mut home = full_side("h");
        let away = full_side("a");
        for player in &mut home.players[2..] {
            player.positioning = 1;
            player.decisions = 1;
        }
        let config = MatchConfig::default();
        let mut regular = MatchContext::new(&home, &away, &config);
        let mut dismissed = home.clone();
        dismissed.players[0].positioning = 1;
        dismissed.players[0].decisions = 1;
        let mut short = MatchContext::new(&dismissed, &away, &config);
        short.sent_off.insert("h_gk".into());
        let mut rng = StdRng::seed_from_u64(1773);
        let mut control = StdRng::seed_from_u64(1773);
        for minute in 1..=90 {
            resolve_penalty(&mut regular, minute, Side::Away, &mut control);
            resolve_penalty(&mut short, minute, Side::Away, &mut rng);
            assert_eq!(short.away_score, regular.away_score, "kick {minute}");
        }
        assert!((1..90).contains(&regular.away_score));
    }

    /// Given a forward standing in goal, when his team wins penalties in an instant match,
    /// then the other forwards take them.
    #[test]
    fn a_forward_in_goal_leaves_instant_penalties_to_the_other_forwards() {
        let mut home = full_side("h");
        home.players[0] = crate::test_support::player("stand_in", Position::Forward);
        let away = full_side("a");
        let config = MatchConfig::default();
        let mut ctx = MatchContext::new(&home, &away, &config);
        let mut rng = StdRng::seed_from_u64(1773);
        for minute in 1..=20 {
            resolve_penalty(&mut ctx, minute, Side::Home, &mut rng);
        }
        assert_eq!(ctx.events.len(), 20);
        for kick in ctx.events {
            assert!(matches!(
                kick.player_id.as_deref(),
                Some("h_fwd0" | "h_fwd1")
            ));
        }
    }
}
