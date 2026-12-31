use super::*;

// ---------------------------------------------------------------------------
// An AI club's wage budget is set again by the rollover, from the squad it ends with (#1535)
// ---------------------------------------------------------------------------

/// What a player is paid at his worth on `on`: the wage the budget rule prices him at.
fn worth_wage(player: &Player, on: chrono::NaiveDate) -> i64 {
    let age = domain::age::age_on_or_unknown(on, &player.date_of_birth);
    let worth = ofm_core::contracts::player_worth(u32::from(player.ovr), age);
    i64::from(ofm_core::contracts::weekly_wage_for_worth(worth))
}

/// Given a finished season, the player's club on a budget of 77,777, and an AI club on a budget of 1
///       with a veteran who retires at this rollover and a youngster
/// When the season rolls over
/// Then the AI club's budget is what the squad it ends the rollover with is worth, sized at 93% (the
///      retired veteran is not in it: the budget is set after the squad turnover), and the player's
///      budget is still 77,777
#[test]
fn the_rollover_sets_the_ai_clubs_budget_from_the_squad_it_ends_with() {
    let mut game = make_completed_season_game();
    game.teams[0].wage_budget = 77_777;
    game.teams[1].wage_budget = 1;
    let mut veteran = make_player("vet", "Veteran", "team2", Position::Defender);
    veteran.date_of_birth = "1988-01-01".to_string();
    veteran.stage_contract_end(Some("2026-05-01".to_string()));
    veteran.attributes.pace = 16;
    veteran.attributes.passing = 70;
    ofm_core::player_rating::refresh_player_derived(
        &mut veteran,
        chrono::NaiveDate::from_ymd_opt(2026, 5, 20).unwrap().into(),
    );
    let mut youngster = make_player("kid", "Kid", "team2", Position::Midfielder);
    youngster.date_of_birth = "2008-01-01".to_string();
    game.players.extend([veteran, youngster]);

    advance_to_next_season(&mut game).expect("a finished season advances");

    assert!(
        game.retired_players.iter().any(|record| record.id == "vet"),
        "the veteran retires at this rollover: the precondition of the order this test pins"
    );
    let on = game.clock.current_date.date_naive();
    let bill: i64 = game
        .players
        .iter()
        .filter(|player| !player.retired && player.team_id.as_deref() == Some("team2"))
        .map(|player| worth_wage(player, on))
        .sum();
    let budget_of = |id: &str| {
        game.teams
            .iter()
            .find(|team| team.id == id)
            .expect("the club")
            .wage_budget
    };
    assert_eq!(
        (budget_of("team2"), budget_of("team1")),
        ((bill * 100 + 92) / 93, 77_777)
    );
}

/// Given a game a year old whose player's club carries a wage budget of 2,000,000 a week, far above
///       what its income supports
/// When the season rolls over
/// Then the board trims it by a tenth, to 1,800,000, and tells the player in one message
#[test]
fn the_rollover_trims_the_players_wage_budget_to_what_income_supports_and_the_board_says_so() {
    let mut game = make_completed_season_game();
    game.clock.start_date = game.clock.current_date - chrono::Duration::days(400);
    game.teams[0].wage_budget = 2_000_000;

    advance_to_next_season(&mut game).expect("a finished season advances");

    assert_eq!(game.teams[0].wage_budget, 1_800_000);
    let messages: Vec<_> = game
        .messages
        .iter()
        .filter(|message| message.id.starts_with("wage_budget_trim_"))
        .collect();
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].i18n_params["previousWageBudget"], "2000000");
    assert_eq!(messages[0].i18n_params["wageBudget"], "1800000");
}
