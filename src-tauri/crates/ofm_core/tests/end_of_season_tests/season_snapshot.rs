use super::*;

// ---------------------------------------------------------------------------
// The snapshot a season's career row keeps: how the player stood at its end
// ---------------------------------------------------------------------------

fn row_of<'a>(game: &'a Game, id: &str) -> &'a domain::player::CareerEntry {
    &game
        .players
        .iter()
        .find(|player| player.id == id)
        .expect("the player")
        .career[0]
}

/// Given a forward rated 71 with potential 84, who played 2,700 minutes with an average rating of
///       7.5 over 30 rated matches
/// When the season ends
/// Then his row keeps that snapshot: his rating, his potential, the minutes and the average
#[test]
fn a_seasons_row_keeps_his_snapshot() {
    let mut game = make_completed_season_game();
    let star = game.players.iter_mut().find(|p| p.id == "p1").unwrap();
    star.ovr = 71;
    star.potential = 84;

    process_end_of_season(&mut game);

    let entry = row_of(&game, "p1");
    assert_eq!(entry.ovr, Some(71));
    assert_eq!(entry.potential, Some(84));
    assert_eq!(entry.minutes, Some(2700));
    assert_eq!(entry.average_rating, Some(7.5));
}

/// Given a player whose potential is not stored (0)
/// When the season ends
/// Then his row records none, not a potential of 0
#[test]
fn a_potential_that_is_not_stored_is_not_recorded_as_zero() {
    let mut game = make_completed_season_game();
    game.players
        .iter_mut()
        .find(|p| p.id == "p1")
        .unwrap()
        .potential = 0;

    process_end_of_season(&mut game);

    assert_eq!(row_of(&game, "p1").potential, None);
}

/// Given a senior player at a club who did not play all season (an injured one, say)
/// When the season ends
/// Then he gets no row (#1376: a row exists only for a club he appeared for), so no snapshot
///      is written for him either
#[test]
fn a_senior_who_did_not_play_gets_no_row_and_so_no_snapshot() {
    let mut game = make_completed_season_game();
    game.players
        .push(make_player("p3", "Bench", "team1", Position::Defender));

    process_end_of_season(&mut game);

    let bench = game.players.iter().find(|p| p.id == "p3").unwrap();
    assert!(bench.career.is_empty());
}

/// Given a veteran whom the season's end ages (his attributes decline) and retires
/// When the season ends
/// Then his final row keeps the rating he ended the season on, from before he aged
#[test]
fn a_seasons_row_keeps_his_rating_from_before_he_aged() {
    let mut game = make_completed_season_game();
    let veteran = game.players.iter_mut().find(|p| p.id == "p1").unwrap();
    veteran.date_of_birth = "1988-01-01".to_string();
    veteran.stage_contract_end(Some("2026-05-01".to_string()));
    veteran.attributes.pace = 16;
    veteran.attributes.passing = 70;
    ofm_core::player_rating::refresh_player_derived(
        veteran,
        chrono::NaiveDate::from_ymd_opt(2026, 5, 20).unwrap().into(),
    );
    let rating_at_the_end = veteran.ovr;

    process_end_of_season(&mut game);

    let record = game
        .retired_players
        .iter()
        .find(|record| record.id == "p1")
        .expect("he retires");
    assert!(
        record.to_player().attributes.pace < 16,
        "the fixture ages him after the row is written"
    );
    let last = record.career.last().expect("his final season");
    assert_eq!(last.ovr, Some(rating_at_the_end));
    assert_eq!(last.minutes, Some(2700));
}

/// Given a player who moved mid-season, with minutes and ratings at each club
/// When the season ends
/// Then each club's row has its own minutes and average, and both carry the one rating and
///      potential he ended the season on
#[test]
fn a_split_season_gives_each_clubs_row_its_own_figures_and_the_one_snapshot() {
    let mut game = make_completed_season_game();
    let star = game.players.iter_mut().find(|p| p.id == "p1").unwrap();
    star.ovr = 71;
    star.potential = 84;
    star.stats = PlayerSeasonStats {
        appearances: 10,
        minutes_played: 900,
        rated_appearances: 8,
        avg_rating: 6.5,
        ..PlayerSeasonStats::default()
    };
    star.record_movement(domain::player::PlayerMovementEntry {
        from_team_id: Some("team1".to_string()),
        from_team_name: Some("Test FC".to_string()),
        to_team_id: Some("team2".to_string()),
        to_team_name: Some("Rival FC".to_string()),
        ..domain::player::PlayerMovementEntry::new(
            "2026-01-10",
            domain::player::PlayerMovementKind::PermanentTransfer,
        )
    })
    .expect("the move is recorded");
    star.team_id = Some("team2".to_string());
    star.stats = PlayerSeasonStats {
        appearances: 16,
        minutes_played: 1400,
        rated_appearances: 12,
        avg_rating: 6.9,
        ..PlayerSeasonStats::default()
    };

    process_end_of_season(&mut game);

    let career = &game.players.iter().find(|p| p.id == "p1").unwrap().career;
    assert_eq!(career.len(), 2);
    assert_eq!(
        (career[0].team_id.as_str(), career[1].team_id.as_str()),
        ("team1", "team2")
    );
    assert_eq!(
        (career[0].minutes, career[0].average_rating),
        (Some(900), Some(6.5))
    );
    assert_eq!(career[1].minutes, Some(500));
    // 8 rated at 6.5 and 4 more at 7.7 average 6.9 over the twelve: the second club's own average
    // is 7.7, neither none nor the season's.
    let second = career[1]
        .average_rating
        .expect("the second club's matches were rated");
    assert!((second - 7.7).abs() < 0.001, "{second}");
    assert!(
        career
            .iter()
            .all(|row| row.ovr == Some(71) && row.potential == Some(84))
    );
}
