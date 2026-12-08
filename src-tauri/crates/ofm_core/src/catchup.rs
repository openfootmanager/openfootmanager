//! Mid-season catch-up simulation.
//!
//! When a game starts and a competition's season began before the game's
//! anchor date (July 1), this module fills in the missing matchdays with
//! quick scoreline-only results so the player joins a living, in-progress
//! season rather than a blank table.

use crate::board_judgement::BoardSteps;
use crate::game::Game;
use crate::turn::matchday_lookups::MatchdayLookups;
use chrono::{DateTime, NaiveDate, Utc};
use domain::league::{CompetitionType, ExpectedPoints, FixtureStatus, League, MatchResult};
use domain::player::{Player, Position};
use rand::Rng;
use std::collections::{HashMap, HashSet};

const CATCHUP_XI: usize = 11;

/// The strength of a club that can field nobody.
const NEUTRAL_STRENGTH: f64 = 50.0;

/// [`club_strengths`] of one club, for tests that rate a club alone.
#[cfg(test)]
pub(crate) fn club_strength(game: &Game, club_id: &str, lookups: Option<&MatchdayLookups>) -> f64 {
    let squad = crate::match_day_eligibility::club_players(&game.players, club_id);
    squad_strength(game, club_id, &squad, lookups)
}

/// The strength a scoreline is simulated from: the side a club would field today, rated as it would
/// play, tired legs included. Every scoreline settled without the match engine reads it (the
/// dormant tier, a stranded fixture, the catch-up of a season a career joins under way).
///
/// It is simulation, not a judgement of the club: the board, the upset headlines and the season
/// preview read Club OVR (`club_rating`), which ignores condition and the user's lineup. Scorelines
/// keep the fielded side (maintainer ruling D-1, 2 Dec 2026: "fix, not overhaul").
///
/// The eleven is the one `turn::squad::match_day_selection` picks, the same pick kick-off makes:
/// the user's saved XI with any gap filled, an AI club's own selection. Each player is rated in the
/// slot he would play, out-of-position penalty included
/// (`player_rating::effective_rating_for_assignment`). A club that can field nobody is a neutral 50.
///
/// The one exception is the catch-up of a season already under way while a world is still being
/// built ([`simulate_past_fixtures`]): there is no game yet to pick a side in, so each club is
/// rated on its best eleven by OVR ([`best_eleven_strength`]).
///
/// Asked for each of `club_ids` at once, with the world's matchday lookups found once and its
/// players grouped by club once, not scanned again for every club (the dormant tier asks for every
/// club playing that day). A club named twice is rated once, and no club at all costs nothing: a
/// save load asks with an empty list when nothing is stranded.
pub(crate) fn club_strengths<'a>(
    game: &Game,
    club_ids: impl IntoIterator<Item = &'a str>,
) -> HashMap<String, f64> {
    let squads = crate::match_day_eligibility::players_by_club(&game.players);
    club_strengths_among(game, club_ids, &squads)
}

/// [`club_strengths`] from `squads`, every club's players as
/// `match_day_eligibility::players_by_club` groups them, for a caller that has grouped them
/// already.
pub(crate) fn club_strengths_among<'a>(
    game: &Game,
    club_ids: impl IntoIterator<Item = &'a str>,
    squads: &HashMap<&str, Vec<&Player>>,
) -> HashMap<String, f64> {
    let mut clubs: Vec<&str> = club_ids.into_iter().collect();
    clubs.sort_unstable();
    clubs.dedup();
    if clubs.is_empty() {
        return HashMap::new();
    }
    let lookups = MatchdayLookups::of(game);
    clubs
        .into_iter()
        .map(|club_id| {
            let squad = squads.get(club_id).map_or(&[][..], Vec::as_slice);
            (
                club_id.to_string(),
                squad_strength(game, club_id, squad, Some(&lookups)),
            )
        })
        .collect()
}

/// [`club_strengths`] of club `club_id`, whose players are `squad` (in the order of
/// `game.players`, as `match_day_eligibility` finds them).
fn squad_strength(
    game: &Game,
    club_id: &str,
    squad: &[&Player],
    lookups: Option<&MatchdayLookups>,
) -> f64 {
    let selection = crate::turn::squad::match_day_selection(game, club_id, squad, lookups);
    eleven_strength(&selection.slots, &selection.eleven)
}

/// `club_id`'s strength in `strengths` (as [`club_strengths`] finds them); neutral for a club
/// missing from it.
pub(crate) fn strength_in(strengths: &HashMap<String, f64>, club_id: &str) -> f64 {
    strengths.get(club_id).copied().unwrap_or(NEUTRAL_STRENGTH)
}

/// The mean rating of `eleven`, entry `i` in slot `i` of `slots` (the club's own, a moved slot as
/// the manager moved it); neutral for an empty one.
fn eleven_strength(slots: &[Position], eleven: &[&Player]) -> f64 {
    crate::club_rating::mean_slot_rating(
        slots,
        eleven,
        crate::player_rating::effective_rating_for_assignment,
    )
    .unwrap_or(NEUTRAL_STRENGTH)
}

/// Average OVR of the best eleven among club `club_id`'s eligible players; neutral when it has
/// none. Only the catch-up of a world still being built reads it ([`club_strengths`] says why).
fn best_eleven_strength(players: &[Player], club_id: &str) -> f64 {
    let club = crate::match_day_eligibility::club_players(players, club_id);
    let mut ovrs: Vec<u8> = crate::match_day_eligibility::eligible_among(&club)
        .into_iter()
        .map(|p| p.ovr)
        .collect();
    if ovrs.is_empty() {
        return NEUTRAL_STRENGTH;
    }
    ovrs.sort_unstable_by(|a, b| b.cmp(a));
    let count = ovrs.len().min(CATCHUP_XI);
    let total: u32 = ovrs.iter().take(count).map(|&o| u32::from(o)).sum();
    total as f64 / count as f64
}

/// Settle one fixture of `competition` by scoreline alone: a score drawn from
/// the two clubs' strength, a shootout if a knockout tie is level, and the
/// result applied to the fixture, the table and any bracket. How the dormant
/// tier plays every fixture, and how an active one is settled when a side
/// cannot be fielded at all.
/// Each club's strength is read from `strength_of` (by [`club_strengths`], found once for
/// every fixture the caller settles). `expected_points` is what each side was expected to take at
/// kick-off, kept on the result; how each board it is judged for moves is returned, for the
/// caller to apply (`None` when the fixture was not there to settle).
pub(crate) fn resolve_fixture_with_strengths(
    competition: &mut League,
    fixture_index: usize,
    strength_of: impl Fn(&str) -> f64,
    expected_points: Option<ExpectedPoints>,
    rng: &mut impl rand::Rng,
) -> Option<BoardSteps> {
    let fixture = competition.fixtures.get(fixture_index)?;
    let (fixture_id, home_team_id, away_team_id) = (
        fixture.id.clone(),
        fixture.home_team_id.clone(),
        fixture.away_team_id.clone(),
    );
    let home_strength = strength_of(&home_team_id);
    let away_strength = strength_of(&away_team_id);
    let (home_goals, away_goals) =
        crate::national_team::simulate_scoreline(home_strength, away_strength, rng);
    // Level knockout ties are settled by a simulated shootout so the bracket
    // advances with a real winner instead of defaulting to home.
    let penalties = (home_goals == away_goals && competition.is_knockout_fixture(&fixture_id))
        .then(|| crate::national_team::simulate_shootout(home_strength, away_strength, rng));
    crate::settlement::settle_fixture(
        competition,
        fixture_index,
        (&home_team_id, &away_team_id),
        scoreline_result((home_goals, away_goals), penalties, expected_points),
    )
}

/// A result settled by scoreline alone: no scorers and no report. `penalties` carries a simulated
/// shootout score for a level knockout tie, so the round advances with a real winner instead of
/// defaulting to home.
fn scoreline_result(
    (home_goals, away_goals): (u8, u8),
    penalties: Option<(u8, u8)>,
    expected_points: Option<ExpectedPoints>,
) -> MatchResult {
    MatchResult {
        home_goals,
        away_goals,
        home_scorers: Vec::new(),
        away_scorers: Vec::new(),
        report: None,
        home_penalties: penalties.map(|(home, _)| home),
        away_penalties: penalties.map(|(_, away)| away),
        expected_points,
    }
}

/// Simulate all fixtures in `competition` whose date is before `cutoff`,
/// filling in random scorelines and updating standings. Called once at
/// new-game creation for leagues that started before the game's anchor date.
///
/// Resolving a knockout round *seeds the next one* — dated later, but often still before `cutoff` —
/// so this plays again until a pass finds nothing due, and a bracket that ended before the career
/// began finishes with a champion. [`MAX_REPAIR_PASSES`] is only a backstop.
///
/// Returns how many fixtures it resolved in all.
///
/// This form is for a world still being built, with no game to pick a side in: each club is rated
/// on its best eleven ([`club_strengths`] says why). A career's catch-up uses
/// [`simulate_past_fixtures_with`] and the clubs' [`club_strengths`].
pub fn simulate_past_fixtures(
    competition: &mut League,
    players: &[Player],
    cutoff: DateTime<Utc>,
    rng: &mut impl Rng,
) -> usize {
    let strengths: HashMap<String, f64> = competition
        .participant_ids
        .iter()
        .map(|id| (id.clone(), best_eleven_strength(players, id)))
        .collect();
    simulate_past_fixtures_with(competition, &strengths, cutoff, rng)
}

/// [`simulate_past_fixtures`] with each club's strength read from `strengths`, a club missing
/// from it rated neutral.
pub(crate) fn simulate_past_fixtures_with(
    competition: &mut League,
    strengths: &HashMap<String, f64>,
    cutoff: DateTime<Utc>,
    rng: &mut impl Rng,
) -> usize {
    // A catch-up records no expectation, so no board moves.
    settle_past_fixtures(competition, strengths, cutoff, rng, |_| None).0
}

/// [`simulate_past_fixtures_with`], each result keeping what `expected_at_kick_off` says its sides
/// were expected to take (by the fixture's id). Returns how many fixtures it resolved, and how the
/// boards their results are judged for move, for the caller to apply.
fn settle_past_fixtures(
    competition: &mut League,
    strengths: &HashMap<String, f64>,
    cutoff: DateTime<Utc>,
    rng: &mut impl Rng,
    expected_at_kick_off: impl Fn(&str) -> Option<ExpectedPoints>,
) -> (usize, BoardSteps) {
    let mut board_steps = BoardSteps::default();
    let Some(on_or_before) = yesterday(cutoff.date_naive()) else {
        return (0, board_steps);
    };

    let mut resolved = 0;
    for _ in 0..MAX_REPAIR_PASSES {
        let due: Vec<usize> = competition
            .fixtures
            .iter()
            .enumerate()
            .filter(|(_, fixture)| crate::matchday::is_stranded(fixture, on_or_before))
            .map(|(i, _)| i)
            .collect();
        if due.is_empty() {
            break;
        }
        resolved += due.len();
        for idx in due {
            let expected = expected_at_kick_off(&competition.fixtures[idx].id);
            if let Some(steps) = resolve_fixture_with_strengths(
                competition,
                idx,
                |team_id| strength_in(strengths, team_id),
                expected,
                rng,
            ) {
                board_steps.extend(steps);
            }
        }
    }

    (resolved, board_steps)
}

/// Resolve fixtures left `Scheduled` with a date that has already passed.
///
/// Called on every save load. Distinct from [`simulate_past_fixtures`], which runs once at career
/// creation to fill in a season that began before the game's anchor date — this is a repair for
/// fixtures that *should* have been played during the career and were not.
///
/// It exists because #608 skipped whole days: on any day the player watched their own match, every
/// other competition's fixtures due that day were never simulated. Nothing picks them up afterwards,
/// because every "due today" check matches on `date == today` — so the table stays permanently
/// short, a knockout bracket stalls with no winner, and `is_season_complete` does not even notice,
/// since it only asks about fixtures still to come.
///
/// Deliberately unconditional rather than gated on a save-format version. This is a data-integrity
/// invariant — no fixture stays `Scheduled` in the past — not a one-time migration, so it also heals
/// any future regression of the same class. It is idempotent: once repaired there is nothing to
/// find, and the count it returns is zero, so a load does not keep rewriting the save.
///
/// `InProgress` is left alone: a save taken mid-match may have a resumable session, and resolving it
/// by scoreline would discard it.
///
/// A stranded knockout round seeds the next one, so the repair iterates. The cap is a backstop
/// against a fixture that cannot be resolved at all — the loop normally ends because a pass moved
/// nothing. Sixty-four rounds is past any real bracket (a 64-team cup is six).
const MAX_REPAIR_PASSES: usize = 64;

/// The last day that counts as "already passed", or none when no earlier day exists.
fn yesterday(today: NaiveDate) -> Option<NaiveDate> {
    today.pred_opt()
}

/// National-team football, which the club match engine never simulates — the same test
/// `turn::competition_indices_due_today` applies when it decides what a day's club sweep may touch.
fn is_national_team_competition(competition: &League) -> bool {
    competition.kind == CompetitionType::InternationalNation
}

fn stranded_in(competition: &League, today: NaiveDate) -> usize {
    let Some(on_or_before) = yesterday(today) else {
        return 0;
    };
    competition
        .fixtures
        .iter()
        .filter(|fixture| crate::matchday::is_stranded(fixture, on_or_before))
        .count()
}

/// Every fixture the repair is responsible for: the competitions, **and** the window fixtures that
/// live on `game.national_teams` rather than in `competitions` at all. Leaving the latter out of the
/// count is how they stayed stranded — the early return saw nothing to do.
fn count_stranded(game: &Game, today: NaiveDate) -> usize {
    yesterday(today).map_or(0, |on_or_before| {
        crate::matchday::stranded_fixtures(game, on_or_before).len()
    })
}

/// The past dates on which a national-team fixture is still `Scheduled`, oldest first.
///
/// The national-team processors select by `date == today`, so replaying them means handing each
/// stranded date back in turn. Oldest first because a group stage decides who is in the knockout
/// round that follows it.
fn stranded_international_dates(game: &Game, today: NaiveDate) -> Vec<String> {
    let Some(on_or_before) = yesterday(today) else {
        return Vec::new();
    };
    let mut dates: Vec<String> = game
        .competitions
        .iter()
        .filter(|competition| is_national_team_competition(competition))
        .flat_map(|competition| competition.fixtures.iter())
        .chain(
            game.national_teams
                .iter()
                .flat_map(|team| team.fixtures.iter()),
        )
        .filter(|fixture| crate::matchday::is_stranded(fixture, on_or_before))
        .map(|fixture| fixture.date.clone())
        .collect();
    dates.sort();
    dates.dedup();
    dates
}

/// What each side of every stranded league fixture is expected to take, keyed by competition and
/// fixture id: frozen now, which is when it kicks off, from the clubs as they can line up today and
/// the scoreline model that settles it. A side that cannot field eleven, or a manager whose stint
/// began after the fixture's date, has none.
fn stranded_expectations(
    game: &Game,
    today: NaiveDate,
) -> HashMap<(String, String), ExpectedPoints> {
    let Some(on_or_before) = yesterday(today) else {
        return HashMap::new();
    };
    let stranded: Vec<(&League, &domain::league::Fixture)> = game
        .competitions
        .iter()
        .filter(|competition| !is_national_team_competition(competition))
        .flat_map(|competition| {
            competition
                .fixtures
                .iter()
                .filter(|fixture| {
                    fixture.counts_for_league_standings()
                        && crate::matchday::is_stranded(fixture, on_or_before)
                })
                .map(move |fixture| (competition, fixture))
        })
        .collect();
    if stranded.is_empty() {
        return HashMap::new();
    }
    let squads = crate::match_day_eligibility::players_by_club(&game.players);
    let squad = |club: &str| squads.get(club).map_or(&[][..], Vec::as_slice);
    stranded
        .into_iter()
        .filter_map(|(competition, fixture)| {
            let points = crate::board_judgement::expected_for_fixture_settled_by(
                game,
                competition,
                fixture,
                (squad(&fixture.home_team_id), squad(&fixture.away_team_id)),
                domain::board::Settlement::Scoreline,
            )?;
            Some(((competition.id.clone(), fixture.id.clone()), points))
        })
        .collect()
}

/// One repair pass. Returns how many fixtures it resolved; zero means nothing moved.
fn repair_one_pass(game: &mut Game, today: NaiveDate, pass: usize) -> usize {
    let mut resolved = 0;
    let before = scheduled_national_dates(game);

    // Club football: a scoreline sweep per competition, skipping the ones with nothing stranded so
    // an ordinary load does not pay to rank every squad in the world.
    //
    // The strengths are found first, from the whole game, and the competitions then taken out to
    // be mutated.
    let strengths = club_strengths(
        game,
        game.competitions
            .iter()
            .filter(|competition| stranded_in(competition, today) > 0)
            .flat_map(|competition| competition.participant_ids.iter().map(String::as_str)),
    );
    // Each stranded league fixture is judged as any other is, against what its sides were expected
    // to take, frozen before the competitions are taken out to be settled.
    let expected = stranded_expectations(game, today);
    let mut board_steps = BoardSteps::default();
    let mut competitions = std::mem::take(&mut game.competitions);
    for competition in competitions.iter_mut().filter(|competition| {
        !is_national_team_competition(competition) && stranded_in(competition, today) > 0
    }) {
        // This competition's own stream for this pass: a second pass over the same competition
        // is a second roll, not the first one again.
        let mut rng = crate::seed::rng_for_seed(
            game.seed,
            &format!("catchup/{}/pass{pass}", competition.id),
            &today.to_string(),
        );
        let competition_id = competition.id.clone();
        let (settled, steps) = settle_past_fixtures(
            competition,
            &strengths,
            game.clock.current_date,
            &mut rng,
            |fixture_id| {
                expected
                    .get(&(competition_id.clone(), fixture_id.to_string()))
                    .cloned()
            },
        );
        resolved += settled;
        board_steps.extend(steps);
    }
    game.competitions = competitions;
    board_steps.apply(game);

    // National-team football, replayed date by date through the code that owns it. A nation has no
    // club players, so `club_strength` reads 50.0 for every side — routing a stranded World Cup tie
    // or a window friendly through the club sweep makes it a coin flip between two nobodies. These
    // processors use the called-up squads, apply carry-back to the club players who travelled, and
    // move the world ranking, exactly as they would have on the day.
    //
    // Replaying a past date also produces the news that date would have produced, a crowned
    // champion included. That is correct — the player learns what happened — but it does mean a load
    // can deliver months-old international news.
    for date in stranded_international_dates(game, today) {
        resolved += crate::national_team::process_national_team_fixtures_due(game, &date);
        resolved += crate::national_tournament::process_fixtures_due(game, &date);
    }

    // Moving the only stranded match into the future is also a persistent repair, even though
    // it must not be simulated yet. Count it once; matches played in this pass are counted above.
    resolved += scheduled_national_dates(game)
        .into_iter()
        .filter(|(id, date)| before.get(id).is_some_and(|original| original != date))
        .count();

    resolved
}

fn scheduled_national_dates(game: &Game) -> HashMap<(String, String), String> {
    game.competitions
        .iter()
        .filter(|c| is_national_team_competition(c))
        .flat_map(|c| &c.fixtures)
        .chain(game.national_teams.iter().flat_map(|n| &n.fixtures))
        .filter(|f| f.status == FixtureStatus::Scheduled)
        .map(|f| ((f.competition_id.clone(), f.id.clone()), f.date.clone()))
        .collect()
}

/// Returns how many fixtures were repaired, for the caller to log and to decide whether to resave.
pub fn repair_stranded_fixtures(game: &mut Game) -> usize {
    let today = game.clock.current_date.date_naive();

    // Cheap enough to run on every load: it reads fixture status and date, nothing else. Worth
    // keeping as a guard because a pass is not cheap — it ranks every participant's squad.
    if count_stranded(game, today) == 0 {
        return 0;
    }

    let mut repaired = HashSet::new();
    for pass in 0..MAX_REPAIR_PASSES {
        let before = fixture_states(game);
        let resolved = repair_one_pass(game, today, pass);
        for (key, state) in fixture_states(game) {
            let changed = before
                .get(&key)
                .map_or(state.0 == FixtureStatus::Completed, |old| old != &state);
            if changed {
                repaired.insert(key);
            }
        }
        if resolved == 0 {
            // Nothing moved, so nothing will. Stop instead of spinning: an unplayable fixture stays
            // as it is rather than costing the load a bounded-but-pointless sixty-four passes.
            break;
        }
    }

    if !repaired.is_empty() {
        // The repair rewrote `competitions`, and `game.league` is a *mirror* of the user's — the one
        // the home dashboard reads for the next match and the league table. Left un-synced it shows
        // the player a fixture that has just been played as still to come, above a table that
        // predates it. `read_game` syncs the mirror before this runs, which is exactly why it has to
        // be synced again after.
        //
        // Guarded on `repaired > 0` because syncing is not free (it clones a competition) and a load
        // that found nothing stranded has not moved anything for the mirror to fall behind.
        game.sync_legacy_league();
    }

    repaired.len()
}

// A postponed match played on a later pass is still one repaired fixture, not two repairs.
fn fixture_states(game: &Game) -> HashMap<(String, String), (FixtureStatus, String)> {
    game.competitions
        .iter()
        .flat_map(|c| &c.fixtures)
        .chain(game.national_teams.iter().flat_map(|n| &n.fixtures))
        .map(|f| {
            (
                (f.competition_id.clone(), f.id.clone()),
                (f.status.clone(), f.date.clone()),
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::scoreline_result;
    use domain::league::{
        CompetitionFormat, CompetitionRules, Fixture, FixtureCompetition, FixtureStatus,
        KnockoutRoundState, League, MatchResult,
    };

    /// Settles the cup's first tie, "home" against "away", as `result`.
    fn settle_fixture_for_test(cup: &mut League, result: MatchResult) {
        let _ = crate::settlement::settle_fixture(cup, 0, ("home", "away"), result);
    }

    fn make_knockout_cup() -> League {
        League {
            id: "cup".to_string(),
            name: "Cup".to_string(),
            season: 2030,
            rules: CompetitionRules {
                format: CompetitionFormat::Knockout,
                ..CompetitionRules::default()
            },
            fixtures: vec![Fixture {
                postponement: None,
                id: "fix-1".to_string(),
                competition_id: "cup".to_string(),
                matchday: 1,
                date: "2030-08-10".to_string(),
                home_team_id: "home".to_string(),
                away_team_id: "away".to_string(),
                competition: FixtureCompetition::Cup,
                status: FixtureStatus::Scheduled,
                result: None,
            }],
            knockout_rounds: vec![KnockoutRoundState {
                id: "round-1".to_string(),
                name: "Final".to_string(),
                fixture_ids: vec!["fix-1".to_string()],
                bye_team_ids: Vec::new(),
                completed: false,
            }],
            ..League::default()
        }
    }

    // Regression: level knockout results used to persist with no shootout
    // score, so the away side could never advance from a simulated draw.
    #[test]
    fn simulated_shootout_score_persists_and_decides_the_tie() {
        let mut cup = make_knockout_cup();
        settle_fixture_for_test(&mut cup, scoreline_result((1, 1), Some((3, 4)), None));

        let result = cup.fixtures[0].result.as_ref().unwrap();
        assert_eq!(result.home_penalties, Some(3));
        assert_eq!(result.away_penalties, Some(4));
        assert!(!result.advancing_is_home());
        assert!(cup.knockout_rounds[0].completed);
    }

    #[test]
    fn decisive_result_carries_no_shootout() {
        let mut cup = make_knockout_cup();
        settle_fixture_for_test(&mut cup, scoreline_result((2, 0), None, None));

        let result = cup.fixtures[0].result.as_ref().unwrap();
        assert_eq!(result.home_penalties, None);
        assert_eq!(result.away_penalties, None);
        assert!(result.advancing_is_home());
    }
    // ---------------------------------------------------------------------
    // Repairing fixtures that were stranded in the past (#608's aftermath).
    // ---------------------------------------------------------------------

    use crate::clock::GameClock;
    use crate::game::Game;
    use chrono::{TimeZone, Utc};
    use domain::league::StandingEntry;
    use domain::manager::Manager;

    fn game_on(date: &str) -> Game {
        let parts: Vec<u32> = date.split('-').map(|p| p.parse().unwrap()).collect();
        let clock = GameClock::new(
            Utc.with_ymd_and_hms(parts[0] as i32, parts[1], parts[2], 12, 0, 0)
                .unwrap(),
        );
        let manager = Manager::new(
            "mgr".to_string(),
            "Test".to_string(),
            "Manager".to_string(),
            "1980-01-01".to_string(),
            "England".to_string(),
        );
        Game::new(clock, manager, vec![], vec![], vec![], vec![])
    }

    fn league_with_fixture_on(date: &str) -> League {
        let mut league = League::new(
            "league1".to_string(),
            "Test League".to_string(),
            1,
            &["home".to_string(), "away".to_string()],
        );
        league.standings = vec![
            StandingEntry::new("home".to_string()),
            StandingEntry::new("away".to_string()),
        ];
        league.fixtures = vec![Fixture {
            postponement: None,
            id: "fix-1".to_string(),
            competition_id: "league1".to_string(),
            matchday: 1,
            date: date.to_string(),
            home_team_id: "home".to_string(),
            away_team_id: "away".to_string(),
            competition: FixtureCompetition::League,
            status: FixtureStatus::Scheduled,
            result: None,
        }];
        league
    }

    /// Given past, cutoff-day, future, unreadable and non-Scheduled fixtures,
    /// When catchup uses its exclusive cutoff during career creation or repair,
    /// Then only the past Scheduled fixture is settled and the others remain unchanged.
    #[test]
    fn catchup_keeps_the_stranded_rule_cutoff_exclusive() {
        use rand::SeedableRng;

        let mut league = league_with_fixture_on("2030-08-31");
        let template = league.fixtures[0].clone();
        league.fixtures = [
            ("past", "2030-08-31", FixtureStatus::Scheduled),
            ("cutoff", "2030-09-01", FixtureStatus::Scheduled),
            ("future", "2030-09-02", FixtureStatus::Scheduled),
            ("unreadable", "someday", FixtureStatus::Scheduled),
            ("in-progress", "2030-08-31", FixtureStatus::InProgress),
            ("completed", "2030-08-31", FixtureStatus::Completed),
        ]
        .into_iter()
        .map(|(id, date, status)| Fixture {
            id: id.to_string(),
            date: date.to_string(),
            status,
            ..template.clone()
        })
        .collect();
        let untouched = serde_json::to_value(&league.fixtures[1..]).unwrap();
        let cutoff = game_on("2030-09-01").clock.current_date;
        let mut rng = rand::rngs::StdRng::seed_from_u64(715);

        assert_eq!(
            super::simulate_past_fixtures(&mut league, &[], cutoff, &mut rng),
            1
        );
        assert_eq!(league.fixtures[0].status, FixtureStatus::Completed);
        assert!(league.fixtures[0].result.is_some());
        assert!(league.standings.iter().all(|entry| entry.played == 1));
        assert_eq!(
            serde_json::to_value(&league.fixtures[1..]).unwrap(),
            untouched
        );
    }

    /// Given a Scheduled fixture on the earliest representable date,
    /// When catchup uses that day as its exclusive cutoff,
    /// Then it resolves nothing because no earlier day exists.
    #[test]
    fn catchup_has_no_stranded_fixture_before_the_minimum_date() {
        use rand::SeedableRng;

        let date = chrono::NaiveDate::MIN;
        let mut league = league_with_fixture_on(&date.to_string());
        assert_eq!(
            chrono::NaiveDate::parse_from_str(&league.fixtures[0].date, "%Y-%m-%d").unwrap(),
            date
        );
        let cutoff = date.and_hms_opt(0, 0, 0).unwrap().and_utc();
        let mut rng = rand::rngs::StdRng::seed_from_u64(715);

        assert_eq!(
            super::simulate_past_fixtures(&mut league, &[], cutoff, &mut rng),
            0
        );
        assert_eq!(league.fixtures[0].status, FixtureStatus::Scheduled);
        assert!(league.fixtures[0].result.is_none());
    }

    fn scorelines_after_repairing_twenty_stranded_fixtures(seed: u64) -> Vec<String> {
        let mut game = game_on("2030-09-01");
        game.seed = seed;
        let mut league = league_with_fixture_on("2030-08-10");
        let template = league.fixtures[0].clone();
        league.fixtures = (1..=20)
            .map(|n| Fixture {
                id: format!("fix-{n}"),
                matchday: n,
                date: format!("2030-08-{:02}", n),
                ..template.clone()
            })
            .collect();
        game.competitions = vec![league];

        super::repair_stranded_fixtures(&mut game);

        game.competitions[0]
            .fixtures
            .iter()
            .map(|fixture| {
                let result = fixture.result.as_ref().expect("every fixture was repaired");
                format!("{}-{}", result.home_goals, result.away_goals)
            })
            .collect()
    }

    /// Given a save with twenty stranded fixtures,
    /// When they are repaired twice from the same seed,
    /// Then each is settled with the same score both times — a save reloaded twice must not
    ///      rewrite its own past differently.
    #[test]
    fn stranded_fixtures_are_settled_the_same_way_from_the_same_seed() {
        for seed in 0..10 {
            assert_eq!(
                scorelines_after_repairing_twenty_stranded_fixtures(seed),
                scorelines_after_repairing_twenty_stranded_fixtures(seed),
                "seed {seed}"
            );
        }
    }

    /// Given two games that differ only in their seed,
    /// When the same stranded fixtures are repaired in each,
    /// Then they are not settled alike — a competition caught up to a day is not one fixed
    ///      set of results for every world that ever has it.
    #[test]
    fn the_seed_decides_how_stranded_fixtures_end() {
        let runs: std::collections::BTreeSet<Vec<String>> = (0..10)
            .map(scorelines_after_repairing_twenty_stranded_fixtures)
            .collect();

        assert!(runs.len() > 1, "ten seeds all settled the fixtures alike");
    }

    /// The control: the repair is drawing, not stamping one score on everything.
    #[test]
    fn repaired_fixtures_do_not_all_end_alike() {
        let scores: std::collections::BTreeSet<String> =
            scorelines_after_repairing_twenty_stranded_fixtures(1)
                .into_iter()
                .collect();

        assert!(scores.len() > 1);
    }

    #[test]
    fn repairs_a_fixture_left_scheduled_in_the_past() {
        // #608 left fixtures `Scheduled` with a date that had passed. Nothing can pick them up
        // again — every due-today check matches on `date == today` — so the table is permanently
        // short and a knockout bracket permanently stalled.
        let mut game = game_on("2030-09-01");
        game.competitions = vec![league_with_fixture_on("2030-08-10")];

        let repaired = super::repair_stranded_fixtures(&mut game);

        assert_eq!(repaired, 1, "the stranded fixture is counted");
        assert_eq!(
            game.competitions[0].fixtures[0].status,
            FixtureStatus::Completed
        );
        assert!(game.competitions[0].fixtures[0].result.is_some());
        assert!(
            game.competitions[0]
                .standings
                .iter()
                .all(|entry| entry.played == 1),
            "the table records the match that was missing from it"
        );
    }

    /// **Given** a save whose user league has a fixture stranded in the past, and whose legacy
    /// mirror holds the pre-repair copy of it, **when** the fixtures are repaired, **then** the
    /// mirror shows the repaired fixture too.
    ///
    /// `game.league` is a mirror of the user's competition and the home dashboard reads it for the
    /// next match and the league position. The repair rewrites `competitions`; `read_game` syncs the
    /// mirror *before* that happens, so without a sync afterwards the dashboard shows a fixture that
    /// has just been played as still to come, above a table that predates it.
    #[test]
    fn repairing_competitions_keeps_the_legacy_mirror_in_step() {
        let mut game = game_on("2030-09-01");
        let mut manager = Manager::new(
            "mgr".to_string(),
            "Test".to_string(),
            "Manager".to_string(),
            "1980-01-01".to_string(),
            "England".to_string(),
        );
        manager.hire("home".to_string());
        game.manager = manager;

        let stranded = league_with_fixture_on("2030-08-10");
        game.competitions = vec![stranded.clone()];
        // As `read_game` leaves it: a mirror of the competition, synced before the repair runs.
        game.league = Some(stranded);

        assert_eq!(super::repair_stranded_fixtures(&mut game), 1);

        let mirror = game.league.as_ref().expect("the mirror is still there");
        assert_eq!(
            mirror.fixtures[0].status,
            FixtureStatus::Completed,
            "the dashboard reads the mirror, so it must show the repaired fixture"
        );
        assert!(
            mirror.standings.iter().all(|entry| entry.played == 1),
            "and the table behind it, not the one from before the repair"
        );
    }

    #[test]
    fn leaves_today_and_the_future_alone() {
        // The repair must not eat the season. Only a date that has *passed* is unreachable; today's
        // fixtures are about to be played by the day's own code, and later ones are not due yet.
        let mut game = game_on("2030-09-01");
        game.competitions = vec![
            league_with_fixture_on("2030-09-01"),
            league_with_fixture_on("2030-09-08"),
        ];

        let repaired = super::repair_stranded_fixtures(&mut game);

        assert_eq!(repaired, 0, "nothing was stranded");
        for competition in &game.competitions {
            assert_eq!(
                competition.fixtures[0].status,
                FixtureStatus::Scheduled,
                "a fixture due today or later is not the repair's business"
            );
        }
    }

    #[test]
    fn is_idempotent_so_every_load_does_not_re_resave() {
        // It runs on every load, not behind a save-format gate, so the second run has to be a
        // no-op — otherwise every load reports a change and rewrites the save.
        let mut game = game_on("2030-09-01");
        game.competitions = vec![league_with_fixture_on("2030-08-10")];

        assert_eq!(super::repair_stranded_fixtures(&mut game), 1);
        let after_first = game.competitions[0].fixtures[0]
            .result
            .as_ref()
            .map(|result| (result.home_goals, result.away_goals));

        assert_eq!(
            super::repair_stranded_fixtures(&mut game),
            0,
            "a second load finds nothing left to repair"
        );
        assert_eq!(
            game.competitions[0].fixtures[0]
                .result
                .as_ref()
                .map(|result| (result.home_goals, result.away_goals)),
            after_first,
            "and does not re-roll the result it already recorded"
        );
    }

    #[test]
    fn leaves_an_in_progress_fixture_alone() {
        // A save taken mid-match has an `InProgress` fixture whose live session may be resumable.
        // Resolving it by scoreline would throw that away.
        let mut game = game_on("2030-09-01");
        let mut league = league_with_fixture_on("2030-08-10");
        league.fixtures[0].status = FixtureStatus::InProgress;
        game.competitions = vec![league];

        assert_eq!(super::repair_stranded_fixtures(&mut game), 0);
        assert_eq!(
            game.competitions[0].fixtures[0].status,
            FixtureStatus::InProgress
        );
    }

    // -----------------------------------------------------------------------
    // A bracket cascades: repairing one round seeds the next, also in the past.
    // -----------------------------------------------------------------------

    fn eight_team_cup_starting_on(date: &str) -> League {
        let clubs: Vec<String> = (1..=8).map(|number| format!("club{number}")).collect();
        let mut cup = League::new("cup".to_string(), "National Cup".to_string(), 2030, &clubs);
        cup.rules.format = CompetitionFormat::Knockout;
        for (index, pair) in clubs.chunks(2).enumerate() {
            cup.fixtures.push(Fixture {
                postponement: None,
                id: format!("r1-{index}"),
                competition_id: "cup".to_string(),
                matchday: 1,
                date: date.to_string(),
                home_team_id: pair[0].clone(),
                away_team_id: pair[1].clone(),
                competition: FixtureCompetition::Cup,
                status: FixtureStatus::Scheduled,
                result: None,
            });
        }
        cup.knockout_rounds = vec![KnockoutRoundState {
            id: "round-1".to_string(),
            name: "Quarter-finals".to_string(),
            fixture_ids: cup.fixtures.iter().map(|f| f.id.clone()).collect(),
            bye_team_ids: Vec::new(),
            completed: false,
        }];
        cup
    }

    #[test]
    fn repairs_a_whole_stranded_bracket_and_not_just_its_first_round() {
        // Resolving a knockout round *seeds the next one* — dated later by the round gap, but for a
        // bracket deep in the past still before today. `simulate_past_fixtures` builds its due list
        // once, before playing any of it, so one sweep advances the bracket by exactly one round.
        //
        // An eight-team cup therefore repaired 4 fixtures on one load, 2 on the next and 1 on the
        // one after: three loads to reach a champion, and a bracket that stalls for good if the
        // player never loads again. The invariant is per load, so the repair iterates.
        let mut game = game_on("2030-12-01");
        game.competitions = vec![eight_team_cup_starting_on("2030-08-10")];

        let repaired = super::repair_stranded_fixtures(&mut game);

        let cup = &game.competitions[0];
        assert_eq!(
            repaired,
            7,
            "four quarter-finals, two semi-finals and a final, in one call: {:?}",
            cup.fixtures
                .iter()
                .map(|fixture| (fixture.id.as_str(), &fixture.status))
                .collect::<Vec<_>>()
        );
        assert!(
            cup.fixtures
                .iter()
                .all(|fixture| fixture.status == FixtureStatus::Completed),
            "including the rounds the repair itself brought into being"
        );
        assert!(
            cup.knockout_rounds.iter().all(|round| round.completed),
            "the bracket reached a champion rather than stalling part-way"
        );
    }

    /// Given a knockout cup whose every round is dated before the career opens (#653)
    /// When new-game catch-up plays the competition once
    /// Then every round is played, including the ones earlier results seed, and the cup has a champion.
    #[test]
    fn new_game_catch_up_plays_every_round_of_a_past_cup() {
        use rand::SeedableRng;

        let mut cup = eight_team_cup_starting_on("2030-08-10");
        let cutoff = game_on("2030-12-01").clock.current_date;
        let mut rng = rand::rngs::StdRng::seed_from_u64(653);

        let played = super::simulate_past_fixtures(&mut cup, &[], cutoff, &mut rng);

        assert_eq!(
            played, 7,
            "four quarter-finals, two semi-finals and a final"
        );
        assert!(
            cup.fixtures
                .iter()
                .all(|fixture| fixture.status == FixtureStatus::Completed)
        );
        assert!(cup.knockout_rounds.iter().all(|round| round.completed));
    }

    // -----------------------------------------------------------------------
    // National-team football is not club football (the user ruling on #642).
    // -----------------------------------------------------------------------

    use crate::test_support::uniform_attributes;
    use domain::league::{CompetitionScope, CompetitionType};
    use domain::national_team::NationalTeam;
    use domain::player::{Player, Position};

    fn international_fixture(id: &str, date: &str, home: &str, away: &str) -> Fixture {
        Fixture {
            postponement: None,
            id: id.to_string(),
            competition_id: "wc-2030".to_string(),
            matchday: 1,
            date: date.to_string(),
            home_team_id: home.to_string(),
            away_team_id: away.to_string(),
            competition: FixtureCompetition::InternationalNation,
            status: FixtureStatus::Scheduled,
            result: None,
        }
    }

    /// Two national sides with real squads, and no clubs at all — which is the point. A nation has
    /// no players *on its books*, so `club_strength` falls through to its neutral 50.0 for both
    /// sides and the tie becomes a coin flip between two blanks.
    fn add_national_squad(game: &mut Game, team_id: &str, nation: &str, prefix: &str, ovr: u8) {
        let mut squad = Vec::new();
        for index in 0..11 {
            let position = if index == 0 {
                Position::Goalkeeper
            } else if index < 5 {
                Position::Defender
            } else if index < 9 {
                Position::Midfielder
            } else {
                Position::Forward
            };
            let mut player = Player::new(
                format!("{prefix}-{index}"),
                format!("{prefix} {index}"),
                format!("{prefix} {index}"),
                "1998-01-01".to_string(),
                nation.to_string(),
                position,
                uniform_attributes(60),
            );
            player.ovr = ovr;
            squad.push(player);
        }
        let mut team = NationalTeam::new(
            team_id.to_string(),
            nation.to_string(),
            nation.to_string(),
            None,
        );
        team.squad_player_ids = squad.iter().map(|player| player.id.clone()).collect();
        game.players.extend(squad);
        game.national_teams.push(team);
    }

    fn game_with_two_national_squads(today: &str) -> Game {
        let mut game = game_on(today);
        add_national_squad(&mut game, "nt-eng", "England", "eng", 80);
        add_national_squad(&mut game, "nt-bra", "Brazil", "bra", 70);
        game
    }

    #[test]
    fn repairs_a_stranded_international_tie_through_the_national_team_path() {
        // The club sweep would mark this `Completed` too — with an empty scorer list, no carry-back
        // to the players who travelled, and no movement in the world ranking, because it resolves
        // the tie between two sides it scores at 50.0 apiece. Routing it through the national-team
        // processors is what the user ruled for, so assert the things only that path does.
        let mut game = game_with_two_national_squads("2030-12-01");
        let mut competition = League::new(
            "wc-2030".to_string(),
            "World Cup 2030".to_string(),
            2030,
            &["nt-eng".to_string(), "nt-bra".to_string()],
        );
        competition.kind = CompetitionType::InternationalNation;
        competition.scope = CompetitionScope::International;
        competition.fixtures = vec![international_fixture(
            "wc-g1",
            "2030-06-12",
            "nt-eng",
            "nt-bra",
        )];
        game.competitions = vec![competition];

        let repaired = super::repair_stranded_fixtures(&mut game);

        assert_eq!(repaired, 1);
        let fixture = &game.competitions[0].fixtures[0];
        assert_eq!(fixture.status, FixtureStatus::Completed);
        let result = fixture.result.as_ref().expect("the tie was resolved");

        // `scoreline_result` — what the club sweep writes — stores an empty scorer list. The
        // national path names who scored, from the called-up squad.
        let goals = usize::from(result.home_goals) + usize::from(result.away_goals);
        assert_eq!(
            result.home_scorers.len() + result.away_scorers.len(),
            goals,
            "every goal in an international is credited to a squad member"
        );
        for scorer in result.home_scorers.iter().chain(result.away_scorers.iter()) {
            assert!(
                scorer.player_id.starts_with("eng-") || scorer.player_id.starts_with("bra-"),
                "a scorer who was never called up: {}",
                scorer.player_id
            );
        }

        // And the world ranking moved, which only the national path does — it holds whether or not
        // anybody scored, so it is what pins the path when the tie finishes 0-0.
        let ranked = game.world_history.ranked_nation_codes();
        assert!(
            ranked.contains(&"ENG".to_string()) && ranked.contains(&"BRA".to_string()),
            "both nations are in the world ranking after playing: {ranked:?}"
        );
    }

    /// Given a national-team competition a package authored at continental scope, with one tie
    ///       stranded in June while the clock reads December
    /// When stranded fixtures are repaired
    /// Then the shared national-tournament processor resolves the tie regardless of scope
    #[test]
    fn repairs_a_stranded_fixture_in_a_continental_national_team_competition() {
        let mut game = game_with_two_national_squads("2030-12-01");
        let mut competition = League::new(
            "nations-cup-2030".to_string(),
            "Nations Cup 2030".to_string(),
            2030,
            &["nt-eng".to_string(), "nt-bra".to_string()],
        );
        competition.kind = CompetitionType::InternationalNation;
        competition.scope = CompetitionScope::Continental;
        let mut tie = international_fixture("nc-g1", "2030-06-12", "nt-eng", "nt-bra");
        tie.competition_id = competition.id.clone();
        competition.fixtures = vec![tie];
        game.competitions = vec![competition];

        let repaired = super::repair_stranded_fixtures(&mut game);

        assert_eq!(
            (repaired, game.competitions[0].fixtures[0].status.clone()),
            (1, FixtureStatus::Completed)
        );
    }

    /// Given a league match and a knockout tie between sides of equal strength
    /// When each is resolved by scoreline, seed after seed, until the league match has been drawn
    ///      and the knockout tie both drawn and won outright
    /// Then only the drawn knockout tie goes to penalties: a drawn league match stays a draw, and
    ///      a decided tie needs no shootout
    #[test]
    fn catch_up_rolls_a_shootout_only_for_a_level_knockout_tie() {
        use rand::SeedableRng;
        let (mut drawn_league, mut drawn_tie, mut decided_tie) = (false, false, false);
        for seed in 0..400u64 {
            let mut league = league_with_fixture_on("2030-06-01");
            let _ = super::resolve_fixture_with_strengths(
                &mut league,
                0,
                |_| 50.0,
                None,
                &mut rand::rngs::StdRng::seed_from_u64(seed),
            );
            let result = league.fixtures[0].result.as_ref().expect("resolved");
            if result.home_goals == result.away_goals {
                drawn_league = true;
                assert_eq!(result.home_penalties, None, "seed {seed}: a league draw");
            }

            let mut cup = eight_team_cup_starting_on("2030-06-01");
            let _ = super::resolve_fixture_with_strengths(
                &mut cup,
                0,
                |_| 50.0,
                None,
                &mut rand::rngs::StdRng::seed_from_u64(seed),
            );
            let result = cup.fixtures[0].result.as_ref().expect("resolved");
            if result.home_goals == result.away_goals {
                drawn_tie = true;
                assert!(result.home_penalties.is_some(), "seed {seed}: a level tie");
            } else {
                decided_tie = true;
                assert_eq!(result.home_penalties, None, "seed {seed}: a decided tie");
            }
        }
        assert!(
            drawn_league && drawn_tie && decided_tie,
            "every case must occur: {drawn_league} {drawn_tie} {decided_tie}"
        );
    }

    /// Given one overdue tie blocked by a completed national match, When repair moves it into
    /// the future, Then that one persistent change is counted without playing it or applying wear.
    #[test]
    fn a_move_only_national_repair_is_counted_once_without_playing_early() {
        let mut game = game_with_two_national_squads("2030-06-11");
        add_national_squad(&mut game, "nt-fra", "France", "fra", 75);
        let mut fixed = international_fixture("fixed", "2030-06-10", "nt-eng", "nt-bra");
        fixed.status = FixtureStatus::Completed;
        fixed.result = Some(Default::default());
        let mut competition =
            League::new("wc-2030".into(), "Continental nations".into(), 2030, &[]);
        competition.kind = CompetitionType::InternationalNation;
        competition.scope = CompetitionScope::Continental;
        competition.fixtures = vec![
            fixed,
            international_fixture("overdue", "2030-06-09", "nt-eng", "nt-fra"),
        ];
        game.competitions = vec![competition];
        let players = serde_json::to_value(&game.players).unwrap();
        assert_eq!(super::repair_stranded_fixtures(&mut game), 1);
        let fixture = &game.competitions[0].fixtures[1];
        assert_eq!(fixture.date, "2030-06-13");
        assert_eq!(fixture.status, FixtureStatus::Scheduled);
        assert!(fixture.result.is_none());
        assert_eq!(super::repair_stranded_fixtures(&mut game), 0);
        assert_eq!(serde_json::to_value(&game.players).unwrap(), players);
    }

    #[test]
    fn a_cascaded_international_round_still_goes_through_the_national_team_path() {
        // The two fixes meet here, and the first version got it wrong.
        //
        // The stranded dates are collected before the pass plays anything, so the final that playing
        // the semi-finals *seeds* is stranded-in-the-past and not on that list. The fallback sweep
        // for package-authored competitions then matched the World Cup as well, and resolved the
        // final by coin flip between two sides scored at 50.0 — inside the same pass, before the
        // next one could hand it to the national-team engine.
        //
        // A single-fixture international cannot see this, and a club cup cannot either. It takes a
        // bracket that cascades *and* is national.
        let mut game = game_with_two_national_squads("2030-12-01");
        add_national_squad(&mut game, "nt-fra", "France", "fra", 75);
        add_national_squad(&mut game, "nt-arg", "Argentina", "arg", 78);

        let mut competition = League::new(
            "wc-2030".to_string(),
            "World Cup 2030".to_string(),
            2030,
            &[
                "nt-eng".to_string(),
                "nt-bra".to_string(),
                "nt-fra".to_string(),
                "nt-arg".to_string(),
            ],
        );
        competition.kind = CompetitionType::InternationalNation;
        competition.scope = CompetitionScope::International;
        competition.rules.format = CompetitionFormat::Knockout;
        competition.fixtures = vec![
            international_fixture("sf-1", "2030-06-12", "nt-eng", "nt-bra"),
            international_fixture("sf-2", "2030-06-12", "nt-fra", "nt-arg"),
        ];
        competition.knockout_rounds = vec![KnockoutRoundState {
            id: "semis".to_string(),
            name: "Semi-finals".to_string(),
            fixture_ids: vec!["sf-1".to_string(), "sf-2".to_string()],
            bye_team_ids: Vec::new(),
            completed: false,
        }];
        game.competitions = vec![competition];

        let repaired = super::repair_stranded_fixtures(&mut game);

        assert_eq!(repaired, 3, "two semi-finals and the final they produced");
        let cup = &game.competitions[0];
        assert!(
            cup.fixtures
                .iter()
                .all(|fixture| fixture.status == FixtureStatus::Completed),
            "including the final, which did not exist when the pass began"
        );

        // The discriminator, and the reason it is this one: a champion is recorded only by
        // `process_world_cup_fixtures_due`. The scoreline sweep completes the final and marks the
        // round done, so fixture status cannot tell the two paths apart — and scorers cannot either,
        // because a 0-0 final decided on penalties has none on either path.
        let champions = &game.world_history.world_cup_champions;
        assert_eq!(
            champions.len(),
            1,
            "the final was played by the engine that crowns a champion, not by the fallback sweep"
        );
        assert_eq!(champions[0].year, 2030);
    }

    /// Given a World Cup whose final is the only fixture left and its date has passed unplayed (#433)
    /// When the game is loaded and the stranded fixtures are repaired
    /// Then the final is played by the engine that crowns a champion, and a winner emerges.
    #[test]
    fn a_world_cup_final_whose_date_has_passed_is_played_and_crowns_a_champion() {
        let mut game = game_with_two_national_squads("2030-12-01");
        let mut competition = League::new(
            "wc-2030".to_string(),
            "World Cup 2030".to_string(),
            2030,
            &["nt-eng".to_string(), "nt-bra".to_string()],
        );
        competition.kind = CompetitionType::InternationalNation;
        competition.scope = CompetitionScope::International;
        competition.rules.format = CompetitionFormat::Knockout;
        competition.fixtures = vec![international_fixture(
            "final",
            "2030-07-15",
            "nt-eng",
            "nt-bra",
        )];
        competition.knockout_rounds = vec![KnockoutRoundState {
            id: "final-round".to_string(),
            name: "Final".to_string(),
            fixture_ids: vec!["final".to_string()],
            bye_team_ids: Vec::new(),
            completed: false,
        }];
        game.competitions = vec![competition];

        let repaired = super::repair_stranded_fixtures(&mut game);

        assert_eq!(repaired, 1);
        let final_fixture = &game.competitions[0].fixtures[0];
        assert_eq!(final_fixture.status, FixtureStatus::Completed);
        assert!(
            final_fixture.advancing_team_id().is_some(),
            "a knockout final always has a winner"
        );
        assert!(game.competitions[0].knockout_rounds[0].completed);
        assert_eq!(game.world_history.world_cup_champions.len(), 1);
    }

    #[test]
    fn repairs_a_stranded_window_friendly_on_a_national_team() {
        // These fixtures do not live in `competitions` at all — they hang off `game.national_teams`,
        // which is why #608 stranded them and why a repair that only walks `competitions` cannot see
        // them. The count has to include them too, or the early return skips the whole job.
        let mut game = game_with_two_national_squads("2030-12-01");
        game.national_teams[0].fixtures = vec![international_fixture(
            "friendly-1",
            "2030-09-05",
            "nt-eng",
            "nt-bra",
        )];

        let repaired = super::repair_stranded_fixtures(&mut game);

        assert_eq!(repaired, 1, "the window friendly is found and played");
        let fixture = &game.national_teams[0].fixtures[0];
        assert_eq!(fixture.status, FixtureStatus::Completed);
        assert!(
            fixture.result.is_some(),
            "and it carries a result, not just a status"
        );
    }

    /// Given a national-team fixture Scheduled on the earliest representable date,
    /// When load repair runs on that same day,
    /// Then the fixture stays Scheduled because the repair cutoff is exclusive.
    #[test]
    fn national_repair_has_no_stranded_fixture_before_the_minimum_date() {
        let date = chrono::NaiveDate::MIN;
        let mut game = game_with_two_national_squads("2030-09-01");
        game.clock.current_date = date.and_hms_opt(0, 0, 0).unwrap().and_utc();
        game.national_teams[0].fixtures = vec![international_fixture(
            "minimum-day-friendly",
            &date.to_string(),
            "nt-eng",
            "nt-bra",
        )];

        assert_eq!(super::repair_stranded_fixtures(&mut game), 0);
        let fixture = &game.national_teams[0].fixtures[0];
        assert_eq!(fixture.status, FixtureStatus::Scheduled);
        assert!(fixture.result.is_none());
    }

    fn friendly_score_after_repair(seed: u64) -> String {
        let mut game = game_with_two_national_squads("2030-12-01");
        game.seed = seed;
        game.national_teams[0].fixtures = vec![international_fixture(
            "friendly-1",
            "2030-09-05",
            "nt-eng",
            "nt-bra",
        )];
        super::repair_stranded_fixtures(&mut game);
        let result = game.national_teams[0].fixtures[0]
            .result
            .as_ref()
            .expect("the friendly was played");
        format!("{}-{}", result.home_goals, result.away_goals)
    }

    /// Given a stranded national-team friendly,
    /// When it is repaired twice from the same seed,
    /// Then it ends the same way both times, and the seed is what decides how.
    #[test]
    fn a_stranded_friendly_is_settled_the_same_way_from_the_same_seed() {
        for seed in 0..20 {
            assert_eq!(
                friendly_score_after_repair(seed),
                friendly_score_after_repair(seed),
                "seed {seed}"
            );
        }
        let scores: std::collections::BTreeSet<String> =
            (0..40).map(friendly_score_after_repair).collect();
        assert!(scores.len() > 1, "forty seeds all settled it alike");
    }
    /// Given eighteen seniors, once alone and once with eleven elite youth, when catchup estimates
    /// strength, then the academy cannot raise the strength of a side it cannot join.
    #[test]
    fn ineligible_youth_cannot_raise_catchup_strength() {
        let with_youth = crate::turn::squad::match_day_pool_tests::match_day_game(false, 18, 11);
        let without_youth = crate::turn::squad::match_day_pool_tests::match_day_game(false, 18, 0);
        assert_eq!(
            super::club_strength(&with_youth, "club", None),
            super::club_strength(&without_youth, "club", None)
        );
    }
}

#[cfg(test)]
mod club_strength_tests {
    use super::{best_eleven_strength, club_strength, eleven_strength};
    use crate::game::Game;
    use crate::player_rating::formation_slots;
    use domain::player::{Player, Position};
    use domain::team::Team;

    fn club(id: &str) -> Team {
        crate::test_support::club_in_442(id)
    }

    fn player(id: &str, club_id: &str, position: Position, rating: u8) -> Player {
        crate::test_support::rated_player(id, club_id, position, rating)
    }

    fn eleven(prefix: &str, club_id: &str, rating: u8) -> Vec<Player> {
        crate::test_support::natural_eleven(prefix, club_id, rating)
    }

    fn game(teams: Vec<Team>, players: Vec<Player>) -> Game {
        crate::test_support::game_with_user_at_user(teams, players)
    }

    /// What kick-off would field for `club_id`, rated in its slots.
    fn fielded_side_rating(game: &Game, club_id: &str) -> (usize, f64) {
        let players = crate::match_day_eligibility::club_players(&game.players, club_id);
        let selection = crate::turn::squad::match_day_selection(game, club_id, &players, None);
        (
            selection.eleven.len(),
            eleven_strength(&selection.slots, &selection.eleven),
        )
    }

    fn with_saved_eleven(mut team: Team, eleven: &[Player]) -> Team {
        team.starting_xi_ids = eleven.iter().map(|player| player.id.clone()).collect();
        team
    }

    /// Given the user's club, whose saved XI is eleven naturals rated 60, with eleven more rated 80
    ///      on the bench
    /// When its strength is worked out
    /// Then it is the saved XI's rating, the side the user would field, not the 80s
    #[test]
    fn the_users_club_is_rated_on_the_saved_eleven_he_would_field() {
        let starters = eleven("xi", "user", 60);
        let team = with_saved_eleven(club("user"), &starters);
        let mut players = starters;
        players.extend(eleven("bench", "user", 80));
        let game = game(vec![team], players);

        let strength = club_strength(&game, "user", None);

        assert_eq!(strength, fielded_side_rating(&game, "user").1);
        assert!(strength < 70.0, "{strength}: the bench was rated");
    }

    /// Given the user's club with a natural defensive midfielder saved in the first central-midfield
    ///       slot, and the same club with that slot moved by the manager to defensive midfield
    /// When its strength is worked out
    /// Then the moved arm rates him in his own position and is stronger: the strength reads the
    ///      club's slots, the same ones the match is played in.
    #[test]
    fn a_moved_slot_is_what_the_clubs_strength_rates_its_player_in() {
        let strength = |moved: bool| {
            let mut starters = eleven("xi", "user", 70);
            starters[6] = player("xi6", "user", Position::DefensiveMidfielder, 70);
            let mut team = with_saved_eleven(club("user"), &starters);
            if moved {
                let mut slots = formation_slots("4-4-2");
                slots[6] = Position::DefensiveMidfielder;
                team.slot_positions = slots;
            }
            club_strength(&game(vec![team], starters), "user", None)
        };

        assert!(strength(true) > strength(false));
    }

    /// Given an AI club with a saved XI of eleven naturals rated 60 and eleven more rated 80
    /// When its strength is worked out
    /// Then it is the side the AI would pick, the 80s, not its saved XI: an AI club picks its own
    ///      side at kick-off, and the strength describes the side that would play
    #[test]
    fn an_ai_club_is_rated_on_the_side_it_would_pick() {
        let saved = eleven("xi", "ai", 60);
        let team = with_saved_eleven(club("ai"), &saved);
        let mut players = saved;
        players.extend(eleven("best", "ai", 80));
        let game = game(vec![club("user"), team], players);

        let strength = club_strength(&game, "ai", None);

        assert_eq!(strength, fielded_side_rating(&game, "ai").1);
        assert!(strength > 70.0, "{strength}: the saved XI was rated");
    }

    /// Given the user's club, whose saved XI has three players left at the club, rated 60, and
    ///      eleven naturals rated 80 besides
    /// When its strength is worked out
    /// Then it is the rating of the eleven kick-off would field, the three with their gaps filled:
    ///      eleven players, rated above the three alone
    #[test]
    fn a_partly_departed_saved_eleven_is_rated_with_its_gaps_filled() {
        let starters = eleven("xi", "user", 60);
        let team = with_saved_eleven(club("user"), &starters);
        let mut players: Vec<Player> = starters.into_iter().take(3).collect();
        players.extend(eleven("bench", "user", 80));
        let game = game(vec![team], players);

        let strength = club_strength(&game, "user", None);
        let (fielded, rating) = fielded_side_rating(&game, "user");

        assert_eq!(fielded, 11);
        assert_eq!(strength, rating);
        assert!(strength > 65.0, "{strength}: the gaps were not filled");
    }

    /// Given the user's saved XI, once with every player in his own slot and once with its
    ///      goalkeeper and a forward swapped
    /// When its strength is worked out
    /// Then the swapped side is weaker: a player out of position is rated as he would play there
    #[test]
    fn a_saved_eleven_out_of_position_rates_below_the_same_eleven_in_it() {
        let starters = eleven("xi", "user", 60);
        let in_position = game(
            vec![with_saved_eleven(club("user"), &starters)],
            starters.clone(),
        );
        let mut swapped_team = with_saved_eleven(club("user"), &starters);
        swapped_team.starting_xi_ids.swap(0, 10);
        let swapped = game(vec![swapped_team], starters);

        let in_position = club_strength(&in_position, "user", None);
        let swapped = club_strength(&swapped, "user", None);

        assert!(swapped < in_position, "{swapped} against {in_position}");
    }

    /// Given a world of two clubs, the user's with eleven 60s and an AI club with eleven 80s
    /// When their strengths are found together (the user's club named twice), and for no club
    /// Then the map holds each club once, at the strength club_strength gives it alone, and is
    ///      empty for no club. (That a club named twice is rated only once, and that no club builds
    ///      nothing, saves work without changing the map; the measured season time pins those.)
    #[test]
    fn club_strengths_equal_club_strength_for_each_club() {
        let mut players = eleven("xi", "user", 60);
        players.extend(eleven("ai", "ai", 80));
        let game = game(vec![club("user"), club("ai")], players);

        let strengths = super::club_strengths(&game, ["user", "ai", "user"]);

        assert_eq!(strengths.len(), 2);
        assert_eq!(strengths["user"], club_strength(&game, "user", None));
        assert_eq!(strengths["ai"], club_strength(&game, "ai", None));
        assert!(super::club_strengths(&game, std::iter::empty()).is_empty());
    }

    /// Given a club with nobody on its books
    /// When its strength is worked out
    /// Then it is a neutral 50, not 0
    #[test]
    fn a_club_with_no_players_is_rated_neutral() {
        let game = game(vec![club("user"), club("ai")], vec![]);

        assert_eq!(club_strength(&game, "ai", None), 50.0);
    }

    /// Given a club of eleven players rated 70 and fourteen rated 50, in a world still being built
    /// When the catch-up rates it
    /// Then it is its best eleven, 70: with no game yet there is no side picked to rate
    #[test]
    fn a_world_still_being_built_rates_a_club_on_its_best_eleven() {
        let mut players = eleven("best", "a", 70);
        players.extend(
            (0..14).map(|index| player(&format!("low{index}"), "a", Position::Midfielder, 50)),
        );

        assert_eq!(best_eleven_strength(&players, "a"), 70.0);
    }
}

#[cfg(test)]
mod judged_repair_tests {
    use super::repair_stranded_fixtures;
    use crate::board_expectations::match_expected_points;
    use crate::club_rating::{Availability, club_ovr};
    use crate::game::Game;
    use crate::test_support::{club_in_442, game_with_user_at_user, natural_eleven};
    use chrono::{Duration, NaiveDate, TimeZone, Utc};
    use domain::board::Settlement;
    use domain::league::{ExpectedPoints, Fixture, FixtureStatus};
    use domain::manager::Manager;

    /// Two AI clubs, "a" rated 80 and "b" rated 50, in a league whose first fixture was left
    /// unplayed in the past: today is the day after it. Each manager is in post with his board at
    /// 50, on a stint begun on the date `stint_start` gives for his club.
    fn a_league_with_a_stranded_fixture(stint_start: impl Fn(&str) -> String) -> (Game, Fixture) {
        let teams = ["user", "a", "b"].into_iter().map(club_in_442).collect();
        let players = [("a", 80), ("b", 50)]
            .into_iter()
            .flat_map(|(club, rating)| natural_eleven(&format!("{club}-p"), club, rating))
            .collect();
        let mut game = game_with_user_at_user(teams, players);
        let start = Utc.with_ymd_and_hms(2026, 9, 12, 12, 0, 0).unwrap();
        game.competitions.push(crate::schedule::generate_league(
            "League",
            2026,
            &["a".to_string(), "b".to_string()],
            start,
        ));
        let first = game.competitions[0]
            .fixtures
            .iter()
            .min_by(|left, right| left.date.cmp(&right.date))
            .expect("a fixture")
            .clone();
        let first_date = NaiveDate::parse_from_str(&first.date, "%Y-%m-%d").expect("a date");
        let today = first_date + Duration::days(1);
        let today_text = today.to_string();
        assert_eq!(
            game.competitions[0]
                .fixtures
                .iter()
                .filter(|fixture| fixture.date.as_str() < today_text.as_str())
                .count(),
            1,
            "only the first fixture is in the past"
        );
        game.clock.current_date =
            Utc.from_utc_datetime(&today.and_hms_opt(12, 0, 0).expect("noon"));
        for club in ["a", "b"] {
            let mut manager = Manager::new(
                format!("{club}-manager"),
                "AI".into(),
                "Manager".into(),
                "1975-01-01".into(),
                "England".into(),
            );
            manager.hire(club.to_string());
            manager.satisfaction = 50;
            game.managers.push(manager);
            if let Some(team) = game.teams.iter_mut().find(|team| team.id == club) {
                team.manager_id = Some(format!("{club}-manager"));
            }
            crate::board_state::open_stint(
                &mut game,
                &format!("{club}-manager"),
                club,
                &stint_start(club),
            );
        }
        (game, first)
    }

    fn satisfaction_of(game: &Game, manager_id: &str) -> u8 {
        game.managers
            .iter()
            .find(|manager| manager.id == manager_id)
            .map(|manager| manager.satisfaction)
            .expect("the manager")
    }

    fn stored(game: &Game, fixture_id: &str) -> domain::league::MatchResult {
        let fixture = game.competitions[0]
            .fixtures
            .iter()
            .find(|fixture| fixture.id == fixture_id)
            .expect("the fixture");
        assert_eq!(fixture.status, FixtureStatus::Completed);
        fixture.result.clone().expect("a result")
    }

    /// Where a board at 50 stands after one league match: 1.25 per point above or below what its
    /// side was expected to take, rounded.
    fn board_after(scored: u8, conceded: u8, expected: f64) -> u8 {
        let taken = f64::from(domain::league::league_points(scored, conceded));
        (50.0 + (1.25 * (taken - expected)).round()).clamp(0.0, 100.0) as u8
    }

    /// Given a league fixture between two AI clubs 30 Club OVR points apart, left unplayed in the
    ///       past, each manager on a stint begun before it and the board at 50
    /// When a load repairs it
    /// Then its result keeps what each side was expected to take under the scoreline model that
    ///      settled it, naming both stints, and each board moves by its side's points against that
    ///      expectation, as any other league match moves it
    #[test]
    fn a_league_fixture_repaired_on_load_is_judged_against_its_scoreline_expectation() {
        let (mut game, first) = a_league_with_a_stranded_fixture(|_| "2026-07-01".to_string());
        let ovr = |club: &str| club_ovr(&game, club, Availability::Today).expect("rated");
        let (home, away) = match_expected_points(
            ovr(&first.home_team_id),
            ovr(&first.away_team_id),
            Settlement::Scoreline,
        );
        let stint = |club: &str| {
            crate::board_state::open_stint_id(&game.board, &format!("{club}-manager"), club)
        };
        let expected = ExpectedPoints {
            home,
            away,
            home_stint: stint(&first.home_team_id),
            away_stint: stint(&first.away_team_id),
        };

        assert_eq!(repair_stranded_fixtures(&mut game), 1);

        let result = stored(&game, &first.id);
        assert_eq!(result.expected_points.as_ref(), Some(&expected));
        let (home_goals, away_goals) = (result.home_goals, result.away_goals);
        let after = (
            board_after(home_goals, away_goals, home),
            board_after(away_goals, home_goals, away),
        );
        assert_ne!(after, (50, 50));
        assert_eq!(
            (
                satisfaction_of(&game, &format!("{}-manager", first.home_team_id)),
                satisfaction_of(&game, &format!("{}-manager", first.away_team_id)),
            ),
            after,
            "{home_goals}-{away_goals}"
        );
    }

    /// Given the same stranded fixture, but the home club's manager took charge after its date
    ///       (and before today)
    /// When a load repairs it
    /// Then it is not judged for him: the home side names no stint and his board stays at 50,
    ///      while the away side's manager, in charge since before it, is judged for it
    #[test]
    fn a_repaired_fixture_from_before_a_stint_began_is_not_judged_for_it() {
        let (_, first) = a_league_with_a_stranded_fixture(|_| "2026-07-01".to_string());
        let home_club = first.home_team_id.clone();
        let today = {
            let date = NaiveDate::parse_from_str(&first.date, "%Y-%m-%d").expect("a date");
            (date + Duration::days(1)).to_string()
        };
        let (mut game, _) = a_league_with_a_stranded_fixture(move |club| {
            if club == home_club {
                today.clone()
            } else {
                "2026-07-01".to_string()
            }
        });

        assert_eq!(repair_stranded_fixtures(&mut game), 1);

        let result = stored(&game, &first.id);
        let expected = result.expected_points.expect("the away side is rated");
        assert_eq!(expected.home_stint, None);
        assert!(expected.away_stint.is_some());
        assert_eq!(
            satisfaction_of(&game, &format!("{}-manager", first.home_team_id)),
            50
        );
    }
}
