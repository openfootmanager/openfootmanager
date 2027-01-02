use rand::{Rng, RngExt};

use crate::event::{EventType, MatchEvent};
use crate::shared::{PlayerSnap, TraitContext, hurt_in_a_foul, pick_penalty_taker, trait_bonus};
use crate::types::{Position, Side, Zone};

use super::MatchContext;
use super::snap_player;

/// A foul in midfield or the attacking third; `resolution::box_foul_stops_shot` has those in the box.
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
    fouled_snap: &PlayerSnap<'_>,
    fouler_snap: &PlayerSnap<'_>,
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
            .with_player(fouler_snap.id)
            .with_secondary(fouled_snap.id),
    );

    let att_side = fouling_side.opposite();

    ctx.emit(MatchEvent::new(minute, EventType::FreeKick, att_side, zone));

    maybe_card(ctx, minute, fouling_side, fouler_snap.id, zone, rng);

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

    let conversion = taker.in_match_penalty_chance(&gk);
    let zone = Zone::attacking_box(att_side);

    if rng.random_range(0.0..1.0f64) < conversion {
        ctx.emit(
            MatchEvent::new(minute, EventType::PenaltyGoal, att_side, zone).with_player(taker.id),
        );
        ctx.add_goal(att_side);
    } else {
        ctx.emit(
            MatchEvent::new(minute, EventType::PenaltyMiss, att_side, zone).with_player(taker.id),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::live_match::LiveMatchState;
    use crate::test_support::{full_side, side_with_two_penalty_takers};
    use crate::types::MatchConfig;
    use rand::SeedableRng;
    use rand::rngs::StdRng;

    /// Given two forwards with opposite strengths in composure and decisions and a keeper rated 65,
    /// When the live and instant engines take the same penalties,
    /// Then both give the calmer forward an 80% chance and the other a 70% chance.
    #[test]
    fn live_and_instant_penalties_give_each_forward_the_same_chance() {
        let home = side_with_two_penalty_takers();
        let mut away = full_side("a");
        away.players[0].positioning = 80;
        away.players[0].decisions = 50;
        let config = MatchConfig::default();
        let mut instant = MatchContext::new(&home, &away, &config);
        let mut live = LiveMatchState::new(
            home.clone(),
            away.clone(),
            config.clone(),
            vec![],
            vec![],
            false,
        );
        let mut draws = StdRng::seed_from_u64(1894);
        let mut live_rng = StdRng::seed_from_u64(1894);
        let mut instant_rng = StdRng::seed_from_u64(1894);
        let mut saw_deciding_draw = false;

        for minute in 1..=120 {
            let (taker, chance) =
                [("h_fwd0", 0.80), ("h_fwd1", 0.70)][draws.random_range(0..2usize)];
            // Even a lone keeper takes a draw before the kick.
            let _ = draws.random_range(0..1usize);
            let roll = draws.random_range(0.0..1.0f64);
            saw_deciding_draw |= (0.70..0.80).contains(&roll);
            let expected = if roll < chance {
                EventType::PenaltyGoal
            } else {
                EventType::PenaltyMiss
            };

            let kick = live.resolve_in_match_penalty(minute, Side::Home, &mut live_rng);
            resolve_penalty(&mut instant, minute, Side::Home, &mut instant_rng);
            for event in [&kick[0], instant.events.last().unwrap()] {
                assert_eq!(event.player_id.as_deref(), Some(taker), "kick {minute}");
                assert_eq!(event.event_type, expected, "kick {minute} by {taker}");
            }
        }
        assert!(saw_deciding_draw, "no draw separated the two chances");
        assert_eq!(live_rng, draws);
        assert_eq!(instant_rng, draws);
    }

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
