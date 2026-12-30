use super::names::pick_name_from_def;
use super::{birth_year_of, seeded_id};
use crate::generator::authored_player::is_valid_date_of_birth;
use crate::generator::definitions::NamesDefinition;
use crate::generator::staff_wages::{UNATTACHED_STAFF_REPUTATION, assign_generated_staff_wage};
use domain::staff::{Staff, StaffRole};
use rand::{Rng, RngExt};

pub(in crate::generator) fn generate_random_staff_from_def(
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

    let attributes = crate::generator::staff_bell::club_staff_attributes(&role, rng);

    let mut s = Staff::new(seeded_id(rng), first_name, last_name, dob, role, attributes);
    s.nationality = nationality.to_string();
    s.team_id = Some(team_id.to_string());
    assign_generated_staff_wage(&mut s, club_reputation);
    s
}

pub(in crate::generator) fn generate_random_staff_unattached_from_def(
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
    let attributes = crate::generator::staff_bell::club_staff_attributes(&role, rng);

    let mut s = Staff::new(seeded_id(rng), first_name, last_name, dob, role, attributes);
    s.nationality = nationality.to_string();
    crate::football_identity::initialize_unattached_staff_identity(&mut s);
    assign_generated_staff_wage(&mut s, UNATTACHED_STAFF_REPUTATION);
    s
}

// ---------------------------------------------------------------------------
// Authored staff (world packages)
// ---------------------------------------------------------------------------

/// Convert a hand-authored [`crate::generator::package::StaffDef`] into a domain [`Staff`].
/// Fills any missing fields (id, dob, attributes) with sensible random defaults.
pub(in crate::generator) fn generate_staff_from_authored_def(
    def: &crate::generator::package::StaffDef,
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

/// Generate a random unemployed manager (no team) using the provided name pool.
/// Used to top up the unemployed manager market when below the seasonal floor.
pub(in crate::generator) fn generate_random_unemployed_manager(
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
mod tests {
    use super::*;

    /// Given staff authored with and without a `knownAs` name (#557)
    /// When they are generated
    /// Then the one with it is displayed by it, keeping the real name, and the other by first and last.
    #[test]
    fn authored_staff_are_displayed_by_what_they_are_called() {
        let names_def = crate::generator::definitions::default_names_definition();
        let generate = |value: serde_json::Value| {
            let def: crate::generator::package::StaffDef = serde_json::from_value(value).unwrap();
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

    /// Given staff authored with a date of birth validation would have refused ("1990" reads as a
    ///       year but is not a date), and an age
    /// When they are generated
    /// Then the age decides and the stored date is a real one, as for a player.
    #[test]
    fn an_unreadable_staff_date_of_birth_is_not_replaced_by_an_invented_age() {
        use rand::SeedableRng;
        let names_def = crate::generator::definitions::default_names_definition();
        let def: crate::generator::package::StaffDef = serde_json::from_value(serde_json::json!({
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
}
