//! Builders shared by `ofm_core`'s unit tests.
//!
//! `PlayerAttributes` has nineteen fields and no `Default` — deliberately, because an all-zero
//! player is a nonsense one and a test that builds it silently. So every test module that needs a
//! player has written its own `default_attrs()`, and there are thirteen of them in this crate,
//! each a copy of the same nineteen lines.
//!
//! This is that helper, once. New tests use it; the thirteen existing copies are reported under
//! epic #589 rather than migrated here, which would put a crate-wide sweep inside an unrelated fix.

use domain::player::PlayerAttributes;

/// Every attribute at `value`. Enough for any test that needs a player who exists and is not
/// remarkable — squad selection, strength averages, carry-back.
pub(crate) fn uniform_attributes(value: u8) -> PlayerAttributes {
    PlayerAttributes {
        pace: value,
        stamina: value,
        strength: value,
        agility: value,
        passing: value,
        shooting: value,
        tackling: value,
        dribbling: value,
        defending: value,
        positioning: value,
        vision: value,
        decisions: value,
        composure: value,
        aggression: value,
        teamwork: value,
        leadership: value,
        handling: value,
        reflexes: value,
        aerial: value,
    }
}

/// A club with id, name and short name `id`, lining up in a 4-4-2.
pub(crate) fn club_in_442(id: &str) -> domain::team::Team {
    let mut team = domain::team::Team::new(
        id.into(),
        id.into(),
        id.into(),
        "ENG".into(),
        "Town".into(),
        "Ground".into(),
        10_000,
    );
    team.formation = "4-4-2".into();
    team
}

/// A senior player at `club_id`, a natural `position`, with every attribute and his OVR at `rating`.
pub(crate) fn rated_player(
    id: &str,
    club_id: &str,
    position: domain::player::Position,
    rating: u8,
) -> domain::player::Player {
    let mut player = domain::player::Player::new(
        id.into(),
        id.into(),
        id.into(),
        "1995-01-01".into(),
        "ENG".into(),
        position,
        uniform_attributes(rating),
    );
    player.team_id = Some(club_id.into());
    player.ovr = rating;
    player
}

/// Eleven naturals for the 4-4-2's slots at `club_id`, rated `rating`, named `{prefix}0..10`.
pub(crate) fn natural_eleven(
    prefix: &str,
    club_id: &str,
    rating: u8,
) -> Vec<domain::player::Player> {
    crate::player_rating::formation_slots("4-4-2")
        .into_iter()
        .enumerate()
        .map(|(index, slot)| rated_player(&format!("{prefix}{index}"), club_id, slot, rating))
        .collect()
}

/// Fifteen seniors for `club_id`, the squad floor's number in each group, with room to grow: a
/// natural eleven rated 65 named `{club_id}-xi0..10`, and a spare per group rated 60 named
/// `{club_id}-spare0..3`.
pub(crate) fn squad_of_fifteen(club_id: &str) -> Vec<domain::player::Player> {
    use domain::player::Position;
    let spares = [
        Position::Goalkeeper,
        Position::Defender,
        Position::Midfielder,
        Position::Forward,
    ];
    let mut squad = natural_eleven(&format!("{club_id}-xi"), club_id, 65);
    for (index, position) in spares.into_iter().enumerate() {
        squad.push(rated_player(
            &format!("{club_id}-spare{index}"),
            club_id,
            position,
            60,
        ));
    }
    for player in &mut squad {
        player.potential = 95;
    }
    squad
}

/// A game on 1 Sep 2026 whose user manages club "user"; every other club is the AI's.
pub(crate) fn game_with_user_at_user(
    teams: Vec<domain::team::Team>,
    players: Vec<domain::player::Player>,
) -> crate::game::Game {
    use chrono::TimeZone;
    let mut manager = domain::manager::Manager::new(
        "mgr".into(),
        "A".into(),
        "B".into(),
        "1980-01-01".into(),
        "ENG".into(),
    );
    manager.hire("user".into());
    let clock = crate::clock::GameClock::new(
        chrono::Utc
            .with_ymd_and_hms(2026, 9, 1, 12, 0, 0)
            .single()
            .unwrap_or_default(),
    );
    crate::game::Game::new(clock, manager, teams, players, vec![], vec![])
}

/// A World Cup still to be played from `kickoff`, with these players in one of its squads.
pub(crate) fn pick_for_a_world_cup(
    game: &mut crate::game::Game,
    player_ids: &[&str],
    kickoff: domain::date::Day,
) {
    let mut nation =
        domain::national_team::NationalTeam::new("nt".into(), "nt".into(), "NT".into(), None);
    nation.squad_player_ids = player_ids.iter().map(|id| id.to_string()).collect();
    game.national_teams.push(nation);
    let mut cup = crate::schedule::generate_league(
        "World Cup",
        kickoff.year() as u32,
        &["nt".into(), "other".into()],
        kickoff.midnight(),
    );
    cup.id = format!("world-cup-{}", kickoff.year());
    cup.kind = domain::league::CompetitionType::InternationalNation;
    cup.scope = domain::league::CompetitionScope::International;
    game.competitions.push(cup);
}
