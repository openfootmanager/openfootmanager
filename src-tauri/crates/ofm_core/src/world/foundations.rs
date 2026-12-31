//! Founding a world's competitions, and keeping them coherent afterwards.
//!
//! `build_foundation_competitions` is the entry point; the plan it works from
//! lives in [`plan`], which is large enough to be its own file. The rest is
//! maintenance: rebuilding around a mid-season takeover date, filling in
//! foundations a loaded save is missing, reserving international windows, and
//! resolving which regions and competitions a career actually simulates.

use chrono::{DateTime, Datelike, Duration, Utc};

use crate::game::Game;
use domain::league::{CompetitionFormat, League};

use super::plan::build_foundation_competition_plan;
use super::*;

// `team_season_anchor` is used by `start_new_game`, which lives a level up, so
// it needs a re-export rather than the plain import the plan builder gets.
pub use plan::team_season_anchor;

fn finalize_brazil_state_competition(competition: &mut League) {
    competition.rules.counts_in_season_flow = false;
    competition.rules.knockout_round_gap_days = 7;
}

/// Build a game's competitions, chunking each country's clubs into divisions
/// of `division_size`.
///
/// Only the season harness passes anything but [`TOP_DIVISION_SIZE`]. It needs
/// the *shapes* that break — a two-tier pyramid, a split-season country, a
/// shared continental cup — without the club count that normally comes with
/// them, because a simulated season costs about n^2.43 in the size of the
/// world and the shipped one is 440 clubs.
pub(crate) fn build_foundation_competitions(game: &Game, division_size: usize) -> Vec<League> {
    let game_start = game.clock.start_date;
    let season = preseason_league_year(&game.clock);
    build_foundation_competition_plan(game, game_start.date_naive().into(), division_size)
        .iter()
        .filter_map(|(def, start)| {
            let mut competition =
                crate::generator::build_explicit_competition(def, season, start.midnight())?;
            // FM-style: if this competition's season already began before the game
            // anchor date, simulate the missing matchdays so the player joins a
            // living in-progress season rather than a blank table.
            if *start <= game_start.date_naive().into() {
                let mut rng = game.rng_for(
                    &format!("catchup/foundations/{}", competition.id),
                    &game_start.format("%Y-%m-%d").to_string(),
                );
                let strengths = crate::catchup::club_strengths(
                    game,
                    competition.participant_ids.iter().map(String::as_str),
                );
                crate::catchup::simulate_past_fixtures_with(
                    &mut competition,
                    &strengths,
                    game_start,
                    &mut rng,
                );
            }
            if competition.id.starts_with("br-state-") {
                finalize_brazil_state_competition(&mut competition);
            }
            Some(competition)
        })
        .collect()
}

pub fn rebuild_competitions_for_management_date(game: &mut Game, management_date: DateTime<Utc>) {
    // Found before the competitions are borrowed to be rebuilt.
    let strengths =
        crate::catchup::club_strengths(game, game.teams.iter().map(|team| team.id.as_str()));
    let management_day = management_date.date_naive().into();
    let seed = game.seed;
    for competition in &mut game.competitions {
        // International tournaments (the World Cup and its qualifying) own a fixed
        // calendar tied to the cup year, not the club's hemisphere. Re-anchoring
        // them against a club's season start would corrupt their dates (and
        // orphan a future-dated kickoff), so leave them untouched.
        if crate::world_cup::is_world_cup_competition(competition)
            || crate::world_cup::is_world_cup_qualifying(competition)
        {
            continue;
        }
        let (start, is_mid_season) = crate::generator::start_date_at_game_open(
            management_day,
            competition.season_start_month,
            competition.season_start_day,
        );
        let season = start.year() as u32;
        match competition.rules.format {
            CompetitionFormat::LeagueTable => {
                crate::schedule::regenerate_league_for_season(competition, season, start)
            }
            CompetitionFormat::GroupAndKnockout => {
                crate::group_stage::regenerate_for_season(competition, season, start)
            }
            CompetitionFormat::Knockout => crate::schedule::regenerate_knockout_for_season(
                competition,
                season,
                start.midnight(),
            ),
        }
        if is_mid_season {
            let mut rng = crate::seed::rng_for_seed(
                seed,
                &format!("catchup/foundations/{}", competition.id),
                &management_date.format("%Y-%m-%d").to_string(),
            );
            crate::catchup::simulate_past_fixtures_with(
                competition,
                &strengths,
                management_date,
                &mut rng,
            );
        }
    }

    let existing: std::collections::HashSet<String> = game
        .competitions
        .iter()
        .map(|competition| competition.id.clone())
        .collect();
    let season = preseason_league_year(&game.clock);
    let mut missing_states: Vec<(League, DateTime<Utc>)> =
        build_foundation_competition_plan(game, management_day, TOP_DIVISION_SIZE)
            .into_iter()
            .filter(|(definition, _)| {
                definition.id.starts_with("br-state-") && !existing.contains(&definition.id)
            })
            .filter_map(|(definition, start)| {
                let mut competition = crate::generator::build_explicit_competition(
                    &definition,
                    season,
                    start.midnight(),
                )?;
                finalize_brazil_state_competition(&mut competition);
                Some((competition, start.midnight().into()))
            })
            .collect();
    for (competition, start) in &mut missing_states {
        if *start <= management_date {
            let mut rng = game.rng_for(
                &format!("catchup/foundations/{}", competition.id),
                &management_date.format("%Y-%m-%d").to_string(),
            );
            let strengths = crate::catchup::club_strengths(
                game,
                competition.participant_ids.iter().map(String::as_str),
            );
            crate::catchup::simulate_past_fixtures_with(
                competition,
                &strengths,
                management_date,
                &mut rng,
            );
        }
    }
    game.competitions
        .extend(missing_states.into_iter().map(|(c, _)| c));
    // The editions were regenerated in place: the same id and season, new fixtures. A forecast
    // kept from before judges a schedule that is gone, and would never be issued again.
    crate::board_expectations::reissue_open_forecasts(game);
}

pub fn ensure_multi_competition_foundations(game: &mut Game) {
    ensure_multi_competition_foundations_with(game, TOP_DIVISION_SIZE)
}

/// As [`ensure_multi_competition_foundations`], but with an explicit division
/// size. See [`build_foundation_competitions`] for why that exists.
pub fn ensure_multi_competition_foundations_with(game: &mut Game, division_size: usize) {
    ensure_foundations(game, division_size, &Default::default());
}

/// Existing snapshot fixtures have already been published and must keep their postponement history.
pub(crate) fn ensure_snapshot_foundations(game: &mut Game) {
    let retained = game.competitions.iter().map(|c| c.id.clone()).collect();
    ensure_foundations(game, TOP_DIVISION_SIZE, &retained);
}

fn ensure_foundations(
    game: &mut Game,
    division_size: usize,
    retained: &std::collections::HashSet<String>,
) {
    if game.national_teams.is_empty() {
        game.national_teams = build_national_teams(game);
    }
    if game.competitions.is_empty() {
        game.competitions = build_foundation_competitions(game, division_size);
    }
    if game.active_region_ids.is_empty() {
        game.active_region_ids = game
            .competitions
            .iter()
            .filter_map(|competition| competition.region_id.clone())
            .collect();
        game.active_region_ids.sort();
        game.active_region_ids.dedup();
    }
    if game.active_competition_ids.is_empty() {
        game.active_competition_ids = game
            .competitions
            .iter()
            .map(|competition| competition.id.clone())
            .collect();
    }
    ensure_international_windows(game, retained);
    game.sync_legacy_league();
}

/// Schedule national-team friendlies on international windows and keep club
/// fixtures off those dates, so call-ups never clash with club matches.
/// Idempotent: existing national-team fixtures (e.g. from a loaded save) are
/// left untouched, and shifting already-clear club fixtures is a no-op.
fn ensure_international_windows(game: &mut Game, retained: &std::collections::HashSet<String>) {
    // A career that opens during a World Cup summer stages the tournament right
    // away: the World Cup is otherwise created only at season rollover, which a
    // fresh save beginning in a cup summer (e.g. mid-2026) never reaches, so the
    // edition would simply never happen. It fills the summer break, so no window
    // friendlies/qualifiers are scheduled when it runs.
    let now = game.clock.current_date;
    let opens_in_world_cup_summer =
        crate::world_cup::is_world_cup_summer(now.year()) && (6..=8).contains(&now.month());
    if opens_in_world_cup_summer
        && crate::world_cup::schedule_world_cup_if_due(game, (now + Duration::days(2)).into())
    {
        crate::national_team::settle_tournaments(game, game.clock.today());
        crate::national_team::settle_friendlies(game, game.clock.today());
        let blackout =
            crate::national_team::international_blackout_around(game, game.clock.today());
        settle_club_calendar(game, &blackout, retained);
        return;
    }

    let opening_day = preseason_season_start(&game.clock).day();
    let window_dates = crate::national_team::international_window_dates(opening_day);
    if window_dates.is_empty() {
        return;
    }

    let needs_fixtures = game
        .national_teams
        .iter()
        .all(|team| team.fixtures.is_empty());
    let qualifying_running = game
        .competitions
        .iter()
        .any(crate::world_cup::is_world_cup_qualifying);
    let leads_into_world_cup = crate::world_cup::season_leads_into_world_cup(opening_day);
    let starts_qualifying = crate::world_cup::season_starts_world_cup_qualifying(opening_day);
    if needs_fixtures && !qualifying_running {
        // A career starting two seasons before a World Cup opens with the full
        // home-and-away qualifying campaign; one starting the season before
        // squeezes in a compressed campaign; any other season opens with
        // friendlies.
        if starts_qualifying {
            crate::world_cup::schedule_world_cup_qualifying(
                game,
                opening_day.year() + 2,
                &window_dates,
            );
        } else if leads_into_world_cup {
            crate::world_cup::schedule_world_cup_qualifying(
                game,
                opening_day.year() + 1,
                &window_dates,
            );
        } else {
            // Keyed by the year the windows belong to, as the rollover's are.
            let mut friendlies_rng =
                game.rng_for("national-team-friendlies", &opening_day.year().to_string());
            crate::national_team::schedule_national_team_friendlies(
                &mut game.national_teams,
                &window_dates,
                &mut friendlies_rng,
            );
        }
    }

    crate::national_team::settle_tournaments(game, game.clock.today());
    crate::national_team::settle_friendlies(game, game.clock.today());

    // Qualifying spreads each window's matches across a multi-day block, so club
    // fixtures must keep clear of the whole span rather than just the openers.
    let blackout = crate::national_team::international_blackout_around(game, game.clock.today());
    place_club_calendar(game, &blackout, retained);
}

/// Appends the preseason friendlies, then settles every club clash and window overlap once.
/// The friendlies come first so the sweep sees, and where needed drops, them too.
///
/// `retained` names the competitions the player has already seen the dates of (a league kept
/// through a rollover): their moves are recorded as postponed and announced, where the dates of
/// everything else were never shown.
pub(crate) fn place_club_calendar(
    game: &mut Game,
    blackout: &std::collections::BTreeSet<domain::date::Day>,
    retained: &std::collections::HashSet<String>,
) {
    crate::schedule::append_preseason_friendlies(&mut game.competitions, game.clock.today());
    settle_club_calendar(game, blackout, retained);
}

/// Settles every club clash and window overlap once, without adding any friendlies.
pub(crate) fn settle_club_calendar(
    game: &mut Game,
    blackout: &std::collections::BTreeSet<domain::date::Day>,
    retained: &std::collections::HashSet<String>,
) {
    let shown = crate::calendar_reconcile::settle_calendar(
        &mut game.competitions,
        blackout,
        game.clock.today(),
        |planned| retained.contains(&planned.competition_id),
    );
    let event = format!(
        "postponed_rollover_{}",
        game.clock.current_date.format("%Y-%m-%d")
    );
    crate::calendar_notice::announce_moved_matches(game, &event, &shown);
}

pub fn resolve_simulation_scope(
    game: &Game,
    team_id: &str,
    requested_region_ids: Option<Vec<String>>,
    requested_competition_ids: Option<Vec<String>>,
) -> Result<(Vec<String>, Vec<String>), String> {
    use std::collections::BTreeSet;

    let managed_team = game
        .teams
        .iter()
        .find(|team| team.id == team_id)
        .ok_or("be.error.teamNotFound".to_string())?;

    let mut active_region_ids: BTreeSet<String> = requested_region_ids
        .unwrap_or_default()
        .into_iter()
        .collect();
    active_region_ids.insert(infer_team_region_id(managed_team));

    let mut active_competition_ids: BTreeSet<String> = requested_competition_ids
        .unwrap_or_default()
        .into_iter()
        .filter(|competition_id| {
            game.competitions
                .iter()
                .any(|competition| competition.id == *competition_id)
        })
        .collect();

    // The club's own competitions are always followed. Membership is `Game::club_takes_part_in`, the
    // rule the team-selection screen's facts list them by: a club in a competition's standings but
    // not in its participants is the club's too, or the screen would show a competition the career
    // then left out.
    for competition in game
        .competitions
        .iter()
        .filter(|competition| Game::club_takes_part_in(competition, team_id))
    {
        active_competition_ids.insert(competition.id.clone());
    }

    if active_competition_ids.is_empty() {
        for competition in &game.competitions {
            let required_regions = competition_required_region_ids(competition);
            if required_regions.is_empty()
                || required_regions
                    .iter()
                    .all(|region_id| active_region_ids.contains(region_id))
            {
                active_competition_ids.insert(competition.id.clone());
            }
        }
    }

    for competition in game
        .competitions
        .iter()
        .filter(|competition| active_competition_ids.contains(&competition.id))
    {
        for region_id in competition_required_region_ids(competition) {
            active_region_ids.insert(region_id);
        }
    }

    let mut resolved_region_ids: Vec<String> = active_region_ids.into_iter().collect();
    resolved_region_ids.sort();

    let mut resolved_competition_ids: Vec<String> = active_competition_ids.into_iter().collect();
    resolved_competition_ids.sort_by_key(|competition_id| {
        game.competitions
            .iter()
            .find(|competition| competition.id == *competition_id)
            .map(|competition| competition.priority)
            .unwrap_or(u32::MAX)
    });

    Ok((resolved_region_ids, resolved_competition_ids))
}

#[cfg(test)]
mod tests {
    use super::super::test_fixtures::{manager_for, nation_team, scope_test_game};
    use super::*;
    use crate::clock::GameClock;
    use chrono::TimeZone;
    use domain::league::{CompetitionScope, CompetitionType, FixtureCompetition};
    use domain::manager::Manager;

    #[test]
    fn preseason_opening_in_started_division_creates_no_past_scheduled_fixtures() {
        // This pins the combined no-stranded-fixture invariant: either the
        // opener guard or the friendly-date filter alone prevents past fixtures
        // here. The partway-through-preseason test isolates the date filter.
        let now = Utc.with_ymd_and_hms(2033, 7, 1, 12, 0, 0).unwrap();
        let teams = [("BR", 8), ("AR", 4), ("ENG", 4)]
            .into_iter()
            .flat_map(|(nation, count)| {
                (0..count).map(move |index| {
                    nation_team(&format!("{nation}-{index}"), nation, 1000 - index)
                })
            })
            .collect();
        let mut game = Game::new(
            GameClock::new(now),
            manager_for("ENG-0"),
            teams,
            vec![],
            vec![],
            vec![],
        );

        ensure_multi_competition_foundations_with(&mut game, 4);

        for id in ["br-d1", "br-d2", "ar-d1-apertura"] {
            let division = game.competitions.iter().find(|c| c.id == id).unwrap();
            assert!(
                division.fixtures.iter().any(|f| {
                    f.competition == FixtureCompetition::League
                        && f.status == domain::league::FixtureStatus::Completed
                }),
                "{id} has already begun"
            );
            assert!(
                division.fixtures.iter().all(|f| {
                    f.date.as_str() >= "2033-07-01"
                        || f.status != domain::league::FixtureStatus::Scheduled
                }),
                "{id} must have no scheduled fixture before the clock"
            );
            assert!(
                division
                    .fixtures
                    .iter()
                    .all(|f| { f.competition != FixtureCompetition::Friendly }),
                "{id} is already past preseason"
            );
        }
        let upcoming = game.competitions.iter().find(|c| c.id == "eng-d1").unwrap();
        assert!(
            upcoming
                .fixtures
                .iter()
                .any(|f| { f.competition == FixtureCompetition::Friendly }),
            "a future division still gets its preseason"
        );
    }

    #[test]
    fn preseason_loaded_calendar_repeated_setup_is_idempotent() {
        let mut game = scope_test_game();
        game.clock = GameClock::new(Utc.with_ymd_and_hms(2033, 7, 1, 12, 0, 0).unwrap());
        ensure_multi_competition_foundations_with(&mut game, 4);
        assert!(game.competitions.iter().any(|c| {
            c.fixtures
                .iter()
                .any(|f| f.competition == FixtureCompetition::Friendly)
        }));
        let before = serde_json::to_value(&game.competitions).unwrap();
        let mut loaded: Game =
            serde_json::from_value(crate::wire::truthful_value(&game).unwrap()).unwrap();

        for _ in 0..2 {
            ensure_multi_competition_foundations_with(&mut loaded, 4);
            assert_eq!(serde_json::to_value(&loaded.competitions).unwrap(), before);
            assert!(
                loaded
                    .competitions
                    .iter()
                    .flat_map(|c| &c.fixtures)
                    .all(|f| {
                        f.status != domain::league::FixtureStatus::Scheduled
                            || f.date.as_str() >= "2033-07-01"
                    })
            );
        }
    }

    #[test]
    fn world_cup_summer_career_stages_and_surfaces_the_tournament() {
        use crate::world_cup::is_world_cup_competition;
        // A career opening in the 2026 World Cup summer.
        let clock = GameClock::new(Utc.with_ymd_and_hms(2026, 7, 1, 12, 0, 0).unwrap());
        let mut game = Game::new(
            clock,
            manager_for("team-1"),
            vec![nation_team("team-1", "ES", 500)],
            vec![],
            vec![],
            vec![],
        );
        // A non-empty active scope so staging registers the tournament as active.
        game.active_competition_ids = vec!["dummy".to_string()];

        ensure_international_windows(&mut game, &Default::default());

        let world_cup = game
            .competitions
            .iter()
            .find(|competition| is_world_cup_competition(competition))
            .expect("a World Cup summer career stages the tournament");
        assert!(
            game.active_competition_ids.contains(&world_cup.id),
            "the World Cup is surfaced in the active scope"
        );
        assert!(
            game.news
                .iter()
                .any(|article| article.id.starts_with("world_cup_kickoff_")),
            "a kickoff news article is published"
        );
    }

    #[test]
    fn rebuilding_competitions_leaves_the_world_cup_schedule_intact() {
        use crate::world_cup::is_world_cup_competition;
        // A 2026 World Cup summer career, staged at the June anchor.
        let clock = GameClock::new(Utc.with_ymd_and_hms(2026, 7, 1, 12, 0, 0).unwrap());
        let mut game = Game::new(
            clock,
            manager_for("team-1"),
            vec![nation_team("team-1", "ES", 500)],
            vec![],
            vec![],
            vec![],
        );
        game.active_competition_ids = vec!["dummy".to_string()];
        ensure_international_windows(&mut game, &Default::default());

        // Capture the World Cup's id and fixture dates before any re-anchoring.
        let (wc_id, before): (String, Vec<String>) = {
            let world_cup = game
                .competitions
                .iter()
                .find(|competition| is_world_cup_competition(competition))
                .expect("the World Cup is staged");
            (
                world_cup.id.clone(),
                world_cup
                    .fixtures
                    .iter()
                    .map(|fixture| fixture.date.clone())
                    .collect(),
            )
        };
        assert!(
            !before.is_empty(),
            "the staged World Cup has fixtures to protect"
        );

        // Re-anchor competitions to a February management date — the Argentina
        // mid-season scenario that previously orphaned the cup's June schedule.
        let management_date = Utc.with_ymd_and_hms(2026, 2, 1, 12, 0, 0).unwrap();
        rebuild_competitions_for_management_date(&mut game, management_date);

        let world_cup = game
            .competitions
            .iter()
            .find(|competition| competition.id == wc_id)
            .expect("the World Cup survives the re-anchor");
        let after: Vec<String> = world_cup
            .fixtures
            .iter()
            .map(|fixture| fixture.date.clone())
            .collect();
        assert_eq!(
            before, after,
            "the World Cup keeps its June schedule through a February re-anchor"
        );
        assert!(
            after
                .iter()
                .all(|date| date.starts_with("2026-06") || date.starts_with("2026-07")),
            "World Cup fixtures stay in the cup window, not pulled back to February"
        );
    }

    #[test]
    fn non_world_cup_year_career_stages_no_tournament() {
        use crate::world_cup::is_world_cup_competition;
        let clock = GameClock::new(Utc.with_ymd_and_hms(2027, 7, 1, 12, 0, 0).unwrap());
        let mut game = Game::new(
            clock,
            manager_for("team-1"),
            vec![nation_team("team-1", "ES", 500)],
            vec![],
            vec![],
            vec![],
        );

        ensure_international_windows(&mut game, &Default::default());

        assert!(
            !game.competitions.iter().any(is_world_cup_competition),
            "no World Cup is staged outside a cup summer"
        );
    }

    /// Characterization test: locks the STRUCTURE of the generated foundation
    /// world (kinds, scopes, regions, countries, priorities, participant and
    /// fixture counts, formats) so the Phase E "unify built-ins through the
    /// resolver" refactor can prove it preserves behavior (modulo ids).
    #[test]
    fn foundation_competitions_structure_is_stable() {
        // A 30-club nation (→ two divisions: 20 + 10), a 6-club nation (one
        // division), and a 1-club nation (skipped). All in one region, so the
        // continental field stays under four entrants and no continental cup
        // is created — keeping the structure fully deterministic.
        let mut teams = Vec::new();
        for index in 0..30 {
            teams.push(nation_team(
                &format!("esp-{index:02}"),
                "ESP",
                1000 - index as u32,
            ));
        }
        for index in 0..6 {
            teams.push(nation_team(
                &format!("fra-{index}"),
                "FRA",
                500 - index as u32,
            ));
        }
        teams.push(nation_team("and-0", "AND", 100));

        let clock = GameClock::new(start_date_for_year(2032).unwrap().into());
        let manager = domain::manager::Manager::new(
            "mgr".to_string(),
            "A".to_string(),
            "B".to_string(),
            "1980-01-01".to_string(),
            "England".to_string(),
        );
        let game = Game::new(clock, manager, teams, vec![], vec![], vec![]);

        let competitions = build_foundation_competitions(&game, TOP_DIVISION_SIZE);

        type CompetitionSummary = (
            CompetitionType,
            CompetitionScope,
            Option<String>,
            Option<String>,
            usize,
            u32,
            CompetitionFormat,
        );

        let summary: Vec<CompetitionSummary> = competitions
            .iter()
            .map(|competition| {
                (
                    competition.kind.clone(),
                    competition.scope.clone(),
                    competition.region_id.clone(),
                    competition.country_id.clone(),
                    competition.participant_ids.len(),
                    competition.priority,
                    competition.rules.format.clone(),
                )
            })
            .collect();

        let europe = || Some("europe".to_string());
        assert_eq!(
            summary,
            vec![
                (
                    CompetitionType::League,
                    CompetitionScope::Domestic,
                    europe(),
                    Some("ESP".to_string()),
                    20,
                    0,
                    CompetitionFormat::LeagueTable
                ),
                (
                    CompetitionType::League,
                    CompetitionScope::Domestic,
                    europe(),
                    Some("ESP".to_string()),
                    10,
                    1,
                    CompetitionFormat::LeagueTable
                ),
                (
                    CompetitionType::Cup,
                    CompetitionScope::Domestic,
                    europe(),
                    Some("ESP".to_string()),
                    30,
                    2,
                    CompetitionFormat::Knockout
                ),
                (
                    CompetitionType::League,
                    CompetitionScope::Domestic,
                    europe(),
                    Some("FRA".to_string()),
                    6,
                    3,
                    CompetitionFormat::LeagueTable
                ),
                (
                    CompetitionType::Cup,
                    CompetitionScope::Domestic,
                    europe(),
                    Some("FRA".to_string()),
                    6,
                    4,
                    CompetitionFormat::Knockout
                ),
            ],
        );

        // League tables carry a full double round robin and a standings row per
        // club; the refactor must preserve both.
        let top_division = &competitions[0];
        assert_eq!(top_division.standings.len(), 20);
        assert_eq!(top_division.fixtures.len(), 20 * 19);
        assert_eq!(competitions[3].fixtures.len(), 6 * 5);

        // No continental cup for a single-region field.
        assert!(
            !competitions
                .iter()
                .any(|competition| competition.kind == CompetitionType::ContinentalClub)
        );

        // Default continental berths: first division awards positions 1–4, the
        // cup awards its winner, the second division awards nothing.
        use domain::league::BerthRule;
        let top_division = &competitions[0];
        assert_eq!(top_division.berths.len(), 1);
        assert_eq!(top_division.berths[0].target, "continental-champions-cup");
        assert!(matches!(
            top_division.berths[0].rule,
            BerthRule::PositionRange { from: 1, to: 4 }
        ));
        assert!(
            competitions[1].berths.is_empty(),
            "second division awards no berth"
        );
        let cup = &competitions[2];
        assert!(matches!(
            cup.berths.first().map(|berth| &berth.rule),
            Some(BerthRule::CupWinner)
        ));
    }

    #[test]
    fn season_start_anchor_buffers_preseason_for_non_august_calendars() {
        // An Asian (February) club: the Season-Start clock should land a
        // pre-season buffer before the first competitive fixture — not on
        // matchday one — so the player gets a pre-season with playable
        // friendlies. (Regression for Asian/Oceanian leagues, which used to
        // re-anchor straight onto their opener.)
        let clock = GameClock::new(Utc.with_ymd_and_hms(2026, 7, 1, 0, 0, 0).unwrap());
        let manager = Manager::new(
            "mgr".to_string(),
            "Alex".to_string(),
            "Boss".to_string(),
            "1980-01-01".to_string(),
            "Japan".to_string(),
        );
        let mut team = domain::team::Team::new(
            "jp-1".to_string(),
            "Tokyo FC".to_string(),
            "TFC".to_string(),
            "JP".to_string(),
            "Tokyo".to_string(),
            "Stadium".to_string(),
            10_000,
        );
        team.football_nation = "JP".to_string();

        let mut game = Game::new(clock, manager, vec![team], vec![], vec![], vec![]);
        let mut league = League::new(
            "jp-league".to_string(),
            "JP League".to_string(),
            2026,
            &["jp-1".to_string()],
        );
        league.region_id = Some("asia".to_string());
        league.fixtures.push(domain::league::Fixture {
            postponement: None,
            id: "f1".to_string(),
            competition_id: "jp-league".to_string(),
            matchday: 1,
            date: "2026-02-07".to_string(),
            home_team_id: "jp-1".to_string(),
            away_team_id: "jp-2".to_string(),
            competition: FixtureCompetition::League,
            status: domain::league::FixtureStatus::Scheduled,
            result: None,
        });
        game.competitions = vec![league];

        let anchor =
            super::team_season_anchor(&game, "jp-1").expect("a non-August league re-anchors");
        // The first competitive fixture (Feb 7) minus the 30-day pre-season buffer.
        assert_eq!(
            anchor,
            Utc.with_ymd_and_hms(2026, 1, 8, 0, 0, 0).unwrap().into()
        );
    }

    #[test]
    fn brazil_foundations_use_the_2026_calendar_and_regional_state_series() {
        let cities = [
            "São Paulo",
            "Rio",
            "Belo Horizonte",
            "Porto Alegre",
            "Salvador",
            "Recife",
            "Curitiba",
            "Fortaleza",
            "Goiânia",
            "Santos",
            "Campinas",
            "Belém",
            "Manaus",
            "Vitória",
            "Natal",
            "Florianópolis",
            "Cuiabá",
            "Maceió",
            "Bragantino",
            "Juiz de Fora",
        ];
        let mut teams: Vec<_> = (0..40)
            .map(|index| {
                let mut team = nation_team(&format!("br-{index}"), "BR", 1000 - index);
                team.city = cities[index as usize % cities.len()].to_string();
                team
            })
            .collect();
        let clock = GameClock::new(Utc.with_ymd_and_hms(2025, 12, 15, 0, 0, 0).unwrap());
        let mut game = Game::new(
            clock,
            manager_for("br-0"),
            std::mem::take(&mut teams),
            vec![],
            vec![],
            vec![],
        );
        game.competitions = build_foundation_competitions(&game, TOP_DIVISION_SIZE);
        crate::schedule::append_preseason_friendlies(&mut game.competitions, game.clock.today());

        let serie_a = game
            .competitions
            .iter()
            .find(|competition| competition.id == "br-d1")
            .unwrap();
        let serie_b = game
            .competitions
            .iter()
            .find(|competition| competition.id == "br-d2")
            .unwrap();
        assert_eq!(serie_a.season_start_day, 28);
        assert_eq!(serie_a.season_start_month, 1);
        assert_eq!(serie_b.season_start_day, 21);
        assert_eq!(serie_b.season_start_month, 3);
        assert!(
            serie_a
                .fixtures
                .iter()
                .any(|fixture| fixture.competition == FixtureCompetition::League
                    && fixture.date == "2026-01-28")
        );
        assert!(
            serie_b
                .fixtures
                .iter()
                .any(|fixture| fixture.competition == FixtureCompetition::League
                    && fixture.date == "2026-03-21")
        );
        let friendly_dates: Vec<&str> = serie_a
            .fixtures
            .iter()
            .filter(|fixture| fixture.competition == FixtureCompetition::Friendly)
            .map(|fixture| fixture.date.as_str())
            .collect();
        assert_eq!(
            friendly_dates
                .iter()
                .copied()
                .collect::<std::collections::HashSet<_>>(),
            ["2025-12-21", "2025-12-28", "2026-01-04"]
                .into_iter()
                .collect()
        );

        let states: Vec<_> = game
            .competitions
            .iter()
            .filter(|competition| competition.id.starts_with("br-state-"))
            .collect();
        assert_eq!(states.len(), 4);
        assert!(
            states
                .iter()
                .all(|competition| !competition.rules.counts_in_season_flow
                    && competition.rules.group_stage_legs == 1
                    && competition.name_key.is_some())
        );
        for team in &game.teams {
            assert_eq!(
                states
                    .iter()
                    .filter(|competition| competition.participant_ids.contains(&team.id))
                    .count(),
                1
            );
        }
    }

    #[test]
    fn management_date_rebuild_preserves_authored_competition_identity() {
        let teams = vec![
            nation_team("br-a", "BR", 500),
            nation_team("br-b", "BR", 400),
        ];
        let clock = GameClock::new(Utc.with_ymd_and_hms(2026, 7, 1, 0, 0, 0).unwrap());
        let mut game = Game::new(clock, manager_for("br-a"), teams, vec![], vec![], vec![]);
        let mut authored = crate::schedule::generate_league(
            "Authored Brazil Championship",
            2026,
            &["br-a".to_string(), "br-b".to_string()],
            Utc.with_ymd_and_hms(2026, 1, 28, 0, 0, 0).unwrap().into(),
        );
        authored.id = "authored-brasileirao".to_string();
        authored.country_id = Some("BR".to_string());
        authored.region_id = Some("south-america".to_string());
        authored.season_start_month = 1;
        authored.season_start_day = 28;
        game.competitions = vec![authored];

        let anchor = Utc.with_ymd_and_hms(2025, 12, 15, 0, 0, 0).unwrap();
        game.clock.start_date = anchor;
        game.clock.current_date = anchor;
        rebuild_competitions_for_management_date(&mut game, anchor);

        let competition = game
            .competitions
            .iter()
            .find(|competition| competition.id == "authored-brasileirao")
            .unwrap();
        assert_eq!(competition.season, 2026);
        assert!(
            competition
                .fixtures
                .iter()
                .any(|fixture| fixture.date == "2026-01-28")
        );
    }

    #[test]
    fn resolve_simulation_scope_auto_enables_required_regions_and_team_competitions() {
        let mut game = scope_test_game();
        game.teams[0].football_nation = "BR".to_string();
        game.teams[1].football_nation = "GB".to_string();

        let mut domestic = League::new(
            "domestic-1".to_string(),
            "Brazil League".to_string(),
            2032,
            &["team1".to_string()],
        );
        domestic.region_id = Some("south-america".to_string());
        domestic.required_region_ids = vec!["south-america".to_string()];
        domestic.priority = 0;

        let mut continental = League::new(
            "continental-1".to_string(),
            "Continental Champions Cup".to_string(),
            2032,
            &["team1".to_string(), "team2".to_string()],
        );
        continental.scope = CompetitionScope::Continental;
        continental.required_region_ids = vec!["south-america".to_string(), "europe".to_string()];
        continental.priority = 1;

        game.competitions = vec![domestic.clone(), continental.clone()];

        let (active_regions, active_competitions) = resolve_simulation_scope(
            &game,
            "team1",
            Some(vec!["south-america".to_string()]),
            Some(vec![continental.id.clone()]),
        )
        .unwrap();

        assert_eq!(
            active_regions,
            vec!["europe".to_string(), "south-america".to_string()]
        );
        assert_eq!(
            active_competitions,
            vec![domestic.id.clone(), continental.id.clone()]
        );
    }

    /// Given a competition whose standings list the club but whose participants do not (the rule the
    ///       facts projection lists a club's competitions by), and a request that names another one
    /// When the scope is resolved
    /// Then the club's competition is simulated, and the region it needs is switched on: both
    ///      definitions of "the club's competitions" are one.
    #[test]
    fn resolve_simulation_scope_keeps_a_competition_the_club_is_only_in_the_standings_of() {
        let mut game = scope_test_game();
        game.teams[0].football_nation = "BR".to_string();

        let mut home = League::new(
            "home-league".to_string(),
            "Brazil League".to_string(),
            2032,
            &["team1".to_string()],
        );
        home.region_id = Some("south-america".to_string());
        home.required_region_ids = vec!["south-america".to_string()];
        home.priority = 0;

        let mut standings_only = League::new(
            "standings-only".to_string(),
            "Legacy Cup".to_string(),
            2032,
            &["team1".to_string()],
        );
        standings_only.scope = CompetitionScope::Continental;
        standings_only.required_region_ids = vec!["europe".to_string()];
        standings_only.priority = 1;
        // The club is in the standings only: no participant list names it.
        standings_only.participant_ids.clear();
        assert!(
            standings_only
                .standings
                .iter()
                .any(|entry| entry.team_id == "team1")
        );

        game.competitions = vec![home.clone(), standings_only.clone()];

        let (active_regions, active_competitions) = resolve_simulation_scope(
            &game,
            "team1",
            Some(vec!["south-america".to_string()]),
            Some(vec![home.id.clone()]),
        )
        .unwrap();

        assert_eq!(
            active_competitions,
            vec![home.id.clone(), standings_only.id.clone()]
        );
        assert_eq!(
            active_regions,
            vec!["europe".to_string(), "south-america".to_string()]
        );
    }

    #[test]
    fn resolve_simulation_scope_defaults_to_team_region_when_no_scope_is_provided() {
        let mut game = scope_test_game();
        game.teams[0].football_nation = "BR".to_string();

        let mut domestic = League::new(
            "domestic-1".to_string(),
            "Brazil League".to_string(),
            2032,
            &["team1".to_string()],
        );
        domestic.region_id = Some("south-america".to_string());
        domestic.required_region_ids = vec!["south-america".to_string()];
        domestic.priority = 0;
        game.competitions = vec![domestic.clone()];

        let (active_regions, active_competitions) =
            resolve_simulation_scope(&game, "team1", None, None).unwrap();

        assert_eq!(active_regions, vec!["south-america".to_string()]);
        assert_eq!(active_competitions, vec![domestic.id.clone()]);
    }

    /// A test world needs the *shapes* that break — two-tier pyramids, a
    /// split-season country, a shared continental cup — without paying for
    /// 160 clubs to get them. `TOP_DIVISION_SIZE` is 20 and
    /// `split_into_divisions` folds anything at or below it into one league,
    /// so the smallest nation that yields a real ladder is 30 clubs. At
    /// n^2.43, five such nations is minutes per simulated season; at a
    /// division size of 6 it is seconds.
    #[test]
    fn a_smaller_division_size_builds_a_pyramid_from_fewer_clubs() {
        let teams: Vec<_> = (0..12)
            .map(|index| nation_team(&format!("eng-{index:02}"), "ENG", 1000 - index))
            .collect();
        let clock = GameClock::new(
            start_date_for_year(2032)
                .expect("a valid start year")
                .into(),
        );
        let mut game = Game::new(clock, manager_for("eng-00"), teams, vec![], vec![], vec![]);

        ensure_multi_competition_foundations_with(&mut game, 6);

        let tiers: Vec<_> = game
            .competitions
            .iter()
            .filter(|competition| {
                competition.rules.format == CompetitionFormat::LeagueTable
                    && competition.scope == CompetitionScope::Domestic
            })
            .collect();
        assert_eq!(
            tiers.len(),
            2,
            "twelve clubs at a division size of six is a two-tier pyramid, got {:?}",
            tiers.iter().map(|t| &t.id).collect::<Vec<_>>()
        );
        for tier in &tiers {
            assert_eq!(
                tier.participant_ids.len(),
                6,
                "{} is the wrong size",
                tier.id
            );
        }
    }

    /// The pairs of a club's unplayed matches, across all competitions, that are closer than the rest.
    fn closest_unplayed_pairs(game: &Game) -> Vec<String> {
        use std::collections::BTreeMap;
        let mut by_club: BTreeMap<&str, Vec<(chrono::NaiveDate, &str)>> = BTreeMap::new();
        for fixture in game.competitions.iter().flat_map(|c| &c.fixtures) {
            if fixture.competition == FixtureCompetition::InternationalNation {
                continue;
            }
            let date = chrono::NaiveDate::parse_from_str(&fixture.date, "%Y-%m-%d").unwrap();
            // History is not a clash to settle: only matches still to be played count.
            if fixture.status != domain::league::FixtureStatus::Scheduled
                || date < game.clock.current_date.date_naive()
            {
                continue;
            }
            for club in [&fixture.home_team_id, &fixture.away_team_id] {
                by_club.entry(club).or_default().push((date, &fixture.id));
            }
        }
        let mut clashes = Vec::new();
        for (club, mut rows) in by_club {
            rows.sort();
            for pair in rows.windows(2) {
                if crate::calendar_booking::too_close(pair[0].0.into(), pair[1].0.into()) {
                    clashes.push(format!("{club}: {} and {}", pair[0].1, pair[1].1));
                }
            }
        }
        clashes
    }

    /// Given a generated nation with a twenty-club league and its cup, when the world is built,
    /// then no club has two matches closer than the minimum rest, whatever competition they are in
    /// (the same-weekday cup and league clash of #553).
    #[test]
    fn same_weekday_cup_and_league_never_share_a_club_day() {
        let teams: Vec<_> = (0..20)
            .map(|index| nation_team(&format!("eng-{index:02}"), "ENG", 1000 - index))
            .collect();
        let clock = GameClock::new(
            start_date_for_year(2032)
                .expect("a valid start year")
                .into(),
        );
        let mut game = Game::new(clock, manager_for("eng-00"), teams, vec![], vec![], vec![]);

        ensure_multi_competition_foundations(&mut game);

        assert!(
            game.competitions
                .iter()
                .any(|c| c.rules.format != CompetitionFormat::LeagueTable),
            "the nation has a cup, or the test proves nothing"
        );
        assert_eq!(closest_unplayed_pairs(&game), Vec::<String>::new());
    }

    /// Given a nation with a league, a cup and four regional state championships (Brazil),
    /// when the world is built, then no club has two matches inside the minimum rest.
    #[test]
    fn league_cup_and_three_regional_leagues_have_no_clash() {
        let cities = [
            "São Paulo",
            "Rio",
            "Belo Horizonte",
            "Porto Alegre",
            "Salvador",
            "Recife",
            "Curitiba",
            "Fortaleza",
            "Goiânia",
            "Santos",
            "Campinas",
            "Belém",
            "Manaus",
            "Vitória",
            "Natal",
            "Florianópolis",
            "Cuiabá",
            "Maceió",
            "Bragantino",
            "Juiz de Fora",
        ];
        let teams: Vec<_> = (0..40)
            .map(|index| {
                let mut team = nation_team(&format!("br-{index}"), "BR", 1000 - index);
                team.city = cities[index as usize % cities.len()].to_string();
                team
            })
            .collect();
        let clock = GameClock::new(Utc.with_ymd_and_hms(2025, 12, 15, 0, 0, 0).unwrap());
        let mut game = Game::new(clock, manager_for("br-0"), teams, vec![], vec![], vec![]);

        ensure_multi_competition_foundations(&mut game);

        let states = game
            .competitions
            .iter()
            .filter(|c| c.id.starts_with("br-state-"))
            .count();
        assert_eq!(
            states, 4,
            "the regional series exists, or the test proves nothing"
        );
        assert_eq!(closest_unplayed_pairs(&game), Vec::<String>::new());
    }

    /// Given a season that leads into a World Cup, so national-team qualifying fills each
    /// international window for several days, and a league match on the third day of a window
    /// (not its opener),
    /// When the world's calendar is placed,
    /// Then the match moves out of the whole span: a club cannot play while its internationals are away.
    #[test]
    fn a_league_match_inside_a_window_span_but_not_on_its_opener_is_moved() {
        let clock = GameClock::new(Utc.with_ymd_and_hms(2033, 7, 1, 12, 0, 0).unwrap());
        let mut game = Game::new(clock, manager_for("a"), vec![], vec![], vec![], vec![]);
        let teams: Vec<String> = ["a", "b", "c", "d"].map(String::from).to_vec();
        let start = Utc.with_ymd_and_hms(2033, 8, 1, 0, 0, 0).unwrap();
        let mut league = crate::schedule::generate_league("League", 2033, &teams, start.into());
        // 9 September is the first window's opener; the 11th is inside its five-day span.
        league.fixtures[0].date = "2033-09-11".to_string();
        let moved_id = league.fixtures[0].id.clone();
        game.competitions = vec![league];

        ensure_international_windows(&mut game, &Default::default());

        let moved = game.competitions[0]
            .fixtures
            .iter()
            .find(|f| f.id == moved_id)
            .expect("the match is kept");
        assert!(
            !("2033-09-09"..="2033-09-13").contains(&moved.date.as_str()),
            "the match is still inside the window span, on {}",
            moved.date
        );
    }

    /// Given a new club calendar with a match on a blackout date, when it is placed,
    /// then all competitive fixture identities survive settlement.
    #[test]
    fn creation_settlement_keeps_every_competitive_fixture() {
        let clock = GameClock::new(Utc.with_ymd_and_hms(2035, 7, 1, 12, 0, 0).unwrap());
        let mut game = Game::new(clock, manager_for("e-0"), vec![], vec![], vec![], vec![]);
        let teams: Vec<String> = (0..8).map(|i| format!("e-{i}")).collect();
        let start = Utc.with_ymd_and_hms(2035, 9, 9, 0, 0, 0).unwrap();
        game.competitions.push(crate::schedule::generate_league(
            "Europe",
            2035,
            &teams,
            start.into(),
        ));
        let ids = |game: &Game| -> std::collections::BTreeSet<String> {
            game.competitions
                .iter()
                .flat_map(|c| &c.fixtures)
                .filter(|f| f.competition != FixtureCompetition::Friendly)
                .map(|f| f.id.clone())
                .collect()
        };
        let before = ids(&game);
        assert!(!before.is_empty());
        let blackout =
            crate::national_team::international_blackout_around(&game, game.clock.today());
        place_club_calendar(&mut game, &blackout, &Default::default());
        assert_eq!(
            ids(&game),
            before,
            "creation settlement must not lose competitive fixtures"
        );
    }

    /// Given a division with preseason friendlies appended, one of which falls on a blackout date,
    /// When the club calendar is placed,
    /// Then that friendly is settled like everything else: it is dropped, and the others stay.
    #[test]
    fn appended_preseason_friendlies_are_settled_off_the_blackout() {
        let clock = GameClock::new(Utc.with_ymd_and_hms(2035, 7, 1, 12, 0, 0).unwrap());
        let mut game = Game::new(clock, manager_for("e-0"), vec![], vec![], vec![], vec![]);
        let teams: Vec<String> = (0..8).map(|i| format!("e-{i}")).collect();
        let start = Utc.with_ymd_and_hms(2035, 8, 1, 0, 0, 0).unwrap();
        let mut division = crate::schedule::generate_league("Europe", 2035, &teams, start.into());
        division.region_id = Some("europe".into());
        division.scope = CompetitionScope::Domestic;
        game.competitions = vec![division];
        let blackout =
            std::collections::BTreeSet::from([chrono::NaiveDate::from_ymd_opt(2035, 7, 18)
                .unwrap()
                .into()]);

        place_club_calendar(&mut game, &blackout, &Default::default());

        let friendly_dates: std::collections::BTreeSet<&str> = game.competitions[0]
            .fixtures
            .iter()
            .filter(|f| f.competition == FixtureCompetition::Friendly)
            .map(|f| f.date.as_str())
            .collect();
        assert!(!friendly_dates.contains("2035-07-18"), "{friendly_dates:?}");
        assert!(friendly_dates.contains("2035-07-11"), "{friendly_dates:?}");
    }

    /// The default is unchanged: the same twelve clubs are one league.
    #[test]
    fn the_default_division_size_still_keeps_a_small_nation_in_one_league() {
        let teams: Vec<_> = (0..12)
            .map(|index| nation_team(&format!("eng-{index:02}"), "ENG", 1000 - index))
            .collect();
        let clock = GameClock::new(
            start_date_for_year(2032)
                .expect("a valid start year")
                .into(),
        );
        let mut game = Game::new(clock, manager_for("eng-00"), teams, vec![], vec![], vec![]);

        ensure_multi_competition_foundations(&mut game);

        let tiers = game
            .competitions
            .iter()
            .filter(|competition| {
                competition.rules.format == CompetitionFormat::LeagueTable
                    && competition.scope == CompetitionScope::Domestic
            })
            .count();
        assert_eq!(tiers, 1);
    }

    /// Given eighteen clubs and a requested division size of six, when the
    /// foundations are built, then all three divisions retain distinct names
    /// and localization keys.
    #[test]
    fn a_custom_division_size_keeps_three_distinct_tiers() {
        let teams: Vec<_> = (0..18)
            .map(|index| nation_team(&format!("eng-{index:02}"), "ENG", 1000 - index))
            .collect();
        let clock = GameClock::new(
            start_date_for_year(2032)
                .expect("a valid start year")
                .into(),
        );
        let mut game = Game::new(clock, manager_for("eng-00"), teams, vec![], vec![], vec![]);

        ensure_multi_competition_foundations_with(&mut game, 6);

        let tiers: Vec<_> = game
            .competitions
            .iter()
            .filter(|competition| {
                competition.rules.format == CompetitionFormat::LeagueTable
                    && competition.scope == CompetitionScope::Domestic
            })
            .collect();
        assert_eq!(
            tiers.len(),
            3,
            "a requested three-tier pyramid must be kept"
        );
        for tier in &tiers {
            assert_eq!(
                tier.participant_ids.len(),
                6,
                "{} is the wrong size",
                tier.id
            );
        }

        let names: std::collections::BTreeSet<_> =
            tiers.iter().map(|tier| tier.name.as_str()).collect();
        assert_eq!(
            names.len(),
            3,
            "three divisions must not share a name: {names:?}"
        );
        let keys: std::collections::BTreeSet<_> = tiers
            .iter()
            .map(|tier| tier.name_key.as_deref().expect("generated league key"))
            .collect();
        assert_eq!(
            keys.len(),
            3,
            "three divisions must not share a translation key: {keys:?}"
        );
    }
}
