//! The rules a run is held to.
//!
//! Each rule is a small function in a table: [`EVERY_DAY`] rules are checked
//! on the world as built and after every simulated day, [`ONCE_A_DAY_IS_PLAYED`]
//! rules after every simulated day only, [`AT_ROLLOVER`] rules once each season
//! is rolled over, comparing what was true just before with what is true just after.
//! Adding a rule is adding an entry, not editing the observer.
//!
//! These rules are outcome-independent by design. They hold for any season
//! however the matches fell, so a change to how the match engine plays can
//! never break them; only a change to how the *world* behaves can.
//!
//! What is deliberately not here: how many players a squad holds, how old they
//! are, how much money clubs have. Those drift for reasons that are known and
//! filed, and a threshold on them would either fail immediately or be tuned
//! until it passed. They belong to a report of how the numbers move, not to a
//! gate.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use chrono::NaiveDate;

use domain::league::{CompetitionFormat, CompetitionType, FixtureCompetition, FixtureStatus};
use domain::player::PlayerSeasonStats;
use ofm_core::end_of_season::{
    EndOfSeasonSummary, closing_after_the_day, closing_at_rollover, has_full_schedule,
};
use ofm_core::game::Game;
use ofm_core::nations::is_split_season_country;
use ofm_core::world::ladder::{
    division_sizes, domestic_tables_by_country, is_ladder_table, ladder_violations,
};
use ofm_core::world_cup::{is_world_cup_competition, is_world_cup_qualifying};

use crate::driver::SeasonObserver;

/// One rule broken at one moment of a run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Violation {
    /// The harness's season count, 1-based; 0 is the world as it was built.
    pub season: u32,
    /// The day within the season, or `None` at a rollover or before the run.
    pub day: Option<u32>,
    pub rule: &'static str,
    pub message: String,
}

impl fmt::Display for Violation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.day {
            Some(day) => write!(
                f,
                "[season {} day {day}] {}: {}",
                self.season, self.rule, self.message
            ),
            None => write!(
                f,
                "[season {}] {}: {}",
                self.season, self.rule, self.message
            ),
        }
    }
}

type DayRule = fn(&Game) -> Vec<String>;
type RolloverRule = fn(&Before, &Game) -> Vec<String>;

const EVERY_DAY: &[(&str, DayRule)] = &[
    ("world-not-emptied", world_not_emptied),
    ("referential-integrity", referential_integrity),
    ("finances-in-range", finances_in_range),
    ("no-stranded-fixture", no_stranded_fixture),
    (
        "completed-fixtures-have-results",
        completed_fixtures_have_results,
    ),
    (
        "completed-club-fixtures-have-reports",
        completed_club_fixtures_have_reports,
    ),
    ("standings-are-consistent", standings_are_consistent),
    (CLUB_RESTS_BETWEEN_MATCHES, club_rests_between_matches),
];

/// Rules about work the game does at the end of a day, which a world as built has yet to do: a
/// career can open weeks after another country's last match.
const ONCE_A_DAY_IS_PLAYED: &[(&str, DayRule)] =
    &[("held-countries-are-renewed", held_countries_are_renewed)];

const AT_ROLLOVER: &[(&str, RolloverRule)] = &[
    ("ladder-holds", ladder_holds),
    ("competitions-survive", competitions_survive),
    (
        "completed-competitions-advance-one-season",
        completed_competitions_advance_one_season,
    ),
    ("regenerated-tables-are-fresh", regenerated_tables_are_fresh),
    ("season-stats-are-reset", season_stats_are_reset),
    ("finished-ladders-move-clubs", finished_ladders_move_clubs),
    (
        "managers-take-their-league-season",
        managers_take_their_league_season,
    ),
];

/// Violations kept per rule: enough to name what is wrong, not enough for one systemic failure
/// to bury a report under thousands of copies of itself. Per rule, so a rule that fails
/// everywhere cannot hide another.
const MAX_RECORDED: usize = 200;

/// The invariants observer: attach it to a run, then read [`Self::violations`].
pub struct Invariants {
    authored_sizes: BTreeMap<String, usize>,
    before: Option<Before>,
    violations: Vec<Violation>,
    seen: BTreeSet<(&'static str, String)>,
    dropped: BTreeMap<&'static str, usize>,
}

impl Invariants {
    /// Takes the authored division sizes from `game` as it is now, and checks
    /// the world exactly as built.
    pub fn new(game: &Game) -> Self {
        let mut invariants = Self {
            authored_sizes: division_sizes(game),
            before: None,
            violations: Vec::new(),
            seen: BTreeSet::new(),
            dropped: BTreeMap::new(),
        };
        invariants.check(EVERY_DAY, game, 0, None);
        let sizes = invariants.authored_sizes.clone();
        for message in ladder_violations(game, &sizes) {
            invariants.record(0, None, "ladder-holds", message, false);
        }
        invariants
    }

    pub fn violations(&self) -> &[Violation] {
        &self.violations
    }

    pub fn is_clean(&self) -> bool {
        self.report().is_empty()
    }

    /// Every violation, one per line, for a failed assertion to print.
    pub fn report(&self) -> String {
        self.report_where(|_| true)
    }

    /// The report of one rule alone: empty when that rule held.
    pub fn report_of(&self, rule: &str) -> String {
        self.report_where(|recorded| recorded == rule)
    }

    /// The report of every rule but one: empty when they all held.
    pub fn report_except(&self, rule: &str) -> String {
        self.report_where(|recorded| recorded != rule)
    }

    fn report_where(&self, wanted: impl Fn(&str) -> bool) -> String {
        let mut lines: Vec<String> = self
            .violations
            .iter()
            .filter(|violation| wanted(violation.rule))
            .map(Violation::to_string)
            .collect();
        for (rule, count) in self.dropped.iter().filter(|(rule, _)| wanted(rule)) {
            lines.push(format!("... and {count} more {rule} not recorded"));
        }
        lines.join("\n")
    }

    fn check_after_play(&mut self, game: &Game, season: u32, day: Option<u32>) {
        self.check(EVERY_DAY, game, season, day);
        self.check(ONCE_A_DAY_IS_PLAYED, game, season, day);
    }

    fn check(
        &mut self,
        rules: &'static [(&'static str, DayRule)],
        game: &Game,
        season: u32,
        day: Option<u32>,
    ) {
        for (rule, check) in rules {
            for message in check(game) {
                // The same fault is on every day after the first, so a daily
                // rule is recorded once, on the day it first appears.
                self.record(season, day, rule, message, true);
            }
        }
    }

    fn record(
        &mut self,
        season: u32,
        day: Option<u32>,
        rule: &'static str,
        message: String,
        dedupe: bool,
    ) {
        if dedupe && !self.seen.insert((rule, message.clone())) {
            return;
        }
        let recorded = self.violations.iter().filter(|v| v.rule == rule).count();
        if recorded >= MAX_RECORDED {
            *self.dropped.entry(rule).or_default() += 1;
            return;
        }
        self.violations.push(Violation {
            season,
            day,
            rule,
            message,
        });
    }
}

impl SeasonObserver for Invariants {
    fn on_day_end(&mut self, game: &Game, season: u32, day: u32) {
        self.check_after_play(game, season, Some(day));
    }

    fn on_before_rollover(&mut self, game: &Game, _season: u32) {
        self.before = Some(Before::capture(game, &self.authored_sizes));
    }

    fn on_season_end(&mut self, game: &Game, _summary: &EndOfSeasonSummary, season: u32) {
        self.check_after_play(game, season, None);
        let Some(before) = self.before.take() else {
            return;
        };
        for (rule, check) in AT_ROLLOVER {
            for message in check(&before, game) {
                self.record(season, None, rule, message, false);
            }
        }
    }
}

// ── What is compared across a rollover ──────────────────────────────────────

/// The parts of the world a rollover replaces, read just before it runs.
struct Before {
    authored_sizes: BTreeMap<String, usize>,
    competitions: BTreeMap<String, CompetitionBefore>,
    /// Which table each club sat in, for countries that run a ladder.
    membership: BTreeMap<String, String>,
    /// Countries whose every domestic table had finished, so the ladder had
    /// everything it needs to move clubs.
    finished_countries: BTreeSet<String>,
    /// How many editions were archived, so the ones this rollover adds can be told apart.
    archived_editions: usize,
    /// Each employed manager's club and the matches on his record, by manager id.
    managers: BTreeMap<String, ManagerBefore>,
}

struct ManagerBefore {
    team_id: String,
    matches_managed: u32,
}

struct CompetitionBefore {
    season: u32,
    complete: bool,
    world_cup: bool,
}

impl Before {
    fn capture(game: &Game, authored_sizes: &BTreeMap<String, usize>) -> Self {
        let closing = closing_at_rollover(game);
        let competitions = game
            .competitions
            .iter()
            .map(|competition| {
                (
                    competition.id.clone(),
                    CompetitionBefore {
                        season: competition.season,
                        complete: closing.contains(&competition.id),
                        world_cup: is_world_cup_competition(competition)
                            || is_world_cup_qualifying(competition),
                    },
                )
            })
            .collect();

        let mut membership = BTreeMap::new();
        let mut finished_countries = BTreeSet::new();
        for (country, tables) in domestic_tables_by_country(game) {
            // A split-season country plays one division twice, so nobody moves
            // between its halves; a one-table country has no ladder to climb.
            if is_split_season_country(country) || tables.len() < 2 {
                continue;
            }
            if tables.iter().all(|table| closing.contains(&table.id)) {
                finished_countries.insert(country.to_string());
            }
            for table in tables {
                for club in &table.participant_ids {
                    membership.insert(club.clone(), table.id.clone());
                }
            }
        }

        let managers = managers_by_record(game)
            .filter_map(|manager| {
                let team_id = manager.team_id.clone()?;
                Some((
                    manager.id.clone(),
                    ManagerBefore {
                        team_id,
                        matches_managed: manager.career_stats.matches_managed,
                    },
                ))
            })
            .collect();

        Self {
            authored_sizes: authored_sizes.clone(),
            competitions,
            membership,
            finished_countries,
            archived_editions: game.edition_archive.len(),
            managers,
        }
    }
}

// ── Every day ───────────────────────────────────────────────────────────────

/// Given the world at any moment of a run,
/// When it has no teams, or no players,
/// Then that is reported.
fn world_not_emptied(game: &Game) -> Vec<String> {
    let mut faults = Vec::new();
    if game.teams.is_empty() {
        faults.push("no teams remain".to_string());
    }
    if game.players.is_empty() {
        faults.push("no players remain".to_string());
    }
    faults
}

/// Given a foreign country eligible for settlement, when the day ends, then
/// its old tables must be gone. A final or a linked country can still hold them.
fn held_countries_are_renewed(game: &Game) -> Vec<String> {
    let eligible = closing_after_the_day(game);
    if eligible.is_empty() {
        return Vec::new();
    }
    domestic_tables_by_country(game)
        .into_iter()
        .filter(|(_, tables)| tables.iter().any(|table| eligible.contains(&table.id)))
        .map(|(country, _)| format!("{country}'s leagues have ended and are not renewed"))
        .collect()
}

/// Given any player, staff member or standing,
/// When it names a team that does not exist,
/// Then that is reported, with the id.
fn referential_integrity(game: &Game) -> Vec<String> {
    let teams: BTreeSet<&str> = game.teams.iter().map(|team| team.id.as_str()).collect();
    let mut faults = Vec::new();
    for player in &game.players {
        if let Some(team_id) = player.team_id.as_deref()
            && !teams.contains(team_id)
        {
            faults.push(format!(
                "player {} references unknown team {team_id}",
                player.id
            ));
        }
    }
    for member in &game.staff {
        if let Some(team_id) = member.team_id.as_deref()
            && !teams.contains(team_id)
        {
            faults.push(format!(
                "staff {} references unknown team {team_id}",
                member.id
            ));
        }
    }
    faults
}

/// Given every club's finances,
/// When a balance is within a factor of two of overflowing,
/// Then that is reported.
///
/// Guards against wraparound and overflow, not against a club being poor.
fn finances_in_range(game: &Game) -> Vec<String> {
    let limit = i64::MAX.unsigned_abs() / 2;
    game.teams
        .iter()
        .filter(|team| team.finance.unsigned_abs() >= limit)
        .map(|team| format!("team {} finance out of range: {}", team.id, team.finance))
        .collect()
}

/// Given a day has been played,
/// When a fixture dated before today is still Scheduled,
/// Then that is reported — the live day once skipped every other competition's fixtures (#608), and nothing else noticed.
///
/// Every fixture due so far has been played, in every competition and for every national team.
///
/// Only `Scheduled` counts. An `InProgress` fixture belongs to a live-match
/// session that has not finished, and the harness does not start one yet.
///
/// A fixture is only ever due on the exact date, so one that is skipped is
/// skipped for good — and a season can complete with fixtures never played,
/// because completeness only looks forward. Nothing else notices.
///
/// Fixtures dated before the career began count too: they are played as it begins (#807), and one
/// left out is as stranded as one the turn skipped (#652, #653).
fn no_stranded_fixture(game: &Game) -> Vec<String> {
    let Some(yesterday) = game.clock.current_date.date_naive().pred_opt() else {
        return Vec::new();
    };
    ofm_core::matchday::stranded_fixtures(game, yesterday.into())
        .into_iter()
        .map(|fixture| {
            format!(
                "{} fixture {} was due {} and is still Scheduled",
                fixture.owner, fixture.fixture_id, fixture.date
            )
        })
        .collect()
}

/// The name `club_rests_between_matches` reports under.
pub const CLUB_RESTS_BETWEEN_MATCHES: &str = "club-rests-between-matches";

/// The maintainer's ruling of 12 Oct 2026: a club's competitive matches are at least this many
/// days apart, so Saturday then Tuesday is legal and Saturday then Monday is a clash.
///
/// The game's own minimum rest, under the name the gate uses, so the rule has one source.
pub use ofm_core::calendar_booking::MIN_GAP_DAYS as MIN_DAYS_BETWEEN_MATCHES;

/// Given the clubs' competitions as they stand,
/// When a club has two competitive fixtures less than [`MIN_DAYS_BETWEEN_MATCHES`] apart,
/// Then that is reported, naming the club, both days and both competitions.
///
/// Friendlies are left out: the calendar drops a friendly that clashes. The matches from before the
/// career are read like the rest.
fn club_rests_between_matches(game: &Game) -> Vec<String> {
    let mut matches_by_club: BTreeMap<&str, Vec<(NaiveDate, &str)>> = BTreeMap::new();
    for competition in &game.competitions {
        for fixture in &competition.fixtures {
            let competitive = matches!(
                fixture.competition,
                FixtureCompetition::League
                    | FixtureCompetition::Cup
                    | FixtureCompetition::ContinentalClub
                    | FixtureCompetition::InternationalClub
            );
            let Ok(date) = NaiveDate::parse_from_str(&fixture.date, "%Y-%m-%d") else {
                continue;
            };
            if !competitive {
                continue;
            }
            for club in [&fixture.home_team_id, &fixture.away_team_id] {
                matches_by_club
                    .entry(club.as_str())
                    .or_default()
                    .push((date, competition.id.as_str()));
            }
        }
    }
    let mut faults = Vec::new();
    for (club, mut matches) in matches_by_club {
        matches.sort_unstable();
        for pair in matches.windows(2) {
            let ((first_day, first), (second_day, second)) = (pair[0], pair[1]);
            let days_apart = (second_day - first_day).num_days();
            if days_apart < MIN_DAYS_BETWEEN_MATCHES {
                faults.push(format!(
                    "{club} plays {first} on {first_day} and {second} on {second_day}, \
                     {days_apart} days apart; at least {MIN_DAYS_BETWEEN_MATCHES} are needed"
                ));
            }
        }
    }
    faults
}

/// Given any club fixture marked Completed, from before the career or during it,
/// When it has no match report,
/// Then that is reported: a match the engine played leaves a report, and one settled by scoreline or
///      forfeited does not. A forfeit is in it on purpose: a club with nobody to field is a fault of
///      the world, whatever score its match was given.
///
/// It holds for every competition, followed or not. National-team tournaments are not club fixtures.
fn completed_club_fixtures_have_reports(game: &Game) -> Vec<String> {
    game.competitions
        .iter()
        .filter(|competition| competition.kind != CompetitionType::InternationalNation)
        .flat_map(|competition| {
            competition
                .fixtures
                .iter()
                .map(move |fixture| (competition.id.as_str(), fixture))
        })
        .filter(|(_, fixture)| {
            fixture.status == FixtureStatus::Completed
                && fixture
                    .result
                    .as_ref()
                    .is_some_and(|result| result.report.is_none())
        })
        .map(|(owner, fixture)| {
            format!(
                "{owner} fixture {} on {} is Completed with a result but no match report",
                fixture.id, fixture.date
            )
        })
        .collect()
}

/// Given any fixture marked Completed,
/// When it has no result,
/// Then that is reported.
fn completed_fixtures_have_results(game: &Game) -> Vec<String> {
    game.competitions
        .iter()
        .flat_map(|competition| {
            competition
                .fixtures
                .iter()
                .map(move |f| (competition.id.as_str(), f))
        })
        .filter(|(_, fixture)| {
            fixture.status == FixtureStatus::Completed && fixture.result.is_none()
        })
        .map(|(owner, fixture)| {
            format!("{owner} fixture {} is Completed with no result", fixture.id)
        })
        .collect()
}

/// Given any league table,
/// When a row's played or points do not follow from its won, drawn and lost, or goals for and against differ, or a club has two rows or is unknown,
/// Then that is reported.
///
/// A league table adds up. Only league tables: a knockout tie can end level and
/// go to a shootout, which breaks both totals without anything being wrong.
fn standings_are_consistent(game: &Game) -> Vec<String> {
    let teams: BTreeSet<&str> = game.teams.iter().map(|team| team.id.as_str()).collect();
    let mut faults = Vec::new();
    for table in game
        .competitions
        .iter()
        .filter(|competition| competition.rules.format == CompetitionFormat::LeagueTable)
    {
        let mut seen = BTreeSet::new();
        for row in &table.standings {
            if !teams.contains(row.team_id.as_str()) {
                faults.push(format!(
                    "{} has a standing for unknown team {}",
                    table.id, row.team_id
                ));
            }
            if !seen.insert(row.team_id.as_str()) {
                faults.push(format!(
                    "{} has two standings for {}",
                    table.id, row.team_id
                ));
            }
            if row.played != row.won + row.drawn + row.lost {
                faults.push(format!(
                    "{}: {} played != won + drawn + lost",
                    table.id, row.team_id
                ));
            }
            if row.points != row.won * 3 + row.drawn {
                faults.push(format!(
                    "{}: {} points != 3 * won + drawn",
                    table.id, row.team_id
                ));
            }
        }
        let played: u32 = table.standings.iter().map(|row| row.played).sum();
        if !played.is_multiple_of(2) {
            faults.push(format!("{}: total games played is odd", table.id));
        }
        let scored: u32 = table.standings.iter().map(|row| row.goals_for).sum();
        let conceded: u32 = table.standings.iter().map(|row| row.goals_against).sum();
        if scored != conceded {
            faults.push(format!(
                "{}: goals for {scored} != goals against {conceded}",
                table.id
            ));
        }
    }
    faults
}

// ── At each rollover ────────────────────────────────────────────────────────

/// Given a country with a pyramid, before and after a rollover,
/// When a division's size changed, a club is in two leagues, or a country lost its league,
/// Then that is reported.
fn ladder_holds(before: &Before, after: &Game) -> Vec<String> {
    ladder_violations(after, &before.authored_sizes)
}

/// Given the competitions before a rollover,
/// When one is missing afterwards (the World Cup and its qualifying excepted),
/// Then that is reported.
///
/// The World Cup and its qualifying are retired and rebuilt on their own
/// schedule, so they may legitimately go; nothing else may.
fn competitions_survive(before: &Before, after: &Game) -> Vec<String> {
    before
        .competitions
        .iter()
        .filter(|(_, was)| !was.world_cup)
        .filter(|(id, _)| {
            !after
                .competitions
                .iter()
                .any(|competition| &competition.id == *id)
        })
        .map(|(id, _)| format!("{id} disappeared at the rollover"))
        .collect()
}

/// Given a competition the rollover judged complete,
/// When its season is not exactly one more afterwards,
/// Then that is reported (#654).
///
/// A competition the rollover regenerates moves on by exactly one season. Only
/// those the rollover itself judged complete: a country still mid-season on a
/// hemisphere calendar is left as it is, by design, for `held_countries_are_renewed`.
fn completed_competitions_advance_one_season(before: &Before, after: &Game) -> Vec<String> {
    after
        .competitions
        .iter()
        .filter_map(|competition| {
            let was = before.competitions.get(&competition.id)?;
            (was.complete && !was.world_cup && competition.season != was.season + 1).then(|| {
                format!(
                    "{} was complete in season {} and is now season {}",
                    competition.id, was.season, competition.season
                )
            })
        })
        .collect()
}

/// Given the league-table editions the rollover archived,
/// When a manager who kept his club through it does not have exactly his club's matches in them
///      added to his record,
/// Then that is reported. Other clubs' managers' records used to stay frozen at career start.
fn managers_take_their_league_season(before: &Before, after: &Game) -> Vec<String> {
    let mut league_matches: BTreeMap<&str, u32> = BTreeMap::new();
    let new_editions = after
        .edition_archive
        .get(before.archived_editions..)
        .unwrap_or_default();
    for edition in new_editions {
        let is_division = after.competitions.iter().any(|competition| {
            competition.id == edition.competition_id && is_ladder_table(competition)
        });
        if !is_division {
            continue;
        }
        for row in &edition.standings {
            *league_matches.entry(row.team_id.as_str()).or_default() +=
                row.won + row.drawn + row.lost;
        }
    }

    managers_by_record(after)
        .filter_map(|manager| {
            let was = before.managers.get(&manager.id)?;
            if manager.team_id.as_deref() != Some(was.team_id.as_str()) {
                return None;
            }
            let expected = was.matches_managed
                + league_matches
                    .get(was.team_id.as_str())
                    .copied()
                    .unwrap_or_default();
            let recorded = manager.career_stats.matches_managed;
            (recorded != expected).then(|| {
                format!(
                    "manager {} of {} has {recorded} matches on his record after the rollover, \
                     expected {expected}",
                    manager.id, was.team_id
                )
            })
        })
        .collect()
}

/// Every manager, the user's read from `game.manager`, which is where his season is credited: the
/// copy of him in `game.managers` is a mirror, synced at points (the daily firing check, a hire, a
/// job offer, the season's end) and so able to lag between them.
fn managers_by_record(game: &Game) -> impl Iterator<Item = &domain::manager::Manager> {
    game.managers
        .iter()
        .filter(|manager| manager.id != game.manager_id)
        .chain(std::iter::once(&game.manager))
}

/// Given a league table the rollover regenerated,
/// When it carries results forward or lacks the fixtures its calendar calls for,
/// Then that is reported.
fn regenerated_tables_are_fresh(before: &Before, after: &Game) -> Vec<String> {
    let mut faults = Vec::new();
    for table in after
        .competitions
        .iter()
        .filter(|competition| competition.rules.format == CompetitionFormat::LeagueTable)
    {
        let Some(was) = before.competitions.get(&table.id) else {
            continue;
        };
        if table.season <= was.season {
            continue;
        }
        if table.standings.len() != table.participant_ids.len() {
            faults.push(format!(
                "{} has {} standings for {} participants",
                table.id,
                table.standings.len(),
                table.participant_ids.len()
            ));
        }
        if table.standings.iter().any(|row| {
            row.played != 0 || row.points != 0 || row.goals_for != 0 || row.goals_against != 0
        }) {
            faults.push(format!(
                "{} starts its new season with a played standing",
                table.id
            ));
        }
        if !has_full_schedule(table) {
            faults.push(format!("{} has an incomplete league schedule", table.id));
        }
    }
    faults
}

/// Given every player after a rollover,
/// When any season statistic is still carried over,
/// Then that is reported.
fn season_stats_are_reset(_before: &Before, after: &Game) -> Vec<String> {
    let stale: Vec<&str> = after
        .players
        .iter()
        .filter(|player| player.stats != PlayerSeasonStats::default())
        .map(|player| player.id.as_str())
        .collect();
    match stale.first() {
        Some(first) => vec![format!(
            "{} players kept last season's stats, first {first}",
            stale.len()
        )],
        None => Vec::new(),
    }
}

/// Given a country whose every division finished,
/// When no club changed division at the rollover,
/// Then that is reported — promotion and relegation once never ran in any generated world (#555).
///
/// A country whose every division finished moves at least one club between
/// divisions. Promotion and relegation that never run is a bug that leaves the
/// world looking healthy, and it shipped once.
fn finished_ladders_move_clubs(before: &Before, after: &Game) -> Vec<String> {
    let tables = domestic_tables_by_country(after);
    before
        .finished_countries
        .iter()
        .filter_map(|country| {
            let tables = tables.get(country.as_str())?;
            let moved = tables.iter().any(|table| {
                table
                    .participant_ids
                    .iter()
                    .any(|club| before.membership.get(club) != Some(&table.id))
            });
            (!moved)
                .then(|| format!("{country}'s divisions all finished but no club changed division"))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    //! Every rule is shown to fail. A rule that has never been seen to fire is
    //! not a guard, it is a comment: these corrupt a real generated world in the
    //! one way each rule exists to catch, and check that it notices, and that it
    //! stays quiet on the world as built.

    use std::sync::OnceLock;

    use super::*;
    use crate::worlds::WorldSpec;
    use ofm_core::end_of_season::is_regenerated_at_rollover;

    fn world() -> Game {
        static WORLD: OnceLock<Game> = OnceLock::new();
        WORLD
            .get_or_init(|| WorldSpec::gate(1).build().expect("the world builds"))
            .clone()
    }

    fn before(game: &Game) -> Before {
        Before::capture(game, &division_sizes(game))
    }

    fn competition<'a>(game: &'a mut Game, id: &str) -> &'a mut domain::league::League {
        game.competitions
            .iter_mut()
            .find(|competition| competition.id == id)
            .unwrap_or_else(|| panic!("{id} should exist"))
    }

    fn mentions(faults: &[String], needle: &str) -> bool {
        faults.iter().any(|fault| fault.contains(needle))
    }

    #[test]
    fn every_daily_rule_is_quiet_on_the_world_as_built() {
        let game = world();
        for (rule, check) in EVERY_DAY.iter().chain(ONCE_A_DAY_IS_PLAYED) {
            assert_eq!(
                check(&game),
                Vec::<String>::new(),
                "{rule} fired on a clean world"
            );
        }
        assert_eq!(
            ladder_violations(&game, &division_sizes(&game)),
            Vec::<String>::new()
        );
    }

    #[test]
    fn an_emptied_world_is_noticed() {
        let mut game = world();
        game.players.clear();
        assert!(mentions(&world_not_emptied(&game), "no players remain"));

        let mut game = world();
        game.teams.clear();
        assert!(mentions(&world_not_emptied(&game), "no teams remain"));
    }

    /// Given Portugal feeds England, when both have finished and England
    /// waits for the manager's screen, then Portugal may wait too.
    #[test]
    fn a_country_waiting_to_exchange_with_the_manager_is_not_overdue() {
        let mut game = world();
        for competition in &mut game.competitions {
            for fixture in &mut competition.fixtures {
                fixture.status = FixtureStatus::Completed;
            }
        }
        game.competitions
            .retain(|c| matches!(c.country_id.as_deref(), Some("PT" | "ENG")));
        assert!(mentions(&held_countries_are_renewed(&game), "PT's leagues"));
        competition(&mut game, "pt-d1")
            .berths
            .push(domain::league::Berth {
                target: "eng-d1".into(),
                rule: domain::league::BerthRule::PositionRange { from: 1, to: 1 },
                fallback_to: None,
            });
        assert!(held_countries_are_renewed(&game).is_empty());
    }

    /// Given Portugal's leagues finished before any rollover, when its cup final is
    /// still to play and then over, then only the second day reports a missed renewal.
    #[test]
    fn a_country_left_standing_after_its_season_is_noticed() {
        let mut game = world();
        let league = competition(&mut game, "pt-d1");
        for fixture in &mut league.fixtures {
            fixture.status = FixtureStatus::Completed;
        }
        let mut final_tie = league.fixtures[0].clone();
        final_tie.competition = FixtureCompetition::Cup;
        final_tie.status = FixtureStatus::Scheduled;
        final_tie.date = game.clock.today().add_days(1).to_iso();
        for cup in game
            .competitions
            .iter_mut()
            .filter(|c| c.country_id.as_deref() == Some("PT") && c.kind == CompetitionType::Cup)
        {
            for fixture in &mut cup.fixtures {
                fixture.status = FixtureStatus::Completed;
            }
        }
        competition(&mut game, "pt-d1").fixtures.push(final_tie);
        assert!(held_countries_are_renewed(&game).is_empty());

        competition(&mut game, "pt-d1")
            .fixtures
            .last_mut()
            .unwrap()
            .status = FixtureStatus::Completed;
        assert!(mentions(
            &held_countries_are_renewed(&game),
            "PT's leagues have ended and are not renewed"
        ));
        for fixture in &mut competition(&mut game, "pt-d1").fixtures {
            fixture.status = FixtureStatus::Scheduled;
        }
        assert!(held_countries_are_renewed(&game).is_empty());
    }

    /// A world whose Portuguese season was over before the career opened. The manager is in England.
    fn world_with_portugal_over() -> Game {
        let mut game = world();
        // A cup of its own would hold the country until its final.
        game.competitions
            .retain(|c| c.country_id.as_deref() != Some("PT") || c.id == "pt-d1");
        for fixture in &mut competition(&mut game, "pt-d1").fixtures {
            fixture.status = FixtureStatus::Completed;
            fixture.result = Some(domain::league::MatchResult {
                home_goals: 1,
                ..Default::default()
            });
        }
        assert!(mentions(&held_countries_are_renewed(&game), "PT's leagues"));
        game
    }

    fn unrenewed(invariants: &Invariants) -> String {
        invariants.report_of("held-countries-are-renewed")
    }

    /// Given a country whose season was over before the career opened, when the world is checked
    /// as built and no day has been played, then its old tables are not reported.
    #[test]
    fn a_country_over_before_the_first_day_is_not_overdue_yet() {
        let invariants = Invariants::new(&world_with_portugal_over());

        assert_eq!(unrenewed(&invariants), "");
    }

    /// Given the same world, when its first day ends and the old tables still stand, then they are
    /// reported on that day.
    #[test]
    fn a_country_not_renewed_on_the_first_day_is_noticed() {
        let game = world_with_portugal_over();
        let mut invariants = Invariants::new(&game);

        invariants.on_day_end(&game, 1, 1);

        assert_eq!(
            unrenewed(&invariants),
            "[season 1 day 1] held-countries-are-renewed: PT's leagues have ended and are not renewed"
        );
    }

    /// Given the same world, when the game plays its first day, then the country is on its next
    /// season that evening and nothing is reported.
    #[test]
    fn the_first_day_renews_a_country_that_was_over_before_it() {
        let mut game = world_with_portugal_over();
        let over = competition(&mut game, "pt-d1").season;
        let mut invariants = Invariants::new(&game);

        ofm_core::turn::process_day(&mut game);
        invariants.on_day_end(&game, 1, 1);

        assert_eq!(competition(&mut game, "pt-d1").season, over + 1);
        assert_eq!(unrenewed(&invariants), "");
    }

    #[test]
    fn a_player_on_a_team_that_does_not_exist_is_noticed() {
        let mut game = world();
        game.players[0].team_id = Some("ghost".to_string());
        assert!(mentions(
            &referential_integrity(&game),
            "unknown team ghost"
        ));
    }

    #[test]
    fn a_finance_at_the_bottom_of_the_range_is_noticed_not_a_panic() {
        let mut game = world();
        game.teams[0].finance = i64::MIN;
        assert!(mentions(&finances_in_range(&game), "out of range"));
    }

    #[test]
    fn a_finance_that_has_wrapped_is_noticed() {
        let mut game = world();
        game.teams[0].finance = i64::MAX;
        assert!(mentions(&finances_in_range(&game), "out of range"));
    }

    #[test]
    fn a_fixture_left_behind_by_the_calendar_is_noticed() {
        let mut game = world();
        game.clock.advance_days(10);
        let faults = no_stranded_fixture(&game);
        assert!(mentions(&faults, "still Scheduled"), "{faults:?}");
    }

    /// Given one league, and a club in it,
    /// When a cup fixture is put on a day that club already plays in the league,
    /// Then the club is reported as playing twice that day — and is not before.
    ///
    /// The world is cut down to a single competition first so the control is
    /// real: a rule that passes on the full built world could not be told from one that does not
    /// look at all.
    #[test]
    fn a_club_booked_twice_on_one_day_is_noticed() {
        let mut game = world();
        game.competitions
            .retain(|competition| competition.id == "eng-d1");
        game.competitions[0]
            .fixtures
            .retain(|fixture| fixture.competition == FixtureCompetition::League);
        assert!(
            club_rests_between_matches(&game).is_empty(),
            "a single round-robin never books a club twice inside the rest"
        );

        let league_fixture = game.competitions[0].fixtures[0].clone();
        let mut clash = league_fixture.clone();
        clash.id = "a-cup-tie-on-the-same-day".to_string();
        clash.competition = FixtureCompetition::Cup;
        game.competitions[0].fixtures.push(clash);

        let faults = club_rests_between_matches(&game);
        assert!(
            mentions(
                &faults,
                &format!(
                    "{} plays eng-d1 on {}",
                    league_fixture.home_team_id, league_fixture.date
                )
            ),
            "{faults:?}"
        );
    }

    /// Given a clash between two matches from before the career began,
    /// When the rule reads the world,
    /// Then it is noticed: those matches were played, so their clubs needed their rest.
    #[test]
    fn a_clash_dated_before_the_career_began_is_noticed() {
        let mut game = world();
        game.competitions
            .retain(|competition| competition.id == "eng-d1");
        game.competitions[0]
            .fixtures
            .retain(|fixture| fixture.competition == FixtureCompetition::League);
        let mut clash = game.competitions[0].fixtures[0].clone();
        clash.id = "a-cup-tie-from-before-the-career".to_string();
        clash.competition = FixtureCompetition::Cup;
        game.competitions[0].fixtures[0].date = "2033-01-01".to_string();
        clash.date = "2033-01-01".to_string();
        game.competitions[0].fixtures.push(clash);

        assert!(!club_rests_between_matches(&game).is_empty());
    }

    /// Given a club's league fixture and a cup tie for the same club,
    /// When the cup tie is `MIN_DAYS_BETWEEN_MATCHES - 1` days later, then it is a clash;
    ///      when it is `MIN_DAYS_BETWEEN_MATCHES` days later, it is not.
    #[test]
    fn two_matches_are_a_clash_until_the_minimum_rest_has_passed() {
        let tie_after = |days: i64| {
            let mut game = world();
            game.competitions
                .retain(|competition| competition.id == "eng-d1");
            game.competitions[0]
                .fixtures
                .retain(|fixture| fixture.competition == FixtureCompetition::League);
            let league_fixture = game.competitions[0].fixtures[0].clone();
            let day = NaiveDate::parse_from_str(&league_fixture.date, "%Y-%m-%d").unwrap();
            let mut tie = league_fixture;
            tie.id = "a-cup-tie".to_string();
            tie.competition = FixtureCompetition::Cup;
            tie.date = (day + chrono::Days::new(days.unsigned_abs()))
                .format("%Y-%m-%d")
                .to_string();
            game.competitions[0].fixtures.push(tie);
            club_rests_between_matches(&game)
        };

        let too_soon = tie_after(MIN_DAYS_BETWEEN_MATCHES - 1);
        assert!(mentions(&too_soon, "2 days apart"), "{too_soon:?}");
        assert!(tie_after(MIN_DAYS_BETWEEN_MATCHES).is_empty());
    }

    /// A friendly on a league day is how pre-season and the international
    /// breaks work, and is not what this rule is about.
    #[test]
    fn a_friendly_on_a_league_day_is_not_a_double_booking() {
        let mut game = world();
        game.competitions
            .retain(|competition| competition.id == "eng-d1");
        game.competitions[0]
            .fixtures
            .retain(|fixture| fixture.competition == FixtureCompetition::League);
        let mut friendly = game.competitions[0].fixtures[0].clone();
        friendly.id = "a-friendly".to_string();
        friendly.competition = FixtureCompetition::Friendly;
        game.competitions[0].fixtures.push(friendly);

        assert!(club_rests_between_matches(&game).is_empty());
    }

    #[test]
    fn a_completed_fixture_without_a_result_is_noticed() {
        let mut game = world();
        competition(&mut game, "eng-d1").fixtures[0].status = FixtureStatus::Completed;
        assert!(mentions(
            &completed_fixtures_have_results(&game),
            "no result"
        ));
    }

    #[test]
    fn a_standing_that_does_not_add_up_is_noticed() {
        let mut game = world();
        competition(&mut game, "eng-d1").standings[0].played = 3;
        let faults = standings_are_consistent(&game);
        assert!(
            mentions(&faults, "played != won + drawn + lost"),
            "{faults:?}"
        );
        assert!(mentions(&faults, "total games played is odd"), "{faults:?}");
    }

    #[test]
    fn a_country_that_loses_its_league_is_noticed_at_the_rollover() {
        let game = world();
        let was = before(&game);
        let mut after = game.clone();
        after
            .competitions
            .retain(|competition| competition.country_id.as_deref() != Some("PT"));
        assert!(mentions(
            &ladder_holds(&was, &after),
            "PT has clubs but no league table"
        ));
    }

    #[test]
    fn a_competition_that_vanishes_at_the_rollover_is_noticed() {
        let game = world();
        let was = before(&game);
        let mut after = game.clone();
        after
            .competitions
            .retain(|competition| competition.id != "eng-cup");
        assert!(mentions(
            &competitions_survive(&was, &after),
            "eng-cup disappeared"
        ));
    }

    /// The built world, with the cup's edition played out: a cup counts as complete (and so
    /// must advance at the rollover) only once every tie is played.
    fn world_with_a_finished_cup() -> Game {
        let mut game = world();
        for fixture in &mut competition(&mut game, "eng-cup").fixtures {
            fixture.status = FixtureStatus::Completed;
        }
        game
    }

    #[test]
    fn a_completed_competition_must_advance_by_exactly_one_season() {
        let game = world_with_a_finished_cup();
        let was = before(&game);

        // Left where it was, and jumped past a season: both wrong.
        assert!(mentions(
            &completed_competitions_advance_one_season(&was, &game),
            "eng-cup was complete in season 2033 and is now season 2033"
        ));
        let mut skipped = game.clone();
        competition(&mut skipped, "eng-cup").season += 2;
        assert!(mentions(
            &completed_competitions_advance_one_season(&was, &skipped),
            "eng-cup was complete in season 2033 and is now season 2035"
        ));

        // One season on is right.
        let mut advanced = game.clone();
        competition(&mut advanced, "eng-cup").season += 1;
        assert!(!mentions(
            &completed_competitions_advance_one_season(&was, &advanced),
            "eng-cup"
        ));
    }

    #[test]
    fn a_league_still_mid_season_is_exempt_from_advancing() {
        // A league the rollover judged unfinished is left as it is, by design, so
        // it must not be held to advancing. Mark one as started and unfinished.
        let mut game = world_with_a_finished_cup();
        let table = competition(&mut game, "eng-d1");
        table.fixtures[0].status = FixtureStatus::Completed;
        assert!(
            !is_regenerated_at_rollover(table),
            "one played, the rest still to come"
        );
        let was = before(&game);
        let faults = completed_competitions_advance_one_season(&was, &game);
        assert!(!mentions(&faults, "eng-d1"), "{faults:?}");
        assert!(
            mentions(&faults, "eng-cup"),
            "the same world must still flag a competition that did complete, or this proves nothing: {faults:?}"
        );
    }

    #[test]
    fn a_regenerated_table_that_starts_with_played_games_is_noticed() {
        let game = world();
        let was = before(&game);
        let mut after = game.clone();
        let table = competition(&mut after, "eng-d1");
        table.season += 1;
        table.standings[0].played = 1;
        let faults = regenerated_tables_are_fresh(&was, &after);
        assert!(
            mentions(&faults, "starts its new season with a played standing"),
            "{faults:?}"
        );
    }

    #[test]
    fn stats_carried_over_the_rollover_are_noticed() {
        let game = world();
        let was = before(&game);
        let mut after = game.clone();
        after.players[0].stats.goals = 4;
        assert!(mentions(
            &season_stats_are_reset(&was, &after),
            "kept last season's stats"
        ));
    }

    /// The world before and after an `eng-d1` season archived at the rollover, with one club's
    /// manager having played it 3 wins, 1 draw, 2 defeats; and that manager's id.
    fn world_with_an_archived_league_season() -> (Before, Game, String) {
        let game = world();
        let was = before(&game);
        let clubs = game
            .competitions
            .iter()
            .find(|competition| competition.id == "eng-d1")
            .expect("eng-d1 exists")
            .participant_ids
            .clone();
        let manager = game
            .managers
            .iter()
            .find(|manager| {
                manager.id != game.manager_id
                    && manager
                        .team_id
                        .as_ref()
                        .is_some_and(|team_id| clubs.contains(team_id))
            })
            .expect("an eng-d1 club has a manager");
        let team_id = manager.team_id.clone().expect("he has a club");
        let manager_id = manager.id.clone();

        let mut after = game.clone();
        archive_six_matches(&mut after, "eng-d1", &team_id);
        (was, after, manager_id)
    }

    /// Archives an edition of `competition_id` in which `team_id` played 6: 3 W, 1 D, 2 L.
    fn archive_six_matches(game: &mut Game, competition_id: &str, team_id: &str) {
        game.edition_archive
            .push(domain::edition_archive::CompletedEdition {
                competition_id: competition_id.to_string(),
                season: 1,
                completed_on: "2027-05-30".to_string(),
                champion_id: team_id.to_string(),
                participant_ids: vec![team_id.to_string()],
                standings: vec![domain::league::StandingEntry {
                    team_id: team_id.to_string(),
                    played: 6,
                    won: 3,
                    drawn: 1,
                    lost: 2,
                    goals_for: 0,
                    goals_against: 0,
                    points: 10,
                }],
                groups: Vec::new(),
                knockout_rounds: Vec::new(),
                fixtures: Vec::new(),
            });
    }

    /// Given a league-format table off the domestic ladder (a World Cup qualifying group) archived
    ///      at the rollover, 6 matches for a club whose manager kept his post
    /// When his record is unchanged by it
    /// Then nothing is reported: only a division is a league season, as `is_ladder_table` says
    #[test]
    fn a_league_format_table_off_the_ladder_expects_no_league_season() {
        let game = world();
        let was = before(&game);
        let manager = game
            .managers
            .iter()
            .find(|manager| manager.id != game.manager_id && manager.team_id.is_some())
            .expect("a club has a manager");
        let team_id = manager.team_id.clone().expect("he has a club");
        let mut after = game.clone();
        let mut qualifying = domain::league::League::new(
            "qualifying".to_string(),
            "Qualifying".to_string(),
            1,
            std::slice::from_ref(&team_id),
        );
        qualifying.kind = CompetitionType::InternationalNation;
        qualifying.scope = domain::league::CompetitionScope::International;
        after.competitions.push(qualifying);
        archive_six_matches(&mut after, "qualifying", &team_id);

        assert_eq!(
            managers_take_their_league_season(&was, &after),
            Vec::<String>::new()
        );
    }

    /// Given the user's club's division archived at the rollover, 6 matches, and the user's copy in
    ///      `game.managers` left as it was (a mirror, synced at points, that can lag between them)
    /// When the authoritative `game.manager` has the 6 matches added
    /// Then nothing is reported: the rule reads the user's record where the season end writes it
    #[test]
    fn the_users_season_is_read_from_his_own_record_not_a_stale_copy() {
        let mut game = world();
        game.sync_user_manager_record();
        let was = before(&game);
        let club = game.manager.team_id.clone().expect("the user has a club");
        let division = game
            .competitions
            .iter()
            .find(|competition| {
                is_ladder_table(competition) && competition.participant_ids.contains(&club)
            })
            .expect("the user's club has a division")
            .id
            .clone();
        let mut after = game.clone();
        archive_six_matches(&mut after, &division, &club);
        after.manager.career_stats.matches_managed += 6;

        assert_eq!(
            managers_take_their_league_season(&was, &after),
            Vec::<String>::new()
        );
    }

    /// Given an `eng-d1` season archived at the rollover, 6 matches for one club,
    /// When his manager's record is unchanged by it,
    /// Then that is reported, naming the manager.
    #[test]
    fn a_manager_whose_record_misses_his_clubs_league_season_is_noticed() {
        let (was, after, manager_id) = world_with_an_archived_league_season();

        assert!(mentions(
            &managers_take_their_league_season(&was, &after),
            &manager_id
        ));
    }

    /// Given the same archived season,
    /// When his manager's record has its 6 matches added, and nobody else's has changed,
    /// Then nothing is reported.
    #[test]
    fn a_manager_credited_with_his_clubs_league_season_is_not_reported() {
        let (was, mut after, manager_id) = world_with_an_archived_league_season();
        after
            .managers
            .iter_mut()
            .find(|manager| manager.id == manager_id)
            .expect("the manager is still there")
            .career_stats
            .matches_managed += 6;

        assert_eq!(
            managers_take_their_league_season(&was, &after),
            Vec::<String>::new()
        );
    }

    #[test]
    fn a_finished_ladder_that_moves_nobody_is_noticed() {
        let game = world();
        let mut was = before(&game);
        was.finished_countries.insert("ENG".to_string());

        assert!(mentions(
            &finished_ladders_move_clubs(&was, &game),
            "ENG's divisions all finished but no club changed division"
        ));

        // Swap a club between the two divisions: now somebody moved.
        let mut moved = game.clone();
        let promoted = competition(&mut moved, "eng-d2").participant_ids[0].clone();
        let demoted = competition(&mut moved, "eng-d1").participant_ids[0].clone();
        competition(&mut moved, "eng-d2").participant_ids[0] = demoted;
        competition(&mut moved, "eng-d1").participant_ids[0] = promoted;
        assert!(finished_ladders_move_clubs(&was, &moved).is_empty());
    }

    #[test]
    fn a_standing_whose_points_do_not_follow_its_results_is_noticed() {
        let mut game = world();
        competition(&mut game, "eng-d1").standings[0].points = 7;
        let faults = standings_are_consistent(&game);
        assert!(mentions(&faults, "points != 3 * won + drawn"), "{faults:?}");
    }

    #[test]
    fn a_standing_for_a_team_that_does_not_exist_is_noticed() {
        let mut game = world();
        competition(&mut game, "eng-d1").standings[0].team_id = "ghost".to_string();
        let faults = standings_are_consistent(&game);
        assert!(
            mentions(&faults, "standing for unknown team ghost"),
            "{faults:?}"
        );
    }

    #[test]
    fn a_regenerated_table_with_a_standing_missing_is_noticed() {
        let game = world();
        let was = before(&game);
        let mut after = game.clone();
        let table = competition(&mut after, "eng-d1");
        table.season += 1;
        table.standings.pop();
        let faults = regenerated_tables_are_fresh(&was, &after);
        assert!(mentions(&faults, "standings for"), "{faults:?}");
    }

    #[test]
    fn two_standings_for_one_team_are_noticed() {
        let mut game = world();
        let table = competition(&mut game, "eng-d1");
        let again = table.standings[0].clone();
        table.standings.push(again);
        let faults = standings_are_consistent(&game);
        assert!(mentions(&faults, "has two standings for"), "{faults:?}");
    }

    #[test]
    fn goals_that_are_scored_but_never_conceded_are_noticed() {
        let mut game = world();
        competition(&mut game, "eng-d1").standings[0].goals_for = 3;
        let faults = standings_are_consistent(&game);
        assert!(
            mentions(&faults, "goals for 3 != goals against 0"),
            "{faults:?}"
        );
    }

    #[test]
    fn a_staff_member_on_a_team_that_does_not_exist_is_noticed() {
        let mut game = world();
        game.staff[0].team_id = Some("ghost".to_string());
        assert!(mentions(&referential_integrity(&game), "staff"));
        assert!(mentions(
            &referential_integrity(&game),
            "unknown team ghost"
        ));
    }

    #[test]
    fn the_world_cup_may_be_retired_at_the_rollover_but_nothing_else_may() {
        let game = world();
        let was = before(&game);
        let world_cup: Vec<String> = game
            .competitions
            .iter()
            .filter(|competition| {
                is_world_cup_competition(competition) || is_world_cup_qualifying(competition)
            })
            .map(|competition| competition.id.clone())
            .collect();
        assert!(
            !world_cup.is_empty(),
            "a 2033 start has World Cup qualifying under way, so there is one to retire"
        );

        let mut after = game.clone();
        after.competitions.retain(|competition| {
            !world_cup.contains(&competition.id) && competition.id != "eng-cup"
        });

        let faults = competitions_survive(&was, &after);
        assert!(mentions(&faults, "eng-cup disappeared"), "{faults:?}");
        for id in &world_cup {
            assert!(
                !mentions(&faults, id),
                "{id} may legitimately go: {faults:?}"
            );
        }
    }

    /// Given a fresh annual table or a fresh Clausura,
    /// When one league fixture is missing,
    /// Then the harness reports the incomplete schedule for that table.
    #[test]
    fn a_regenerated_table_missing_part_of_its_schedule_is_noticed() {
        let game = world();
        let was = before(&game);
        for id in ["eng-d1", "ar-d1-clausura"] {
            let mut after = game.clone();
            competition(&mut after, id).season += 1;
            assert!(regenerated_tables_are_fresh(&was, &after).is_empty());
            let table = competition(&mut after, id);
            let index = table
                .fixtures
                .iter()
                .position(|fixture| fixture.counts_for_league_standings())
                .unwrap();
            table.fixtures.remove(index);
            let faults = regenerated_tables_are_fresh(&was, &after);
            assert!(
                mentions(&faults, &format!("{id} has an incomplete league schedule")),
                "{faults:?}"
            );
        }
    }

    #[test]
    fn only_a_country_with_a_ladder_whose_every_division_finished_counts_as_finished() {
        let mut game = world();
        assert!(
            before(&game).finished_countries.is_empty(),
            "nothing has been played yet"
        );

        for id in ["eng-d1", "eng-d2"] {
            for fixture in &mut competition(&mut game, id).fixtures {
                fixture.status = FixtureStatus::Completed;
            }
        }
        // Portugal has one table and Argentina one division played twice: neither
        // has a ladder to climb, finished or not.
        for id in ["pt-d1", "ar-d1-apertura", "ar-d1-clausura"] {
            for fixture in &mut competition(&mut game, id).fixtures {
                fixture.status = FixtureStatus::Completed;
            }
        }

        let finished = before(&game).finished_countries;
        assert_eq!(
            finished.iter().map(String::as_str).collect::<Vec<_>>(),
            ["ENG"]
        );
    }

    #[test]
    fn a_daily_fault_is_recorded_once_however_long_it_lasts() {
        let mut game = world();
        game.players[0].team_id = Some("ghost".to_string());
        let mut invariants = Invariants::new(&game);
        let recorded = invariants.violations().len();
        assert!(recorded > 0, "the corrupted world starts with the fault");

        for day in 1..=5 {
            invariants.on_day_end(&game, 1, day);
        }

        assert_eq!(invariants.violations().len(), recorded);
    }

    /// Given one rule that fails more often than the cap and another that fails once,
    /// When both are recorded,
    /// Then the flood is cut at the cap with a count of the rest, and the other rule is still kept.
    #[test]
    fn a_rule_that_fails_everywhere_is_capped_without_hiding_another() {
        let mut invariants = Invariants::new(&world());

        for n in 0..MAX_RECORDED + 3 {
            invariants.record(1, None, "flood", format!("fault {n}"), false);
        }
        invariants.record(1, None, "quiet", "one fault".to_string(), false);

        let flood = invariants.report_of("flood");
        assert_eq!(flood.lines().count(), MAX_RECORDED + 1);
        assert!(
            flood.ends_with("... and 3 more flood not recorded"),
            "{flood}"
        );
        assert!(invariants.report_of("quiet").contains("one fault"));
    }

    fn an_empty_report() -> domain::league::CompactMatchReport {
        let side = domain::league::CompactTeamMatchStats {
            possession_pct: 50,
            shots: 0,
            shots_on_target: 0,
            fouls: 0,
            corners: 0,
            yellow_cards: 0,
            red_cards: 0,
        };
        domain::league::CompactMatchReport {
            total_minutes: 90,
            home_stats: side.clone(),
            away_stats: side,
            events: Vec::new(),
        }
    }

    /// Completes the first scheduled club fixture on `day` with a result and no report, and
    /// returns the competition and fixture it was.
    fn complete_a_club_fixture_without_report(game: &mut Game, day: &str) -> (String, String) {
        let competition = game
            .competitions
            .iter_mut()
            .filter(|competition| competition.kind != CompetitionType::InternationalNation)
            .find(|competition| {
                competition
                    .fixtures
                    .iter()
                    .any(|fixture| fixture.status == FixtureStatus::Scheduled)
            })
            .expect("the world has a club fixture to play");
        let fixture = competition
            .fixtures
            .iter_mut()
            .find(|fixture| fixture.status == FixtureStatus::Scheduled)
            .expect("checked above");
        fixture.status = FixtureStatus::Completed;
        fixture.date = day.to_string();
        fixture.result = Some(domain::league::MatchResult {
            home_goals: 1,
            away_goals: 0,
            ..Default::default()
        });
        (competition.id.clone(), fixture.id.clone())
    }

    /// Given a club fixture played during the career with a result and no report,
    /// When the rule reads the world,
    /// Then the fixture is named; with a report it is not.
    #[test]
    fn a_played_club_fixture_without_a_report_is_noticed() {
        let mut game = world();
        let day = game.clock.current_date.format("%Y-%m-%d").to_string();
        let (owner, fixture_id) = complete_a_club_fixture_without_report(&mut game, &day);

        let faults = completed_club_fixtures_have_reports(&game);
        assert!(
            mentions(&faults, &format!("{owner} fixture {fixture_id}")),
            "{faults:?}"
        );

        let fixture = game
            .competitions
            .iter_mut()
            .filter(|competition| competition.id == owner)
            .flat_map(|competition| competition.fixtures.iter_mut())
            .find(|fixture| fixture.id == fixture_id)
            .unwrap();
        fixture.result.as_mut().unwrap().report = Some(an_empty_report());
        assert!(completed_club_fixtures_have_reports(&game).is_empty());
    }

    /// Given a fixture completed without a report in a competition the player does not follow,
    /// When the rule reads the world,
    /// Then it is reported like any other.
    #[test]
    fn an_unfollowed_competition_needs_its_reports_too() {
        let mut game = world();
        let day = game.clock.current_date.format("%Y-%m-%d").to_string();
        complete_a_club_fixture_without_report(&mut game, &day);
        game.followed_competition_ids = vec!["some-other-competition".to_string()];

        assert!(!completed_club_fixtures_have_reports(&game).is_empty());
    }

    /// Given a match forfeited during the career, because a side had nobody to field,
    /// When the rule reads the world,
    /// Then it is reported: the reason on the result does not excuse it.
    #[test]
    fn a_forfeited_match_is_noticed() {
        let mut game = world();
        let day = game.clock.current_date.format("%Y-%m-%d").to_string();
        let (_, fixture_id) = complete_a_club_fixture_without_report(&mut game, &day);
        game.competitions
            .iter_mut()
            .flat_map(|competition| competition.fixtures.iter_mut())
            .filter(|fixture| fixture.id == fixture_id)
            .filter_map(|fixture| fixture.result.as_mut())
            .for_each(|result| {
                result.unplayed = Some(domain::league::UnplayedReason::NoSideToField);
            });

        let faults = completed_club_fixtures_have_reports(&game);

        assert!(mentions(&faults, &fixture_id), "{faults:?}");
    }

    /// Given a fixture completed without a report before the career began,
    /// When the rule reads the world,
    /// Then it is reported: a match from before the career is played as one during it.
    #[test]
    fn a_fixture_from_before_the_career_needs_its_report_too() {
        let mut game = world();
        let (_, fixture_id) = complete_a_club_fixture_without_report(&mut game, "2000-01-01");

        let faults = completed_club_fixtures_have_reports(&game);

        assert!(mentions(&faults, &fixture_id), "{faults:?}");
    }
}
