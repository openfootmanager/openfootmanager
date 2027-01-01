//! What a season played before the career leaves on the world: the same records a season of a career
//! leaves, and no more. The match reports, the statistics of each match and the cup winners go with the
//! copy it was played on.

use super::has_a_record_of;
use super::managers::answers_for_past_season;
use super::rivalries::{first_and_second, update_historical_rivalries};
use super::tables::last_match_day;
use crate::end_of_season::club_records::{
    FinishedDivision, division_standings_with_tiers, season_record,
};
use crate::game::Game;
use crate::season_awards::{SeasonAwards, final_season_awards};
use crate::world::ladder::is_ladder_table;
use domain::date::Day;
use domain::manager::Manager;
use domain::player::CareerEntry;
use domain::team::TeamSeasonRecord;
use domain::world_history::{HistoricalSeasonAwardsRecord, WorldRivalry};
use std::collections::{HashMap, HashSet};

/// The records of one season, each with the id of whose it is.
#[derive(Debug, Clone, PartialEq)]
pub struct SeasonRecords {
    pub season: u32,
    /// Each club's row in its league's final table. In a split season that is the half the year ended
    /// on. It is its manager's credit too: he is given his club's rows when a career begins
    /// (`credit_managers_with_the_past`).
    pub clubs: Vec<(String, TeamSeasonRecord)>,
    /// The season of each player who appeared, over all his club's matches. It says nothing of how
    /// good he was, because he was played as he is today.
    pub players: Vec<(String, CareerEntry)>,
    /// One record for each league, and for each half of a split season.
    pub awards: Vec<HistoricalSeasonAwardsRecord>,
    /// The clubs that finished first and second in each league, whose rivalry it starts or renews.
    pub rivals: Vec<(String, String)>,
}

impl SeasonRecords {
    /// Reads them off `played`, a copy of `world` that has played its season of `season`. What the
    /// world's author wrote is left to him: a league season with a record of one of its clubs, a
    /// season with awards, and a player with a career, who wins none of these awards either.
    pub(super) fn of(mut played: Game, world: &Game, season: u32) -> Self {
        let authored_careers = &world.world_history.players_with_an_authored_career;
        for player in &mut played.players {
            if authored_careers.contains(&player.id) {
                player.reset_season_totals();
                player.league_stats_by_competition.clear();
            }
        }
        let finished = finished_leagues(&played);
        let mut divisions = division_standings_with_tiers(&played, &finished);
        // The single-league fallback returns its table even if no league was ready to close.
        divisions.retain(|division| {
            finished.contains(&division.competition_id)
                && !has_a_record_of(world, &division.standings, season)
        });
        let has_authored_awards = world
            .world_history
            .season_awards
            .iter()
            .any(|awards| awards.season == season);
        Self {
            season,
            clubs: club_seasons(&divisions),
            players: player_seasons(&played, &divisions, season),
            rivals: divisions
                .iter()
                .filter_map(|division| first_and_second(&division.standings))
                .map(|(first, second)| (first.to_string(), second.to_string()))
                .collect(),
            awards: if has_authored_awards {
                Vec::new()
            } else {
                league_awards(&mut played, world, &finished)
            },
        }
    }

    /// Writes them into `game`, whose older seasons have to be in it by then. An `authored` rivalry is
    /// left as it is.
    pub(super) fn leave_on(self, game: &mut Game, authored: &[WorldRivalry]) {
        let mut clubs: HashMap<String, TeamSeasonRecord> = self.clubs.into_iter().collect();
        for team in &mut game.teams {
            if let Some(record) = clubs.remove(&team.id) {
                team.history.push(record);
                // An author may have written of a later season.
                team.history.sort_by_key(|record| record.season);
            }
        }
        let mut players: HashMap<String, Vec<CareerEntry>> = HashMap::new();
        for (player, entry) in self.players {
            players.entry(player).or_default().push(entry);
        }
        for player in &mut game.players {
            player
                .career
                .extend(players.remove(&player.id).unwrap_or_default());
        }
        for awards in self.awards {
            game.world_history.record_season_awards(awards);
        }
        for (first, second) in &self.rivals {
            let rivals = (first.as_str(), second.as_str());
            update_historical_rivalries(game, self.season, rivals, authored);
        }
    }
}

/// A broken calendar must not crown a champion. Both halves share the clubs' season rows.
fn finished_leagues(played: &Game) -> HashSet<String> {
    use crate::competition_completion::verify_completed_edition;
    use crate::schedule::league_table_legs;
    use crate::slices::teams::league_member_ids;

    let leagues = played
        .competitions_in_play()
        .iter()
        .filter(|c| is_ladder_table(c));
    let unfinished: HashSet<&str> = leagues
        .clone()
        .filter(|league| verify_completed_edition(league, Some(league_table_legs(league))).is_err())
        .flat_map(league_member_ids)
        .collect();
    leagues
        .filter(|league| !league.participant_ids.is_empty())
        .filter(|league| {
            !league
                .participant_ids
                .iter()
                .any(|id| unfinished.contains(id.as_str()))
        })
        .map(|league| league.id.clone())
        .collect()
}

fn club_seasons(divisions: &[FinishedDivision]) -> Vec<(String, TeamSeasonRecord)> {
    divisions
        .iter()
        .flat_map(|division| {
            (1..)
                .zip(&division.standings)
                .map(move |(position, standing)| {
                    let league = &division.competition_id;
                    let record = season_record(standing, position, division.season, league);
                    (standing.team_id.clone(), record)
                })
        })
        .collect()
}

/// A club in none of `divisions` has no season on record, so neither have its players.
fn player_seasons(
    played: &Game,
    divisions: &[FinishedDivision],
    season: u32,
) -> Vec<(String, CareerEntry)> {
    let in_a_division: HashSet<&str> = divisions
        .iter()
        .flat_map(|division| &division.standings)
        .map(|standing| standing.team_id.as_str())
        .collect();
    let clubs: HashMap<&str, &str> = played
        .teams
        .iter()
        .filter(|team| in_a_division.contains(team.id.as_str()))
        .map(|team| (team.id.as_str(), team.name.as_str()))
        .collect();
    played
        .players
        .iter()
        .filter_map(|player| {
            let (club, name) = clubs.get_key_value(player.team_id.as_deref()?)?;
            let stints = &player.season_stints;
            let entries = stints.career_entries(season, &player.stats, club, name);
            Some(
                entries
                    .into_iter()
                    .map(move |entry| (player.id.clone(), entry)),
            )
        })
        .flatten()
        .collect()
}

/// The awards of each league of `played` as they stood on its last day, by which a young player's age
/// is counted. It moves the clock.
fn league_awards(
    played: &mut Game,
    world: &Game,
    finished: &HashSet<String>,
) -> Vec<HistoricalSeasonAwardsRecord> {
    let last_days: Vec<(usize, Day)> = played
        .competitions
        .iter()
        .enumerate()
        .filter(|(_, league)| finished.contains(&league.id))
        .filter(|(_, league)| !has_a_record_of(world, &league.standings, league.season))
        .filter_map(|(index, league)| Some((index, Day::parse_lenient(last_match_day(league)?)?)))
        .collect();
    last_days
        .into_iter()
        .map(|(index, last_day)| {
            played.clock.current_date = last_day.noon().into();
            let league = &played.competitions[index];
            let mut awards = final_season_awards(played, league);
            name_no_manager_who_was_not_there(&mut awards, world, league.season);
            awards.winners(league.season, Some(league.id.clone()))
        })
        .collect()
}

/// Leaves `season` without a manager of the season when the winning club's is the user, was not there
/// yet, or has a record that does not hold the season. Nobody else is named in his place.
fn name_no_manager_who_was_not_there(awards: &mut SeasonAwards, world: &Game, season: u32) {
    let seated = &world.world_history.managers_seated_by_the_world;
    let was_not_there = |manager: &Manager| {
        manager.id == world.manager_id || !answers_for_past_season(manager, season, seated)
    };
    let winner = awards
        .manager_of_season
        .first()
        .and_then(|entry| world.managers.iter().find(|one| one.id == entry.manager_id));
    if winner.is_some_and(was_not_there) {
        awards.manager_of_season.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::{SeasonRecords, last_match_day, season_record};
    use crate::career::StartPhase;
    use crate::game::Game;
    use crate::history::career_tests::{START_YEAR, built, club_of, small_world, small_world_of};
    use crate::history::{
        credit_managers_with_the_past, note_authored_careers, play_on_a_copy, play_past_seasons,
    };
    use crate::slices::teams::league_member_ids;
    use crate::world::ladder::is_ladder_table;
    use domain::league::{League, StandingEntry};
    use domain::player::CareerEntry;
    use domain::world_history::HistoricalSeasonAwardsRecord;
    use std::collections::{BTreeMap, HashSet};

    const LAST_SEASON: u32 = START_YEAR as u32 - 1;

    /// The world a career of 2033 opens in, with no past and no club chosen yet.
    fn world() -> Game {
        built(small_world(), 0, StartPhase::SeasonStart)
    }

    /// The same with twice the clubs, so that a half of the split season has seven matches: the player
    /// of the year needs five.
    fn world_with_longer_seasons() -> Game {
        built(small_world_of(8), 0, StartPhase::SeasonStart)
    }

    fn last_season_of(world: &Game) -> SeasonRecords {
        play_past_seasons(world, START_YEAR, 1, 1, &mut |_| {})
            .pop()
            .expect("one season was played")
    }

    fn leagues(game: &Game) -> impl Iterator<Item = &League> {
        game.competitions
            .iter()
            .filter(|competition| is_ladder_table(competition))
    }

    /// The league of England's strongest club, and the clubs in it.
    fn an_english_league(world: &Game) -> (String, HashSet<String>) {
        let club = club_of(world, "ENG");
        let league = leagues(world)
            .find(|league| league_member_ids(league).contains(&club.as_str()))
            .expect("the club is in a league");
        let members = league_member_ids(league).into_iter();
        (league.id.clone(), members.map(str::to_string).collect())
    }

    fn awards_of<'a>(records: &'a SeasonRecords, league: &str) -> &'a HistoricalSeasonAwardsRecord {
        records
            .awards
            .iter()
            .find(|awards| awards.competition_id.as_deref() == Some(league))
            .unwrap_or_else(|| panic!("{league} has no awards"))
    }

    /// Which awards of `awards` a player won.
    fn won_by_players(awards: &HistoricalSeasonAwardsRecord) -> Vec<&'static str> {
        [
            ("golden boot", &awards.golden_boot),
            ("assist king", &awards.assist_king),
            ("player of the year", &awards.player_of_year),
            ("clean sheet king", &awards.clean_sheet_king),
            ("most appearances", &awards.most_appearances),
            ("young player", &awards.young_player),
        ]
        .into_iter()
        .filter_map(|(name, winner)| winner.as_ref().map(|_| name))
        .collect()
    }

    /// Given a world with four leagues, two of them the halves of one season
    /// When its last season is played
    /// Then in each league the goals of the matches, of the table and of the players who scored them
    ///      are the same number
    #[test]
    fn a_leagues_goals_add_up() {
        let world = world();

        let played = play_on_a_copy(&world, LAST_SEASON as i32);

        for league in leagues(&played) {
            let in_matches: u32 = league
                .fixtures
                .iter()
                .filter_map(|fixture| fixture.result.as_ref())
                .map(|result| u32::from(result.home_goals) + u32::from(result.away_goals))
                .sum();
            let in_the_table: u32 = league.standings.iter().map(|row| row.goals_for).sum();
            let scored: u32 = played
                .players
                .iter()
                .filter_map(|player| player.division_stats(&league.id))
                .map(|stats| stats.goals)
                .sum();
            assert!(in_matches > 0, "{}", league.id);
            assert_eq!(
                (in_the_table, scored),
                (in_matches, in_matches),
                "{}",
                league.id
            );
        }
    }

    /// Given a world whose players came without a career
    /// When its last season is played
    /// Then every league names a winner of each award, the manager's included
    #[test]
    fn every_league_names_each_award() {
        let world = world_with_longer_seasons();

        let records = last_season_of(&world);

        assert_eq!(records.awards.len(), leagues(&world).count());
        for league in leagues(&world) {
            let awards = awards_of(&records, &league.id);
            assert_eq!(awards.season, LAST_SEASON);
            assert_eq!(won_by_players(awards).len(), 6, "{}: {awards:?}", league.id);
            assert!(awards.manager_of_season.is_some(), "{}", league.id);
        }
    }

    /// Given a world whose author wrote a career for every player of an English league
    /// When its last season is played
    /// Then none of them gets another row or wins an award of that league, whose best manager is still
    ///      named, and the players of the other leagues win theirs
    #[test]
    fn a_player_with_an_authored_career_gets_no_row_and_no_award() {
        let mut world = world_with_longer_seasons();
        let (league, clubs) = an_english_league(&world);
        let mut authored = HashSet::new();
        for player in &mut world.players {
            if player
                .team_id
                .as_ref()
                .is_some_and(|club| clubs.contains(club))
            {
                player.career.push(CareerEntry::default());
                authored.insert(player.id.clone());
            }
        }
        note_authored_careers(&mut world);

        let records = last_season_of(&world);

        assert!(records.players.iter().all(|(id, _)| !authored.contains(id)));
        let awards = awards_of(&records, &league);
        assert_eq!(won_by_players(awards), Vec::<&str>::new());
        assert!(awards.manager_of_season.is_some());
        for other in leagues(&world).filter(|other| other.id != league) {
            assert_eq!(won_by_players(awards_of(&records, &other.id)).len(), 6);
        }
    }

    /// Given a single league stored outside the competition list, when its unplayed table is read,
    /// then the old storage layout cannot give it a champion.
    #[test]
    fn an_unplayed_legacy_league_has_no_champion() {
        let world = world();
        let mut played = world.clone();
        played.league = leagues(&world).next().cloned();
        played.competitions.clear();
        assert!(!played.league.as_ref().unwrap().standings.is_empty());

        let records = SeasonRecords::of(played, &world, LAST_SEASON);

        assert!(records.clubs.is_empty());
        assert!(records.rivals.is_empty());
    }

    /// Given a league missing its last fixture, when the past is filed,
    /// then it gives no title, awards, rivalry or player rows while other leagues keep theirs.
    #[test]
    fn an_unfinished_league_leaves_no_final_records() {
        let world = world();
        let (league, clubs) = an_english_league(&world);
        let mut played = play_on_a_copy(&world, LAST_SEASON as i32);
        let table = played
            .competitions
            .iter_mut()
            .find(|c| c.id == league)
            .unwrap();
        table.fixtures.pop().unwrap();

        let records = SeasonRecords::of(played, &world, LAST_SEASON);

        assert_eq!(records.clubs.len(), world.teams.len() - clubs.len());
        assert!(records.clubs.iter().all(|(club, _)| !clubs.contains(club)));
        assert!(
            records
                .players
                .iter()
                .all(|(_, row)| !clubs.contains(&row.team_id))
        );
        assert!(
            records
                .rivals
                .iter()
                .all(|(a, b)| !clubs.contains(a) && !clubs.contains(b))
        );
        assert!(!records.awards.is_empty());
        assert!(
            records
                .awards
                .iter()
                .all(|award| award.competition_id.as_ref() != Some(&league))
        );
    }

    /// Given a world whose author wrote one English club's record of the last season
    /// When that season is played
    /// Then nothing is recorded of its league, its clubs or their players, and every other league has
    ///      its records
    #[test]
    fn a_league_season_with_an_authored_record_is_left_to_its_author() {
        let mut world = world();
        let (league, clubs) = an_english_league(&world);
        let club = club_of(&world, "ENG");
        let row = season_record(
            &StandingEntry::new(club.clone()),
            1,
            LAST_SEASON,
            "authored",
        );
        let team = world.teams.iter_mut().find(|team| team.id == club);
        team.expect("the club").history.push(row);

        let records = last_season_of(&world);

        assert!(records.clubs.iter().all(|(club, _)| !clubs.contains(club)));
        assert!(
            records
                .rivals
                .iter()
                .all(|(first, second)| !clubs.contains(first) && !clubs.contains(second))
        );
        assert!(
            records
                .players
                .iter()
                .all(|(_, season)| !clubs.contains(&season.team_id))
        );
        let with_awards: HashSet<Option<&str>> = records
            .awards
            .iter()
            .map(|awards| awards.competition_id.as_deref())
            .collect();
        let others: HashSet<Option<&str>> = leagues(&world)
            .map(|one| Some(one.id.as_str()))
            .filter(|id| *id != Some(league.as_str()))
            .collect();
        assert_eq!(with_awards, others);
        assert_eq!(records.clubs.len(), world.teams.len() - clubs.len());
    }

    /// Given a world whose author wrote who won the awards of the last season
    /// When that season is played
    /// Then it brings no awards, and the clubs still have their rows
    #[test]
    fn a_season_with_authored_awards_brings_no_others() {
        let mut world = world();
        world
            .world_history
            .record_season_awards(HistoricalSeasonAwardsRecord {
                season: LAST_SEASON,
                competition_id: None,
                golden_boot: None,
                assist_king: None,
                player_of_year: None,
                clean_sheet_king: None,
                most_appearances: None,
                young_player: None,
                manager_of_season: None,
            });

        let records = last_season_of(&world);

        assert_eq!(records.awards, Vec::new());
        assert_eq!(records.clubs.len(), world.teams.len());
    }

    /// Given a world whose author put every manager at his club from 1 January 2033, in the middle of
    ///       its last season
    /// When that season is played
    /// Then no league names a manager of it, and the players have their awards
    #[test]
    fn a_season_before_the_champions_manager_came_names_none() {
        let mut world = world();
        world.world_history.managers_seated_by_the_world.clear();
        for spell in world
            .managers
            .iter_mut()
            .flat_map(|manager| &mut manager.career_history)
        {
            spell.start_date = "2033-01-01".to_string();
        }

        let records = last_season_of(&world);

        assert!(!records.awards.is_empty());
        for awards in &records.awards {
            assert_eq!(awards.manager_of_season, None);
            assert!(awards.golden_boot.is_some());
        }
    }

    /// Given a world with a split season, whose two halves have the same clubs
    /// When its last season is played
    /// Then every club has one row, those of the split season from the half that ended last, and the
    ///      first and the second of each table are rivals
    #[test]
    fn every_club_has_one_row_and_the_top_two_are_rivals() {
        let world = world();
        let played = play_on_a_copy(&world, LAST_SEASON as i32);

        let records = last_season_of(&world);

        let mut by_club: BTreeMap<&str, usize> = BTreeMap::new();
        let mut top_two: BTreeMap<&str, BTreeMap<u32, &str>> = BTreeMap::new();
        for (club, row) in &records.clubs {
            *by_club.entry(club).or_default() += 1;
            if row.league_position <= 2 {
                let league = top_two.entry(&row.competition_id).or_default();
                league.insert(row.league_position, club);
            }
            let filed_under = leagues(&played)
                .filter(|league| league_member_ids(league).contains(&club.as_str()))
                .max_by_key(|league| last_match_day(league).map(str::to_string))
                .expect("the club is in a league");
            assert_eq!(row.competition_id, filed_under.id, "{club}");
        }
        assert_eq!(by_club.len(), world.teams.len());
        assert!(by_club.values().all(|rows| *rows == 1), "{by_club:?}");
        let mut expected: Vec<(String, String)> = top_two
            .values()
            .map(|places| (places[&1].to_string(), places[&2].to_string()))
            .collect();
        expected.sort();
        let mut rivals = records.rivals.clone();
        rivals.sort();
        assert_eq!(rivals, expected);
    }

    /// Given a world with a manager at every club
    /// When its last season is played, its rows are put on the clubs and a career begins
    /// Then each manager is credited with his club's matches, and the champions' with a title
    #[test]
    fn a_clubs_row_is_its_managers_credit() {
        let mut world = world();
        let records = last_season_of(&world);
        for team in &mut world.teams {
            let rows = records.clubs.iter().filter(|(club, _)| *club == team.id);
            team.history.extend(rows.map(|(_, row)| row.clone()));
        }
        world.world_history.managers_owed_from = Some(LAST_SEASON);

        credit_managers_with_the_past(&mut world);

        for (club, row) in &records.clubs {
            let manager = world
                .managers
                .iter()
                .find(|manager| manager.team_id.as_ref() == Some(club))
                .unwrap_or_else(|| panic!("{club} has a manager"));
            let stats = &manager.career_stats;
            let title = u32::from(row.league_position == 1);
            assert_eq!(
                (stats.matches_managed, stats.trophies),
                (row.played, title),
                "{club}"
            );
        }
    }

    /// Given a played season
    /// When its records are read
    /// Then everyone who appeared has one row with his figures and his rating of all competitions, and
    ///      none says how good he was: that is not known
    #[test]
    fn a_players_row_is_his_season_in_every_competition() {
        let world = world();
        let played = play_on_a_copy(&world, LAST_SEASON as i32);

        let records = last_season_of(&world);

        let expected: Vec<(&str, u32, u32, u32, Option<u32>)> = played
            .players
            .iter()
            .filter(|player| player.team_id.is_some() && player.stats.appearances > 0)
            .map(|player| {
                let stats = &player.stats;
                (
                    player.id.as_str(),
                    stats.appearances,
                    stats.goals,
                    stats.assists,
                    Some(stats.minutes_played),
                )
            })
            .collect();
        let rows: Vec<(&str, u32, u32, u32, Option<u32>)> = records
            .players
            .iter()
            .map(|(id, row)| {
                (
                    id.as_str(),
                    row.appearances,
                    row.goals,
                    row.assists,
                    row.minutes,
                )
            })
            .collect();
        assert!(!rows.is_empty());
        assert_eq!(rows, expected);
        assert!(records.players.iter().all(|(_, row)| {
            row.season == LAST_SEASON && row.ovr.is_none() && row.potential.is_none()
        }));
        // A few minutes in one match earn no rating.
        let rated = |row: &CareerEntry| row.average_rating.is_some();
        assert!(
            records
                .players
                .iter()
                .all(|(_, row)| row.appearances < 5 || rated(row))
        );
    }
}
