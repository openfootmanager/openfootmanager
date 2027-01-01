//! The seasons before a career starts: each league's past tables, and what they leave on the
//! clubs, managers, players and rivalries.

#[cfg(test)]
mod career_tests;
mod careers;
mod managers;
mod played;
mod reopened;
mod rivalries;
mod season_records;
mod tables;

pub(crate) use managers::credit_managers_with_the_past;
pub use played::{play_on_a_copy, play_past_seasons};
pub(crate) use reopened::forget_seasons_still_open;
pub use season_records::SeasonRecords;

use crate::game::Game;
use crate::season_awards::{SeasonAwards, compute_season_awards};
use crate::stable_hash::stable_hash;
use careers::{reset_player_stats, upsert_player_career};
use domain::date::Day;
use domain::league::{League, StandingEntry};
use domain::manager::Manager;
use domain::world_history::WorldRivalry;
use managers::answers_for_past_season;
use rivalries::update_historical_rivalries;
use std::collections::HashSet;
use tables::{simulate_past_tables, upsert_team_history};

const DEFAULT_HISTORY_LEAGUE_ID: &str = "history-league";

const DEFAULT_HISTORY_LEAGUE_NAME: &str = "Historical League";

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

/// Gives the world the `history_depth_years` seasons before `start_year`: a table for each of its
/// leagues, the careers and awards that follow from them, and rivalries between clubs that finished
/// first and second. The clubs' managers are given these seasons later, as a career begins
/// (`credit_managers_with_the_past`), so they have to be in post by now.
///
/// What the world arrived with is its author's and is left alone: a league season any of its clubs
/// has a record of, a player's career, a season's awards, a rivalry.
pub fn generate_past_world_history(game: &mut Game, start_year: i32, history_depth_years: u32) {
    if history_depth_years == 0 || game.teams.len() < 2 {
        return;
    }

    let first_season = start_year.saturating_sub(history_depth_years as i32);
    if first_season >= start_year {
        return;
    }

    game.world_history.managers_owed_from = Some(first_season as u32);

    let original_date = game.clock.current_date;
    let original_league = game.league.clone();
    let authored = AuthoredPast::of(game);
    note_authored_careers(game);
    // A past season's statistics pass through the players on their way to its awards.
    let season_so_far: Vec<_> = game
        .players
        .iter_mut()
        .map(|player| {
            (
                std::mem::take(&mut player.stats),
                std::mem::take(&mut player.season_stints),
                std::mem::take(&mut player.league_stats_by_competition),
            )
        })
        .collect();

    let past = simulate_past_tables(game, (start_year - first_season) as usize);
    for (season_year, mut tables) in (first_season..start_year).zip(past) {
        let season = season_year as u32;
        tables.retain(|table| !has_a_record_of(game, &table.standings, season));
        if tables.is_empty() {
            continue;
        }
        let standings: Vec<StandingEntry> = tables
            .iter()
            .flat_map(|table| table.standings.iter().cloned())
            .collect();
        upsert_team_history(game, season, &tables);
        upsert_player_career(game, season, &tables);

        game.clock.current_date = Day::from_ymd(season_year + 1, 5, 31)
            .unwrap()
            .midnight()
            .into();
        game.league = Some(League {
            id: DEFAULT_HISTORY_LEAGUE_ID.to_string(),
            name: DEFAULT_HISTORY_LEAGUE_NAME.to_string(),
            season,
            fixtures: Vec::new(),
            standings: standings.clone(),
            transfer_log: Vec::new(),
            transfer_rumours: Vec::new(),
            ..League::default()
        });

        if !authored.awarded_seasons.contains(&season) {
            let awards = past_season_awards(game, &standings, season);
            game.world_history
                .record_season_awards(awards.winners(season, None));
        }
        update_historical_rivalries(game, season, &standings, &authored.rivalries);
        reset_player_stats(game);
    }

    for (player, (stats, stints, by_competition)) in game.players.iter_mut().zip(season_so_far) {
        player.stats = stats;
        player.season_stints = stints;
        player.league_stats_by_competition = by_competition;
    }
    game.clock.current_date = original_date;
    game.league = original_league;
}

/// The past a world arrived with, noted before any is added to it.
struct AuthoredPast {
    awarded_seasons: HashSet<u32>,
    rivalries: Vec<WorldRivalry>,
}

impl AuthoredPast {
    fn of(game: &Game) -> Self {
        Self {
            awarded_seasons: game
                .world_history
                .season_awards
                .iter()
                .map(|record| record.season)
                .collect(),
            rivalries: game.world_history.rivalries.clone(),
        }
    }
}

/// Notes on `game` whose career its author wrote, before any past is added to it. Those players get no
/// season from us, generated or played: one beside the author's could contradict it.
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

/// The awards of the `season` whose tables make up `standings`, held in `game.league`.
fn past_season_awards(game: &mut Game, standings: &[StandingEntry], season: u32) -> SeasonAwards {
    let clubs: HashSet<&str> = standings
        .iter()
        .map(|standing| standing.team_id.as_str())
        .collect();
    let everyone = std::mem::take(&mut game.managers);
    // The awards rank the manager of a club outside the table by its latest record, which is of
    // another season.
    game.managers = everyone
        .iter()
        .filter(|manager| {
            manager
                .team_id
                .as_deref()
                .is_some_and(|club| clubs.contains(club))
        })
        .cloned()
        .collect();
    let mut awards = compute_season_awards(game);
    game.managers = everyone;
    name_no_manager_who_was_not_there(&mut awards, game, season);
    awards
}

/// Leaves `season` without a manager of the season when the winning club's is the user, was not there
/// yet, or has a record that does not hold the season. Nobody else is named in his place.
fn name_no_manager_who_was_not_there(awards: &mut SeasonAwards, game: &Game, season: u32) {
    let seated = &game.world_history.managers_seated_by_the_world;
    let was_not_there = |manager: &Manager| {
        manager.id == game.manager_id || !answers_for_past_season(manager, season, seated)
    };
    let winner = awards
        .manager_of_season
        .first()
        .and_then(|entry| game.managers.iter().find(|one| one.id == entry.manager_id));
    if winner.is_some_and(was_not_there) {
        awards.manager_of_season.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::generate_past_world_history;
    use crate::{clock::GameClock, game::Game};
    use domain::date::Day;
    use domain::{
        league::League,
        manager::{Manager, ManagerCareerEntry},
        player::{CareerEntry, Player, PlayerAttributes, Position},
        staff::{Staff, StaffAttributes, StaffRole},
        team::{Team, TeamSeasonRecord},
        world_history::HistoricalSeasonAwardsRecord,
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
        let clock = GameClock::at(Day::from_ymd(2032, 7, 1).unwrap().midnight());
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

    #[test]
    fn generate_past_world_history_populates_prior_records() {
        let mut game = make_game();

        generate_past_world_history(&mut game, 2032, 3);

        assert!(game.teams.iter().all(|team| team.history.len() == 3));
        assert!(game.players.iter().any(|player| !player.career.is_empty()));
        assert_eq!(game.world_history.season_awards.len(), 3);
        assert!(!game.world_history.rivalries.is_empty());
    }

    #[test]
    fn generate_past_world_history_is_deterministic() {
        let mut left = make_game();
        let mut right = make_game();
        crate::ai_hiring::fill_vacant_clubs(&mut left);
        crate::ai_hiring::fill_vacant_clubs(&mut right);

        generate_past_world_history(&mut left, 2032, 4);
        generate_past_world_history(&mut right, 2032, 4);

        assert_eq!(
            serialized_history_snapshot(&left),
            serialized_history_snapshot(&right)
        );
    }

    #[test]
    fn generate_past_world_history_backfills_seeded_entries_in_chronological_order() {
        let mut left = make_game();
        let mut right = make_game();

        seed_later_history_entries(&mut left);
        seed_later_history_entries(&mut right);

        generate_past_world_history(&mut left, 2032, 4);
        generate_past_world_history(&mut right, 2032, 4);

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
    ///      its own; and no one of the first league is named in the awards of that season
    #[test]
    fn a_league_season_with_an_authored_row_is_left_to_its_author() {
        let mut game = make_game();
        crate::ai_hiring::fill_vacant_clubs(&mut game);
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

        generate_past_world_history(&mut game, 2032, 3);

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
        let awards = game
            .world_history
            .season_awards
            .iter()
            .find(|record| record.season == 2030)
            .expect("the other league's awards");
        for club in [
            awards.golden_boot.as_ref().map(|winner| &winner.team_id),
            awards
                .manager_of_season
                .as_ref()
                .map(|winner| &winner.team_id),
        ] {
            let club = club.expect("a winner");
            assert!(club == "team-3" || club == "team-4", "{club}");
        }
    }

    /// Given a world file whose season of 2030 already has its awards
    /// When the seasons of 2029 to 2031 are generated
    /// Then those awards are as they were, and the other two seasons get theirs
    #[test]
    fn authored_awards_are_kept() {
        let mut game = make_game();
        let authored = HistoricalSeasonAwardsRecord {
            season: 2030,
            competition_id: None,
            golden_boot: None,
            assist_king: None,
            player_of_year: None,
            clean_sheet_king: None,
            most_appearances: None,
            young_player: None,
            manager_of_season: None,
        };
        game.world_history.record_season_awards(authored.clone());

        generate_past_world_history(&mut game, 2032, 3);

        let awards = &game.world_history.season_awards;
        let seasons: Vec<u32> = awards.iter().map(|record| record.season).collect();
        assert_eq!(seasons, vec![2031, 2030, 2029]);
        assert_eq!(awards[1], authored);
    }

    /// Given a player who arrives with statistics of the season he is in
    /// When past seasons are generated
    /// Then his statistics are the ones he arrived with
    #[test]
    fn the_past_leaves_this_seasons_statistics_alone() {
        let mut game = make_game();
        game.players[0].stats.goals = 7;

        generate_past_world_history(&mut game, 2032, 3);

        assert_eq!(game.players[0].stats.goals, 7);
    }

    /// Given backfilled adult and young careers, when history is generated,
    /// then rating winners are absent while count-based awards and career rows remain.
    #[test]
    fn generated_unrated_history_has_no_player_of_year_winners() {
        let mut game = make_game();
        game.players.last_mut().unwrap().date_of_birth = "2010-01-01".to_string();
        generate_past_world_history(&mut game, 2032, 3);
        assert_eq!(game.world_history.season_awards.len(), 3);
        for awards in &game.world_history.season_awards {
            assert!(awards.player_of_year.is_none());
            assert!(awards.young_player.is_none());
            assert!(awards.golden_boot.is_some());
            assert!(awards.assist_king.is_some());
            assert!(awards.clean_sheet_king.is_some());
            assert!(awards.most_appearances.is_some());
        }
        assert!(game.players.iter().any(|player| !player.career.is_empty()));
    }

    /// Given a world of one club
    /// When three past seasons are asked for
    /// Then it has no past: one club plays no league
    #[test]
    fn a_world_of_one_club_has_no_past() {
        let mut game = make_game();
        game.teams.truncate(1);

        generate_past_world_history(&mut game, 2032, 3);

        assert_eq!(
            (
                game.teams[0].history.len(),
                game.world_history.season_awards.len()
            ),
            (0, 0)
        );
    }

    /// Given a world of two clubs
    /// When three past seasons are generated
    /// Then each club has three seasons of history: two clubs are enough for a league
    #[test]
    fn a_world_of_two_clubs_has_a_past() {
        let mut game = make_game();
        game.teams.truncate(2);

        generate_past_world_history(&mut game, 2032, 3);

        let seasons: Vec<usize> = game.teams.iter().map(|team| team.history.len()).collect();
        assert_eq!(seasons, vec![3, 3]);
    }

    /// Given a world with a manager at every club
    /// When two past seasons are generated
    /// Then the awards of both, 2030 and 2031, name a manager of the season
    #[test]
    fn every_generated_season_names_a_manager_of_the_season() {
        let mut game = make_game();
        crate::ai_hiring::fill_vacant_clubs(&mut game);

        generate_past_world_history(&mut game, 2032, 2);

        let mut named: Vec<(u32, bool)> = game
            .world_history
            .season_awards
            .iter()
            .map(|record| (record.season, record.manager_of_season.is_some()))
            .collect();
        named.sort_unstable();
        assert_eq!(named, vec![(2030, true), (2031, true)]);
    }

    /// Given clubs whose managers a world file put in charge on 1 January 2031, none with a match on
    ///       record
    /// When the seasons of 2030 and 2031 are generated
    /// Then 2030 names no manager of the season, for the champions' was not there yet, and 2031 does
    #[test]
    fn a_season_before_the_champions_manager_came_names_none() {
        let mut game = make_game();
        crate::ai_hiring::seed_ai_managers(&mut game);
        for spell in game
            .managers
            .iter_mut()
            .flat_map(|manager| &mut manager.career_history)
        {
            spell.start_date = "2031-01-01".to_string();
        }

        generate_past_world_history(&mut game, 2032, 2);

        let mut named: Vec<(u32, bool)> = game
            .world_history
            .season_awards
            .iter()
            .map(|record| (record.season, record.manager_of_season.is_some()))
            .collect();
        named.sort_unstable();
        assert_eq!(named, vec![(2030, false), (2031, true)]);
    }
}
