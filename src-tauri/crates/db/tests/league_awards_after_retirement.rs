use db::game_database::GameDatabase;
use db::save_manager::SaveManager;
use domain::date::Day;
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
    let clock = GameClock::new(Day::from_ymd(2031, 5, 1).unwrap().noon());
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

fn veteran(game: &mut Game) -> &mut Player {
    let mut players = game.players.iter_mut();
    players.find(|player| player.id == "veteran").unwrap()
}

fn set_the_club_he_last_played_for(game: &mut Game, club: &str) {
    let figures = veteran(game).league_stats_by_competition.get_mut("bra");
    figures.unwrap().last_club_id = Some(club.into());
}

/// Given a scorer whose league season names a club he is no longer with
/// When the career is saved
/// Then the save's own row for him names that club, and so does a fresh reader of the row.
#[test]
fn the_club_a_player_last_played_for_in_a_league_is_written_to_the_save() {
    let mut game = spring_career();
    set_the_club_he_last_played_for(&mut game, "bra-b");
    assert_eq!(veteran(&mut game).team_id.as_deref(), Some("bra-a"));
    let saves = tempfile::tempdir().unwrap();
    let mut writer = SaveManager::init(saves.path()).unwrap();
    let id = writer.create_save(&game, "Awards").unwrap();

    let save = GameDatabase::open_save(&writer.save_db_path(&id).unwrap()).unwrap();

    let stored: Option<String> = save
        .conn()
        .query_row(
            "SELECT json_extract(league_stats_by_competition, '$.bra.last_club_id')
             FROM players WHERE id = 'veteran'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(stored.as_deref(), Some("bra-b"));
    let players = db::repositories::player_repo::load_all_players(save.conn()).unwrap();
    let read = players.iter().find(|player| player.id == "veteran");
    let figures = &read.unwrap().league_stats_by_competition["bra"];
    assert_eq!(figures.last_club_id.as_deref(), Some("bra-b"));
}

/// The club the Brazilian top scorer is credited to when he played for bra-a, left for England
/// through bra-b without playing there, and the career was saved and loaded before the season's end.
/// `edit` is made to his row in the save in between.
fn club_credited_after_a_reload(edit: Option<&str>) -> String {
    let mut game = spring_career();
    game.competitions[1].fixtures.truncate(1);
    set_the_club_he_last_played_for(&mut game, "bra-a");
    for (day, to) in [("2031-04-22", "bra-b"), ("2031-04-25", "eng-a")] {
        let player = veteran(&mut game);
        let from_team_id = player.team_id.replace(to.into());
        player
            .record_movement(PlayerMovementEntry {
                from_team_id,
                to_team_id: Some(to.into()),
                ..PlayerMovementEntry::new(day, PlayerMovementKind::PermanentTransfer)
            })
            .unwrap();
    }
    let saves = tempfile::tempdir().unwrap();
    let mut writer = SaveManager::init(saves.path()).unwrap();
    let id = writer.create_save(&game, "Awards").unwrap();
    if let Some(edit) = edit {
        let save = GameDatabase::open_save(&writer.save_db_path(&id).unwrap()).unwrap();
        assert_eq!(save.conn().execute(edit, []).unwrap(), 1);
    }

    let mut loaded = SaveManager::init(saves.path())
        .unwrap()
        .load_game(&id)
        .unwrap();
    process_end_of_season(&mut loaded);

    let record = loaded.world_history.league_season_awards("bra", 2030);
    let winner = record.unwrap().golden_boot.as_ref().unwrap();
    assert_eq!(winner.player_id, "veteran");
    winner.team_id.clone()
}

/// Given a top scorer who left Brazil through a club he never played for
/// When the career is saved and loaded, and the season then ends
/// Then his award names the club he played for.
#[test]
fn a_scorer_who_left_is_credited_to_his_playing_club_after_a_reload() {
    assert_eq!(club_credited_after_a_reload(None), "bra-a");
}

/// Given the same scorer in a save from before the club he last played for was kept
/// When it is loaded and the season ends
/// Then his award names the last Brazilian club he left: his moves are all such a save has.
#[test]
fn an_older_save_credits_a_scorer_who_left_to_the_last_club_he_moved_from() {
    let without_the_club = "UPDATE players
        SET league_stats_by_competition =
            json_remove(league_stats_by_competition, '$.bra.last_club_id')
        WHERE id = 'veteran'
            AND json_extract(league_stats_by_competition, '$.bra.last_club_id') = 'bra-a'";

    assert_eq!(
        club_credited_after_a_reload(Some(without_the_club)),
        "bra-b"
    );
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

/// Gives `fixture` a score and no match behind it, as a load did in a build before 0.4.0 when the
/// match had been missed on its day.
fn scored_by_an_older_load(fixture: &mut Fixture) {
    fixture.status = FixtureStatus::Completed;
    fixture.result = Some(MatchResult {
        unplayed: Some(UnplayedReason::MissedDay),
        ..Default::default()
    });
}

/// Given a Brazilian season whose one match an older build gave a score when it was missed
/// When the career is saved and loaded twice, and the season rolls over
/// Then the match still says it was missed, and the league has its top scorer.
#[test]
fn a_match_an_older_load_scored_costs_no_award_after_another_reload() {
    let mut game = spring_career();
    let brazilian = &mut game.competitions[1];
    brazilian.fixtures.truncate(1);
    scored_by_an_older_load(&mut brazilian.fixtures[0]);

    let mut reloaded = saved_and_loaded(&saved_and_loaded(&game));

    assert_eq!(missed_matches_of_the_brazilian_league(&reloaded), 1);

    process_end_of_season(&mut reloaded);

    let record = reloaded
        .world_history
        .league_season_awards("bra", 2030)
        .expect("the season is recorded");
    assert!(record.golden_boot.is_some());
}

/// The top scorer on record for a Brazilian season of two matches, the first on matchday 1 and the
/// second on `matchday`, each missed on its day and given a score by an older build.
fn top_scorer_after_an_older_load_scored_two_matches(matchday: u32) -> Option<String> {
    let mut game = spring_career();
    let [first, last] = &mut game.competitions[1].fixtures[..] else {
        panic!("a season of two matches");
    };
    scored_by_an_older_load(first);
    scored_by_an_older_load(last);
    first.matchday = 1;
    last.matchday = matchday;
    game.clock.current_date = Day::from_ymd(2031, 9, 1).unwrap().noon();

    let mut reloaded = saved_and_loaded(&game);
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

/// Given two matches of one matchday, each missed and given a score by an older build
/// When the career is loaded and the season rolls over
/// Then the league has its top scorer.
#[test]
fn two_missed_matches_of_one_matchday_cost_no_award() {
    let top_scorer = top_scorer_after_an_older_load_scored_two_matches(1);

    assert_eq!(top_scorer.as_deref(), Some("veteran"));
}

/// Given matches of two matchdays, each missed and given a score by an older build
/// When the career is loaded and the season rolls over
/// Then the league has no top scorer: weeks of its season have no scorers.
#[test]
fn missed_matches_of_two_matchdays_cost_the_awards() {
    let top_scorer = top_scorer_after_an_older_load_scored_two_matches(2);

    assert_eq!(top_scorer, None);
}

/// The player with the most appearances in the Brazilian league, its two players level on 20 and in
/// the roster in this order, which settles that tie, after a save and reload between the rollover
/// that retires the veteran and the league's end.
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
    let winner = record.and_then(|record| record.most_appearances.as_ref());
    winner.expect("a player with the most").player_id.clone()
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
    game.clock.start_date = Day::from_ymd(2030, 4, 1).unwrap().noon();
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
    let db = GameDatabase::open_save(&writer.save_db_path(&id).unwrap()).unwrap();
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
    loaded.clock.current_date = Day::from_ymd(2032, 5, 1).unwrap().noon();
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
