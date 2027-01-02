use super::DEFAULT_AUTHORED_OVERALL;
use domain::player::{PlayerAttributes, Position};
use rand::{Rng, RngExt};

/// The attributes a generated player of a position group is rolled with: each drawn uniformly from a
/// range that depends on the group. The player at his best; his rating and ceiling follow from them.
pub(super) fn roll_attributes(group: &Position, rng: &mut impl Rng) -> PlayerAttributes {
    let is_gk = matches!(group, Position::Goalkeeper);
    let is_def = matches!(group, Position::Defender);
    let is_fwd = matches!(group, Position::Forward);

    PlayerAttributes {
        pace: rng.random_range(40..95),
        stamina: rng.random_range(40..95),
        strength: rng.random_range(40..95),
        agility: rng.random_range(40..95),
        passing: rng.random_range(40..95),
        shooting: if is_gk {
            rng.random_range(20..50)
        } else {
            rng.random_range(40..95)
        },
        tackling: if is_gk || is_fwd {
            rng.random_range(20..60)
        } else {
            rng.random_range(40..95)
        },
        dribbling: if is_gk {
            rng.random_range(20..50)
        } else {
            rng.random_range(40..95)
        },
        defending: if is_gk {
            rng.random_range(25..55)
        } else if is_def {
            rng.random_range(55..95)
        } else {
            rng.random_range(40..95)
        },
        positioning: rng.random_range(40..95),
        vision: rng.random_range(40..95),
        decisions: rng.random_range(40..95),
        composure: rng.random_range(40..95),
        aggression: rng.random_range(30..90),
        teamwork: rng.random_range(45..95),
        leadership: rng.random_range(30..90),
        handling: if is_gk {
            rng.random_range(50..95)
        } else {
            rng.random_range(10..35)
        },
        reflexes: if is_gk {
            rng.random_range(50..95)
        } else {
            rng.random_range(20..50)
        },
        aerial: if is_gk {
            rng.random_range(50..95)
        } else if is_def {
            rng.random_range(45..90)
        } else {
            rng.random_range(30..75)
        },
    }
}

pub(super) fn authored_attributes(
    def: &crate::generator::package::PlayerDef,
    rng: &mut impl Rng,
) -> PlayerAttributes {
    let mut attributes = def.attributes.clone().unwrap_or_else(|| {
        attributes_matching_overall(
            def.overall.unwrap_or(DEFAULT_AUTHORED_OVERALL),
            &def.position,
            rng,
        )
    });

    // Only a spread this function invented, and only when a ceiling was authored.
    // Bounding it here rather than after `Player::new` keeps market value and
    // wage sized from the attributes the player actually ends up with.
    if let (Some(ceiling), None) = (def.potential, def.attributes.as_ref()) {
        bound_attributes_by_ceiling(&mut attributes, &def.position, ceiling);
    }
    attributes
}

/// `base` plus or minus `spread`, kept within `lo..=hi`. The floor gives way to a base so low
/// that the spread reaches under it, but never below 1: an attribute of 0 reads as missing.
fn jitter(base: i32, spread: i32, lo: u8, hi: u8, rng: &mut impl Rng) -> u8 {
    let lo = i32::from(lo).min((base - spread).max(1));
    (base + rng.random_range(-spread..=spread)).clamp(lo, i32::from(hi)) as u8
}

/// How many times the attribute centre is corrected against the real rating.
const OVERALL_CORRECTION_STEPS: usize = 8;

/// Attributes whose rating, as `player_rating::ovr_from_attributes` computes it, lands on
/// `overall`.
///
/// Jittering every attribute around `overall` does not give an `ovr` of `overall`: the rating
/// subtracts a penalty for a weak critical attribute, so a low target came out far from itself.
/// Rather than invert that formula here (a second copy of the rating rule), the centre is
/// moved by the remaining difference, computed with the real rating, until it lands within one
/// point. The same seed is replayed each time so only the centre moves, and the result is
/// deterministic for a seeded `rng`.
fn attributes_matching_overall(
    overall: u8,
    position: &Position,
    rng: &mut impl Rng,
) -> PlayerAttributes {
    let seed: u64 = rng.random();
    let target = i32::from(overall);
    let mut centre = target;
    let mut closest: Option<(i32, PlayerAttributes)> = None;
    for _ in 0..OVERALL_CORRECTION_STEPS {
        let mut replay = crate::seed::rng_from_u64(seed);
        let attributes = attributes_for_overall(centre.clamp(1, 99) as u8, position, &mut replay);
        let rated = crate::player_rating::ovr_from_attributes(&attributes, position).round() as i32;
        let off = target - rated;
        if closest.as_ref().is_none_or(|(best, _)| off.abs() < *best) {
            closest = Some((off.abs(), attributes));
        }
        if off.abs() <= 1 {
            break;
        }
        centre += off;
    }
    closest
        .map(|(_, attributes)| attributes)
        .unwrap_or_else(|| {
            attributes_for_overall(overall, position, &mut crate::seed::rng_from_u64(seed))
        })
}

/// Build a realistic attribute spread centred on a target `overall`, shaped by
/// position so a goalkeeper's keeping attributes and a defender's defending sit
/// high. Used when a hand-authored player gives an `overall` rather than a full
/// `attributes` block; the resulting position-weighted OVR lands near `overall`.
pub(in crate::generator) fn attributes_for_overall(
    overall: u8,
    position: &Position,
    rng: &mut impl Rng,
) -> PlayerAttributes {
    let base = overall as i32;
    let group = position.to_group_position();
    let is_gk = matches!(group, Position::Goalkeeper);
    let is_def = matches!(group, Position::Defender);
    let is_fwd = matches!(group, Position::Forward);

    PlayerAttributes {
        pace: jitter(base, 8, 30, 97, rng),
        stamina: jitter(base, 8, 30, 97, rng),
        strength: jitter(base, 8, 30, 97, rng),
        agility: jitter(base, 8, 30, 97, rng),
        passing: jitter(base, 8, 30, 97, rng),
        shooting: if is_gk {
            rng.random_range(20..50)
        } else {
            jitter(base, 8, 30, 97, rng)
        },
        tackling: if is_gk || is_fwd {
            jitter(base - 15, 8, 20, 80, rng)
        } else {
            jitter(base, 8, 30, 97, rng)
        },
        dribbling: if is_gk {
            rng.random_range(20..50)
        } else {
            jitter(base, 8, 30, 97, rng)
        },
        defending: if is_gk {
            rng.random_range(25..55)
        } else if is_def {
            jitter(base + 3, 6, 40, 97, rng)
        } else {
            jitter(base, 8, 30, 97, rng)
        },
        positioning: jitter(base, 8, 30, 97, rng),
        vision: jitter(base, 8, 30, 97, rng),
        decisions: jitter(base, 8, 30, 97, rng),
        composure: jitter(base, 8, 30, 97, rng),
        aggression: jitter(base - 10, 10, 30, 90, rng),
        teamwork: jitter(base, 8, 40, 97, rng),
        leadership: jitter(base - 10, 12, 25, 90, rng),
        handling: if is_gk {
            jitter(base, 8, 40, 97, rng)
        } else {
            rng.random_range(10..35)
        },
        reflexes: if is_gk {
            jitter(base, 8, 40, 97, rng)
        } else {
            rng.random_range(20..50)
        },
        aerial: if is_gk {
            jitter(base, 8, 40, 97, rng)
        } else if is_def {
            jitter(base, 8, 40, 95, rng)
        } else {
            jitter(base - 10, 10, 30, 80, rng)
        },
    }
}

/// Pull an engine-invented attribute spread down until it sits at or below an
/// authored ceiling.
///
/// `attributes_for_overall` jitters around its target and clamps every attribute
/// to a floor of 30, so the ovr it produces lands *near* the authored `overall`
/// rather than on it — and below 30 it cannot land there at all. Since
/// `refresh_player_derived` floors potential at ovr, that quietly raised a
/// ceiling the author had written: measured at 26-32% for mid-range abilities,
/// and every single time below the clamp floor.
///
/// The rule this keeps: **the engine may bound what the engine invented, and
/// never touches what the author wrote.** It is applied only to a spread
/// synthesized from `overall`; an explicit `attributes` block is left exactly as
/// written, and a ceiling below what that block is worth is reported by package
/// validation instead.
///
/// Converges in a pass or two — ovr is a weighted mean of the attributes minus a
/// penalty, so subtracting the overshoot from every attribute overshoots
/// downward at worst. The iteration cap is a belt-and-braces stop, not a
/// expectation of slow convergence.
fn bound_attributes_by_ceiling(
    attributes: &mut PlayerAttributes,
    position: &Position,
    ceiling: u8,
) {
    for _ in 0..4 {
        let ovr = crate::player_rating::ovr_from_attributes(attributes, position).round() as u8;
        let Some(overshoot) = ovr.checked_sub(ceiling).filter(|delta| *delta > 0) else {
            return;
        };
        for slot in [
            &mut attributes.pace,
            &mut attributes.stamina,
            &mut attributes.strength,
            &mut attributes.agility,
            &mut attributes.passing,
            &mut attributes.shooting,
            &mut attributes.tackling,
            &mut attributes.dribbling,
            &mut attributes.defending,
            &mut attributes.positioning,
            &mut attributes.vision,
            &mut attributes.decisions,
            &mut attributes.composure,
            &mut attributes.aggression,
            &mut attributes.teamwork,
            &mut attributes.leadership,
            &mut attributes.handling,
            &mut attributes.reflexes,
            &mut attributes.aerial,
        ] {
            *slot = slot.saturating_sub(overshoot).max(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::fixtures::{
        generate_from_json, generate_from_json_drawing_from, player_def_from_json,
    };
    use super::super::generate_player_from_def;
    use super::*;

    /// The rating of 100 players authored at `overall`, one per seed.
    fn ovrs_of_authored(overall: u8, position: &str) -> Vec<u8> {
        use rand::SeedableRng;
        let names_def = crate::generator::definitions::default_names_definition();
        let def = player_def_from_json(serde_json::json!({
            "id": "p", "firstName": "A", "lastName": "B", "club": "club-id",
            "nationality": "ENG", "position": position,
            "dateOfBirth": "1995-01-01", "overall": overall,
        }));
        (0..100u64)
            .map(|seed| {
                let mut rng = rand::rngs::StdRng::seed_from_u64(seed);
                generate_player_from_def(&def, "club-id", 2026, &names_def, &mut rng).ovr
            })
            .collect()
    }

    /// Given players authored at a low, middling and high `overall` (#495)
    /// When many are generated
    /// Then the mean rating of each lands within 3 of what was written, for any position.
    #[test]
    fn an_authored_overall_comes_out_near_itself() {
        for position in ["Striker", "CenterBack", "Goalkeeper"] {
            for overall in [10u8, 20, 30, 40, 50, 70, 90] {
                let ovrs = ovrs_of_authored(overall, position);

                // The balance: no lean to one side.
                let mean = ovrs.iter().map(|ovr| f64::from(*ovr)).sum::<f64>() / ovrs.len() as f64;
                assert!(
                    (mean - f64::from(overall)).abs() <= 3.0,
                    "{position} authored {overall} averaged {mean}"
                );
                // The spread: a mean can hide ratings too high and too low cancelling out, so
                // every player is bounded too. Measured over these seeds the worst is 2 (1 at 70
                // and 90); 3 leaves a point of room. ±1 does not hold: the attributes are whole
                // numbers and the position weights round.
                for ovr in &ovrs {
                    assert!(
                        (i32::from(*ovr) - i32::from(overall)).abs() <= 3,
                        "{position} authored {overall} produced a player rated {ovr}"
                    );
                }
            }
        }
    }

    /// Given a base so low the spread would reach below zero
    /// When attributes are jittered around it
    /// Then none is ever below 1: the floor is pinned, since 0 reads as "missing" elsewhere.
    #[test]
    fn jittered_attributes_never_fall_below_one() {
        use rand::SeedableRng;
        let mut rng = rand::rngs::StdRng::seed_from_u64(7);
        let draws: Vec<u8> = (0..2000).map(|_| jitter(1, 8, 30, 97, &mut rng)).collect();
        assert_eq!(draws.iter().copied().min(), Some(1));
    }

    /// An authored ceiling is exact, not a suggestion.
    ///
    /// An `overall` is turned into a *jittered* attribute spread and the real ovr
    /// derived from that, so it lands near the target rather than on it. Since
    /// `refresh_player_derived` floors potential at ovr, a ceiling the author
    /// wrote could be quietly raised — measured at 26-32% for mid-range
    /// abilities, and every single time below the attribute clamp floor.
    #[test]
    fn an_authored_ceiling_is_never_raised_by_attribute_jitter() {
        // One generator through every round, so each of the 200 players rolls its own jitter.
        let mut rng = crate::seed::rng_from_u64(597);
        for _ in 0..200 {
            let player = generate_from_json_drawing_from(
                serde_json::json!({
                    "id": "veteran",
                    "firstName": "Fin", "lastName": "Ished",
                    "club": "club-id", "nationality": "ENG", "position": "Striker",
                    "dateOfBirth": "1990-01-01",
                    "overall": 70,
                    "potential": 70,
                }),
                2026,
                &mut rng,
            );
            assert_eq!(
                player.potential, 70,
                "the authored ceiling was raised to match a jittered ovr of {}",
                player.ovr
            );
        }
    }

    /// The same, where it used to fail every time rather than sometimes.
    ///
    /// Attributes are clamped to a floor of 30 (`jitter(base, 8, 30, 97, ..)`),
    /// so a deliberately poor player could never be generated at the ability
    /// they were authored with, and their ceiling rose with it.
    #[test]
    fn a_deliberately_limited_player_keeps_their_low_ceiling() {
        let player = generate_from_json(
            serde_json::json!({
                "id": "journeyman",
                "firstName": "Jour", "lastName": "Neyman",
                "club": "club-id", "nationality": "ENG", "position": "Striker",
                "dateOfBirth": "1990-01-01",
                "overall": 10,
                "potential": 10,
            }),
            2026,
        );

        assert_eq!(player.potential, 10, "the authored ceiling was raised");
        assert!(
            player.ovr <= 10,
            "a player cannot be generated above their own ceiling, got ovr {}",
            player.ovr
        );
    }
}
