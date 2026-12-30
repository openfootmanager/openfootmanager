pub(super) mod ability;
pub(super) mod names;
pub(super) mod slots;

use ability::{PlayerRoll, shaped_ceiling};
use slots::{
    compute_alternate_position, is_youth_reserved_slot, jersey_number_for_slot, position_for_slot,
};

use domain::player::{Player, PlayerAttributes, Position};
use domain::staff::{Staff, StaffRole};
use domain::team::PlayStyle;
use rand::{Rng, RngExt};

use super::authored_player::{is_valid_date_of_birth, resolve_authored_contract};
use super::definitions::NamesDefinition;
use super::staff_wages::{UNATTACHED_STAFF_REPUTATION, assign_generated_staff_wage};
use crate::contracts::{contract_end_after, iso};
use crate::player_rating::{
    generate_potential, move_attributes_to, natural_ovr, ovr_from_attributes,
    refresh_player_derived, roll_growth_headroom,
};
use names::{authored_match_name, pick_name_from_def, resolve_def_name};
pub(super) use names::{
    canonicalize_generated_nationality, nationality_distribution,
    nationality_distribution_including,
};

// ---------------------------------------------------------------------------
// Helper functions for world generation
// ---------------------------------------------------------------------------

/// An id for something being generated, drawn from the generator it was made with rather
/// than minted at random: a world generated from a seed is then the same world, ids and all,
/// and what keys off those ids (a match's dice, a player's growth) replays too. It has the
/// shape of a v4 UUID, so everything that treats ids as opaque strings is unaffected.
pub(super) fn seeded_id(rng: &mut impl Rng) -> String {
    let mut bytes = [0u8; 16];
    rng.fill_bytes(&mut bytes);
    uuid::Builder::from_random_bytes(bytes)
        .into_uuid()
        .to_string()
}

pub(super) fn play_style_from_str(s: &str) -> PlayStyle {
    match s {
        "Attacking" => PlayStyle::Attacking,
        "Defensive" => PlayStyle::Defensive,
        "Possession" => PlayStyle::Possession,
        "Counter" => PlayStyle::Counter,
        "HighPress" => PlayStyle::HighPress,
        _ => PlayStyle::Balanced,
    }
}

/// The attributes a generated player of a position group is rolled with: each drawn uniformly from a
/// range that depends on the group. The player at his best; his rating and ceiling follow from them.
fn roll_attributes(group: &Position, rng: &mut impl Rng) -> PlayerAttributes {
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

/// A generated player for squad slot `index`. `roll` says how he is rolled beyond the slot: his
/// age (`None` draws it from the slot, 17–21 for a youth-reserved slot and 17–35 otherwise) and
/// the bell of his ceiling. `PlayerRoll::unscaled(None)` is the opening's bell with the slot's age.
pub(super) fn generate_random_player_from_def(
    team_id: &str,
    index: usize,
    nationality: &str,
    opening_year: u32,
    roll: PlayerRoll,
    names_def: &NamesDefinition,
    rng: &mut impl Rng,
) -> Player {
    let (first_name, last_name) = pick_name_from_def(nationality, names_def, rng);
    let full_name = format!("{} {}", first_name, last_name);
    let match_name = last_name.clone();

    let position = position_for_slot(index);

    let p_id = seeded_id(rng);
    let nationality = nationality.to_string();

    // Reserve one slot per position group (GK + back line + midfield + attack) as
    // youth-aged so scouted youth recruits land at a consistent age across positions
    // and clubs can open with real academy prospects instead of an empty youth squad.
    let age = roll.age.unwrap_or_else(|| {
        if is_youth_reserved_slot(index) {
            rng.random_range(17..22)
        } else {
            rng.random_range(17..36)
        }
    });
    let birth_year = opening_year.saturating_sub(age);
    let birth_month = rng.random_range(1..13);
    let birth_day = rng.random_range(1..29);
    let dob = format!("{:04}-{:02}-{:02}", birth_year, birth_month, birth_day);

    let group = position.to_group_position();
    let is_gk = matches!(group, Position::Goalkeeper);

    let mut attributes = roll_attributes(&group, rng);

    // The attributes just rolled are the player at his best: they set his ceiling, and a player
    // who has years of growth left is lowered from it by the headroom for his age. Ceiling
    // first, rating second, so the whole world's ceilings follow one bell and a teenager is an
    // earlier version of a prime-age player rather than a better one.
    let ceiling = shaped_ceiling(
        &group,
        ovr_from_attributes(&attributes, &position),
        age,
        roll.standard,
    );
    let headroom = roll_growth_headroom(age, rng);
    move_attributes_to(&mut attributes, &position, ceiling.saturating_sub(headroom));
    // Size market value and wage from the same position-weighted rating the
    // player will be shown with, so a keeper is priced on keeping.
    let current_year: u32 = opening_year;

    let approx_ovr = ovr_from_attributes(&attributes, &position).round() as u32;

    let market_value =
        crate::contracts::player_worth(approx_ovr, i32::try_from(age).unwrap_or(i32::MAX));
    let wage = crate::contracts::weekly_wage_for_worth(market_value);
    let contract_years = if age <= 21 {
        rng.random_range(3..6)
    } else if age <= 27 {
        rng.random_range(2..5)
    } else if age <= 31 {
        rng.random_range(2..4)
    } else if rng.random_range(0..100) < 40 {
        1
    } else {
        2
    };
    let contract_end = i32::try_from(opening_year)
        .ok()
        .and_then(|year| chrono::NaiveDate::from_ymd_opt(year, 1, 1))
        .and_then(|start| contract_end_after(start, contract_years));

    let mut player = Player::new(
        p_id,
        match_name,
        full_name,
        dob,
        nationality,
        position,
        attributes,
    );
    player.team_id = Some(team_id.to_string());
    player.market_value = market_value;
    player.stage_wage(wage);
    player.stage_contract_end(contract_end.map(iso));
    player.condition = rng.random_range(75..100);
    player.morale = rng.random_range(40..76);

    // ~40% of outfield players get an alternate position based on attributes
    if !is_gk && rng.random_range(0..5) < 2 {
        let alt = compute_alternate_position(&player.position, &player.attributes);
        if let Some(pos) = alt {
            player.alternate_positions.push(pos);
        }
    }

    // Set position-weighted OVR and traits (Wonderkid included if applicable) around the ceiling.
    player.potential = (natural_ovr(&player).round() as u8)
        .saturating_add(headroom)
        .min(99);
    refresh_player_derived(
        &mut player,
        domain::age::season_midpoint(current_year as i32),
    );

    player.jersey_number = jersey_number_for_slot(index);

    player
}

pub(super) fn generate_random_staff_from_def(
    team_id: &str,
    role: StaffRole,
    nationality: &str,
    opening_year: u32,
    names_def: &NamesDefinition,
    rng: &mut impl Rng,
    club_reputation: u32,
) -> Staff {
    let (first_name, last_name) = pick_name_from_def(nationality, names_def, rng);
    let age = rng.random_range(30..60);
    let birth_year = opening_year.saturating_sub(age);
    let dob = format!(
        "{:04}-{:02}-{:02}",
        birth_year,
        rng.random_range(1..13),
        rng.random_range(1..29)
    );

    let attributes = super::staff_bell::club_staff_attributes(&role, rng);

    let mut s = Staff::new(seeded_id(rng), first_name, last_name, dob, role, attributes);
    s.nationality = nationality.to_string();
    s.team_id = Some(team_id.to_string());
    assign_generated_staff_wage(&mut s, club_reputation);
    s
}

pub(super) fn generate_random_staff_unattached_from_def(
    role: StaffRole,
    nationality: &str,
    opening_year: u32,
    names_def: &NamesDefinition,
    rng: &mut impl Rng,
) -> Staff {
    let (first_name, last_name) = pick_name_from_def(nationality, names_def, rng);
    let age = rng.random_range(28..55);
    let birth_year = opening_year.saturating_sub(age);
    let dob = format!(
        "{:04}-{:02}-{:02}",
        birth_year,
        rng.random_range(1..13),
        rng.random_range(1..29)
    );

    // The clubs' own bell, so a club that hires from the market is not hiring from a weaker pool than
    // the one it came from (#1490).
    let attributes = super::staff_bell::club_staff_attributes(&role, rng);

    let mut s = Staff::new(seeded_id(rng), first_name, last_name, dob, role, attributes);
    s.nationality = nationality.to_string();
    crate::football_identity::initialize_unattached_staff_identity(&mut s);
    assign_generated_staff_wage(&mut s, UNATTACHED_STAFF_REPUTATION);
    s
}

// ---------------------------------------------------------------------------
// Authored staff (world packages)
// ---------------------------------------------------------------------------

/// Convert a hand-authored [`super::package::StaffDef`] into a domain [`Staff`].
/// Fills any missing fields (id, dob, attributes) with sensible random defaults.
pub(super) fn generate_staff_from_authored_def(
    def: &super::package::StaffDef,
    team_id: Option<&str>,
    opening_year: u32,
    names_def: &NamesDefinition,
    rng: &mut impl Rng,
    club_reputation: u32,
) -> Staff {
    let nationality = if def.nationality.is_empty() {
        "ENG"
    } else {
        def.nationality.as_str()
    };
    let first_name = if def.first_name.is_empty() {
        let (f, _) = pick_name_from_def(nationality, names_def, rng);
        f
    } else {
        def.first_name.clone()
    };
    let last_name = if def.last_name.is_empty() {
        let (_, l) = pick_name_from_def(nationality, names_def, rng);
        l
    } else {
        def.last_name.clone()
    };

    let current_year: u32 = opening_year;
    // Validation refuses an unreadable date of birth; one that reaches here anyway counts as
    // not written, never as a guessed year.
    let authored_dob = def
        .date_of_birth
        .as_deref()
        .filter(|dob| is_valid_date_of_birth(dob));
    let birth_year = if let Some(year) = authored_dob.and_then(birth_year_of) {
        year
    } else if let Some(age) = def.age {
        current_year.saturating_sub(age)
    } else {
        current_year.saturating_sub(rng.random_range(30..55))
    };
    let dob = authored_dob
        .map(str::to_string)
        .unwrap_or_else(|| format!("{birth_year:04}-01-01"));

    let attributes = def.attributes.clone().unwrap_or_else(|| {
        generate_random_staff_from_def(
            team_id.unwrap_or(""),
            def.role.clone(),
            nationality,
            opening_year,
            names_def,
            rng,
            club_reputation,
        )
        .attributes
    });

    let id = if def.id.is_empty() {
        seeded_id(rng)
    } else {
        def.id.clone()
    };
    let mut s = Staff::new(id, first_name, last_name, dob, def.role.clone(), attributes);
    s.nationality = nationality.to_string();
    s.team_id = team_id.map(|t| t.to_string());
    s.specialization = def.specialization.clone();
    s.set_known_as(def.known_as.clone());
    assign_generated_staff_wage(&mut s, club_reputation);
    s
}

// ---------------------------------------------------------------------------
// Authored players (world packages)
// ---------------------------------------------------------------------------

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
pub(super) fn attributes_for_overall(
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

/// The year of a `YYYY-MM-DD` date of birth.
fn birth_year_of(dob: &str) -> Option<u32> {
    dob.get(0..4)?.parse().ok()
}

/// The year an authored player was born and the date of birth to store: the authored date when
/// it is a real one, else the authored age, else a rolled one. An unreadable date is refused by
/// package validation; one that reaches here anyway counts as not written, never as a guess.
fn resolve_birth(
    def: &super::package::PlayerDef,
    opening_year: u32,
    rng: &mut impl Rng,
) -> (u32, String) {
    let authored = def
        .date_of_birth
        .as_deref()
        .filter(|dob| is_valid_date_of_birth(dob));
    if let Some((dob, year)) = authored.and_then(|dob| Some((dob, birth_year_of(dob)?))) {
        return (year, dob.to_string());
    }
    let year = match def.age {
        Some(age) => opening_year.saturating_sub(age),
        None => opening_year.saturating_sub(rng.random_range(18..34)),
    };
    (year, format!("{year:04}-01-01"))
}

/// Convert a hand-authored [`PlayerDef`](super::package::PlayerDef) into a full
/// player for `team_id`. Ability comes from an explicit `attributes` block or is
/// generated around `overall`; identity falls back to the name pools when not
/// given.
/// The ability an authored player gets when they declare neither `overall` nor
/// an `attributes` block.
///
/// Shared with `package`'s potential validation on purpose: that check has to
/// compare against the ability generation will actually use, and a second copy
/// of this number would let a package validate and then be generated against a
/// different floor.
pub(super) const DEFAULT_AUTHORED_OVERALL: u8 = 65;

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

pub(super) fn generate_player_from_def(
    def: &super::package::PlayerDef,
    team_id: &str,
    opening_year: u32,
    names_def: &NamesDefinition,
    rng: &mut impl Rng,
) -> Player {
    let nationality = canonicalize_generated_nationality(&def.nationality);
    let (first_name, last_name) = resolve_def_name(def, &nationality, names_def, rng);
    let full_name = format!("{first_name} {last_name}").trim().to_string();
    let match_name = authored_match_name(&def.name, &first_name, &last_name, &full_name);

    let current_year: u32 = opening_year;
    let (birth_year, dob) = resolve_birth(def, opening_year, rng);
    let age = current_year.saturating_sub(birth_year);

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

    let approx_ovr =
        crate::player_rating::ovr_from_attributes(&attributes, &def.position).round() as u32;
    let generated_value =
        crate::contracts::player_worth(approx_ovr, i32::try_from(age).unwrap_or(i32::MAX));
    // An authored figure wins. An omitted wage is sized from the value the player
    // ends up with rather than the one the author replaced, and saturates because an
    // authored value can be far larger than any generated one.
    let market_value = def.value.unwrap_or(generated_value);
    let wage = def
        .wage
        .unwrap_or_else(|| crate::contracts::weekly_wage_for_worth(market_value));
    // Rolled whether or not a contract was authored, so a package that authors none
    // draws exactly the random numbers it always did and generates the same players.
    let contract_years = if age <= 27 {
        rng.random_range(2..6)
    } else {
        rng.random_range(1..4)
    };
    let generated_contract_end = i32::try_from(opening_year)
        .ok()
        .and_then(|year| chrono::NaiveDate::from_ymd_opt(year, 1, 1))
        .and_then(|start| contract_end_after(start, contract_years));
    // Validation is what tells an author their contract cannot be resolved. Generation
    // never panics on one and falls back to the roll, as it would for no contract.
    let authored_contract =
        resolve_authored_contract(def, opening_year, contract_years).unwrap_or_default();
    let contract_date = |date: chrono::NaiveDate| date.format("%Y-%m-%d").to_string();

    let id = if def.id.is_empty() {
        seeded_id(rng)
    } else {
        def.id.clone()
    };
    let mut player = Player::new(
        id,
        match_name,
        full_name,
        dob,
        nationality,
        def.position.clone(),
        attributes,
    );
    player.team_id = Some(team_id.to_string());
    // An authored photo is write-only metadata unless it is copied onto the
    // domain player: `PlayerAvatar` renders `media.face`, and the procedural
    // portrait generator stands down whenever it is set.
    player.media.face = def
        .photo
        .as_ref()
        .map(|photo| photo.trim().to_string())
        .filter(|photo| !photo.is_empty());
    player.market_value = market_value;
    player.stage_wage(wage);
    player.stage_contract_start(authored_contract.start.map(contract_date));
    player.stage_contract_end(authored_contract.end.or(generated_contract_end).map(iso));
    player.condition = def.condition.unwrap_or_else(|| rng.random_range(75..100));
    player.morale = def.morale.unwrap_or_else(|| rng.random_range(40..76));
    if let Some(ref foot_str) = def.footedness {
        player.footedness = match foot_str.as_str() {
            "Left" => domain::player::Footedness::Left,
            "Both" => domain::player::Footedness::Both,
            _ => domain::player::Footedness::Right,
        };
    }
    if let Some(weak_foot) = def.weak_foot {
        player.weak_foot = weak_foot;
    }
    if !def.alternate_positions.is_empty() {
        player.alternate_positions = def.alternate_positions.clone();
    }
    // A club the package does not define has no id, so the domain's empty-string
    // convention for "no team" stands in; the name is what the profile shows.
    player.career = def
        .career_history
        .iter()
        .map(|entry| domain::player::CareerEntry {
            season: entry.season,
            team_id: entry.team_id.clone().unwrap_or_default(),
            team_name: entry.team_name.clone(),
            appearances: entry.appearances,
            goals: entry.goals,
            assists: entry.assists,
            ..Default::default()
        })
        .collect();
    if def.youth {
        player.squad_role = domain::player::SquadRole::Youth;
    }

    let temp_ovr = {
        use crate::player_rating::natural_ovr;
        natural_ovr(&player).round() as u8
    };
    // An authored ceiling is the author's to set; only roll one when they did
    // not. `refresh_player_derived` then leaves a non-zero potential alone,
    // floored at current ovr — so nothing further is needed to make it stick.
    player.potential = def
        .potential
        .unwrap_or_else(|| generate_potential(temp_ovr, age, rng));
    refresh_player_derived(
        &mut player,
        domain::age::season_midpoint(current_year as i32),
    );
    player
}

/// Generate a random unemployed manager (no team) using the provided name pool.
/// Used to top up the unemployed manager market when below the seasonal floor.
pub(super) fn generate_random_unemployed_manager(
    nationality: &str,
    names_def: &NamesDefinition,
    current_year: u32,
    rng: &mut impl Rng,
) -> domain::manager::Manager {
    let (first_name, last_name) = pick_name_from_def(nationality, names_def, rng);
    let age: u32 = rng.random_range(35..65);
    let birth_year = current_year.saturating_sub(age);
    let dob = format!(
        "{:04}-{:02}-{:02}",
        birth_year,
        rng.random_range(1u32..13u32),
        rng.random_range(1u32..29u32)
    );
    let reputation = rng.random_range(domain::manager::CREATED_REPUTATION);

    let mut mgr = domain::manager::Manager::new(
        seeded_id(rng),
        first_name,
        last_name,
        dob,
        nationality.to_string(),
    );
    mgr.reputation = reputation;
    mgr.satisfaction = 50;
    mgr.fan_approval = 50;
    mgr
}

#[cfg(test)]
mod fixtures {
    use super::{Player, generate_player_from_def};

    /// Build a `PlayerDef` from JSON rather than a struct literal.
    ///
    /// Deliberate: `potential` is new, so a struct literal naming it would not
    /// compile on a tree that predates the field — and this project requires a
    /// regression test to be *run* against the unfixed code. `PlayerDef` has no
    /// `deny_unknown_fields`, so the old tree ignores the key and these tests
    /// fail on behaviour rather than failing to build.
    pub(super) fn player_def_from_json(
        value: serde_json::Value,
    ) -> super::super::package::PlayerDef {
        serde_json::from_value(value).expect("the fixture deserializes")
    }

    pub(super) fn generate_from_json(value: serde_json::Value, opening_year: u32) -> Player {
        generate_from_json_drawing_from(value, opening_year, &mut crate::seed::rng_from_u64(597))
    }

    /// [`generate_from_json`] drawing from `rng`, for a test that generates the same player many
    /// times and needs each to roll different dice.
    pub(super) fn generate_from_json_drawing_from(
        value: serde_json::Value,
        opening_year: u32,
        rng: &mut impl rand::Rng,
    ) -> Player {
        let names_def = super::super::definitions::default_names_definition();
        generate_player_from_def(
            &player_def_from_json(value),
            "club-id",
            opening_year,
            &names_def,
            rng,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::fixtures::{
        generate_from_json, generate_from_json_drawing_from, player_def_from_json,
    };
    use super::*;

    /// Given staff authored with and without a `knownAs` name (#557)
    /// When they are generated
    /// Then the one with it is displayed by it, keeping the real name, and the other by first and last.
    #[test]
    fn authored_staff_are_displayed_by_what_they_are_called() {
        let names_def = super::super::definitions::default_names_definition();
        let generate = |value: serde_json::Value| {
            let def: super::super::package::StaffDef = serde_json::from_value(value).unwrap();
            generate_staff_from_authored_def(
                &def,
                Some("club-id"),
                2026,
                &names_def,
                &mut crate::seed::rng_from_u64(597),
                UNATTACHED_STAFF_REPUTATION,
            )
        };

        let pep = generate(serde_json::json!({
            "id": "pep", "firstName": "Josep", "lastName": "Guardiola i Sala",
            "knownAs": "Pep Guardiola", "role": "AssistantManager",
        }));
        let plain = generate(serde_json::json!({
            "id": "alice", "firstName": "Alice", "lastName": "Coach", "role": "Coach",
        }));

        assert_eq!(pep.display_name, "Pep Guardiola");
        assert_eq!(pep.full_name(), "Josep Guardiola i Sala");
        assert_eq!(plain.display_name, "Alice Coach");
    }

    /// Given a date of birth that validation would have refused, reaching generation anyway (#594).
    ///       "1990" is chosen because its first four characters read as a year: only the date check
    ///       keeps it from being stored as the date
    /// When the player is generated
    /// Then it is treated as if none were written (here, the authored age decides), not read as
    ///      a year or as "24 years before the opening", the invented value it used to become.
    #[test]
    fn an_unreadable_date_of_birth_is_not_replaced_by_an_invented_age() {
        let player = generate_from_json(
            serde_json::json!({
                "id": "p", "firstName": "A", "lastName": "B", "club": "club-id",
                "nationality": "ENG", "position": "Striker",
                "dateOfBirth": "1990", "age": 31, "overall": 60,
            }),
            2026,
        );

        assert_eq!(
            player.date_of_birth, "1995-01-01",
            "{:?}",
            player.date_of_birth
        );
    }

    /// Given staff authored with a date of birth validation would have refused ("1990" reads as a
    ///       year but is not a date), and an age
    /// When they are generated
    /// Then the age decides and the stored date is a real one, as for a player.
    #[test]
    fn an_unreadable_staff_date_of_birth_is_not_replaced_by_an_invented_age() {
        use rand::SeedableRng;
        let names_def = super::super::definitions::default_names_definition();
        let def: super::super::package::StaffDef = serde_json::from_value(serde_json::json!({
            "id": "coach-1", "firstName": "A", "lastName": "B", "role": "Coach",
            "dateOfBirth": "1990", "age": 31,
        }))
        .unwrap();

        let staff = generate_staff_from_authored_def(
            &def,
            Some("club-id"),
            2026,
            &names_def,
            &mut rand::rngs::StdRng::seed_from_u64(7),
            UNATTACHED_STAFF_REPUTATION,
        );

        assert_eq!(staff.date_of_birth, "1995-01-01");
    }

    /// The rating of 100 players authored at `overall`, one per seed.
    fn ovrs_of_authored(overall: u8, position: &str) -> Vec<u8> {
        use rand::SeedableRng;
        let names_def = super::super::definitions::default_names_definition();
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

    /// An authored ceiling is the author's to set.
    ///
    /// A package could set a player's current ability but never their ceiling —
    /// it was always rolled from `ovr` and age, so a modder could write a
    /// 17-year-old at 55 but not say that he becomes a 92.
    #[test]
    fn an_authored_potential_is_kept() {
        let player = generate_from_json(
            serde_json::json!({
                "id": "wonder-kid",
                "firstName": "Wonder",
                "lastName": "Kid",
                "club": "club-id",
                "nationality": "ENG",
                "position": "Striker",
                "dateOfBirth": "2009-01-01",
                "overall": 55,
                "potential": 92,
            }),
            2026,
        );

        assert_eq!(player.potential, 92, "the authored ceiling was overwritten");
    }

    /// The same, for the author who specifies attributes rather than an overall.
    #[test]
    fn an_authored_potential_is_kept_in_attributes_mode() {
        let player = generate_from_json(
            serde_json::json!({
                "id": "precise-kid",
                "firstName": "Precise",
                "lastName": "Kid",
                "club": "club-id",
                "nationality": "ENG",
                "position": "CentralMidfielder",
                "dateOfBirth": "2009-01-01",
                "attributes": {
                    "pace": 50, "stamina": 50, "strength": 50,
                    "passing": 50, "shooting": 50, "tackling": 50,
                    "dribbling": 50, "defending": 50,
                    "positioning": 50, "vision": 50, "decisions": 50,
                },
                "potential": 88,
            }),
            2026,
        );

        assert_eq!(player.potential, 88, "the authored ceiling was overwritten");
    }

    /// Omitting it keeps the roll. The back-compat guarantee for every package
    /// already in the wild.
    ///
    /// Asserted against the age bonus band rather than "non-zero and >= ovr",
    /// which a regression that simply set `potential = ovr` would also pass.
    #[test]
    fn an_omitted_potential_is_still_rolled() {
        let player = generate_from_json(
            serde_json::json!({
                "id": "ordinary-kid",
                "firstName": "Ordinary",
                "lastName": "Kid",
                "club": "club-id",
                "nationality": "ENG",
                "position": "Striker",
                "dateOfBirth": "2009-01-01",
                "overall": 55,
            }),
            2026,
        );

        // The inverse of the ceiling-first roll: an authored rating gets the headroom for his
        // age above it, from the same range a generated player's ceiling is lowered by.
        let headroom = crate::player_rating::growth_headroom_range(17);
        let floor = player.ovr.saturating_add(*headroom.start()).min(99);
        let ceiling = player.ovr.saturating_add(*headroom.end()).min(99);
        assert!(
            (floor..=ceiling).contains(&player.potential),
            "a 17-year-old's rolled ceiling should sit {floor}..={ceiling}, got {}",
            player.potential
        );
    }

    // -- authored contract, wage, value and status ---------------------------
    //
    // Built from JSON for the same reason as the tests above. The dates used here
    // are ones generation can never produce (it always ends a contract on 30 June),
    // so an unfixed tree cannot pass by coincidence.

    fn striker_json(extra: serde_json::Value) -> serde_json::Value {
        let mut base = serde_json::json!({
            "id": "authored-striker",
            "firstName": "Authored",
            "lastName": "Striker",
            "club": "club-id",
            "nationality": "ENG",
            "position": "Striker",
            "dateOfBirth": "1990-05-01",
            "overall": 70,
        });
        base.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        base
    }

    #[test]
    fn an_authored_contract_end_is_kept() {
        let player = generate_from_json(
            striker_json(serde_json::json!({ "contractEnd": "2031-03-15" })),
            2026,
        );

        assert_eq!(player.contract_end(), Some("2031-03-15"));
        assert_eq!(
            player.contract_start(),
            None,
            "no start was authored, and one is given when the career opens, not here"
        );
    }

    /// A length resolves against the year the career opens in, which is what lets a
    /// package written for one era be played in another without every contract
    /// having already run out.
    #[test]
    fn a_contract_length_counts_from_the_opening_year() {
        for (opening_year, expected_end) in [(1962, "1965-06-30"), (2026, "2029-06-30")] {
            let player = generate_from_json(
                striker_json(serde_json::json!({ "contractLength": 3 })),
                opening_year,
            );

            assert_eq!(
                player.contract_end(),
                Some(expected_end),
                "a 3-year length opened in {opening_year}"
            );
            assert_eq!(player.contract_start(), None);
        }
    }

    /// Given a player whose new contract length is agreed
    /// When the real signing or generation entry point completes
    /// Then the calculated employment contract ends on 30 June.
    #[test]
    fn a_contract_length_counts_from_an_authored_start() {
        let player = generate_from_json(
            striker_json(serde_json::json!({
                "contractStart": "2024-01-15",
                "contractLength": 2,
            })),
            2026,
        );

        assert_eq!(player.contract_start(), Some("2024-01-15"));
        assert_eq!(player.contract_end(), Some("2026-06-30"));
    }

    /// A start alone is half an interval. Rather than invent an end date, the engine
    /// rolls a length the way it always has, counted from the author's start, so the
    /// interval is whole and the start is the author's.
    /// Given a player whose new contract length is agreed
    /// When the real signing or generation entry point completes
    /// Then the calculated employment contract ends on 30 June.
    #[test]
    fn a_start_with_no_end_keeps_the_start_and_rolls_a_length_from_it() {
        let player = generate_from_json(
            striker_json(serde_json::json!({ "contractStart": "2024-01-15" })),
            2026,
        );

        assert_eq!(player.contract_start(), Some("2024-01-15"));
        let end = player.contract_end().expect("an end was rolled");
        assert!(end > "2024-01-15", "ended {end}, not after the start");
        assert!(
            end <= "2029-06-30",
            "{end} is more than five years from the start"
        );
        assert!(
            end.ends_with("-06-30"),
            "{end}: the calculated contract should end on 30 June"
        );
    }

    #[test]
    fn an_authored_wage_and_value_are_kept() {
        let player = generate_from_json(
            striker_json(serde_json::json!({ "wage": 12_345, "value": 9_000_000 })),
            2026,
        );

        assert_eq!(player.wage(), 12_345);
        assert_eq!(player.market_value, 9_000_000);
    }

    /// Omit the wage and it is sized from the value the player actually ends up
    /// with, not from a value the author replaced.
    #[test]
    fn an_omitted_wage_follows_an_authored_value() {
        let player = generate_from_json(
            striker_json(serde_json::json!({ "value": 4_000_000 })),
            2026,
        );

        assert_eq!(player.market_value, 4_000_000);
        assert_eq!(
            player.wage(),
            4_000_000 / 200,
            "wage should be sized from the authored value"
        );
    }

    /// Zero is a value, not an absence. A `0` that fell back to the roll would make
    /// it impossible to author a player on no wage or with no condition.
    #[test]
    fn an_explicit_zero_survives() {
        let player = generate_from_json(
            striker_json(serde_json::json!({ "wage": 0, "condition": 0, "morale": 0 })),
            2026,
        );

        assert_eq!(player.wage(), 0);
        assert_eq!(player.condition, 0);
        assert_eq!(player.morale, 0);
    }

    #[test]
    fn authored_status_and_identity_fields_are_kept() {
        let player = generate_from_json(
            striker_json(serde_json::json!({
                "condition": 64,
                "morale": 51,
                "weakFoot": 4,
                "alternatePositions": ["LeftWinger"],
                "careerHistory": [
                    { "season": 2019, "teamName": "Juventus",
                      "appearances": 30, "goals": 10, "assists": 5 },
                    { "season": 2020, "teamId": "club-x", "teamName": "Club X",
                      "appearances": 12, "goals": 1, "assists": 2 },
                ],
            })),
            2026,
        );

        assert_eq!(player.condition, 64);
        assert_eq!(player.morale, 51);
        assert_eq!(player.weak_foot, 4);
        assert_eq!(player.alternate_positions, vec![Position::LeftWinger]);
        assert_eq!(player.career.len(), 2);
        // A club that is not in the package has no id, and keeps its name.
        assert_eq!(player.career[0].team_id, "");
        assert_eq!(player.career[0].team_name, "Juventus");
        // A package records no minutes or snapshot: 30 appearances with none recorded, not 30
        // with 0 played.
        assert_eq!(player.career[0].minutes, None);
        assert_eq!(player.career[0].goals, 10);
        assert_eq!(player.career[1].team_id, "club-x");
    }

    /// Everything here is optional, and leaving it out must change nothing: every
    /// package written before these fields existed has to generate as it always did.
    #[test]
    fn omitted_status_fields_are_still_generated() {
        let player = generate_from_json(striker_json(serde_json::json!({})), 2026);

        assert!(
            (75..100).contains(&player.condition),
            "condition {}",
            player.condition
        );
        assert!(
            (40..76).contains(&player.morale),
            "morale {}",
            player.morale
        );
        assert!(player.market_value > 0);
        assert!(player.wage() >= 500);
        assert!(player.contract_end().is_some());
        assert_eq!(player.contract_start(), None);
        assert!(
            player.career.is_empty(),
            "history is not invented for an authored player here"
        );
    }

    /// An authored weak foot and alternate positions have to survive the identity
    /// upgrade that runs when a career opens and when a save loads, or they would be
    /// accepted and then silently replaced. That holds for a specific position; for
    /// a general group (Midfielder, Forward, …) the upgrade re-infers them, which is
    /// why validation refuses the fields there rather than letting them be discarded.
    #[test]
    fn an_authored_weak_foot_and_alternates_survive_the_identity_upgrade() {
        let mut player = generate_from_json(
            striker_json(serde_json::json!({
                "weakFoot": 5,
                "alternatePositions": ["LeftWinger"],
            })),
            2026,
        );

        crate::player_identity::upgrade_player_identity(&mut player, None);

        assert_eq!(
            player.weak_foot, 5,
            "the identity upgrade replaced the authored weak foot"
        );
        assert_eq!(player.alternate_positions, vec![Position::LeftWinger]);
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

    /// Authoring a ceiling for a youth prospect is the case the field exists for.
    #[test]
    fn a_youth_prospect_keeps_both_their_squad_role_and_their_ceiling() {
        let player = generate_from_json(
            serde_json::json!({
                "id": "academy-star",
                "firstName": "Academy", "lastName": "Star",
                "club": "club-id", "nationality": "ENG", "position": "AttackingMidfielder",
                "dateOfBirth": "2009-06-02",
                "overall": 58,
                "potential": 88,
                "youth": true,
            }),
            2026,
        );

        assert_eq!(player.potential, 88);
        assert_eq!(player.squad_role, domain::player::SquadRole::Youth);
    }

    /// Authoring a generational talent also authors the badge.
    ///
    /// `refresh_player_derived` awards Wonderkid from age, ceiling and headroom,
    /// so it follows from the ceiling rather than being set separately. The
    /// modding reference promises this; without a test the promise is unbacked.
    #[test]
    fn an_authored_ceiling_can_earn_the_wonderkid_trait() {
        let player = generate_from_json(
            serde_json::json!({
                "id": "generational",
                "firstName": "Gene", "lastName": "Rational",
                "club": "club-id", "nationality": "ENG", "position": "Striker",
                "dateOfBirth": "2009-01-01",
                "overall": 55,
                "potential": 92,
            }),
            2026,
        );

        assert!(
            player
                .traits
                .contains(&domain::player::PlayerTrait::Wonderkid),
            "17, ceiling 92, ovr {} — that is a wonderkid: {:?}",
            player.ovr,
            player.traits
        );
    }

    /// And only then. Otherwise every authored ceiling would earn the badge.
    #[test]
    fn an_authored_ceiling_alone_does_not_earn_the_wonderkid_trait() {
        // Old enough that the age gate refuses regardless of the ceiling.
        let veteran = generate_from_json(
            serde_json::json!({
                "id": "late-bloomer",
                "firstName": "Late", "lastName": "Bloomer",
                "club": "club-id", "nationality": "ENG", "position": "Striker",
                "dateOfBirth": "1996-01-01",
                "overall": 70,
                "potential": 95,
            }),
            2026,
        );
        assert!(
            !veteran
                .traits
                .contains(&domain::player::PlayerTrait::Wonderkid),
            "a 30-year-old is not a wonderkid whatever his ceiling: {:?}",
            veteran.traits
        );

        // Young, but the ceiling is nowhere near the elite threshold.
        let ordinary = generate_from_json(
            serde_json::json!({
                "id": "ordinary-prospect",
                "firstName": "Ordinary", "lastName": "Prospect",
                "club": "club-id", "nationality": "ENG", "position": "Striker",
                "dateOfBirth": "2009-01-01",
                "overall": 55,
                "potential": 70,
            }),
            2026,
        );
        assert!(
            !ordinary
                .traits
                .contains(&domain::player::PlayerTrait::Wonderkid),
            "a ceiling of 70 is not wonderkid territory: {:?}",
            ordinary.traits
        );
    }
}

#[cfg(test)]
mod date_tests {
    use super::{
        UNATTACHED_STAFF_REPUTATION, generate_player_from_def, generate_staff_from_authored_def,
    };
    use crate::generator::{WorldPackage, definitions::default_names_definition, validate_package};
    use crate::seed::rng_from_u64;
    use serde_json::json;

    // Package text and the date a contract writes back. A signed year can still fit ten bytes.
    const DATES: &[(&str, Option<&str>)] = &[
        ("2026-07-01", Some("2026-07-01")),
        ("2026-7-1", None),
        ("2026-7-01", None),
        ("2026-07-1", None),
        (" 2026-07-01 ", None),
        (" 2026-07-01", None),
        ("2026-07-01 ", None),
        ("2026- 7-01", Some("2026-07-01")),
        ("2024-02-29", Some("2024-02-29")),
        ("2026-02-29", None),
        ("2026-13-01", None),
        ("0000-07-01", Some("0000-07-01")),
        ("10000-07-01", None),
        ("+10000-07-01", None),
        ("-0001-07-01", None),
        ("-001-07-01", Some("-0001-07-01")),
        (" 2026-7-01", Some("2026-07-01")),
        ("2026-07-01T00:00:00Z", None),
        ("", None),
    ];

    fn package() -> WorldPackage {
        let mut package = WorldPackage::default();
        package.players.push(
            serde_json::from_value(json!({
                "id":"player", "firstName":"Pat", "lastName":"Hill", "position":"Striker", "age":31
            }))
            .unwrap(),
        );
        package.staff.push(
            serde_json::from_value(json!({
                "id":"coach", "firstName":"Lee", "lastName":"Hill", "role":"Coach", "age":41
            }))
            .unwrap(),
        );
        package
    }

    fn check_validation(package: &WorldPackage, field: &str, text: &str, entities: &[&str]) {
        let errors = validate_package(package);
        assert_eq!(errors.len(), entities.len(), "{field} {text:?}: {errors:?}");
        for entity in entities {
            assert!(
                errors.iter().any(|error| {
                    error.code == "be.error.package.invalidDate"
                        && [("entity", *entity), ("field", field), ("value", text)]
                            .iter()
                            .all(|&(key, value)| {
                                error.params.iter().any(|(k, v)| k == key && v == value)
                            })
                }),
                "{field} {text:?} for {entity}: {errors:?}"
            );
        }
    }

    fn accepted_dates() -> impl Iterator<Item = (&'static str, &'static str)> {
        DATES
            .iter()
            .filter_map(|&(text, parsed)| parsed.map(|parsed| (text, parsed)))
    }

    fn refused_dates() -> impl Iterator<Item = &'static str> {
        DATES
            .iter()
            .filter(|(_, parsed)| parsed.is_none())
            .map(|&(text, _)| text)
    }

    /// The dates of birth a player and a coach end up with when a package gives both this text.
    fn generated_birth_dates(text: &str, refused_for: &[&str]) -> (String, String) {
        let names = default_names_definition();
        let mut package = package();
        package.players[0].date_of_birth = Some(text.into());
        package.staff[0].date_of_birth = Some(text.into());
        check_validation(&package, "dateOfBirth", text, refused_for);
        let player = generate_player_from_def(
            &package.players[0],
            "club",
            2026,
            &names,
            &mut rng_from_u64(7),
        );
        let coach = generate_staff_from_authored_def(
            &package.staff[0],
            Some("club"),
            2026,
            &names,
            &mut rng_from_u64(7),
            UNATTACHED_STAFF_REPUTATION,
        );
        (player.date_of_birth, coach.date_of_birth)
    }

    // Accepted by the package check, but a player's year is read from the first four characters.
    const NO_READABLE_YEAR: [&str; 2] = ["-001-07-01", " 2026-7-01"];

    /// Given a birth text the package accepts, when a player and a coach are generated,
    /// then both keep it as it was written.
    #[test]
    fn players_and_staff_keep_the_birth_dates_the_package_accepts() {
        for (text, _) in accepted_dates().filter(|(text, _)| !NO_READABLE_YEAR.contains(text)) {
            let (player, coach) = generated_birth_dates(text, &[]);
            assert_eq!(player, text);
            assert_eq!(coach, text);
        }
    }

    /// Given an accepted birth text whose first four characters are not a year, when generated,
    /// then the coach keeps it and the player falls back to his authored age.
    #[test]
    fn a_player_also_needs_a_readable_year_in_his_birth_date() {
        for text in NO_READABLE_YEAR {
            let (player, coach) = generated_birth_dates(text, &[]);
            assert_eq!(player, "1995-01-01", "{text:?}");
            assert_eq!(coach, text);
        }
    }

    /// Given a birth text the package refuses, when generated anyway,
    /// then both fall back to their authored age.
    #[test]
    fn players_and_staff_fall_back_to_their_age_when_the_birth_date_is_refused() {
        for text in refused_dates() {
            let (player, coach) = generated_birth_dates(text, &["player", "coach"]);
            assert_eq!(player, "1995-01-01", "{text:?}");
            assert_eq!(coach, "1985-01-01", "{text:?}");
        }
    }

    fn generate(package: &WorldPackage) -> domain::player::Player {
        generate_player_from_def(
            &package.players[0],
            "club",
            2035,
            &default_names_definition(),
            &mut rng_from_u64(7),
        )
    }

    fn with_start_and_four_years(text: &str) -> WorldPackage {
        let mut package = package();
        package.players[0].contract_start = Some(text.into());
        package.players[0].contract_length = Some(4);
        package
    }

    /// Given an accepted start and a four-year term, when validated and generated,
    /// then the contract starts on the parsed date and ends on 30 June four years later.
    #[test]
    fn an_accepted_contract_start_sets_the_end_from_the_authored_length() {
        for (text, start) in accepted_dates() {
            let package = with_start_and_four_years(text);
            check_validation(&package, "contractStart", text, &[]);
            let player = generate(&package);
            assert_eq!(player.contract_start(), Some(start), "{text:?}");
            let end = match start {
                "2024-02-29" => "2028-06-30",
                "0000-07-01" => "0004-06-30",
                "-0001-07-01" => "0003-06-30",
                _ => "2030-06-30",
            };
            assert_eq!(player.contract_end(), Some(end), "{text:?}");
        }
    }

    /// Given a refused start and a four-year term, when validated and generated,
    /// then the term is discarded too and the whole generated contract stands.
    #[test]
    fn an_invalid_contract_start_discards_even_the_authored_length() {
        let rolled = generate(&package());
        for text in refused_dates() {
            let package = with_start_and_four_years(text);
            check_validation(&package, "contractStart", text, &["player"]);
            let player = generate(&package);
            assert_eq!(player.contract_start(), None, "{text:?}");
            assert_eq!(player.contract_end(), rolled.contract_end(), "{text:?}");
        }
    }

    fn with_end(text: &str) -> WorldPackage {
        let mut package = package();
        package.players[0].contract_end = Some(text.into());
        package
    }

    /// Given an accepted end alone, when validated and generated, then even one
    /// before the career opens wins over the end rolled for the same player.
    #[test]
    fn an_accepted_contract_end_wins_over_the_generated_end() {
        for (text, end) in accepted_dates() {
            let package = with_end(text);
            check_validation(&package, "contractEnd", text, &[]);
            assert_eq!(generate(&package).contract_end(), Some(end), "{text:?}");
        }
    }

    /// Given a refused end alone, when validated and generated, then the end rolled
    /// for the same player stands.
    #[test]
    fn only_an_unreadable_contract_end_gives_way_to_the_generated_end() {
        let rolled = generate(&package());
        assert!(rolled.contract_end().is_some());
        for text in refused_dates() {
            let package = with_end(text);
            check_validation(&package, "contractEnd", text, &["player"]);
            assert_eq!(
                generate(&package).contract_end(),
                rolled.contract_end(),
                "{text:?}"
            );
        }
    }
}
