//! Which competitions a season's end settles and renews, and the countries that end after it.
//!
//! The rollover comes with the season of the manager's country. A country whose own season is
//! still being played on that day is left alone, all its divisions together, so clubs can go up
//! and down between them. The day loop settles and renews it on the day its last match is played
//! (#1802). A country whose season started and ended between two rollovers waits for the second,
//! unless the manager has moved and the wait would make its next season start late.

use std::collections::{BTreeSet, HashMap, HashSet};

use domain::date::Day;
use domain::league::League;

use super::{
    RunAt, berths, club_records, competitions, has_a_fixture_still_to_come, is_league_season_ended,
    is_regenerated_at_rollover, last_rollover_on, league_awards, player_statistics,
    season_calendar, season_has_started, season_tables, split_table_ids, world_year,
};
use crate::game::Game;
use crate::turn::cup_renewal::{is_continental_cup, is_renewed_by_the_day};
use crate::world::ladder::is_ladder_table;

/// The competitions a rollover now settles and renews. Every step of the rollover asks this one
/// question, so a competition it leaves running keeps its table, its awards race and its figures.
pub fn closing_at_rollover(game: &Game) -> HashSet<String> {
    let countries = Countries::of(game);
    game.competitions_in_play()
        .iter()
        .filter(|competition| is_regenerated_at_rollover(competition))
        .filter(|competition| !countries.keep_waiting(competition))
        .filter(|competition| !countries.are_filling(game, competition))
        .map(|competition| competition.id.clone())
        .collect()
}

/// Settles and renews each country that has played its last match and cannot wait for the next
/// rollover (`closing_after_the_day`). Called at the end of each day, after the boards have
/// reviewed the day's finished seasons. The country that decides the season is left to the
/// end-of-season screen.
pub(crate) fn close_finished_countries(game: &mut Game) {
    let closing = closing_after_the_day(game);
    if !closing.is_empty() {
        close(game, &closing);
    }
}

/// Whether one of `countries` has a division still to play, one yet to kick off included. The rollover
/// renews none of its divisions until then, so the season must not be offered as over before.
pub(super) fn any_still_plays(game: &Game, countries: &BTreeSet<&str>) -> bool {
    let playing = Countries::of(game).playing;
    countries.iter().any(|country| playing.contains(*country))
}

/// What a country is told apart by. A league of no country stands alone.
pub(super) fn country_key(table: &League) -> &str {
    table.country_id.as_deref().unwrap_or(&table.id)
}

/// The league tables' countries: which are still playing, and which tables do not wait for theirs.
struct Countries {
    playing: HashSet<String>,
    /// Halves from careers begun when the two overlapped: the next opening half starts before the
    /// closing one ends, so each has to close by itself.
    overlapping_halves: HashSet<String>,
}

impl Countries {
    fn of(game: &Game) -> Self {
        let tables = game.competitions_in_play();
        let halves = split_table_ids(tables);
        let is_half = |table: &League| halves.contains(table.id.as_str());
        let follows = |table: &League| crate::schedule::league_table_legs(table) == 1;
        // The oldest season under way: a division already renewed plays for the next one.
        let mut under_way: HashMap<&str, u32> = HashMap::new();
        for table in tables
            .iter()
            .filter(|table| is_ladder_table(table) && season_has_started(table))
        {
            let season = under_way.entry(country_key(table)).or_insert(table.season);
            *season = table.season.min(*season);
        }
        let today = game.clock.today().to_iso();
        let playing = tables
            .iter()
            .filter(|table| is_ladder_table(table))
            .filter(|table| under_way.get(country_key(table)) == Some(&table.season))
            // A division yet to kick off is waited for too, but not the closing one of two
            // overlapping halves.
            .filter(|table| season_has_started(table) || !is_half(table) || follows(table))
            .filter(|table| has_a_fixture_still_to_come(table, &today))
            .map(|table| country_key(table).to_string())
            .collect();
        let overlapping_halves = tables
            .iter()
            .filter(|table| is_half(table) && !follows(table))
            .map(|table| table.id.clone())
            .collect();
        Self {
            playing,
            overlapping_halves,
        }
    }

    fn keep_waiting(&self, table: &League) -> bool {
        is_ladder_table(table)
            && self.playing.contains(country_key(table))
            && !self.overlapping_halves.contains(&table.id)
    }

    /// Whether a continental cup's next field still depends on a country that is playing. The day
    /// loop renews the cup four weeks before it opens, from the final tables there are by then.
    fn are_filling(&self, game: &Game, cup: &League) -> bool {
        is_continental_cup(cup)
            && is_renewed_by_the_day(cup)
            && berths::feeders(game, cup)
                .iter()
                .any(|feeder| self.playing.contains(country_key(feeder)))
    }
}

/// The finished tables the day renews: those of a country that was still playing at the last
/// rollover, and those of one whose next season would start late if it waited for the next.
fn closing_after_the_day(game: &Game) -> HashSet<String> {
    if !game.world_year.known {
        return HashSet::new();
    }
    let deciding: HashSet<&str> = season_tables(game).into_iter().map(country_key).collect();
    let ended: Vec<&League> = game
        .competitions_in_play()
        .iter()
        .filter(|table| is_ladder_table(table) && is_league_season_ended(table))
        .filter(|table| !deciding.contains(country_key(table)))
        .collect();
    let rollover = last_rollover_on(game);
    let after_the_next = first_opener_after_the_next_rollover(game);
    let cannot_wait = |table: &League| {
        rollover.is_some_and(|rollover| was_in_play_on(table, rollover))
            || after_the_next.is_some_and(|earliest| next_opener(game, table) < earliest)
    };
    if !ended.iter().any(|table| cannot_wait(table)) {
        return HashSet::new();
    }
    let countries = Countries::of(game);
    let closing_countries: HashSet<&str> = ended
        .iter()
        .filter(|table| cannot_wait(table))
        .map(|table| country_key(table))
        .collect();
    ended
        .into_iter()
        .filter(|table| !countries.keep_waiting(table))
        .filter(|table| {
            if countries.overlapping_halves.contains(&table.id) {
                cannot_wait(table)
            } else {
                closing_countries.contains(country_key(table))
            }
        })
        .map(|table| table.id.clone())
        .collect()
}

fn was_in_play_on(table: &League, rollover: &str) -> bool {
    table
        .fixtures
        .iter()
        .any(|fixture| fixture.counts_for_league_standings() && fixture.date.as_str() <= rollover)
}

/// The first day a league renewed at the next rollover could start on, for a manager who has moved.
/// `None` for one who stays: every country keeps the dates it has always had in his career.
fn first_opener_after_the_next_rollover(game: &Game) -> Option<Day> {
    if world_year::country_still_decides(game) {
        return None;
    }
    let season_end = world_year::last_league_day(game, |_| true)?;
    season_end.checked_add_days(season_calendar::BREAK_DAYS)
}

fn next_opener(game: &Game, table: &League) -> Day {
    let today = game.clock.today().midnight();
    season_calendar::next_edition(table, &game.clock, today)
        .start
        .day()
}

/// The rollover's own steps, for the clubs of the `closing` leagues only.
fn close(game: &mut Game, closing: &HashSet<String>) {
    let today = game.clock.today();
    crate::finances::gate::settle_gates_of(game, today, closing);
    // Read before the tables are replaced.
    let clubs = clubs_that_finish(game, closing);

    league_awards::record_finished_leagues(game, closing);
    let users_club = game.manager.team_id.clone().unwrap_or_default();
    let prizes =
        club_records::record_results_and_pay_prizes(game, &users_club, &today.to_iso(), closing);
    // The clubs' spending still counts from the last rollover, so a new limit has to hold it.
    crate::transfers::lift_limits_by_settled_spend(game, &prizes.renewed_envelope_clubs);
    crate::aging::hold_put_off_reviews(game, today.into(), RunAt::MidSeason);
    crate::ai_wage_budget::restamp_ai_wage_budgets(game, &clubs, RunAt::MidSeason);
    player_statistics::clear_league_figures(game, closing);

    crate::board_expectations::close_completed_editions(game);
    crate::finances::open_new_season_envelopes(game, &clubs);
    crate::board_judgement::drift_toward_neutral(game, &clubs);

    archive(game, closing);
    berths::move_clubs(&mut game.competitions, closing);
    let after_the_break = game.clock.now().add_days(season_calendar::BREAK_DAYS);
    competitions::start_next_editions(game, closing, after_the_break);
    let shown = competitions::left_running(game, closing);
    let blackout = crate::national_team::international_blackout_around(game, game.clock.today());
    crate::world::foundations::place_club_calendar(game, &blackout, &shown);
    game.sync_legacy_league();
    world_year::pass_on_to_the_anniversary(game, closing);
    // The day's own check of the squads has already run.
    crate::squad_floor::warn_users_club_after_the_rollover(game);
}

fn archive(game: &mut Game, closing: &HashSet<String>) {
    let first_new_edition = game.edition_archive.len();
    crate::edition_archive::archive_finished_editions(
        &mut game.edition_archive,
        game.competitions
            .iter()
            .filter(|competition| closing.contains(&competition.id)),
    );
    crate::manager_records::credit_managers_of_newly_archived_leagues(game, first_new_edition);
}

/// The clubs whose season a rollover ends: all but those whose league is still going on. What a
/// board gives its club once a season, those get when their league closes.
pub(super) fn clubs_that_finish_at_rollover(
    game: &Game,
    closing: &HashSet<String>,
) -> HashSet<String> {
    let playing_on = clubs_still_playing(game, closing);
    let users_club = game.manager.team_id.as_deref();
    game.teams
        .iter()
        .map(|team| team.id.as_str())
        .filter(|id| users_club == Some(*id) || !playing_on.contains(id))
        .map(str::to_string)
        .collect()
}

fn clubs_that_finish(game: &Game, closing: &HashSet<String>) -> HashSet<String> {
    let playing_on = clubs_still_playing(game, closing);
    game.competitions_in_play()
        .iter()
        .filter(|table| closing.contains(&table.id))
        .flat_map(clubs_of)
        .filter(|club| !playing_on.contains(club))
        .map(str::to_string)
        .collect()
}

/// The clubs with a league still going on in the season that closes, or in any for a club with
/// none that closes. The other half of a split season counts before it starts, and so does a league
/// that has yet to kick off for a club with none that closes: its own end is still to come.
fn clubs_still_playing<'a>(game: &'a Game, closing: &HashSet<String>) -> HashSet<&'a str> {
    let tables = || {
        game.competitions_in_play()
            .iter()
            .filter(|table| is_ladder_table(table))
    };
    let mut closing_season: HashMap<&str, u32> = HashMap::new();
    for table in tables().filter(|table| closing.contains(&table.id)) {
        for club in clubs_of(table) {
            let season = closing_season.entry(club).or_insert(table.season);
            *season = table.season.max(*season);
        }
    }
    let today = game.clock.today().to_iso();
    let mut playing = HashSet::new();
    for table in tables().filter(|table| !closing.contains(&table.id)) {
        let started = season_has_started(table);
        let plays_on = started || has_a_fixture_still_to_come(table, &today);
        playing.extend(clubs_of(table).filter(|club| {
            closing_season.get(club).map_or(plays_on, |&season| {
                table.season == season || (started && table.season < season)
            })
        }));
    }
    playing
}

fn clubs_of(table: &League) -> impl Iterator<Item = &str> {
    let in_the_table = table.standings.iter().map(|row| row.team_id.as_str());
    table
        .participant_ids
        .iter()
        .map(String::as_str)
        .chain(in_the_table)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::end_of_season::{WorldYear, is_season_complete};
    use crate::test_support::{
        club_in_442, game_with_user_at_user, natural_eleven, rated_player, squad_of_fifteen,
    };
    use domain::competition_calendar::CalendarMetadata;
    use domain::finance::CashKind;
    use domain::league::{FixtureStatus, MatchResult};
    use domain::player::{Position, SquadRole};

    const FIRST: [&str; 4] = ["a", "b", "c", "d"];
    const SECOND: [&str; 4] = ["e", "f", "g", "h"];

    fn march(day: u32) -> Day {
        Day::from_ymd(2028, 3, day).unwrap()
    }

    /// A division whose six weekly rounds end on `last`, opening on 1 August.
    fn division(id: &str, country: &str, priority: u32, clubs: [&str; 4], last: Day) -> League {
        let clubs = clubs.map(str::to_string);
        let mut league =
            crate::schedule::generate_league(id, 2027, &clubs, last.add_days(-35).midnight());
        league.id = id.into();
        league.country_id = Some(country.into());
        league.priority = priority;
        league.season_start_month = 8;
        league.season_start_day = 1;
        league.calendar = Some(CalendarMetadata {
            league_legs: Some(2),
            ..Default::default()
        });
        for fixture in &mut league.fixtures {
            fixture.competition_id = id.into();
        }
        league
    }

    /// Plays every match of `league` dated on or before `day`: the club listed first wins.
    fn play_until(league: &mut League, day: Day) {
        let rank = |clubs: &[String], id: &str| clubs.iter().position(|club| club == id);
        let clubs = league.participant_ids.clone();
        for fixture in &mut league.fixtures {
            if fixture.status == FixtureStatus::Completed || fixture.date > day.to_iso() {
                continue;
            }
            let home_wins =
                rank(&clubs, &fixture.home_team_id) < rank(&clubs, &fixture.away_team_id);
            fixture.status = FixtureStatus::Completed;
            fixture.result = Some(MatchResult {
                home_goals: u8::from(home_wins),
                away_goals: u8::from(!home_wins),
                report: Some(Default::default()),
                ..Default::default()
            });
            for (club, won) in [
                (&fixture.home_team_id, home_wins),
                (&fixture.away_team_id, !home_wins),
            ] {
                let row = league.standings.iter_mut().find(|row| row.team_id == *club);
                row.unwrap().record_result(u8::from(won), u8::from(!won));
            }
        }
    }

    /// The user is at a club of no league here. England's two divisions end on 7 and 14 March, and
    /// a season ended elsewhere on 23 February while they were being played.
    fn england_after_a_rollover_abroad() -> Game {
        let clubs = FIRST.iter().chain(&SECOND).chain(&["user", "rival"]);
        let teams = clubs.map(|id| club_in_442(id)).collect();
        let mut game = game_with_user_at_user(teams, vec![]);
        let mut home = division("bra", "BR", 0, ["user", "rival", "x", "y"], march(30));
        home.season = 2028;
        game.competitions = vec![
            division("eng-1", "ENG", 0, FIRST, march(7)),
            division("eng-2", "ENG", 1, SECOND, march(14)),
            home,
        ];
        game.world_year = WorldYear {
            decided_by: Some("ENG".into()),
            season: Some(2026),
            last_rollover_on: Some("2028-02-23".into()),
            known: true,
            ..WorldYear::default()
        };
        game
    }

    fn end_the_day(game: &mut Game, day: Day) {
        for league in &mut game.competitions {
            play_until(league, day);
        }
        game.clock.current_date = day.noon().into();
        close_finished_countries(game);
    }

    fn table<'a>(game: &'a Game, id: &str) -> &'a League {
        game.competition_by_id(id).unwrap()
    }

    fn seasons(game: &Game) -> [u32; 2] {
        ["eng-1", "eng-2"].map(|id| table(game, id).season)
    }

    fn assert_england_opens_in_august(game: &Game) {
        assert_eq!(seasons(game), [2028, 2028]);
        for id in ["eng-1", "eng-2"] {
            let first_match = table(game, id)
                .fixtures
                .iter()
                .filter(|fixture| fixture.counts_for_league_standings())
                .map(|fixture| fixture.date.as_str())
                .min();
            assert!(first_match >= Some("2028-08-01") && first_match < Some("2028-09-01"));
        }
    }

    fn team<'a>(game: &'a Game, id: &str) -> &'a domain::team::Team {
        game.teams.iter().find(|team| team.id == id).unwrap()
    }

    /// Given a country in play at a season end abroad
    /// When its last match is played on 14 March
    /// Then both its divisions have a full schedule from 1 August, and its clubs are paid.
    #[test]
    fn a_league_in_play_at_the_rollover_starts_its_next_season_the_summer_it_ends() {
        let mut game = england_after_a_rollover_abroad();

        end_the_day(&mut game, march(14));

        assert_england_opens_in_august(&game);
        assert_eq!(game.edition_archive.len(), 2);
        let prizes: Vec<i64> = game
            .cash_journal
            .iter()
            .filter(|post| post.club_id == "a" && post.kind == CashKind::PrizeMoney)
            .map(|post| post.amount)
            .collect();
        assert_eq!(prizes, [5_000_000]);
        assert_eq!(team(&game, "a").history.len(), 1);
    }

    /// Given England, whose clubs had their once-a-season board settlement when it closed
    /// When a season ends in Brazil two weeks later, before England kicks off again
    /// Then England's clubs are not settled a second time, and the manager's club is.
    #[test]
    fn a_league_settled_on_its_last_day_is_not_settled_again_before_it_kicks_off() {
        let mut game = england_after_a_rollover_abroad();
        end_the_day(&mut game, march(14));
        for league in &mut game.competitions {
            play_until(league, march(30));
        }
        game.clock.current_date = march(31).noon().into();

        let closing = closing_at_rollover(&game);

        assert_eq!(closing, HashSet::from(["bra".to_string()]));
        let finishing = clubs_that_finish_at_rollover(&game, &closing);
        assert!(
            FIRST
                .iter()
                .chain(&SECOND)
                .all(|club| !finishing.contains(*club))
        );
        assert!(finishing.contains("user") && finishing.contains("rival"));
    }

    /// Given two divisions held over, the first of which ends a week before the second
    /// When the days of both last matches end, and the day after
    /// Then the clubs change divisions on the second day, once.
    #[test]
    fn clubs_are_promoted_and_relegated_the_day_their_country_finishes() {
        let mut game = england_after_a_rollover_abroad();
        end_the_day(&mut game, march(7));
        assert_eq!(seasons(&game), [2027, 2027]);
        assert_eq!(table(&game, "eng-1").participant_ids, FIRST);

        for day in [14, 15] {
            end_the_day(&mut game, march(day));

            let clubs = |id: &str| {
                let mut clubs = table(&game, id).participant_ids.clone();
                clubs.sort();
                clubs
            };
            assert_eq!(clubs("eng-1"), ["a", "b", "c", "e"]);
            assert_eq!(clubs("eng-2"), ["d", "f", "g", "h"]);
        }
    }

    /// Given a country whose second division kicks off a week after its first has ended
    /// When the days of both last matches end
    /// Then nothing is renewed on the first, and the clubs change divisions on the second.
    #[test]
    fn a_division_that_has_ended_waits_for_one_that_has_not_kicked_off() {
        let mut game = england_after_a_rollover_abroad();
        let last = Day::from_ymd(2028, 4, 18).unwrap();
        game.competitions[1] = division("eng-2", "ENG", 1, SECOND, last);

        end_the_day(&mut game, march(7));
        assert_eq!(seasons(&game), [2027, 2027]);

        end_the_day(&mut game, last);
        assert_eq!(seasons(&game), [2028, 2028]);
        let first = &table(&game, "eng-1").participant_ids;
        assert!(first.contains(&"e".to_string()) && !first.contains(&"d".to_string()));
    }

    /// Given a manager whose division has ended, and a second division that kicks off a week later
    /// When the season is asked for before it kicks off, and again after its last match
    /// Then it goes on at the first, and at the second it is over and renews both.
    #[test]
    fn the_managers_season_waits_for_a_division_that_has_not_kicked_off() {
        let mut game = england_after_a_rollover_abroad();
        let last = Day::from_ymd(2028, 4, 18).unwrap();
        game.competitions[1] = division("eng-2", "ENG", 1, SECOND, last);
        game.manager.team_id = Some("a".into());
        let mut play_on_to = |day: Day| {
            for league in &mut game.competitions {
                play_until(league, day);
            }
            game.clock.current_date = day.add_days(1).noon().into();
            (is_season_complete(&game), closing_at_rollover(&game))
        };

        let (over, _) = play_on_to(march(7));
        assert!(!over);

        let (over, closing) = play_on_to(last);
        assert!(over);
        assert!(closing.contains("eng-1") && closing.contains("eng-2"));
    }

    /// Given a manager whose division has ended, and a second division that has not kicked off and
    ///       whose matches carry no readable date
    /// When the season is asked for
    /// Then it is over: no day can ever play those matches.
    #[test]
    fn the_managers_season_does_not_wait_for_a_match_without_a_readable_date() {
        let mut game = england_after_a_rollover_abroad();
        game.manager.team_id = Some("a".into());
        play_until(&mut game.competitions[0], march(7));
        for fixture in &mut game.competitions[1].fixtures {
            fixture.date = "to be decided".into();
        }
        game.clock.current_date = march(8).noon().into();

        assert!(is_season_complete(&game));
        assert!(closing_at_rollover(&game).contains("eng-1"));
    }

    /// Given a country with one division ended and one in play
    /// When a season ends abroad
    /// Then neither is settled then: they wait for each other.
    #[test]
    fn a_division_that_has_ended_waits_for_the_rest_of_its_country() {
        let mut game = england_after_a_rollover_abroad();
        for league in &mut game.competitions {
            play_until(league, march(7));
        }
        game.clock.current_date = march(8).noon().into();

        let closing = closing_at_rollover(&game);

        assert!(closing.is_empty(), "{closing:?}");
        let finishing = clubs_that_finish_at_rollover(&game, &closing);
        assert!(!finishing.contains("a") && !finishing.contains("e"));
        assert!(finishing.contains("user"));
    }

    /// The manager has moved from England to Brazil, whose season ends on 5 December. England's ends
    /// in March and opens again in August.
    fn england_ending_long_before_brazil(last_rollover_on: Option<&str>) -> Game {
        let mut game = england_after_a_rollover_abroad();
        let brazil_ends = Day::from_ymd(2028, 12, 5).unwrap();
        let mut brazil = division("bra", "BR", 0, ["user", "rival", "x", "y"], brazil_ends);
        brazil.season = 2028;
        game.competitions[2] = brazil;
        game.world_year.last_rollover_on = last_rollover_on.map(str::to_string);
        game
    }

    /// Given a manager who moved to Brazil in the last weeks of England's season, which began after
    ///       the last season end
    /// When England's last match is played
    /// Then England is renewed that day and starts in August: Brazil's season end is in December.
    #[test]
    fn a_country_left_before_its_last_match_does_not_miss_its_next_start() {
        let mut game = england_ending_long_before_brazil(Some("2028-01-31"));

        end_the_day(&mut game, march(14));

        assert_england_opens_in_august(&game);
    }

    /// Given a manager who moved to Brazil in a career's first season
    /// When England's last match is played, with no season end behind it
    /// Then England is renewed that day and starts in August.
    #[test]
    fn a_country_left_in_the_first_season_does_not_miss_its_next_start() {
        let mut game = england_ending_long_before_brazil(None);

        end_the_day(&mut game, march(14));

        assert_england_opens_in_august(&game);
    }

    /// Given a manager who moved from England to a Brazilian club and was sacked there
    /// When England's last match is played
    /// Then England is renewed that day: the league he follows still ends in December.
    #[test]
    fn a_country_does_not_miss_its_next_start_while_the_manager_is_out_of_work() {
        let mut game = england_ending_long_before_brazil(Some("2028-01-31"));
        game.manager.career_history = vec![domain::manager::ManagerCareerEntry::open(
            "user".into(),
            "user".into(),
            "2028-03-01".into(),
        )];
        game.manager.fire("2028-03-10");

        end_the_day(&mut game, march(14));

        assert_england_opens_in_august(&game);
    }

    /// Given England, whose season ends in March, and Brazil or Argentina, whose season has ended
    ///       and opens again before that
    /// When the day of its last match ends, for a manager who has always been in England and for
    ///      one who has come from there
    /// Then it waits for England's season end in the first career, as it always has, and is renewed
    ///      in the second.
    #[test]
    fn a_career_that_never_moves_renews_every_country_at_its_season_end() {
        let clubs = ["user", "rival", "x", "y"];
        for (country, last, opens) in [("BR", (12, 5), (1, 28)), ("AR", (11, 4), (2, 1))] {
            let last = Day::from_ymd(2027, last.0, last.1).unwrap();
            for (decided_by, season) in [("ENG", 2027), (country, 2028)] {
                let mut game = england_after_a_rollover_abroad();
                let mut abroad = division("abroad", country, 0, clubs, last);
                (abroad.season_start_month, abroad.season_start_day) = opens;
                game.competitions[2] = abroad;
                game.teams.extend(["x", "y"].map(club_in_442));
                game.manager.team_id = Some("a".into());
                game.world_year.last_rollover_on = None;
                game.world_year.decided_by = Some(decided_by.into());

                end_the_day(&mut game, last);

                assert_eq!(table(&game, "abroad").season, season, "{country}");
            }
        }
    }

    /// Given England, whose season began the day after the last season end, and France, in play then
    /// When both have played their last match, two weeks before the next season end
    /// Then France is renewed, and England waits: it opens in August either way.
    #[test]
    fn a_league_that_ended_before_the_rollover_waits_for_it() {
        let mut game = england_after_a_rollover_abroad();
        game.world_year.last_rollover_on = Some("2028-01-31".into());
        let french = ["k", "l", "m", "n"];
        game.teams.extend(french.map(club_in_442));
        game.competitions
            .push(division("fra-1", "FRA", 0, french, march(6)));

        end_the_day(&mut game, march(14));

        assert_eq!(table(&game, "fra-1").season, 2028);
        assert_eq!(seasons(&game), [2027, 2027]);
        assert_eq!(closing_at_rollover(&game).len(), 2);
    }

    /// Given a manager who has come home to a country held over
    /// When its last match is played
    /// Then its tables stand: the end-of-season screen settles them.
    #[test]
    fn the_deciding_country_is_left_to_the_end_of_season_screen() {
        let mut game = england_after_a_rollover_abroad();
        game.manager.team_id = Some("a".into());

        end_the_day(&mut game, march(14));

        assert_eq!(seasons(&game), [2027, 2027]);
    }

    /// Given a game whose yearly record was never started
    /// When a country ends
    /// Then the day leaves it to the season end.
    #[test]
    fn a_game_without_a_record_closes_no_country_in_the_day_loop() {
        let mut game = england_after_a_rollover_abroad();
        game.world_year = WorldYear::default();
        game.last_season_rollover_on = Some("2028-02-23".into());

        end_the_day(&mut game, march(14));

        assert_eq!(seasons(&game), [2027, 2027]);
    }

    /// Given a finished country that waits for the next season end, and one that closes today
    /// When the day ends
    /// Then only the second's clubs change divisions.
    #[test]
    fn closing_one_country_moves_no_club_of_another() {
        let mut game = england_after_a_rollover_abroad();
        let (first, second) = (["k", "l", "m", "n"], ["o", "p", "q", "r"]);
        // Both began on or after 4 February.
        game.world_year.last_rollover_on = Some("2028-02-03".into());
        game.competitions[0] = division("eng-1", "ENG", 0, FIRST, march(8));
        game.competitions
            .push(division("fra-1", "FRA", 0, first, march(10)));
        game.competitions
            .push(division("fra-2", "FRA", 1, second, march(10)));

        end_the_day(&mut game, march(14));

        assert_eq!(seasons(&game), [2028, 2028]);
        assert_eq!(table(&game, "fra-1").participant_ids, first);
        assert_eq!(table(&game, "fra-2").participant_ids, second);
    }

    /// Given a club that has spent a million since the last season end
    /// When its league closes
    /// Then its room for transfers is 15% of the cash it has left: the million is not taken twice.
    #[test]
    fn a_club_keeps_its_new_transfer_budget_when_its_league_closes_late() {
        let mut game = england_after_a_rollover_abroad();
        game.last_season_rollover_journal_len = Some(0);
        let deal = march(1);
        crate::finances::post(&mut game, "a", -1_000_000, CashKind::TransferFeeOut, deal).unwrap();

        end_the_day(&mut game, march(14));

        let club = team(&game, "a");
        assert_eq!(
            crate::transfers::available_transfer_budget(&game, club),
            (club.finance as f64 * 0.15) as i64
        );
    }

    /// Given a held league whose last match is on a Tuesday
    /// When that day ends
    /// Then the home clubs of the day have its gate, before the fixture is gone.
    #[test]
    fn the_last_home_match_is_paid_before_the_table_is_renewed() {
        let mut game = england_after_a_rollover_abroad();
        game.gate_settled_from = Some("2028-03-14".into());
        let last_day = table(&game, "eng-2")
            .fixtures
            .iter()
            .filter(|fixture| fixture.date == "2028-03-14")
            .map(|fixture| fixture.home_team_id.clone());
        let hosts: HashSet<String> = last_day.collect();
        assert_eq!(hosts.len(), 2);

        end_the_day(&mut game, march(14));

        let paid: HashSet<String> = game
            .cash_journal
            .iter()
            .filter(|post| post.kind == CashKind::Matchday)
            .map(|post| post.club_id.clone())
            .collect();
        assert_eq!(paid, hosts);
    }

    /// Given a match of the manager's league played on the Tuesday England closes, not paid for yet
    /// When that day ends
    /// Then its gate waits for Monday's payday, like any other of that week.
    #[test]
    fn a_closing_country_leaves_the_gates_of_other_leagues_to_payday() {
        let mut game = england_after_a_rollover_abroad();
        game.gate_settled_from = Some("2028-03-14".into());
        let fixtures = &mut game.competitions[2].fixtures;
        let at_home = fixtures
            .iter_mut()
            .find(|fixture| fixture.home_team_id == "user");
        at_home.unwrap().date = "2028-03-14".into();
        let users_gates = |game: &Game| {
            game.cash_journal
                .iter()
                .filter(|post| post.kind == CashKind::Matchday && post.club_id == "user")
                .count()
        };

        end_the_day(&mut game, march(14));

        assert_eq!(seasons(&game), [2028, 2028]);
        assert_eq!(users_gates(&game), 0);
        crate::finances::gate::settle_gate_income(&mut game, march(20));
        assert_eq!(users_gates(&game), 1);
    }

    /// Given a sponsor's payment 52 weeks before the Monday England closes, or a day after that
    /// When its clubs' wage budgets are set that evening, after the day's payday
    /// Then only the second counts: the year before holds 52 paydays, not 53.
    #[test]
    fn a_club_whose_league_closes_on_a_monday_is_budgeted_on_a_year_of_paydays() {
        let budget_with = |paid_on: Option<Day>| {
            let mut game = england_after_a_rollover_abroad();
            game.competitions[1] = division("eng-2", "ENG", 1, SECOND, march(13));
            // Worth far more than the club earns, so its income sets the budget.
            game.players = natural_eleven("h", "h", 90);
            for player in &mut game.players {
                player.date_of_birth = "2006-01-01".into();
            }
            let club = game.teams.iter_mut().find(|team| team.id == "h");
            club.unwrap().wage_budget = 0;
            if let Some(day) = paid_on {
                crate::finances::post(&mut game, "h", 5_200_000, CashKind::Sponsorship, day)
                    .unwrap();
            }
            end_the_day(&mut game, march(13));
            assert_eq!(seasons(&game), [2028, 2028]);
            team(&game, "h").wage_budget
        };
        let a_year_before = march(13).add_days(-364);

        assert_eq!(budget_with(Some(a_year_before)), budget_with(None));
        assert!(budget_with(Some(a_year_before.add_days(1))) > budget_with(None));
    }

    /// Fifteen seniors for `club`, whose only two keepers are sure to retire at the review that was
    /// put off until their league ended.
    fn a_squad_whose_keepers_retire(club: &str) -> Vec<domain::player::Player> {
        let mut squad = squad_of_fifteen(club);
        let keepers = squad
            .iter_mut()
            .filter(|player| player.position.to_group_position() == Position::Goalkeeper);
        for keeper in keepers {
            keeper.date_of_birth = "1985-01-01".into();
            keeper.season_stints.retirement_deferred = true;
        }
        squad
    }

    /// Given a computer club at the squad minimum whose two keepers put off retiring until their
    ///       league ended, and two keepers in its academy
    /// When its league closes
    /// Then both have retired and the academy's have taken their places that day, so loading the
    ///      save has nothing to repair.
    #[test]
    fn a_club_replaces_the_players_who_retire_the_day_its_league_closes() {
        let mut game = england_after_a_rollover_abroad();
        game.players = a_squad_whose_keepers_retire("a");
        for id in ["academy-1", "academy-2"] {
            let mut youngster = rated_player(id, "a", Position::Goalkeeper, 50);
            youngster.date_of_birth = "2010-01-01".into();
            youngster.squad_role = SquadRole::Youth;
            game.players.push(youngster);
        }

        end_the_day(&mut game, march(14));

        assert_eq!(game.retired_players.len(), 2);
        assert!(crate::squad_floor::squad_shortfall(&game, "a").is_empty());
        assert!(!crate::squad_floor::repair_squads_on_load(&mut game));
    }

    /// Given a manager whose league has ended and whose two keepers put off retiring until then
    /// When they retire the day another country closes
    /// Then the manager is warned the same day that the club is short of keepers.
    #[test]
    fn the_manager_is_warned_the_day_put_off_retirements_leave_the_club_short() {
        let mut game = england_after_a_rollover_abroad();
        game.competitions[2] = division("bra", "BR", 0, ["user", "rival", "x", "y"], march(13));
        game.players = a_squad_whose_keepers_retire("user");

        end_the_day(&mut game, march(14));

        assert_eq!(game.retired_players.len(), 2);
        let is_warning = |id: &str| id.starts_with("squad_below_floor_user_2028-03-14_");
        assert!(game.messages.iter().any(|message| is_warning(&message.id)));
    }

    /// Given a finished continental cup fed by England
    /// When a season ends abroad with England still playing, and when England has finished
    /// Then the cup is left to the day loop in the first case, and has its next field that day in
    ///      the second.
    #[test]
    fn a_continental_cup_renews_at_the_rollover_when_every_feeder_has_finished() {
        let mut cup = crate::competition_test_support::cup(8);
        cup.kind = domain::league::CompetitionType::ContinentalClub;
        cup.scope = domain::league::CompetitionScope::Continental;
        cup.required_region_ids = vec!["europe".into()];
        cup.season_start_month = 10;
        let mut game = england_after_a_rollover_abroad();
        for league in &mut game.competitions[..2] {
            league.region_id = Some("europe".into());
        }
        let id = cup.id.clone();
        game.competitions.push(cup);
        let mut closes_on = |day: Day| {
            for league in &mut game.competitions {
                play_until(league, day);
            }
            game.clock.current_date = day.noon().into();
            closing_at_rollover(&game).contains(&id)
        };

        assert!(!closes_on(march(8)));
        assert!(closes_on(march(14)));
    }

    /// The two halves of a year between the same clubs. The opening half ended on 22 February; the
    /// closing one has weekly rounds from `closing_from` to 22 March.
    fn a_split_season(legs: u8, closing_from: &str) -> Game {
        let mut game = england_after_a_rollover_abroad();
        let mut opening = division("ar-opening", "AR", 0, FIRST, march(14));
        let mut closing = division("ar-closing", "AR", 1, FIRST, march(29));
        opening
            .fixtures
            .retain(|fixture| fixture.date.as_str() <= "2028-02-22");
        closing
            .fixtures
            .retain(|fixture| (closing_from..="2028-03-22").contains(&fixture.date.as_str()));
        for half in [&mut opening, &mut closing] {
            half.calendar = Some(CalendarMetadata {
                league_legs: Some(legs),
                ..Default::default()
            });
        }
        game.competitions[0] = opening;
        game.competitions[1] = closing;
        game
    }

    fn halves(game: &Game) -> [u32; 2] {
        ["ar-opening", "ar-closing"].map(|id| table(game, id).season)
    }

    fn paid_for<'a>(game: &'a Game, club: &str) -> Vec<&'a str> {
        let history = &team(game, club).history;
        history
            .iter()
            .map(|row| row.competition_id.as_str())
            .collect()
    }

    /// Given an opening half that has ended and a closing half that has not begun
    /// When a season ends abroad, and later the closing half ends
    /// Then nothing closes at the first, and at the second both halves are renewed and each club is
    ///      paid once.
    #[test]
    fn a_split_season_closes_when_its_closing_half_ends() {
        let mut game = a_split_season(1, "2028-03-08");
        end_the_day(&mut game, Day::from_ymd(2028, 2, 23).unwrap());
        assert!(closing_at_rollover(&game).is_empty());
        assert_eq!(halves(&game), [2027, 2027]);

        end_the_day(&mut game, march(22));

        assert_eq!(halves(&game), [2028, 2028]);
        assert!(FIRST.iter().all(|club| paid_for(&game, club).len() == 1));
    }

    /// Given a career begun when the halves overlapped, with the closing half yet to kick off, and a
    ///       second division that has ended
    /// When a season ends abroad
    /// Then the second division is renewed with it: such a closing half is not waited for.
    #[test]
    fn an_overlapping_closing_half_yet_to_kick_off_holds_no_division_back() {
        let mut game = a_split_season(2, "2028-03-08");
        let ended = Day::from_ymd(2028, 2, 22).unwrap();
        let second = division("ar-second", "AR", 2, SECOND, ended);
        game.competitions.push(second);
        for league in &mut game.competitions {
            play_until(league, ended);
        }
        game.clock.current_date = ended.add_days(1).noon().into();

        assert!(closing_at_rollover(&game).contains("ar-second"));
    }

    /// Given a career begun when the halves overlapped, with the opening half ended and the closing
    ///       one under way
    /// When a season ends abroad, and the closing half ends after the next opening half has begun
    /// Then the opening half closes alone at the first with nobody paid, and each club is paid
    ///      once, for the closing half, at the second.
    #[test]
    fn overlapping_halves_from_an_older_career_close_one_by_one() {
        let mut game = a_split_season(2, "2028-02-23");
        let rollover = Day::from_ymd(2028, 2, 23).unwrap();
        for league in &mut game.competitions {
            play_until(league, rollover);
        }
        game.clock.current_date = rollover.noon().into();
        let closing = closing_at_rollover(&game);
        assert_eq!(closing, HashSet::from(["ar-opening".to_string()]));
        close(&mut game, &closing);
        assert_eq!(halves(&game), [2028, 2027]);
        assert!(FIRST.iter().all(|club| paid_for(&game, club).is_empty()));
        let next = game.competitions.iter_mut().find(|t| t.id == "ar-opening");
        next.unwrap().fixtures[0].date = "2028-03-22".into();

        end_the_day(&mut game, march(22));

        assert_eq!(halves(&game), [2028, 2028]);
        for club in FIRST {
            assert_eq!(paid_for(&game, club), ["ar-closing"]);
        }
    }
}
