//! The end of a season for a manager who was sacked or never had a club.

use super::*;

/// Given a manager sacked from Fourth FC, a second-division club, and the mirror on the first
///      division (the world's first competition)
/// When the season rolls over
/// Then the preview covers the second division as it will be, Fourth FC's league, not the first
///      division the mirror fell back to (#1270)
#[test]
fn a_sacked_managers_season_preview_covers_his_last_clubs_league() {
    let mut game = sacked_from("team4");

    process_end_of_season(&mut game);

    let (count, listed, _, _) = season_preview(&game);
    assert_eq!(count, "2");
    assert_eq!(listed, ["Fourth FC", "Rival FC"]);
}

/// Given a manager sacked from Fourth FC, with the mirror on the first division
/// When the season rolls over
/// Then the season summary is of the second division, his last club's
#[test]
fn a_sacked_managers_season_summary_is_of_his_last_clubs_league() {
    let mut game = sacked_from("team4");

    let summary = process_end_of_season(&mut game);

    assert_eq!(summary.league_name, "ENG Second Division");
}

/// Given a manager sacked from Fourth FC, with the mirror on the first division, and a
///      first-division striker who outscores the second division
/// When the season's awards are read for the awards screen
/// Then the golden boot is the second division's, his last club's league
#[test]
fn a_sacked_managers_awards_are_his_last_clubs_league() {
    let mut game = sacked_from("team4");
    let mut lower = make_player("p4", "Lower Star", "team3", Position::Forward);
    lower.stats = PlayerSeasonStats {
        appearances: 10,
        goals: 9,
        avg_rating: 7.5,
        rated_appearances: 10,
        minutes_played: 900,
        ..PlayerSeasonStats::default()
    };
    lower
        .league_stats_by_competition
        .insert("eng-2".into(), lower.stats.clone());
    game.players.push(lower);

    let awards = ofm_core::season_awards::user_division_season_awards(&game);

    let top_scorer = awards
        .golden_boot
        .first()
        .map(|winner| winner.player_name.clone());
    assert_eq!(top_scorer.as_deref(), Some("Lower Star"));
}

/// Given a manager sacked from Third FC, the second division's winner, who goes up
/// When the season rolls over
/// Then the board sends him no promotion letter: the club is no longer his
#[test]
fn a_sacked_manager_hears_nothing_of_his_former_clubs_promotion() {
    let mut game = sacked_from("team3");

    process_end_of_season(&mut game);

    assert!(
        game.messages
            .iter()
            .all(|message| !message.id.contains("promot") && !message.id.contains("relegat")),
        "{:?}",
        game.messages.iter().map(|m| &m.id).collect::<Vec<_>>()
    );
}

/// Given an unemployed manager with an older career but no recorded club
/// When the world season rolls over
/// Then no unrelated league schedule is announced.
#[test]
fn no_schedule_notice_without_a_followed_division() {
    let mut game = never_employed();
    game.manager.career_stats.matches_managed = 12;
    process_end_of_season(&mut game);
    assert!(
        game.messages
            .iter()
            .all(|m| !m.id.starts_with("new_season_"))
    );
}

/// Given an unemployed manager with an older career but no recorded club
/// When a completed world season rolls over
/// Then the summary retains the season number without exposing a league.
#[test]
fn no_followed_division_keeps_the_completed_season() {
    let mut game = never_employed();
    game.manager.career_stats.matches_managed = 12;
    let season = game.competitions[0].season;
    let mut cup = game.competitions[0].clone();
    cup.rules.format = domain::league::CompetitionFormat::Knockout;
    cup.season = season + 10;
    game.league = Some(cup);
    let summary = process_end_of_season(&mut game);
    assert_eq!(summary.season, season);
    assert!(summary.league_name.is_empty());
}

/// Given a manager who has never had a club, with the mirror on the first division
/// When the season rolls over
/// Then no preview is published and the summary is empty: he follows no league, and the screens
///      show nothing of the first competition (maintainer, 8 Nov 2026)
#[test]
fn a_manager_who_never_had_a_club_is_shown_no_league() {
    let mut game = never_employed();

    let summary = process_end_of_season(&mut game);

    assert!(
        game.news
            .iter()
            .all(|article| article.category != domain::news::NewsCategory::SeasonPreview)
    );
    assert_eq!(summary.league_name, "");
}

/// Given a manager sacked from Fourth FC, and a manager who has never had a club
/// When the season rolls over
/// Then neither is sent the board's season review or a prize letter: they have no club to review,
///      and the review would read "0th" for a club called nothing; and the awards ceremony article
///      is not published for the never-employed one, who follows no league
#[test]
fn a_manager_with_no_club_is_sent_no_season_review_and_no_ceremony() {
    for mut game in [sacked_from("team4"), never_employed()] {
        process_end_of_season(&mut game);

        let ids: Vec<&str> = game.messages.iter().map(|m| m.id.as_str()).collect();
        assert!(
            ids.iter()
                .all(|id| !id.starts_with("season_end_") && !id.starts_with("season_payout_")),
            "{ids:?}"
        );
    }
    let mut game = never_employed();
    process_end_of_season(&mut game);
    assert!(
        game.news
            .iter()
            .all(|article| !article.id.starts_with("season_awards_"))
    );
}

/// Given a sacked manager whose last club is in no league table, in a world with competitions, and
///      the mirror on the first division
/// When the screens ask for his league
/// Then there is none: not the mirror's first competition, which the club has nothing to do with
#[test]
fn a_followed_club_in_no_table_shows_no_league_in_a_modern_world() {
    let mut game = make_two_division_game("team1");
    game.teams.push(make_team("team9", "Tableless FC"));
    game.manager
        .career_history
        .push(domain::manager::ManagerCareerEntry::open(
            "team9".to_string(),
            "Tableless FC".to_string(),
            "2024-07-01".to_string(),
        ));
    game.manager.fire("2025-03-01");
    game.sync_legacy_league();

    assert!(ofm_core::end_of_season::user_division(&game).is_none());
}

/// Given a manager who has never had a club
/// When the awards screen asks for the season's awards
/// Then there are none: not the first competition's
#[test]
fn a_manager_who_never_had_a_club_is_shown_no_awards() {
    let game = never_employed();

    let awards = ofm_core::season_awards::user_division_season_awards(&game);

    assert!(awards.golden_boot.is_empty());
    assert!(awards.player_of_year.is_empty());
}

/// Given a manager who has never had a club
/// When the season rolls over
/// Then every original competition is still present and has advanced to a later season
#[test]
fn the_season_still_rolls_over_for_a_manager_who_never_had_a_club() {
    let mut game = never_employed();
    let seasons_before: Vec<_> = game
        .competitions
        .iter()
        .map(|competition| (competition.id.clone(), competition.season))
        .collect();
    assert!(!seasons_before.is_empty());

    process_end_of_season(&mut game);

    for (id, season) in seasons_before {
        let renewed = game
            .competition_by_id(&id)
            .unwrap_or_else(|| panic!("rollover lost competition {id}"));
        assert!(
            renewed.season > season,
            "{id} was in season {season} and is now in season {}",
            renewed.season
        );
    }
}
