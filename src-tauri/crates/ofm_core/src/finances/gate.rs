//! Gate income: every club is paid for each home fixture it completes, in any competition.
//!
//! A gate is keyed on its fixture, not on the week it falls in: the post's id is derived from the
//! fixture id, so the journal itself records which fixtures have been paid. A fixture is paid once
//! whatever day payday runs, across a rollover, and again only if its first post never landed.

use std::collections::{HashMap, HashSet};

use domain::date::Day;
use domain::finance::CashKind;
use domain::league::{Fixture, FixtureStatus};
use rand::RngExt;

use super::journal::{PostRequest, post_all};
use crate::game::Game;

const GATE_POST_PREFIX: &str = "gate-";

/// The legacy Monday paid the home fixtures of the six days before it and of the day itself. The
/// first settlement on a save that predates per-fixture gates reaches back the same distance, so
/// the week straddling the cutover is paid once and nothing before it is paid retroactively.
const LEGACY_GATE_WINDOW_DAYS: i64 = 6;

/// Payday runs every Monday, so an edition archived more than this many days ago has already been
/// through a settlement since and holds nothing that a later one should pay.
const PAYDAY_INTERVAL_DAYS: i64 = 7;

fn gate_post_id(fixture_id: &str) -> String {
    format!("{GATE_POST_PREFIX}{fixture_id}")
}

/// What `host_capacity` seats take for `fixture`. A pure function of the fixture and the seed, so
/// the finance snapshot's forecast and payday's post cannot disagree. `None` when it cannot be
/// priced (see [`gate_takings`]).
pub fn expected_gate(game: &Game, host_capacity: u32, fixture: &Fixture) -> Option<i64> {
    let mut rng = game.rng_for(&format!("finances/gate/{}", fixture.id), &fixture.date);
    let attendance_percent: i64 = rng.random_range(60..=92);
    let ticket_price: i64 = rng.random_range(15..=25);
    gate_takings(host_capacity, attendance_percent, ticket_price)
}

/// Capacity times the share of it that came times the price, in whole euros. `None` for a negative
/// price or a product past `i64`: such a gate is not posted at all, never posted clamped.
pub fn gate_takings(capacity: u32, attendance_percent: i64, ticket_price: i64) -> Option<i64> {
    if ticket_price < 0 {
        return None;
    }
    if capacity == 0 || attendance_percent <= 0 {
        return Some(0);
    }
    i64::from(capacity)
        .checked_mul(attendance_percent)
        .and_then(|crowd_percent| crowd_percent.checked_mul(ticket_price))
        .map(|takings| takings / 100)
}

/// The gates `team_id` is due over the next seven days, counting today: the home fixtures it has
/// not played yet, and every completed one the coming payday has still to pay. A day's payday runs
/// when the turn leaves that day, so Saturday's gate is still owed on Sunday and all of Monday.
pub fn expected_gate_next_week(game: &Game, team_id: &str, host_capacity: u32) -> i64 {
    let today = game.clock.today();
    let owed = due_fixtures(game, settlement_window_start(game, today), today);
    fixtures_to_play_next_week(game)
        .chain(owed)
        .filter(|fixture| fixture.home_team_id == team_id)
        .filter_map(|fixture| expected_gate(game, host_capacity, fixture))
        .sum()
}

/// [`expected_gate_next_week`] for every club at once, each at its own stadium's capacity, in one
/// pass over the fixtures. `owed` is what today's settlement left unpaid ([`settle_gate_income`]), so
/// the journal is not read for it again. A club with no gate due is absent.
pub(super) fn expected_gates_next_week_by_club(
    game: &Game,
    owed: &[Fixture],
) -> HashMap<String, i64> {
    let capacities: HashMap<&str, u32> = game
        .teams
        .iter()
        .map(|team| (team.id.as_str(), team.stadium_capacity))
        .collect();
    let mut gates: HashMap<String, i64> = HashMap::new();
    for fixture in fixtures_to_play_next_week(game).chain(owed) {
        let Some(&capacity) = capacities.get(fixture.home_team_id.as_str()) else {
            continue;
        };
        if let Some(takings) = expected_gate(game, capacity, fixture) {
            *gates.entry(fixture.home_team_id.clone()).or_insert(0) += takings;
        }
    }
    gates
}

/// Every fixture still to be played over the next seven days, counting today, whoever hosts it.
fn fixtures_to_play_next_week(game: &Game) -> impl Iterator<Item = &Fixture> {
    let today = game.clock.today();
    let week_end = today.add_days(7);
    game.competitions_in_play()
        .iter()
        .flat_map(|competition| competition.fixtures.iter())
        .filter(|fixture| fixture.status != FixtureStatus::Completed)
        .filter(move |fixture| {
            fixture_date(fixture).is_some_and(|date| date >= today && date < week_end)
        })
}

/// Pay every club for each home fixture it has completed and not yet been paid for.
///
/// Each fixture is its own journal batch: a gate that cannot be posted leaves the rest posted and
/// itself unpaid, so the next settlement tries it again. Returns every fixture that was due and has no
/// post, one that took nothing included.
pub fn settle_gate_income(game: &mut Game, today: Day) -> Vec<Fixture> {
    settle_gates(game, today, |_| true)
}

/// [`settle_gate_income`] for the home fixtures of `competitions` only, whose tables are about to be
/// replaced. Every other gate is left to Monday's payday.
pub(crate) fn settle_gates_of(game: &mut Game, today: Day, competitions: &HashSet<String>) {
    settle_gates(game, today, |fixture| {
        competitions.contains(&fixture.competition_id)
    });
}

fn settle_gates(
    game: &mut Game,
    today: Day,
    is_settled_now: impl Fn(&Fixture) -> bool,
) -> Vec<Fixture> {
    let settled_from = settlement_start(game, today);
    let due: Vec<Fixture> = due_fixtures(game, settled_from, today)
        .into_iter()
        .filter(|&fixture| is_settled_now(fixture))
        .cloned()
        .collect();

    let mut owed = Vec::new();
    for fixture in due {
        if !pay_gate(game, &fixture, today) {
            owed.push(fixture);
        }
    }
    owed
}

/// Whether `fixture`'s gate is in the journal now. It is not when the gate can't be priced or posted,
/// or takes nothing.
fn pay_gate(game: &mut Game, fixture: &Fixture, today: Day) -> bool {
    let Some(capacity) = game
        .teams
        .iter()
        .find(|team| team.id == fixture.home_team_id)
        .map(|team| team.stadium_capacity)
    else {
        return false;
    };
    let Some(takings) = expected_gate(game, capacity, fixture) else {
        log::error!("gate for fixture {} cannot be priced", fixture.id);
        return false;
    };
    let request = PostRequest::new(&fixture.home_team_id, takings, CashKind::Matchday, today)
        .with_id(gate_post_id(&fixture.id));
    match post_all(game, std::slice::from_ref(&request)) {
        Ok(posted) => !posted.is_empty(),
        Err(err) => {
            log::error!("gate post for fixture {} failed: {err}", fixture.id);
            false
        }
    }
}

/// The first date a completed fixture can be paid for. Fixed the first time gates are settled and
/// saved with the game, so a fixture played before per-fixture gates existed is never paid.
///
/// It is the day after the last legacy payday that posted a gate, so a first settlement on any
/// weekday (the rollover's, say) cannot overlap the week that payday already paid. It never reaches
/// back further than the old weekly window, so a save whose last legacy gate is weeks old is not
/// paid for the weeks in between.
fn settlement_start(game: &mut Game, today: Day) -> Day {
    let start = settlement_window_start(game, today);
    if game.gate_settled_from.is_none() {
        game.gate_settled_from = Some(start.to_iso());
    }
    start
}

/// [`settlement_start`] without fixing it: what a settlement today would take as its first date.
/// The forecast reads it, so it never stores the cutover a payday has yet to fix.
fn settlement_window_start(game: &Game, today: Day) -> Day {
    let stored = game
        .gate_settled_from
        .as_deref()
        .and_then(Day::parse_lenient);
    if let Some(date) = stored {
        return date;
    }
    let legacy_reach = today.add_days(-LEGACY_GATE_WINDOW_DAYS);
    last_legacy_payday(game)
        .map(|payday| payday.add_days(1))
        .map_or(legacy_reach, |after_payday| after_payday.max(legacy_reach))
}

/// The completed fixtures a settlement today would pay: played from `settled_from` to `today`,
/// with a result, and not paid yet, each once. Settling and forecasting share it, so the forecast
/// can never count a gate payday would not pay, or miss one it would.
fn due_fixtures(game: &Game, settled_from: Day, today: Day) -> Vec<&Fixture> {
    let mut seen = HashSet::new();
    // A rollover clears the fixtures of the edition it archives, so a gate that failed before it
    // is retried from the archive. An edition completed before the cutover, or before the previous
    // payday, has nothing left to pay: bounding the scan keeps it from growing with the archive.
    let archived_since = settled_from
        .max(today.add_days(-PAYDAY_INTERVAL_DAYS))
        .to_iso();
    let archived = game
        .edition_archive
        .iter()
        .filter(|edition| edition.completed_on >= archived_since)
        .flat_map(|edition| edition.fixtures.iter());
    let in_play = game
        .competitions_in_play()
        .iter()
        .flat_map(|competition| competition.fixtures.iter());
    let played = in_play
        .chain(archived)
        .filter(|fixture| {
            fixture.status == FixtureStatus::Completed
                && fixture.result.is_some()
                && fixture_date(fixture).is_some_and(|date| date >= settled_from && date <= today)
                && seen.insert(fixture.id.as_str())
        })
        .collect();
    without_the_paid(game, played)
}

/// `played` without the fixtures whose gate is in the journal. The whole journal is read, because it
/// is not in date order (one rebuilt from an old save's ledgers goes club by club): where a post
/// stands, or how old it is, says nothing about the others.
fn without_the_paid<'a>(game: &Game, played: Vec<&'a Fixture>) -> Vec<&'a Fixture> {
    if played.is_empty() {
        return played;
    }
    let mut unpaid: HashSet<&str> = played.iter().map(|fixture| fixture.id.as_str()).collect();
    for post in game.cash_journal.iter() {
        if post.kind == CashKind::Matchday
            && let Some(fixture_id) = post.id.strip_prefix(GATE_POST_PREFIX)
        {
            unpaid.remove(fixture_id);
        }
    }
    played
        .into_iter()
        .filter(|fixture| unpaid.contains(fixture.id.as_str()))
        .collect()
}

/// The latest date the weekly gate of the old code posted: a `Matchday` post with a generated id
/// rather than one keyed on its fixture.
fn last_legacy_payday(game: &Game) -> Option<Day> {
    game.cash_journal
        .iter()
        .filter(|post| post.kind == CashKind::Matchday && !post.id.starts_with(GATE_POST_PREFIX))
        .filter_map(|post| Day::parse_lenient(&post.date))
        .max()
}

fn fixture_date(fixture: &Fixture) -> Option<Day> {
    Day::parse_lenient(&fixture.date)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::GameClock;
    use domain::league::{FixtureCompetition, League, MatchResult, Postponement, RescheduleReason};
    use domain::manager::Manager;
    use domain::team::Team;

    const CAPACITY: u32 = 30_000;

    fn team(id: &str) -> Team {
        let mut team = Team::new(
            id.to_string(),
            id.to_string(),
            id[..3].to_string(),
            "England".to_string(),
            "Testville".to_string(),
            format!("{id} Ground"),
            CAPACITY,
        );
        team.finance = 1_000_000;
        team
    }

    fn game_on(year: i32, month: u32, day: u32) -> Game {
        let clock = GameClock::new(Day::from_ymd(year, month, day).unwrap().noon().into());
        let mut manager = Manager::new(
            "mgr-user".to_string(),
            "Alex".to_string(),
            "Boss".to_string(),
            "1980-01-01".to_string(),
            "England".to_string(),
        );
        manager.hire("user".to_string());
        let teams = ["user", "rival", "hosts", "guests"].map(team).to_vec();
        Game::new(clock, manager, teams, vec![], vec![], vec![])
    }

    /// 2025-06-16 is a Monday.
    fn monday() -> Game {
        game_on(2025, 6, 16)
    }

    fn played(id: &str, date: &str, home: &str, away: &str) -> Fixture {
        Fixture {
            id: id.to_string(),
            date: date.to_string(),
            home_team_id: home.to_string(),
            away_team_id: away.to_string(),
            status: FixtureStatus::Completed,
            result: Some(MatchResult::default()),
            ..Default::default()
        }
    }

    fn scheduled(id: &str, date: &str, home: &str, away: &str) -> Fixture {
        Fixture {
            status: FixtureStatus::Scheduled,
            result: None,
            ..played(id, date, home, away)
        }
    }

    fn competition(id: &str, fixtures: Vec<Fixture>) -> League {
        League {
            id: id.to_string(),
            fixtures,
            ..Default::default()
        }
    }

    fn user_league() -> League {
        competition(
            "user-league",
            vec![played("u1", "2025-06-14", "user", "rival")],
        )
    }

    fn gates_of<'a>(game: &'a Game, club: &str) -> Vec<&'a domain::finance::CashPost> {
        game.cash_journal
            .iter()
            .filter(|post| post.club_id == club && post.kind == CashKind::Matchday)
            .collect()
    }

    fn settle_today(game: &mut Game) {
        let today = game.clock.today();
        settle_gate_income(game, today);
    }

    fn gate_for(game: &Game, fixture_id: &str) -> i64 {
        let fixture = game
            .competitions_in_play()
            .iter()
            .flat_map(|competition| competition.fixtures.iter())
            .find(|fixture| fixture.id == fixture_id)
            .unwrap();
        expected_gate(game, CAPACITY, fixture).unwrap()
    }

    /// Given a club outside the user's league with a completed home league fixture on Saturday
    ///       and a completed home cup fixture on Wednesday,
    /// When payday runs,
    /// Then it receives exactly two `Matchday` posts, each the expected gate of its fixture.
    #[test]
    fn a_club_outside_the_users_league_is_paid_for_every_home_fixture_in_any_competition() {
        let mut game = monday();
        let mut cup = competition("cup", vec![played("c1", "2025-06-11", "hosts", "guests")]);
        cup.fixtures[0].competition = FixtureCompetition::Cup;
        game.competitions = vec![
            user_league(),
            competition(
                "other-league",
                vec![played("l1", "2025-06-14", "hosts", "guests")],
            ),
            cup,
        ];
        game.sync_legacy_league();

        crate::finances::process_weekly_finances(&mut game);

        let mut paid: Vec<i64> = gates_of(&game, "hosts")
            .iter()
            .map(|post| post.amount)
            .collect();
        let mut expected = vec![gate_for(&game, "l1"), gate_for(&game, "c1")];
        paid.sort_unstable();
        expected.sort_unstable();
        assert_eq!(paid, expected);
        assert!(expected.iter().all(|gate| *gate > 0));
    }

    /// Given an away win, a home fixture postponed to Wednesday and a completed home fixture,
    /// When payday runs, and the postponed fixture is played and the next payday runs,
    /// Then only the completed home fixture pays the first time, and the postponed one pays once
    ///      after it is played.
    #[test]
    fn away_and_postponed_fixtures_pay_nothing_until_a_home_fixture_is_played() {
        let mut game = monday();
        let mut postponed = scheduled("moved", "2025-06-18", "hosts", "rival");
        postponed.postponement = Some(Postponement {
            original_date: "2025-06-14".to_string(),
            reason: RescheduleReason::CupTie,
        });
        game.competitions = vec![competition(
            "league",
            vec![
                played("away", "2025-06-13", "guests", "hosts"),
                postponed,
                played("home", "2025-06-15", "hosts", "guests"),
            ],
        )];

        settle_today(&mut game);
        let first: Vec<i64> = gates_of(&game, "hosts")
            .iter()
            .map(|post| post.amount)
            .collect();
        assert_eq!(first, vec![gate_for(&game, "home")]);

        let moved = &mut game.competitions[0].fixtures[1];
        moved.status = FixtureStatus::Completed;
        moved.result = Some(MatchResult::default());
        let next_monday = Day::from_ymd(2025, 6, 23).unwrap();
        settle_gate_income(&mut game, next_monday);
        settle_gate_income(&mut game, next_monday);

        assert_eq!(gates_of(&game, "hosts").len(), 2);
        assert_eq!(gates_of(&game, "hosts")[1].amount, gate_for(&game, "moved"));
    }

    /// Given home fixtures on the last day of one season and the first day of the next,
    /// When gates are settled at the rollover and again on the Monday after it,
    /// Then each fixture is paid exactly once.
    #[test]
    fn a_fixture_is_paid_once_across_the_rollover() {
        let mut game = game_on(2025, 6, 15);
        game.competitions = vec![competition(
            "league",
            vec![played("last", "2025-06-15", "hosts", "guests")],
        )];
        settle_today(&mut game);

        game.competitions = vec![competition(
            "league",
            vec![
                played("last", "2025-06-15", "hosts", "guests"),
                played("first", "2025-06-16", "hosts", "guests"),
            ],
        )];
        let monday = Day::from_ymd(2025, 6, 16).unwrap();
        settle_gate_income(&mut game, monday);
        settle_gate_income(&mut game, monday);

        let ids: Vec<&str> = gates_of(&game, "hosts")
            .iter()
            .map(|post| post.id.as_str())
            .collect();
        assert_eq!(ids, vec!["gate-last", "gate-first"]);
    }

    /// Given a gate that fails to post on the last day of a season,
    /// When the rollover archives the edition and clears its fixtures, and the next payday runs,
    /// Then the archived fixture is paid once, alongside the new season's.
    #[test]
    fn a_gate_that_failed_before_the_rollover_is_paid_from_the_archive() {
        let mut game = game_on(2025, 6, 15);
        let last = played("last", "2025-06-15", "hosts", "guests");
        game.competitions = vec![competition("league", vec![last.clone()])];
        let hosts = game
            .teams
            .iter()
            .position(|team| team.id == "hosts")
            .unwrap();
        game.teams[hosts].finance = i64::MAX;
        settle_today(&mut game);
        assert!(gates_of(&game, "hosts").is_empty());

        game.edition_archive
            .push(domain::edition_archive::CompletedEdition {
                competition_id: "league".to_string(),
                season: 2025,
                completed_on: "2025-06-15".to_string(),
                champion_id: "hosts".to_string(),
                participant_ids: vec!["hosts".to_string(), "guests".to_string()],
                standings: vec![],
                groups: vec![],
                knockout_rounds: vec![],
                fixtures: vec![last],
            });
        game.competitions = vec![competition(
            "league",
            vec![played("first", "2025-06-16", "hosts", "guests")],
        )];
        game.teams[hosts].finance = 1_000_000;
        let monday = Day::from_ymd(2025, 6, 16).unwrap();
        settle_gate_income(&mut game, monday);
        settle_gate_income(&mut game, monday);

        let ids: Vec<&str> = gates_of(&game, "hosts")
            .iter()
            .map(|post| post.id.as_str())
            .collect();
        assert_eq!(ids, vec!["gate-first", "gate-last"]);
    }

    /// Given an Apertura and a Clausura that both list the same club,
    /// When each of its home fixtures is completed and payday runs,
    /// Then each pays once.
    #[test]
    fn each_half_of_a_split_season_pays_its_own_home_fixtures() {
        let mut game = monday();
        game.competitions = vec![
            competition(
                "apertura",
                vec![played("a1", "2025-06-12", "hosts", "guests")],
            ),
            competition(
                "clausura",
                vec![played("c1", "2025-06-15", "hosts", "rival")],
            ),
        ];

        settle_today(&mut game);
        settle_today(&mut game);

        let ids: Vec<&str> = gates_of(&game, "hosts")
            .iter()
            .map(|post| post.id.as_str())
            .collect();
        assert_eq!(ids, vec!["gate-a1", "gate-c1"]);
    }

    /// Given an empty stadium or nobody coming, Then the gate is 0; given a negative price or a
    /// product past `i64`, Then the gate is refused rather than posted.
    #[test]
    fn the_gate_is_zero_for_an_empty_ground_and_refused_when_it_cannot_be_priced() {
        assert_eq!(gate_takings(0, 80, 20), Some(0));
        assert_eq!(gate_takings(30_000, 0, 20), Some(0));
        assert_eq!(gate_takings(30_000, 80, 20), Some(480_000));
        assert_eq!(gate_takings(30_000, 80, 0), Some(0));
        assert_eq!(gate_takings(30_000, -5, 20), Some(0));
        assert_eq!(gate_takings(30_000, 80, -1), None);
        assert_eq!(gate_takings(u32::MAX, i64::MAX / 2, 20), None);
    }

    /// Given one home fixture in the next seven days,
    /// When the snapshot is read before it is played and payday runs after,
    /// Then the snapshot's expected gate equals the posted amount to the euro.
    #[test]
    fn the_snapshot_forecasts_exactly_what_payday_posts() {
        let mut game = monday();
        game.competitions = vec![competition(
            "league",
            vec![scheduled("next", "2025-06-21", "user", "rival")],
        )];
        game.sync_legacy_league();
        let snapshot = crate::finances::team_finance_snapshot(&game, "user").unwrap();
        let forecast = snapshot.weekly_recurring_income
            - snapshot.weekly_sponsor_income
            - crate::finances::commercial::weekly_commercial_income(&game, "user");

        let fixture = &mut game.competitions[0].fixtures[0];
        fixture.status = FixtureStatus::Completed;
        fixture.result = Some(MatchResult::default());
        game.clock = GameClock::new(Day::from_ymd(2025, 6, 23).unwrap().noon().into());
        settle_today(&mut game);

        assert!(forecast > 0);
        assert_eq!(gates_of(&game, "user")[0].amount, forecast);
    }

    /// Given the same state twice, When payday runs on each, Then every gate is identical.
    #[test]
    fn the_same_state_pays_the_same_gates() {
        let run = || {
            let mut game = monday();
            game.competitions = vec![competition(
                "league",
                vec![
                    played("g1", "2025-06-12", "hosts", "guests"),
                    played("g2", "2025-06-15", "user", "rival"),
                ],
            )];
            settle_today(&mut game);
            game.cash_journal
                .iter()
                .filter(|post| post.kind == CashKind::Matchday)
                .map(|post| (post.id.clone(), post.amount))
                .collect::<Vec<_>>()
        };

        assert_eq!(run(), run());
        assert_eq!(run().len(), 2);
    }

    /// Given a completed home fixture whose post cannot be committed (the club's cash would
    /// overflow),
    /// When payday runs, the club is repaired and payday runs again,
    /// Then the failed attempt did not mark the fixture paid, and it is paid once.
    #[test]
    fn a_gate_that_failed_to_post_is_paid_by_the_next_settlement() {
        let mut game = monday();
        game.competitions = vec![competition(
            "league",
            vec![played("f1", "2025-06-14", "hosts", "guests")],
        )];
        let hosts = game
            .teams
            .iter()
            .position(|team| team.id == "hosts")
            .unwrap();
        game.teams[hosts].finance = i64::MAX - 1;

        settle_today(&mut game);
        assert!(gates_of(&game, "hosts").is_empty());

        game.teams[hosts].finance = 0;
        settle_today(&mut game);
        settle_today(&mut game);

        assert_eq!(gates_of(&game, "hosts").len(), 1);
    }

    /// Given a journal out of date order, as one rebuilt from an old save's ledgers is: Saturday's
    ///       gate is its first post and has an old date, and older and newer posts follow it
    /// When this payday and the next one run
    /// Then Saturday's fixture is not paid again: what it was paid is found wherever it stands
    #[test]
    fn a_gate_is_found_paid_wherever_its_post_stands_in_the_journal() {
        let mut game = monday();
        let paid = PostRequest::new(
            "hosts",
            480_000,
            CashKind::Matchday,
            Day::from_ymd(2024, 7, 1).unwrap(),
        );
        let wages_on = |day: Day| PostRequest::new("hosts", -1_000, CashKind::PlayerWages, day);
        post_all(
            &mut game,
            &[
                paid.with_id(gate_post_id("saturday")),
                wages_on(Day::from_ymd(2025, 6, 9).unwrap()),
                wages_on(Day::from_ymd(2023, 1, 2).unwrap()),
            ],
        )
        .unwrap();
        game.competitions = vec![competition(
            "league",
            vec![played("saturday", "2025-06-14", "hosts", "guests")],
        )];

        settle_today(&mut game);
        settle_gate_income(&mut game, Day::from_ymd(2025, 6, 23).unwrap());

        assert_eq!(gates_of(&game, "hosts").len(), 1);
        assert_eq!(expected_gate_next_week(&game, "hosts", CAPACITY), 0);
    }

    /// Given a save from before per-fixture gates, with home fixtures played three weeks ago and
    ///       on Saturday,
    /// When it is opened and the next two paydays run,
    /// Then Saturday's fixture is paid, the old one never is, and the cutover date is kept.
    #[test]
    fn a_save_from_before_per_fixture_gates_is_not_paid_retroactively() {
        let mut game = monday();
        assert_eq!(game.gate_settled_from, None);
        game.competitions = vec![competition(
            "league",
            vec![
                played("old", "2025-05-24", "hosts", "guests"),
                played("recent", "2025-06-14", "hosts", "guests"),
            ],
        )];

        settle_today(&mut game);
        settle_gate_income(&mut game, Day::from_ymd(2025, 6, 23).unwrap());

        let ids: Vec<&str> = gates_of(&game, "hosts")
            .iter()
            .map(|post| post.id.as_str())
            .collect();
        assert_eq!(ids, vec!["gate-recent"]);
        assert_eq!(game.gate_settled_from.as_deref(), Some("2025-06-10"));
    }

    /// Given home fixtures today, seven days out and thirty days out,
    /// When the snapshot is read,
    /// Then its expected gate is today's fixture alone.
    #[test]
    fn the_forecast_counts_only_the_home_fixtures_of_the_next_seven_days() {
        let mut game = monday();
        game.competitions = vec![competition(
            "league",
            vec![
                scheduled("today", "2025-06-16", "user", "rival"),
                scheduled("in-seven", "2025-06-23", "user", "rival"),
                scheduled("in-thirty", "2025-07-16", "user", "rival"),
            ],
        )];
        game.sync_legacy_league();

        let snapshot = crate::finances::team_finance_snapshot(&game, "user").unwrap();
        let forecast = snapshot.weekly_recurring_income
            - snapshot.weekly_sponsor_income
            - crate::finances::commercial::weekly_commercial_income(&game, "user");

        assert_eq!(forecast, gate_for(&game, "today"));
    }

    /// Given clubs of different stadium sizes, each with a mix of gates due next week (one to play,
    ///       one played and unpaid) and gates that are not (a later fixture, an away one)
    /// When every club's gates are read at once
    /// Then each club's total is what its own forecast says, at its own capacity, and a club with
    ///      nothing due is absent
    #[test]
    fn every_clubs_gates_read_at_once_match_each_clubs_own_forecast() {
        let mut game = monday();
        game.teams[1].stadium_capacity = 12_000;
        game.competitions = vec![competition(
            "league",
            vec![
                scheduled("user-today", "2025-06-16", "user", "rival"),
                played("rival-saturday", "2025-06-14", "rival", "hosts"),
                scheduled("rival-wednesday", "2025-06-18", "rival", "user"),
                scheduled("hosts-later", "2025-07-16", "hosts", "guests"),
            ],
        )];
        game.sync_legacy_league();

        let today = game.clock.today();
        let owed: Vec<Fixture> = due_fixtures(&game, settlement_window_start(&game, today), today)
            .into_iter()
            .cloned()
            .collect();
        let gates = expected_gates_next_week_by_club(&game, &owed);

        for team in &game.teams {
            assert_eq!(
                gates.get(&team.id).copied().unwrap_or(0),
                expected_gate_next_week(&game, &team.id, team.stadium_capacity),
                "{}",
                team.id
            );
        }
        let mut due: Vec<&str> = gates.keys().map(String::as_str).collect();
        due.sort_unstable();
        assert_eq!(due, ["rival", "user"]);
    }

    /// Given a payday with a gate it pays, one it cannot post (the club's cash would overflow), one
    ///       at an empty ground, and a match still to play
    /// When the week ahead is forecast from what the settlement left owed
    /// Then every club's forecast is the one its own reading of the journal gives, and the gate that
    ///      failed is in it
    #[test]
    fn the_forecast_after_a_payday_counts_what_it_left_owed() {
        let mut game = monday();
        game.teams[2].finance = i64::MAX;
        game.teams[3].stadium_capacity = 0;
        game.competitions = vec![competition(
            "league",
            vec![
                played("paid", "2025-06-14", "user", "rival"),
                played("failed", "2025-06-14", "hosts", "guests"),
                played("nobody-came", "2025-06-15", "guests", "user"),
                scheduled("to-play", "2025-06-18", "rival", "hosts"),
            ],
        )];

        let owed = settle_gate_income(&mut game, Day::from_ymd(2025, 6, 16).unwrap());
        let gates = expected_gates_next_week_by_club(&game, &owed);

        for team in &game.teams {
            assert_eq!(
                gates.get(&team.id).copied().unwrap_or(0),
                expected_gate_next_week(&game, &team.id, team.stadium_capacity),
                "{}",
                team.id
            );
        }
        assert_eq!(gates.get("user"), None, "its gate was paid");
        assert_eq!(gates["hosts"], gate_for(&game, "failed"));
        assert_eq!(gates["rival"], gate_for(&game, "to-play"));
    }

    /// Given a home fixture completed today and not yet paid,
    /// When the forecast is read before and after the settlement that pays it,
    /// Then it counts the gate until it is paid and not after.
    #[test]
    fn the_forecast_counts_a_fixture_completed_today_until_it_is_paid() {
        let mut game = monday();
        game.competitions = vec![competition(
            "league",
            vec![played("whistle", "2025-06-16", "user", "rival")],
        )];
        let before = expected_gate_next_week(&game, "user", CAPACITY);

        settle_today(&mut game);

        assert_eq!(before, gate_for(&game, "whistle"));
        assert_eq!(gates_of(&game, "user")[0].amount, before);
        assert_eq!(expected_gate_next_week(&game, "user", CAPACITY), 0);
    }

    /// Given a home fixture completed on Saturday and not yet paid, read on the Sunday after
    /// When the forecast is read
    /// Then it counts Saturday's gate: Monday's payday will pay it, and nothing has yet
    #[test]
    fn the_forecast_counts_saturdays_unpaid_gate_on_sunday() {
        let mut game = game_on(2025, 6, 15);
        game.competitions = vec![competition(
            "league",
            vec![played("saturday", "2025-06-14", "user", "rival")],
        )];

        assert_eq!(
            expected_gate_next_week(&game, "user", CAPACITY),
            gate_for(&game, "saturday")
        );
    }

    /// Given a home fixture completed on Saturday and not yet paid, read on Monday before the day's
    ///       payday has run (the turn settles a day's finances when it leaves the day)
    /// When the forecast is read
    /// Then it counts Saturday's gate
    #[test]
    fn the_forecast_counts_saturdays_unpaid_gate_on_monday_before_payday() {
        let mut game = monday();
        game.competitions = vec![competition(
            "league",
            vec![played("saturday", "2025-06-14", "user", "rival")],
        )];

        assert_eq!(
            expected_gate_next_week(&game, "user", CAPACITY),
            gate_for(&game, "saturday")
        );
    }

    /// Given a home fixture completed on Saturday, before the save's cutover to per-fixture gates
    /// When the forecast is read on Monday
    /// Then it does not count it: payday never pays a fixture from before the cutover
    #[test]
    fn the_forecast_leaves_out_a_gate_from_before_the_cutover() {
        let mut game = monday();
        game.gate_settled_from = Some("2025-06-15".to_string());
        game.competitions = vec![competition(
            "league",
            vec![played("saturday", "2025-06-14", "user", "rival")],
        )];

        assert_eq!(expected_gate_next_week(&game, "user", CAPACITY), 0);
    }

    /// Given a save from before per-fixture gates whose last legacy payday, a Monday, paid
    ///       Saturday's home fixture,
    /// When its first settlement is the rollover on the Tuesday after,
    /// Then only Tuesday's fixture is paid and the cutover is the day after that payday.
    #[test]
    fn a_save_from_before_per_fixture_gates_first_settled_on_a_tuesday_pays_nothing_twice() {
        let mut game = game_on(2025, 6, 17);
        let legacy_payday = Day::from_ymd(2025, 6, 16).unwrap();
        post_all(
            &mut game,
            &[PostRequest::new(
                "user",
                480_000,
                CashKind::Matchday,
                legacy_payday,
            )],
        )
        .unwrap();
        game.competitions = vec![competition(
            "league",
            vec![
                played("saturday", "2025-06-14", "user", "rival"),
                played("tuesday", "2025-06-17", "hosts", "guests"),
            ],
        )];

        settle_today(&mut game);

        let gate_ids: Vec<&str> = game
            .cash_journal
            .iter()
            .filter(|post| post.id.starts_with(GATE_POST_PREFIX))
            .map(|post| post.id.as_str())
            .collect();
        assert_eq!(gate_ids, vec!["gate-tuesday"]);
        assert_eq!(game.gate_settled_from.as_deref(), Some("2025-06-17"));
    }

    /// Given a save from before per-fixture gates whose last legacy payday was three weeks ago,
    /// When its first settlement runs,
    /// Then it reaches back no further than the old weekly window.
    #[test]
    fn an_old_legacy_payday_does_not_widen_the_first_settlement() {
        let mut game = monday();
        let old_payday = Day::from_ymd(2025, 5, 26).unwrap();
        post_all(
            &mut game,
            &[PostRequest::new(
                "user",
                480_000,
                CashKind::Matchday,
                old_payday,
            )],
        )
        .unwrap();
        game.competitions = vec![competition(
            "league",
            vec![
                played("old", "2025-06-01", "hosts", "guests"),
                played("recent", "2025-06-14", "hosts", "guests"),
            ],
        )];

        settle_today(&mut game);

        let ids: Vec<&str> = gates_of(&game, "hosts")
            .iter()
            .map(|post| post.id.as_str())
            .collect();
        assert_eq!(ids, vec!["gate-recent"]);
        assert_eq!(game.gate_settled_from.as_deref(), Some("2025-06-10"));
    }

    /// Given an edition archived three weeks ago, after the cutover, with an unpaid home fixture,
    /// When payday runs,
    /// Then the edition is not scanned: the paydays since its archiving had their chance.
    #[test]
    fn an_edition_archived_before_the_previous_payday_is_not_scanned_again() {
        let mut game = monday();
        game.gate_settled_from = Some("2025-05-01".to_string());
        game.edition_archive
            .push(domain::edition_archive::CompletedEdition {
                competition_id: "cup".to_string(),
                season: 2025,
                completed_on: "2025-05-26".to_string(),
                champion_id: "hosts".to_string(),
                participant_ids: vec!["hosts".to_string(), "guests".to_string()],
                standings: vec![],
                groups: vec![],
                knockout_rounds: vec![],
                fixtures: vec![played("final", "2025-05-26", "hosts", "guests")],
            });

        settle_today(&mut game);

        assert!(gates_of(&game, "hosts").is_empty());
    }
}
