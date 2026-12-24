//! National fixtures share nations and called-up players; club calendars reserve their dates too.

mod tournaments;
pub(crate) use tournaments::{
    published_tournament_fixtures, settle_drawn_tournaments, settle_for_replay,
    settle_retained_calendar, settle_tournaments,
};

use super::INTERNATIONAL_FRIENDLY_COMPETITION_ID;
use crate::{
    calendar_booking::{MIN_GAP_DAYS, too_close},
    game::Game,
    knockout_dates::knockout_round_date,
};
use chrono::NaiveDate;
use domain::{
    league::{
        CompetitionType, Fixture, FixtureCompetition, FixtureStatus, Postponement, RescheduleReason,
    },
    national_team::NationalTeam,
};
use rand::Rng;
use std::collections::{BTreeMap, BTreeSet, HashMap};

#[cfg(test)]
std::thread_local! {
    static BOOKINGS_BUILT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static BOOKED_DATES: std::cell::RefCell<BTreeSet<NaiveDate>> = const { std::cell::RefCell::new(BTreeSet::new()) };
}

/// The dates each nation and each called-up player is already playing. A calendar is settled
/// several times a day with hundreds of matches on it, so this borrows every id from the game and
/// finds a squad by its nation's id. The maps are only looked things up in, never walked.
struct Bookings<'a> {
    squads: HashMap<&'a str, Vec<&'a str>>,
    nations: HashMap<&'a str, BTreeSet<NaiveDate>>,
    players: HashMap<&'a str, BTreeSet<NaiveDate>>,
}

impl<'a> Bookings<'a> {
    fn new(teams: &'a [NationalTeam]) -> Self {
        #[cfg(test)]
        BOOKINGS_BUILT.with(|count| count.set(count.get() + 1));
        let mut squads: HashMap<&str, Vec<&str>> = HashMap::new();
        for team in teams {
            squads
                .entry(&team.id)
                .or_default()
                .extend(team.squad_player_ids.iter().map(String::as_str));
        }
        Self {
            squads,
            nations: HashMap::new(),
            players: HashMap::new(),
        }
    }

    fn book(&mut self, home: &'a str, away: &'a str, date: NaiveDate) {
        self.book_days(home, &[date]);
        self.book_days(away, &[date]);
    }

    /// Books a nation and everyone it has called up on each of `days`.
    fn book_days(&mut self, nation: &'a str, days: &[NaiveDate]) {
        #[cfg(test)]
        BOOKED_DATES.with(|dates| dates.borrow_mut().extend(days));
        self.nations.entry(nation).or_default().extend(days);
        for &player in self.squads.get(nation).into_iter().flatten() {
            self.players.entry(player).or_default().extend(days);
        }
    }

    fn book_player(&mut self, player_id: &'a str, date: NaiveDate) {
        #[cfg(test)]
        BOOKED_DATES.with(|dates| {
            dates.borrow_mut().insert(date);
        });
        self.players.entry(player_id).or_default().insert(date);
    }

    fn blocked(&self, home: &str, away: &str) -> BTreeSet<NaiveDate> {
        let mut blocked = BTreeSet::new();
        for nation in [home, away] {
            blocked.extend(self.nations.get(nation).into_iter().flatten());
            for player in self.squads.get(nation).into_iter().flatten() {
                blocked.extend(self.players.get(player).into_iter().flatten());
            }
        }
        blocked
    }

    fn is_free(&self, nation: &str, date: NaiveDate) -> bool {
        !self
            .blocked(nation, nation)
            .iter()
            .any(|other| too_close(date, *other))
    }
}

fn share_players(home: &NationalTeam, away: &NationalTeam) -> bool {
    home.squad_player_ids
        .iter()
        .any(|id| away.squad_player_ids.contains(id))
}

pub(super) fn draw_friendlies(
    teams: &[NationalTeam],
    window_dates: &[String],
    rng: &mut impl Rng,
) -> Vec<(usize, Fixture)> {
    let mut bookings = Bookings::new(teams);
    for fixture in teams.iter().flat_map(|team| &team.fixtures) {
        if let Ok(date) = NaiveDate::parse_from_str(&fixture.date, "%Y-%m-%d") {
            bookings.book(&fixture.home_team_id, &fixture.away_team_id, date);
        }
        // A postponed match still fills its original window; it must never be drawn twice.
        if let Some(original) = fixture
            .postponement
            .as_ref()
            .and_then(|p| NaiveDate::parse_from_str(&p.original_date, "%Y-%m-%d").ok())
        {
            bookings.book(&fixture.home_team_id, &fixture.away_team_id, original);
        }
    }
    let mut drawn = Vec::new();
    for (window, date_text) in window_dates.iter().enumerate() {
        let Ok(date) = NaiveDate::parse_from_str(date_text, "%Y-%m-%d") else {
            continue;
        };
        let mut eligible: Vec<_> = teams
            .iter()
            .enumerate()
            .filter(|(_, team)| {
                !team.squad_player_ids.is_empty() && bookings.is_free(&team.id, date)
            })
            .map(|(index, _)| index)
            .collect();
        eligible.sort_by(|a, b| teams[*a].id.cmp(&teams[*b].id));
        super::shuffle(&mut eligible, rng);
        while let Some(home_index) = eligible.pop() {
            let home = &teams[home_index];
            if !bookings.is_free(&home.id, date) {
                continue;
            }
            let Some(opponent) = eligible.iter().position(|index| {
                bookings.is_free(&teams[*index].id, date) && !share_players(home, &teams[*index])
            }) else {
                continue;
            };
            let away = &teams[eligible.remove(opponent)];
            drawn.push((
                home_index,
                Fixture {
                    id: format!("ntf-{date_text}-{}-{}", home.id, away.id),
                    competition_id: INTERNATIONAL_FRIENDLY_COMPETITION_ID.into(),
                    matchday: window as u32 + 1,
                    date: date_text.clone(),
                    home_team_id: home.id.clone(),
                    away_team_id: away.id.clone(),
                    competition: FixtureCompetition::InternationalNation,
                    ..Default::default()
                },
            ));
            bookings.book(&home.id, &away.id, date);
        }
    }
    drawn
}

fn tournament_bookings(game: &Game, first_day: NaiveDate) -> Bookings<'_> {
    let horizon = first_day
        .checked_sub_days(chrono::Days::new(MIN_GAP_DAYS as u64))
        .unwrap_or(first_day);
    let mut bookings = immutable_bookings(game, first_day);
    for competition in game
        .competitions
        .iter()
        .filter(|c| c.kind == CompetitionType::InternationalNation)
    {
        for fixture in competition
            .fixtures
            .iter()
            .filter(|f| f.status == FixtureStatus::Scheduled)
        {
            if let Ok(date) = NaiveDate::parse_from_str(&fixture.date, "%Y-%m-%d")
                && date >= horizon
            {
                bookings.book(&fixture.home_team_id, &fixture.away_team_id, date);
            }
        }
        // Reserve the finals' undrawn rounds too; a friendly must not claim their future dates.
        if let Some((first, last)) = crate::world_cup::finals_period(competition) {
            let first = first.max(horizon);
            let days: Vec<NaiveDate> = (0..=(last - first).num_days())
                .map(|offset| first + chrono::Duration::days(offset))
                .collect();
            for nation in &competition.participant_ids {
                bookings.book_days(nation, &days);
            }
        }
    }
    bookings
}

fn immutable_bookings(game: &Game, first_day: NaiveDate) -> Bookings<'_> {
    let horizon = first_day
        .checked_sub_days(chrono::Days::new(MIN_GAP_DAYS as u64))
        .unwrap_or(first_day);
    let mut bookings = Bookings::new(&game.national_teams);
    for fixture in game
        .competitions
        .iter()
        .filter(|c| c.kind == CompetitionType::InternationalNation)
        .flat_map(|c| &c.fixtures)
        .chain(game.national_teams.iter().flat_map(|n| &n.fixtures))
        .filter(|f| f.status != FixtureStatus::Scheduled)
    {
        if let Ok(date) = NaiveDate::parse_from_str(&fixture.date, "%Y-%m-%d")
            && date >= horizon
        {
            bookings.book(&fixture.home_team_id, &fixture.away_team_id, date);
        }
    }
    book_immutable_club_appearances(game, first_day, &mut bookings);
    bookings
}

/// Club fixtures are immutable once started. Without full XI snapshots here, reserve the
/// called-up clubmates conservatively, including clubs from recent recorded moves. Unplayed
/// club fixtures still yield to international duty.
fn book_immutable_club_appearances<'a>(
    game: &'a Game,
    first_day: NaiveDate,
    bookings: &mut Bookings<'a>,
) {
    let horizon = first_day
        .checked_sub_days(chrono::Days::new(MIN_GAP_DAYS as u64))
        .unwrap_or(first_day);
    let since = horizon.to_string();
    let through = first_day
        .max(game.clock.current_date.date_naive())
        .to_string();
    let called_up: BTreeSet<_> = game
        .national_teams
        .iter()
        .flat_map(|nation| nation.squad_player_ids.iter().map(String::as_str))
        .collect();
    let mut players_by_club: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for player in game
        .players
        .iter()
        .filter(|player| called_up.contains(player.id.as_str()))
    {
        let clubs: BTreeSet<_> = player
            .team_id
            .as_deref()
            .into_iter()
            .chain(
                player
                    .movement_history
                    .iter()
                    .filter(|movement| {
                        movement.date.as_str() >= since.as_str()
                            && movement.date.as_str() <= through.as_str()
                    })
                    .flat_map(|movement| {
                        [
                            movement.from_team_id.as_deref(),
                            movement.to_team_id.as_deref(),
                        ]
                        .into_iter()
                        .flatten()
                    }),
            )
            .collect();
        for club in clubs {
            players_by_club.entry(club).or_default().push(&player.id);
        }
    }
    for fixture in game
        .competitions
        .iter()
        .filter(|competition| competition.kind != CompetitionType::InternationalNation)
        .flat_map(|competition| &competition.fixtures)
        .filter(|fixture| fixture.status != FixtureStatus::Scheduled)
    {
        let Ok(date) = NaiveDate::parse_from_str(&fixture.date, "%Y-%m-%d") else {
            continue;
        };
        if date < horizon {
            continue;
        }
        for club in [&fixture.home_team_id, &fixture.away_team_id] {
            for player in players_by_club.get(club.as_str()).into_iter().flatten() {
                bookings.book_player(player, date);
            }
        }
    }
}

/// A friendly gives way to a tournament or an earlier published friendly, retaining its identity.
/// Planning is read-only; applying it afterwards avoids invalidating the bookings while settling.
pub(crate) fn settle_friendlies(game: &mut Game, first_day: NaiveDate) -> usize {
    let moves = friendly_moves(game, first_day);
    let moved = moves.len();
    for (team_index, fixture_index, date) in moves {
        let fixture = &mut game.national_teams[team_index].fixtures[fixture_index];
        if fixture.postponement.is_none() {
            fixture.postponement = Some(Postponement {
                original_date: fixture.date.clone(),
                reason: RescheduleReason::InternationalWindow,
            });
        }
        fixture.date = date.to_string();
    }
    moved
}

fn friendly_moves(game: &Game, first_day: NaiveDate) -> Vec<(usize, usize, NaiveDate)> {
    let mut scheduled: Vec<_> = game
        .national_teams
        .iter()
        .enumerate()
        .flat_map(|(team_index, nation)| {
            nation
                .fixtures
                .iter()
                .enumerate()
                .filter(|(_, fixture)| fixture.status == FixtureStatus::Scheduled)
                .map(move |(fixture_index, fixture)| (team_index, fixture_index, fixture))
        })
        .collect();
    if scheduled.is_empty() {
        return Vec::new();
    }
    let mut bookings = tournament_bookings(game, first_day);
    scheduled.sort_by_key(|(_, _, fixture)| (&fixture.date, &fixture.id));
    let mut moves = Vec::new();
    for (team_index, fixture_index, fixture) in scheduled {
        let Ok(original) = NaiveDate::parse_from_str(&fixture.date, "%Y-%m-%d") else {
            continue;
        };
        let blocked = bookings.blocked(&fixture.home_team_id, &fixture.away_team_id);
        let Some(date) =
            knockout_round_date(original.max(first_day), None, 0, &BTreeSet::new(), &blocked)
        else {
            log::error!(
                "national friendly {} has no legal date inside the calendar search",
                fixture.id
            );
            continue;
        };
        bookings.book(&fixture.home_team_id, &fixture.away_team_id, date);
        if date != original {
            moves.push((team_index, fixture_index, date));
        }
    }
    moves
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::GameClock;
    use chrono::{TimeZone, Utc};
    use domain::league::{CompetitionScope, League, MatchResult};
    use domain::manager::Manager;

    fn day(day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2031, 6, day).unwrap()
    }

    fn fixture(id: &str, date: &str, status: FixtureStatus) -> Fixture {
        let result = (status == FixtureStatus::Completed).then(MatchResult::default);
        Fixture {
            id: id.into(),
            date: date.into(),
            home_team_id: "nt-a".into(),
            away_team_id: "nt-b".into(),
            competition_id: INTERNATIONAL_FRIENDLY_COMPETITION_ID.into(),
            competition: FixtureCompetition::InternationalNation,
            status,
            result,
            ..Default::default()
        }
    }

    fn game() -> Game {
        let clock = GameClock::new(Utc.with_ymd_and_hms(2031, 6, 10, 12, 0, 0).unwrap());
        let manager = Manager::new(
            "manager".into(),
            "A".into(),
            "B".into(),
            "1980-01-01".into(),
            "ENG".into(),
        );
        let mut game = Game::new(clock, manager, vec![], vec![], vec![], vec![]);
        for id in ["nt-a", "nt-b"] {
            let mut nation = NationalTeam::new(id.into(), id.into(), id.into(), None);
            nation.squad_player_ids.push(format!("player-{id}"));
            game.national_teams.push(nation);
        }
        game.national_teams[0].fixtures.push(fixture(
            "historical",
            "2020-01-01",
            FixtureStatus::Completed,
        ));
        game
    }

    fn nation(id: &str, squad: &[&str]) -> NationalTeam {
        let mut nation = NationalTeam::new(id.into(), id.into(), id.into(), None);
        nation.squad_player_ids = squad.iter().map(|player| player.to_string()).collect();
        nation
    }

    /// Given two nations playing on the 5th, one of whose players a third nation has called up too
    /// When the dates the third cannot play on are asked for
    /// Then the 5th is one of them, though that nation itself has no match
    #[test]
    fn a_player_who_is_playing_blocks_every_nation_that_called_him_up() {
        let teams = [
            nation("a", &["shared"]),
            nation("b", &["b-1"]),
            nation("c", &["shared"]),
            nation("d", &["d-1"]),
        ];
        let mut bookings = Bookings::new(&teams);

        bookings.book("a", "b", day(5));

        assert_eq!(bookings.blocked("c", "d"), BTreeSet::from([day(5)]));
        assert_eq!(bookings.blocked("d", "d"), BTreeSet::new());
    }

    /// Given two nations that have called nobody up, playing on the 5th
    /// When each is asked about in turn, at home and away
    /// Then both are blocked that day, whichever side they are on
    #[test]
    fn a_nation_is_blocked_by_its_own_match_at_home_and_away() {
        let teams = ["a", "b", "c"].map(|id| nation(id, &[]));
        let mut bookings = Bookings::new(&teams);

        bookings.book("a", "b", day(5));

        for (home, away) in [("a", "c"), ("c", "a"), ("b", "c"), ("c", "b")] {
            assert_eq!(
                bookings.blocked(home, away),
                BTreeSet::from([day(5)]),
                "{home} v {away}"
            );
        }
    }

    /// Given two entries for one nation, each with its own player
    /// When the nation plays on the 5th
    /// Then the players of both entries are booked
    #[test]
    fn a_nation_listed_twice_books_both_squads() {
        let teams = [
            nation("a", &["first"]),
            nation("a", &["second"]),
            nation("c", &["first"]),
            nation("d", &["second"]),
        ];
        let mut bookings = Bookings::new(&teams);

        bookings.book("a", "elsewhere", day(5));

        assert_eq!(bookings.blocked("c", "c"), BTreeSet::from([day(5)]));
        assert_eq!(bookings.blocked("d", "d"), BTreeSet::from([day(5)]));
    }

    /// Given a World Cup whose drawn matches are on the 12th and the 15th, and a nation taking part
    ///      with no match drawn yet
    /// When a friendly for that nation is looked for
    /// Then every day from the 12th to the 15th is taken, and none after
    #[test]
    fn a_nation_at_the_finals_is_booked_on_every_day_of_them() {
        let mut game = game();
        game.national_teams.push(nation("waiting", &["reserve"]));
        let mut finals = League::new("finals".into(), "Finals".into(), 2031, &[]);
        finals.kind = CompetitionType::InternationalNation;
        finals.scope = CompetitionScope::International;
        finals.participant_ids = ["nt-a", "nt-b", "waiting"].map(String::from).into();
        finals.fixtures = vec![
            fixture("opening", "2031-06-12", FixtureStatus::Scheduled),
            fixture("closing", "2031-06-15", FixtureStatus::Scheduled),
        ];
        assert_eq!(
            crate::world_cup::finals_period(&finals),
            Some((day(12), day(15)))
        );
        game.competitions.push(finals);

        let bookings = tournament_bookings(&game, day(11));

        let finals_days = BTreeSet::from([12, 13, 14, 15].map(day));
        assert_eq!(bookings.blocked("waiting", "waiting"), finals_days);
    }

    /// Given retained historical friendlies and no Scheduled friendly,
    /// When a live match day finishes, then no national booking map is constructed.
    #[test]
    fn a_day_without_scheduled_friendlies_builds_no_bookings() {
        let mut game = game();
        BOOKINGS_BUILT.with(|count| count.set(0));
        drop(Bookings::new(&game.national_teams));
        assert_eq!(
            BOOKINGS_BUILT.with(|count| count.get()),
            1,
            "the counter observes a real booking construction"
        );
        BOOKINGS_BUILT.with(|count| count.set(0));
        crate::turn::finish_live_match_day(&mut game);
        assert_eq!(
            BOOKINGS_BUILT.with(|count| count.get()),
            0,
            "no Scheduled friendly needs bookings"
        );
        assert_eq!(game.national_teams[0].fixtures.len(), 1);
    }

    /// Given an upcoming friendly and historical national fixtures before and at the rest horizon,
    /// When it is settled, then only horizon-or-newer dates are booked and all history is retained.
    #[test]
    fn settlement_books_only_history_that_can_still_affect_rest() {
        let mut game = game();
        game.national_teams[0].fixtures.extend([
            fixture("horizon", "2031-06-08", FixtureStatus::Completed),
            fixture("recent", "2031-06-10", FixtureStatus::Completed),
            fixture("future", "2031-06-20", FixtureStatus::Scheduled),
        ]);
        let mut cup = League::new("continental".into(), "Continental".into(), 2019, &[]);
        cup.kind = CompetitionType::InternationalNation;
        cup.scope = CompetitionScope::Continental;
        cup.fixtures.push(fixture(
            "old-tournament",
            "2019-06-01",
            FixtureStatus::Completed,
        ));
        game.competitions.push(cup);
        BOOKED_DATES.with(|dates| dates.borrow_mut().clear());
        settle_friendlies(&mut game, day(11));
        let dates = BOOKED_DATES.with(|dates| dates.borrow().clone());
        assert!(dates.contains(&day(8)), "the horizon boundary is retained");
        assert!(
            dates.contains(&day(10)),
            "recent history still reserves rest"
        );
        assert!(
            dates.contains(&day(20)),
            "the upcoming friendly is actually settled"
        );
        assert!(
            !dates.contains(&NaiveDate::from_ymd_opt(2020, 1, 1).unwrap()),
            "old friendly history must not build bookings"
        );
        assert!(
            !dates.contains(&NaiveDate::from_ymd_opt(2019, 6, 1).unwrap()),
            "old tournament history must not build bookings"
        );
        assert_eq!(game.national_teams[0].fixtures.len(), 4);
        assert_eq!(game.competitions[0].fixtures.len(), 1);
    }
}
