//! A foreign league closes after its country's last match. Leagues that exchange clubs
//! wait for one another, including when one of them decides the manager's season.

use std::collections::{BTreeSet, HashMap, HashSet};

use domain::league::{CompetitionScope, CompetitionType, League};

use super::{
    RunAt, berths, club_records, competitions, has_a_fixture_still_to_come, is_league_season_ended,
    is_regenerated_at_rollover, league_awards, player_statistics, season_calendar,
    season_has_started, season_tables, world_year,
};
use crate::game::Game;
use crate::turn::cup_renewal::{is_continental_cup, is_domestic_cup, is_renewed_by_the_day};
use crate::world::ladder::is_ladder_table;

/// The competitions a rollover now settles and renews. Every step of the rollover asks this one
/// question, so a competition it leaves running keeps its table, its awards race and its figures.
pub fn closing_at_rollover(game: &Game) -> HashSet<String> {
    let countries = Countries::of(game, Settlement::Rollover);
    game.competitions_in_play()
        .iter()
        .filter(|competition| is_regenerated_at_rollover(competition))
        .filter(|competition| !countries.keep_waiting(competition))
        .filter(|competition| !countries.are_filling(game, competition))
        .map(|competition| competition.id.clone())
        .collect()
}

/// Boards must read the final tables before the day replaces them.
pub(crate) fn close_finished_countries(game: &mut Game) {
    let closing = closing_after_the_day(game);
    if !closing.is_empty() {
        close(game, &closing);
    }
}

/// Whether one of `countries` has a division still to play, one yet to kick off included. The rollover
/// renews none of its divisions until then, so the season must not be offered as over before.
pub(super) fn any_still_plays(game: &Game, countries: &BTreeSet<&str>) -> bool {
    let playing = Countries::of(game, Settlement::Rollover).playing;
    countries.iter().any(|country| playing.contains(*country))
}

/// What a country is told apart by. A league of no country stands alone.
pub(crate) fn country_key(table: &League) -> &str {
    table.country_id.as_deref().unwrap_or(&table.id)
}

/// Whether `table` finished a season after `partner`'s current one began. Season numbers can't tell:
/// two countries that exchange clubs can stay a year apart.
fn finished_during(game: &Game, table: &League, partner: &League) -> bool {
    if may_have_finished_unrecorded(game, table) {
        return true;
    }
    let competitive = partner.fixtures.iter().filter(|f| f.is_competitive());
    let Some(began) = competitive.map(|fixture| fixture.date.as_str()).min() else {
        return false;
    };
    game.edition_archive
        .iter()
        .any(|edition| edition.competition_id == table.id && edition.completed_on.as_str() >= began)
}

/// Whether the last season end came before this save began to keep finished seasons, and it knows of
/// none of `table` since. Such a save cannot tell whether that season end was its.
fn may_have_finished_unrecorded(game: &Game, table: &League) -> bool {
    let Some(rollover) = world_year::last_rollover_on(game) else {
        return false;
    };
    game.edition_archive.iter().all(|edition| {
        edition.competition_id != table.id && edition.completed_on.as_str() > rollover
    })
}

enum Settlement {
    DayEnd,
    Rollover,
}

struct Countries {
    playing: HashSet<String>,
    later_editions: HashSet<String>,
}

impl Countries {
    fn of(game: &Game, at: Settlement) -> Self {
        let tables = game.competitions_in_play();
        let deciding: HashSet<_> = season_tables(game).into_iter().map(country_key).collect();
        // An older save can already have renewed one half of a split season.
        let mut under_way: HashMap<&str, u32> = HashMap::new();
        for table in tables
            .iter()
            .filter(|t| is_ladder_table(t) && season_has_started(t))
        {
            let season = under_way.entry(country_key(table)).or_insert(table.season);
            *season = table.season.min(*season);
        }
        let today = game.clock.today().to_iso();
        let mut playing = HashSet::new();
        let mut later_editions = HashSet::new();
        for competition in tables {
            let country = country_key(competition);
            let follows = deciding.contains(country);
            if under_way
                .get(country)
                .is_some_and(|&year| competition.season > year)
            {
                if !follows && is_ladder_table(competition) {
                    later_editions.insert(competition.id.clone());
                }
                continue;
            }
            // The screen still follows the manager's leagues. A foreign country also
            // waits for its own cups and playoffs, including a final attached to a table.
            let domestic = competition.kind == CompetitionType::League
                && competition.scope == CompetitionScope::Domestic;
            let counts = is_ladder_table(competition)
                || (!follows && (domestic || is_domestic_cup(competition)));
            if counts
                && competition.fixtures.iter().any(|fixture| {
                    fixture.is_competitive() && super::can_still_play(fixture, &today)
                })
            {
                playing.insert(country.to_string());
            }
        }
        if matches!(at, Settlement::DayEnd) {
            playing.extend(deciding.into_iter().map(str::to_string));
        }
        berths::wait_for_exchange_partners(
            tables,
            |table, partner| finished_during(game, table, partner),
            &mut playing,
        );
        Self {
            playing,
            later_editions,
        }
    }

    fn keep_waiting(&self, table: &League) -> bool {
        is_ladder_table(table)
            && (self.playing.contains(country_key(table))
                || self.later_editions.contains(&table.id))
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

/// The leagues due to close today, excluding any held for the manager's screen.
pub fn closing_after_the_day(game: &Game) -> HashSet<String> {
    if !game.world_year.known {
        return HashSet::new();
    }
    let mut ended = game
        .competitions_in_play()
        .iter()
        .filter(|table| is_ladder_table(table) && is_league_season_ended(table))
        .peekable();
    if ended.peek().is_none() {
        return HashSet::new();
    }
    let countries = Countries::of(game, Settlement::DayEnd);
    ended
        .filter(|table| !countries.keep_waiting(table))
        .map(|table| table.id.clone())
        .collect()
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
    crate::aging::hold_put_off_reviews(game, today, RunAt::MidSeason);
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
    // Today's matches have already run. A full four-week preseason could start today.
    crate::schedule::append_preseason_friendlies(&mut game.competitions, today.add_days(1));
    crate::world::foundations::settle_club_calendar(game, &blackout, &shown);
    game.sync_legacy_league();
    world_year::pass_on_to_the_anniversary(game, closing);
    // The day's own check of the squads has already run.
    crate::squad_floor::warn_users_club_after_the_rollover(game);
}

pub(super) fn archive(game: &mut Game, closing: &HashSet<String>) {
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
    use crate::end_of_season::{WorldYear, final_table_on_show, is_season_complete};
    use crate::test_support::{
        club_in_442, game_with_user_at_user, natural_eleven, rated_player, squad_of_fifteen,
    };
    use domain::competition_calendar::CalendarMetadata;
    use domain::date::Day;
    use domain::edition_archive::CompletedEdition;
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

    fn next_winter() -> Day {
        Day::from_ymd(2028, 12, 5).unwrap()
    }

    /// [`england_after_a_rollover_abroad`], with its second division in France, whose season of
    /// 2028 opens in autumn. England's champions change places with a club there.
    fn england_linked_to_a_later_france() -> Game {
        let mut game = england_after_a_rollover_abroad();
        let mut france = division("eng-2", "FR", 1, SECOND, next_winter());
        france.season = 2028;
        game.competitions[1] = france;
        game.competitions[0].berths.push(domain::league::Berth {
            target: "eng-2".into(),
            rule: domain::league::BerthRule::PositionRange { from: 1, to: 1 },
            fallback_to: None,
        });
        game
    }

    fn prizes_paid_to(game: &Game, club: &str) -> usize {
        let posts = game.cash_journal.iter();
        posts
            .filter(|post| post.club_id == club && post.kind == CashKind::PrizeMoney)
            .count()
    }

    fn finished_edition(id: &str, completed_on: &str) -> CompletedEdition {
        CompletedEdition {
            competition_id: id.into(),
            season: 2027,
            completed_on: completed_on.into(),
            champion_id: "e".into(),
            participant_ids: Vec::new(),
            standings: Vec::new(),
            groups: Vec::new(),
            knockout_rounds: Vec::new(),
            fixtures: Vec::new(),
        }
    }

    fn end_the_day(game: &mut Game, day: Day) {
        for league in &mut game.competitions {
            play_until(league, day);
        }
        game.clock.current_date = day.noon();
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
        game.clock.current_date = march(31).noon();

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
            game.clock.current_date = day.add_days(1).noon();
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
        game.clock.current_date = march(8).noon();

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
        game.clock.current_date = march(8).noon();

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

    fn brazil_before_england() -> Game {
        let mut game = england_after_a_rollover_abroad();
        let last = Day::from_ymd(2027, 12, 5).unwrap();
        for (index, clubs) in [FIRST, SECOND].into_iter().enumerate() {
            let mut league = division(&format!("br-{index}"), "BR", index as u32, clubs, last);
            league.season_start_month = 1;
            league.season_start_day = 28;
            game.competitions[index] = league;
        }
        game.competitions[2] = division("home", "ENG", 0, ["user", "rival", "x", "y"], march(30));
        game.world_year.last_rollover_on = Some("2027-04-18".into());
        game.last_season_rollover_on = Some("2027-04-18".into());
        game
    }

    fn league_days(league: &League) -> impl Iterator<Item = Day> + '_ {
        league
            .fixtures
            .iter()
            .filter(|f| f.counts_for_league_standings())
            .map(|f| Day::parse_strict(&f.date).unwrap())
    }

    /// Given a manager who stays in England, when Brazil finishes in December,
    /// then it pays prizes, names its scorer, exchanges clubs and opens again in January.
    #[test]
    fn brazil_settles_in_december_and_opens_in_january() {
        let mut game = brazil_before_england();
        let mut scorer = rated_player("scorer", "a", Position::Forward, 75);
        scorer.stats.appearances = 6;
        scorer.stats.goals = 5;
        scorer
            .league_stats_by_competition
            .insert("br-0".into(), scorer.stats.clone());
        game.players.push(scorer);

        end_the_day(&mut game, Day::from_ymd(2027, 12, 5).unwrap());

        let awards = game
            .world_history
            .league_season_awards("br-0", 2027)
            .unwrap();
        assert_eq!(awards.golden_boot.as_ref().unwrap().player_id, "scorer");
        assert!(
            game.cash_journal.iter().any(|p| p.club_id == "a"
                && p.kind == CashKind::PrizeMoney
                && p.amount == 5_000_000)
        );
        assert!(table(&game, "br-0").participant_ids.contains(&"e".into()));
        assert!(table(&game, "br-1").participant_ids.contains(&"d".into()));
        let first = league_days(table(&game, "br-0")).min().unwrap();
        assert_eq!((first.year(), first.month()), (2028, 1));
    }

    /// Given Brazil's leagues on their last day, in a career in England
    /// When the day ends and they are renewed, and then the first match of the new season is played
    /// Then the first division shows its 2027 final table, and after that match its own
    #[test]
    fn a_league_closed_by_the_day_shows_its_final_table_until_it_kicks_off() {
        let mut game = brazil_before_england();
        let final_table = |game: &Game| {
            final_table_on_show(
                table(game, "br-0"),
                &game.competitions,
                &game.edition_archive,
            )
            .map(|shown| {
                let champion = shown.edition.standings[0].team_id.clone();
                (shown.edition.season, champion, shown.new_season_starts_on)
            })
        };

        end_the_day(&mut game, Day::from_ymd(2027, 12, 5).unwrap());

        assert_eq!(table(&game, "br-0").season, 2028);
        let opens = league_days(table(&game, "br-0")).min().unwrap();
        assert_eq!(
            final_table(&game),
            Some((2027, "a".to_string(), opens.to_iso()))
        );

        let league = game.competitions.iter_mut().find(|l| l.id == "br-0");
        play_until(league.unwrap(), opens);

        assert_eq!(final_table(&game), None);
    }

    /// Given six appearances since the yearly run, when a foreign league closes,
    /// then only its award figures go and the six still count once towards the career.
    #[test]
    fn closing_a_country_leaves_the_year_and_player_totals_alone() {
        let mut game = brazil_before_england();
        let mut player = rated_player("forward", "a", Position::Forward, 75);
        player.stats.appearances = 6;
        player
            .league_stats_by_competition
            .insert("br-0".into(), player.stats.clone());
        game.players.push(player);
        let before = game.world_year.clone();
        end_the_day(&mut game, Day::from_ymd(2027, 12, 5).unwrap());

        assert_eq!(game.world_year, before);
        assert_eq!(game.last_season_rollover_on.as_deref(), Some("2027-04-18"));
        assert_eq!(game.players.len(), 1);
        let player = &game.players[0];
        assert!(player.league_stats_by_competition.is_empty());
        assert_eq!(player.stats.appearances, 6);
        assert!(player.career.is_empty());
    }

    /// Given a save with Brazil already finished, when the first two days are played,
    /// then Brazil closes on the first day only and still has a full break.
    #[test]
    fn a_finished_country_in_an_old_save_closes_once_on_the_first_day() {
        let mut game = brazil_before_england();
        let today = Day::from_ymd(2028, 1, 15).unwrap();
        game.clock.current_date = today.noon();
        for league in &mut game.competitions {
            play_until(league, today.add_days(-1));
        }
        let mut loaded: Game =
            serde_json::from_value(crate::wire::truthful_value(&game).unwrap()).unwrap();
        loaded.last_season_rollover_on = Some("2027-04-18".into());
        world_year::backfill_world_year(&mut loaded);

        for day in [today, today.add_days(1)] {
            end_the_day(&mut loaded, day);
            let league = table(&loaded, "br-0");
            assert_eq!(league.season, 2028);
            assert_eq!(league_days(league).min().unwrap(), today.add_days(28));
            assert_eq!(paid_for(&loaded, "a"), ["br-0"]);
            assert_eq!(loaded.edition_archive.len(), 2);
        }
    }

    /// Given a late finish with room for only four weeks off, when the day
    /// closes after all its matches, then the first friendly is still ahead.
    #[test]
    fn a_short_break_does_not_leave_a_friendly_on_the_finished_day() {
        let mut game = england_after_a_rollover_abroad();
        let clubs = ["a", "b", "c", "d", "e", "f"].map(str::to_string);
        let today = march(14);
        let mut league = crate::schedule::generate_league(
            "League",
            2027,
            &clubs,
            today.add_days(-63).midnight(),
        );
        league.country_id = Some("ENG".into());
        league.season_start_month = 1;
        league.season_start_day = 28;
        let id = league.id.clone();
        game.competitions.remove(1);
        game.competitions[0] = league;
        end_the_day(&mut game, today);

        let renewed = table(&game, &id);
        assert_eq!(league_days(renewed).min().unwrap(), today.add_days(28));
        assert!(
            renewed
                .fixtures
                .iter()
                .any(|f| f.competition == domain::league::FixtureCompetition::Friendly)
        );
        assert!(renewed.fixtures.iter().all(|f| f.date > today.to_iso()));
    }

    /// Given a league of six clubs that ends on 14 March and opens again 29 days later
    /// When its last day closes
    /// Then the friendlies of 15 March are given up, and the clubs play again from 22 March.
    #[test]
    fn a_league_that_opens_29_days_later_plays_no_friendly_the_day_after_its_last_match() {
        let mut game = england_after_a_rollover_abroad();
        let clubs = ["a", "b", "c", "d", "e", "f"].map(str::to_string);
        let today = march(14);
        let mut league = crate::schedule::generate_league(
            "League",
            2027,
            &clubs,
            today.add_days(-63).midnight(),
        );
        league.country_id = Some("ENG".into());
        league.season_start_month = 4;
        league.season_start_day = 12;
        let id = league.id.clone();
        game.competitions.remove(1);
        game.competitions[0] = league;

        end_the_day(&mut game, today);

        let renewed = table(&game, &id);
        assert_eq!(league_days(renewed).min().unwrap(), today.add_days(29));
        let friendlies: BTreeSet<&str> = renewed
            .fixtures
            .iter()
            .filter(|f| f.competition == domain::league::FixtureCompetition::Friendly)
            .map(|f| f.date.as_str())
            .collect();
        assert_eq!(
            friendlies,
            BTreeSet::from(["2028-03-22", "2028-03-29", "2028-04-05"])
        );
    }

    /// Given a league whose last round is on 7 March and whose playoff, between two of its six clubs,
    ///       is on 14 March, which opens again 29 days after that, and which has last season's edition
    ///       in the archive
    /// When the day of the playoff closes
    /// Then those two play no friendly before 22 March, and one between two others stays on the 15th.
    #[test]
    fn a_playoff_after_the_last_round_gives_its_clubs_their_rest() {
        let mut game = england_after_a_rollover_abroad();
        let clubs = ["a", "b", "c", "d", "e", "f"].map(str::to_string);
        let today = march(14);
        let mut league = crate::schedule::generate_league(
            "League",
            2027,
            &clubs,
            today.add_days(-70).midnight(),
        );
        league.country_id = Some("ENG".into());
        league.season_start_month = 4;
        league.season_start_day = 12;
        play_until(&mut league, march(7));
        league.fixtures.push(domain::league::Fixture {
            id: "playoff".into(),
            competition_id: league.id.clone(),
            date: today.to_iso(),
            home_team_id: "a".into(),
            away_team_id: "b".into(),
            competition: domain::league::FixtureCompetition::Cup,
            status: FixtureStatus::Completed,
            result: Some(MatchResult {
                home_goals: 1,
                ..Default::default()
            }),
            ..Default::default()
        });
        let id = league.id.clone();
        game.competitions.remove(1);
        game.competitions[0] = league;
        game.edition_archive.push(CompletedEdition {
            season: 2026,
            ..finished_edition(&id, "2027-03-07")
        });

        end_the_day(&mut game, today);

        let edition = game.edition_archive.last().expect("the league is archived");
        assert_eq!(edition.completed_on, "2028-03-07");
        let first_friendly = |clubs: &[&str]| {
            let friendlies = table(&game, &id).fixtures.iter().filter(|f| {
                f.competition == domain::league::FixtureCompetition::Friendly
                    && (clubs.contains(&f.home_team_id.as_str())
                        || clubs.contains(&f.away_team_id.as_str()))
            });
            friendlies.map(|f| f.date.clone()).min()
        };
        assert_eq!(first_friendly(&["a", "b"]).as_deref(), Some("2028-03-22"));
        assert_eq!(
            first_friendly(&["c", "d", "e", "f"]).as_deref(),
            Some("2028-03-15")
        );
    }

    /// Given England's cup, played out in January, when its leagues end on an ordinary day,
    /// then both divisions have their friendlies in July: three weeks of them, as four clubs have only
    /// three others to meet.
    #[test]
    fn a_country_with_a_finished_cup_still_has_a_preseason() {
        let mut game = england_after_a_rollover_abroad();
        let clubs: Vec<String> = FIRST
            .iter()
            .chain(&SECOND)
            .map(|id| id.to_string())
            .collect();
        let mut cup = crate::schedule::generate_knockout_cup(
            "Cup",
            2027,
            &clubs,
            Day::from_ymd(2028, 1, 8).unwrap().midnight(),
            CompetitionType::Cup,
            CompetitionScope::Domestic,
        );
        cup.country_id = Some("ENG".into());
        for tie in &mut cup.fixtures {
            tie.status = FixtureStatus::Completed;
            tie.result = Some(MatchResult {
                home_goals: 1,
                ..Default::default()
            });
        }
        game.competitions.push(cup);

        end_the_day(&mut game, march(14));

        for id in ["eng-1", "eng-2"] {
            let friendlies: Vec<_> = table(&game, id)
                .fixtures
                .iter()
                .filter(|f| f.competition == domain::league::FixtureCompetition::Friendly)
                .map(|f| f.date.as_str())
                .collect();
            assert_eq!(friendlies.len(), 6, "{id}");
            assert!(friendlies.iter().all(|date| date.starts_with("2028-07-")));
        }
    }

    /// Given a manager sacked in England, when the last match there ends,
    /// then England still waits for the end-of-season screen.
    #[test]
    fn an_unemployed_manager_settles_the_last_clubs_country_on_screen() {
        let mut game = england_after_a_rollover_abroad();
        game.manager.team_id = Some("a".into());
        game.manager.career_history = vec![domain::manager::ManagerCareerEntry::open(
            "a".into(),
            "a".into(),
            "2027-08-01".into(),
        )];
        game.manager.fire("2028-03-10");
        end_the_day(&mut game, march(14));
        assert_eq!(seasons(&game), [2027, 2027]);
        assert!(is_season_complete(&game));
        assert!(closing_at_rollover(&game).contains("eng-1"));
    }

    /// Given a new Argentine league in an English career, when three seasons are drawn,
    /// then each Apertura ends before that season's Clausura starts.
    #[test]
    fn argentinas_halves_stay_apart_over_successive_seasons() {
        use crate::world::test_fixtures::nation_team;
        let mut game =
            crate::end_of_season::tests::calendar_game(crate::end_of_season::tests::at(2033, 1, 1));
        game.teams = (0..20)
            .map(|i| nation_team(&format!("ar{i}"), "AR", 900 - i))
            .collect();
        game.teams
            .extend(["user", "rival"].map(|id| nation_team(id, "ENG", 800)));
        game.manager.hire("user".into());
        game.competitions = crate::world::foundations::build_foundation_competitions(&game, 20);
        world_year::open_world_year(&mut game);
        for year in 2033..2036 {
            let opening = table(&game, "ar-d1-apertura");
            let closing = table(&game, "ar-d1-clausura");
            assert_eq!((opening.season, closing.season), (year, year));
            assert_eq!(league_days(opening).min().unwrap().month(), 2);
            assert!(league_days(opening).max().unwrap() < league_days(closing).min().unwrap());
            let last = league_days(closing).max().unwrap();
            for competition in &mut game.competitions {
                if competition.country_id.as_deref() == Some("AR") {
                    crate::competition_test_support::finish(competition);
                }
            }
            game.clock.current_date = last.noon();
            close_finished_countries(&mut game);
            assert_eq!(paid_for(&game, "ar0").len(), (year - 2032) as usize);
        }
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

    /// Given an English division feeding a French one, when their last matches fall a week apart,
    /// then both wait and exchange clubs on the later day.
    #[test]
    fn countries_that_exchange_clubs_close_together() {
        let mut game = england_after_a_rollover_abroad();
        game.competitions[1].country_id = Some("FR".into());
        game.competitions[0].berths.push(domain::league::Berth {
            target: "eng-2".into(),
            rule: domain::league::BerthRule::PositionRange { from: 1, to: 1 },
            fallback_to: None,
        });
        end_the_day(&mut game, march(7));
        assert_eq!(seasons(&game), [2027, 2027]);
        assert!(!closing_at_rollover(&game).contains("eng-1"));

        end_the_day(&mut game, march(14));
        assert_eq!(seasons(&game), [2028, 2028]);
        assert!(table(&game, "eng-1").participant_ids.contains(&"h".into()));
        assert!(table(&game, "eng-2").participant_ids.contains(&"a".into()));
    }

    /// Given an older save in which France, England's partner, was renewed alone and opens in autumn,
    /// when England's last match is played in March,
    /// then England closes that day instead of waiting for France's new season to end.
    #[test]
    fn a_partner_renewed_before_it_begins_holds_nobody_back() {
        let mut game = england_linked_to_a_later_france();

        end_the_day(&mut game, march(7));

        assert_eq!(seasons(&game), [2028, 2028]);
        let clubs = &table(&game, "eng-1").participant_ids;
        assert!(FIRST.iter().all(|club| clubs.contains(&club.to_string())));
    }

    /// Given the same older save, in which a cup elsewhere has finished since and is the first
    ///       competition it keeps,
    /// when England's last match is played in March,
    /// then England closes that day all the same.
    #[test]
    fn a_cup_finished_elsewhere_does_not_bring_the_wait_back() {
        let mut game = england_linked_to_a_later_france();
        game.edition_archive
            .push(finished_edition("cup", "2028-03-01"));

        end_the_day(&mut game, march(7));

        assert_eq!(seasons(&game), [2028, 2028]);
    }

    /// Given the same save, which has kept a season of France's that ended after the last season end
    ///       and before England's season began,
    /// when England's last match is played in March,
    /// then England keeps its table until both can exchange clubs: France is known not to have
    ///      finished during England's season.
    #[test]
    fn a_partner_known_to_have_finished_before_the_season_is_waited_for() {
        let mut game = england_linked_to_a_later_france();
        game.world_year.last_rollover_on = Some("2028-01-10".into());
        game.edition_archive
            .push(finished_edition("eng-2", "2028-01-20"));

        end_the_day(&mut game, march(7));

        assert_eq!(seasons(&game), [2027, 2028]);
    }

    /// Given a new career in which England's partner opens its first season in the next year,
    /// when England's last match is played before that,
    /// then England keeps its table until both can exchange clubs.
    #[test]
    fn a_partner_whose_first_season_opens_next_year_is_waited_for() {
        let mut game = england_linked_to_a_later_france();
        game.world_year.last_rollover_on = None;

        end_the_day(&mut game, march(7));

        assert_eq!(seasons(&game), [2027, 2028]);
    }

    /// Given England waiting for France's first season,
    /// when the manager's season ends in Brazil before France has begun,
    /// then England keeps its table, and is paid once, on the day both can exchange clubs.
    #[test]
    fn a_season_end_abroad_does_not_end_the_wait_for_a_partner() {
        let mut game = england_linked_to_a_later_france();
        game.world_year.last_rollover_on = None;
        end_the_day(&mut game, march(30));

        game.clock.current_date = march(31).noon();
        crate::end_of_season::process_end_of_season(&mut game);
        assert_eq!(seasons(&game), [2027, 2028]);
        assert_eq!(table(&game, "bra").season, 2029);
        end_the_day(&mut game, march(31).add_days(1));
        assert_eq!(seasons(&game), [2027, 2028]);
        assert_eq!(prizes_paid_to(&game, "a"), 0);

        end_the_day(&mut game, next_winter());
        assert_eq!(seasons(&game), [2028, 2029]);
        assert_eq!(prizes_paid_to(&game, "a"), 1);
    }

    /// Given England and France, whose seasons stay a year apart after they exchanged clubs,
    /// when England's next season ends before France's has begun,
    /// then England waits for France again.
    #[test]
    fn partners_a_season_apart_go_on_waiting_for_each_other() {
        let mut game = england_linked_to_a_later_france();
        game.world_year.last_rollover_on = None;
        end_the_day(&mut game, next_winter());
        assert_eq!(seasons(&game), [2028, 2029]);

        let eve = |league: &League| {
            let opener = league.fixtures.iter().map(|f| f.date.clone()).min();
            Day::parse_strict(&opener.unwrap()).unwrap().add_days(-1)
        };
        let before_france = eve(table(&game, "eng-2"));
        end_the_day(&mut game, before_france);

        assert!(is_league_season_ended(table(&game, "eng-1")));
        assert_eq!(seasons(&game), [2028, 2029]);
    }

    /// Given France, renewed alone when it finished during England's season,
    /// when England's last match is played before France begins again,
    /// then England closes that day.
    #[test]
    fn a_partner_that_finished_during_the_season_holds_nobody_back() {
        let mut game = england_linked_to_a_later_france();
        game.edition_archive
            .push(finished_edition("eng-2", "2028-02-20"));

        end_the_day(&mut game, march(7));

        assert_eq!(seasons(&game), [2028, 2028]);
    }

    /// Given a deciding table without a country linked to France, when France still plays,
    /// then the manager cannot advance until both sides can exchange clubs.
    #[test]
    fn a_league_without_a_country_waits_for_its_exchange_partner() {
        let mut game = england_after_a_rollover_abroad();
        game.manager.hire("a".into());
        game.competitions[0].country_id = None;
        game.competitions[1].country_id = Some("FR".into());
        game.competitions[0].berths.push(domain::league::Berth {
            target: "eng-2".into(),
            rule: domain::league::BerthRule::PositionRange { from: 1, to: 1 },
            fallback_to: None,
        });
        end_the_day(&mut game, march(7));
        assert!(!is_season_complete(&game));
        end_the_day(&mut game, march(14));
        assert!(is_season_complete(&game));
        assert_eq!(seasons(&game), [2027, 2027]);
        assert_eq!(closing_at_rollover(&game).len(), 2);
    }

    /// Given a finished division with a second division still playing, when a rollover
    /// abroad draws new fixtures, then its archive and manager credit wait too.
    #[test]
    fn a_held_division_is_archived_only_when_its_country_closes() {
        let mut game = england_after_a_rollover_abroad();
        let mut manager = game.manager.clone();
        manager.id = "other-manager".into();
        manager.hire("a".into());
        let index = game.managers.len();
        game.managers.push(manager);
        end_the_day(&mut game, march(7));
        competitions::regenerate_competitions_for_new_season(
            &mut game,
            2028,
            march(7).add_days(28).midnight(),
        );
        assert!(game.edition_archive.is_empty());
        assert_eq!(game.managers[index].career_stats.matches_managed, 0);
        end_the_day(&mut game, march(14));
        assert_eq!(game.edition_archive.len(), 2);
        assert_eq!(game.managers[index].career_stats.matches_managed, 6);
    }

    /// Given a later domestic final, when the leagues end and then the final is played,
    /// then settlement waits for the final, and so would a season end abroad in between.
    #[test]
    fn a_country_waits_for_its_cup_final() {
        let mut game = england_after_a_rollover_abroad();
        let mut cup = crate::competition_test_support::cup(4);
        cup.country_id = Some("ENG".into());
        cup.season = 2027;
        let last = cup.fixtures.last_mut().unwrap();
        let result = last.result.take();
        last.status = FixtureStatus::Scheduled;
        last.date = march(18).to_iso();
        game.competitions.push(cup);
        end_the_day(&mut game, march(14));
        assert_eq!(seasons(&game), [2027, 2027]);
        assert!(!closing_at_rollover(&game).contains("eng-1"));

        let last = game.competitions[3].fixtures.last_mut().unwrap();
        last.status = FixtureStatus::Completed;
        last.result = result;
        end_the_day(&mut game, march(18));
        assert_eq!(seasons(&game), [2028, 2028]);
    }

    /// Given two finished halves with a playoff attached, when its final is played,
    /// then the country closes once and pays for one season.
    #[test]
    fn both_halves_wait_for_the_playoff_final() {
        let mut game = a_split_season(1, "2028-03-08");
        let mut playoff = game.competitions[1].fixtures[0].clone();
        playoff.competition = domain::league::FixtureCompetition::Cup;
        playoff.date = march(25).to_iso();
        game.competitions[1].fixtures.push(playoff);
        end_the_day(&mut game, march(22));
        assert_eq!(halves(&game), [2027, 2027]);
        assert!(paid_for(&game, "a").is_empty());
        end_the_day(&mut game, march(25));
        assert_eq!(halves(&game), [2028, 2028]);
        assert_eq!(paid_for(&game, "a"), ["ar-closing"]);
    }

    /// Given a continental tie on Brazil's next opening day, when the league renews,
    /// then the tie stands and the league leaves at least three days for rest.
    #[test]
    fn a_restarting_league_keeps_clear_of_a_continental_tie() {
        let mut game = brazil_before_england();
        let day = Day::from_ymd(2028, 1, 28).unwrap();
        let cup = crate::schedule::generate_knockout_cup(
            "Continental",
            2027,
            &["a".into(), "rival".into()],
            day.midnight(),
            CompetitionType::ContinentalClub,
            CompetitionScope::Continental,
        );
        let before = serde_json::to_value(&cup).unwrap();
        game.competitions.push(cup);
        end_the_day(&mut game, Day::from_ymd(2027, 12, 5).unwrap());
        assert_eq!(serde_json::to_value(&game.competitions[3]).unwrap(), before);
        let league = table(&game, "br-0");
        assert_eq!(league.season, 2028);
        let dates: Vec<_> = league
            .fixtures
            .iter()
            .filter(|f| {
                f.counts_for_league_standings() && (f.home_team_id == "a" || f.away_team_id == "a")
            })
            .map(|f| Day::parse_strict(&f.date).unwrap())
            .collect();
        assert_eq!(dates.len(), 6);
        assert!(dates.iter().all(|date| date.days_since(day) >= 3));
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
            game.clock.current_date = day.noon();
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
    /// Then the second division waits too, because both halves belong to the same year.
    #[test]
    fn an_older_split_season_waits_for_its_second_half_to_start() {
        let mut game = a_split_season(2, "2028-03-08");
        let ended = Day::from_ymd(2028, 2, 22).unwrap();
        let second = division("ar-second", "AR", 2, SECOND, ended);
        game.competitions.push(second);
        for league in &mut game.competitions {
            play_until(league, ended);
        }
        game.clock.current_date = ended.add_days(1).noon();

        assert!(!closing_at_rollover(&game).contains("ar-second"));
    }

    /// Given a delayed Clausura in an older save, when the following Apertura
    /// has finished too, then it stays for its own Clausura.
    #[test]
    fn a_late_clausura_does_not_close_the_next_years_apertura() {
        let mut game = a_split_season(2, "2028-02-23");
        game.competitions[0].season = 2028;
        end_the_day(&mut game, march(22));
        assert_eq!(halves(&game), [2028, 2028]);
        assert_eq!(paid_for(&game, "a"), ["ar-closing"]);
        assert!(season_has_started(&game.competitions[0]));
    }

    /// Given an older save whose halves are a year apart, and a manager at one of their clubs,
    /// When his season ends with the later opening half finishing last,
    /// Then each club has one prize, for the table his season is read from.
    #[test]
    fn halves_a_year_apart_pay_one_prize_at_the_managers_season_end() {
        let mut game = a_split_season(2, "2028-02-23");
        game.manager.team_id = Some("a".into());
        let last_day = march(29);
        let opening = &mut game.competitions[0];
        opening.season = 2028;
        opening.fixtures.last_mut().unwrap().date = last_day.to_iso();
        for league in &mut game.competitions {
            play_until(league, last_day);
        }
        game.clock.current_date = march(30).noon();
        let closing = closing_at_rollover(&game);
        assert!(closing.contains("ar-opening") && closing.contains("ar-closing"));

        club_records::record_results_and_pay_prizes(&mut game, "a", &last_day.to_iso(), &closing);

        for club in FIRST {
            assert_eq!(paid_for(&game, club), ["ar-opening"]);
        }
    }

    /// Given a save that already renewed the opening half alone,
    /// when the previous closing half ends with the next opening half under way,
    /// then only the older season closes and each club receives one prize.
    #[test]
    fn a_split_season_already_out_of_step_finishes_the_older_year() {
        let mut game = a_split_season(2, "2028-02-23");
        let rollover = Day::from_ymd(2028, 2, 23).unwrap();
        for league in &mut game.competitions {
            play_until(league, rollover);
        }
        game.clock.current_date = rollover.noon();
        let closing = HashSet::from(["ar-opening".to_string()]);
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
