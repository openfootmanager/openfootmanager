mod board;
mod career_history;
mod club_league;
mod club_records;
mod competitions;
mod league_awards;
mod player_statistics;
mod season_letter;
mod season_preview;
mod season_report;
mod squads;
mod staff_market;
use crate::game::Game;
pub(crate) use club_league::club_league_tables;
pub use club_league::{club_league_table, club_league_table_in, followed_club, user_division};
use domain::league::{CompetitionFormat, FixtureStatus, League};
pub use season_preview::{division_phase, division_tier};
pub use squads::apply_season_end_squad_turnover;
pub use staff_market::RETIRED_PLAYER_SCOUT_ID_PREFIX;

mod berths;
pub(crate) mod season_calendar;
pub(crate) use berths::table_zones;
pub use berths::{
    berth_qualified_entrants, competition_has_incoming_berths, continental_qualified_entrants,
    resolve_continental_fields,
};

/// The league fixtures a season of `team_count` clubs over `legs` legs holds: every club meets
/// every other once per leg. Odd-sized leagues reach the same total via byes.
pub fn expected_fixture_count(team_count: usize, legs: u8) -> Option<usize> {
    (team_count >= 2).then(|| team_count * (team_count - 1) / 2 * usize::from(legs))
}

pub fn has_full_schedule(league: &League) -> bool {
    let legs = crate::schedule::league_table_legs(league);
    match expected_fixture_count(league.standings.len(), legs) {
        Some(expected_fixture_count) => {
            league
                .fixtures
                .iter()
                .filter(|fixture| fixture.counts_for_league_standings())
                .count()
                == expected_fixture_count
        }
        None => false,
    }
}

/// Returns true if at least one competitive fixture has been completed or any
/// standing entry records a played match. Used as a guard to prevent premature
/// end-of-season processing for a season that has not yet kicked off.
pub fn season_has_started(league: &League) -> bool {
    league
        .fixtures
        .iter()
        .any(|f| f.counts_for_league_standings() && f.status == FixtureStatus::Completed)
        || league.standings.iter().any(|e| e.played > 0)
}

/// True when a league's season has started and no more scheduled fixtures
/// remain. Unlike `is_league_complete` this does not require a full schedule to
/// be present — which makes it suitable for prize money / history distribution
/// where we only want to skip leagues that are actively in-progress.
pub(crate) fn is_league_season_ended(league: &League) -> bool {
    season_has_started(league)
        && !league
            .fixtures
            .iter()
            .any(|f| f.counts_for_league_standings() && f.status == FixtureStatus::Scheduled)
}

pub fn is_league_complete(league: &League) -> bool {
    season_has_started(league)
        && has_full_schedule(league)
        && league
            .fixtures
            .iter()
            .filter(|fixture| fixture.counts_for_league_standings())
            .all(|fixture| fixture.status == FixtureStatus::Completed)
}

/// Whether the rollover regenerates this competition. League tables that are mid-season (started
/// but not finished) return false so their fixtures are not wiped during a hemisphere-foreign
/// rollover. A cup is regenerated once its edition is finished, or when it has no fixtures yet
/// (freshly-seeded cups must receive new participants each season). A cup with a tie still to
/// play, a final the calendar postponed past the league's last round, say, is kept: the sweep
/// plays or moves it, and it is never dropped unplayed.
pub fn is_regenerated_at_rollover(competition: &League) -> bool {
    match competition.rules.format {
        CompetitionFormat::LeagueTable => is_league_season_ended(competition),
        CompetitionFormat::Knockout | CompetitionFormat::GroupAndKnockout => {
            is_cup_edition_finished(competition)
        }
    }
}

/// The competitions a rollover now would leave running, with everything still counted for them.
pub(crate) fn competitions_still_in_play(game: &Game) -> std::collections::HashSet<String> {
    game.competitions_in_play()
        .iter()
        .filter(|competition| !is_regenerated_at_rollover(competition))
        .map(|competition| competition.id.clone())
        .collect()
}

/// A cup with nothing in it is a fresh one; otherwise it is finished once every tie is played.
/// The round bookkeeping is not asked: a round closes, and the next one is drawn, in the same step
/// that records its last result.
pub(crate) fn is_cup_edition_finished(cup: &League) -> bool {
    cup.fixtures
        .iter()
        .all(|fixture| fixture.status == FixtureStatus::Completed)
}

/// The user's own league tables: every league-table competition his club plays in (two for a
/// split season, the Apertura and the Clausura).
fn user_league_tables(game: &Game) -> Vec<&League> {
    let user_id = game.manager.team_id.as_deref().unwrap_or_default();
    game.competitions
        .iter()
        .filter(|c| {
            c.rules.format == CompetitionFormat::LeagueTable
                && c.participant_ids.iter().any(|id| id == user_id)
        })
        .collect()
}

/// The league tables whose fixtures decide whether the user's season is over, as
/// [`is_season_complete`] reads them: his own league tables; every league table for a manager with
/// none (out of work, or international-only); the legacy single league when the game holds no
/// competitions. A status that counts what is left of the season counts these, so it never
/// disagrees with the rule that lets the season roll over.
pub fn season_tables(game: &Game) -> Vec<&League> {
    if game.competitions.is_empty() {
        return game.league.iter().collect();
    }
    let user_leagues = user_league_tables(game);
    if !user_leagues.is_empty() {
        return user_leagues;
    }
    game.competitions
        .iter()
        .filter(|c| c.rules.format == CompetitionFormat::LeagueTable)
        .collect()
}

/// Check if the season is complete for the purposes of allowing rollover.
/// Only the user's own league(s) gate the button; foreign leagues on different
/// hemispheres may still be in progress and are skipped during regeneration.
pub fn is_season_complete(game: &Game) -> bool {
    // Only the user's own league(s) gate the season-complete button. Other
    // leagues (different hemisphere, foreign divisions) may still be in
    // progress without blocking the rollover.
    if !game.competitions.is_empty() {
        let user_leagues = user_league_tables(game);
        if !user_leagues.is_empty() {
            if !user_leagues.iter().copied().all(is_league_complete) {
                return false;
            }
            // The rest of the user's own pyramid has to be finished too, or the
            // rollover fires while a division below is still playing and the
            // ladder skips the whole country. Brazil is the shipped case: its
            // first division starts in January and its second in March, so at
            // the first division's last matchday the second still had eight
            // rounds to go. Promotion happened every *other* season, and the
            // second division skipped a calendar year each time.
            //
            // Waiting costs nothing on the calendar — the first division's next
            // season still starts on its own date in January. Only tiers that
            // have actually kicked off can block, so a division whose fixtures
            // were never generated cannot strand a career.
            let user_countries: std::collections::BTreeSet<&str> = user_leagues
                .iter()
                .filter_map(|league| league.country_id.as_deref())
                .collect();
            let today = game.clock.current_date.format("%Y-%m-%d").to_string();
            let countrymen_still_playing = game.competitions.iter().any(|competition| {
                crate::world::ladder::is_ladder_table(competition)
                    && competition
                        .country_id
                        .as_deref()
                        .is_some_and(|country| user_countries.contains(country))
                    && season_has_started(competition)
                    && !is_league_season_ended(competition)
                    && has_a_fixture_still_to_come(competition, &today)
            });
            return !countrymen_still_playing;
        }
        // Fallback when user has no known league (e.g. international-only):
        // all league tables must complete before rollover is available.
        let all_leagues: Vec<&League> = game
            .competitions
            .iter()
            .filter(|c| c.rules.format == CompetitionFormat::LeagueTable)
            .collect();
        return !all_leagues.is_empty() && all_leagues.into_iter().all(is_league_season_ended);
    }
    // Legacy single-league path.
    let leagues: Vec<&League> = game.league.iter().collect();
    !leagues.is_empty() && leagues.into_iter().all(is_league_complete)
}

/// True when `competition` still has a match the day loop can reach.
///
/// A fixture is played on the day it is dated, and the loop never looks back,
/// so one the clock has already passed is unreachable and its competition will
/// never report its season ended. Such a tier is stale rather than playing, and
/// waiting on it would mean the season could never complete at all: the
/// rollover would refuse forever and the end-of-season screen would never
/// appear — the very failure the country-wide wait exists to prevent.
fn has_a_fixture_still_to_come(competition: &League, today: &str) -> bool {
    competition.fixtures.iter().any(|fixture| {
        fixture.counts_for_league_standings()
            && fixture.status == FixtureStatus::Scheduled
            && fixture.date.as_str() >= today
    })
}

/// The clubs a competition registers.
fn division_roster(league: &League) -> std::collections::BTreeSet<&str> {
    league.participant_ids.iter().map(String::as_str).collect()
}

fn domestic_division(league: &League) -> Option<(Option<&str>, std::collections::BTreeSet<&str>)> {
    (!league.participant_ids.is_empty() && crate::world::ladder::is_ladder_table(league))
        .then(|| (league.country_id.as_deref(), division_roster(league)))
}

/// All tables of repeated domestic divisions, including the first half seen.
pub(crate) fn split_table_ids(competitions: &[League]) -> std::collections::HashSet<&str> {
    let mut first = std::collections::HashMap::new();
    let mut split = std::collections::HashSet::new();
    for league in competitions {
        let Some(key) = domestic_division(league) else {
            continue;
        };
        let id = league.id.as_str();
        if let Some(other) = first.insert(key, id) {
            split.extend([other, id]);
        }
    }
    split
}

/// The date a competition last played, or `None` if it never has.
///
/// This is what decides which of a country's repeated tables counts: the half
/// the year ended on. One definition, because the payout and the user's own
/// summary must pick the same one — a club crowned champion from the opening
/// table and paid for second from the closing one is telling the player two
/// different stories about the same season.
fn division_finished_on(league: &League) -> Option<&str> {
    league
        .fixtures
        .iter()
        .filter(|fixture| fixture.status == FixtureStatus::Completed)
        .map(|fixture| fixture.date.as_str())
        .max()
}

/// Reduce a country's tables to one per division.
///
/// A split-season country plays the same clubs through an Apertura and a
/// Clausura, which are two competitions over one division. Counted separately
/// they were ranked as though the second were a tier below the first, so an
/// Argentine club banked a top-flight prize for one half and a second-division
/// prize for the other — 7,500,000 for a single year — and its career history
/// gained two entries every season.
///
/// The half that finishes last is the one kept: it is the table the club ends
/// its year on. `group` is already ordered by rank, and that order is preserved.
fn collapse_repeated_divisions(group: &mut Vec<&League>) {
    let roster = division_roster;
    let finished_on = division_finished_on;

    let mut kept: Vec<&League> = Vec::with_capacity(group.len());
    for league in group.iter().copied() {
        match kept
            .iter()
            .position(|other| !roster(other).is_empty() && roster(other) == roster(league))
        {
            Some(index) if finished_on(league) > finished_on(kept[index]) => kept[index] = league,
            Some(_) => {}
            None => kept.push(league),
        }
    }
    *group = kept;
}

/// The tier of every competition on a country's league ladder, top flight 0: the rungs
/// `ladder_rungs` keeps, and also the older half of a repeated division (an Apertura the Clausura
/// replaced), which sits on the same rung as the table that replaced it and still has season
/// records that name it.
pub(crate) fn ladder_tiers(game: &Game) -> std::collections::HashMap<&str, u32> {
    let rungs = ladder_rungs(game);
    let mut tiers: std::collections::HashMap<&str, u32> = rungs
        .iter()
        .map(|(tier, league)| (league.id.as_str(), *tier))
        .collect();
    for competition in game
        .competitions
        .iter()
        .filter(|competition| crate::world::ladder::is_ladder_table(competition))
    {
        if tiers.contains_key(competition.id.as_str()) {
            continue;
        }
        let roster = division_roster(competition);
        if roster.is_empty() {
            continue;
        }
        if let Some((tier, _)) = rungs.iter().find(|(_, kept)| {
            kept.country_id == competition.country_id && division_roster(kept) == roster
        }) {
            tiers.insert(competition.id.as_str(), *tier);
        }
    }
    tiers
}

/// Every rung of every country's league ladder as (tier, competition), top flight 0, whether or not
/// its season has been played. One ranking, shared by the payout and by what counts as a title.
///
/// A cup or a regional side competition is not a rung (see `is_ladder_table`), and a table repeated
/// over the same clubs (an Apertura and its Clausura) is one rung, the half the year ended on.
pub(crate) fn ladder_rungs(game: &Game) -> Vec<(u32, &League)> {
    let by_country = crate::world::ladder::domestic_tables_by_country(game);
    let mut rungs: Vec<(u32, &League)> = Vec::new();
    for mut group in by_country.into_values() {
        collapse_repeated_divisions(&mut group);
        rungs.extend(
            group
                .into_iter()
                .enumerate()
                .map(|(tier, league)| (tier as u32, league)),
        );
    }
    rungs
}

/// Has the career follow every competition the user's club now plays in: after the ladder has moved
/// it between divisions, and when the user takes a job at another club. Otherwise the club's own
/// matches would make no news, and the schedule screen would leave them out.
///
/// A competition is followed only when its regions are too (`Game::competition_in_active_scope`), so
/// each of the club's competitions brings the regions it needs, as `resolve_simulation_scope` has it
/// at the career's start (#1569). An empty list follows everything and is left empty.
pub fn refresh_user_competition_scope(game: &mut Game) {
    let Some(team_id) = game.manager.team_id.clone() else {
        return;
    };
    let clubs_competitions: Vec<&domain::league::League> = game
        .competitions
        .iter()
        .filter(|competition| Game::club_takes_part_in(competition, &team_id))
        .collect();
    let joined: Vec<String> = clubs_competitions
        .iter()
        .map(|competition| competition.id.clone())
        .filter(|id| !game.active_competition_ids.contains(id))
        .collect();
    let mut regions: Vec<String> = clubs_competitions
        .iter()
        .flat_map(|competition| crate::world::competition_required_region_ids(competition))
        .filter(|region| !game.active_region_ids.contains(region))
        .collect();
    regions.sort();
    regions.dedup();
    if !game.active_competition_ids.is_empty() {
        game.active_competition_ids.extend(joined);
    }
    if !game.active_region_ids.is_empty() {
        game.active_region_ids.extend(regions);
    }
}

/// The division the season's rollover finishes on: the user's, else a world league, or the legacy
/// mirror. A manager with no followed league still needs the world season to roll over; the mirror
/// alone may point at a cup in a modern world.
pub(crate) fn rollover_division(game: &Game) -> Option<&League> {
    user_division(game)
        .or_else(|| {
            game.competitions
                .iter()
                .find(|competition| competition.rules.format == CompetitionFormat::LeagueTable)
        })
        .or(game.league.as_ref())
}

/// For a save from before the rollover day was kept: take it from the latest finished edition of a
/// league table the manager's club played in, so a report from an earlier season in that save still
/// reads as out of date. True when it filled the day in. A new career has no such edition and stays
/// without one.
pub fn backfill_last_season_rollover(game: &mut Game) -> bool {
    if game.last_season_rollover_on.is_some() {
        return false;
    }
    let Some(manager_club) = game.manager.team_id.as_deref() else {
        return false;
    };
    let is_league_table = |competition_id: &str| {
        game.competitions.iter().any(|competition| {
            competition.id == competition_id
                && competition.rules.format == CompetitionFormat::LeagueTable
        })
    };
    let last_league_season_end = game
        .edition_archive
        .iter()
        .filter(|edition| edition.participant_ids.iter().any(|id| id == manager_club))
        .filter(|edition| is_league_table(&edition.competition_id))
        .map(|edition| edition.completed_on.as_str())
        .max()
        .map(str::to_string);
    game.last_season_rollover_on = last_league_season_end;
    game.last_season_rollover_on.is_some()
}

/// Record the season, settle the squads and renew completed competitions.
pub fn process_end_of_season(game: &mut Game) -> EndOfSeasonSummary {
    // Before any competition is regenerated: a home fixture played since the last Monday is paid
    // now, while it is still in the calendar, and the Monday after the rollover pays nothing twice.
    crate::finances::gate::settle_gate_income(game, game.clock.current_date.date_naive());

    let Some((report, awards_article)) = season_report::prepare(game) else {
        return EndOfSeasonSummary::default();
    };
    let season = report.summary.season;

    league_awards::record_finished_leagues(game);
    let prizes = club_records::record_results_and_pay_prizes(
        game,
        &report.user_team_id,
        &report.last_fixture_date,
    );

    career_history::record_season_career_entries(game, season);
    squads::renew_squads_and_budgets(game, season, &prizes.renewed_envelope_clubs);
    player_statistics::reset_for_new_season(game);
    staff_market::renew_candidates(game, season);

    board::review_user_manager(game, &report);
    season_report::publish_awards(game, report.shows_a_league, awards_article);
    board::close_forecasts_and_renew_budgets(game, season);

    let next_season = competitions::renew(game, season, &report.last_fixture_date);
    // After the competitions move on, so the warning is keyed to the season a load reads (#1555).
    crate::squad_floor::warn_users_club_after_the_rollover(game);

    // The preview is of the user's division as the new season has it, after promotion and
    // relegation (#1179).
    if report.shows_a_league {
        season_preview::publish(game);
    }

    season_letter::send_board_letters(game, &report, &prizes);
    season_letter::send_schedule(
        game,
        next_season,
        report.shows_a_league,
        report.last_fixture_date,
    );
    crate::season_context::refresh_game_context(game);

    // A manager with no league of his own is shown no summary of the one the rollover finished on.
    if report.shows_a_league {
        report.summary
    } else {
        EndOfSeasonSummary {
            season,
            ..EndOfSeasonSummary::default()
        }
    }
}

/// Roll a finished season over: the one sequence behind the player's "advance
/// to next season" button and behind the season harness.
///
/// Refuses, touching nothing, unless [`is_season_complete`]. Then the rollover
/// proper, then the firing check. The order matters:
/// [`process_end_of_season`] re-evaluates the board's objectives and can drop
/// the manager's satisfaction, so a sacking it causes has to be decided here
/// rather than left for the next day's turn.
///
/// Whether the manager lost the job is readable from `game.manager.team_id`
/// afterwards; the summary describes the season that just ended either way.
pub fn advance_to_next_season(game: &mut Game) -> Result<EndOfSeasonSummary, String> {
    if !is_season_complete(game) {
        return Err("be.error.seasonNotComplete".to_string());
    }

    let summary = process_end_of_season(game);
    crate::firing::check_manager_firing(game);
    // After the season's sackings, so a board is judged on the season it saw (#1514).
    crate::board_judgement::drift_toward_neutral(game);
    crate::inbox_archive::archive_old_mail(game);
    Ok(summary)
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, Default)]
pub struct EndOfSeasonSummary {
    pub season: u32,
    pub league_name: String,
    #[serde(default)]
    pub competition_id: String,
    pub champion_id: String,
    pub champion_name: String,
    pub user_position: u32,
    pub user_points: u32,
    pub user_won: u32,
    pub user_drawn: u32,
    pub user_lost: u32,
    pub user_goals_for: u32,
    pub user_goals_against: u32,
    pub golden_boot_player: String,
    pub golden_boot_goals: u32,
    pub poty_player: String,
    pub poty_rating: f64,
    pub total_teams: u32,
    pub season_awards: crate::season_awards::SeasonAwards,
}

#[cfg(test)]
use competitions::{
    notify_user_division_change, regenerate_competitions_for_new_season, renew_and_notify,
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::GameClock;
    use chrono::{DateTime, TimeZone, Utc};
    use domain::manager::Manager;

    pub(super) fn at(year: i32, month: u32, day: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(year, month, day, 12, 0, 0).unwrap()
    }

    fn final_weekend() -> Game {
        use crate::test_support::{club_in_442, game_with_user_at_user, rated_player};
        use domain::player::Position;

        let mut league = crate::schedule::generate_league(
            "League",
            2026,
            &["away".into(), "user".into()],
            at(2027, 5, 22),
        );
        league.name_key = Some("league".into());
        for fixture in &mut league.fixtures {
            fixture.status = FixtureStatus::Completed;
            fixture.result = Some(domain::league::MatchResult {
                home_goals: u8::from(fixture.home_team_id == "user"),
                away_goals: u8::from(fixture.away_team_id == "user"),
                report: Some(Default::default()),
                ..Default::default()
            });
        }
        for standing in &mut league.standings {
            let won = standing.team_id == "user";
            for _ in 0..2 {
                standing.record_result(u8::from(won), u8::from(!won));
            }
        }

        let mut scorer = rated_player("veteran", "user", Position::Striker, 70);
        scorer.date_of_birth = "1987-01-01".into();
        scorer.stats.appearances = 2;
        scorer.stats.goals = 2;
        scorer
            .league_stats_by_competition
            .insert(league.id.clone(), scorer.stats.clone());
        let mut game =
            game_with_user_at_user(vec![club_in_442("away"), club_in_442("user")], vec![scorer]);
        game.seed = 1377;
        game.clock.current_date = at(2027, 5, 30);
        game.last_season_rollover_on = Some("2026-06-01".into());
        game.competitions.push(league);
        game.sync_legacy_league();
        game
    }

    /// Given the champions hosted the last game, when the season rolls over,
    /// then the journal records their gate before both prizes in finishing order.
    #[test]
    fn the_last_gate_precedes_the_prizes_in_the_closing_journal() {
        use domain::finance::CashKind::{Matchday, PrizeMoney};

        let mut game = final_weekend();
        process_end_of_season(&mut game);

        let closing = game.last_season_rollover_journal_len.unwrap() as usize;
        let posts: Vec<_> = game.cash_journal[..closing]
            .iter()
            .filter(|post| matches!(post.kind, Matchday | PrizeMoney))
            .map(|post| (post.kind, post.club_id.as_str(), post.date.as_str()))
            .collect();
        assert_eq!(
            posts,
            [
                (Matchday, "user", "2027-05-30"),
                (PrizeMoney, "user", "2027-05-29"),
                (PrizeMoney, "away", "2027-05-29"),
            ]
        );
    }

    /// Given a scorer with no earlier career entries, when he retires at rollover,
    /// then his final season goes into the archive and qualifies him to scout.
    #[test]
    fn a_retiring_scorers_last_season_qualifies_him_to_scout() {
        let mut game = final_weekend();
        process_end_of_season(&mut game);

        let retired = game
            .retired_players
            .iter()
            .find(|p| p.id == "veteran")
            .unwrap();
        assert_eq!(retired.career.len(), 1);
        let row = &retired.career[0];
        assert_eq!(row.season_began_on.as_deref(), Some("2026-06-01"));
        assert_eq!((row.season, row.goals, row.ovr), (2026, 2, Some(70)));
        assert!(
            game.staff
                .iter()
                .any(|s| s.id == "staff_retired_scout_veteran")
        );
    }

    /// Given last year's preview and a retiring top scorer, when the season rolls over,
    /// then the awards replace the old news and precede the renewed league's preview.
    #[test]
    fn the_awards_precede_the_new_editions_preview() {
        let mut game = final_weekend();
        season_preview::publish(&mut game);
        process_end_of_season(&mut game);

        let articles: Vec<_> = game
            .news
            .iter()
            .map(|article| article.id.as_str())
            .collect();
        assert_eq!(articles, ["season_awards_2026", "season_preview"]);
        assert_eq!(game.news[0].date, "2027-05-29");
        assert_eq!(game.news[1].i18n_params["competitionSeason"], "2027");
    }

    /// Given champions short of players, when the season rolls over,
    /// then the warning comes before the payout, review and next schedule.
    #[test]
    fn the_squad_warning_precedes_the_payout_review_and_schedule() {
        let mut game = final_weekend();
        process_end_of_season(&mut game);

        let messages: Vec<_> = game
            .messages
            .iter()
            .map(|message| message.id.as_str())
            .collect();
        assert!(
            messages
                .iter()
                .any(|id| id.starts_with("squad_below_floor_user_"))
        );
        assert!(messages.ends_with(&["season_payout_2026", "season_end_2026", "new_season_2027"]));
    }

    /// Given the screens show a complete season, when the season rolls over,
    /// then they show the break before the new fixtures.
    #[test]
    fn the_season_context_uses_the_renewed_calendar() {
        use domain::season::SeasonPhase;

        let mut game = final_weekend();
        crate::season_context::refresh_game_context(&mut game);
        assert_eq!(game.season_context.phase, SeasonPhase::PostSeason);
        process_end_of_season(&mut game);

        assert_eq!(game.season_context.phase, SeasonPhase::Preseason);
        assert!(
            game.season_context
                .days_until_season_start
                .is_some_and(|days| days >= 28)
        );
    }

    pub(super) fn calendar_game(now: DateTime<Utc>) -> Game {
        let manager = Manager::new(
            "mgr".into(),
            "A".into(),
            "B".into(),
            "1980-01-01".into(),
            "ENG".into(),
        );
        Game::new(GameClock::new(now), manager, vec![], vec![], vec![], vec![])
    }

    const MY_CLUB: &str = "mine";

    /// A career in its second season, saved before the rollover day was kept: the manager's club
    /// plays in "division-one", and `archived` lists (competition, format, completed_on) editions.
    fn career_saved_before_the_rollover_was_kept(
        archived: &[(&str, CompetitionFormat, &str)],
    ) -> Game {
        let mut game = calendar_game(at(2027, 9, 15));
        game.manager.team_id = Some(MY_CLUB.to_string());
        let clubs = [MY_CLUB.to_string(), "rival".to_string()];
        for (id, format, completed_on) in archived {
            let mut competition = League::new(id.to_string(), id.to_string(), 2027, &clubs);
            competition.rules.format = format.clone();
            game.competitions.push(competition);
            game.edition_archive
                .push(domain::edition_archive::CompletedEdition {
                    competition_id: id.to_string(),
                    season: 2026,
                    completed_on: completed_on.to_string(),
                    champion_id: MY_CLUB.to_string(),
                    participant_ids: clubs.to_vec(),
                    standings: vec![],
                    groups: vec![],
                    knockout_rounds: vec![],
                    fixtures: vec![],
                });
        }
        game.scouted_players.push(crate::game::ScoutedPlayer {
            player_id: "scouted".to_string(),
            scouted_on: "2027-03-10".to_string(),
            attributes: crate::test_support::uniform_attributes(60),
            potential: None,
            scout_name: None,
        });
        game
    }

    fn report_is_out_of_date(game: &Game) -> bool {
        crate::slices::scouted_report::query_scouted_report(game, "scouted")
            .unwrap()
            .out_of_date
    }

    /// Given a second-season career saved before the rollover day was kept, whose league season
    ///      finished on 22 May 2027, and a report taken on 10 March 2027
    /// When it is loaded
    /// Then the rollover day is taken from that league season, and the March report reads as out
    ///      of date, as it did before the day was kept
    #[test]
    fn an_old_career_takes_its_rollover_from_its_last_league_season() {
        let mut game = career_saved_before_the_rollover_was_kept(&[
            ("division-one", CompetitionFormat::LeagueTable, "2027-05-22"),
            (
                "division-one-2026",
                CompetitionFormat::LeagueTable,
                "2026-05-20",
            ),
        ]);

        assert!(backfill_last_season_rollover(&mut game));

        assert_eq!(game.last_season_rollover_on.as_deref(), Some("2027-05-22"));
        assert!(report_is_out_of_date(&game));
    }

    /// Given an old career whose only finished edition is a cup (cups finish on their own dates)
    /// When it is loaded
    /// Then the cup does not stand in for a season's end: no rollover day is set
    #[test]
    fn a_finished_cup_does_not_set_the_rollover() {
        let mut game = career_saved_before_the_rollover_was_kept(&[(
            "cup",
            CompetitionFormat::Knockout,
            "2027-05-22",
        )]);

        assert!(!backfill_last_season_rollover(&mut game));

        assert_eq!(game.last_season_rollover_on, None);
    }

    /// Given an old career whose own league season finished on 22 May 2027, and another
    ///      country's league, which the club does not play in, that finished later, on 30 June
    /// When it is loaded
    /// Then only the club's own league counts: the rollover is 22 May
    #[test]
    fn a_league_the_club_did_not_play_in_does_not_set_the_rollover() {
        let mut game = career_saved_before_the_rollover_was_kept(&[(
            "division-one",
            CompetitionFormat::LeagueTable,
            "2027-05-22",
        )]);
        game.competitions.push(League::new(
            "abroad".to_string(),
            "abroad".to_string(),
            2027,
            &["far-1".to_string(), "far-2".to_string()],
        ));
        game.edition_archive
            .push(domain::edition_archive::CompletedEdition {
                competition_id: "abroad".to_string(),
                season: 2026,
                completed_on: "2027-06-30".to_string(),
                champion_id: "far-1".to_string(),
                participant_ids: vec!["far-1".to_string(), "far-2".to_string()],
                standings: vec![],
                groups: vec![],
                knockout_rounds: vec![],
                fixtures: vec![],
            });

        assert!(backfill_last_season_rollover(&mut game));

        assert_eq!(game.last_season_rollover_on.as_deref(), Some("2027-05-22"));
    }

    /// Given an old career whose manager moved from "mine" (league season finished 22 May) to
    ///      "newclub", whose league season finished on 25 May
    /// When it is loaded
    /// Then the day comes from the club he manages now: 25 May
    #[test]
    fn a_manager_who_changed_club_takes_the_rollover_from_his_new_league() {
        let mut game = career_saved_before_the_rollover_was_kept(&[(
            "division-one",
            CompetitionFormat::LeagueTable,
            "2027-05-22",
        )]);
        let new_clubs = ["newclub".to_string(), "other".to_string()];
        game.competitions.push(League::new(
            "division-two".to_string(),
            "division-two".to_string(),
            2027,
            &new_clubs,
        ));
        game.edition_archive
            .push(domain::edition_archive::CompletedEdition {
                competition_id: "division-two".to_string(),
                season: 2026,
                completed_on: "2027-05-25".to_string(),
                champion_id: "other".to_string(),
                participant_ids: new_clubs.to_vec(),
                standings: vec![],
                groups: vec![],
                knockout_rounds: vec![],
                fixtures: vec![],
            });
        game.manager.team_id = Some("newclub".to_string());

        assert!(backfill_last_season_rollover(&mut game));

        assert_eq!(game.last_season_rollover_on.as_deref(), Some("2027-05-25"));
    }

    /// Given an old career whose manager is out of work
    /// When it is loaded
    /// Then no club's league gives a day: none is set
    #[test]
    fn an_unemployed_manager_gets_no_backfilled_rollover() {
        let mut game = career_saved_before_the_rollover_was_kept(&[(
            "division-one",
            CompetitionFormat::LeagueTable,
            "2027-05-22",
        )]);
        game.manager.team_id = None;

        assert!(!backfill_last_season_rollover(&mut game));

        assert_eq!(game.last_season_rollover_on, None);
    }

    /// Given a career in its first season, with nothing archived yet
    /// When it is loaded
    /// Then there is no rollover day, and no report is out of date
    #[test]
    fn a_first_season_career_has_no_rollover_to_backfill() {
        let mut game = career_saved_before_the_rollover_was_kept(&[]);

        assert!(!backfill_last_season_rollover(&mut game));

        assert_eq!(game.last_season_rollover_on, None);
        assert!(!report_is_out_of_date(&game));
    }

    /// Given a career that already keeps its rollover day
    /// When it is loaded
    /// Then the kept day is left as it is
    #[test]
    fn a_kept_rollover_day_is_not_replaced() {
        let mut game = career_saved_before_the_rollover_was_kept(&[(
            "division-one",
            CompetitionFormat::LeagueTable,
            "2027-05-22",
        )]);
        game.last_season_rollover_on = Some("2027-05-30".to_string());

        assert!(!backfill_last_season_rollover(&mut game));

        assert_eq!(game.last_season_rollover_on.as_deref(), Some("2027-05-30"));
    }
}
