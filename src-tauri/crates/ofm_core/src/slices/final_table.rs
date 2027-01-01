//! A league's final table, for the screens and the agents, until its new season kicks off.

use std::collections::BTreeMap;

use domain::league::{Fixture, League};
use domain::stats::StatsState;
use serde::Serialize;
use ts_rs::TS;

use crate::end_of_season::{FinalTable, final_table_on_show};
use crate::game::Game;
use crate::promotion::TableZones;
use crate::slices::player_names::{PlayerNameEntry, scorer_names};
use crate::slices::top_scorers::{Edition, TopScorer, top_scorers};

/// A league as its last season ended, and the day its new one starts.
#[derive(Debug, Serialize, TS)]
pub struct FinalTableView {
    /// The league with last season's number, clubs, table and matches. The matches have no reports:
    /// ask `get_match_report` for one.
    #[serde(serialize_with = "crate::wire::final_table_for_reader")]
    #[ts(as = "crate::wire::ReaderLeague<'static>")]
    pub competition: League,
    /// The places whose clubs changed division when the season ended.
    pub zones: TableZones,
    pub new_season_starts_on: String,
    /// The names of the players who scored in it.
    pub player_names: BTreeMap<String, PlayerNameEntry>,
    /// Its leading scorers, the best first.
    pub top_scorers: Vec<TopScorer>,
}

/// The final table `competition_id` shows today (`end_of_season::final_table_on_show`), or `None`
/// when it shows its own. `history` separates scorers who are level (`top_scorers`).
pub fn query_final_table(
    game: &Game,
    history: &StatsState,
    competition_id: &str,
) -> Result<Option<FinalTableView>, String> {
    let competitions = game.competitions_in_play();
    let competition = competitions
        .iter()
        .find(|competition| competition.id == competition_id)
        .ok_or("be.error.competitionNotFound")?;
    let table = final_table_on_show(competition, competitions, &game.edition_archive);
    Ok(table.map(|table| {
        let edition = Edition {
            season: table.edition.season,
            fixtures: &table.edition.fixtures,
        };
        let player_names = scorer_names(game, edition.fixtures);
        FinalTableView {
            zones: table.zones(competitions),
            top_scorers: top_scorers(&[edition], &player_names, history).remove(0),
            player_names,
            competition: as_it_ended(&table),
            new_season_starts_on: table.new_season_starts_on,
        }
    }))
}

/// The league with last season's facts and its own name, rules and place among the divisions. Its
/// transfers are left out: no table shows them. Its tables are in order, as a live league's reach
/// the screens.
fn as_it_ended(table: &FinalTable) -> League {
    let (edition, league) = (table.edition, table.competition);
    League {
        id: league.id.clone(),
        name: league.name.clone(),
        kind: league.kind.clone(),
        scope: league.scope.clone(),
        season: edition.season,
        region_id: league.region_id.clone(),
        country_id: league.country_id.clone(),
        required_region_ids: league.required_region_ids.clone(),
        participant_ids: edition.participant_ids.clone(),
        rules: league.rules.clone(),
        fixtures: edition.fixtures.iter().map(without_its_report).collect(),
        standings: edition.standings.clone(),
        groups: edition.groups.clone(),
        knockout_rounds: edition.knockout_rounds.clone(),
        transfer_log: Vec::new(),
        transfer_rumours: Vec::new(),
        priority: league.priority,
        berths: league.berths.clone(),
        season_start_month: league.season_start_month,
        season_start_day: league.season_start_day,
        name_key: league.name_key.clone(),
        calendar: league.calendar.clone(),
        logo: league.logo.clone(),
    }
    .with_tables_in_order()
}

fn without_its_report(fixture: &Fixture) -> Fixture {
    match &fixture.result {
        Some(result) => crate::wire::without_report(fixture, result),
        None => fixture.clone(),
    }
}

/// The leagues that show a final table today.
pub(super) fn leagues_with_a_final_table(game: &Game) -> Vec<String> {
    let competitions = game.competitions_in_play();
    competitions
        .iter()
        .filter(|league| final_table_on_show(league, competitions, &game.edition_archive).is_some())
        .map(|league| league.id.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::GameClock;
    use crate::end_of_season::final_table::test_support::{finished, renewed};
    use crate::slices::competitions::{CompetitionsQuery, query_competitions};
    use crate::test_support::rated_player;
    use domain::date::Day;
    use domain::league::{
        CompactMatchReport, CompletedTransfer, FixtureStatus, GoalEvent, GroupState,
        KnockoutRoundState, StandingEntry, TransferRumour,
    };
    use domain::manager::Manager;
    use domain::player::Position;
    use domain::retired_player::RetiredPlayer;

    /// A career in which "br-d1" ended its 2033 season on 4 December. "Ana Gol" scored in its first
    /// match, which has a report, and has retired since. The new season opens on 15 April.
    fn the_morning_after() -> Game {
        let mut edition = finished("br-d1", "2033-12-04");
        let result = edition.fixtures[0].result.as_mut().expect("a played match");
        result.report = Some(CompactMatchReport::default());
        result.home_scorers = vec![GoalEvent {
            player_id: "scorer".into(),
            minute: 9,
        }];
        let manager = Manager::new(
            "m".into(),
            "Alex".into(),
            "Manager".into(),
            "1980-01-01".into(),
            "GB".into(),
        );
        let clock = GameClock::new(Day::from_ymd(2033, 12, 5).expect("a date").noon());
        let mut game = Game::new(clock, manager, vec![], vec![], vec![], vec![]);
        game.competitions = vec![renewed(&edition, (2034, 4, 15))];
        game.edition_archive = vec![edition].into();
        let mut scorer = rated_player("scorer", "club-0", Position::Forward, 60);
        scorer.full_name = "Ana Gol".into();
        game.retired_players
            .push(RetiredPlayer::from_player(&scorer, "2033-12-04", 2033));
        game
    }

    /// Given a league that ended its season yesterday and was renewed the same evening
    /// When its final table is asked for
    /// Then last season's table and results come back, with its scorer's name and the new
    ///      season's first day, and no match carries its report
    #[test]
    fn a_renewed_league_answers_with_last_seasons_table_and_results() {
        let game = the_morning_after();
        let edition = &game.edition_archive[0];

        let view = query_final_table(&game, &StatsState::default(), "br-d1")
            .expect("a known league")
            .expect("last season's table");

        let shown = &view.competition;
        assert_eq!((shown.id.as_str(), shown.season), ("br-d1", 2033));
        assert_eq!(shown.standings[0].team_id, edition.standings[0].team_id);
        assert_eq!(shown.standings[0].played, 6);
        assert_eq!(shown.fixtures.len(), edition.fixtures.len());
        let results = || shown.fixtures.iter().filter_map(|f| f.result.as_ref());
        assert_eq!(results().count(), edition.fixtures.len());
        assert!(results().all(|result| result.report.is_none()));
        assert_eq!(view.player_names["scorer"].full_name, "Ana Gol");
        assert_eq!(view.top_scorers[0].player_id, "scorer");
        assert_eq!(view.new_season_starts_on, "2034-04-15");
    }

    /// Given a renewed league no screen would list, since its new season has no result
    /// When Tournaments asks for the competitions, before and after the first match
    /// Then the league is named as one with a final table, and no longer once it has a result
    #[test]
    fn tournaments_is_told_which_leagues_show_a_final_table() {
        let mut game = the_morning_after();
        let listed = |game: &Game| {
            query_competitions(game, &StatsState::default(), &CompetitionsQuery {})
                .final_table_competition_ids
        };

        let before = listed(&game);
        game.competitions[0].fixtures[0].status = FixtureStatus::Completed;
        let after = listed(&game);

        assert_eq!(before, ["br-d1"]);
        assert!(after.is_empty(), "{after:?}");
    }

    /// Given a renewed league with a transfer and a rumour on record
    /// When its final table is asked for
    /// Then neither comes with it
    #[test]
    fn a_final_table_carries_no_transfers() {
        let mut game = the_morning_after();
        game.competitions[0].transfer_log = vec![CompletedTransfer {
            date: "2033-12-04".into(),
            from_team_id: "club-0".into(),
            to_team_id: "club-1".into(),
            player_id: "scorer".into(),
            fee: 1,
        }];
        game.competitions[0].transfer_rumours = vec![TransferRumour {
            id: "rumour".into(),
            date: "2033-12-04".into(),
            player_id: "scorer".into(),
            player_name: "Ana Gol".into(),
            team_id: "club-1".into(),
            team_name: "Club".into(),
        }];

        let league = query_final_table(&game, &StatsState::default(), "br-d1")
            .expect("a known league")
            .expect("last season's table")
            .competition;

        assert!(league.transfer_log.is_empty());
        assert!(league.transfer_rumours.is_empty());
    }

    /// Given an edition whose table and group are kept out of order
    /// When its final table is asked for
    /// Then both come in table order, and the archive keeps its own
    #[test]
    fn a_final_table_and_its_groups_come_in_table_order() {
        let row = |team: &str, points| StandingEntry {
            points,
            ..StandingEntry::new(team.into())
        };
        let mut game = the_morning_after();
        let mut edition = game.edition_archive[0].clone();
        edition.standings = vec![row("second", 1), row("first", 3)];
        edition.groups = vec![GroupState {
            standings: vec![row("runner-up", 1), row("winner", 3)],
            ..Default::default()
        }];
        game.edition_archive = vec![edition].into();

        let league = query_final_table(&game, &StatsState::default(), "br-d1")
            .expect("a known league")
            .expect("last season's table")
            .competition;

        assert_eq!(league.standings[0].team_id, "first");
        assert_eq!(league.groups[0].standings[0].team_id, "winner");
        assert_eq!(game.edition_archive[0].standings[0].team_id, "second");
    }

    /// Given an edition that ended with a knockout round
    /// When its final table is sent
    /// Then the round comes with its stage, as a live competition's does
    #[test]
    fn a_final_tables_knockout_rounds_come_with_their_stage() {
        let mut game = the_morning_after();
        let mut edition = game.edition_archive[0].clone();
        edition.knockout_rounds = vec![KnockoutRoundState {
            name: "Final".into(),
            ..Default::default()
        }];
        game.edition_archive = vec![edition].into();

        let view = query_final_table(&game, &StatsState::default(), "br-d1")
            .expect("a known league")
            .expect("last season's table");

        let sent = serde_json::to_value(&view).expect("a final table serializes");
        assert_eq!(
            sent["competition"]["knockout_rounds"][0]["stage"]["kind"],
            "final"
        );
    }

    /// Given a manager whose club went up from the league that ended yesterday
    /// When Tournaments asks which competition to open on, before and after the new season's first
    /// match
    /// Then it is the league the club finished in, and then the club's own
    #[test]
    fn tournaments_opens_on_the_league_a_promoted_club_finished_in() {
        let mut game = the_morning_after();
        let club = game.edition_archive[0].participant_ids[0].clone();
        game.manager.team_id = Some(club.clone());
        game.competitions[0]
            .participant_ids
            .retain(|id| *id != club);
        game.competitions[0]
            .standings
            .retain(|row| row.team_id != club);
        let mut above = League::new(
            "br-d0".into(),
            "br-d0".into(),
            2034,
            &[club, "rival".into()],
        );
        above.fixtures = vec![Fixture {
            date: "2034-04-15".into(),
            ..Default::default()
        }];
        game.competitions.insert(0, above);
        let opens_on = |game: &Game| {
            query_competitions(game, &StatsState::default(), &CompetitionsQuery {})
                .user_competition_id
        };

        let before = opens_on(&game);
        game.competitions[0].fixtures[0].status = FixtureStatus::Completed;
        let after = opens_on(&game);

        assert_eq!(before.as_deref(), Some("br-d1"));
        assert_eq!(after.as_deref(), Some("br-d0"));
    }

    /// Given a career with one league
    /// When the final table of another is asked for
    /// Then it is refused as an unknown competition
    #[test]
    fn an_unknown_leagues_final_table_is_refused() {
        let refusal = query_final_table(&the_morning_after(), &StatsState::default(), "elsewhere")
            .map(|table| table.is_some());

        assert_eq!(refusal, Err("be.error.competitionNotFound".to_string()));
    }
}
