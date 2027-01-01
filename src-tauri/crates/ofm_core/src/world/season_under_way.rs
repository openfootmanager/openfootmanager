//! Which season each competition is in on the day a career opens.
//!
//! The rule: a career that opens before the date its world was built on finds a country in last
//! year's season while one of its leagues, or of those it exchanges clubs with, has more than
//! [`DAYS_LEFT_OF_A_SEASON`] days of it to run, and every other competition in this year's.

use std::collections::{HashMap, HashSet};

use domain::date::Day;
use domain::league::League;

use super::is_before_the_worlds_date;
use super::ladder::is_ladder_table;
use super::plan::PRESEASON_ANCHOR_BUFFER_DAYS;
use crate::end_of_season::{ExchangeLinks, country_key};
use crate::generator::competition_def::clamped_season_day;
use crate::generator::{next_season_start, start_date_at_game_open};
use crate::schedule::{LEAGUE_MATCHDAY_GAP_DAYS, league_table_legs, round_robin_matchdays};
use crate::slices::teams::league_member_ids;

/// A season with this many days left, or fewer, is over for a career that opens now: a whole season
/// played for a last round or two would leave its country in a season of its own.
const DAYS_LEFT_OF_A_SEASON: i64 = 30;

/// How long before its country's league a cup or a second division can open and be of its season.
const LONGEST_LEAD_DAYS: i64 = 90;

/// A cup that opens in an earlier month belongs to the season it is played in the middle of.
const FIRST_MONTH_OF_A_LEAD: u32 = 5;

/// The first day of the season each of `competitions` is in, or is about to begin, when a career
/// opens on `opening`. In the order they came in.
pub(super) fn opening_days(competitions: &[League], opening: Day) -> Vec<Day> {
    let under_way = SeasonsUnderWay::on(competitions, opening);
    competitions
        .iter()
        .map(|competition| match under_way.beginning_for(competition) {
            Some(beginning) => next_season_start(
                beginning.midnight(),
                competition.season_start_month,
                competition.season_start_day,
            )
            .day(),
            None => this_years_opening(competition, opening),
        })
        .collect()
}

fn this_years_opening(competition: &League, opening: Day) -> Day {
    let (month, day) = (competition.season_start_month, competition.season_start_day);
    start_date_at_game_open(opening, month, day).0
}

/// Last year's seasons that are still being played. Each has the first day on which a competition
/// can open and belong to it.
#[derive(Default)]
struct SeasonsUnderWay<'a> {
    by_country: HashMap<&'a str, Day>,
    by_club: HashMap<&'a str, Day>,
}

impl<'a> SeasonsUnderWay<'a> {
    fn on(competitions: &'a [League], opening: Day) -> Self {
        let mut seasons = Self::default();
        if !is_before_the_worlds_date(opening) {
            return seasons;
        }
        let leagues: Vec<&League> = competitions
            .iter()
            .filter(|competition| is_ladder_table(competition))
            .collect();
        let in_preseason: HashSet<&str> = leagues
            .iter()
            .filter(|league| {
                let days_away = this_years_opening(league, opening).days_since(opening);
                (1..=PRESEASON_ANCHOR_BUFFER_DAYS).contains(&days_away)
            })
            .map(|&league| country_key(league))
            .collect();
        let links = ExchangeLinks::of(competitions, |_, _| true);
        for &league in &leagues {
            let country = country_key(league);
            if in_preseason.contains(country) {
                continue;
            }
            let Some(began) = last_years_season_under_way(league, opening) else {
                continue;
            };
            let beginning = earliest_opening_in_a_season_from(began);
            let mut in_that_season = HashSet::from([country.to_string()]);
            links.spread(&mut in_that_season);
            for &member in &leagues {
                let country = country_key(member);
                if in_that_season.contains(country) && !in_preseason.contains(country) {
                    let earliest = seasons.by_country.entry(country).or_insert(beginning);
                    *earliest = beginning.min(*earliest);
                }
            }
        }
        for &league in &leagues {
            if let Some(beginning) = seasons.by_country.get(country_key(league)) {
                for club in league_member_ids(league) {
                    let earliest = seasons.by_club.entry(club).or_insert(*beginning);
                    *earliest = (*beginning).min(*earliest);
                }
            }
        }
        seasons
    }

    /// The season `competition` belongs to: its country's, or its clubs' if it has no country.
    fn beginning_for(&self, competition: &League) -> Option<Day> {
        let of_its_country = self.by_country.get(country_key(competition)).copied();
        if of_its_country.is_some() || competition.country_id.is_some() {
            return of_its_country;
        }
        league_member_ids(competition)
            .into_iter()
            .filter_map(|club| self.by_club.get(club).copied())
            .min()
    }
}

/// The first day on which a competition can open and be of the season a league began on `began`.
fn earliest_opening_in_a_season_from(began: Day) -> Day {
    let lead = began.add_days(-LONGEST_LEAD_DAYS);
    Day::from_ymd(began.year(), FIRST_MONTH_OF_A_LEAD, 1)
        .map_or(began, |first| first.max(lead).min(began))
}

/// The day `league` opened last year, if that season has more than [`DAYS_LEFT_OF_A_SEASON`] to run
/// on `opening` and this year's has yet to begin. Counted in weekly rounds from the first, as the
/// calendar is drawn.
fn last_years_season_under_way(league: &League, opening: Day) -> Option<Day> {
    if this_years_opening(league, opening) <= opening {
        return None;
    }
    let began = clamped_season_day(
        opening.year() - 1,
        league.season_start_month,
        league.season_start_day,
    );
    let clubs = league_member_ids(league).len();
    let rounds = round_robin_matchdays(clubs, league_table_legs(league).into()) as i64;
    let last_round = began.add_days((rounds - 1) * i64::from(LEAGUE_MATCHDAY_GAP_DAYS));
    (last_round.days_since(opening) > DAYS_LEFT_OF_A_SEASON).then_some(began)
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::league::{Berth, BerthRule, CompetitionScope, CompetitionType};

    fn day(year: i32, month: u32, day: u32) -> Day {
        Day::from_ymd(year, month, day).unwrap()
    }

    fn league(country: &str, (month, day): (u8, u8), clubs: usize) -> League {
        let id = format!("{country}-{month}-{day}");
        let teams: Vec<String> = (0..clubs).map(|index| format!("{id}-{index}")).collect();
        let mut league = League::new(id.clone(), id, 2033, &teams);
        league.country_id = Some(country.to_string());
        league.season_start_month = month;
        league.season_start_day = day;
        league
    }

    fn cup(country: Option<&str>, opens: (u8, u8), clubs_of: &[&League]) -> League {
        let mut cup = league("cup", opens, 0);
        cup.kind = CompetitionType::Cup;
        cup.country_id = country.map(str::to_string);
        if country.is_none() {
            cup.kind = CompetitionType::ContinentalClub;
            cup.scope = CompetitionScope::Continental;
        }
        cup.participant_ids = clubs_of
            .iter()
            .flat_map(|league| league.participant_ids.iter().take(2).cloned())
            .collect();
        cup
    }

    /// Given a league of twenty that opens on 1 August, with its last round of 2032 due on 17 April
    /// When a career opens on days from January to June 2033
    /// Then it is in the season of 2032 while more than 30 days of it are left, and waits for that
    ///      of 2033 after that
    #[test]
    fn an_august_league_is_in_last_years_season_until_its_last_month() {
        let august = [league("ENG", (8, 1), 20)];

        for opening in [day(2033, 1, 2), day(2033, 1, 30), day(2033, 3, 17)] {
            assert_eq!(opening_days(&august, opening), [day(2032, 8, 1)]);
        }
        for opening in [day(2033, 3, 18), day(2033, 6, 1)] {
            assert_eq!(opening_days(&august, opening), [day(2033, 8, 1)]);
        }
    }

    /// Given a career that opens on 30 January at a club whose league opens on 1 March, and is so
    ///       large that a year is too short for it
    /// When leagues elsewhere open on either side of those days
    /// Then the club's own league and those that opened this year, are about to, or have finished
    ///      last year's rounds or nearly so are in the season of 2033, and the rest in that of 2032
    #[test]
    fn the_leagues_around_the_opening_day_are_each_in_their_own_season() {
        let leagues = [
            league("own", (3, 1), 28),
            league("begun", (1, 28), 20),
            league("about-to-begin", (2, 1), 20),
            league("finished", (5, 1), 20),
            league("nearly-finished", (6, 1), 20),
            league("july", (7, 1), 20),
            league("october", (10, 1), 20),
        ];

        assert_eq!(
            opening_days(&leagues, day(2033, 1, 30)),
            [
                day(2033, 3, 1),
                day(2033, 1, 28),
                day(2033, 2, 1),
                day(2033, 5, 1),
                day(2033, 6, 1),
                day(2032, 7, 1),
                day(2032, 10, 1),
            ]
        );
    }

    /// Given a Welsh league of twelve whose last round was on 26 December, and which promotes its
    ///       champion to an English division of twenty
    /// When a career opens on 2 January
    /// Then both are in the season of 2032, so that they finish it together; without that promotion
    ///      the Welsh league waits for its next season
    #[test]
    fn countries_that_exchange_clubs_are_in_the_same_season() {
        let england = league("ENG", (8, 1), 20);
        let mut wales = league("WAL", (8, 1), 12);
        let unlinked = [wales.clone(), england.clone()];
        wales.berths.push(Berth {
            target: england.id.clone(),
            rule: BerthRule::PositionRange { from: 1, to: 1 },
            fallback_to: None,
        });
        let linked = [wales, england];

        let opening = day(2033, 1, 2);
        assert_eq!(opening_days(&linked, opening), [day(2032, 8, 1); 2]);
        assert_eq!(
            opening_days(&unlinked, opening),
            [day(2033, 8, 1), day(2032, 8, 1)]
        );
    }

    /// Given an English division of 24 whose 46th round is due on 16 June, and a continental cup
    ///       with its clubs
    /// When a career opens on 15 June at a Danish club, a month before its league does
    /// Then England and the cup wait for the season of 2033, as they always did in a European start
    #[test]
    fn one_last_round_does_not_hold_a_european_start_in_last_years_season() {
        let denmark = league("DK", (7, 15), 12);
        let england = league("ENG", (8, 5), 24);
        let continental = cup(None, (10, 1), &[&denmark, &england]);

        assert_eq!(
            opening_days(&[denmark, england, continental], day(2033, 6, 15)),
            [day(2033, 7, 15), day(2033, 8, 5), day(2033, 10, 1)]
        );
    }

    /// Given a league that opens on 10 August, with a short second division from 1 June and a
    ///       continental cup from 1 July
    /// When a career opens in January
    /// Then all three are in the season of 2032
    #[test]
    fn a_competition_that_opens_before_its_league_is_of_the_same_season() {
        let first = league("ENG", (8, 10), 20);
        let second = league("ENG", (6, 1), 12);
        let continental = cup(None, (7, 1), &[&first]);

        assert_eq!(
            opening_days(&[first, second, continental], day(2033, 1, 2)),
            [day(2032, 8, 10), day(2032, 6, 1), day(2032, 7, 1)]
        );
    }

    /// Given a league that opens on 1 July, with a cup from 15 April, eleven weeks before it
    /// When a career opens in January
    /// Then the league is in the season of 2032 and its cup still to come, in 2033
    #[test]
    fn a_spring_cup_is_still_to_come() {
        let summer = league("ENG", (7, 1), 20);
        let spring = cup(Some("ENG"), (4, 15), &[&summer]);

        assert_eq!(
            opening_days(&[summer, spring], day(2033, 1, 2)),
            [day(2032, 7, 1), day(2033, 4, 15)]
        );
    }

    /// Given a first division of twenty that is under way, and a second of eight that opened two
    ///       weeks before it and has finished, with a cup in September and one in January
    /// When a career opens in January
    /// Then all of them are in the season of 2032, whose January cup is still to come
    #[test]
    fn a_country_is_in_one_season_at_a_time() {
        let first = league("ENG", (8, 14), 20);
        let second = league("ENG", (8, 1), 8);
        let autumn = cup(Some("ENG"), (9, 5), &[&first, &second]);
        let winter = cup(Some("ENG"), (1, 10), &[&first, &second]);

        assert_eq!(
            opening_days(&[first, second, autumn, winter], day(2033, 1, 2)),
            [
                day(2032, 8, 14),
                day(2032, 8, 1),
                day(2032, 9, 5),
                day(2033, 1, 10),
            ]
        );
    }

    /// Given a league under way and one that opens in February
    /// When a career opens in January
    /// Then an October cup with a club of the first is in the season of 2032, and one of the
    ///      second's clubs alone in that of 2033
    #[test]
    fn a_continental_cup_is_in_the_season_of_its_clubs() {
        let europe = league("ENG", (8, 1), 20);
        let south = league("AR", (2, 1), 20);
        let shared = cup(None, (10, 1), &[&south, &europe]);
        let southern = cup(None, (10, 1), &[&south]);

        assert_eq!(
            opening_days(&[europe, south, shared, southern], day(2033, 1, 2)),
            [
                day(2032, 8, 1),
                day(2033, 2, 1),
                day(2032, 10, 1),
                day(2033, 10, 1),
            ]
        );
    }

    /// Given two clubs that a package puts in two leagues, one from August and one from November, and
    ///       a cup in June for the two of them
    /// When a career opens in January, whichever league the package lists first
    /// Then the cup is in the season of 2032, with the earlier league
    #[test]
    fn a_club_in_two_leagues_goes_by_the_one_that_began_first() {
        let august = league("ENG", (8, 1), 20);
        let mut november = league("FR", (11, 1), 20);
        november.participant_ids[..2].clone_from_slice(&august.participant_ids[..2]);
        let june = cup(None, (6, 1), &[&august]);

        for leagues in [
            [august.clone(), november.clone()],
            [november.clone(), august.clone()],
        ] {
            let competitions = [leagues.as_slice(), std::slice::from_ref(&june)].concat();
            let days = opening_days(&competitions, day(2033, 1, 2));
            assert_eq!(days[2], day(2032, 6, 1), "{} first", competitions[0].id);
        }
    }

    /// Given a country with a cup and no league, whose clubs play in a league abroad under way
    /// When a career opens in January
    /// Then its cup is of this year's season, for nothing in its own country is being played
    #[test]
    fn a_country_without_a_league_is_not_in_its_clubs_season() {
        let england = league("ENG", (8, 1), 20);
        let welsh = cup(Some("WAL"), (10, 1), &[&england]);

        assert_eq!(
            opening_days(&[england, welsh], day(2033, 1, 2)),
            [day(2032, 8, 1), day(2033, 10, 1)]
        );
    }

    /// Given competitions that open in each month of the year
    /// When a career opens on the date its world was built on or later: in England, in Brazil in
    ///      December, in mid-season, or in a World Cup summer
    /// Then each opens on the day it always did
    #[test]
    fn a_career_that_opens_later_in_the_year_opens_as_it_always_did() {
        let mut competitions: Vec<League> = (1..=12)
            .map(|month| league(&format!("country-{month}"), (month, 1), 24))
            .collect();
        competitions.push(cup(None, (10, 1), &[&competitions[7], &competitions[1]]));

        for opening in [
            day(2033, 7, 1),
            day(2033, 10, 29),
            day(2032, 12, 15),
            day(2034, 6, 1),
        ] {
            let as_always: Vec<Day> = competitions
                .iter()
                .map(|competition| {
                    start_date_at_game_open(
                        opening,
                        competition.season_start_month,
                        competition.season_start_day,
                    )
                    .0
                })
                .collect();

            assert_eq!(
                opening_days(&competitions, opening),
                as_always,
                "{opening:?}"
            );
        }
    }
}
