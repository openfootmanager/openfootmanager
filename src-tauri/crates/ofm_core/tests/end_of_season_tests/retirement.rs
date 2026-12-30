use super::*;
use domain::player::SquadRole;
use ofm_core::slices::scouted_report::query_scouted_report;
use ofm_core::squad_floor::squad_shortfall;

pub(super) fn spring() -> Game {
    let mut game = game_with_a_league_still_being_played();
    game.seed = 57;
    game.competitions[2].season = 2026;
    game.competitions[2].fixtures[1].date = "2026-08-15".into();
    game.competitions[2].fixtures[0].date = "2026-02-01".into();
    game.competitions[2].season_start_month = 2;
    game.competitions[2].season_start_day = 1;
    for fixture in &mut game.competitions[2].fixtures {
        fixture.competition_id = "bra-1".into();
    }
    game
}

pub(super) fn final_day(game: &mut Game) {
    game.clock.current_date = Utc.with_ymd_and_hms(2026, 8, 15, 12, 0, 0).unwrap();
    game.active_competition_ids = vec!["eng-1".into()];
    ofm_core::turn::process_day(game);
    let league = game.competitions.iter().find(|l| l.id == "bra-1").unwrap();
    assert!(ofm_core::end_of_season::is_regenerated_at_rollover(league));
}

fn player<'a>(game: &'a Game, id: &str) -> &'a Player {
    game.players.iter().find(|p| p.id == id).unwrap()
}

fn youngster(club: &str) -> Player {
    let mut youth = make_player("youth", "Junior", club, Position::Midfielder);
    youth.date_of_birth = "2009-01-01".into();
    youth.potential = 95;
    youth.squad_role = SquadRole::Youth;
    youth
}

pub(super) fn following_spring(game: &mut Game) {
    game.clock.current_date = Utc.with_ymd_and_hms(2027, 5, 20, 12, 0, 0).unwrap();
    play_out(game, "eng-1");
    play_out(game, "eng-2");
    advance_to_next_season(game).unwrap();
}

/// Given a veteran with a match left in Brazil, when England rolls over and Brazil plays out,
/// then he leaves on the Brazilian final day, with his final appearances and award intact.
#[test]
fn a_veteran_finishes_his_own_league_before_retiring() {
    let mut game = spring();
    let mut star = veteran("star", "bra-a", "bra-1", 30);
    star.stage_contract_end(Some("2028-06-30".into()));
    star.transfer_listed = true;
    game.players.push(star);
    advance_to_next_season(&mut game).unwrap();
    let playing = player(&game, "star");
    assert_eq!(playing.team_id.as_deref(), Some("bra-a"));
    assert_eq!(playing.contract_end(), Some("2028-06-30"));
    assert!(playing.transfer_listed);
    let star = game.players.iter_mut().find(|p| p.id == "star").unwrap();
    star.stats.appearances = 3;
    star.stats.goals = 2;
    star.league_stats_by_competition
        .get_mut("bra-1")
        .unwrap()
        .goals += 2;
    final_day(&mut game);
    assert_retired(&game, "star");
    let record = game
        .retired_players
        .iter()
        .find(|p| p.id == "star")
        .unwrap();
    assert_eq!(record.retired_on, "2026-08-15");
    assert_eq!(record.retired_season, 2026);
    assert_eq!(record.career.iter().map(|row| row.goals).sum::<u32>(), 32);
    assert!(game.managers.iter().any(|m| m.id == "mgr_retired_star"));
    following_spring(&mut game);
    assert_eq!(top_scorer(recorded(&game, "bra-1", 2026)), ("star", 32.0));
    assert!(game.world_history.departed_contenders.is_empty());
}

/// Given a manager in a later league, when another league ends on a live match day,
/// then the earlier league's players retire without waiting for the manager.
#[test]
fn an_earlier_league_finishes_on_the_live_day_path() {
    let mut game = spring();
    game.manager.hire("bra-b".into());
    game.players.push(veteran("early", "team1", "eng-1", 20));
    game.competitions[0].fixtures[1].date = "2026-05-20".into();
    assert!(!is_season_complete(&game));
    ofm_core::turn::finish_live_match_day(&mut game);
    assert_retired(&game, "early");
}

/// Given a youth still playing after the user's rollover, when his own season and the next
/// global rollover pass, then he develops once and only then does the report go stale.
#[test]
fn a_youngster_develops_once_across_two_rollovers() {
    let mut game = spring();
    for (position, count) in [
        (Position::Goalkeeper, 4),
        (Position::Defender, 6),
        (Position::Midfielder, 6),
        (Position::Forward, 4),
    ] {
        for n in 0..count {
            let id = format!("cover-{position:?}-{n}");
            game.players
                .push(make_player(&id, &id, "bra-a", position.clone()));
        }
    }
    let youth = youngster("bra-a");
    let before = youth.attributes.clone();
    game.scouted_players.push(ofm_core::game::ScoutedPlayer {
        player_id: youth.id.clone(),
        scouted_on: "2026-04-01".into(),
        attributes: before.clone(),
        potential: None,
        scout_name: None,
    });
    game.players.push(youth);
    advance_to_next_season(&mut game).unwrap();
    assert_eq!(player(&game, "youth").attributes, before);
    assert_eq!(player(&game, "youth").squad_role, SquadRole::Youth);
    assert!(!query_scouted_report(&game, "youth").unwrap().out_of_date);
    let mut once = player(&game, "youth").clone();
    let mut stream = game.rng_for("development/youth", "2026-08-15");
    ofm_core::development::develop_one_season(&mut once, 17, game.seed, &mut stream);
    final_day(&mut game);
    let developed = player(&game, "youth").attributes.clone();
    assert_ne!(developed, before);
    assert_eq!(developed, once.attributes);
    assert!(query_scouted_report(&game, "youth").unwrap().out_of_date);
    following_spring(&mut game);
    assert_eq!(player(&game, "youth").attributes, developed);
}

/// Given a player already developed in England, when he transfers into Brazil's running season,
/// then its end does not develop him again.
#[test]
fn a_transfer_into_an_overlapping_season_cannot_double_development() {
    let mut game = spring();
    let youth = youngster("team1");
    let before = youth.attributes.clone();
    game.players.push(youth);
    advance_to_next_season(&mut game).unwrap();
    let mover = game.players.iter_mut().find(|p| p.id == "youth").unwrap();
    let developed = mover.attributes.clone();
    assert_ne!(developed, before);
    mover
        .record_movement(PlayerMovementEntry {
            from_team_id: Some("team1".into()),
            to_team_id: Some("bra-a".into()),
            ..PlayerMovementEntry::new("2026-07-01", PlayerMovementKind::PermanentTransfer)
        })
        .unwrap();
    mover.team_id = Some("bra-a".into());
    play_out(&mut game, "bra-1");
    following_spring(&mut game);
    assert_eq!(player(&game, "youth").attributes, developed);
}

/// Given a player still due to develop, when he moves to England before Brazil finishes,
/// then he finishes England's next season and retires there.
#[test]
fn a_transfer_out_of_an_unfinished_league_follows_the_new_club() {
    let mut game = spring();
    game.players.push(veteran("mover", "bra-a", "bra-1", 7));
    advance_to_next_season(&mut game).unwrap();
    let mover = game.players.iter_mut().find(|p| p.id == "mover").unwrap();
    mover
        .record_movement(PlayerMovementEntry {
            from_team_id: Some("bra-a".into()),
            to_team_id: Some("team1".into()),
            ..PlayerMovementEntry::new("2026-07-01", PlayerMovementKind::PermanentTransfer)
        })
        .unwrap();
    mover.team_id = Some("team1".into());
    final_day(&mut game);
    assert_eq!(player(&game, "mover").team_id.as_deref(), Some("team1"));
    following_spring(&mut game);
    assert_retired(&game, "mover");
}

/// Given a free agent and a player outside the league system, when the user advances,
/// then both still retire on that day.
#[test]
fn players_without_a_league_keep_the_global_date() {
    let mut game = spring();
    game.teams.push(make_club("outside", "BR", 500));
    game.players.push(released_scorer("free", 3));
    game.players.push(veteran("outside", "outside", "bra-1", 1));
    advance_to_next_season(&mut game).unwrap();
    assert_retired(&game, "free");
    assert_retired(&game, "outside");
}

/// Given an old save whose global pass already reached Brazil, when its league finishes,
/// then that edition cannot apply a second pass to the players it kept.
#[test]
fn an_old_save_does_not_age_an_unfinished_season_twice() {
    let mut game = spring();
    game.last_season_rollover_on = Some("2026-04-20".into());
    let youth = youngster("bra-a");
    let before = youth.attributes.clone();
    game.players.push(youth);
    play_out(&mut game, "bra-1");
    advance_to_next_season(&mut game).unwrap();
    assert_eq!(player(&game, "youth").attributes, before);
}

/// Given two halves with the same clubs and season, when the opening table ends first,
/// then the veteran stays through the closing table.
#[test]
fn the_first_half_of_a_split_season_does_not_retire_anyone() {
    let mut game = spring();
    let mut opening = game.competitions[2].clone();
    opening.id = "opening".into();
    opening.fixtures.pop();
    opening.fixtures[0].competition_id = opening.id.clone();
    opening.fixtures[0].id = "opening-match".into();
    game.competitions.push(opening);
    game.players.push(veteran("split", "bra-a", "bra-1", 20));
    advance_to_next_season(&mut game).unwrap();
    assert_eq!(player(&game, "split").team_id.as_deref(), Some("bra-a"));
    final_day(&mut game);
    assert_retired(&game, "split");
}

/// Given an AI club with two senior keepers and an academy replacement,
/// when one retires on its own final day, then the squad is whole that same day.
#[test]
fn an_off_calendar_retirement_replenishes_the_squad_before_tomorrow() {
    let mut game = spring();
    for (position, count) in [
        (Position::Goalkeeper, 1),
        (Position::Defender, 5),
        (Position::Midfielder, 5),
        (Position::Forward, 3),
    ] {
        for n in 0..count {
            let id = format!("{position:?}-{n}");
            game.players
                .push(make_player(&id, &id, "bra-a", position.clone()));
        }
    }
    let mut keeper = veteran("old", "bra-a", "bra-1", 0);
    keeper.position = Position::Goalkeeper;
    keeper.natural_position = Position::Goalkeeper;
    game.players.push(keeper);
    let mut reserve = youngster("bra-a");
    reserve.position = Position::Goalkeeper;
    reserve.natural_position = Position::Goalkeeper;
    game.players.push(reserve);
    game.competitions[0].fixtures[1].status = FixtureStatus::Scheduled;
    game.competitions[0].fixtures[1].date = "2026-09-20".into();
    game.competitions[0].fixtures[1].result = None;
    assert!(squad_shortfall(&game, "bra-a").is_empty());
    final_day(&mut game);
    assert_retired(&game, "old");
    assert_eq!(player(&game, "youth").squad_role, SquadRole::Senior);
    assert!(
        game.squad_floor_top_ups
            .iter()
            .all(|entry| entry.team_id != "bra-a")
    );
    assert!(squad_shortfall(&game, "bra-a").is_empty());
}

/// Given a completed opening table and an unstarted closing half of the same year,
/// when the team takes a player after his own season ends, then a renewed opening
/// table cannot erase the overlap with the season he has just finished.
#[test]
fn a_transfer_between_halves_does_not_age_again_at_the_closing_table() {
    let mut game = spring();
    let mut opening = game.competitions[2].clone();
    opening.id = "opening".into();
    opening.calendar = Some(CalendarMetadata {
        league_legs: Some(2),
        ..Default::default()
    });
    opening.standings = vec![
        make_standing("bra-a", 0, 2, 0, 0, 0),
        make_standing("bra-b", 0, 2, 0, 0, 0),
    ];
    for (index, fixture) in opening.fixtures.iter_mut().enumerate() {
        fixture.competition_id = opening.id.clone();
        fixture.id = format!("first-{index}");
        fixture.date = format!("2026-02-0{}", 1 + index * 7);
        fixture.status = FixtureStatus::Completed;
        fixture.result = Some(MatchResult::default());
    }
    game.competitions.push(opening);
    let closing = &mut game.competitions[2];
    closing.fixtures[0].date = "2026-07-10".into();
    closing.fixtures[0].status = FixtureStatus::Scheduled;
    closing.fixtures[0].result = None;
    for entry in &mut closing.standings {
        *entry = StandingEntry::new(entry.team_id.clone());
    }
    game.players.push(youngster("team1"));
    advance_to_next_season(&mut game).unwrap();
    assert!(
        game.edition_archive
            .iter()
            .any(|e| e.is_edition_of("opening", 2026))
    );
    let mover = game.players.iter_mut().find(|p| p.id == "youth").unwrap();
    let developed = mover.attributes.clone();
    mover.team_id = Some("bra-a".into());
    play_out(&mut game, "bra-1");
    following_spring(&mut game);
    assert_eq!(player(&game, "youth").attributes, developed);
}

/// Given a career saved before rollover dates with the manager out of work,
/// when a league that was running at the archived rollover ends,
/// then that last world-wide pass still counts.
#[test]
fn an_unemployed_managers_old_save_remembers_the_last_league_end() {
    let mut game = spring();
    game.manager.team_id = None;
    game.edition_archive
        .push(domain::edition_archive::CompletedEdition {
            competition_id: "eng-1".into(),
            season: 2025,
            completed_on: "2026-04-20".into(),
            champion_id: "team1".into(),
            participant_ids: vec!["team1".into(), "team2".into()],
            standings: vec![],
            groups: vec![],
            knockout_rounds: vec![],
            fixtures: vec![],
        });
    let youth = youngster("bra-a");
    let before = youth.attributes.clone();
    game.players.push(youth);
    play_out(&mut game, "bra-1");
    advance_to_next_season(&mut game).unwrap();
    assert_eq!(player(&game, "youth").attributes, before);
}

/// Given a player changing leagues after the destination's last match,
/// when that finished table is renewed, then he does not retire for a season he missed.
#[test]
fn a_new_arrival_does_not_retire_for_a_season_that_ended_before_he_joined() {
    let mut game = spring();
    let mut mover = veteran("late", "bra-a", "bra-1", 7);
    mover
        .record_movement(PlayerMovementEntry {
            from_team_id: Some("bra-a".into()),
            to_team_id: Some("team1".into()),
            ..PlayerMovementEntry::new("2026-05-18", PlayerMovementKind::PermanentTransfer)
        })
        .unwrap();
    mover.team_id = Some("team1".into());
    game.players.push(mover);
    advance_to_next_season(&mut game).unwrap();
    assert_eq!(player(&game, "late").team_id.as_deref(), Some("team1"));
    final_day(&mut game);
    following_spring(&mut game);
    assert_retired(&game, "late");
}

/// Given a player whose league is still running at rollover and whose deal ends in July,
/// when his contract expires before the final fixture, then he leaves as a free agent
/// and no longer retires with that league.
#[test]
fn a_contract_can_expire_between_the_two_season_ends() {
    let mut game = spring();
    let mut veteran = veteran("released", "bra-a", "bra-1", 7);
    veteran.stage_contract_end(Some("2026-07-01".into()));
    veteran.stage_wage(1000);
    game.players.push(veteran);
    advance_to_next_season(&mut game).unwrap();
    assert_eq!(player(&game, "released").wage(), 1000);
    game.clock.current_date = Utc.with_ymd_and_hms(2026, 7, 1, 12, 0, 0).unwrap();
    ofm_core::contracts::process_contract_expiries(&mut game);
    let released = player(&game, "released");
    assert!(released.team_id.is_none());
    assert_eq!(released.wage(), 0);
    assert!(released.contract_end().is_none());
    final_day(&mut game);
    assert!(!player(&game, "released").retired);
    following_spring(&mut game);
    assert_retired(&game, "released");
    let retired = game
        .retired_players
        .iter()
        .find(|p| p.id == "released")
        .unwrap();
    assert_eq!(retired.retired_on, "2027-05-20");
}
