use chrono::{TimeZone, Utc};
use db::save_manager::SaveManager;
use domain::{
    league::{Fixture, FixtureStatus, League, MatchResult, UnplayedReason},
    manager::Manager,
    player::{
        Player, PlayerAttributes, PlayerMovementEntry, PlayerMovementKind, PlayerSeasonStats,
        Position,
    },
    team::Team,
};
use ofm_core::{clock::GameClock, end_of_season::process_end_of_season, game::Game};

fn league(id: &str, country: &str, clubs: [&str; 2], fixtures: Vec<Fixture>) -> League {
    let mut league = League::new(id.into(), id.into(), 2030, &clubs.map(str::to_string));
    league.country_id = Some(country.into());
    league.fixtures = fixtures;
    league
}

fn fixture(id: &str, competition_id: &str, clubs: [&str; 2], date: &str, played: bool) -> Fixture {
    Fixture {
        id: id.into(),
        competition_id: competition_id.into(),
        date: date.into(),
        home_team_id: clubs[0].into(),
        away_team_id: clubs[1].into(),
        status: if played {
            FixtureStatus::Completed
        } else {
            FixtureStatus::Scheduled
        },
        result: played.then(|| MatchResult {
            report: Some(Default::default()),
            ..Default::default()
        }),
        ..Default::default()
    }
}

/// A forward with these goals over 20 matches in the Brazilian league.
fn scorer(id: &str, team_id: &str, born: &str, goals: u32) -> Player {
    let mut player = Player::new(
        id.into(),
        id.into(),
        id.into(),
        born.into(),
        "BR".into(),
        Position::Forward,
        PlayerAttributes {
            pace: 70,
            stamina: 70,
            strength: 70,
            agility: 70,
            passing: 70,
            shooting: 70,
            tackling: 70,
            dribbling: 70,
            defending: 70,
            positioning: 70,
            vision: 70,
            decisions: 70,
            composure: 70,
            aggression: 70,
            teamwork: 70,
            leadership: 70,
            handling: 50,
            reflexes: 50,
            aerial: 60,
        },
    );
    player.team_id = Some(team_id.into());
    player.stats = PlayerSeasonStats {
        appearances: 20,
        goals,
        ..Default::default()
    };
    player
        .league_stats_by_competition
        .insert("bra".into(), player.stats.clone());
    player
}

/// A career at the end of the English season, with a match of the Brazilian one still to play.
fn spring_career() -> Game {
    let clock = GameClock::new(Utc.with_ymd_and_hms(2031, 5, 1, 12, 0, 0).unwrap());
    let mut manager = Manager::new(
        "manager".into(),
        "A".into(),
        "B".into(),
        "1980-01-01".into(),
        "ENG".into(),
    );
    manager.hire("eng-a".into());
    let mut game = Game::new(clock, manager, vec![], vec![], vec![], vec![]);
    game.seed = 57;
    for id in ["eng-a", "eng-b", "bra-a", "bra-b"] {
        game.teams.push(Team::new(
            id.into(),
            format!("{id} FC"),
            id.into(),
            id[..3].to_uppercase(),
            "City".into(),
            "Stadium".into(),
            1000,
        ));
    }
    let (english, brazilian) = (["eng-a", "eng-b"], ["bra-a", "bra-b"]);
    game.competitions = vec![
        league(
            "eng",
            "ENG",
            english,
            vec![fixture("eng-last", "eng", english, "2031-04-30", true)],
        ),
        league(
            "bra",
            "BR",
            brazilian,
            vec![
                fixture("bra-first", "bra", brazilian, "2031-04-20", true),
                fixture("bra-last", "bra", brazilian, "2031-08-20", false),
            ],
        ),
    ];
    game.players
        .push(scorer("veteran", "bra-a", "1980-01-01", 30));
    game.players
        .push(scorer("runner-up", "bra-b", "2005-01-01", 11));
    game.sync_legacy_league();
    game
}

fn release_veteran(game: &mut Game) {
    let player = game.players.iter_mut().find(|p| p.id == "veteran").unwrap();
    let from_team_id = player.team_id.take();
    player
        .record_movement(PlayerMovementEntry {
            from_team_id,
            ..PlayerMovementEntry::new("2031-04-29", PlayerMovementKind::Released)
        })
        .unwrap();
}

/// Given a released veteran leading a league still being played, retired by the user's rollover
/// When the career is saved, loaded by a fresh reader, and the league then finishes
/// Then the league's top scorer is the veteran, with his club: what its awards need of him is in
///      the save, and is gone from it once they are recorded.
#[test]
fn a_retired_top_scorer_wins_after_the_career_is_saved_and_loaded() {
    let mut game = spring_career();
    release_veteran(&mut game);
    process_end_of_season(&mut game);
    assert!(game.players.iter().all(|player| player.id != "veteran"));

    let mut loaded = saved_and_loaded(&game);
    let brazilian = loaded
        .competitions
        .iter_mut()
        .find(|competition| competition.id == "bra")
        .unwrap();
    for fixture in &mut brazilian.fixtures {
        fixture.status = FixtureStatus::Completed;
    }
    process_end_of_season(&mut loaded);

    let reloaded = saved_and_loaded(&loaded);
    let record = reloaded
        .world_history
        .league_season_awards("bra", 2030)
        .expect("the Brazilian season's awards");
    let winner = record.golden_boot.as_ref().unwrap();
    assert_eq!(
        (
            winner.player_id.as_str(),
            winner.team_name.as_str(),
            winner.value
        ),
        ("veteran", "bra-a FC", 30.0)
    );
    assert!(reloaded.world_history.departed_contenders.is_empty());
}

/// Given an English and a Brazilian season over, one Brazilian match settled by scoreline
/// When the career is saved, loaded by a fresh reader, and the season rolls over
/// Then the Brazilian league has no top scorer and the English one has: which matches were played
///      is in the save.
#[test]
fn a_season_partly_settled_by_scoreline_has_no_top_scorer_after_a_reload() {
    let mut game = spring_career();
    let mut english = scorer("english-star", "eng-a", "2005-01-01", 9);
    let goals = english.league_stats_by_competition.remove("bra").unwrap();
    english
        .league_stats_by_competition
        .insert("eng".into(), goals);
    game.players.push(english);
    let brazilian = &mut game.competitions[1];
    brazilian.fixtures.truncate(1);
    brazilian.fixtures[0].result.as_mut().unwrap().report = None;

    let mut loaded = saved_and_loaded(&game);
    process_end_of_season(&mut loaded);

    let top_scorer = |league: &str| {
        let record = loaded.world_history.league_season_awards(league, 2030);
        record
            .expect("the season is recorded")
            .golden_boot
            .as_ref()
            .map(|winner| winner.player_id.as_str())
    };
    assert_eq!(top_scorer("bra"), None);
    assert_eq!(top_scorer("eng"), Some("english-star"));
}

/// Given a Brazilian season whose last match was left unplayed on a day that has passed
/// When the career is loaded, which settles that match, then saved and loaded again, and the season
///      rolls over
/// Then the league has its top scorer: that the match was missed is in the save.
#[test]
fn a_match_settled_on_a_load_costs_no_award_after_another_reload() {
    let mut game = spring_career();
    let brazilian = &mut game.competitions[1];
    brazilian.fixtures.truncate(1);
    brazilian.fixtures[0].status = FixtureStatus::Scheduled;
    brazilian.fixtures[0].result = None;

    let mut reloaded = saved_and_loaded(&saved_and_loaded(&game));

    let settled = reloaded
        .competitions
        .iter()
        .find(|competition| competition.id == "bra")
        .and_then(|competition| competition.fixtures[0].result.as_ref())
        .expect("the load settled the match");
    assert!(settled.report.is_none());
    assert_eq!(settled.unplayed, Some(UnplayedReason::MissedDay));

    process_end_of_season(&mut reloaded);

    let record = reloaded
        .world_history
        .league_season_awards("bra", 2030)
        .expect("the season is recorded");
    assert!(record.golden_boot.is_some());
}

/// The top scorer on record for a Brazilian season of two matches, the first on matchday 1 and the
/// second on `matchday`, each missed on its day and settled by a load of its own, months apart.
fn top_scorer_after_two_loads_settled_a_match_each(matchday: u32) -> Option<String> {
    let mut game = spring_career();
    let [first, last] = &mut game.competitions[1].fixtures[..] else {
        panic!("a season of two matches");
    };
    first.status = FixtureStatus::Scheduled;
    first.result = None;
    first.matchday = 1;
    last.matchday = matchday;

    let mut in_autumn = saved_and_loaded(&game);
    assert_eq!(missed_matches_of_the_brazilian_league(&in_autumn), 1);
    in_autumn.clock.current_date = Utc.with_ymd_and_hms(2031, 9, 1, 12, 0, 0).unwrap();
    let mut reloaded = saved_and_loaded(&in_autumn);
    assert_eq!(missed_matches_of_the_brazilian_league(&reloaded), 2);

    process_end_of_season(&mut reloaded);

    let record = reloaded.world_history.league_season_awards("bra", 2030);
    record
        .expect("the season is recorded")
        .golden_boot
        .as_ref()
        .map(|winner| winner.player_id.clone())
}

fn missed_matches_of_the_brazilian_league(game: &Game) -> usize {
    game.competitions
        .iter()
        .filter(|competition| competition.id == "bra")
        .flat_map(|competition| &competition.fixtures)
        .filter_map(|fixture| fixture.result.as_ref())
        .filter(|result| result.unplayed == Some(UnplayedReason::MissedDay))
        .count()
}

/// Given two matches of one matchday, each settled by a different load
/// When the season rolls over
/// Then the league has its top scorer.
#[test]
fn matches_of_one_matchday_settled_on_two_loads_cost_no_award() {
    let top_scorer = top_scorer_after_two_loads_settled_a_match_each(1);

    assert_eq!(top_scorer.as_deref(), Some("veteran"));
}

/// Given matches of two matchdays, each settled by a different load
/// When the season rolls over
/// Then the league has no top scorer: what each load settled adds up over the season.
#[test]
fn matches_of_two_matchdays_settled_on_two_loads_cost_the_awards() {
    let top_scorer = top_scorer_after_two_loads_settled_a_match_each(2);

    assert_eq!(top_scorer, None);
}

/// The top scorer of the Brazilian league, its two scorers level on 20 goals and in the roster in
/// this order, after a save and reload between the rollover that retires the veteran and the
/// league's end.
fn top_of_a_tie_after_reloading(roster: [(&str, &str, &str); 2]) -> String {
    let mut game = spring_career();
    game.players = roster
        .map(|(id, club, born)| scorer(id, club, born, 20))
        .into();
    release_veteran(&mut game);
    process_end_of_season(&mut game);
    assert!(game.players.iter().all(|player| player.id != "veteran"));

    let mut loaded = saved_and_loaded(&game);
    for competition in &mut loaded.competitions {
        if competition.id == "bra" {
            for fixture in &mut competition.fixtures {
                fixture.status = FixtureStatus::Completed;
            }
        }
    }
    process_end_of_season(&mut loaded);

    let record = loaded.world_history.league_season_awards("bra", 2030);
    let winner = record.and_then(|record| record.golden_boot.as_ref());
    winner.expect("a top scorer").player_id.clone()
}

const VETERAN: (&str, &str, &str) = ("veteran", "bra-a", "1980-01-01");
const RIVAL: (&str, &str, &str) = ("rival", "bra-b", "2005-01-01");

/// Given a veteran level with a rival and ahead of him in the roster
/// When he retires before their league ends, and the career is saved and loaded in between
/// Then he still wins the tie.
#[test]
fn a_tie_a_retiree_was_winning_survives_a_reload() {
    assert_eq!(top_of_a_tie_after_reloading([VETERAN, RIVAL]), "veteran");
}

/// Given a veteran level with a rival and behind him in the roster
/// When he retires before their league ends, and the career is saved and loaded in between
/// Then the rival still wins the tie.
#[test]
fn a_tie_a_retiree_was_losing_survives_a_reload() {
    assert_eq!(top_of_a_tie_after_reloading([RIVAL, VETERAN]), "rival");
}

/// `game` written to a new save and read back by a fresh `SaveManager`, as quitting and loading do.
fn saved_and_loaded(game: &Game) -> Game {
    let saves = tempfile::tempdir().unwrap();
    let id = SaveManager::init(saves.path())
        .unwrap()
        .create_save(game, "Awards")
        .unwrap();
    SaveManager::init(saves.path())
        .unwrap()
        .load_game(&id)
        .unwrap()
}

/// Given a manager in Brazil while England is first in the competition list,
/// when the season ends and a fresh reader loads the save,
/// then the awards article still names the finished Brazilian edition in full.
#[test]
fn the_awards_article_keeps_its_division_after_a_reload() {
    let mut game = spring_career();
    game.manager.hire("bra-a".into());
    let division = &mut game.competitions[1];
    division.name = "Brazil Second Division".into();
    division.name_key = Some("tournaments.competitions.secondDivision".into());
    division.fixtures.truncate(1);

    process_end_of_season(&mut game);
    let loaded = saved_and_loaded(&game);
    let article = loaded
        .news
        .iter()
        .find(|article| article.id == "season_awards_2030")
        .expect("the finished season's awards");
    let params = &article.i18n_params;
    assert_eq!(params["competitionId"], "bra");
    assert_eq!(params["competition"], "Brazil Second Division");
    assert_eq!(
        params["competitionKey"],
        "tournaments.competitions.secondDivision"
    );
    assert_eq!(params["competitionCountry"], "BR");
    assert_eq!(params["competitionSeason"], "2030");
}

fn career_ready_to_roll() -> Game {
    let mut game = spring_career();
    game.competitions[0].fixtures.push(fixture(
        "eng-first",
        "eng",
        ["eng-b", "eng-a"],
        "2030-08-01",
        true,
    ));
    game.last_season_rollover_on = Some("2030-05-01".into());
    game.clock.start_date = Utc.with_ymd_and_hms(2030, 4, 1, 12, 0, 0).unwrap();
    game.sync_legacy_league();
    game
}

/// Given an older save with no retirement marker and a foreign match left,
/// when the first rollover runs after loading, then the veteran plays on and develops once.
#[test]
fn an_older_save_keeps_the_veteran_through_his_unfinished_league() {
    let game = career_ready_to_roll();
    let saves = tempfile::tempdir().unwrap();
    let mut writer = SaveManager::init(saves.path()).unwrap();
    let id = writer.create_save(&game, "Legacy").unwrap();
    let db =
        db::game_database::GameDatabase::open_save(&writer.save_db_path(&id).unwrap()).unwrap();
    assert_eq!(
        db.conn()
            .execute(
                "UPDATE players SET season_stints = '{}' WHERE id = 'veteran'",
                []
            )
            .unwrap(),
        1
    );
    drop(db);
    let mut loaded = SaveManager::init(saves.path())
        .unwrap()
        .load_game(&id)
        .unwrap();
    let mut expected = loaded
        .players
        .iter()
        .find(|p| p.id == "veteran")
        .unwrap()
        .clone();
    let mut stream = loaded.rng_for("development/veteran", "2031-05-01");
    ofm_core::development::develop_one_season(&mut expected, 51, loaded.seed, &mut stream);
    ofm_core::end_of_season::advance_to_next_season(&mut loaded).unwrap();
    let veteran = loaded.players.iter().find(|p| p.id == "veteran").unwrap();
    assert_eq!(veteran.attributes, expected.attributes);
    assert_eq!(veteran.team_id.as_deref(), Some("bra-a"));
}

/// Given a league that still has a postponed fixture at a second rollover,
/// when the first deferral is saved and read back, then its player cannot wait twice.
#[test]
fn a_retirement_deferral_survives_a_mid_season_save() {
    let mut game = career_ready_to_roll();
    game.competitions[1].fixtures[1].date = "2032-08-20".into();
    ofm_core::end_of_season::advance_to_next_season(&mut game).unwrap();
    let mut loaded = saved_and_loaded(&game);
    assert!(loaded.players.iter().any(|p| p.id == "veteran"));
    let league = loaded
        .competitions
        .iter_mut()
        .find(|l| l.id == "eng")
        .unwrap();
    for f in &mut league.fixtures {
        f.status = FixtureStatus::Completed;
        f.result = Some(MatchResult::default());
    }
    loaded.clock.current_date = Utc.with_ymd_and_hms(2032, 5, 1, 12, 0, 0).unwrap();
    ofm_core::end_of_season::advance_to_next_season(&mut loaded).unwrap();
    let retired = loaded
        .retired_players
        .iter()
        .find(|p| p.id == "veteran")
        .unwrap();
    assert_eq!(retired.retired_on, "2032-05-01");
    let contender = loaded
        .world_history
        .departed_contenders
        .iter()
        .find(|c| c.player_id == "veteran" && c.competition_id == "bra")
        .expect("the postponed league must keep its retired scorer");
    assert_eq!(contender.team_id.as_deref(), Some("bra-a"));
}
