//! Arsenal's official 2026 squad snapshot. Only random worlds use this baseline.
//! Source: https://www.arsenal.com/fixtures/men/players (retrieved 2026-12-18).
//! Academy: https://www.arsenal.com/fixtures/academy/players (retrieved 2026-12-18).
//! On-loan players are excluded; ability, wages and contracts remain generated.

use super::generation::{PlayerRoll, generate_random_player_from_def, senior_slot_for};
use super::{NamesDefinition, Player, Position, ReputationScale, Staff, Team};
use chrono::{Datelike, NaiveDate};
use domain::player::SquadRole;
use serde::Deserialize;
use std::collections::HashSet;

const SNAPSHOT: &str = include_str!("../../data/arsenal_players_2026.json");
const ACADEMY: &str = include_str!("../../data/arsenal_academy_2026.json");
const BASE_YEAR: i32 = 2026;
const INVALID_ROSTER: &str = "be.error.worldParseFailed";

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RosterPlayer {
    #[serde(default)]
    name: String,
    #[serde(default)]
    last_name: String,
    #[serde(default)]
    nationality: String,
    #[serde(default)]
    position: Position,
    #[serde(default)]
    date_of_birth: String,
    #[serde(default)]
    jersey_number: u8,
    #[serde(default)]
    photo: String,
    #[serde(default)]
    youth: bool,
}

fn build_player(
    entry: RosterPlayer,
    team: &Team,
    opening_year: u32,
    names: &NamesDefinition,
    reputations: &ReputationScale,
    rng: &mut impl rand::Rng,
) -> Result<Player, String> {
    let birth = NaiveDate::parse_from_str(&entry.date_of_birth, "%Y-%m-%d")
        .map_err(|_| INVALID_ROSTER.to_string())?;
    let age = u32::try_from(BASE_YEAR - birth.year()).map_err(|_| INVALID_ROSTER.to_string())?;
    let shifted_birth = birth
        .with_year(birth.year() + opening_year as i32 - BASE_YEAR)
        .ok_or_else(|| INVALID_ROSTER.to_string())?;
    let roll = if entry.youth {
        PlayerRoll::for_academy(team.reputation, Some(age), reputations)
    } else {
        PlayerRoll {
            age: Some(age),
            ..PlayerRoll::for_club(team.reputation, reputations)
        }
    };
    let mut player = generate_random_player_from_def(
        &team.id,
        senior_slot_for(&entry.position),
        &entry.nationality,
        opening_year,
        roll,
        names,
        rng,
    );
    player.full_name = entry.name;
    player.match_name = if entry.last_name.is_empty() {
        player.full_name.clone()
    } else {
        entry.last_name
    };
    player.date_of_birth = shifted_birth.to_string();
    player.jersey_number = Some(entry.jersey_number);
    player.media.face = (!entry.photo.is_empty()).then_some(entry.photo);
    player.squad_role = if entry.youth {
        SquadRole::Youth
    } else {
        SquadRole::Senior
    };
    Ok(player)
}

pub(super) fn apply(
    team: &mut Team,
    players: &mut Vec<Player>,
    staff: &[Staff],
    opening_year: u32,
    names: &NamesDefinition,
    reputations: &ReputationScale,
    rng: &mut impl rand::Rng,
) -> Result<(), String> {
    if team.name != "Arsenal FC" || team.football_nation != "ENG" {
        return Ok(());
    }
    let mut entries: Vec<RosterPlayer> =
        serde_json::from_str(SNAPSHOT).map_err(|_| INVALID_ROSTER.to_string())?;
    let academy: Vec<RosterPlayer> =
        serde_json::from_str(ACADEMY).map_err(|_| INVALID_ROSTER.to_string())?;
    entries.extend(academy);
    let mut roster = Vec::with_capacity(entries.len());
    for entry in entries {
        roster.push(build_player(
            entry,
            team,
            opening_year,
            names,
            reputations,
            rng,
        )?);
    }
    let mut shirts = Vec::with_capacity(roster.len());
    for player in &mut roster {
        player.jersey_number =
            crate::roster::jersey_among(shirts.iter().copied(), player.jersey_number);
        if let Some(number) = player.jersey_number {
            shirts.push(number);
        }
    }
    *players = roster;
    super::normalize_opening_contracts(players, opening_year as i32, &HashSet::new());
    crate::ai_roles::assign_squad_roles(team, players.iter());
    super::restamp_opening_wage_envelopes(team, players, staff);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::{DefinitionSources, WorldGenConfig, generate_world_data_seeded_with};
    use domain::player::SquadRole;

    const ACADEMY_NAMES: [&str; 47] = [
        "Khari Ranson",
        "Lucas Martin Nygaard",
        "Remy Mitchell",
        "Jack Porter",
        "Remi Lupinski",
        "Jack Talbot",
        "Brayden Clarke",
        "Jaden Dixon",
        "Josh Ogunnaike",
        "Elijah Upson",
        "Marcell Washington",
        "Habeeb Ogunneye",
        "Callan Hamill",
        "Josiah King",
        "Abraham Owusu-Gyasi",
        "Patrick Stachow",
        "Josh Tahou",
        "Hakeem Abubakar",
        "Elyon Mbala",
        "Daniel McCarron",
        "Marli Salmon",
        "Theo Odaji-Ukueku",
        "Angelinou Pedro",
        "Joshua Sesay",
        "Demiane Agustien",
        "Ife Ibrahim",
        "Theo Julienne",
        "Louie Copley",
        "Archie Stevens",
        "James Scanlon",
        "Gabriel Arteta",
        "Maalik Hashi",
        "Teshaun Murisa",
        "Bowen Phillips",
        "Axel Donczew",
        "Saurap Sampang",
        "Charlie Purdy",
        "Andre Harriman-Annous",
        "Evan Mooney",
        "Ceadach O'Neill",
        "Max Dowman",
        "Louis Zecevic-John",
        "Igor Tyjon",
        "Brando Bailey-Joseph",
        "Marley Frohock",
        "Emerson Nwaneri",
        "Jayden Oba",
    ];

    /// Given a random world, when Arsenal is built, then its seniors are the 23 official players.
    #[test]
    fn arsenal_opens_with_the_official_seniors_and_academy() {
        let mut config = WorldGenConfig::compact();
        config.opening_year = Some(2026);
        let world =
            generate_world_data_seeded_with(42, &config, &DefinitionSources::embedded_only());
        let club = world
            .teams
            .iter()
            .find(|team| team.name == "Arsenal FC")
            .unwrap();
        let seniors: Vec<_> = world
            .players
            .iter()
            .filter(|player| {
                player.team_id.as_deref() == Some(club.id.as_str())
                    && player.squad_role == SquadRole::Senior
            })
            .collect();
        assert_eq!(seniors.len(), 23);
        let expected = [
            "David Raya",
            "Kepa Arrizabalaga",
            "Illan Meslier",
            "William Saliba",
            "Cristhian Mosquera",
            "Ben White",
            "Piero Hincapie",
            "Gabriel",
            "Jurrien Timber",
            "Ezri Konsa",
            "Riccardo Calafiori",
            "Myles Lewis-Skelly",
            "Martin Odegaard",
            "Eberechi Eze",
            "Mikel Merino",
            "Martin Zubimendi",
            "Bruno Guimaraes",
            "Declan Rice",
            "Bukayo Saka",
            "Viktor Gyökeres",
            "Christos Tzolis",
            "Noni Madueke",
            "Kai Havertz",
        ];
        assert_eq!(
            seniors
                .iter()
                .map(|player| player.full_name.as_str())
                .collect::<std::collections::BTreeSet<_>>(),
            expected.into_iter().collect()
        );
        let shirts: Vec<_> = world
            .players
            .iter()
            .filter(|player| player.team_id.as_deref() == Some(club.id.as_str()))
            .map(|player| player.jersey_number.unwrap())
            .collect();
        assert_eq!(shirts.len(), 70);
        assert_eq!(
            shirts
                .iter()
                .collect::<std::collections::HashSet<_>>()
                .len(),
            shirts.len()
        );
        let saka = seniors
            .iter()
            .find(|player| player.full_name == "Bukayo Saka")
            .unwrap();
        assert_eq!(saka.date_of_birth, "2001-09-05");
        assert_eq!(saka.nationality, "ENG");
        assert_eq!(saka.jersey_number, Some(7));
        assert_eq!(
            saka.media.face.as_deref(),
            Some("/player-faces/arsenal/73388.png")
        );
        assert!(
            !seniors
                .iter()
                .any(|player| player.full_name == "Ethan Nwaneri")
        );
        assert!(
            world
                .players
                .iter()
                .any(|player| player.team_id.as_deref() == Some(club.id.as_str())
                    && player.squad_role == SquadRole::Youth)
        );
    }

    /// Given a career in 2036, when Arsenal is built, then birthdays shift ten years with player ages preserved.
    #[test]
    fn arsenal_birth_years_follow_the_career_opening_year() {
        let mut config = WorldGenConfig::compact();
        config.opening_year = Some(2036);
        let world =
            generate_world_data_seeded_with(42, &config, &DefinitionSources::embedded_only());
        let saka = world
            .players
            .iter()
            .find(|player| player.full_name == "Bukayo Saka")
            .unwrap();
        assert_eq!(saka.date_of_birth, "2011-09-05");
        let arteta = world
            .players
            .iter()
            .find(|player| player.full_name == "Gabriel Arteta")
            .unwrap();
        assert_eq!(arteta.date_of_birth, "2019-06-08");
    }

    /// Given Arsenal's official Academy list, when a world opens, then all 47 replace the random academy.
    #[test]
    fn arsenal_opens_with_the_official_academy_including_overage_players() {
        let mut config = WorldGenConfig::compact();
        config.opening_year = Some(2026);
        let world =
            generate_world_data_seeded_with(42, &config, &DefinitionSources::embedded_only());
        let club = world
            .teams
            .iter()
            .find(|team| team.name == "Arsenal FC")
            .unwrap();
        let academy: Vec<_> = world
            .players
            .iter()
            .filter(|player| {
                player.team_id.as_deref() == Some(club.id.as_str())
                    && player.squad_role == SquadRole::Youth
            })
            .collect();
        assert_eq!(academy.len(), 47);
        assert_eq!(
            academy
                .iter()
                .map(|player| player.full_name.as_str())
                .collect::<std::collections::BTreeSet<_>>(),
            ACADEMY_NAMES.into_iter().collect()
        );
        for name in [
            "Remy Mitchell",
            "Patrick Stachow",
            "Gabriel Arteta",
            "Elyon Mbala",
            "Max Dowman",
        ] {
            assert!(
                academy.iter().any(|player| player.full_name == name),
                "missing {name}"
            );
        }
        let arteta = academy
            .iter()
            .find(|player| player.full_name == "Gabriel Arteta")
            .unwrap();
        assert_eq!(arteta.nationality, "ES");
        assert_eq!(arteta.date_of_birth, "2009-06-08");
        let mbala = academy
            .iter()
            .find(|player| player.full_name == "Elyon Mbala")
            .unwrap();
        assert_eq!(
            mbala.media.face.as_deref(),
            Some("/player-faces/arsenal/87562.svg")
        );
        assert!(academy.iter().all(|player| player.media.face.is_some()));
    }
}
