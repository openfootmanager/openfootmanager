use super::league_awards::{
    advance_in_may, assert_retired, brazilian_loan, play_out, recorded, released_scorer, spring,
    top_scorer, veteran,
};
use super::*;
use domain::date::Day;
use domain::player::{PlayerMovementEntry, PlayerMovementKind, SquadRole};
use ofm_core::squad_floor::squad_shortfall;

fn brazil(game: &Game) -> &League {
    game.competitions.iter().find(|l| l.id == "bra-1").unwrap()
}

/// Plays on from the day of Brazil's last match until the league has ended, and closed that day.
fn final_day(game: &mut Game) {
    let season = brazil(game).season;
    let last = brazil(game)
        .fixtures
        .iter()
        .find(|f| f.counts_for_league_standings() && f.status == FixtureStatus::Scheduled)
        .unwrap();
    game.clock.current_date = Day::parse_lenient(&last.date).unwrap().noon().into();
    game.followed_competition_ids = vec!["eng-1".into()];
    // The jump above can leave a World Cup unplayed, which then takes the dates
    // this match was on and postpones it, so play on until the league has ended.
    for _ in 0..60 {
        ofm_core::turn::process_day(game);
        if brazil(game).season > season {
            return;
        }
    }
    panic!("bra-1 had not finished 60 days after its last scheduled match");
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

/// Given a veteran with one match left in Brazil, when England rolls over and Brazil's season then
/// ends, then he keeps his deal through the final match and wins the award on retirement.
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
    let final_day = game.clock.current_date - chrono::Duration::days(1);
    assert_eq!(record.retired_on, final_day.format("%Y-%m-%d").to_string());
    assert_eq!(record.career.iter().map(|row| row.goals).sum::<u32>(), 32);
    assert!(game.managers.iter().any(|m| m.id == "mgr_retired_star"));
    assert_eq!(top_scorer(recorded(&game, "bra-1", 2026)), ("star", 32.0));
    assert!(game.world_history.departed_contenders.is_empty());
}

/// Given a contracted 32-year-old in a running league, when the user rolls over,
/// then he keeps his first chance to defer retirement for a later season.
#[test]
fn a_player_of_32_keeps_his_first_retirement_deferral() {
    let mut game = spring();
    let mut forward = make_player("forward", "Forward", "bra-a", Position::Forward);
    forward.date_of_birth = "1994-01-01".into();
    forward.stage_contract_end(Some("2029-06-30".into()));
    game.players.push(forward);

    advance_to_next_season(&mut game).unwrap();

    assert!(!player(&game, "forward").season_stints.retirement_deferred);
}

/// Given a veteran whose league is still running, when the user rolls over,
/// then he waits to retire but ages that summer like everyone else.
#[test]
fn a_veteran_who_waits_to_retire_still_ages_at_the_rollover() {
    let mut game = spring();
    let waiting = veteran("waiting", "bra-a", "bra-1", 3);
    let mut expected = waiting.clone();
    game.players.push(waiting.clone());

    advance_to_next_season(&mut game).unwrap();

    develop_once(&game, &mut expected, 46, "2026-05-20");
    assert_ne!(expected.attributes, waiting.attributes);
    let aged = player(&game, "waiting");
    assert!(aged.season_stints.retirement_deferred);
    assert_eq!(aged.attributes, expected.attributes);
}

/// Given contracted 33-year-olds whose league has a postponed match,
/// when the second rollover reviews them, then a survivor can defer again at the third.
#[test]
fn a_veteran_who_plays_on_after_review_can_defer_retirement_again() {
    let mut game = spring();
    game.competitions[2].fixtures[1].date = "2028-08-15".into();
    // The retirement roll hashes the id and season. Let the rollover pick a
    // survivor so the test does not depend on a particular hash implementation.
    let ids: Vec<_> = (0..12).map(|n| format!("veteran-{n}")).collect();
    for id in &ids {
        let mut forward = make_player(id, id, "bra-a", Position::Forward);
        forward.date_of_birth = "1993-01-01".into();
        forward.stage_contract_end(Some("2029-06-30".into()));
        game.players.push(forward);
    }
    advance_to_next_season(&mut game).unwrap();
    for id in &ids {
        assert!(player(&game, id).season_stints.retirement_deferred);
    }

    advance_in_may(&mut game, 2027);
    let reviewed = game
        .players
        .iter()
        .find(|p| ids.contains(&p.id))
        .expect("at least one of the twelve contracted veterans must play on at 34");
    assert_eq!(reviewed.contract_end(), Some("2029-06-30"));
    assert!(!reviewed.season_stints.retirement_deferred);
    let survivor = reviewed.id.clone();

    advance_in_may(&mut game, 2028);
    assert!(player(&game, &survivor).season_stints.retirement_deferred);
}

/// Given a veteran selected by the hosts at the May rollover, when his club
/// plays its final league fixture before the World Cup, then he is still available.
#[test]
fn a_world_cup_player_stays_available_after_his_last_club_match() {
    let mut game = spring();
    game.competitions[2].fixtures[1].date = "2026-05-24".into();
    let mut international = veteran("international", "bra-a", "bra-1", 7);
    international.football_nation = "US".into();
    game.players.push(international);
    advance_to_next_season(&mut game).unwrap();
    let selected = |game: &Game| {
        game.national_teams.iter().any(|team| {
            team.football_nation == "US"
                && team.squad_player_ids.iter().any(|id| id == "international")
        })
    };
    assert!(selected(&game));
    final_day(&mut game);
    assert!(selected(&game));
    assert_eq!(
        player(&game, "international").team_id.as_deref(),
        Some("bra-a")
    );
}

fn pyramid_with_a_cup_final() -> Game {
    let mut game = spring();
    let division = &mut game.competitions[0];
    division.fixtures[1].date = "2026-05-20".into();
    division.fixtures[1]
        .result
        .as_mut()
        .unwrap()
        .away_scorers
        .push(domain::league::GoalEvent {
            player_id: "star".into(),
            minute: 42,
        });
    let lower = &mut game.competitions[1];
    let mut last = make_completed_fixture("lower-final", "team4", "team3", 0, 0);
    last.competition_id = lower.id.clone();
    last.date = "2026-06-03".into();
    last.status = FixtureStatus::Scheduled;
    last.result = None;
    lower.fixtures.push(last);
    game.competitions
        .push(ofm_core::schedule::generate_knockout_cup(
            "Cup",
            2025,
            &["team1".into(), "team2".into()],
            Day::from_ymd(2026, 5, 27).unwrap().midnight(),
            CompetitionType::Cup,
            CompetitionScope::Domestic,
        ));
    game.sync_legacy_league();
    assert!(!is_season_complete(&game));
    game
}

fn finish_pyramid(game: &mut Game) {
    game.clock.current_date = Day::from_ymd(2026, 6, 4).unwrap().noon().into();
    play_out(game, "eng-2");
    advance_to_next_season(game).unwrap();
}

/// Given a young player who stays at the club while the lower tier finishes,
/// when the pyramid rolls over, then his career records his ability before development.
#[test]
fn a_player_who_stays_keeps_his_pre_development_career_rating() {
    let mut game = pyramid_with_a_cup_final();
    let mut youth = youngster("team1");
    youth.stats.appearances = 10;
    ofm_core::player_rating::refresh_player_derived(&mut youth, game.clock.today());
    let before = (youth.ovr, youth.potential);
    game.players.push(youth);
    ofm_core::turn::finish_live_match_day(&mut game);
    finish_pyramid(&mut game);
    let stayed = player(&game, "youth");
    let row = stayed.career.last().unwrap();
    assert_eq!((row.ovr, row.potential), (Some(before.0), Some(before.1)));
    assert_ne!(stayed.ovr, before.0);
}

/// Given the user's top scorer and a cup final before the lower tier finishes,
/// when the last league round is reported, then he remains available through the cup.
#[test]
fn a_top_scorer_stays_for_the_cup_before_the_pyramid_rolls_over() {
    let mut game = pyramid_with_a_cup_final();
    game.players.push(veteran("star", "team1", "eng-1", 31));
    let round = ofm_core::matchday::LeagueRoundContext {
        date: "2026-05-20".into(),
        matchday: 1,
        previous_standings: game.competitions[0].standings.clone(),
    };
    ofm_core::turn::finish_live_match_day(&mut game);
    let summary = ofm_core::turn::build_round_summary(&game, &round).unwrap();
    assert!(
        summary
            .top_scorer_delta
            .iter()
            .any(|s| s.player_id == "star" && s.previous_goals == 30)
    );
    let cup = game
        .competitions
        .iter_mut()
        .find(|l| l.name == "Cup")
        .unwrap();
    assert_eq!(cup.fixtures[0].status, FixtureStatus::Scheduled);
    cup.fixtures[0].status = FixtureStatus::Completed;
    cup.fixtures[0].result = Some(MatchResult {
        home_goals: 1,
        ..Default::default()
    });
    assert_eq!(player(&game, "star").team_id.as_deref(), Some("team1"));
    finish_pyramid(&mut game);
    assert_retired(&game, "star");
}

/// Given a loan that spans England's rollover but ends before Brazil finishes,
/// when the player returns in July, then he develops each year and retires back home.
#[test]
fn a_returning_loanee_does_not_lose_a_year_of_development() {
    let mut game = spring();
    let mut youth = youngster("bra-a");
    youth.active_loan = Some(brazilian_loan("2026-07-01"));
    let mut old = veteran("old", "bra-a", "bra-1", 10);
    old.active_loan = youth.active_loan.clone();
    let mut expected = youth.clone();
    game.players.extend([youth, old]);
    advance_to_next_season(&mut game).unwrap();
    develop_once(&game, &mut expected, 17, "2026-05-20");
    assert_eq!(player(&game, "youth").attributes, expected.attributes);
    assert!(player(&game, "old").active_loan.is_some());
    game.clock.current_date = Day::from_ymd(2026, 7, 1).unwrap().noon().into();
    ofm_core::transfers::process_loan_returns(&mut game);
    assert_eq!(player(&game, "old").team_id.as_deref(), Some("team3"));
    play_out(&mut game, "bra-1");
    advance_in_may(&mut game, 2027);
    develop_once(&game, &mut expected, 18, "2027-05-20");
    assert_eq!(player(&game, "youth").attributes, expected.attributes);
    assert_retired(&game, "old");
}

fn develop_once(game: &Game, player: &mut Player, age: i32, day: &str) {
    let mut stream = game.rng_for(&format!("development/{}", player.id), day);
    ofm_core::development::develop_one_season(player, age, game.seed, &mut stream);
    let on = Day::parse_lenient(day).unwrap();
    ofm_core::player_rating::refresh_player_derived(player, on);
}

fn leaves_after_final(destination: Option<&str>) {
    let mut game = spring();
    game.teams.push(make_club("outside", "BR", 500));
    game.players.push(youngster("bra-a"));
    advance_to_next_season(&mut game).unwrap();
    final_day(&mut game);
    // Dated from the clock: the final can be played later than it was first due.
    let after_final = game.clock.today().to_iso();
    let mover = game.players.iter_mut().find(|p| p.id == "youth").unwrap();
    mover
        .record_movement(PlayerMovementEntry {
            from_team_id: Some("bra-a".into()),
            to_team_id: destination.map(str::to_owned),
            ..PlayerMovementEntry::new(
                after_final,
                if destination.is_some() {
                    PlayerMovementKind::PermanentTransfer
                } else {
                    PlayerMovementKind::Released
                },
            )
        })
        .unwrap();
    mover.team_id = destination.map(str::to_owned);
    let mut expected = mover.clone();
    develop_once(&game, &mut expected, 18, "2027-05-20");
    advance_in_may(&mut game, 2027);
    assert_eq!(player(&game, "youth").attributes, expected.attributes);
}

/// Given a player released after his league ends, when the next rollover comes,
/// then he develops as a free agent even though his last match was after the previous rollover.
#[test]
fn a_free_agent_after_the_final_still_develops_at_rollover() {
    leaves_after_final(None);
}

/// Given a player who moves outside the league system after his final,
/// when the next rollover comes, then he develops with the rest of the world.
#[test]
fn a_move_outside_the_league_system_does_not_skip_a_year() {
    leaves_after_final(Some("outside"));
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

fn postpone_kickoff(game: &mut Game) {
    let league = &mut game.competitions[2];
    league.standings = vec![
        make_standing("bra-a", 0, 0, 0, 0, 0),
        make_standing("bra-b", 0, 0, 0, 0, 0),
    ];
    league.fixtures[0].date = "2026-07-01".into();
    league.fixtures[0].status = FixtureStatus::Scheduled;
    league.fixtures[0].result = None;
}

/// Given a league with only future fixtures and no matches played, when the user
/// rolls over, then a veteran does not have to play another season to retire.
#[test]
fn a_player_waiting_for_his_first_fixture_can_still_retire() {
    let mut game = spring();
    postpone_kickoff(&mut game);
    game.players.push(veteran("waiting", "bra-a", "bra-1", 0));
    advance_to_next_season(&mut game).unwrap();
    assert_retired(&game, "waiting");
}

fn split_season() -> Game {
    let mut game = spring();
    let mut opening = game.competitions[2].clone();
    opening.id = "opening".into();
    for (i, f) in opening.fixtures.iter_mut().enumerate() {
        f.competition_id = "opening".into();
        f.id = format!("opening-{i}");
        f.status = FixtureStatus::Completed;
        f.result = Some(MatchResult::default());
        f.date = format!("2026-02-0{}", 1 + i * 7);
    }
    game.competitions.push(opening);
    game
}

/// Given a completed opening half with a closing half still to come,
/// when the user rolls over between halves, then the veteran stays for the closing half.
#[test]
fn a_player_does_not_retire_during_the_break_between_halves() {
    let mut game = split_season();
    postpone_kickoff(&mut game);
    game.players.push(veteran("first", "bra-a", "opening", 7));
    advance_to_next_season(&mut game).unwrap();
    assert_eq!(player(&game, "first").team_id.as_deref(), Some("bra-a"));
}

/// As in a save from before the two halves of a year closed together: the rollover renewed the
/// opening half as soon as it had ended, and its next edition began with the closing half still going.
fn renew_the_opening_half_alone(game: &mut Game) {
    let halves = &mut game.competitions;
    let opening = halves.iter_mut().find(|l| l.id == "opening").unwrap();
    let first_day = Day::from_ymd(2027, 2, 1).unwrap();
    ofm_core::schedule::regenerate_league_for_season(opening, 2027, first_day);
    opening.fixtures[0].status = FixtureStatus::Completed;
    opening.fixtures[0].result = Some(MatchResult::default());
    opening.fixtures[1].date = "2027-06-18".into();
}

/// Given an older save whose split league is on its next opening half before the closing half ends,
/// when the closing half and then the whole next year finish, then each releases its veterans.
#[test]
fn successive_split_seasons_finish_even_with_the_next_opening_under_way() {
    let mut game = split_season();
    game.players.push(veteran("first", "bra-a", "bra-1", 7));
    advance_to_next_season(&mut game).unwrap();
    assert_eq!(player(&game, "first").team_id.as_deref(), Some("bra-a"));
    renew_the_opening_half_alone(&mut game);
    play_out(&mut game, "bra-1");
    // A new veteran has no deferral to fall back on. The completed year alone must count.
    game.players.push(veteran("arrival", "bra-b", "bra-1", 5));
    advance_in_may(&mut game, 2027);
    assert_retired(&game, "first");
    assert_retired(&game, "arrival");
    game.players.push(veteran("second", "bra-a", "bra-1", 8));
    play_out(&mut game, "opening");
    play_out(&mut game, "bra-1");
    advance_in_may(&mut game, 2028);
    assert_retired(&game, "second");
}

/// Given a player held in Brazil, when he moves to another running league,
/// then the next rollover reviews him even while a new teammate can still wait.
#[test]
fn a_transfer_cannot_defer_retirement_at_two_rollovers_in_a_row() {
    let mut game = spring();
    game.players.push(veteran("mover", "bra-a", "bra-1", 7));
    advance_to_next_season(&mut game).unwrap();
    let mut other = game
        .competitions
        .iter()
        .find(|l| l.id == "bra-1")
        .unwrap()
        .clone();
    other.id = "other".into();
    other.season = 2027;
    other.participant_ids = vec!["other-a".into(), "other-b".into()];
    other.standings = vec![
        make_standing("other-a", 1, 0, 0, 2, 0),
        make_standing("other-b", 0, 0, 1, 0, 2),
    ];
    for f in &mut other.fixtures {
        f.id = format!("other-{}", f.id);
        f.competition_id = other.id.clone();
        f.home_team_id = f.home_team_id.replace("bra", "other");
        f.away_team_id = f.away_team_id.replace("bra", "other");
        f.date = f.date.replace("2026", "2027");
    }
    game.teams.extend([
        make_club("other-a", "CL", 500),
        make_club("other-b", "CL", 500),
    ]);
    other.country_id = Some("CL".into());
    game.competitions.push(other);
    let mover = game.players.iter_mut().find(|p| p.id == "mover").unwrap();
    mover
        .record_movement(PlayerMovementEntry {
            from_team_id: Some("bra-a".into()),
            to_team_id: Some("other-a".into()),
            ..PlayerMovementEntry::new("2026-07-01", PlayerMovementKind::PermanentTransfer)
        })
        .unwrap();
    mover.team_id = Some("other-a".into());
    game.players.push(veteran("new", "other-a", "other", 2));
    play_out(&mut game, "bra-1");
    advance_in_may(&mut game, 2027);
    assert_retired(&game, "mover");
    assert_eq!(player(&game, "new").team_id.as_deref(), Some("other-a"));
}

/// Given a keeper needed for the last match, when his league is renewed,
/// then the club replaces him and meets the floor without emergency intervention.
#[test]
fn a_deferred_retirement_leaves_enough_senior_keepers() {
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
    advance_to_next_season(&mut game).unwrap();
    assert_eq!(player(&game, "old").team_id.as_deref(), Some("bra-a"));
    assert!(squad_shortfall(&game, "bra-a").is_empty());

    // Only the rebuild after retirement can promote this keeper.
    game.players.retain(|p| {
        p.team_id.as_deref() != Some("bra-a")
            || p.squad_role != SquadRole::Youth
            || p.position != Position::Goalkeeper
    });
    let mut reserve = youngster("bra-a");
    reserve.position = Position::Goalkeeper;
    reserve.natural_position = Position::Goalkeeper;
    game.players.push(reserve);

    play_out(&mut game, "bra-1");
    advance_in_may(&mut game, 2027);
    assert_retired(&game, "old");
    assert_eq!(player(&game, "youth").squad_role, SquadRole::Senior);
    assert!(
        game.squad_floor_top_ups
            .iter()
            .all(|entry| entry.team_id != "bra-a")
    );
    assert!(squad_shortfall(&game, "bra-a").is_empty());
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
    game.clock.current_date = Day::from_ymd(2026, 7, 1).unwrap().noon().into();
    ofm_core::contracts::process_contract_expiries(&mut game);
    let released = player(&game, "released");
    assert!(released.team_id.is_none());
    assert_eq!(released.wage(), 0);
    assert!(released.contract_end().is_none());
    final_day(&mut game);
    assert!(!player(&game, "released").retired);
    advance_in_may(&mut game, 2027);
    assert_retired(&game, "released");
    let retired = game
        .retired_players
        .iter()
        .find(|p| p.id == "released")
        .unwrap();
    assert_eq!(retired.retired_on, "2027-05-20");
}
