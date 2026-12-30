use chrono::{TimeZone, Utc};
use db::save_manager::SaveManager;
use domain::{
    league::{Fixture, FixtureStatus, League, MatchResult},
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
        result: played.then(MatchResult::default),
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

/// Given a career saved while Brazil is playing and England has just developed its players,
/// when a player moves from England to Brazil and the league finishes after a reload,
/// then only the Brazilian veteran retires and the arrival does not develop twice.
#[test]
fn a_saved_season_distinguishes_a_transfer_from_a_player_still_due_to_age() {
    let mut game = spring_career();
    let mut mover = scorer("mover", "eng-a", "2013-01-01", 0);
    mover.potential = 95;
    game.players.push(mover);
    process_end_of_season(&mut game);
    let mut loaded = saved_and_loaded(&game);
    assert!(loaded.players.iter().any(|p| p.id == "veteran"));
    let mover = loaded.players.iter_mut().find(|p| p.id == "mover").unwrap();
    let before = (mover.attributes.clone(), mover.potential);
    mover.team_id = Some("bra-b".into());
    loaded.clock.current_date = Utc.with_ymd_and_hms(2031, 8, 21, 12, 0, 0).unwrap();
    for fixture in &mut loaded
        .competitions
        .iter_mut()
        .find(|l| l.id == "bra")
        .unwrap()
        .fixtures
    {
        fixture.status = FixtureStatus::Completed;
        fixture.result = Some(MatchResult::default());
    }
    process_end_of_season(&mut loaded);
    let reloaded = saved_and_loaded(&loaded);
    let mover = reloaded.players.iter().find(|p| p.id == "mover").unwrap();
    assert_eq!((&mover.attributes, mover.potential), (&before.0, before.1));
    let retired = reloaded
        .retired_players
        .iter()
        .find(|p| p.id == "veteran")
        .unwrap();
    assert_eq!(retired.retired_on, "2031-08-21");
    assert_eq!(retired.retired_season, 2030);
    let record = reloaded
        .world_history
        .league_season_awards("bra", 2030)
        .unwrap();
    assert_eq!(record.golden_boot.as_ref().unwrap().player_id, "veteran");
}
