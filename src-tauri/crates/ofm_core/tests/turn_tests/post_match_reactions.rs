use super::*;

fn morale_of(game: &Game, team_id: &str) -> Vec<(String, u8)> {
    game.players
        .iter()
        .filter(|player| player.team_id.as_deref() == Some(team_id))
        .map(|player| (player.id.clone(), player.morale))
        .collect()
}

fn team1_with_form(form: &[&str]) -> Game {
    let mut game = make_game_with_match();
    let team = game.teams.iter_mut().find(|t| t.id == "team1").unwrap();
    team.form = form.iter().map(|result| result.to_string()).collect();
    game
}

/// Given the user's club at home to a club of the same Club OVR, a board and fans both at 50
/// When it wins, draws or loses, narrowly or by three
/// Then the board moves by the points taken against the about 1.5 expected (#1509), 1.25 a
///      point and rounded: +2 for a win, -1 for a draw, -2 for a defeat, whatever the margin; the
///      fans by +5, -2 or -8, three more either way for a margin of three
#[test]
fn the_board_weighs_the_result_against_expectation_and_the_fans_by_a_fixed_amount() {
    let reactions: Vec<((u8, u8), u8, u8)> = [(1, 0), (1, 1), (0, 1), (3, 0), (0, 3)]
        .into_iter()
        .map(|(home_goals, away_goals)| {
            let mut game = make_game_with_match();
            open_stint(&mut game, 1, "mgr1", "team1");
            game.manager.satisfaction = 50;
            game.manager.fan_approval = 50;
            let report = empty_report(home_goals, away_goals);
            turn::apply_match_report(&mut game, 0, "team1", "team2", &report);
            (
                (home_goals, away_goals),
                game.manager.satisfaction,
                game.manager.fan_approval,
            )
        })
        .collect();

    assert_eq!(
        reactions,
        vec![
            ((1, 0), 52, 55),
            ((1, 1), 49, 48),
            ((0, 1), 48, 42),
            ((3, 0), 52, 58),
            ((0, 3), 48, 39),
        ]
    );
}

/// Given the user's club at home to an AI club of the same Club OVR, both boards at 50
/// When the user's club wins 1-0
/// Then the AI manager's board moves by the same rule as the user's: the user's gains 2 (3
///      taken, about 1.5 expected) and the AI manager's loses 2 (none taken, about 1.26
///      expected). One board rule (#676); a defeat to the user counts as any other
#[test]
fn an_ai_managers_board_weighs_the_same_match_by_the_same_rule() {
    let mut game = make_game_with_match();
    game.manager.satisfaction = 50;
    let mut rival = Manager::new(
        "mgr2".to_string(),
        "Rival".to_string(),
        "Manager".to_string(),
        "1975-01-01".to_string(),
        "England".to_string(),
    );
    rival.hire("team2".to_string());
    rival.satisfaction = 50;
    game.managers.push(rival);
    open_stint(&mut game, 1, "mgr1", "team1");
    open_stint(&mut game, 2, "mgr2", "team2");

    turn::apply_match_report(&mut game, 0, "team1", "team2", &empty_report(1, 0));

    let rival = game
        .managers
        .iter()
        .find(|manager| manager.id == "mgr2")
        .unwrap();
    assert_eq!((game.manager.satisfaction, rival.satisfaction), (52, 48));
}

/// Given the user's club with no open board stint
/// When it wins
/// Then the board does not move: a result is judged only for the stint in charge at kick-off
#[test]
fn a_club_with_no_open_stint_is_judged_for_nobody() {
    let mut game = make_game_with_match();
    game.manager.satisfaction = 50;

    turn::apply_match_report(&mut game, 0, "team1", "team2", &empty_report(3, 0));

    assert_eq!(game.manager.satisfaction, 50);
}

/// Given a match that kicked off with the home side expected to take only 0.5 points, and by the
///       time it ends the clubs would be rated as equals (about 1.5 expected)
/// When the user's club wins it 1-0 and the result is applied with the kick-off expectation
/// Then the board moves by 3 (2.5 above expectation), not the 2 a recomputed expectation would
///      give, and the result keeps the kick-off numbers: a change in play cannot move them
#[test]
fn a_played_match_is_judged_against_the_expectation_it_kicked_off_with() {
    let mut game = make_game_with_match();
    open_stint(&mut game, 1, "mgr1", "team1");
    game.manager.satisfaction = 50;
    let at_kick_off = domain::league::ExpectedPoints {
        home: 0.5,
        away: 2.2,
        home_stint: Some(1),
        away_stint: None,
    };

    turn::apply_played_match_with_capture(
        &mut game,
        0,
        ("team1", "team2"),
        &empty_report(1, 0),
        Some(at_kick_off.clone()),
        &mut |_| {},
    );

    let result = game.league.as_ref().unwrap().fixtures[0]
        .result
        .clone()
        .unwrap();
    assert_eq!(
        (game.manager.satisfaction, result.expected_points),
        (53, Some(at_kick_off))
    );
}

/// Given a league match the user's club wins
/// When the result is recorded
/// Then it keeps what each side was expected to take and whose stint it counts for, so a save
///      can be judged again by the same numbers
#[test]
fn a_league_result_keeps_the_expectation_it_was_judged_against() {
    let mut game = make_game_with_match();
    open_stint(&mut game, 1, "mgr1", "team1");

    turn::apply_match_report(&mut game, 0, "team1", "team2", &empty_report(1, 0));

    let result = game.league.as_ref().unwrap().fixtures[0]
        .result
        .clone()
        .unwrap();
    let expected = result
        .expected_points
        .expect("an expectation on a league result");
    assert_eq!((expected.home_stint, expected.away_stint), (Some(1), None));
    assert!(expected.home > expected.away, "{expected:?}");
}

/// Given the same squad on the same day
/// When it loses 0-4 instead of 0-1
/// Then every player's morale ends 9 lower: three more for each goal of margin beyond one
#[test]
fn a_heavy_defeat_costs_each_player_more_morale_than_a_narrow_one() {
    let mut narrow = make_game_with_match();
    turn::apply_match_report(&mut narrow, 0, "team1", "team2", &empty_report(0, 1));
    let mut heavy = make_game_with_match();
    turn::apply_match_report(&mut heavy, 0, "team1", "team2", &empty_report(0, 4));

    let narrow_morale = morale_of(&narrow, "team1");
    let heavy_morale = morale_of(&heavy, "team1");
    assert!(!narrow_morale.is_empty());
    for ((id, after_narrow), (_, after_heavy)) in narrow_morale.iter().zip(&heavy_morale) {
        assert_eq!(
            i16::from(*after_narrow) - i16::from(*after_heavy),
            9,
            "{id}: {after_narrow} after 0-1, {after_heavy} after 0-4"
        );
    }
}

/// Given a club that lost its last two matches, and the control, a club whose last two read
/// W then L
/// When each loses again
/// Then only the club on three straight defeats drops a further 5 to 10 morale across the squad
#[test]
fn a_third_straight_defeat_drops_the_whole_squad() {
    let mut streak = team1_with_form(&["W", "L", "L"]);
    turn::apply_match_report(&mut streak, 0, "team1", "team2", &empty_report(0, 1));
    let mut broken = team1_with_form(&["L", "W", "L"]);
    turn::apply_match_report(&mut broken, 0, "team1", "team2", &empty_report(0, 1));

    let on_streak = morale_of(&streak, "team1");
    let control = morale_of(&broken, "team1");
    assert!(!on_streak.is_empty());
    for ((id, streak_morale), (_, control_morale)) in on_streak.iter().zip(&control) {
        let drop = i16::from(*control_morale) - i16::from(*streak_morale);
        assert!((5..=10).contains(&drop), "{id}: dropped {drop}");
    }
}

/// Given a club that won its last two matches, and the control, a club whose last two read
/// L then W
/// When each wins again
/// Then only the club on three straight wins gains a further 2 to 5 morale across the squad
#[test]
fn a_third_straight_win_lifts_the_whole_squad() {
    let mut streak = team1_with_form(&["L", "W", "W"]);
    turn::apply_match_report(&mut streak, 0, "team1", "team2", &empty_report(1, 0));
    let mut broken = team1_with_form(&["W", "L", "W"]);
    turn::apply_match_report(&mut broken, 0, "team1", "team2", &empty_report(1, 0));

    let on_streak = morale_of(&streak, "team1");
    let control = morale_of(&broken, "team1");
    assert!(!on_streak.is_empty());
    for ((id, streak_morale), (_, control_morale)) in on_streak.iter().zip(&control) {
        let lift = i16::from(*streak_morale) - i16::from(*control_morale);
        assert!((2..=5).contains(&lift), "{id}: lifted {lift}");
    }
}

/// How far each of `club`'s players moves when team1 meets team2 at home, the match ends `goals`
/// and the two were expected to take `expected` points, both home side first.
fn moves_against_expectation(club: &str, goals: (u8, u8), expected: (f64, f64)) -> Vec<i16> {
    let game = with_team1_morale(make_game_with_match(), 50);
    moves_of(club, game, |game| {
        turn::apply_played_match_with_capture(
            game,
            0,
            ("team1", "team2"),
            &empty_report(goals.0, goals.1),
            Some(domain::league::ExpectedPoints {
                home: expected.0,
                away: expected.1,
                home_stint: None,
                away_stint: None,
            }),
            &mut |_| {},
        );
    })
}

/// How far `play` moves the morale of each of `club`'s players.
fn moves_of(club: &str, mut game: Game, play: impl FnOnce(&mut Game)) -> Vec<i16> {
    let before = morale_of(&game, club);
    play(&mut game);
    let moves: Vec<i16> = morale_of(&game, club)
        .iter()
        .zip(&before)
        .map(|((_, after), (_, before))| i16::from(*after) - i16::from(*before))
        .collect();
    assert!(!moves.is_empty());
    moves
}

const LEVEL: (f64, f64) = (1.4, 1.4);
const FAVOURITE: (f64, f64) = (2.4, 0.4);
const OUTSIDER: (f64, f64) = (0.4, 2.4);
/// So far ahead that the small lift of an ordinary win is worth less than what was expected.
const OVERWHELMING_FAVOURITE: (f64, f64) = (3.0, 0.0);

/// Given one home win, by a side level with its opponent, by a clear favourite and by an outsider
/// When morale is applied
/// Then the outsider's players gain 3 more than the level side's and the favourite's 3 fewer, but
///      never less than 1: a win is never bad news
#[test]
fn an_upset_lifts_more_than_a_win_everyone_expected() {
    let level = moves_against_expectation("team1", (1, 0), LEVEL);
    let favourite = moves_against_expectation("team1", (1, 0), FAVOURITE);
    let outsider = moves_against_expectation("team1", (1, 0), OUTSIDER);

    for ((level, favourite), outsider) in level.iter().zip(&favourite).zip(&outsider) {
        assert_eq!((*favourite, *outsider), ((level - 3).max(1), level + 3));
    }
}

/// Given one away win, by a side level with its host, by a clear favourite and by an outsider
/// When morale is applied
/// Then the visitors are judged by what they were expected to take, not by what their host was
#[test]
fn an_away_win_is_judged_by_the_visitors_own_expectation() {
    let level = moves_against_expectation("team2", (0, 1), LEVEL);
    let favourite = moves_against_expectation("team2", (0, 1), OUTSIDER);
    let outsider = moves_against_expectation("team2", (0, 1), FAVOURITE);

    for ((level, favourite), outsider) in level.iter().zip(&favourite).zip(&outsider) {
        assert_eq!((*favourite, *outsider), ((level - 3).max(1), level + 3));
    }
}

/// A match of `competition`, team1 at 50 morale, with `rival_attributes` in every team2 player.
fn unjudged_match(competition: FixtureCompetition, rival_attributes: Option<u8>) -> Game {
    let mut game = with_team1_morale(make_game_with_match(), 50);
    game.league.as_mut().unwrap().fixtures[0].competition = competition;
    if let Some(value) = rival_attributes {
        for player in game
            .players
            .iter_mut()
            .filter(|player| player.team_id.as_deref() == Some("team2"))
        {
            player.attributes = attributes_all(value);
        }
    }
    game
}

/// Given a cup tie or a friendly, which no board judges, won at home against a club of the same
///       strength and against a far stronger one
/// When morale is applied
/// Then beating the stronger club lifts the winners more and costs the losers more
#[test]
fn an_upset_no_board_judges_moves_both_squads_more_than_a_level_match() {
    for competition in [FixtureCompetition::Cup, FixtureCompetition::Friendly] {
        let win = |club: &str, rival_attributes: Option<u8>| {
            let game = unjudged_match(competition.clone(), rival_attributes);
            moves_of(club, game, |game| {
                turn::apply_match_report(game, 0, "team1", "team2", &empty_report(1, 0));
            })
        };

        for (level, upset) in win("team1", None).iter().zip(win("team1", Some(95))) {
            assert!(upset > *level, "{competition:?}: {upset} against {level}");
        }
        for (level, upset) in win("team2", None).iter().zip(win("team2", Some(95))) {
            assert!(upset < *level, "{competition:?}: {upset} against {level}");
        }
    }
}

/// Given a cup tie won by a club with an excellent goalkeeper and a very poor reserve, where the
///       first is fit throughout, is injured during the match, or was injured before it
/// When morale is applied
/// Then the losers take an injury during the match no differently, and one from before it harder:
///      the sides are judged as they lined up
#[test]
fn a_cup_tie_is_judged_by_the_sides_as_they_lined_up() {
    let losers_moves = |injured_before: bool, injured_during: bool| {
        let mut game = unjudged_match(FixtureCompetition::Cup, None);
        let keeper = game.players.iter_mut().find(|p| p.id == "t1_gk").unwrap();
        keeper.attributes = attributes_all(99);
        if injured_before {
            keeper.injury = Some(Injury {
                name: "Knee".to_string(),
                days_remaining: 30,
            });
        }
        let mut reserve = make_player("t1_gk2", "Reserve", "team1", Position::Goalkeeper);
        reserve.attributes = attributes_all(5);
        game.players.push(reserve);
        let mut report = empty_report(1, 0);
        if injured_during {
            report.events = vec![
                engine::MatchEvent::new(
                    30,
                    engine::EventType::Injury,
                    Side::Home,
                    engine::Zone::Midfield,
                )
                .with_player("t1_gk"),
            ];
        }
        moves_of("team2", game, |game| {
            turn::apply_match_report(game, 0, "team1", "team2", &report);
        })
    };

    let fit = losers_moves(false, false);
    assert_eq!(losers_moves(false, true), fit);
    assert_ne!(losers_moves(true, false), fit);
}

/// Given a cup tie level after extra time, won on penalties by the favourite or by the outsider
/// When morale is applied
/// Then the winners are lifted and the losers hurt: a shootout is no draw
#[test]
fn a_shootout_lifts_its_winners_and_hurts_its_losers() {
    for (penalties, winners, losers) in [((5, 4), "team1", "team2"), ((4, 5), "team2", "team1")] {
        let moves = |club: &str| {
            let mut report = empty_report(1, 1);
            report.home_penalties = Some(penalties.0);
            report.away_penalties = Some(penalties.1);
            let game = unjudged_match(FixtureCompetition::Cup, Some(30));
            moves_of(club, game, |game| {
                turn::apply_match_report(game, 0, "team1", "team2", &report);
            })
        };

        assert!(
            moves(winners).iter().all(|change| *change >= 1),
            "{winners}"
        );
        assert!(moves(losers).iter().all(|change| *change <= -1), "{losers}");
    }
}

/// Given a home win by a side so strong that everyone expected it, where some players' lift would
///       be used up by the expectation
/// When morale is applied
/// Then every player still gains at least 1
#[test]
fn a_win_everyone_expected_is_never_bad_news() {
    let level = moves_against_expectation("team1", (1, 0), LEVEL);
    let favourite = moves_against_expectation("team1", (1, 0), OVERWHELMING_FAVOURITE);

    assert!(level.iter().any(|lift| lift - 5 < 1), "{level:?}");
    for (level, favourite) in level.iter().zip(&favourite) {
        assert_eq!(*favourite, (level - 5).max(1));
    }
}

/// Given one home draw, by a side level with its opponent, by a clear favourite and by an outsider
/// When morale is applied
/// Then the favourite's players end 3 below the level side's and the outsider's 3 above
#[test]
fn a_draw_pleases_the_outsider_and_not_the_favourite() {
    let level = moves_against_expectation("team1", (1, 1), LEVEL);
    let favourite = moves_against_expectation("team1", (1, 1), FAVOURITE);
    let outsider = moves_against_expectation("team1", (1, 1), OUTSIDER);

    for ((level, favourite), outsider) in level.iter().zip(&favourite).zip(&outsider) {
        assert_eq!((*favourite, *outsider), (level - 3, level + 3));
    }
}

/// Given an AI club's squad at 90 on the first Monday of July, with no match to play
/// When the day ends
/// Then its players have gone a tenth of the way to 50: the day is what calls the weekly step
#[test]
fn a_monday_settles_the_squads() {
    let mut game = make_game_with_match();
    game.clock.current_date = Utc.with_ymd_and_hms(2025, 7, 7, 12, 0, 0).unwrap();
    game.league.as_mut().unwrap().fixtures[0].date = "2025-08-10".to_string();
    for player in &mut game.players {
        player.morale = 90;
    }

    turn::process_day(&mut game);

    let squad = morale_of(&game, "team2");
    assert!(!squad.is_empty());
    assert!(squad.iter().all(|(_, morale)| *morale == 86), "{squad:?}");
}

/// Given two squads at 90 whose only match of the week is on a Monday that is not the first of its
///       month, played for the league and, as the control, as a friendly
/// When the day ends
/// Then both league squads stand a tenth of the way nearer to 50 than the friendly left them: the
///      day settles morale after its matches, and for visitors too
#[test]
fn a_mondays_own_match_settles_both_squads_that_day() {
    let after_the_day = |competition: FixtureCompetition| {
        let mut game = make_game_with_match();
        game.clock.current_date = Utc.with_ymd_and_hms(2025, 6, 16, 12, 0, 0).unwrap();
        let fixture = &mut game.league.as_mut().unwrap().fixtures[0];
        fixture.date = "2025-06-16".to_string();
        fixture.competition = competition;
        for player in &mut game.players {
            player.morale = 90;
        }
        turn::process_day(&mut game);
        [morale_of(&game, "team1"), morale_of(&game, "team2")]
    };

    let league = after_the_day(FixtureCompetition::League);
    let friendly = after_the_day(FixtureCompetition::Friendly);
    for (league_squad, friendly_squad) in league.iter().zip(&friendly) {
        assert!(!league_squad.is_empty());
        for ((id, settled), (_, unsettled)) in league_squad.iter().zip(friendly_squad) {
            let step = ((f64::from(*unsettled) - 50.0) / 10.0).round() as u8;
            assert_eq!(*settled, unsettled - step, "{id}: from {unsettled}");
        }
    }
}

/// Given one home defeat, of a side level with its opponent, of a clear favourite and of an
///       outsider
/// When morale is applied
/// Then the favourite's players lose 3 more than the level side's and the outsider's 3 fewer, but
///      never less than 1: a defeat is never good news
#[test]
fn a_favourites_defeat_hurts_more_than_an_outsiders() {
    let level = moves_against_expectation("team1", (0, 1), LEVEL);
    let favourite = moves_against_expectation("team1", (0, 1), FAVOURITE);
    let outsider = moves_against_expectation("team1", (0, 1), OUTSIDER);

    for ((level, favourite), outsider) in level.iter().zip(&favourite).zip(&outsider) {
        assert_eq!((*favourite, *outsider), (level - 3, (level + 3).min(-1)));
    }
}

/// Given a club on three straight defeats, and the control, a club whose last three read L, W, L
/// When each loses again
/// Then the squads lose the same: the streak has already been paid for
#[test]
fn a_fourth_straight_defeat_costs_no_more_than_any_other() {
    let mut streak = team1_with_form(&["L", "L", "L"]);
    turn::apply_match_report(&mut streak, 0, "team1", "team2", &empty_report(0, 1));
    let mut broken = team1_with_form(&["L", "W", "L"]);
    turn::apply_match_report(&mut broken, 0, "team1", "team2", &empty_report(0, 1));

    assert_eq!(morale_of(&streak, "team1"), morale_of(&broken, "team1"));
}

/// Given a club on three straight wins, and the control, a club whose last three read W, L, W
/// When each wins again
/// Then the squads gain the same: the streak has already been rewarded
#[test]
fn a_fourth_straight_win_lifts_no_more_than_any_other() {
    let mut streak = team1_with_form(&["W", "W", "W"]);
    turn::apply_match_report(&mut streak, 0, "team1", "team2", &empty_report(1, 0));
    let mut broken = team1_with_form(&["W", "L", "W"]);
    turn::apply_match_report(&mut broken, 0, "team1", "team2", &empty_report(1, 0));

    assert_eq!(morale_of(&streak, "team1"), morale_of(&broken, "team1"));
}

fn with_team1_morale(mut game: Game, morale: u8) -> Game {
    for player in game
        .players
        .iter_mut()
        .filter(|player| player.team_id.as_deref() == Some("team1"))
    {
        player.morale = morale;
    }
    game
}

/// Given the user's squad on two straight defeats, once at morale 50 and once at morale 3
/// When it loses a third time, which costs each player at 50 the result and the streak
/// Then each player at 3 stays at 3: a defeat is no reason to lift anyone to 10
#[test]
fn a_defeat_never_lifts_a_player_whose_morale_is_below_ten() {
    let mut steady = with_team1_morale(team1_with_form(&["L", "L"]), 50);
    let mut unhappy = with_team1_morale(team1_with_form(&["L", "L"]), 3);

    turn::apply_match_report(&mut steady, 0, "team1", "team2", &empty_report(0, 2));
    turn::apply_match_report(&mut unhappy, 0, "team1", "team2", &empty_report(0, 2));

    let steady_morale = morale_of(&steady, "team1");
    assert!(!steady_morale.is_empty());
    assert!(
        steady_morale.iter().all(|(_, morale)| *morale < 50),
        "{steady_morale:?}"
    );
    let unhappy_morale = morale_of(&unhappy, "team1");
    assert!(
        unhappy_morale.iter().all(|(_, morale)| *morale == 3),
        "{unhappy_morale:?}"
    );
}

/// Given the user's squad on two straight wins, once at morale 50 and once at morale 0
/// When it wins a third time, on the same day
/// Then each player at 0 gains exactly what the same player at 50 gains, not a jump to 10
#[test]
fn a_win_lifts_a_very_unhappy_player_by_what_it_lifts_anyone_else() {
    let mut steady = with_team1_morale(team1_with_form(&["W", "W"]), 50);
    let mut unhappy = with_team1_morale(team1_with_form(&["W", "W"]), 0);

    turn::apply_match_report(&mut steady, 0, "team1", "team2", &empty_report(2, 0));
    turn::apply_match_report(&mut unhappy, 0, "team1", "team2", &empty_report(2, 0));

    let lifts: Vec<(String, i16, i16)> = morale_of(&steady, "team1")
        .into_iter()
        .zip(morale_of(&unhappy, "team1"))
        .map(|((id, steady), (_, unhappy))| (id, i16::from(steady) - 50, i16::from(unhappy)))
        .collect();
    assert!(
        lifts
            .iter()
            .any(|(_, from_50, _)| (1..10).contains(from_50)),
        "the win must lift someone by less than 10 to tell the floor apart: {lifts:?}"
    );
    assert!(
        lifts.iter().all(|(_, from_50, from_0)| from_50 == from_0),
        "{lifts:?}"
    );
}
