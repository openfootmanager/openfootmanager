use super::*;
use domain::world_history::HistoricalSeasonAwardsRecord;

/// A striker of `team_id` with these goals in `competition_id` over 20 rated matches.
fn scorer(id: &str, team_id: &str, competition_id: &str, goals: u32, rating: f32) -> Player {
    let mut player = make_player(id, id, team_id, Position::Forward);
    player.stats = PlayerSeasonStats {
        appearances: 20,
        goals,
        avg_rating: rating,
        rated_appearances: 20,
        minutes_played: 1800,
        ..PlayerSeasonStats::default()
    };
    player
        .league_stats_by_competition
        .insert(competition_id.into(), player.stats.clone());
    player
}

fn recorded<'a>(
    game: &'a Game,
    competition_id: &str,
    season: u32,
) -> &'a HistoricalSeasonAwardsRecord {
    game.world_history
        .league_season_awards(competition_id, season)
        .unwrap_or_else(|| panic!("no awards for {competition_id} in season {season}"))
}

fn top_scorer(record: &HistoricalSeasonAwardsRecord) -> (&str, f64) {
    let winner = record.golden_boot.as_ref().expect("a top scorer");
    (winner.player_id.as_str(), winner.value)
}

/// Given the user's division and another that finished the same season, each with its own scorers
/// When the season rolls over
/// Then both leagues' winners are recorded, each from its own players.
#[test]
fn a_league_the_user_is_not_in_records_its_own_winners() {
    let mut game = make_two_division_game("team1");
    game.players.push(scorer("p3", "team3", "eng-2", 30, 8.0));

    process_end_of_season(&mut game);

    assert_eq!(top_scorer(recorded(&game, "eng-1", 1)), ("p1", 20.0));
    let second = recorded(&game, "eng-2", 1);
    assert_eq!(top_scorer(second), ("p3", 30.0));
    assert_eq!(second.player_of_year.as_ref().unwrap().player_id, "p3");
}

/// Given a player with 4 league goals and 26 in all, the rest scored in a cup, and a rival with 9
///      league goals
/// When the season rolls over
/// Then the league's top scorer is the rival: the cup goals don't count.
#[test]
fn a_leagues_awards_count_only_its_own_matches() {
    let mut game = make_two_division_game("team1");
    let mut cup_star = scorer("cup-star", "team3", "eng-2", 4, 7.0);
    cup_star.stats.goals = 26;
    game.players.push(cup_star);
    game.players
        .push(scorer("league-star", "team4", "eng-2", 9, 7.0));

    process_end_of_season(&mut game);

    assert_eq!(
        top_scorer(recorded(&game, "eng-2", 1)),
        ("league-star", 9.0)
    );
}

/// Given a foreign league on another season number that finished before the user's rollover
/// When the user's season rolls over
/// Then its awards are kept under its own season, not the user's.
#[test]
fn a_foreign_leagues_awards_are_kept_under_its_own_season() {
    let mut game = make_two_division_game("team1");
    let mut foreign = game.competitions[1].clone();
    foreign.id = "bra-1".into();
    foreign.country_id = Some("BR".into());
    foreign.season = 7;
    foreign.participant_ids = vec!["bra-a".into(), "bra-b".into()];
    foreign.standings = vec![
        make_standing("bra-a", 1, 0, 0, 3, 0),
        make_standing("bra-b", 0, 0, 1, 0, 3),
    ];
    foreign.fixtures = vec![make_completed_fixture("b1", "bra-a", "bra-b", 3, 0)];
    game.teams
        .extend([make_club("bra-a", "BR", 500), make_club("bra-b", "BR", 500)]);
    game.players
        .push(scorer("bra-star", "bra-a", "bra-1", 11, 7.4));
    game.competitions.push(foreign);

    process_end_of_season(&mut game);

    assert_eq!(top_scorer(recorded(&game, "bra-1", 7)), ("bra-star", 11.0));
    assert_eq!(game.world_history.league_season_awards("bra-1", 1), None);
}

/// Given a country whose season is split into two leagues between the same clubs
/// When the season rolls over
/// Then each half has its own winners, though prize money counts the division once.
#[test]
fn both_halves_of_a_split_season_record_their_winners() {
    let mut game = make_two_division_game("team1");
    let mut closing = game.competitions[1].clone();
    closing.id = "eng-2-closing".into();
    for fixture in &mut closing.fixtures {
        fixture.id = format!("closing-{}", fixture.id);
        fixture.date = "2025-12-01".into();
    }
    game.competitions.push(closing);
    game.players
        .push(scorer("opening-star", "team3", "eng-2", 12, 7.0));
    game.players
        .push(scorer("closing-star", "team4", "eng-2-closing", 8, 7.0));

    process_end_of_season(&mut game);

    assert_eq!(
        top_scorer(recorded(&game, "eng-2", 1)),
        ("opening-star", 12.0)
    );
    assert_eq!(
        top_scorer(recorded(&game, "eng-2-closing", 1)),
        ("closing-star", 8.0)
    );
}

/// Given another country's league with a match still to play when the user's season ends
/// When the user's season rolls over, and that league finishes before the next rollover
/// Then nothing is recorded for it at the first, and its whole season is at the second.
#[test]
fn a_league_still_being_played_is_recorded_when_it_finishes() {
    let mut game = make_two_division_game("team1");
    game.teams
        .extend([make_club("bra-a", "BR", 500), make_club("bra-b", "BR", 500)]);
    let mut foreign = first_division("bra-1", "BR", "south-america", &["bra-a", "bra-b"]);
    let mut to_come = make_completed_fixture("to-come", "bra-b", "bra-a", 0, 0);
    to_come.status = FixtureStatus::Scheduled;
    to_come.result = None;
    to_come.date = "2026-08-01".into();
    foreign.fixtures = vec![
        make_completed_fixture("past", "bra-a", "bra-b", 2, 0),
        to_come,
    ];
    game.competitions.push(foreign);
    game.players
        .push(scorer("bra-star", "bra-a", "bra-1", 11, 7.4));

    process_end_of_season(&mut game);
    assert_eq!(game.world_history.league_season_awards("bra-1", 1), None);

    let foreign = game
        .competitions
        .iter_mut()
        .find(|competition| competition.id == "bra-1")
        .unwrap();
    for fixture in &mut foreign.fixtures {
        fixture.status = FixtureStatus::Completed;
    }
    process_end_of_season(&mut game);

    assert_eq!(top_scorer(recorded(&game, "bra-1", 1)), ("bra-star", 11.0));
}

/// Given a player who moved between divisions mid-season: 10 goals in the first, 6 in the second
/// When the season rolls over
/// Then he counts in the second for his 6 there, not his 16 in all.
#[test]
fn a_players_matches_in_a_league_are_counted_once() {
    let mut game = make_two_division_game("team1");
    let mut mover = scorer("mover", "team3", "eng-2", 6, 7.0);
    mover.league_stats_by_competition.insert(
        "eng-1".into(),
        PlayerSeasonStats {
            appearances: 10,
            goals: 10,
            ..PlayerSeasonStats::default()
        },
    );
    mover.stats.goals = 16;
    game.players.push(mover);

    process_end_of_season(&mut game);

    assert_eq!(top_scorer(recorded(&game, "eng-2", 1)), ("mover", 6.0));
    assert_eq!(top_scorer(recorded(&game, "eng-1", 1)), ("p1", 20.0));
}
