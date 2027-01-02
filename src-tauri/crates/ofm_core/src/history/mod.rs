//! The seasons before a career starts: the last three, played by the match engine, and the older ones,
//! of which only each league's table is made up. What they leave on the clubs, managers and players, and
//! the rivalries they start.

#[cfg(test)]
mod career_tests;
mod managers;
mod played;
mod progress;
mod reopened;
mod rivalries;
mod season_records;
mod tables;

pub(crate) use managers::credit_managers_with_the_past;
pub use played::{play_on_a_copy, play_past_seasons};
pub(crate) use reopened::forget_seasons_still_open;
pub use season_records::SeasonRecords;

use crate::game::Game;
use crate::stable_hash::stable_hash;
use crate::turn::missed_days::Progress;
use domain::league::StandingEntry;
use rivalries::{first_and_second, update_historical_rivalries};
use std::num::NonZero;
use std::thread::available_parallelism;
use tables::{simulate_past_tables, upsert_team_history};

/// How many of the seasons before a career are played. It is what the player waits for as his world is
/// built.
const PLAYED_SEASONS: u32 = 3;

/// A number below `modulo` picked from what `key` names: the same on every run and every toolchain,
/// so a world's past is too.
fn deterministic_u32(key: &str, modulo: u32) -> u32 {
    if modulo == 0 {
        return 0;
    }
    // The upper half: the low bits of the hash follow the low bits of the key's letters, so a draw
    // of two values would alternate from season to season.
    ((stable_hash(key.as_bytes(), 0) >> 32) % u64::from(modulo)) as u32
}

fn season_start_string(season: u32) -> String {
    format!("{:04}-07-01", season)
}

/// Gives the world the `depth_years` seasons before `start_year`. The last three are played, each on a
/// copy of the world as it is now, and leave the records a season of a career leaves. The older ones
/// leave tables and champions alone: nobody's goals are made up. `on_progress` hears of each day played.
///
/// The clubs' managers are given these seasons later, as a career begins
/// (`credit_managers_with_the_past`), so they have to be in post by now.
///
/// What the world arrived with is its author's and is left alone: a league season any of its clubs
/// has a record of, a player's career, a season's awards, a rivalry.
pub fn give_the_world_a_past(
    game: &mut Game,
    start_year: i32,
    depth_years: u32,
    on_progress: &mut (dyn FnMut(Progress) + Send),
) {
    let played = depth_years.min(PLAYED_SEASONS);
    fill_the_past(game, start_year, depth_years - played, played, on_progress);
}

/// The same, with tables and champions alone for every one of its seasons.
pub fn generate_past_tables(game: &mut Game, start_year: i32, depth_years: u32) {
    fill_the_past(game, start_year, depth_years, 0, &mut |_| {});
}

/// Gives the world `generated` seasons of tables, then the `played` ones up to `start_year`.
fn fill_the_past(
    game: &mut Game,
    start_year: i32,
    generated: u32,
    played: u32,
    on_progress: &mut (dyn FnMut(Progress) + Send),
) {
    if generated + played == 0 || game.teams.len() < 2 {
        return;
    }
    let first_played = start_year - played as i32;
    let first_season = first_played - generated as i32;
    game.world_history.managers_owed_from = Some(first_season as u32);
    game.world_history.first_played_season = (played > 0).then_some(first_played as u32);
    note_authored_careers(game);
    let authored = game.world_history.rivalries.clone();

    // First, so that the seasons played are the same however many older ones there are.
    let threads = available_parallelism().map_or(1, NonZero::get);
    let last_seasons = play_past_seasons(game, start_year, played, threads, on_progress);

    for (year, mut tables) in
        (first_season..first_played).zip(simulate_past_tables(game, generated as usize))
    {
        let season = year as u32;
        tables.retain(|table| !has_a_record_of(game, &table.standings, season));
        upsert_team_history(game, season, &tables);
        for table in &tables {
            if let Some(rivals) = first_and_second(&table.standings) {
                update_historical_rivalries(game, season, rivals, &authored);
            }
        }
    }
    for records in last_seasons {
        records.leave_on(game, &authored);
    }
}

/// Notes on `game` whose career its author wrote, before any past is added to it. Those players get no
/// season from us: one beside the author's could contradict it.
fn note_authored_careers(game: &mut Game) {
    game.world_history.players_with_an_authored_career = game
        .players
        .iter()
        .filter(|player| !player.career.is_empty())
        .map(|player| player.id.clone())
        .collect();
}

/// Whether a club of the table `standings` already has a record of `season`. An invented table
/// around one real row would not add up, so its whole league keeps to what it has.
fn has_a_record_of(game: &Game, standings: &[StandingEntry], season: u32) -> bool {
    game.teams.iter().any(|team| {
        team.history.iter().any(|record| record.season == season)
            && standings.iter().any(|standing| standing.team_id == team.id)
    })
}

#[cfg(test)]
mod tests {
    use super::generate_past_tables;
    use crate::{clock::GameClock, game::Game};
    use domain::date::Day;
    use domain::{
        league::League,
        manager::{Manager, ManagerCareerEntry},
        player::{CareerEntry, Player, PlayerAttributes, Position},
        staff::{Staff, StaffAttributes, StaffRole},
        team::{Team, TeamSeasonRecord},
    };

    fn sample_player_attributes(position: &Position) -> PlayerAttributes {
        let mut attributes = PlayerAttributes {
            pace: 68,
            stamina: 70,
            strength: 67,
            agility: 69,
            passing: 66,
            shooting: 64,
            tackling: 58,
            dribbling: 65,
            defending: 57,
            positioning: 64,
            vision: 65,
            decisions: 66,
            composure: 64,
            aggression: 55,
            teamwork: 68,
            leadership: 54,
            handling: 18,
            reflexes: 18,
            aerial: 55,
        };

        match position {
            Position::Goalkeeper => {
                attributes.handling = 72;
                attributes.reflexes = 74;
                attributes.aerial = 70;
                attributes.positioning = 69;
                attributes.defending = 32;
                attributes.tackling = 24;
                attributes.shooting = 16;
            }
            Position::Striker => {
                attributes.shooting = 78;
                attributes.positioning = 74;
                attributes.dribbling = 72;
            }
            Position::CentralMidfielder => {
                attributes.passing = 74;
                attributes.vision = 73;
                attributes.stamina = 73;
            }
            _ => {}
        }

        attributes
    }

    pub(super) fn make_team(index: usize) -> Team {
        let city = format!("City {}", index + 1);
        let mut team = Team::new(
            format!("team-{}", index + 1),
            format!("Club {}", index + 1),
            format!("C{}", index + 1),
            if index.is_multiple_of(2) {
                "England".to_string()
            } else {
                "Spain".to_string()
            },
            city.clone(),
            format!("{} Arena", city),
            25_000 + (index as u32 * 1_000),
        );
        team.reputation = 520 + (index as u32 * 55);
        team.finance = 1_500_000 + (index as i64 * 250_000);
        team
    }

    fn make_staff(team_id: &str, index: usize) -> Staff {
        let mut staff = Staff::new(
            format!("staff-{}", index + 1),
            format!("Coach{}", index + 1),
            "Seed".to_string(),
            format!("197{}-02-01", index),
            StaffRole::AssistantManager,
            StaffAttributes {
                coaching: 70,
                judging_ability: 68,
                judging_potential: 67,
                physiotherapy: 42,
            },
        );
        staff.nationality = "England".to_string();
        staff.team_id = Some(team_id.to_string());
        staff
    }

    pub(super) fn make_player(team_id: &str, index: usize, position: Position, ovr: u8) -> Player {
        let year = 1990 + index as i32;
        let mut player = Player::new(
            format!("player-{}", index + 1),
            format!("P{}", index + 1),
            format!("Player {}", index + 1),
            format!("{}-03-15", year),
            "England".to_string(),
            position.clone(),
            sample_player_attributes(&position),
        );
        player.team_id = Some(team_id.to_string());
        player.ovr = ovr;
        player.potential = (ovr + 6).min(99);
        player
    }

    /// Four clubs in one league, with no manager but the user's.
    pub(super) fn make_game() -> Game {
        let clock = GameClock::new(Day::from_ymd(2032, 7, 1).unwrap().midnight());
        let manager = Manager::new(
            "mgr-user".to_string(),
            "Alex".to_string(),
            "Manager".to_string(),
            "1980-01-01".to_string(),
            "England".to_string(),
        );
        let teams = (0..4).map(make_team).collect::<Vec<_>>();
        let staff = teams
            .iter()
            .enumerate()
            .map(|(index, team)| make_staff(&team.id, index))
            .collect::<Vec<_>>();
        let mut players = Vec::new();
        for (index, team) in teams.iter().enumerate() {
            players.push(make_player(
                &team.id,
                index * 3,
                Position::Goalkeeper,
                64 + index as u8,
            ));
            players.push(make_player(
                &team.id,
                index * 3 + 1,
                Position::CentralMidfielder,
                68 + index as u8,
            ));
            players.push(make_player(
                &team.id,
                index * 3 + 2,
                Position::Striker,
                72 + index as u8,
            ));
        }

        let clubs: Vec<String> = teams.iter().map(|team| team.id.clone()).collect();
        let mut game = Game::new(clock, manager, teams, players, staff, vec![]);
        game.competitions = vec![League::new(
            "league".to_string(),
            "League".to_string(),
            2032,
            &clubs,
        )];
        game
    }

    fn seed_later_history_entries(game: &mut Game) {
        let team_id = game.teams[0].id.clone();
        let team_name = game.teams[0].name.clone();

        game.manager.team_id = Some(team_id.clone());
        game.teams[0].manager_id = Some(game.manager.id.clone());
        game.teams[0].history.push(TeamSeasonRecord {
            season: 2031,
            league_position: 2,
            played: 38,
            won: 22,
            drawn: 8,
            lost: 8,
            goals_for: 64,
            goals_against: 36,
            competition_id: String::new(),
        });

        let player = game
            .players
            .iter_mut()
            .find(|player| player.team_id.as_deref() == Some(team_id.as_str()))
            .expect("seed player for first team");
        player.career.push(CareerEntry {
            season: 2031,
            team_id: team_id.clone(),
            team_name: team_name.clone(),
            appearances: 33,
            goals: 7,
            assists: 4,
            ..Default::default()
        });

        game.manager.career_history.push(ManagerCareerEntry {
            team_id,
            team_name,
            start_date: "2031-07-01".to_string(),
            end_date: Some("2032-06-30".to_string()),
            matches: 38,
            wins: 21,
            draws: 9,
            losses: 8,
            best_league_position: Some(2),
            stint_id: None,
        });
        game.sync_user_manager_record();
    }

    fn serialized_history_snapshot(game: &Game) -> serde_json::Value {
        serde_json::json!({
            "teamHistory": game
                .teams
                .iter()
                .map(|team| serde_json::to_value(&team.history).unwrap())
                .collect::<Vec<_>>(),
            "playerCareers": game
                .players
                .iter()
                .map(|player| serde_json::to_value(&player.career).unwrap())
                .collect::<Vec<_>>(),
            "managerHistory": game
                .managers
                .iter()
                .map(|manager| serde_json::to_value(&manager.career_history).unwrap())
                .collect::<Vec<_>>(),
            "worldHistory": serde_json::to_value(&game.world_history).unwrap(),
        })
    }

    /// Given a world of one league, with no past
    /// When three seasons of tables are generated
    /// Then each club has a record of each and there is a rivalry, but no player has a season and no
    ///      award was won: nobody played
    #[test]
    fn generated_seasons_have_tables_and_rivalries_and_nothing_of_the_players() {
        let mut game = make_game();

        generate_past_tables(&mut game, 2032, 3);

        assert!(game.teams.iter().all(|team| team.history.len() == 3));
        assert!(!game.world_history.rivalries.is_empty());
        assert!(game.players.iter().all(|player| player.career.is_empty()));
        assert!(game.world_history.season_awards.is_empty());
    }

    /// Given two leagues of two clubs
    /// When a past season of each is generated
    /// Then the two clubs of each league are rivals, and no rivalry crosses the leagues
    #[test]
    fn the_top_two_of_every_league_are_rivals() {
        let mut game = make_game();
        let league = |id: &str, clubs: [&str; 2]| {
            League::new(id.into(), id.into(), 2032, &clubs.map(String::from))
        };
        game.competitions = vec![
            league("one", ["team-1", "team-2"]),
            league("other", ["team-3", "team-4"]),
        ];

        generate_past_tables(&mut game, 2032, 1);

        let rivals: Vec<(&str, &str)> = game
            .world_history
            .rivalries
            .iter()
            .map(|rivalry| (rivalry.team_a_id.as_str(), rivalry.team_b_id.as_str()))
            .collect();
        assert_eq!(rivals, vec![("team-1", "team-2"), ("team-3", "team-4")]);
    }

    #[test]
    fn generated_seasons_are_the_same_every_time() {
        let mut left = make_game();
        let mut right = make_game();
        crate::ai_hiring::fill_vacant_clubs(&mut left);
        crate::ai_hiring::fill_vacant_clubs(&mut right);

        generate_past_tables(&mut left, 2032, 4);
        generate_past_tables(&mut right, 2032, 4);

        assert_eq!(
            serialized_history_snapshot(&left),
            serialized_history_snapshot(&right)
        );
    }

    #[test]
    fn generated_seasons_go_before_a_seeded_record_of_last_season() {
        let mut left = make_game();
        let mut right = make_game();

        seed_later_history_entries(&mut left);
        seed_later_history_entries(&mut right);

        generate_past_tables(&mut left, 2032, 4);
        generate_past_tables(&mut right, 2032, 4);

        let team = &left.teams[0];
        assert!(
            team.history
                .windows(2)
                .all(|window| window[0].season <= window[1].season)
        );

        let player = left
            .players
            .iter()
            .find(|player| player.team_id.as_deref() == Some(team.id.as_str()))
            .expect("player history for seeded team");
        assert!(
            player
                .career
                .windows(2)
                .all(|window| window[0].season <= window[1].season)
        );

        let manager = left
            .managers
            .iter()
            .find(|manager| manager.id == left.manager.id)
            .expect("user manager in manager list");
        assert!(
            manager
                .career_history
                .windows(2)
                .all(|window| window[0].start_date <= window[1].start_date)
        );

        assert_eq!(
            serialized_history_snapshot(&left),
            serialized_history_snapshot(&right)
        );
    }

    /// Given two leagues of two clubs, one of whose clubs a world file gives a row for 2030
    /// When the seasons of 2029 to 2031 are generated
    /// Then the row is as it was and its league has no other for 2030, while the other league has
    ///      its own
    #[test]
    fn a_league_season_with_an_authored_row_is_left_to_its_author() {
        let mut game = make_game();
        let league = |id: &str, clubs: [&str; 2]| {
            League::new(id.into(), id.into(), 2032, &clubs.map(String::from))
        };
        game.competitions = vec![
            league("authored", ["team-1", "team-2"]),
            league("other", ["team-3", "team-4"]),
        ];
        let authored = TeamSeasonRecord {
            season: 2030,
            league_position: 1,
            played: 2,
            won: 2,
            drawn: 0,
            lost: 0,
            goals_for: 90,
            goals_against: 0,
            competition_id: "authored".to_string(),
        };
        game.teams[0].history.push(authored.clone());

        generate_past_tables(&mut game, 2032, 3);

        let rows_of_2030: Vec<Vec<&TeamSeasonRecord>> = game
            .teams
            .iter()
            .map(|team| {
                team.history
                    .iter()
                    .filter(|row| row.season == 2030)
                    .collect()
            })
            .collect();
        assert_eq!(rows_of_2030[0], vec![&authored]);
        let counts: Vec<usize> = rows_of_2030.iter().map(Vec::len).collect();
        assert_eq!(counts, vec![1, 0, 1, 1]);
    }

    /// Given a world of one club
    /// When three past seasons are asked for
    /// Then it has no past: one club plays no league
    #[test]
    fn a_world_of_one_club_has_no_past() {
        let mut game = make_game();
        game.teams.truncate(1);

        generate_past_tables(&mut game, 2032, 3);

        assert_eq!(game.teams[0].history, Vec::new());
    }

    /// Given a world of two clubs
    /// When three past seasons are generated
    /// Then each club has three seasons of history: two clubs are enough for a league
    #[test]
    fn a_world_of_two_clubs_has_a_past() {
        let mut game = make_game();
        game.teams.truncate(2);

        generate_past_tables(&mut game, 2032, 3);

        let seasons: Vec<usize> = game.teams.iter().map(|team| team.history.len()).collect();
        assert_eq!(seasons, vec![3, 3]);
    }
}
