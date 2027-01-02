use crate::game::Game;
use crate::messages;
use crate::morale::apply_morale_change;
use domain::league::{
    CompactMatchEvent, CompactMatchReport, CompactTeamMatchStats, ExpectedPoints, GoalEvent,
    MatchResult,
};
use domain::player::{
    Player, PlayerIssue, PlayerIssueCategory, PlayerPromiseKind, PlayerSeasonStats,
};
use domain::stats::{PlayerMatchStatsRecord, StatsState, TeamMatchStatsRecord};

fn compact_team_stats(stats: &engine::TeamStats, possession_pct: u8) -> CompactTeamMatchStats {
    CompactTeamMatchStats {
        possession_pct,
        shots: stats.shots,
        shots_on_target: stats.shots_on_target,
        fouls: stats.fouls,
        corners: stats.corners,
        yellow_cards: stats.yellow_cards,
        red_cards: stats.red_cards,
    }
}

fn compact_match_report(report: &engine::MatchReport) -> CompactMatchReport {
    let home_possession_pct = report.home_possession.round().clamp(0.0, 100.0) as u8;
    let away_possession_pct = (100.0 - report.home_possession).round().clamp(0.0, 100.0) as u8;

    let events = report
        .events
        .iter()
        .filter(|event| {
            matches!(
                event.event_type,
                engine::EventType::Goal
                    | engine::EventType::PenaltyGoal
                    | engine::EventType::PenaltyMiss
                    | engine::EventType::YellowCard
                    | engine::EventType::RedCard
                    | engine::EventType::SecondYellow
                    | engine::EventType::Injury
                    | engine::EventType::Substitution
                    | engine::EventType::MatchAbandoned
            )
        })
        .map(|event| CompactMatchEvent {
            minute: event.minute,
            event_type: format!("{:?}", event.event_type),
            side: format!("{:?}", event.side),
            player_id: event.player_id.clone(),
            secondary_player_id: event.secondary_player_id.clone(),
        })
        .collect();

    CompactMatchReport {
        total_minutes: report.total_minutes,
        home_stats: compact_team_stats(&report.home_stats, home_possession_pct),
        away_stats: compact_team_stats(&report.away_stats, away_possession_pct),
        events,
    }
}

/// Apply a completed match report to the game state: update fixture, standings,
/// player stats, stamina, and generate messages. What each side was expected to take is read as
/// the clubs stand now, so this is for a report whose match has only just kicked off and changed
/// nothing; a match played through a session carries the expectation it kicked off with
/// ([`apply_played_match_with_capture`]).
pub fn apply_match_report(
    game: &mut Game,
    fixture_index: usize,
    home_team_id: &str,
    away_team_id: &str,
    report: &engine::MatchReport,
) {
    let expected_points = game.league.as_ref().and_then(|league| {
        let fixture = league.fixtures.get(fixture_index)?;
        let squad = |club: &str| crate::match_day_eligibility::club_players(&game.players, club);
        let (home, away) = (squad(&fixture.home_team_id), squad(&fixture.away_team_id));
        crate::board_judgement::expected_for_fixture(game, fixture, (&home, &away))
    });
    apply_played_match_with_capture(
        game,
        fixture_index,
        (home_team_id, away_team_id),
        report,
        expected_points,
        &mut |_| {},
    );
}

/// Apply the report of a match played through a session, with what each side was expected to
/// take frozen when it kicked off (`LiveMatchSession::expected_points`). Public so Tauri can call
/// it after a live match finishes.
pub fn apply_played_match_with_capture<F>(
    game: &mut Game,
    fixture_index: usize,
    clubs: (&str, &str),
    report: &engine::MatchReport,
    expected_points: Option<ExpectedPoints>,
    on_capture: &mut F,
) where
    F: FnMut(StatsState),
{
    apply_match_report_in(
        game,
        fixture_index,
        clubs,
        report,
        expected_points,
        None,
        on_capture,
    );
}

/// [`apply_played_match_with_capture`] for a matchday that has already found where each club's
/// players stand (`lookups`); `None` finds them by asking the world.
pub(super) fn apply_match_report_in<F>(
    game: &mut Game,
    fixture_index: usize,
    (home_team_id, away_team_id): (&str, &str),
    report: &engine::MatchReport,
    expected_points: Option<ExpectedPoints>,
    lookups: Option<&super::matchday_lookups::MatchdayLookups>,
    on_capture: &mut F,
) where
    F: FnMut(StatsState),
{
    // Convert engine GoalDetails → domain GoalEvents
    let home_scorers: Vec<GoalEvent> = report
        .goals
        .iter()
        .filter(|g| g.side == engine::Side::Home)
        .map(|g| GoalEvent {
            player_id: g.scorer_id.clone(),
            minute: g.minute,
        })
        .collect();
    let away_scorers: Vec<GoalEvent> = report
        .goals
        .iter()
        .filter(|g| g.side == engine::Side::Away)
        .map(|g| GoalEvent {
            player_id: g.scorer_id.clone(),
            minute: g.minute,
        })
        .collect();

    let frozen_home_lead = expected_points
        .as_ref()
        .map(|expected| expected.home - expected.away);

    let result = MatchResult {
        home_goals: report.home_goals,
        away_goals: report.away_goals,
        home_scorers,
        away_scorers,
        report: Some(compact_match_report(report)),
        home_penalties: report.home_penalties,
        away_penalties: report.away_penalties,
        expected_points,
        unplayed: None,
    };
    let mut counts_for_standings = false;
    let mut generates_match_news = false;
    // A report with no fixture to say otherwise counts, as it always has.
    let mut is_competitive = true;

    // The fixture, the table and both boards, through the one writer. A fixture already settled
    // is left as it is, and nothing below runs for it a second time.
    let mut board_steps = crate::board_judgement::BoardSteps::default();
    if let Some(league) = game.league.as_mut() {
        if let Some(fixture) = league.fixtures.get(fixture_index) {
            counts_for_standings = fixture.counts_for_league_standings();
            generates_match_news = fixture.generates_match_report_news();
            is_competitive = fixture.is_competitive();
        }
        let Some(steps) = crate::settlement::settle_fixture(
            league,
            fixture_index,
            (home_team_id, away_team_id),
            result,
        ) else {
            return;
        };
        board_steps = steps;
    }

    // Both boards weigh the result against what their side was expected to take (#1509).
    board_steps.apply(game);

    // Where the two clubs' players stand, found once for every step below. None of them moves a
    // player between clubs, so the positions hold from here to the end of the report.
    let club_of = |team_id: &str| match lookups {
        Some(lookups) => lookups.club(game, team_id).to_vec(),
        None => crate::match_day_eligibility::club_positions(&game.players, team_id),
    };
    let (home_club, away_club) = (club_of(home_team_id), club_of(away_team_id));
    let both_clubs = merged_ascending(&home_club, &away_club);
    // Before the match's injuries land, so both sides are rated as they lined up.
    let expected_home_lead = frozen_home_lead.unwrap_or_else(|| {
        let squad = |club: &[usize]| club.iter().map(|&i| &game.players[i]).collect::<Vec<_>>();
        crate::board_judgement::expected_home_lead(
            game,
            (home_team_id, &squad(&home_club)),
            (away_team_id, &squad(&away_club)),
        )
    });

    let participants = report_players(game, report, &both_clubs);
    let club_ids = [home_team_id, away_team_id];
    on_capture(build_stats_state_capture(
        game,
        fixture_index,
        club_ids,
        report,
        &participants,
    ));

    // A player's season stats count the matches played for something: a friendly feeds
    // neither the awards nor his development nor his valuation (#1212).
    if is_competitive {
        apply_player_stats(game, report, &participants, fixture_index, club_ids);
    }
    resolve_post_match_promises(game, report, &both_clubs);
    ease_playing_time_issues(game, report, &both_clubs);

    // Deplete stamina for players who played, scaled by minutes on pitch
    deplete_match_stamina(game, &home_club, home_team_id, report);
    deplete_match_stamina(game, &away_club, away_team_id, report);

    // The engine's injury events become real injuries, and the user's physio reports theirs.
    let fixture_id = game
        .league
        .as_ref()
        .and_then(|league| league.fixtures.get(fixture_index))
        .map(|fixture| fixture.id.clone())
        .unwrap_or_default();
    super::match_injuries::apply_match_injuries(game, &fixture_id, report);

    // Update morale based on result and individual performance
    update_post_match_morale(
        game,
        report,
        &both_clubs,
        (home_team_id, away_team_id),
        expected_home_lead,
    );

    // Update team form (last 5 results)
    if counts_for_standings {
        update_team_form(
            game,
            report,
            [(home_team_id, &home_club), (away_team_id, &away_club)],
        );
    }

    // The fans react to the result itself, more emotionally than the board.
    if counts_for_standings
        && let Some(user_team_id) = &game.manager.team_id
        && (*user_team_id == home_team_id || *user_team_id == away_team_id)
    {
        let user_goals = if *user_team_id == home_team_id {
            report.home_goals
        } else {
            report.away_goals
        };
        let opp_goals = if *user_team_id == home_team_id {
            report.away_goals
        } else {
            report.home_goals
        };
        // Fan approval
        let fan_delta: i8 = if user_goals > opp_goals {
            5
        }
        // win: +5
        else if user_goals == opp_goals {
            -2
        }
        // draw: -2
        else {
            -8
        }; // loss: -8
        // Extra bonus for big wins, extra penalty for heavy losses
        let goal_diff = (user_goals as i8) - (opp_goals as i8);
        let fan_bonus: i8 = if goal_diff >= 3 {
            3
        } else if goal_diff <= -3 {
            -3
        } else {
            0
        };
        let new_fan = (game.manager.fan_approval as i16 + fan_delta as i16 + fan_bonus as i16)
            .clamp(0, 100) as u8;
        game.manager.fan_approval = new_fan;
    }

    tell_the_player_the_result(
        game,
        fixture_index,
        (home_team_id, away_team_id),
        counts_for_standings,
    );

    // Generate match report news article
    if generates_match_news {
        super::news::generate_match_news(game, fixture_index, home_team_id, away_team_id, report);
    }
}

/// The message about the match just applied, when it was one of the player's own club. One abandoned
/// is always told, in any competition, because the score alone does not say why it ended.
fn tell_the_player_the_result(
    game: &mut Game,
    fixture_index: usize,
    (home_team_id, away_team_id): (&str, &str),
    counts_for_standings: bool,
) {
    let Some((fixture, res)) = game
        .league
        .as_ref()
        .and_then(|league| league.fixtures.get(fixture_index))
        .and_then(|fixture| Some((fixture, fixture.result.as_ref()?)))
    else {
        return;
    };
    if res.abandonment().is_some() {
        super::forfeit::tell_the_player(game, fixture_index);
        return;
    }
    if counts_for_standings
        && let Some(user_team_id) = &game.manager.team_id
        && (*user_team_id == home_team_id || *user_team_id == away_team_id)
    {
        let home_name = game
            .teams
            .iter()
            .find(|t| t.id == home_team_id)
            .map(|t| t.name.as_str())
            .unwrap_or("Home");
        let away_name = game
            .teams
            .iter()
            .find(|t| t.id == away_team_id)
            .map(|t| t.name.as_str())
            .unwrap_or("Away");

        let msg = messages::match_result_message(
            &fixture.id,
            home_name,
            away_name,
            res.home_goals,
            res.away_goals,
            home_team_id,
            away_team_id,
            user_team_id,
            fixture.matchday,
            &game.clock.now().to_rfc3339_offset(),
        );
        game.messages.push(msg);
    }
}

/// Two ascending position lists as one ascending list, each position once.
fn merged_ascending(first: &[usize], second: &[usize]) -> Vec<usize> {
    let mut merged = [first, second].concat();
    merged.sort_unstable();
    merged.dedup();
    merged
}

fn player_match_records(
    players: &[Player],
    participants: &[usize],
    fixture: &domain::league::Fixture,
    season: u32,
    [home_team_id, away_team_id]: [&str; 2],
    report: &engine::MatchReport,
) -> Vec<PlayerMatchStatsRecord> {
    let mut player_matches: Vec<_> = participants
        .iter()
        .filter_map(|&position| {
            let player = &players[position];
            let stats = report.player_stats.get(&player.id)?;
            let team_id = club_he_played_for(player, [home_team_id, away_team_id])?;
            let opponent_team_id = if team_id == home_team_id {
                away_team_id
            } else {
                home_team_id
            };

            Some(PlayerMatchStatsRecord {
                fixture_id: fixture.id.clone(),
                season,
                matchday: fixture.matchday,
                date: fixture.date.clone(),
                competition: fixture.competition.clone(),
                player_id: player.id.clone(),
                team_id,
                opponent_team_id: opponent_team_id.to_string(),
                home_team_id: home_team_id.to_string(),
                away_team_id: away_team_id.to_string(),
                home_goals: report.home_goals,
                away_goals: report.away_goals,
                minutes_played: stats.minutes_played,
                goals: stats.goals,
                assists: stats.assists,
                shots: stats.shots,
                shots_on_target: stats.shots_on_target,
                passes_completed: stats.passes_completed,
                passes_attempted: stats.passes_attempted,
                tackles_won: stats.tackles_won,
                interceptions: stats.interceptions,
                fouls_committed: stats.fouls_committed,
                yellow_cards: stats.yellow_cards,
                red_cards: stats.red_cards,
                rating: stats.rating,
            })
        })
        .collect();
    // Saves keep the order of the rows, independent of the order of the squads.
    player_matches.sort_unstable_by(|a, b| a.player_id.cmp(&b.player_id));
    player_matches
}

fn build_stats_state_capture(
    game: &Game,
    fixture_index: usize,
    club_ids: [&str; 2],
    report: &engine::MatchReport,
    participants: &[usize],
) -> StatsState {
    let Some(league) = game.league.as_ref() else {
        return StatsState::default();
    };
    let Some(fixture) = league.fixtures.get(fixture_index) else {
        return StatsState::default();
    };
    let player_matches = player_match_records(
        &game.players,
        participants,
        fixture,
        league.season,
        club_ids,
        report,
    );
    let [home_team_id, away_team_id] = club_ids;
    let home_possession_pct = report.home_possession.round().clamp(0.0, 100.0) as u8;
    let away_possession_pct = (100.0 - report.home_possession).round().clamp(0.0, 100.0) as u8;
    let team_matches = vec![
        TeamMatchStatsRecord {
            fixture_id: fixture.id.clone(),
            season: league.season,
            matchday: fixture.matchday,
            date: fixture.date.clone(),
            competition: fixture.competition.clone(),
            team_id: home_team_id.to_string(),
            opponent_team_id: away_team_id.to_string(),
            home_team_id: home_team_id.to_string(),
            away_team_id: away_team_id.to_string(),
            goals_for: report.home_goals,
            goals_against: report.away_goals,
            possession_pct: home_possession_pct,
            shots: report.home_stats.shots,
            shots_on_target: report.home_stats.shots_on_target,
            passes_completed: report.home_stats.passes_completed,
            passes_attempted: report.home_stats.passes_completed
                + report.home_stats.passes_intercepted,
            tackles_won: report.home_stats.tackles,
            interceptions: report.home_stats.interceptions,
            fouls_committed: report.home_stats.fouls,
            yellow_cards: report.home_stats.yellow_cards,
            red_cards: report.home_stats.red_cards,
        },
        TeamMatchStatsRecord {
            fixture_id: fixture.id.clone(),
            season: league.season,
            matchday: fixture.matchday,
            date: fixture.date.clone(),
            competition: fixture.competition.clone(),
            team_id: away_team_id.to_string(),
            opponent_team_id: home_team_id.to_string(),
            home_team_id: home_team_id.to_string(),
            away_team_id: away_team_id.to_string(),
            goals_for: report.away_goals,
            goals_against: report.home_goals,
            possession_pct: away_possession_pct,
            shots: report.away_stats.shots,
            shots_on_target: report.away_stats.shots_on_target,
            passes_completed: report.away_stats.passes_completed,
            passes_attempted: report.away_stats.passes_completed
                + report.away_stats.passes_intercepted,
            tackles_won: report.away_stats.tackles,
            interceptions: report.away_stats.interceptions,
            fouls_committed: report.away_stats.fouls,
            yellow_cards: report.away_stats.yellow_cards,
            red_cards: report.away_stats.red_cards,
        },
    ];

    StatsState::from_records(player_matches, team_matches)
}

// ---------------------------------------------------------------------------
// Post-match: feed engine report stats back into domain Player models
// ---------------------------------------------------------------------------

/// Positions in `game.players` of everyone the report has stats for: found among the two clubs,
/// and by a scan of the world only when the report names someone who has since left both.
fn report_players(game: &Game, report: &engine::MatchReport, both_clubs: &[usize]) -> Vec<usize> {
    let among_clubs: Vec<usize> = both_clubs
        .iter()
        .copied()
        .filter(|&position| report.player_stats.contains_key(&game.players[position].id))
        .collect();
    if among_clubs.len() == report.player_stats.len() {
        return among_clubs;
    }
    (0..game.players.len())
        .filter(|&position| report.player_stats.contains_key(&game.players[position].id))
        .collect()
}

fn apply_player_stats(
    game: &mut Game,
    report: &engine::MatchReport,
    participants: &[usize],
    fixture_index: usize,
    club_ids: [&str; 2],
) {
    let league_competition_id = game.league.as_ref().and_then(|league| {
        league
            .fixtures
            .get(fixture_index)
            .filter(|fixture| fixture.counts_for_league_standings())
            // The staged league owns both the standings update and this statistics entry;
            // imported fixtures can still carry an obsolete nonempty competition id.
            .map(|_| league.id.clone())
    });
    for &position in participants {
        let player = &mut game.players[position];
        if let Some(ps) = report.player_stats.get(&player.id) {
            add_match(&mut player.stats, ps);
            if let Some(competition_id) = league_competition_id.as_deref() {
                let club = club_he_played_for(player, club_ids);
                let league_stats = player
                    .league_stats_by_competition
                    .entry(competition_id.to_string())
                    .or_default();
                add_match(league_stats, ps);
                if club.is_some() {
                    league_stats.last_club_id = club;
                }
            }
        }
    }
}

/// Which of the two clubs he played this match for: the one he is at, or the one he has left since
/// kick-off, as a sale goes through during a live match.
fn club_he_played_for(player: &Player, club_ids: [&str; 2]) -> Option<String> {
    let left = player
        .movement_history
        .iter()
        .rev()
        .filter_map(|movement| movement.from_team_id.as_deref());
    player
        .team_id
        .as_deref()
        .into_iter()
        .chain(left)
        .find(|club| club_ids.contains(club))
        .map(str::to_string)
}

/// One match added to a season's stats.
fn add_match(season: &mut PlayerSeasonStats, ps: &engine::PlayerMatchStats) {
    season.appearances += 1;
    season.goals += ps.goals as u32;
    season.assists += ps.assists as u32;
    season.yellow_cards += ps.yellow_cards as u32;
    season.red_cards += ps.red_cards as u32;
    season.minutes_played += ps.minutes_played as u32;
    season.shots += ps.shots as u32;
    season.shots_on_target += ps.shots_on_target as u32;
    season.passes_completed += ps.passes_completed as u32;
    season.passes_attempted += ps.passes_attempted as u32;
    season.tackles_won += ps.tackles_won as u32;
    season.interceptions += ps.interceptions as u32;
    season.fouls_committed += ps.fouls_committed as u32;

    crate::match_rating::record_rating(season, ps.rating);

    // The keeper who kept it, as the match report judged it with the ratings: in goal
    // for most of the match, his side conceding none. Not every registered keeper with
    // a stats row (a late substitute, one sent off early).
    if ps.clean_sheet {
        season.clean_sheets += 1;
    }
}

fn resolve_post_match_promises(
    game: &mut Game,
    report: &engine::MatchReport,
    both_clubs: &[usize],
) {
    for &position in both_clubs {
        let player = &mut game.players[position];
        let Some(promise) = player.morale_core.pending_promise.clone() else {
            continue;
        };

        let played = report.player_stats.contains_key(&player.id);

        match promise.kind {
            PlayerPromiseKind::PlayingTime => {
                if played {
                    player.morale_core.pending_promise = None;
                    player.morale_core.manager_trust =
                        (i16::from(player.morale_core.manager_trust) + 3).clamp(0, 100) as u8;

                    if player
                        .morale_core
                        .unresolved_issue
                        .as_ref()
                        .is_some_and(|issue| issue.category == PlayerIssueCategory::PlayingTime)
                    {
                        player.morale_core.unresolved_issue = None;
                    }
                } else if promise.matches_remaining <= 1 {
                    player.morale_core.pending_promise = None;
                    player.morale_core.manager_trust =
                        (i16::from(player.morale_core.manager_trust) - 12).clamp(0, 100) as u8;
                    player.morale_core.unresolved_issue = Some(PlayerIssue {
                        category: PlayerIssueCategory::PlayingTime,
                        severity: 75,
                    });
                } else {
                    player.morale_core.pending_promise = Some(domain::player::PlayerPromise {
                        kind: PlayerPromiseKind::PlayingTime,
                        matches_remaining: promise.matches_remaining - 1,
                    });
                }
            }
        }
    }
}

/// What playing half a match takes off the severity of a grievance over playing time: the one a
/// broken promise leaves, 75, is over after three of them.
const EASED_BY_HALF_A_MATCH: u8 = 25;
/// What a shorter appearance takes off it.
const EASED_BY_A_SHORT_APPEARANCE: u8 = 10;
const HALF_A_MATCH_MINUTES: u8 = 45;

/// A player with a grievance over playing time is won round by being played. Without this only a
/// promise kept could end it, and each of the two messages that let the manager make one comes at
/// most once a season, so a regular could stay unhappy all year over minutes he was getting.
fn ease_playing_time_issues(game: &mut Game, report: &engine::MatchReport, both_clubs: &[usize]) {
    for &position in both_clubs {
        let player = &mut game.players[position];
        let Some(played) = report.player_stats.get(&player.id) else {
            continue;
        };
        let Some(issue) = player
            .morale_core
            .unresolved_issue
            .as_mut()
            .filter(|issue| issue.category == PlayerIssueCategory::PlayingTime)
        else {
            continue;
        };

        let eased_by = if played.minutes_played >= HALF_A_MATCH_MINUTES {
            EASED_BY_HALF_A_MATCH
        } else {
            EASED_BY_A_SHORT_APPEARANCE
        };
        issue.severity = issue.severity.saturating_sub(eased_by);
        if issue.severity == 0 {
            player.morale_core.unresolved_issue = None;
        }
    }
}

fn capped_positive_recovery(delta: i16, player: &domain::player::Player) -> i16 {
    let Some(issue) = player.morale_core.unresolved_issue.as_ref() else {
        return delta;
    };

    if delta <= 0 {
        return delta;
    }

    if issue.severity >= 75 {
        return 0;
    }

    if issue.severity >= 50 {
        return ((delta + 1) / 2).max(1);
    }

    delta
}

/// How much morale a league point is worth when a result is set against what was expected. A win
/// and a defeat are three points and about nine of morale apart, so at this rate a club that takes
/// what it was expected to take ends up about where it began, whether it is strong or weak.
const MORALE_PER_LEAGUE_POINT: f64 = 3.0;

/// What a side's result does to its players' morale beyond the result itself, when it was expected
/// to take `expected_lead` more points from the match than its opponent: less than nothing for a
/// favourite, more for an outsider, and nothing between level sides.
fn morale_against_expectation(expected_lead: f64) -> i16 {
    (-MORALE_PER_LEAGUE_POINT * expected_lead / 2.0).round() as i16
}

/// Update player morale based on the match result, how far it was expected, and individual
/// performance. The result of a win always lifts and that of a defeat always hurts, however
/// expected it was.
fn update_post_match_morale(
    game: &mut Game,
    report: &engine::MatchReport,
    both_clubs: &[usize],
    (home_team_id, away_team_id): (&str, &str),
    expected_home_lead: f64,
) {
    use rand::RngExt;
    let mut rng = game.rng_today(&format!("post-match/morale/{home_team_id}/{away_team_id}"));

    // A shootout has a winner and a loser too, whatever the goals say.
    let (home_score, away_score) = domain::league::deciding_score(
        (report.home_goals, report.away_goals),
        (report.home_penalties, report.away_penalties),
    );
    let home_won = home_score > away_score;
    let away_won = away_score > home_score;
    let is_draw = home_score == away_score;
    let home_surprise = morale_against_expectation(expected_home_lead);
    let away_surprise = morale_against_expectation(-expected_home_lead);

    for &position in both_clubs {
        let player = &mut game.players[position];
        let is_home = player.team_id.as_deref() == Some(home_team_id);

        let surprise = if is_home {
            home_surprise
        } else {
            away_surprise
        };

        // Team result effect — scale loss impact by goal difference
        let goal_diff = (report.home_goals as i16 - report.away_goals as i16).abs();
        let result_delta: i16 = if (is_home && home_won) || (!is_home && away_won) {
            (rng.random_range(3..=8) + surprise).max(1) // Win boost
        } else if is_draw {
            rng.random_range(-2..=3) + surprise // Draw: mild between equals
        } else {
            // Base loss: -5 to -2, plus extra -3 per goal margin beyond 1
            let base_loss = (rng.random_range(-5..=-2) + surprise).min(-1);
            let margin_penalty = (goal_diff - 1).max(0) * -3;
            base_loss + margin_penalty // e.g. 3-0 loss → -5..-2 + -6 = -11..-8
        };

        // Individual performance effect
        let mut individual_delta: i16 = 0;
        if let Some(ps) = report.player_stats.get(&player.id) {
            // Goals scored boost morale
            individual_delta += ps.goals as i16 * 3;
            // Assists boost morale
            individual_delta += ps.assists as i16 * 2;
            // Red card tanks morale
            if ps.red_cards > 0 {
                individual_delta -= 8;
            }
            // Unavailable ratings contribute no morale modifier.
            if crate::match_rating::is_rated(ps.rating) {
                if ps.rating < 5.5 {
                    individual_delta -= 3;
                } else if ps.rating > 7.5 {
                    individual_delta += 2;
                }
            }
        }

        let total_delta = capped_positive_recovery(result_delta + individual_delta, player);
        player.morale = apply_morale_change(player.morale, total_delta);
    }
}

/// Update team form vectors after a match result. Keeps last 5 results.
/// Also applies the morale bonus or penalty of a streak to all players of a team whose third win
/// or defeat in a row this is. It counts once: later results of the same streak add nothing.
fn update_team_form(
    game: &mut Game,
    report: &engine::MatchReport,
    clubs: [(&str, &Vec<usize>); 2],
) {
    let [(home_team_id, _), (away_team_id, _)] = clubs;
    use rand::RngExt;
    let mut rng = game.rng_today(&format!("post-match/form/{home_team_id}/{away_team_id}"));

    let home_result = if report.home_goals > report.away_goals {
        "W"
    } else if report.home_goals < report.away_goals {
        "L"
    } else {
        "D"
    };
    let away_result = if report.away_goals > report.home_goals {
        "W"
    } else if report.away_goals < report.home_goals {
        "L"
    } else {
        "D"
    };

    // Update form for both teams
    for (team_id_str, result) in [(home_team_id, home_result), (away_team_id, away_result)] {
        if let Some(team) = game.teams.iter_mut().find(|t| t.id == team_id_str) {
            team.form.push(result.to_string());
            if team.form.len() > 5 {
                team.form.remove(0);
            }
        }
    }

    // Apply streak-based morale bonus/penalty
    for (team_id_str, club) in clubs {
        let form = game
            .teams
            .iter()
            .find(|t| t.id == team_id_str)
            .map(|t| t.form.clone())
            .unwrap_or_default();

        let in_a_row = |result: &str| form.iter().rev().take_while(|r| *r == result).count();
        let streak_delta: i16 = if in_a_row("W") == 3 {
            rng.random_range(2..=5) // Third win: small global morale boost
        } else if in_a_row("L") == 3 {
            rng.random_range(-10..=-5) // Third defeat: significant morale drop
        } else {
            continue;
        };
        for &position in club {
            let player = &mut game.players[position];
            let adjusted_delta = capped_positive_recovery(streak_delta, player);
            player.morale = apply_morale_change(player.morale, adjusted_delta);
        }
    }
}

fn deplete_match_stamina(
    game: &mut Game,
    club: &[usize],
    team_id: &str,
    report: &engine::MatchReport,
) {
    let mut rng = game.rng_today(&format!("post-match/wear/{team_id}"));
    for &position in club {
        let player = &mut game.players[position];
        let minutes = report
            .player_stats
            .get(&player.id)
            .map(|ps| ps.minutes_played)
            .unwrap_or(0);
        // Shared with national-team friendlies so call-ups wear players
        // identically to club fixtures.
        crate::player_wear::apply_match_wear(player, minutes, &mut rng);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{clock::GameClock, test_support::uniform_attributes};
    use domain::date::Day;
    use domain::league::FixtureStatus;
    use domain::player::Position as DomainPosition;
    use domain::{
        league::{Fixture, FixtureCompetition, League, StandingEntry},
        manager::Manager,
        player::{Player, PlayerMovementEntry, PlayerMovementKind},
        team::Team,
    };
    use engine::{MatchReport, PlayerMatchStats, TeamStats};
    use std::collections::HashMap;

    fn match_game() -> Game {
        let clock = GameClock::new(Day::from_ymd(2025, 6, 15).unwrap().noon());
        let mut manager = Manager::new(
            "manager".into(),
            "Test".into(),
            "Manager".into(),
            "1980-01-01".into(),
            "ENG".into(),
        );
        manager.hire("home".into());
        let mut teams = Vec::new();
        let mut players = Vec::new();
        for id in ["home", "away"] {
            let mut team = Team::new(
                id.into(),
                format!("{id} FC"),
                id.into(),
                "ENG".into(),
                "London".into(),
                "Ground".into(),
                20_000,
            );
            team.finance = 10_000_000;
            teams.push(team);
            for index in 0..14 {
                let position = match index {
                    0 => DomainPosition::Goalkeeper,
                    1..=4 => DomainPosition::Defender,
                    5..=8 => DomainPosition::Midfielder,
                    9..=10 => DomainPosition::Forward,
                    _ => DomainPosition::Midfielder,
                };
                let mut player = Player::new(
                    format!("{id}-{index}"),
                    "Player".into(),
                    format!("{id} Player {index}"),
                    "1995-01-01".into(),
                    "ENG".into(),
                    position,
                    uniform_attributes(65),
                );
                player.team_id = Some(id.into());
                player.morale = 60;
                player.condition = 100;
                player.stage_contract_end(Some("2028-06-30".into()));
                players.push(player);
            }
        }
        let mut game = Game::new(clock, manager, teams, players, vec![], vec![]);
        game.seed = 123;
        // Exclude unrelated random news morale; the match morale stream stays fixed.
        game.emitted_events.insert("media_2025-06-15".to_string());
        game.league = Some(League {
            id: "league".into(),
            name: "League".into(),
            season: 2025,
            fixtures: vec![Fixture {
                id: "fixture".into(),
                competition_id: "league".into(),
                matchday: 1,
                date: "2025-06-15".into(),
                home_team_id: "home".into(),
                away_team_id: "away".into(),
                competition: FixtureCompetition::League,
                ..Default::default()
            }],
            standings: vec![
                StandingEntry::new("home".into()),
                StandingEntry::new("away".into()),
            ],
            ..Default::default()
        });
        game
    }

    fn settle_morale(game: &mut Game, report: &MatchReport) {
        let home = crate::match_day_eligibility::club_positions(&game.players, "home");
        let away = crate::match_day_eligibility::club_positions(&game.players, "away");
        update_post_match_morale(
            game,
            report,
            &merged_ascending(&home, &away),
            ("home", "away"),
            0.0,
        );
    }

    fn report(player_stats: HashMap<String, PlayerMatchStats>) -> MatchReport {
        MatchReport {
            home_goals: 1,
            away_goals: 1,
            home_stats: TeamStats::default(),
            away_stats: TeamStats::default(),
            events: vec![],
            goals: vec![],
            player_stats,
            home_possession: 50.0,
            total_minutes: 90,
            home_penalties: None,
            away_penalties: None,
        }
    }

    fn morales(game: &Game) -> Vec<(String, u8)> {
        game.players
            .iter()
            .map(|player| (player.id.clone(), player.morale))
            .collect()
    }

    fn season_after_changing_divisions(plays_in_b: bool) -> (Game, League, League) {
        let mut game = match_game();
        game.league.as_mut().unwrap().participant_ids = vec!["home".into()];
        let mut first = report(HashMap::from([
            (
                "home-9".into(),
                PlayerMatchStats {
                    goals: 10,
                    minutes_played: 90,
                    rating: 8.0,
                    ..Default::default()
                },
            ),
            (
                "home-0".into(),
                PlayerMatchStats {
                    clean_sheet: true,
                    minutes_played: 90,
                    minutes_in_goal: Some(90),
                    rating: 7.0,
                    ..Default::default()
                },
            ),
        ]));
        first.home_goals = 10;
        first.away_goals = 0;
        apply_match_report(&mut game, 0, "home", "away", &first);
        let division_a = game.league.clone().unwrap();
        for player in &mut game.players {
            if matches!(player.id.as_str(), "home-9" | "home-0") {
                player.team_id = Some("away".into());
            }
        }
        let mut division_b = division_a.clone();
        division_b.id = "league-b".into();
        division_b.participant_ids = vec!["away".into()];
        division_b.fixtures[0].id = "fixture-b".into();
        division_b.fixtures[0].competition_id = "league-b".into();
        division_b.fixtures[0].status = FixtureStatus::Scheduled;
        division_b.fixtures[0].result = None;
        game.league = Some(division_b);
        let mut second = report(HashMap::from([
            (
                "home-9".into(),
                PlayerMatchStats {
                    goals: 2,
                    minutes_played: 90,
                    rating: 6.0,
                    ..Default::default()
                },
            ),
            (
                "home-0".into(),
                PlayerMatchStats {
                    minutes_played: 90,
                    minutes_in_goal: Some(90),
                    rating: 6.0,
                    ..Default::default()
                },
            ),
        ]));
        second.away_goals = 2;
        if plays_in_b {
            apply_match_report(&mut game, 0, "home", "away", &second);
        }
        let division_b = game.league.clone().unwrap();
        (game, division_a, division_b)
    }

    /// Given ten goals in A and two after moving to B, when both divisions rank awards,
    /// then each counts only the goals earned there, regardless of the player's current club.
    #[test]
    fn a_transfer_keeps_goals_in_the_division_where_they_were_scored() {
        let (game, division_a, division_b) = season_after_changing_divisions(true);
        let awards_b = crate::season_awards::compute_division_season_awards(&game, &division_b);
        assert_eq!(awards_b.golden_boot[0].value, 2.0);
        let awards_a = crate::season_awards::compute_division_season_awards(&game, &division_a);
        assert_eq!(awards_a.golden_boot[0].player_id, "home-9");
        assert_eq!(awards_a.golden_boot[0].value, 10.0);
        assert_eq!(
            game.players
                .iter()
                .find(|p| p.id == "home-9")
                .unwrap()
                .stats
                .goals,
            12
        );
    }

    /// Given an engine-credited clean sheet in A and none after moving to B,
    /// when both divisions rank keepers, then the clean sheet stays in A.
    #[test]
    fn a_transfer_keeps_clean_sheets_in_the_division_where_they_were_earned() {
        let (game, division_a, division_b) = season_after_changing_divisions(true);
        let awards_b = crate::season_awards::compute_division_season_awards(&game, &division_b);
        assert!(awards_b.clean_sheet_king.is_empty());
        let awards_a = crate::season_awards::compute_division_season_awards(&game, &division_a);
        assert_eq!(awards_a.clean_sheet_king[0].player_id, "home-0");
        assert_eq!(awards_a.clean_sheet_king[0].value, 1.0);
    }

    /// Given a transfer before any appearance in B, when both divisions rank awards,
    /// then B lists no player and A retains the goals earned before the move.
    #[test]
    fn arriving_at_a_club_does_not_enter_its_awards_before_playing() {
        let (game, division_a, division_b) = season_after_changing_divisions(false);
        let awards_b = crate::season_awards::compute_division_season_awards(&game, &division_b);
        assert!(awards_b.most_appearances.is_empty());
        assert!(awards_b.golden_boot.is_empty());
        assert!(awards_b.clean_sheet_king.is_empty());
        let awards_a = crate::season_awards::compute_division_season_awards(&game, &division_a);
        assert_eq!(awards_a.golden_boot[0].value, 10.0);
    }

    /// Given a real match day for user and AI squads, when process_day runs,
    /// then every captured player carries an engine rating on the 1-10 scale.
    #[test]
    fn a_real_match_day_rates_both_squads() {
        let mut game = match_game();
        let mut captures = StatsState::default();
        crate::turn::process_day_with_capture(&mut game, &mut |stats| captures.append(stats));
        assert!(captures.player_matches().len() >= 22);
        let rated: Vec<_> = captures
            .player_matches()
            .filter(|stats| stats.rating > 0.0)
            .collect();
        assert!(rated.len() >= 22, "only {} players were rated", rated.len());
        assert!(
            rated
                .iter()
                .all(|stats| (1.0..=10.0).contains(&stats.rating))
        );
    }

    /// Given a saved average over two rated matches and a career row, when a rated match is
    /// played, then the average folds in the new rating and the career row survives unchanged.
    #[test]
    fn a_rated_match_extends_the_existing_average_and_keeps_the_career() {
        let mut game = match_game();
        let player = &mut game.players[0];
        player.stats.appearances = 2;
        player.stats.rated_appearances = 2;
        player.stats.avg_rating = 9.0;
        player.career.push(domain::player::CareerEntry {
            season: 2024,
            team_id: "former".into(),
            team_name: "Former FC".into(),
            appearances: 20,
            goals: 3,
            assists: 4,
            ..Default::default()
        });
        let mut game: Game =
            serde_json::from_value(crate::wire::truthful_value(&game).unwrap()).unwrap();
        let career = serde_json::to_value(&game.players[0].career).unwrap();
        crate::turn::process_day(&mut game);
        let stats = &game.players[0].stats;
        assert_eq!(stats.appearances, 3);
        assert_eq!(stats.rated_appearances, 3);
        let played_rating = stats.avg_rating * 3.0 - 18.0;
        assert!((1.0..=10.0).contains(&played_rating), "{played_rating}");
        assert_eq!(
            serde_json::to_value(&game.players[0].career).unwrap(),
            career
        );
    }

    /// Given a report naming a player who has left both clubs since kick-off, When the report is
    /// applied, Then he still gets his appearance, as when the whole world was searched.
    #[test]
    fn a_player_who_left_both_clubs_still_gets_his_appearance() {
        let mut game = match_game();
        game.players[0].team_id = Some("elsewhere".into());
        let stats = HashMap::from([
            ("home-0".to_string(), PlayerMatchStats::default()),
            ("home-1".to_string(), PlayerMatchStats::default()),
        ]);

        apply_match_report(&mut game, 0, "home", "away", &report(stats));

        assert_eq!(game.players[0].stats.appearances, 1);
        assert_eq!(game.players[1].stats.appearances, 1);
        assert_eq!(game.players[2].stats.appearances, 0);
    }

    fn capture_match(game: &mut Game, stats: HashMap<String, PlayerMatchStats>) -> StatsState {
        let mut captured = StatsState::default();
        apply_played_match_with_capture(
            game,
            0,
            ("home", "away"),
            &report(stats),
            None,
            &mut |rows| captured.append(rows),
        );
        captured
    }

    /// Given a player sold to a third club during the match, when the report is applied,
    /// then he and his teammate each keep one record and one appearance for the home side.
    #[test]
    fn a_player_sold_during_the_match_keeps_one_record_for_the_home_side() {
        let mut game = match_game();
        move_scorer_to(&mut game, "abroad", PlayerMovementKind::PermanentTransfer);
        let assist = PlayerMatchStats {
            assists: 1,
            minutes_played: 73,
            ..Default::default()
        };
        let stats = HashMap::from([
            ("home-9".to_string(), assist),
            ("home-1".to_string(), PlayerMatchStats::default()),
        ]);

        let captured = capture_match(&mut game, stats);

        let rows: Vec<_> = captured.player_matches().collect();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].player_id, "home-1");
        assert_eq!(rows[1].player_id, "home-9");
        assert_eq!(rows[1].team_id, "home");
        assert_eq!(rows[1].opponent_team_id, "away");
        assert_eq!(rows[1].assists, 1);
        assert_eq!(rows[1].minutes_played, 73);
        assert_eq!(game.players[1].stats.appearances, 1);
        let player = scorer(&mut game);
        assert_eq!(player.stats.appearances, 1);
        let division = &player.league_stats_by_competition["league"];
        assert_eq!(division.appearances, 1);
        assert_eq!(division.assists, 1);
        assert_eq!(division.last_club_id.as_deref(), Some("home"));
    }

    /// Given a former home player loaned out while playing away, when his match is captured,
    /// then the record names the last side he left and the home club as his opponent.
    #[test]
    fn a_player_loaned_out_during_the_match_keeps_his_record_for_the_away_side() {
        let mut game = match_game();
        move_scorer_to(&mut game, "away", PlayerMovementKind::PermanentTransfer);
        move_scorer_to(&mut game, "abroad", PlayerMovementKind::LoanStart);
        let stats = HashMap::from([("home-9".to_string(), PlayerMatchStats::default())]);

        let captured = capture_match(&mut game, stats);

        let rows: Vec<_> = captured
            .player_matches()
            .map(|row| (row.player_id, row.team_id, row.opponent_team_id))
            .collect();
        assert_eq!(rows, [("home-9", "away", "home")]);
    }

    /// Given a player elsewhere with no movement history, when records are captured,
    /// then he has no record because neither side can be established.
    #[test]
    fn a_player_with_no_known_side_has_no_stats_record() {
        let mut game = match_game();
        game.players[0].team_id = Some("elsewhere".into());
        let stats = HashMap::from([
            ("home-0".to_string(), PlayerMatchStats::default()),
            ("home-1".to_string(), PlayerMatchStats::default()),
        ]);

        let captured = capture_match(&mut game, stats);

        let credited: Vec<&str> = captured
            .player_matches()
            .map(|record| record.player_id)
            .collect();
        assert_eq!(credited, vec!["home-1"]);
    }

    /// Another match between "home" and "away", played as `competition`, in which "home-9" scores.
    fn play_another_match(game: &mut Game, competition: FixtureCompetition) {
        let league = game.league.as_mut().unwrap();
        let index = league.fixtures.len();
        league.fixtures.push(Fixture {
            id: format!("fixture-{index}"),
            competition,
            ..league.fixtures[0].clone()
        });
        let stats = HashMap::from([(
            "home-9".to_string(),
            PlayerMatchStats {
                goals: 1,
                minutes_played: 90,
                rating: 7.0,
                ..Default::default()
            },
        )]);
        apply_match_report(game, index, "home", "away", &report(stats));
    }

    fn scorer(game: &mut Game) -> &mut Player {
        let mut players = game.players.iter_mut();
        players.find(|player| player.id == "home-9").unwrap()
    }

    fn club_of_his_league_season(game: &mut Game) -> Option<String> {
        scorer(game).league_stats_by_competition["league"]
            .last_club_id
            .clone()
    }

    /// He moves to `club`, as the season goes on.
    fn move_scorer_to(game: &mut Game, club: &str, kind: PlayerMovementKind) {
        let player = scorer(game);
        let from_team_id = player.team_id.replace(club.into());
        player
            .record_movement(PlayerMovementEntry {
                from_team_id,
                to_team_id: Some(club.into()),
                ..PlayerMovementEntry::new("2025-06-15", kind)
            })
            .unwrap();
    }

    fn club_of_the_top_scorer(game: &Game) -> String {
        let division = game.league.as_ref().unwrap();
        let awards = crate::season_awards::compute_division_season_awards(game, division);
        let winner = &awards.golden_boot[0];
        assert_eq!(winner.player_id, "home-9");
        winner.team_id.clone()
    }

    /// Given a player with a league goal for one club, who moves to another of the same league and
    ///       plays only a cup match for it
    /// When he goes abroad and the league's awards are worked out
    /// Then he is credited to the first club: he never played for the second in this league.
    #[test]
    fn a_cup_match_for_his_next_club_does_not_move_a_scorers_league_award() {
        let mut game = match_game();
        play_another_match(&mut game, FixtureCompetition::League);
        move_scorer_to(&mut game, "away", PlayerMovementKind::PermanentTransfer);
        play_another_match(&mut game, FixtureCompetition::Cup);
        move_scorer_to(&mut game, "abroad", PlayerMovementKind::PermanentTransfer);

        assert_eq!(scorer(&mut game).stats.appearances, 2);
        assert_eq!(club_of_the_top_scorer(&game), "home");
    }

    /// Given a player who plays league matches for two clubs of the same league, one after the other
    /// When he goes abroad and the league's awards are worked out
    /// Then he is credited to the second, the last he played for there.
    #[test]
    fn a_scorer_with_league_matches_for_two_clubs_is_credited_to_the_last() {
        let mut game = match_game();
        play_another_match(&mut game, FixtureCompetition::League);
        move_scorer_to(&mut game, "away", PlayerMovementKind::PermanentTransfer);
        play_another_match(&mut game, FixtureCompetition::League);
        move_scorer_to(&mut game, "abroad", PlayerMovementKind::PermanentTransfer);

        assert_eq!(club_of_the_top_scorer(&game), "away");
    }

    /// Given a player who scored on loan, and whose own club is in the same league
    /// When the loan ends, and he goes abroad without playing for his own club
    /// Then he is credited to the club that borrowed him.
    #[test]
    fn a_scorer_back_from_loan_is_credited_to_the_club_that_borrowed_him() {
        let mut game = match_game();
        scorer(&mut game).team_id = Some("away".into());
        move_scorer_to(&mut game, "home", PlayerMovementKind::LoanStart);
        play_another_match(&mut game, FixtureCompetition::League);
        move_scorer_to(&mut game, "away", PlayerMovementKind::LoanReturn);
        move_scorer_to(&mut game, "abroad", PlayerMovementKind::PermanentTransfer);

        assert_eq!(club_of_the_top_scorer(&game), "home");
    }

    /// Given a player on loan from a club abroad
    /// When he plays a league match for the club that borrowed him
    /// Then his league season names that club, not the one that owns him.
    #[test]
    fn a_loan_players_league_season_names_the_club_that_borrowed_him() {
        let mut game = match_game();
        scorer(&mut game).active_loan = Some(domain::player::ActiveLoan {
            parent_team_id: "abroad".into(),
            loan_team_id: "home".into(),
            start_date: "2025-01-10".into(),
            end_date: "2025-12-31".into(),
            wage_contribution_pct: 100,
            buy_option_fee: None,
            loan_start_minutes: 0,
            loan_start_appearances: 0,
            development_reported_minutes: 0,
            development_reported_appearances: 0,
        });
        assert_eq!(scorer(&mut game).contract_club_id(), Some("abroad"));

        play_another_match(&mut game, FixtureCompetition::League);

        let club = club_of_his_league_season(&mut game);
        assert_eq!(club.as_deref(), Some("home"));
    }

    /// Given a player with a league match behind him, who leaves for a third club while his next
    ///       one is being played
    /// When the report of that match is applied
    /// Then his league season does not name the third club, which he did not play it for.
    #[test]
    fn leaving_during_a_match_does_not_credit_it_to_the_next_club() {
        let mut game = match_game();
        play_another_match(&mut game, FixtureCompetition::League);
        scorer(&mut game).team_id = Some("elsewhere".into());

        play_another_match(&mut game, FixtureCompetition::League);

        let league_season = &scorer(&mut game).league_stats_by_competition["league"];
        assert_eq!(league_season.appearances, 2);
        assert_eq!(league_season.last_club_id.as_deref(), Some("home"));
    }

    /// Given a player who came from another club of the league, and who is sold abroad while his
    ///       first match for the new one is being played
    /// When the report of that match is applied
    /// Then his league season names the club he played it for.
    #[test]
    fn a_player_sold_during_his_first_match_is_credited_to_the_club_he_played_it_for() {
        let mut game = match_game();
        play_another_match(&mut game, FixtureCompetition::League);
        let seasons = &mut scorer(&mut game).league_stats_by_competition;
        seasons.get_mut("league").unwrap().last_club_id = Some("before".into());
        move_scorer_to(&mut game, "abroad", PlayerMovementKind::PermanentTransfer);

        play_another_match(&mut game, FixtureCompetition::League);

        let club = club_of_his_league_season(&mut game);
        assert_eq!(club.as_deref(), Some("home"));
    }

    /// Given a player who moved from one of two clubs to the other, and who is sold abroad while
    ///       they play each other
    /// When the report of that match is applied
    /// Then his league season names the club he left last.
    #[test]
    fn a_player_sold_while_his_two_clubs_play_is_credited_to_the_later_one() {
        let mut game = match_game();
        move_scorer_to(&mut game, "away", PlayerMovementKind::PermanentTransfer);
        move_scorer_to(&mut game, "abroad", PlayerMovementKind::PermanentTransfer);

        play_another_match(&mut game, FixtureCompetition::League);

        let club = club_of_his_league_season(&mut game);
        assert_eq!(club.as_deref(), Some("away"));
    }

    /// Given two ascending lists that share a position, When merged, Then the result is
    /// ascending with each position once.
    #[test]
    fn merging_two_clubs_positions_keeps_them_ascending_and_distinct() {
        assert_eq!(
            merged_ascending(&[1, 4, 6], &[2, 4, 9]),
            vec![1, 2, 4, 6, 9]
        );
    }

    /// Given an unrated substitute with goals, assists and a red card, when morale is applied,
    /// then those contributions survive and only the unavailable rating is ignored.
    #[test]
    fn an_unrated_substitute_keeps_goal_assist_and_card_morale_effects() {
        let game = match_game();
        let mut unrated = game.clone();
        let mut neutral = game;
        let mut match_report = report(HashMap::from([(
            "home-12".into(),
            PlayerMatchStats {
                minutes_played: 45,
                goals: 2,
                assists: 1,
                red_cards: 1,
                ..Default::default()
            },
        )]));
        settle_morale(&mut unrated, &match_report);
        match_report.player_stats.get_mut("home-12").unwrap().rating = 6.8;
        settle_morale(&mut neutral, &match_report);
        assert_eq!(morales(&unrated), morales(&neutral));
    }

    /// Given an empty report, when morale is applied, then missing entries are equivalent to unrated entries.
    #[test]
    fn an_empty_report_has_no_unrated_performance_penalty() {
        let game = match_game();
        let mut empty = game.clone();
        let mut unrated = game;
        settle_morale(&mut empty, &report(HashMap::new()));
        let entries = unrated
            .players
            .iter()
            .map(|player| (player.id.clone(), PlayerMatchStats::default()))
            .collect();
        settle_morale(&mut unrated, &report(entries));
        assert_eq!(morales(&empty), morales(&unrated));
    }
    /// Given an available poor or good rating, when morale is applied, then its established modifier survives.
    #[test]
    fn rated_reports_keep_the_existing_poor_and_good_morale_modifiers() {
        let game = match_game();
        let mut neutral = game.clone();
        let mut match_report = report(HashMap::from([
            (
                "home-0".into(),
                PlayerMatchStats {
                    rating: 6.8,
                    ..Default::default()
                },
            ),
            (
                "away-0".into(),
                PlayerMatchStats {
                    rating: 6.8,
                    ..Default::default()
                },
            ),
        ]));
        settle_morale(&mut neutral, &match_report);
        for (rating, delta) in [(5.4, -3), (7.6, 2)] {
            let mut rated = game.clone();
            for stats in match_report.player_stats.values_mut() {
                stats.rating = rating;
            }
            settle_morale(&mut rated, &match_report);
            for id in ["home-0", "away-0"] {
                let actual = rated.players.iter().find(|player| player.id == id).unwrap();
                let baseline = neutral
                    .players
                    .iter()
                    .find(|player| player.id == id)
                    .unwrap();
                assert_eq!(i16::from(actual.morale) - i16::from(baseline.morale), delta);
            }
        }
    }

    /// The report of a match in which `home-12` is booked at 20' and then sent off at 60' with
    /// `sending_off`, a straight red or a second yellow.
    fn report_with_sending_off(sending_off: engine::EventType) -> MatchReport {
        let card = |minute, event_type| {
            engine::MatchEvent::new(
                minute,
                event_type,
                engine::Side::Home,
                engine::Zone::Midfield,
            )
            .with_player("home-12")
        };
        MatchReport::from_events(
            vec![
                card(20, engine::EventType::YellowCard),
                card(60, sending_off),
            ],
            50,
            50,
            90,
        )
    }

    /// Given two matches that differ only in how a home player is sent off after an earlier
    /// booking, a straight red or a second yellow,
    /// When morale is applied,
    /// Then he takes the same hit for both: a second yellow is a sending-off.
    #[test]
    fn a_player_sent_off_on_a_second_yellow_loses_the_morale_of_a_red_card() {
        let mut after_a_red = match_game();
        let mut after_a_second_yellow = after_a_red.clone();
        settle_morale(
            &mut after_a_red,
            &report_with_sending_off(engine::EventType::RedCard),
        );
        settle_morale(
            &mut after_a_second_yellow,
            &report_with_sending_off(engine::EventType::SecondYellow),
        );
        assert_eq!(morales(&after_a_second_yellow), morales(&after_a_red));
    }

    /// Given a league match the home side led through `home-9` until it was left with six players
    ///       after 70 minutes,
    /// When its report is applied,
    /// Then it is lost 3-0 in the table and in both clubs' form, and the stored result says why,
    ///      while the goal and the 70 minutes count in the scorer's season.
    #[test]
    fn an_abandoned_match_is_awarded_and_still_counts_for_the_players() {
        let mut game = match_game();
        let event = |minute, event_type| {
            engine::MatchEvent::new(
                minute,
                event_type,
                engine::Side::Home,
                engine::Zone::Midfield,
            )
        };
        let report = MatchReport::from_events_with_players(
            vec![
                event(10, engine::EventType::Goal).with_player("home-9"),
                event(70, engine::EventType::MatchAbandoned),
            ],
            50,
            50,
            70,
            vec!["home-9".into()],
            &HashMap::new(),
        );

        apply_match_report(&mut game, 0, "home", "away", &report);

        let league = game.league.as_ref().unwrap();
        let result = league.fixtures[0].result.as_ref().unwrap();
        assert_eq!((result.home_goals, result.away_goals), (0, 3));
        assert_eq!(result.home_scorers.len(), 1);
        assert_eq!(
            result.abandonment(),
            Some(domain::league::Abandonment {
                minute: 70,
                home_fell_short: true,
                away_fell_short: false,
            })
        );
        let table: Vec<(u32, u32, u32)> = league
            .standings
            .iter()
            .map(|row| (row.points, row.goals_for, row.goals_against))
            .collect();
        assert_eq!(table, [(0, 0, 3), (3, 3, 0)]);
        assert_eq!(game.teams[0].form, ["L"]);
        assert_eq!(game.teams[1].form, ["W"]);
        let scorer = game.players.iter().find(|player| player.id == "home-9");
        let season = &scorer.unwrap().stats;
        assert_eq!((season.goals, season.minutes_played), (1, 70));
    }

    /// Given a match of the player's club abandoned because the opponent fell short, in the league
    ///       and in a cup,
    /// When its report is applied,
    /// Then the inbox holds one message about it, which says why it ended.
    #[test]
    fn the_player_is_told_why_their_match_was_abandoned() {
        for competition in [FixtureCompetition::League, FixtureCompetition::Cup] {
            let mut game = match_game();
            game.league.as_mut().unwrap().fixtures[0].competition = competition.clone();
            let report = MatchReport::from_events(
                vec![engine::MatchEvent::new(
                    70,
                    engine::EventType::MatchAbandoned,
                    engine::Side::Away,
                    engine::Zone::Midfield,
                )],
                50,
                50,
                70,
            );

            apply_match_report(&mut game, 0, "home", "away", &report);

            let bodies: Vec<&str> = game
                .messages
                .iter()
                .filter(|message| message.context.fixture_id.as_deref() == Some("fixture"))
                .filter_map(|message| message.body_key.as_deref())
                .collect();
            assert_eq!(
                bodies,
                ["be.msg.matchAbandoned.body.opponent"],
                "{competition:?}"
            );
        }
    }

    /// Given an imported league fixture with a different nonempty competition id,
    /// when its report is recorded, then its owning division receives the league statistics.
    #[test]
    fn an_imported_fixture_credits_its_owning_leagues_awards() {
        let mut game = match_game();
        game.league.as_mut().unwrap().fixtures[0].competition_id = "old-import-id".into();
        let mut report = report(HashMap::from([(
            "home-9".into(),
            PlayerMatchStats {
                goals: 2,
                minutes_played: 90,
                rating: 7.0,
                ..Default::default()
            },
        )]));
        report.home_goals = 2;
        report.away_goals = 0;
        apply_match_report(&mut game, 0, "home", "away", &report);
        let division = game.league.as_ref().unwrap();
        let awards = crate::season_awards::compute_division_season_awards(&game, division);
        assert_eq!(
            awards.golden_boot.first().map(|entry| entry.value),
            Some(2.0)
        );
        let player = game
            .players
            .iter()
            .find(|player| player.id == "home-9")
            .unwrap();
        assert!(
            !player
                .league_stats_by_competition
                .contains_key("old-import-id")
        );
    }
}
