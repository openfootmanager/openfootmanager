//! The days a career missed: the club matches of competitions already under way when it opens are
//! played, a day at a time, as they would have been (#807).
//!
//! The clubs in those competitions train, rest, tire and get hurt between their matches, so the
//! player joins a season with real results and players who have been through it. Everything else a
//! day does (money, contracts, the market, the boards, the staff, events, national teams) belongs
//! to the career, which has not begun.
//!
//! A loaded save can hold missed matches too ([`play_stranded`]). Its clubs have lived those days, so
//! there the matches alone are played. So are those of a season from before the career
//! ([`play_past_season`]), whose clubs are the ones of the opening day.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::ops::Range;

use chrono::{DateTime, NaiveDate, Utc};
use domain::date::Day;
use domain::league::{Fixture, FixtureStatus};
use domain::message::InboxMessage;
use domain::news::NewsArticle;
use domain::player::{Injury, Player, PlayerMoraleCore};
use domain::stats::StatsState;
use serde::Serialize;
use ts_rs::TS;

use super::calendar_sweep;
use super::matchday_lookups::SquadsAtKickOff;
use crate::catchup::{MAX_REPAIR_PASSES, is_national_team_competition};
use crate::game::Game;
use crate::matchday::is_stranded;
use crate::training::{self, TrainingScope};

/// How far through the missed days the game is. Days, because they are known from the start; the
/// matches are not, since a cup draws its next round as it goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(rename = "MissedDaysProgress")]
pub struct Progress {
    pub days_played: usize,
    pub days: usize,
}

/// Whether the players have lived the missed days already.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    /// They are as they were before the first of them: their clubs train, rest and get hurt between
    /// the matches.
    CareerStart,
    /// They are as they are on the opening day, as in a world exported from a career: the matches
    /// are played and counted, and leave nobody more tired, hurt or upset than he came.
    MatchesOnly,
}

/// Plays every club match still scheduled on one of `days`, the last of which is the day before
/// `days.end`. `mode` says what the clubs of those competitions do around them. The clock ends
/// where it was, and nothing is played when no match was missed.
///
/// `on_capture` receives the statistics of each match, and `on_progress` is told after each day.
///
/// The usual kick-off gate applies, so a club below the squad floor calls up its academy or signs
/// a free agent.
pub(crate) fn play<C, P>(
    game: &mut Game,
    days: Range<Day>,
    mode: Mode,
    on_capture: &mut C,
    on_progress: &mut P,
) where
    C: FnMut(StatsState),
    P: FnMut(Progress),
{
    let clubs = clubs_with_a_missed_match(game, &days);
    if clubs.is_empty() {
        return;
    }
    let total = days_in(&days);
    let dates = std::iter::successors(Some(days.start), |date| date.next_day()).take(total);
    write_dates_in_full(game, &days);
    let as_they_came = match mode {
        Mode::CareerStart => None,
        Mode::MatchesOnly => Some(AsTheyCame::of(game)),
    };
    let set_aside = SetAside::take(game);
    // With no board there is no stint a result could be judged for.
    let board = std::mem::take(&mut game.board);
    for (index, date) in dates.enumerate() {
        set_aside.turn_the_clock_to(game, date);
        play_matches(game, SquadsAtKickOff::MadeReady, on_capture);
        match &as_they_came {
            Some(as_they_came) => as_they_came.put_back(game),
            None => live_the_day(game, &clubs),
        }
        // Every article looks through the others for its own id, and all of these are thrown away.
        game.news.clear();
        on_progress(Progress {
            days_played: index + 1,
            days: total,
        });
    }
    set_aside.put_back(game);
    game.board = board;
    // The user's league may have begun in the meantime.
    crate::season_context::refresh_game_context(game);
}

/// Plays every club match a loaded save still holds for a day before today, the oldest first and
/// each with the dice of its own day. The clock ends where it was.
///
/// The matches count for the table, the bracket, the statistics and the boards of the managers who
/// were in charge on their day. Playing them changes nothing else: the career lived those days, so
/// nobody is more tired, hurt or upset than he came, no club signs anybody and the user hears nothing.
/// What a completed match brings later, such as its gate on the next payday, still comes.
///
/// Only the days that hold such a match are visited, so an old date costs no more than a recent one.
/// They keep their dates even when two of them fall together: the days are over, and a match moved
/// off one could land in the player's coming weeks.
///
/// `on_capture` receives the statistics of each match, and `on_progress` is told after each day
/// played and, last of all, that every day is over.
pub(crate) fn play_stranded<C, P>(game: &mut Game, on_capture: &mut C, on_progress: &mut P)
where
    C: FnMut(StatsState),
    P: FnMut(Progress),
{
    let today = game.clock.today();
    let Some(first) = next_unplayed_day(game, None, today) else {
        return;
    };
    let days = first..today;
    write_dates_in_full(game, &days);
    let as_they_came = AsTheyCame::of(game);
    let set_aside = SetAside::take(game);
    let total = days_in(&days);
    let mut days_played = 0;
    let mut next = Some(first);
    while let Some(date) = next {
        set_aside.turn_the_clock_to(game, date);
        // A cup may draw its next round for one of the next days, or for the very day its last one is
        // played on, so what is left is asked again after each round.
        for _ in 0..MAX_REPAIR_PASSES {
            let squads = SquadsAtKickOff::AsTheyStand;
            super::play_club_matches_due(game, &date.to_iso(), squads, on_capture);
            as_they_came.put_back(game);
            game.news.clear();
            next = next_unplayed_day(game, date.previous_day(), today);
            if next != Some(date) {
                break;
            }
        }
        if next == Some(date) {
            next = next_unplayed_day(game, Some(date), today);
        }
        days_played = days_in(&(first..date)) + 1;
        on_progress(Progress {
            days_played,
            days: total,
        });
    }
    // The last match may have been days before yesterday, and nothing is left to wait for.
    if days_played < total {
        on_progress(Progress {
            days_played: total,
            days: total,
        });
    }
    set_aside.put_back(game);
}

/// Plays every club match of `days` on `game`, a copy of the world whose calendar was set back to a
/// season before the career, the rounds the cups draw on the way included. Only the days with a match
/// are visited, and the clock ends on the last of them.
///
/// The players are those of the opening day, so the season must not wear them down, and no club signs
/// anybody. No board judges the results. The matches keep their reports and lose their events.
///
/// `match_threads` is how many threads a day's matches may use. They are played one after another
/// today, and #849 may change that: a past already plays its seasons side by side.
pub(crate) fn play_past_season(game: &mut Game, days: Range<Day>, match_threads: usize) {
    let as_they_came = AsTheyCame::of(game);
    game.board = Default::default();
    let mut days_played = 0;
    let mut next = Some(days.start);
    while let Some(date) = next {
        game.clock.current_date = date.noon().into();
        play_matches(game, SquadsAtKickOff::AsTheyStand, &mut |_: StatsState| {});
        as_they_came.put_back(game);
        let today = date.to_iso();
        crate::matchday::drop_match_events(
            game.competitions
                .iter_mut()
                .flat_map(|competition| &mut competition.fixtures)
                .filter(|fixture| fixture.date == today),
        );
        game.news.clear();
        days_played += 1;
        next = next_unplayed_day(game, Some(date), days.end);
    }
    log::debug!(
        "[history] a past season took {days_played} days, on at most {match_threads} thread(s) each"
    );
}

/// The first day after `after`, and before `end`, on which a club match is still to be played.
pub(crate) fn next_unplayed_day(game: &Game, after: Option<Day>, end: Day) -> Option<Day> {
    let eve = end.previous_day()?;
    game.competitions_in_play()
        .iter()
        .filter(|competition| !is_national_team_competition(competition))
        .flat_map(|competition| &competition.fixtures)
        .filter(|fixture| is_stranded(fixture, eve))
        .filter_map(|fixture| Day::parse_lenient(&fixture.date))
        .filter(|day| after.is_none_or(|after| *day > after))
        .min()
}

fn days_in(days: &Range<Day>) -> usize {
    usize::try_from(days.end.days_since(days.start)).unwrap_or_default()
}

/// The club matches of the day the clock shows, between `squads`.
fn play_matches<C>(game: &mut Game, squads: SquadsAtKickOff, on_capture: &mut C)
where
    C: FnMut(StatsState),
{
    let today = game.clock.today().to_iso();
    let shown_fixtures = calendar_sweep::shown_bracket_fixtures(game);
    super::play_club_matches_due(game, &today, squads, on_capture);
    // A cup round drawn today may fall on a league match of the same club.
    calendar_sweep::reconcile_calendar(game, &today, &shown_fixtures);
}

/// What a missed day does to the players of `clubs` after its matches, in the order an ordinary day
/// takes the steps.
fn live_the_day(game: &mut Game, clubs: &HashSet<String>) {
    let scope = TrainingScope {
        clubs: Some(clubs),
        // A player's rating describes him on the day the career opens, so training before that day
        // never raises it.
        raises_attributes: false,
    };
    super::train_clubs(game, scope);
    crate::morale::settle_morale_weekly(game, scope);
    super::progress_injury_recovery(game, scope);
    training::roll_training_injuries_in(game, scope);
}

/// The day of `fixture` when it is one of `days` and nobody has played it.
pub(crate) fn missed_on(fixture: &Fixture, days: &Range<Day>) -> Option<Day> {
    Day::parse_lenient(&fixture.date)
        .filter(|day| fixture.status == FixtureStatus::Scheduled && days.contains(day))
}

/// A day finds its matches by comparing the text of their dates with its own, and an imported world
/// may write `2031-11-1`, which is read as a date everywhere else.
fn write_dates_in_full(game: &mut Game, days: &Range<Day>) {
    for competition in game.competitions_in_play_mut() {
        if is_national_team_competition(competition) {
            continue;
        }
        for fixture in &mut competition.fixtures {
            if let Some(day) = missed_on(fixture, days) {
                fixture.date = day.to_iso();
            }
        }
    }
    game.sync_legacy_league();
}

/// Every club in a competition with a club match still scheduled on one of `days`. A club with a
/// bye has no fixture yet, so the participants count too.
fn clubs_with_a_missed_match(game: &Game, days: &Range<Day>) -> HashSet<String> {
    game.competitions_in_play()
        .iter()
        .filter(|competition| !is_national_team_competition(competition))
        .filter(|competition| {
            competition
                .fixtures
                .iter()
                .any(|fixture| missed_on(fixture, days).is_some())
        })
        .flat_map(|competition| {
            let in_fixtures = competition
                .fixtures
                .iter()
                .flat_map(|fixture| [&fixture.home_team_id, &fixture.away_team_id]);
            competition.participant_ids.iter().chain(in_fixtures)
        })
        .cloned()
        .collect()
}

/// What a match does to its players, and to the form of its clubs, as it was before the missed days.
struct AsTheyCame {
    players: HashMap<String, Shape>,
    form: HashMap<String, Vec<String>>,
}

struct Shape {
    condition: u8,
    fitness: u8,
    morale: u8,
    morale_core: PlayerMoraleCore,
    injury: Option<Injury>,
}

impl AsTheyCame {
    fn of(game: &Game) -> Self {
        let shape = |player: &Player| Shape {
            condition: player.condition,
            fitness: player.fitness,
            morale: player.morale,
            morale_core: player.morale_core.clone(),
            injury: player.injury.clone(),
        };
        Self {
            players: game
                .players
                .iter()
                .map(|player| (player.id.clone(), shape(player)))
                .collect(),
            form: game
                .teams
                .iter()
                .map(|team| (team.id.clone(), team.form.clone()))
                .collect(),
        }
    }

    fn put_back(&self, game: &mut Game) {
        for player in &mut game.players {
            // An academy player called up for a match was in no club's squad before it.
            let Some(shape) = self.players.get(&player.id) else {
                continue;
            };
            player.condition = shape.condition;
            player.fitness = shape.fitness;
            player.morale = shape.morale;
            player.morale_core = shape.morale_core.clone();
            player.injury = shape.injury.clone();
        }
        for team in &mut game.teams {
            if let Some(form) = self.form.get(&team.id) {
                team.form.clone_from(form);
            }
        }
    }
}

/// What a match writes that the missed days must leave alone, kept out of its reach while they are
/// played.
struct SetAside {
    now: DateTime<Utc>,
    messages: Vec<InboxMessage>,
    news: Vec<NewsArticle>,
    emitted_events: BTreeSet<String>,
    fan_approval: u8,
}

impl SetAside {
    fn take(game: &mut Game) -> Self {
        Self {
            now: game.clock.current_date,
            messages: std::mem::take(&mut game.messages),
            news: std::mem::take(&mut game.news),
            emitted_events: std::mem::take(&mut game.emitted_events),
            fan_approval: game.manager.fan_approval,
        }
    }

    /// `date`, at the time of day the clock showed.
    fn turn_the_clock_to(&self, game: &mut Game, date: Day) {
        let time_of_day = self.now.time();
        game.clock.current_date = NaiveDate::from(date).and_time(time_of_day).and_utc();
    }

    fn put_back(self, game: &mut Game) {
        game.clock.current_date = self.now;
        game.messages = self.messages;
        game.news = self.news;
        game.emitted_events = self.emitted_events;
        game.manager.fan_approval = self.fan_approval;
    }
}

#[cfg(test)]
mod tests {
    use super::{Mode, Progress, play, play_stranded};
    use crate::game::Game;
    use crate::test_support::{
        club_in_442, game_with_user_at_user, rated_player, squad_of_fifteen, uniform_attributes,
    };
    use domain::date::{Day, Moment};
    use domain::league::{
        CompetitionScope, CompetitionType, Fixture, FixtureStatus, League, UnplayedReason,
    };
    use domain::message::InboxMessage;
    use domain::news::{NewsArticle, NewsCategory};
    use domain::player::{Injury, Player, PlayerPromise, PlayerPromiseKind, Position};
    use domain::stats::StatsState;
    use std::ops::Range;

    /// The clubs of the league that began a month before the career opens: five rounds are missed.
    const UNDER_WAY: [&str; 4] = ["a", "b", "c", "d"];
    /// The clubs of a league that begins after it.
    const NOT_BEGUN: [&str; 2] = ["x", "y"];
    const DAYS_MISSED: u32 = 31;

    fn date(text: &str) -> Day {
        Day::parse_strict(text).unwrap()
    }

    fn noon(text: &str) -> Moment {
        date(text).noon()
    }

    /// From the first round of the league under way to the day before the career opens.
    fn missed_days() -> Range<Day> {
        date("2026-08-01")..date("2026-09-01")
    }

    fn league(name: &str, clubs: &[&str], first_round: &str) -> League {
        let ids: Vec<String> = clubs.iter().map(|id| (*id).to_string()).collect();
        crate::schedule::generate_league(name, 2026, &ids, noon(first_round))
    }

    /// A career opening on 1 September 2026 with its manager at club "a", which is what would make
    /// messages of these matches, and a free agent any club could sign.
    fn world() -> Game {
        let clubs = UNDER_WAY.iter().chain(&NOT_BEGUN);
        let teams = clubs.clone().map(|id| club_in_442(id)).collect();
        let mut players: Vec<Player> = clubs.flat_map(|id| squad_of_fifteen(id)).collect();
        let mut free_agent = rated_player("free-agent", "nobody", Position::Goalkeeper, 80);
        free_agent.team_id = None;
        players.push(free_agent);
        let mut game = game_with_user_at_user(teams, players);
        game.manager.hire("a".into());
        game.seed = 807;
        game.competitions = vec![
            league("First Division", &UNDER_WAY, "2026-08-01"),
            league("Autumn League", &NOT_BEGUN, "2026-09-19"),
        ];
        game.sync_legacy_league();
        game
    }

    fn play_missed_days(game: &mut Game) -> (StatsState, Vec<Progress>) {
        play_missed_days_in(game, Mode::CareerStart)
    }

    fn play_missed_days_in(game: &mut Game, mode: Mode) -> (StatsState, Vec<Progress>) {
        let mut rows = StatsState::default();
        let mut progress = Vec::new();
        play(
            game,
            missed_days(),
            mode,
            &mut |captured: StatsState| rows.append(captured),
            &mut |step| progress.push(step),
        );
        (rows, progress)
    }

    fn missed_matches(game: &Game) -> Vec<&Fixture> {
        game.competitions
            .iter()
            .flat_map(|competition| &competition.fixtures)
            .filter(|fixture| missed_days().contains(&date(&fixture.date)))
            .collect()
    }

    fn player<'a>(game: &'a Game, id: &str) -> &'a Player {
        game.players.iter().find(|p| p.id == id).unwrap()
    }

    fn whole_game(game: &Game) -> serde_json::Value {
        crate::wire::truthful_value(game).unwrap()
    }

    /// Given a league with five rounds missed
    /// When the missed days are played
    /// Then each of its ten matches is completed with an engine report, its statistics are handed
    ///      over, and the players of both sides have their appearances
    #[test]
    fn every_missed_match_has_a_report_and_appearances() {
        let mut game = world();

        let (rows, _) = play_missed_days(&mut game);

        let matches = missed_matches(&game);
        assert_eq!(matches.len(), 10);
        for fixture in &matches {
            let result = fixture.result.as_ref().expect("a result");
            assert_eq!(fixture.status, FixtureStatus::Completed);
            assert!(result.report.is_some() && result.unplayed.is_none());
            assert!(result.expected_points.is_some(), "judged like any other");
            assert!(
                rows.team_matches()
                    .any(|row| row.fixture_id == fixture.id && row.date == fixture.date)
            );
        }
        for club in UNDER_WAY {
            let appearances: u32 = game
                .players
                .iter()
                .filter(|p| p.team_id.as_deref() == Some(club))
                .map(|p| p.stats.appearances)
                .sum();
            assert!(appearances >= 5 * 11, "{club}: {appearances}");
        }
    }

    /// Given an exhausted player at a club under way, with forty days of injury left
    /// When the missed days are played
    /// Then he has rested and is that many days nearer to playing, and his club carries the form of
    ///      its five matches
    #[test]
    fn the_clubs_under_way_live_the_days_between_their_matches() {
        let mut game = world();
        let injured = game
            .players
            .iter_mut()
            .find(|p| p.id == "b-spare3")
            .unwrap();
        injured.condition = 10;
        injured.injury = Some(Injury {
            name: "common.injuries.hamstringTear".into(),
            days_remaining: 40,
        });

        play_missed_days(&mut game);

        let injured = player(&game, "b-spare3");
        let days_left = injured.injury.as_ref().map(|injury| injury.days_remaining);
        assert_eq!(days_left, Some(40 - DAYS_MISSED));
        assert!(injured.condition > 10);
        let club = game.teams.iter().find(|team| team.id == "b").unwrap();
        assert_eq!(club.form.len(), 5);
    }

    /// Given every player in the world at the top of his morale
    /// When the missed days are played up to a Sunday, and up to the Monday after it
    /// Then that Monday takes the players of the clubs under way back towards neutral, and those of
    ///      a league that has not begun stay at the top
    #[test]
    fn mondays_settle_the_morale_of_the_clubs_under_way_alone() {
        // Two rounds, on Saturdays 1 and 8 August; the Monday between is the first of its month,
        // on which an ordinary day settles every club.
        let morale_before = |end: &str| -> Vec<(String, u8)> {
            let mut game = world();
            game.players.retain(|p| p.team_id.is_some());
            for player in &mut game.players {
                player.morale = 100;
            }
            play(
                &mut game,
                date("2026-08-01")..date(end),
                Mode::CareerStart,
                &mut |_| {},
                &mut |_| {},
            );
            game.players
                .into_iter()
                .map(|p| (p.team_id.unwrap_or_default(), p.morale))
                .collect()
        };

        let sunday = morale_before("2026-08-10");
        let monday = morale_before("2026-08-11");

        for ((club, on_sunday), (_, on_monday)) in sunday.iter().zip(&monday) {
            if NOT_BEGUN.contains(&club.as_str()) {
                assert_eq!((*on_sunday, *on_monday), (100, 100), "{club}");
            } else {
                assert!(on_monday < on_sunday, "{club}: {on_sunday} to {on_monday}");
            }
        }
    }

    /// The winners of one missed match between "a", the stronger, and "b", and the mean change in
    /// their players' morale. `None` for a draw.
    fn winners_lift(seed: u64) -> Option<(String, f64)> {
        let mut game = world();
        game.seed = seed;
        game.competitions = vec![league("First Division", &["a", "b"], "2026-08-01")];
        game.sync_legacy_league();
        for player in &mut game.players {
            let rating = if player.team_id.as_deref() == Some("a") {
                68
            } else {
                62
            };
            player.attributes = uniform_attributes(rating);
            player.morale = 50;
        }

        play(
            &mut game,
            date("2026-08-01")..date("2026-08-02"),
            Mode::CareerStart,
            &mut |_| {},
            &mut |_| {},
        );

        let fixture = &game.competitions[0].fixtures[0];
        let result = fixture.result.as_ref().expect("the match is played");
        let winners = match result.home_goals.cmp(&result.away_goals) {
            std::cmp::Ordering::Greater => fixture.home_team_id.clone(),
            std::cmp::Ordering::Less => fixture.away_team_id.clone(),
            std::cmp::Ordering::Equal => return None,
        };
        let lifts: Vec<f64> = game
            .players
            .iter()
            .filter(|p| p.team_id.as_ref() == Some(&winners))
            .map(|p| f64::from(p.morale) - 50.0)
            .collect();
        let mean = lifts.iter().sum::<f64>() / lifts.len() as f64;
        Some((winners, mean))
    }

    /// Given a missed match between a stronger and a weaker club, over 40 seeds
    /// When it is played
    /// Then the weaker club's wins lift its players more, on average, than the stronger club's do
    #[test]
    fn beating_a_stronger_side_in_a_missed_match_lifts_morale_more() {
        let (mut favourite, mut outsider) = (Vec::new(), Vec::new());
        for (winners, lift) in (0..40).filter_map(winners_lift) {
            if winners == "a" {
                favourite.push(lift);
            } else {
                outsider.push(lift);
            }
        }
        assert!(!favourite.is_empty() && !outsider.is_empty());
        let mean = |lifts: &[f64]| lifts.iter().sum::<f64>() / lifts.len() as f64;

        // The expectation is worth about 4 points here; the winners' own performances, under 1.
        let (expected, upset) = (mean(&favourite), mean(&outsider));
        assert!(upset > expected + 1.0, "{upset:.1} against {expected:.1}");
    }

    /// Given clubs whose league has not begun, one with a tired and injured player, and a free agent
    /// When the missed days of another league are played
    /// Then those clubs and all of these players are exactly as they were
    #[test]
    fn clubs_with_no_missed_match_are_left_as_they_were() {
        let mut game = world();
        for player in &mut game.players {
            if player.team_id.as_deref() == Some("x") {
                player.condition = 50;
                player.injury = Some(Injury {
                    name: "common.injuries.calfStrain".into(),
                    days_remaining: 40,
                });
            }
        }
        let not_concerned = |game: &Game| {
            let outside = |club: Option<&str>| club.is_none_or(|id| NOT_BEGUN.contains(&id));
            let players: Vec<Player> = game
                .players
                .iter()
                .filter(|p| outside(p.team_id.as_deref()))
                .cloned()
                .collect();
            let teams: Vec<_> = game
                .teams
                .iter()
                .filter(|team| outside(Some(team.id.as_str())))
                .cloned()
                .collect();
            serde_json::to_value((players, teams)).unwrap()
        };
        let before = not_concerned(&game);

        play_missed_days(&mut game);

        assert_eq!(not_concerned(&game), before);
    }

    /// Given players with room to grow, one of them rated by his author above what his attributes
    ///       come to
    /// When the missed days are played
    /// Then no attribute, rating, potential or trait has changed
    #[test]
    fn missed_days_change_no_rating() {
        let mut game = world();
        game.players[1].ovr = 80;
        let ratings = |game: &Game| -> Vec<_> {
            game.players
                .iter()
                .map(|p| (p.attributes.clone(), p.ovr, p.potential, p.traits.clone()))
                .collect()
        };
        let before = ratings(&game);

        play_missed_days(&mut game);

        assert!(ratings(&game) == before, "a rating changed");
    }

    /// Given a career that opens on 10 January, in a league with a match missed since 20 December, and
    ///       players stored at a value of 1
    /// When the missed days are played, 1 January among them
    /// Then nobody is valued anew: the update days before a career opens are not its own
    #[test]
    fn missed_days_over_an_update_day_change_no_value() {
        let mut game = world();
        game.competitions = vec![league("Winter League", &UNDER_WAY, "2026-12-20")];
        game.sync_legacy_league();
        game.clock.current_date = noon("2027-01-10").into();
        for player in &mut game.players {
            player.market_value = 1;
        }
        let mut last_day = None;

        play(
            &mut game,
            date("2026-12-20")..date("2027-01-10"),
            Mode::CareerStart,
            &mut |_: StatsState| {},
            &mut |step: Progress| last_day = Some(step),
        );

        assert!(last_day.is_some_and(|step| step.days_played == step.days));
        assert!(game.players.iter().all(|player| player.market_value == 1));
    }

    /// Given clubs whose players are as they are on the opening day, one of them tired and forty days
    ///       from playing, one promised a match, and a club with a form of its own
    /// When only the missed matches are played
    /// Then all ten are counted for the players who played them, and every player's condition,
    ///      fitness, morale, promise and injury, and every club's form, are what they were
    #[test]
    fn matches_alone_leave_the_players_as_they_came() {
        let mut game = world();
        let tired = game
            .players
            .iter_mut()
            .find(|p| p.id == "b-spare3")
            .unwrap();
        tired.condition = 10;
        tired.injury = Some(Injury {
            name: "common.injuries.hamstringTear".into(),
            days_remaining: 40,
        });
        let promised = game.players.iter_mut().find(|p| p.id == "a-xi5").unwrap();
        promised.morale_core.pending_promise = Some(PlayerPromise {
            kind: PlayerPromiseKind::PlayingTime,
            matches_remaining: 2,
        });
        let club = game.teams.iter_mut().find(|team| team.id == "b").unwrap();
        club.form = vec!["W".to_string(), "L".to_string()];
        let shape = |game: &Game| {
            let players: Vec<_> = game
                .players
                .iter()
                .map(|p| {
                    let injury = p.injury.as_ref().map(|injury| injury.days_remaining);
                    let core = p.morale_core.clone();
                    (p.id.clone(), p.condition, p.fitness, p.morale, core, injury)
                })
                .collect();
            let form: Vec<_> = game.teams.iter().map(|team| team.form.clone()).collect();
            (players, form)
        };
        let before = shape(&game);

        let (rows, _) = play_missed_days_in(&mut game, Mode::MatchesOnly);

        assert!(shape(&game) == before, "a player or a club's form changed");
        assert_eq!(rows.team_matches().len(), 10 * 2);
        assert!(player(&game, "a-xi0").stats.appearances >= 5);
    }

    /// One message, one article and one event announced.
    fn give_mail_and_news(game: &mut Game) {
        let text = |value: &str| value.to_string();
        game.messages = vec![InboxMessage::new(
            text("welcome"),
            text("subject"),
            text("body"),
            text("sender"),
            text("2026-09-01"),
        )];
        game.news = vec![NewsArticle::new(
            text("preview"),
            text("headline"),
            text("body"),
            text("source"),
            text("2026-09-01"),
            NewsCategory::SeasonPreview,
        )];
        game.emitted_events = std::collections::BTreeSet::from([text("welcome")]);
    }

    /// Given a manager at one of the clubs under way, with a message, an article and one event
    ///       already announced
    /// When the missed days are played
    /// Then the inbox, the news and the record of what was announced hold those and nothing else
    #[test]
    fn missed_days_send_no_message_and_make_no_news() {
        let mut game = world();
        give_mail_and_news(&mut game);

        play_missed_days(&mut game);

        let messages: Vec<&str> = game.messages.iter().map(|m| m.id.as_str()).collect();
        let news: Vec<&str> = game
            .news
            .iter()
            .map(|article| article.id.as_str())
            .collect();
        assert_eq!(messages, ["welcome"]);
        assert_eq!(news, ["preview"]);
        assert_eq!(game.emitted_events.iter().collect::<Vec<_>>(), ["welcome"]);
    }

    /// Given clubs above the squad floor, and a free agent better than any of their players
    /// When the missed days are played
    /// Then no club's money has moved and no player's club, wage or contract has changed
    #[test]
    fn missed_days_move_no_money_and_no_contract() {
        let mut game = world();
        let money = |game: &Game| -> Vec<(i64, i64, i64)> {
            game.teams
                .iter()
                .map(|team| (team.finance, team.wage_budget, team.transfer_budget))
                .collect()
        };
        let contracts = |game: &Game| -> Vec<(Option<String>, u32, Option<String>)> {
            game.players
                .iter()
                .map(|p| {
                    let end = p.contract_end().map(str::to_string);
                    (p.team_id.clone(), p.wage(), end)
                })
                .collect()
        };
        let before = (money(&game), contracts(&game));

        play_missed_days(&mut game);

        assert_eq!((money(&game), contracts(&game)), before);
        assert!(game.cash_journal_dirty_ids.is_empty());
    }

    /// Given a manager in charge of a club under way since before its first missed match
    /// When the missed days are played
    /// Then neither his board nor his fans have judged him on them
    #[test]
    fn no_board_or_crowd_judges_a_manager_on_missed_matches() {
        let mut game = world();
        let manager_id = game.manager.id.clone();
        game.teams[0].manager_id = Some(manager_id.clone());
        crate::board_state::open_stint(&mut game, &manager_id, "a", "2026-07-01");
        game.manager.satisfaction = 50;
        let board_before = game.board.clone();
        let fans_before = game.manager.fan_approval;

        play_missed_days(&mut game);

        assert_eq!(game.board, board_before);
        assert_eq!(game.manager.satisfaction, 50);
        assert_eq!(game.manager.fan_approval, fans_before);
    }

    /// Given a career that opens on 1 September at noon
    /// When the missed days are played
    /// Then it still opens then, and the progress was told of each day in turn
    #[test]
    fn the_clock_is_put_back_and_each_day_is_reported() {
        let mut game = world();

        let (_, progress) = play_missed_days(&mut game);

        assert_eq!(game.clock.now(), noon("2026-09-01"));
        assert_eq!(Moment::from(game.clock.start_date), noon("2026-09-01"));
        let days_played: Vec<usize> = progress.iter().map(|step| step.days_played).collect();
        assert_eq!(days_played, (1..=31).collect::<Vec<usize>>());
        assert!(progress.iter().all(|step| step.days == 31));
    }

    /// Given two copies of a world, and one that differs in its seed alone
    /// When the missed days are played in each
    /// Then the copies are the same game, and the third is not
    #[test]
    fn the_same_seed_plays_the_same_missed_days() {
        let (mut first, mut second, mut other_seed) = (world(), world(), world());
        other_seed.seed = 808;

        for game in [&mut first, &mut second, &mut other_seed] {
            play_missed_days(game);
        }
        other_seed.seed = first.seed;

        assert!(whole_game(&first) == whole_game(&second));
        assert!(whole_game(&first) != whole_game(&other_seed));
    }

    /// Given a club under way with nobody left, and no free agent to sign
    /// When the missed days are played
    /// Then it forfeits each of its five matches 3-0, and the other five are played
    #[test]
    fn a_club_with_nobody_forfeits_its_missed_matches() {
        let mut game = world();
        game.players
            .retain(|p| p.team_id.as_deref().is_some_and(|club| club != "d"));

        play_missed_days(&mut game);

        let (forfeits, played): (Vec<&Fixture>, Vec<&Fixture>) = missed_matches(&game)
            .into_iter()
            .partition(|fixture| fixture.home_team_id == "d" || fixture.away_team_id == "d");
        assert_eq!((forfeits.len(), played.len()), (5, 5));
        for fixture in forfeits {
            let result = fixture.result.as_ref().expect("a result");
            let expected = if fixture.home_team_id == "d" {
                (0, 3)
            } else {
                (3, 0)
            };
            assert_eq!((result.home_goals, result.away_goals), expected);
            assert_eq!(result.unplayed, Some(UnplayedReason::NoSideToField));
        }
        for fixture in played {
            assert!(fixture.result.as_ref().is_some_and(|r| r.report.is_some()));
        }
    }

    /// A cup of the four clubs under way, whose final is drawn for `gap_days` after its semi-finals.
    fn cup_with_semi_finals_on_5_august(gap_days: u32) -> League {
        let mut cup = crate::schedule::generate_knockout_cup(
            "Cup",
            2026,
            &UNDER_WAY.map(String::from),
            noon("2026-08-05"),
            CompetitionType::Cup,
            CompetitionScope::Domestic,
        );
        cup.rules.knockout_round_gap_days = gap_days;
        for semi_final in &mut cup.fixtures {
            semi_final.date = "2026-08-05".to_string();
        }
        cup
    }

    /// Given a cup of the same four clubs whose semi-finals are missed, and whose final is then
    ///       drawn for the day of a league round
    /// When the missed days are played
    /// Then the final is played that day, and no club plays twice on one day
    #[test]
    fn a_cup_draw_never_gives_a_club_two_matches_in_a_day() {
        let mut game = world();
        let cup = cup_with_semi_finals_on_5_august(3);
        let cup_id = cup.id.clone();
        game.competitions.push(cup);

        play_missed_days(&mut game);

        let matches = missed_matches(&game);
        let final_dates: Vec<&str> = matches
            .iter()
            .filter(|fixture| fixture.competition_id == cup_id && fixture.matchday == 2)
            .map(|fixture| fixture.date.as_str())
            .collect();
        assert_eq!(final_dates, ["2026-08-08"], "the day of a league round");
        for club in UNDER_WAY {
            let mut dates: Vec<&str> = matches
                .iter()
                .filter(|fixture| fixture.home_team_id == club || fixture.away_team_id == club)
                .map(|fixture| fixture.date.as_str())
                .collect();
            let count = dates.len();
            dates.sort_unstable();
            dates.dedup();
            assert_eq!(dates.len(), count, "{club} played twice in a day");
        }
    }

    /// Given a span of days on which no match was missed
    /// When it is played
    /// Then the game is as it was and no day is lived
    #[test]
    fn nothing_happens_when_no_match_was_missed() {
        let mut game = world();
        let before = whole_game(&game);
        let mut days_lived = 0;

        play(
            &mut game,
            date("2026-07-01")..date("2026-08-01"),
            Mode::CareerStart,
            &mut |_| {},
            &mut |_| days_lived += 1,
        );

        assert_eq!(days_lived, 0);
        assert!(whole_game(&game) == before);
    }

    fn play_stranded_matches(game: &mut Game) -> (StatsState, Vec<Progress>) {
        let mut rows = StatsState::default();
        let mut progress = Vec::new();
        play_stranded(
            game,
            &mut |captured: StatsState| rows.append(captured),
            &mut |step| progress.push(step),
        );
        (rows, progress)
    }

    /// What two copies of a game differ in: a part of it, and for the manager, the players and the
    /// clubs the field too, as in "players.condition".
    fn what_changed(
        before: &serde_json::Value,
        after: &serde_json::Value,
    ) -> std::collections::BTreeSet<String> {
        use serde_json::Value;
        fn names(before: &Value, after: &Value) -> std::collections::BTreeSet<String> {
            [(before, after), (after, before)]
                .into_iter()
                .flat_map(|(one, other)| {
                    one.as_object()
                        .into_iter()
                        .flatten()
                        .filter(move |(name, value)| other[name.as_str()] != **value)
                        .map(|(name, _)| name.clone())
                })
                .collect()
        }
        let mut changed = std::collections::BTreeSet::new();
        for part in names(before, after) {
            let (one, other) = (&before[part.as_str()], &after[part.as_str()]);
            let fields: Vec<String> = match (part.as_str(), one.as_array(), other.as_array()) {
                ("manager", ..) => names(one, other).into_iter().collect(),
                ("players" | "teams", Some(one), Some(other)) if one.len() == other.len() => one
                    .iter()
                    .zip(other)
                    .flat_map(|(one, other)| names(one, other))
                    .collect(),
                _ => {
                    changed.insert(part.clone());
                    continue;
                }
            };
            changed.extend(fields.into_iter().map(|field| format!("{part}.{field}")));
        }
        changed
    }

    /// Given a save with ten matches stranded, its manager in charge since before them, a hurt and
    ///       tired player, a club with a form of its own, a benched academy player in the user's
    ///       eleven, and mail and news already sent
    /// When the stranded matches are played
    /// Then each has a report and its statistics are handed over, and all that has changed is the
    ///      competitions, the players' statistics and what the boards make of the results
    #[test]
    fn stranded_matches_change_the_results_the_statistics_and_the_boards_alone() {
        let mut game = world();
        let manager_id = game.manager.id.clone();
        game.teams[0].manager_id = Some(manager_id.clone());
        crate::board_state::open_stint(&mut game, &manager_id, "a", "2026-07-01");
        game.manager.satisfaction = 50;
        let hurt = game
            .players
            .iter_mut()
            .find(|p| p.id == "b-spare3")
            .unwrap();
        hurt.condition = 10;
        hurt.injury = Some(Injury {
            name: "common.injuries.hamstringTear".into(),
            days_remaining: 40,
        });
        let benched = game
            .players
            .iter_mut()
            .find(|p| p.id == "a-spare3")
            .unwrap();
        benched.squad_role = domain::player::SquadRole::Youth;
        game.teams[0].starting_xi_ids = (0..10)
            .map(|slot| format!("a-xi{slot}"))
            .chain(["a-spare3".to_string()])
            .collect();
        game.teams[1].form = vec!["W".to_string(), "L".to_string()];
        give_mail_and_news(&mut game);
        let before = whole_game(&game);

        let (rows, _) = play_stranded_matches(&mut game);

        let matches = missed_matches(&game);
        assert_eq!(matches.len(), 10);
        for fixture in matches {
            let result = fixture.result.as_ref().expect("a result");
            assert!(result.report.is_some() && result.unplayed.is_none());
        }
        assert_eq!(rows.team_matches().len(), 10 * 2);
        assert!(player(&game, "a-xi0").stats.appearances >= 5);
        let stint = &game.board.stints[0];
        assert_eq!(stint.league_matches_judged, Some(5));
        let allowed = [
            "board",
            "competitions",
            "league",
            "manager.satisfaction",
            "managers",
            "players.league_stats_by_competition",
            "players.stats",
        ];
        let changed = what_changed(&before, &whole_game(&game));
        let unexpected: Vec<&String> = changed
            .iter()
            .filter(|name| !allowed.contains(&name.as_str()))
            .collect();
        assert!(unexpected.is_empty(), "{unexpected:?}");
    }

    /// Given a save whose user has ten players left, too few for a side, and a free agent
    /// When its stranded matches are played
    /// Then the ten play them, and nobody was signed
    #[test]
    fn a_short_club_signs_nobody_for_a_stranded_match() {
        let mut game = world();
        let mut kept = 0;
        game.players.retain(|p| {
            let at_the_users_club = p.team_id.as_deref() == Some("a");
            kept += usize::from(at_the_users_club);
            !at_the_users_club || kept <= 10
        });
        let clubs = |game: &Game| -> Vec<(String, Option<String>)> {
            game.players
                .iter()
                .map(|p| (p.id.clone(), p.team_id.clone()))
                .collect()
        };
        let before = clubs(&game);

        play_stranded_matches(&mut game);

        assert_eq!(clubs(&game), before);
        assert!(
            missed_matches(&game)
                .iter()
                .all(|fixture| fixture.result.as_ref().is_some_and(|r| r.report.is_some()))
        );
        assert!(game.messages.is_empty());
    }

    /// Given a save whose user has nobody left
    /// When its stranded matches are played
    /// Then each of the user's five is forfeited, and no message says so
    #[test]
    fn a_stranded_match_nobody_can_play_is_forfeited_without_a_message() {
        let mut game = world();
        game.players
            .retain(|p| p.team_id.as_deref().is_some_and(|club| club != "a"));

        play_stranded_matches(&mut game);

        let forfeits = missed_matches(&game)
            .into_iter()
            .filter_map(|fixture| fixture.result.as_ref())
            .filter(|result| result.unplayed == Some(UnplayedReason::NoSideToField))
            .count();
        assert_eq!(forfeits, 5);
        assert!(game.messages.is_empty());
    }

    /// Given one save loaded on 1 September and a copy of it loaded on the 4th
    /// When the stranded matches of each are played
    /// Then they end the same way, to the last event: the dice are those of the day a match was due.
    ///      And each clock is where it was
    #[test]
    fn a_stranded_match_has_the_dice_of_its_own_day() {
        let (mut first, mut later) = (world(), world());
        later.clock.current_date = noon("2026-09-04").into();

        play_stranded_matches(&mut first);
        play_stranded_matches(&mut later);

        assert_eq!(missed_matches(&first).len(), 10);
        assert_eq!(
            serde_json::to_value(missed_matches(&first)).unwrap(),
            serde_json::to_value(missed_matches(&later)).unwrap()
        );
        assert_eq!(first.clock.now(), noon("2026-09-01"));
        assert_eq!(later.clock.now(), noon("2026-09-04"));
    }

    /// Given a save with a cup's semi-finals stranded, one of them dated `2026-8-5`
    /// When the stranded matches are played
    /// Then the final they draw, on a day that has passed too, is played, on its own date
    #[test]
    fn a_round_drawn_for_a_passed_day_is_played_too() {
        let mut game = world();
        let mut cup = cup_with_semi_finals_on_5_august(7);
        cup.fixtures[0].date = "2026-8-5".to_string();
        let cup_id = cup.id.clone();
        game.competitions.push(cup);

        play_stranded_matches(&mut game);

        let cup = game.competitions.iter().find(|c| c.id == cup_id).unwrap();
        let played: Vec<(&str, bool)> = cup
            .fixtures
            .iter()
            .map(|fixture| (fixture.date.as_str(), fixture.result.is_some()))
            .collect();
        assert_eq!(
            played,
            [
                ("2026-08-05", true),
                ("2026-08-05", true),
                ("2026-08-12", true)
            ]
        );
    }

    /// Given a save with a cup's semi-finals stranded on 5 August, whose final is drawn for that same
    ///       day, between the league rounds of the 1st and the 8th
    /// When the stranded matches are played
    /// Then the final is played before the round of the 8th, and the progress was told of the 5th once
    #[test]
    fn a_final_drawn_for_the_day_of_its_semi_finals_is_played_that_day() {
        let mut game = world();
        game.competitions.push(cup_with_semi_finals_on_5_august(0));

        let (rows, progress) = play_stranded_matches(&mut game);

        let dates: Vec<&str> = rows.team_matches().map(|row| row.date).collect();
        assert!(dates.is_sorted(), "{dates:?}");
        let on_the_5th = dates.iter().filter(|date| **date == "2026-08-05").count();
        assert_eq!(on_the_5th, 3 * 2, "two rows for each of three matches");
        let days_played: Vec<usize> = progress.iter().map(|step| step.days_played).collect();
        assert_eq!(days_played, [1, 5, 8, 15, 22, 29, 31]);
    }

    /// Given a save with a match stranded on each of five Saturdays
    /// When they are played
    /// Then the progress was told of those days alone, of the 31 since the first, and then that all
    ///      31 are over
    #[test]
    fn only_the_days_with_a_stranded_match_are_visited() {
        let mut game = world();

        let (_, progress) = play_stranded_matches(&mut game);

        let days_played: Vec<usize> = progress.iter().map(|step| step.days_played).collect();
        assert_eq!(days_played, [1, 8, 15, 22, 29, 31]);
        assert!(progress.iter().all(|step| step.days == 31));
    }

    /// Given a game with no match in the past
    /// When the stranded matches are asked for
    /// Then nothing is played and the game is as it was
    #[test]
    fn a_save_with_nothing_stranded_is_left_as_it_was() {
        let mut game = world();
        game.competitions.remove(0);
        game.sync_legacy_league();
        let before = whole_game(&game);

        let (rows, progress) = play_stranded_matches(&mut game);

        assert!(rows.team_matches().next().is_none() && progress.is_empty());
        assert!(whole_game(&game) == before);
    }
}
