pub(super) mod ability;
mod ages;
pub(super) mod attributes;
pub(super) mod names;
pub(super) mod slots;
pub(super) mod staff;

use ability::{PlayerRoll, shaped_ceiling};
use ages::roll_opening_age;
use attributes::{authored_attributes, roll_attributes};
use slots::{compute_alternate_position, jersey_number_for_slot, position_for_slot};

use domain::date::Day;
use domain::player::{Player, Position};
use rand::{Rng, RngExt};

use super::authored_player::{is_valid_date_of_birth, opening_day, resolve_authored_contract};
use super::definitions::NamesDefinition;
use crate::contracts::{contract_end_after, iso};
use crate::player_identity::{apply_authored_foot, foot_from_id};
use crate::player_rating::{
    generate_potential, move_attributes_to, natural_ovr, ovr_from_attributes,
    refresh_player_derived, roll_growth_headroom,
};
use names::{
    authored_match_name, canonicalize_generated_nationality, pick_name_from_def, resolve_def_name,
};

fn generated_contract_end(opening_year: u32, years: u32) -> Option<Day> {
    contract_end_after(opening_day(opening_year)?, years)
}

/// How many years a contract nobody wrote runs: the older the player, the shorter. Every player
/// a new world is made of asks here, whether the game made him up or a package left his contract
/// out.
fn roll_contract_years(age: u32, rng: &mut impl Rng) -> u32 {
    match age {
        ..=21 => rng.random_range(3..6),
        22..=27 => rng.random_range(2..5),
        28..=31 => rng.random_range(2..4),
        _ if rng.random_range(0..100) < 40 => 1,
        _ => 2,
    }
}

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

fn roll_birth(
    index: usize,
    opening_year: u32,
    roll: PlayerRoll,
    rng: &mut impl Rng,
) -> (u32, String) {
    let age = roll.age.unwrap_or_else(|| roll_opening_age(index, rng));
    let birth_year = opening_year.saturating_sub(age);
    let birth_month = rng.random_range(1..13);
    let birth_day = rng.random_range(1..29);
    let dob = format!("{:04}-{:02}-{:02}", birth_year, birth_month, birth_day);
    (age, dob)
}

/// A generated player for squad slot `index`. `roll` says how he is rolled beyond the slot: his
/// age (`None` draws it from the slot, see [`roll_opening_age`]) and the bell of his ceiling.
/// `PlayerRoll::unscaled(None)` is the opening's bell with the slot's age.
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

    let (age, dob) = roll_birth(index, opening_year, roll, rng);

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
    let contract_end = generated_contract_end(opening_year, roll_contract_years(age, rng));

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
    if is_gk {
        player.footedness = foot_from_id(&player.id);
    }

    player
}

/// Age changes the draws for growth and contract length. Keep the original draw in the
/// world's stream so the keeper's experience cannot change who else joins the club.
pub(super) fn put_keeper_in_his_prime(
    keeper: &mut Player,
    slot: usize,
    opening_year: u32,
    roll: PlayerRoll,
    names_def: &NamesDefinition,
) {
    let mut rng = crate::seed::rng_from_key(&format!("opening-keeper/{}", keeper.id));
    let age = rng.random_range(26..=30);
    let mut prime = generate_random_player_from_def(
        keeper.team_id.as_deref().unwrap_or_default(),
        slot,
        &keeper.nationality,
        opening_year,
        roll.for_first_keeper(age),
        names_def,
        &mut rng,
    );
    prime.id = std::mem::take(&mut keeper.id);
    prime.footedness = keeper.footedness;
    prime.match_name = std::mem::take(&mut keeper.match_name);
    prime.full_name = std::mem::take(&mut keeper.full_name);
    prime.condition = keeper.condition;
    prime.morale = keeper.morale;
    prime.transfer_listed = keeper.transfer_listed;
    prime.loan_listed = keeper.loan_listed;
    *keeper = prime;
}

// ---------------------------------------------------------------------------
// Authored players (world packages)
// ---------------------------------------------------------------------------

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

/// The ability an authored player gets when they declare neither `overall` nor
/// an `attributes` block.
///
/// Shared with `package`'s potential validation on purpose: that check has to
/// compare against the ability generation will actually use, and a second copy
/// of this number would let a package validate and then be generated against a
/// different floor.
pub(super) const DEFAULT_AUTHORED_OVERALL: u8 = 65;

fn apply_authored_profile(player: &mut Player, def: &super::package::PlayerDef) {
    if !def.alternate_positions.is_empty() {
        player.alternate_positions = def.alternate_positions.clone();
    }
    if let Some(foot) = &def.footedness {
        apply_authored_foot(player, super::listed_values::read_footedness(foot));
    } else if player.position == Position::Goalkeeper {
        player.footedness = foot_from_id(&player.id);
    }
    if let Some(weak_foot) = def.weak_foot {
        player.weak_foot = weak_foot;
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
}

/// Convert a hand-authored [`PlayerDef`](super::package::PlayerDef) into a full
/// player for `team_id`. Ability comes from an explicit `attributes` block or is
/// generated around `overall`; identity falls back to the name pools when not
/// given.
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

    let attributes = authored_attributes(def, rng);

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
    // Rolled whether or not a contract was authored, so writing one for a player leaves
    // everyone generated after him the same.
    let contract_years = roll_contract_years(age, rng);
    let rolled_end = generated_contract_end(opening_year, contract_years);
    // Validation is what tells an author their contract cannot be resolved. Generation
    // never panics on one and falls back to the roll, as it would for no contract.
    let authored_contract =
        resolve_authored_contract(def, opening_year, contract_years).unwrap_or_default();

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
    player.protected_from_leaving = true;
    // An authored photo is write-only metadata unless it is copied onto the
    // domain player: `PlayerAvatar` renders `media.face`, and the procedural
    // portrait generator stands down whenever it is set.
    player.media.face = def
        .photo
        .as_ref()
        .map(|photo| photo.trim().to_string())
        .filter(|photo| !photo.is_empty());
    player.market_value = market_value;
    player.authored_value = def.value.map(|value| domain::player::AuthoredValue {
        value,
        worth_at_start: 0,
    });
    player.stage_wage(wage);
    player.stage_contract_start(authored_contract.start.map(iso));
    player.stage_contract_end(authored_contract.end.or(rolled_end).map(iso));
    player.condition = def.condition.unwrap_or_else(|| rng.random_range(75..100));
    player.morale = def.morale.unwrap_or_else(|| rng.random_range(40..76));
    // The potential roll uses the original position even when a written foot
    // lets us settle a more specific position before the career opens.
    player.potential = def
        .potential
        .unwrap_or_else(|| generate_potential(natural_ovr(&player).round() as u8, age, rng));
    apply_authored_profile(&mut player, def);
    refresh_player_derived(
        &mut player,
        domain::age::season_midpoint(current_year as i32),
    );
    player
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
    use super::fixtures::{generate_from_json, generate_from_json_drawing_from};
    use super::*;

    /// Given an opening year at the edge of the calendar, when rolling a contract, then an impossible end is absent.
    #[test]
    fn a_generated_contract_cannot_run_beyond_the_calendar() {
        assert_eq!(generated_contract_end(Day::MAX.year() as u32, 1), None);
    }

    /// Given a two year deal, when a player is generated, then it ends on the second June after the opening year.
    #[test]
    fn a_generated_contract_ends_in_june_of_the_target_year() {
        assert_eq!(
            generated_contract_end(2026, 2).unwrap().to_iso(),
            "2028-06-30"
        );
    }

    /// Given players the game makes up and package players whose contract nobody wrote, on both
    ///       sides of every age where the length changes,
    /// When many of each are generated,
    /// Then both get the same contract lengths for their age.
    #[test]
    fn package_and_made_up_players_of_one_age_get_the_same_contract_lengths() {
        const OPENING_YEAR: u32 = 2026;
        let names = crate::generator::definitions::default_names_definition();
        let mut rng = crate::seed::rng_from_u64(594);
        let years_of = |player: &Player| {
            let end = player.contract_end().expect("a contract was rolled");
            end[..4].parse::<u32>().expect("a year") - OPENING_YEAR
        };

        for (age, lengths) in [
            (17, vec![3, 4, 5]),
            (21, vec![3, 4, 5]),
            (22, vec![2, 3, 4]),
            (27, vec![2, 3, 4]),
            (28, vec![2, 3]),
            (31, vec![2, 3]),
            (32, vec![1, 2]),
            (38, vec![1, 2]),
        ] {
            let mut made_up = std::collections::BTreeSet::new();
            let mut from_package = std::collections::BTreeSet::new();
            for _ in 0..100 {
                let roll = PlayerRoll {
                    age: Some(age),
                    ..PlayerRoll::default()
                };
                made_up.insert(years_of(&generate_random_player_from_def(
                    "club",
                    10,
                    "ENG",
                    OPENING_YEAR,
                    roll,
                    &names,
                    &mut rng,
                )));
                from_package.insert(years_of(&generate_from_json_drawing_from(
                    striker_json(serde_json::json!({
                        "dateOfBirth": format!("{}-05-01", OPENING_YEAR - age),
                    })),
                    OPENING_YEAR,
                    &mut rng,
                )));
            }

            assert_eq!(Vec::from_iter(made_up), lengths, "made up, aged {age}");
            assert_eq!(
                Vec::from_iter(from_package),
                lengths,
                "from a package, aged {age}"
            );
        }
    }

    /// Given players of 32 or more, When their contract lengths are rolled,
    /// Then about four in ten get one year and the others two.
    #[test]
    fn fewer_than_half_of_the_veterans_get_a_single_year() {
        let mut rng = crate::seed::rng_from_u64(594);
        let single_years = (0..10_000)
            .filter(|_| roll_contract_years(34, &mut rng) == 1)
            .count();

        assert!((3_800..=4_200).contains(&single_years), "{single_years}");
    }

    /// Given a slot kept for a youngster and one that is not, and an age the caller has fixed,
    /// When a player is generated for the slot,
    /// Then he is that age: the slot's own draw of ages is not made.
    #[test]
    fn a_player_whose_age_the_caller_fixed_is_that_age() {
        let names = crate::generator::definitions::default_names_definition();
        let mut rng = crate::seed::rng_from_u64(869);
        for (slot, age) in [(10, 14), (10, 40), (15, 14), (15, 40)] {
            let roll = PlayerRoll {
                age: Some(age),
                ..PlayerRoll::default()
            };
            let player =
                generate_random_player_from_def("club", slot, "ENG", 2026, roll, &names, &mut rng);

            assert_eq!(
                birth_year_of(&player.date_of_birth),
                Some(2026 - age),
                "slot {slot}"
            );
        }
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

    /// Given the same young defender and seed, When only his preferred foot is written,
    /// Then the position, ratings and next draw match the usual career upgrade.
    #[test]
    fn writing_a_foot_leaves_the_position_ratings_and_next_draw_alone() {
        let mut attributes = crate::test_support::uniform_attributes(60);
        attributes.pace = 85;
        attributes.stamina = 85;
        let mut def = serde_json::json!({
            "id": "back-0", "name": "Player A", "nationality": "ENG",
            "position": "Defender", "age": 17, "attributes": attributes
        });
        let mut baseline = crate::seed::rng_from_u64(1924);
        let mut rng = crate::seed::rng_from_u64(1924);
        let mut ordinary = generate_from_json_drawing_from(def.clone(), 2027, &mut baseline);
        let group_rating = ordinary.ovr;
        crate::player_identity::upgrade_player_identity(&mut ordinary, None);
        assert_ne!(ordinary.ovr, group_rating);
        def["footedness"] = serde_json::json!("Both");
        let written = generate_from_json_drawing_from(def, 2027, &mut rng);
        assert_eq!(written.natural_position, ordinary.natural_position);
        assert_eq!(written.alternate_positions, ordinary.alternate_positions);
        assert_eq!(written.ovr, ordinary.ovr);
        assert_eq!(written.potential, ordinary.potential);
        assert_eq!(rng.next_u64(), baseline.next_u64());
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

    /// Given players whose foot is written as each of the game's own, and two written otherwise
    /// When they are generated
    /// Then each of the game's own is that foot and the others are right-footed.
    #[test]
    fn a_foot_the_game_does_not_know_makes_a_right_footed_player() {
        use domain::player::Footedness;
        for (written, foot) in [
            ("Left", Footedness::Left),
            ("Right", Footedness::Right),
            ("Both", Footedness::Both),
            ("left", Footedness::Right),
            ("", Footedness::Right),
        ] {
            let player = generate_from_json(
                striker_json(serde_json::json!({ "footedness": written })),
                2026,
            );

            assert_eq!(player.footedness, foot, "{written:?}");
        }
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

    /// Given a player of 36 in a career that opens in 2026, with a contract start and no end: one
    ///       two years before the career, one two years after
    /// When he is generated many times
    /// Then his start is kept, and the one or two years a player of his age gets count from the
    ///      later of the two, so the contract is never over before the career begins
    #[test]
    fn a_start_with_no_end_is_kept_and_leaves_him_the_years_of_his_age() {
        let mut rng = crate::seed::rng_from_u64(594);
        for (start, ends) in [
            ("2024-01-15", ["2027-06-30", "2028-06-30"]),
            ("2028-01-15", ["2029-06-30", "2030-06-30"]),
        ] {
            let mut rolled = std::collections::BTreeSet::new();
            for _ in 0..50 {
                let player = generate_from_json_drawing_from(
                    striker_json(serde_json::json!({ "contractStart": start })),
                    2026,
                    &mut rng,
                );
                assert_eq!(player.contract_start(), Some(start));
                rolled.insert(player.contract_end().expect("an end was rolled").to_owned());
            }

            assert_eq!(Vec::from_iter(rolled), ends, "started {start}");
        }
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

    /// Given a package player with a value of 0 and one with no value
    /// When both are generated
    /// Then the 0 is remembered as the author's price, and the other has none to remember
    #[test]
    fn only_a_written_value_is_remembered_as_the_authors() {
        let priced = |extra| generate_from_json(striker_json(extra), 2026).authored_value;

        assert_eq!(
            priced(serde_json::json!({ "value": 0 })),
            Some(domain::player::AuthoredValue::default())
        );
        assert_eq!(priced(serde_json::json!({})), None);
    }

    /// Given a package player of 36 rated 70, priced at 3,840,000: what the formula gives someone of
    ///       24 to 28 rated 80, so his price alone does not show that an author set it
    /// When the career opens, and his values are updated with nothing about him changed
    /// Then the price is still his author's, not the 980,000 the formula gives him
    #[test]
    fn a_written_value_the_formula_could_give_is_still_the_authors() {
        let player = generate_from_json(
            striker_json(serde_json::json!({ "value": 3_840_000 })),
            2026,
        );
        assert_eq!(
            player.authored_value,
            Some(domain::player::AuthoredValue {
                value: 3_840_000,
                worth_at_start: 0,
            })
        );
        let mut game = crate::test_support::game_with_user_at_user(vec![], vec![player]);
        let today = game.clock.today();
        crate::player_rating::refresh_player_derived(&mut game.players[0], today);

        crate::contracts::remember_authored_values(&mut game);
        crate::contracts::refresh_market_values(&mut game);

        assert_eq!(game.players[0].market_value, 3_840_000);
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
    use super::generate_player_from_def;
    use super::staff::generate_staff_from_authored_def;
    use crate::generator::staff_wages::UNATTACHED_STAFF_REPUTATION;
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
