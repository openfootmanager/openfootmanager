use log::info;

use super::dismissal::JobAtStart;
use crate::commands::round_summary::{build_round_summary_dto, RoundSummaryDto};
use domain::league::{Fixture, FixtureStatus};
use domain::player::Player;
use ofm_core::game::Game;
use ofm_core::live_match_manager::{self, MatchMode};
use ofm_core::live_player_status::{live_club_status, LiveClubStatus};
use ofm_core::match_outcome::MatchOutcome;
use ofm_core::state::{Career, StateManager, NO_ACTIVE_GAME_ERROR};
use ofm_core::turn::{build_cup_round_summaries, CupRoundSummary};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FinishLiveMatchResponse {
    pub game: Game,
    pub round_summary: Option<RoundSummaryDto>,
    #[serde(default)]
    pub cup_round_summaries: Vec<CupRoundSummary>,
    /// What the match came to for the club the user managed when it was played, a shootout deciding
    /// a level tie; `None` for a watched match between two other clubs.
    #[serde(default)]
    pub user_result: Option<MatchOutcome>,
    /// Whether the board sacked the manager on the day this match ended.
    #[serde(default)]
    pub fired: bool,
}

/// The match a screen saw, as far as its snapshot names it: its two clubs, home and away.
#[derive(Debug, Clone, Copy)]
pub struct ObservedMatch<'a> {
    pub home_team_id: &'a str,
    pub away_team_id: &'a str,
}

/// Finishes whichever live match is in progress.
pub fn finish_live_match(
    state: &StateManager,
    career: Career,
) -> Result<FinishLiveMatchResponse, String> {
    finish_observed_live_match(state, career, None)
}

/// Finishes the live match in progress, and when the caller says which match it saw (`observed`),
/// only if it is between the same home and away clubs: a screen reads a match and asks to finish
/// it in two calls, and another match can have taken its place in between. Refused then with the
/// no-live-match key, which is what the screen's own match now is, and the match in progress is
/// left as it stands. The two clubs are all a snapshot names, so another fixture between the same
/// home and away clubs is not told apart.
pub fn finish_observed_live_match(
    state: &StateManager,
    career: Career,
    observed: Option<ObservedMatch<'_>>,
) -> Result<FinishLiveMatchResponse, String> {
    let _operation = super::live_session::operation();
    info!("[cmd] finish_live_match");
    // Checked before the session is taken, under the career lock `install_career` also holds, so
    // a finish meant for another career, or for another match, leaves this one where it is.
    state
        .with_live_match(|session| {
            career.check_token(session.career_token)?;
            let is_the_match_observed = observed.is_none_or(|seen| {
                session.home_team_id == seen.home_team_id
                    && session.away_team_id == seen.away_team_id
            });
            if is_the_match_observed {
                Ok(())
            } else {
                Err("be.error.noActiveLiveMatch".to_string())
            }
        })
        .ok_or("be.error.noActiveLiveMatch")??;
    let mut session = state
        .take_live_match()
        .ok_or("be.error.noActiveLiveMatch")?;

    // The GUI only finishes after FullTime, but MCP's match_finish can be
    // called mid-match — persisting a partial score (or a half-taken
    // shootout) as the final result. Run the remainder instantly so the
    // report always describes a completed match.
    if !session.is_finished() {
        info!("[cmd] finish_live_match: match not finished, running to completion");
        if let Err(refusal) = session.play_out_unmanaged() {
            state.set_live_match(session);
            return Err(refusal);
        }
    }

    let fixture_index = session.fixture_index;
    let fixture_id = session.fixture_id.clone();
    let competition_id = session.competition_id.clone();
    let league_round_context = session.league_round_context.clone();
    let home_team_id = session.home_team_id.clone();
    let away_team_id = session.away_team_id.clone();
    let expected_points = session.expected_points.clone();

    let report = session.match_state.into_report();
    info!(
        "[cmd] finish_live_match: fixture_index={}, competition_id={}, home_team_id={}, away_team_id={}, events= {}",
        fixture_index,
        competition_id,
        home_team_id,
        away_team_id,
        report.events.len()
    );

    // Apply the result under the game lock (update_game) so a concurrent
    // GUI/MCP write is never clobbered by a stale whole-game clone. Stats
    // captures are appended after the lock is released.
    let mut captures = Vec::new();
    let response =
        state.update_game_for(career, |game| -> Result<FinishLiveMatchResponse, String> {
            let job = JobAtStart::of(game);
            // Check the authoritative competition before changing the legacy
            // mirror. A stale session must not replay a completed fixture or
            // leave the mirror pointing at a cup when finish is rejected.
            let competition_index = game
                .competitions
                .iter()
                .position(|c| c.id == competition_id);
            if competition_index.is_none() && !game.competitions.is_empty() {
                return Err("be.error.liveMatch.fixtureNotFound".to_string());
            }
            let league = competition_index
                .map(|idx| &game.competitions[idx])
                .or(game.league.as_ref());
            let fixture = league
                .and_then(|league| league.fixtures.get(fixture_index))
                .ok_or("be.error.liveMatch.fixtureNotFound")?;
            if fixture.id != fixture_id
                || fixture.home_team_id != home_team_id
                || fixture.away_team_id != away_team_id
            {
                return Err("be.error.liveMatch.fixtureNotFound".to_string());
            }
            // In case the date or the clock moved under an open match. The session has already been
            // taken, so refusing its result leaves today playable and the slot free.
            let played_on = game.clock.current_date.format("%Y-%m-%d").to_string();
            ensure_fixture_due_today(fixture, &played_on)?;

            // `fixture_index` belongs to the session's competition (possibly
            // a cup), while game.league may mirror the domestic league. Swap
            // only after the fixture has passed validation.
            if let Some(idx) = competition_index {
                game.league = Some(game.competitions[idx].clone());
            }

            // Read before the day is finished, which can cost the manager the job.
            let user_result = game.manager.team_id.as_deref().and_then(|club_id| {
                MatchOutcome::for_club(
                    club_id,
                    (&home_team_id, &away_team_id),
                    (report.home_goals, report.away_goals),
                    (report.home_penalties, report.away_penalties),
                )
            });

            // A no-op when the day was begun at kick-off; otherwise it notes what was shown before
            // the player's result is applied, which may draw the next round.
            ofm_core::turn::begin_day(game);
            ofm_core::turn::apply_played_match_with_capture(
                game,
                fixture_index,
                (&home_team_id, &away_team_id),
                &report,
                expected_points,
                &mut |capture| captures.push(capture),
            );

            // apply_played_match_with_capture mutates the legacy `game.league`
            // mirror (fixture status, fixture.result, standings). The modern
            // `game.competitions` is the source of truth, and
            // finish_live_match_day's sync_legacy_league would otherwise
            // overwrite our changes with the stale competition copy.
            if let Some(league) = game.league.clone() {
                if let Some(idx) = game.competitions.iter().position(|c| c.id == league.id) {
                    game.competitions[idx] = league;
                }
            }
            // Restore the legacy mirror to the user's domestic league before
            // the rest of the day runs (legacy saves without competitions
            // keep game.league).
            if !game.competitions.is_empty() {
                game.sync_legacy_league();
            }

            // The digest describes the user's league round, and `build_round_summary` reads the
            // competition `sync_legacy_league` has just mirrored — so its context has to come
            // from that same competition, not from whatever the user *played*, which on a cup day
            // is the cup: a knockout cup has no table at all, so its standings would be an empty
            // baseline for the league's deltas, and its matchday would select the wrong round.
            //
            // It also has to be the table as it stood *before* the round. The GUI simulates the
            // rest of the round right after creating the session, so reading it here instead
            // reports every club's delta as zero — the round has already happened. So the
            // session carries the league baseline from creation time, and today's context is only
            // the fallback for a session that has none.
            let summary_context = league_round_context
                .or_else(|| ofm_core::matchday::user_league_round_context(game));

            ofm_core::turn::finish_live_match_day_with_capture(game, &mut |capture| {
                captures.push(capture)
            });

            // After the sweep, not before: on a cup day with domestic fixtures also due, the
            // summary built beforehand described a round that had not been played yet and came
            // back `None`, so the digest read "unavailable" for a round the response was
            // carrying. The matchday and standings are captured above, so the advanced clock
            // does not affect it.
            let round_summary =
                summary_context.and_then(|context| build_round_summary_dto(game, &context));

            Ok(FinishLiveMatchResponse {
                cup_round_summaries: build_cup_round_summaries(game, &played_on),
                game: game.clone(),
                round_summary,
                user_result,
                fired: job.was_lost(game),
            })
        })??;
    for capture in captures {
        state.append_stats_state(capture);
    }

    Ok(response)
}

// The commands use lowercase names. The MatchMode variants start with capitals.
pub(super) fn parse_match_mode(mode: &str) -> Result<MatchMode, String> {
    match mode {
        "live" => Ok(MatchMode::Live),
        "spectator" => Ok(MatchMode::Spectator),
        "instant" => Ok(MatchMode::Instant),
        _ => Err("be.error.unknownMatchMode".to_string()),
    }
}

pub fn start_live_match_with_identity(
    state: &StateManager,
    career: Career,
    fixture_index: usize,
    mode: &str,
    _allows_extra_time: bool,
    competition_id: Option<&str>,
    fixture_id: Option<&str>,
) -> Result<engine::MatchSnapshot, String> {
    let _operation = super::live_session::idle_operation(state)?;
    info!(
        "[cmd] start_live_match: fixture={}, mode={}, competition={:?}, fixture_id={:?}",
        fixture_index, mode, competition_id, fixture_id
    );
    let match_mode = parse_match_mode(mode)?;

    // Everything runs under the game lock (update_game) so a concurrent
    // GUI/MCP write is never clobbered; captures and the live session are
    // stored after the lock is released.
    let mut captures = Vec::new();
    let (snapshot, session) = state.update_game_for(career, |game| {
        start_selected_fixture(
            game,
            fixture_index,
            match_mode,
            competition_id,
            fixture_id,
            &mut captures,
        )
    })??;
    for capture in captures {
        state.append_stats_state(capture);
    }

    state.set_live_match(session);
    Ok(snapshot)
}

fn ensure_fixture_due_today(fixture: &Fixture, today: &str) -> Result<(), String> {
    if fixture.status != FixtureStatus::Scheduled {
        return Err("be.error.liveMatch.fixtureNotScheduled".to_string());
    }
    if fixture.date != today {
        return Err("be.error.liveMatch.fixtureNotToday".to_string());
    }
    Ok(())
}

fn ensure_fixture_for_start(game: &Game, today: &str, copies: &[&Fixture]) -> Result<(), String> {
    for fixture in copies {
        ensure_fixture_due_today(fixture, today)?;
    }
    let Some(club) = game.manager.team_id.as_deref() else {
        return Ok(());
    };
    // Continue decides whether there is a match to protect. Any of the club's matches
    // is a valid choice, even if Continue would pick a different one first.
    if copies
        .iter()
        .any(|fixture| fixture.home_team_id != club && fixture.away_team_id != club)
        && game.user_has_scheduled_match_on(today)
    {
        return Err("be.error.liveMatch.notYourMatch".to_string());
    }
    Ok(())
}

fn resolve_fixture_for_start(
    game: &mut Game,
    requested_index: usize,
    competition_id: Option<&str>,
    fixture_id: Option<&str>,
    today: &str,
) -> Result<(usize, bool), String> {
    // After a restart, game.league may mirror the domestic league
    // while the selected fixture belongs to a cup. Resolve the exact
    // competition and fixture IDs before creating the session.
    let mut fixture_index = requested_index;
    match (competition_id, fixture_id) {
        (Some(competition_id), Some(fixture_id)) => {
            let competition = game
                .competitions
                .iter()
                .find(|competition| competition.id == competition_id);
            if let Some(competition) = competition {
                fixture_index = competition
                    .fixtures
                    .iter()
                    .position(|fixture| fixture.id == fixture_id)
                    .ok_or("be.error.liveMatch.fixtureNotFound")?;
                ensure_fixture_for_start(game, today, &[&competition.fixtures[fixture_index]])?;
                game.league = Some(competition.clone());
                return Ok((fixture_index, true));
            } else if game.competitions.is_empty() {
                let league = game.league.as_ref().ok_or("be.error.liveMatch.noLeague")?;
                if league.id != competition_id {
                    return Err("be.error.liveMatch.fixtureNotFound".to_string());
                }
                fixture_index = league
                    .fixtures
                    .iter()
                    .position(|fixture| fixture.id == fixture_id)
                    .ok_or("be.error.liveMatch.fixtureNotFound")?;
            } else {
                return Err("be.error.liveMatch.fixtureNotFound".to_string());
            }
        }
        (None, None) => {} // MCP selects the current mirror by index.
        _ => return Err("be.error.liveMatch.fixtureNotFound".to_string()),
    }

    let league = game.league.as_ref().ok_or("be.error.liveMatch.noLeague")?;
    let fixture = league
        .fixtures
        .get(fixture_index)
        .ok_or("be.error.liveMatch.fixtureNotFound")?;
    if let Some(competition) = game.competitions.iter().find(|c| c.id == league.id) {
        let current_fixture = competition
            .fixtures
            .get(fixture_index)
            .ok_or("be.error.liveMatch.fixtureNotFound")?;
        if current_fixture.id != fixture.id {
            return Err("be.error.liveMatch.fixtureNotFound".to_string());
        }
        // The competition is authoritative, but kick-off reads the possibly stale mirror.
        ensure_fixture_for_start(game, today, &[current_fixture, fixture])?;
    } else if !game.competitions.is_empty() {
        return Err("be.error.liveMatch.fixtureNotFound".to_string());
    } else {
        ensure_fixture_for_start(game, today, &[fixture])?;
    }
    Ok((fixture_index, false))
}

fn start_selected_fixture(
    game: &mut Game,
    fixture_index: usize,
    match_mode: MatchMode,
    competition_id: Option<&str>,
    fixture_id: Option<&str>,
    captures: &mut Vec<domain::stats::StatsState>,
) -> Result<(engine::MatchSnapshot, live_match_manager::LiveMatchSession), String> {
    let today = game.clock.current_date.format("%Y-%m-%d").to_string();
    let (fixture_index, swapped_league) =
        resolve_fixture_for_start(game, fixture_index, competition_id, fixture_id, &today)?;

    // A caller's flag cannot turn a league draw into a knockout result or suppress
    // a cup decider. Resolve identity first so the shared rule reads this fixture's
    // competition, including cup restores while the domestic league is mirrored.
    let allows_extra_time = ofm_core::matchday::fixture_allows_extra_time(game, fixture_index);
    let session =
        live_match_manager::kick_off_live_match(game, fixture_index, match_mode, allows_extra_time)
            .inspect_err(|_| {
                if swapped_league {
                    game.sync_legacy_league();
                }
            })?;
    let snapshot = session.snapshot();
    info!(
        "[cmd] start_live_match: created fixture={}, phase={:?}, home_team={}, away_team={}, home_players={}, away_players={}",
        fixture_index,
        snapshot.phase,
        snapshot.home_team.name,
        snapshot.away_team.name,
        snapshot.home_team.players.len(),
        snapshot.away_team.players.len()
    );

    // Simulate the rest of today's fixtures in this competition, exactly
    // like the GUI match-day path does. Without this, an MCP
    // `match_start` → `match_finish` flow advanced the clock past
    // fixtures that were never played, stranding them Scheduled in the
    // past. simulate_other_matches only touches Scheduled fixtures, so
    // the session-restore path (where they are already Completed) is
    // naturally idempotent.
    ofm_core::turn::simulate_other_matches_with_capture(
        game,
        &today,
        Some(fixture_index),
        &mut |capture| captures.push(capture),
    );
    if let Some(league) = game.league.clone() {
        if let Some(idx) = game.competitions.iter().position(|c| c.id == league.id) {
            game.competitions[idx] = league;
            game.sync_legacy_league();
        }
    }

    Ok((snapshot, session))
}

pub fn step_live_match(
    state: &StateManager,
    career: Career,
    minutes: u16,
) -> Result<Vec<engine::MinuteResult>, String> {
    log::debug!("[cmd] step_live_match: minutes={}", minutes);
    // The step that kicks the match off, and the one that starts a second half, take the lifecycle
    // gate: a role save or a swap is wholly before or wholly after the first, and a team talk
    // (which gives its morale to the match under the gate) wholly before the second. The phase is
    // read and the step taken in one look at the session: a match already under way is stepped
    // without the gate (it cannot un-start), and a match still waiting at kick-off or at an
    // interval is left alone, the gate is taken and the step retried under it, where nothing can
    // replace the session (finishing and starting both hold the gate) and no talk is half done.
    let mut gate = None;
    let results = loop {
        let stepped = state
            .with_live_match(|session| {
                career.check_token(session.career_token)?;
                let waiting = matches!(
                    session.match_state.phase(),
                    engine::MatchPhase::PreKickOff
                        | engine::MatchPhase::HalfTime
                        | engine::MatchPhase::ExtraTimeHalfTime
                );
                if waiting && gate.is_none() {
                    return Ok::<_, String>(None);
                }
                Ok(Some(if minutes <= 1 {
                    vec![session.step()?]
                } else {
                    session.step_many(minutes)?
                }))
            })
            .ok_or_else(|| "be.error.noActiveLiveMatch".to_string())??;
        match stepped {
            Some(results) => break results,
            None => gate = Some(super::live_session::operation()),
        }
    };

    if let Some(last) = results.last() {
        info!(
            "[cmd] step_live_match: minutes={}, result_count={}, last_minute={}, phase={:?}, finished={}",
            minutes,
            results.len(),
            last.minute,
            last.phase,
            last.is_finished
        );
    }

    Ok(results)
}

pub fn apply_match_command(
    state: &StateManager,
    career: Career,
    command: engine::MatchCommand,
) -> Result<engine::MatchSnapshot, String> {
    info!("[cmd] apply_match_command: {:?}", command);
    // A swap or a change of shape moves players in the waiting match, and a role save reads the
    // slots they fill: the lifecycle gate makes each a whole step against the other. The data
    // locks stay one at a time.
    let _operation = matches!(
        command,
        engine::MatchCommand::PreMatchSwap { .. } | engine::MatchCommand::ChangeFormation { .. }
    )
    .then(super::live_session::operation);
    let snapshot = state
        .with_live_match(|session| {
            career.check_token(session.career_token)?;
            session.apply_command(command)?;
            Ok::<engine::MatchSnapshot, String>(session.snapshot())
        })
        .ok_or_else(|| "be.error.noActiveLiveMatch".to_string())??;

    info!(
        "[cmd] apply_match_command: snapshot phase={:?}, minute={}, home_players={}, away_players={}",
        snapshot.phase,
        snapshot.current_minute,
        snapshot.home_team.players.len(),
        snapshot.away_team.players.len()
    );

    Ok(snapshot)
}

/// The user's side fields the eleven the match-day rule picks for the slots it plays, each in his
/// slot, while the match waits at kick-off
/// (`LiveMatchSession::field_best_eleven_before_kick_off`). Only the match: the saved eleven stays
/// as it is, as with a swap.
pub fn auto_select_match_eleven(
    state: &StateManager,
    career: Career,
) -> Result<engine::MatchSnapshot, String> {
    info!("[cmd] auto_select_match_eleven");
    // Held across both reads, so the club that is picked from is the one in the match.
    let _operation = super::live_session::operation();
    let club: Vec<Player> = state
        .get_game(|game| {
            let plays_for_the_user = |player: &&Player| {
                player.team_id.is_some() && player.team_id == game.manager.team_id
            };
            game.players
                .iter()
                .filter(plays_for_the_user)
                .cloned()
                .collect()
        })
        .ok_or_else(|| NO_ACTIVE_GAME_ERROR.to_string())?;
    state
        .with_live_match(|session| {
            career.check_token(session.career_token)?;
            session.field_best_eleven_before_kick_off(&club)?;
            Ok::<engine::MatchSnapshot, String>(session.snapshot())
        })
        .ok_or_else(|| "be.error.noActiveLiveMatch".to_string())?
}

/// How the user's own players stand in the match as it is now (`ofm_core::live_player_status`):
/// condition by the one band rule, and the club's current morale beside it. Empty when the user is
/// not playing in the match.
pub fn live_player_status(state: &StateManager) -> Result<LiveClubStatus, String> {
    // Held across both reads: a finish or a career change between them would pair the old match's
    // conditions with the new game's morale, or drop the players altogether.
    let _operation = super::live_session::operation();
    // The match first, and its lock let go, then the game: the data locks are taken one at a time.
    let players_if_playing = state
        .with_live_match(|session| {
            let side = session.user_side?;
            // The snapshot carries each player's live condition, a substitute taken off included.
            let snapshot = session.snapshot();
            let (team, bench) = match side {
                engine::Side::Home => (snapshot.home_team, snapshot.home_bench),
                engine::Side::Away => (snapshot.away_team, snapshot.away_bench),
            };
            let conditions: Vec<(String, u8)> = [team.players, bench]
                .concat()
                .into_iter()
                .map(|player| (player.id, player.condition))
                .collect();
            Some(conditions)
        })
        .ok_or_else(|| "be.error.noActiveLiveMatch".to_string())?;
    let Some(conditions) = players_if_playing else {
        return Ok(LiveClubStatus::default());
    };
    state
        .get_game(|game| {
            live_club_status(
                conditions
                    .iter()
                    .map(|(id, condition)| (id.as_str(), *condition)),
                |id| {
                    game.players
                        .iter()
                        .find(|player| player.id == id)
                        .map(|player| player.morale)
                },
            )
        })
        .ok_or_else(|| NO_ACTIVE_GAME_ERROR.to_string())
}

/// One substitution a manager has lined up: the starter coming off and the bench player replacing
/// him. The screen's plan is an ordered list of these. A missing field reads as an empty id,
/// which the substitution refuses as a player not on the pitch or the bench: the command's own
/// refusal, not a request that fails to deserialize.
#[derive(Debug, Clone, Default, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct StagedSwap {
    pub player_off_id: String,
    pub player_on_id: String,
}

/// The role each of the user's lined-up substitutions (in this order, as they would be made)
/// would leave its substitute with, as the session's substitution would leave him: asked
/// without making any. A later swap meets the state the earlier ones leave. `None` for a swap the
/// substitution would refuse, and for each after it. `be.error.noActiveLiveMatch` when there is no
/// match or the user is not playing in it.
pub fn live_roles_after_substitutions(
    state: &StateManager,
    swaps: &[StagedSwap],
) -> Result<Vec<Option<engine::PlayerRole>>, String> {
    state
        .with_live_match(|session| {
            let side = session
                .user_side
                .ok_or_else(|| "be.error.noActiveLiveMatch".to_string())?;
            let pairs: Vec<(&str, &str)> = swaps
                .iter()
                .map(|swap| (swap.player_off_id.as_str(), swap.player_on_id.as_str()))
                .collect();
            Ok(session.roles_after_substitutions(side, &pairs))
        })
        .ok_or_else(|| "be.error.noActiveLiveMatch".to_string())?
}

/// Sets the order the user's own side takes its shootout kicks in, for a caller that names no side
/// and so can only ever set its own. Refused if another career is active. Only the MCP tool asks:
/// the screen sends its order as a match command. Answers with that side too, read at the same
/// moment: a match finished right after would turn an order already taken into an error.
#[cfg(feature = "mcp")]
pub fn set_own_shootout_order(
    state: &StateManager,
    career: Career,
    player_ids: Vec<String>,
) -> Result<(engine::MatchSnapshot, Option<engine::Side>), String> {
    state
        .with_live_match(|session| {
            career.check_token(session.career_token)?;
            session.set_own_shootout_order(player_ids)?;
            Ok::<_, String>((session.snapshot(), session.user_side))
        })
        .ok_or_else(|| "be.error.noActiveLiveMatch".to_string())?
}

pub fn get_match_snapshot(state: &StateManager) -> Result<engine::MatchSnapshot, String> {
    log::debug!("[cmd] get_match_snapshot");
    let snapshot = state
        .with_live_match(|session| session.snapshot())
        .ok_or_else(|| "be.error.noActiveLiveMatch".to_string())?;

    info!(
        "[cmd] get_match_snapshot: phase={:?}, minute={}, home_team={}, away_team={}",
        snapshot.phase, snapshot.current_minute, snapshot.home_team.name, snapshot.away_team.name
    );

    Ok(snapshot)
}

/// The match in progress and the side the user manages in it, as [`live_match_user_side`] has it,
/// read at the same moment. An agent's tool that read them one after the other could find the match
/// finished in between, and would answer a step already played with an error.
#[cfg(feature = "mcp")]
pub fn snapshot_with_user_side(
    state: &StateManager,
) -> Result<(engine::MatchSnapshot, Option<engine::Side>), String> {
    state
        .with_live_match(|session| (session.snapshot(), session.user_side))
        .ok_or_else(|| "be.error.noActiveLiveMatch".to_string())
}

/// The side the user manages in the match in progress, or `None` for one the user only watches (a
/// spectator match, or one between two other clubs). The snapshot does not say, and a screen that
/// joins a match it did not start has nothing else to tell a managed match from a watched one.
pub fn live_match_user_side(state: &StateManager) -> Result<Option<engine::Side>, String> {
    state
        .with_live_match(|session| session.user_side)
        .ok_or_else(|| "be.error.noActiveLiveMatch".to_string())
}

/// Dials saved before kick-off also reach the match waiting to be played.
pub fn follow_saved_dials_before_kick_off(state: &StateManager, game: &Game) -> Result<(), String> {
    state
        .with_live_match(|session| session.follow_saved_dials_before_kick_off(game))
        .unwrap_or(Ok(()))
}

/// A save that rewrites the team's roles (a formation, an eleven, a tactic) also reaches the
/// match waiting to be played: a role it drops is dropped there.
pub fn follow_saved_roles_before_kick_off(state: &StateManager, game: &Game) -> Result<(), String> {
    state
        .with_live_match(|session| session.follow_saved_roles_before_kick_off(game))
        .unwrap_or(Ok(()))
}

/// A slot the manager moved also reaches the match waiting to be played: its starters take the
/// moved slot's position, its roles and its familiarity.
pub fn follow_saved_slots_before_kick_off(state: &StateManager, game: &Game) -> Result<(), String> {
    state
        .with_live_match(|session| session.follow_saved_slots_before_kick_off(game))
        .unwrap_or(Ok(()))
}

/// The slot the user's player fills in the match waiting at kick-off, with that match's career.
/// Read before the game lock is taken, never inside it.
pub fn user_slot_before_kick_off(
    state: &StateManager,
    player_id: &str,
) -> Option<(u64, domain::player::Position)> {
    state
        .with_live_match(|session| session.user_slot_before_kick_off(player_id))
        .flatten()
}

/// The slot index the user's player fills in the match waiting at kick-off (none on its bench), with
/// that match's career. Read before the game lock is taken, never inside it.
pub fn user_slot_index_before_kick_off(
    state: &StateManager,
    player_id: &str,
    team_formation: &str,
) -> Option<(u64, Option<usize>)> {
    state
        .with_live_match(|session| {
            session.user_slot_index_before_kick_off(player_id, team_formation)
        })
        .flatten()
}

/// A starter's role saved before kick-off also reaches the match waiting to be played.
pub fn follow_saved_role_before_kick_off(
    state: &StateManager,
    game: &Game,
    player_id: &str,
) -> Result<(), String> {
    state
        .with_live_match(|session| session.follow_saved_role_before_kick_off(game, player_id))
        .unwrap_or(Ok(()))
}
