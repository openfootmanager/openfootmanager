use crate::end_of_season::{
    club_league_tables, followed_club, is_league_complete, is_season_complete, season_has_started,
};
use crate::game::Game;
use domain::date::Day;
use domain::league::League;
use domain::season::{SeasonContext, SeasonPhase, TransferWindowContext, TransferWindowStatus};

const TRANSFER_WINDOW_PRESEASON_DAYS: i64 = 30;
const TRANSFER_WINDOW_POST_START_DAYS: i64 = 30;
/// How far into January the last match of a season can slip and still be over by the new year.
const NEW_YEAR_SLACK_DAYS: i64 = 7;

pub fn refresh_game_context(game: &mut Game) {
    game.season_context = derive_season_context(game);
}

pub fn derive_season_context(game: &Game) -> SeasonContext {
    let Some(league) = crate::end_of_season::user_division(game) else {
        // Home still offers the rollover when there is no league to show.
        return SeasonContext {
            season_complete: is_season_complete(game),
            ..SeasonContext::default()
        };
    };

    let season_start = league_boundary_date(league, Boundary::Start);
    let season_end = league_boundary_date(league, Boundary::End);
    let current_date = game.clock.today();

    let phase = if is_league_complete(league) {
        SeasonPhase::PostSeason
    } else if season_has_started(league) {
        SeasonPhase::InSeason
    } else {
        SeasonPhase::Preseason
    };

    let days_until_season_start = season_start.and_then(|start| {
        let days = start.days_since(current_date);
        (days >= 0).then_some(days)
    });

    let transfer_window = derive_transfer_window_context(current_date, season_start);
    let last_table = last_league_table(game, league);
    let last_league_day = league_boundary_date(last_table, Boundary::End);

    SeasonContext {
        phase,
        season_start: season_start.map(Day::to_iso),
        season_end: season_end.map(Day::to_iso),
        season_loan_end: last_league_day.and_then(Day::next_day).map(Day::to_iso),
        season_over_by_new_year: league_boundary_date(last_table, Boundary::Start)
            .zip(last_league_day)
            .is_some_and(|(first, last)| {
                last.add_days(-NEW_YEAR_SLACK_DAYS).year() <= first.year()
            }),
        days_until_season_start,
        transfer_window,
        season_complete: is_season_complete(game),
    }
}

/// The table of the followed club that ends last, played or still to come. A split season has two,
/// and `league`, the one the screens show, may be the half already over.
fn last_league_table<'a>(game: &'a Game, league: &'a League) -> &'a League {
    followed_club(game)
        .into_iter()
        .flat_map(|club| club_league_tables(&game.competitions, club))
        .fold(league, |latest, table| {
            let ends_on = |league| league_boundary_date(league, Boundary::End);
            if ends_on(table) > ends_on(latest) {
                table
            } else {
                latest
            }
        })
}

#[derive(Copy, Clone)]
enum Boundary {
    Start,
    End,
}

/// The day of a league's first match, played or still to come.
pub(crate) fn league_opens_on(league: &League) -> Option<String> {
    league_boundary_date(league, Boundary::Start).map(Day::to_iso)
}

fn league_boundary_date(league: &League, boundary: Boundary) -> Option<Day> {
    league
        .fixtures
        .iter()
        .filter(|fixture| fixture.counts_for_league_standings())
        .filter_map(|fixture| Day::parse_lenient(&fixture.date))
        .reduce(|left, right| match boundary {
            Boundary::Start => left.min(right),
            Boundary::End => left.max(right),
        })
}

fn derive_transfer_window_context(
    current_date: Day,
    season_start: Option<Day>,
) -> TransferWindowContext {
    let Some(mut window_season_start) = season_start else {
        return TransferWindowContext::default();
    };

    let mut opens_on = transfer_window_opens_on(window_season_start);
    let mut closes_on = transfer_window_closes_on(window_season_start);

    while current_date > closes_on {
        window_season_start = add_year_clamped(window_season_start);
        opens_on = transfer_window_opens_on(window_season_start);
        closes_on = transfer_window_closes_on(window_season_start);
    }

    let (status, days_until_opens, days_remaining) = if current_date < opens_on {
        (
            TransferWindowStatus::Closed,
            Some(opens_on.days_since(current_date)),
            None,
        )
    } else if current_date > closes_on {
        (TransferWindowStatus::Closed, None, None)
    } else {
        let remaining = closes_on.days_since(current_date);
        let status = if remaining == 0 {
            TransferWindowStatus::DeadlineDay
        } else {
            TransferWindowStatus::Open
        };
        (status, None, Some(remaining))
    };

    let mut window = TransferWindowContext {
        status,
        opens_on: Some(opens_on.to_iso()),
        closes_on: Some(closes_on.to_iso()),
        days_until_opens,
        days_remaining,
        deals_register_on: None,
    };
    window.deals_register_on =
        crate::transfers::registration_day(&window, current_date).map(Day::to_iso);
    window
}

fn transfer_window_opens_on(season_start: Day) -> Day {
    season_start.add_days(-TRANSFER_WINDOW_PRESEASON_DAYS)
}

fn transfer_window_closes_on(season_start: Day) -> Day {
    season_start.add_days(TRANSFER_WINDOW_POST_START_DAYS)
}

fn add_year_clamped(date: Day) -> Day {
    date.checked_add_months(12)
        .expect("target year and month should produce a valid date")
}

#[cfg(test)]
mod tests {
    use super::derive_season_context;
    use crate::clock::GameClock;
    use crate::game::Game;
    use domain::date::Day;
    use domain::league::{
        Fixture, FixtureCompetition, FixtureStatus, League, MatchResult, StandingEntry,
    };
    use domain::manager::Manager;
    use domain::season::{SeasonPhase, TransferWindowStatus};
    use domain::team::Team;

    /// The dashboard decides whether to show the end-of-season screen, and it
    /// must agree with `advance_to_next_season`, which refuses to roll over
    /// unless `is_season_complete`. The screen used to be driven from the
    /// *first* competition in the list. An English career whose season ended in
    /// April could wait until October for an old two-leg Argentine Apertura.
    /// The screen never appeared and the player could not continue.
    #[test]
    fn season_complete_reports_the_users_own_season_not_the_first_competition() {
        let mut ours = make_league(vec![
            make_fixture("f1", "2035-08-10", FixtureStatus::Completed, 1),
            make_fixture("f2", "2036-04-10", FixtureStatus::Completed, 2),
        ]);
        ours.id = "eng-d1".to_string();
        ours.participant_ids = vec!["team1".to_string(), "team2".to_string()];

        // A foreign league that sorts first and is still mid-season.
        let mut foreign = make_league(vec![
            make_fixture("g1", "2036-02-10", FixtureStatus::Completed, 1),
            make_fixture("g2", "2036-10-10", FixtureStatus::Scheduled, 2),
        ]);
        foreign.id = "ar-d1-apertura".to_string();
        foreign.country_id = Some("AR".to_string());
        foreign.participant_ids = vec!["team3".to_string(), "team4".to_string()];

        let mut game = make_game((2036, 4, 20), Some(ours.clone()));
        game.manager.hire("team1".to_string());
        ours.country_id = Some("ENG".to_string());
        game.competitions = vec![foreign, ours];

        let context = derive_season_context(&game);

        assert!(
            context.season_complete,
            "the user's own season is over, whatever the first competition is doing"
        );
        assert_eq!(context.phase, SeasonPhase::PostSeason);
    }

    /// Given the user's domestic league in competitions, first fixture 1 August, and a cup
    ///       swapped into the legacy mirror whose only match was completed in January
    /// When season context is derived on 10 July
    /// Then it is preseason from the domestic league, not in-season from the cup the turn loop left
    #[test]
    fn season_context_follows_the_users_league_not_a_cup_left_in_the_mirror() {
        let mut ours = make_league(vec![make_fixture(
            "f1",
            "2026-08-01",
            FixtureStatus::Scheduled,
            1,
        )]);
        ours.id = "eng-d1".to_string();
        ours.participant_ids = vec!["team1".to_string(), "team2".to_string()];

        let mut cup = make_league(vec![make_fixture(
            "cup1",
            "2026-01-15",
            FixtureStatus::Completed,
            1,
        )]);
        cup.id = "cup".to_string();
        cup.kind = domain::league::CompetitionType::Cup;
        cup.participant_ids = vec!["team1".to_string(), "team2".to_string()];

        let mut game = make_game((2026, 7, 10), Some(cup));
        game.manager.hire("team1".to_string());
        game.competitions = vec![ours];

        let context = derive_season_context(&game);

        assert_eq!(context.phase, SeasonPhase::Preseason);
        assert_eq!(context.season_start.as_deref(), Some("2026-08-01"));
    }

    /// Given a league whose last match is on 23 May
    /// When season context is derived
    /// Then a season-long loan ends on the 24th, so the borrower has the player for that match
    #[test]
    fn a_season_long_loan_ends_the_day_after_the_last_league_match() {
        let mut league = make_league(vec![
            make_fixture("f1", "2026-08-01", FixtureStatus::Scheduled, 1),
            make_fixture("f2", "2027-05-23", FixtureStatus::Scheduled, 2),
        ]);
        league.id = "eng-d1".to_string();
        league.participant_ids = vec!["team1".to_string(), "team2".to_string()];
        let mut game = make_game((2026, 7, 10), None);
        game.manager.hire("team1".to_string());
        game.competitions = vec![league];

        let context = derive_season_context(&game);

        assert_eq!(context.season_end.as_deref(), Some("2027-05-23"));
        assert_eq!(context.season_loan_end.as_deref(), Some("2027-05-24"));
    }

    /// Given a split season whose opening half is over and whose closing half, to 6 December, is
    /// only scheduled
    /// When season context is derived
    /// Then a season-long loan ends on the 7th, the day after the closing half
    #[test]
    fn a_season_long_loan_in_a_split_season_runs_to_the_end_of_the_closing_half() {
        let half = |id: &str, date: &str, status: FixtureStatus| {
            let mut league = make_league(vec![make_fixture(id, date, status, 1)]);
            league.id = id.to_string();
            league.participant_ids = vec!["team1".to_string(), "team2".to_string()];
            league
        };
        let mut game = make_game((2026, 6, 15), None);
        game.manager.hire("team1".to_string());
        game.competitions = vec![
            half("apertura", "2026-05-31", FixtureStatus::Completed),
            half("clausura", "2026-12-06", FixtureStatus::Scheduled),
        ];

        let context = derive_season_context(&game);

        assert_eq!(context.season_loan_end.as_deref(), Some("2026-12-07"));
        assert!(context.season_over_by_new_year);
    }

    /// Whether a season from `first_match` to `last_match` counts as over by the new year.
    fn over_by_new_year(first_match: &str, last_match: &str) -> bool {
        let league = make_league(vec![
            make_fixture("first", first_match, FixtureStatus::Scheduled, 1),
            make_fixture("last", last_match, FixtureStatus::Scheduled, 2),
        ]);
        derive_season_context(&make_game((2026, 1, 10), Some(league))).season_over_by_new_year
    }

    /// Given a season from January to October, or one that ends on 31 December
    /// When season context is derived
    /// Then it is over by the new year
    #[test]
    fn a_season_that_ends_in_the_year_it_began_is_over_by_the_new_year() {
        assert!(over_by_new_year("2026-01-28", "2026-10-14"));
        assert!(over_by_new_year("2026-03-21", "2026-12-31"));
    }

    /// Given a season from March whose last match is on 7 January
    /// When season context is derived
    /// Then it is over by the new year: the first week still counts
    #[test]
    fn a_season_that_ends_in_the_first_week_of_january_is_over_by_the_new_year() {
        assert!(over_by_new_year("2026-03-21", "2027-01-07"));
    }

    /// Given a season from March whose last match is on 8 January
    /// When season context is derived
    /// Then it is not over by the new year
    #[test]
    fn a_season_that_ends_after_the_first_week_of_january_is_not_over_by_the_new_year() {
        assert!(!over_by_new_year("2026-03-21", "2027-01-08"));
    }

    /// Given a season from August to May
    /// When season context is derived
    /// Then it is not over by the new year
    #[test]
    fn a_season_from_august_to_may_is_not_over_by_the_new_year() {
        assert!(!over_by_new_year("2026-08-01", "2027-05-23"));
    }

    /// Given a split season whose closing half ended in November, and whose next opening half, from
    ///       February to June, is already drawn
    /// When season context is derived
    /// Then the season is over by the new year: it is the coming half that counts, not the two as one
    #[test]
    fn a_split_season_is_over_by_the_new_year_when_its_coming_half_is() {
        let half = |id: &str, first: &str, last: &str, status: FixtureStatus| {
            let mut league = make_league(vec![
                make_fixture(&format!("{id}-first"), first, status.clone(), 1),
                make_fixture(&format!("{id}-last"), last, status, 2),
            ]);
            league.id = id.to_string();
            league.participant_ids = vec!["team1".to_string(), "team2".to_string()];
            league
        };
        let mut game = make_game((2026, 11, 20), None);
        game.manager.hire("team1".to_string());
        game.competitions = vec![
            half(
                "clausura",
                "2026-07-01",
                "2026-11-04",
                FixtureStatus::Completed,
            ),
            half(
                "apertura",
                "2027-02-01",
                "2027-06-07",
                FixtureStatus::Scheduled,
            ),
        ];

        let context = derive_season_context(&game);

        assert_eq!(context.season_loan_end.as_deref(), Some("2027-06-08"));
        assert!(context.season_over_by_new_year);
    }

    /// Given a manager who has never had a club, and a league sitting in the legacy mirror
    /// When season context is derived
    /// Then it is the default: a never-employed manager follows no division
    #[test]
    fn a_never_employed_manager_has_the_default_season_context() {
        let league = make_league(vec![make_fixture(
            "fx1",
            "2026-08-01",
            FixtureStatus::Scheduled,
            1,
        )]);
        let mut game = make_game((2026, 7, 10), Some(league));
        game.manager = Manager::new(
            "mgr1".to_string(),
            "Alex".to_string(),
            "Manager".to_string(),
            "1980-01-01".to_string(),
            "England".to_string(),
        );

        let context = derive_season_context(&game);

        assert_eq!(context, domain::season::SeasonContext::default());
    }

    fn make_team(id: &str, name: &str) -> Team {
        Team::new(
            id.to_string(),
            name.to_string(),
            name.to_string(),
            "England".to_string(),
            "Test City".to_string(),
            format!("{} Ground", name),
            20_000,
        )
    }

    fn make_fixture(id: &str, date: &str, status: FixtureStatus, matchday: u32) -> Fixture {
        Fixture {
            id: id.to_string(),
            matchday,
            date: date.to_string(),
            home_team_id: "team1".to_string(),
            away_team_id: "team2".to_string(),
            competition: FixtureCompetition::League,
            status: status.clone(),
            result: (status == FixtureStatus::Completed).then_some(MatchResult {
                home_goals: 1,
                away_goals: 0,
                home_scorers: vec![],
                away_scorers: vec![],
                report: None,
                home_penalties: None,
                away_penalties: None,
                expected_points: None,
                unplayed: None,
            }),
            ..Default::default()
        }
    }

    fn make_league(fixtures: Vec<Fixture>) -> League {
        League {
            id: "league1".to_string(),
            name: "Premier Division".to_string(),
            season: 2036,
            fixtures,
            standings: vec![
                StandingEntry::new("team1".to_string()),
                StandingEntry::new("team2".to_string()),
            ],
            ..Default::default()
        }
    }

    fn make_game(current_date: (i32, u32, u32), league: Option<League>) -> Game {
        let clock = GameClock::new(
            Day::from_ymd(current_date.0, current_date.1, current_date.2)
                .unwrap()
                .noon(),
        );
        let mut manager = Manager::new(
            "mgr1".to_string(),
            "Alex".to_string(),
            "Manager".to_string(),
            "1980-01-01".to_string(),
            "England".to_string(),
        );
        manager.hire("team1".to_string());
        let mut game = Game::new(
            clock,
            manager,
            vec![
                make_team("team1", "Alpha FC"),
                make_team("team2", "Beta FC"),
            ],
            vec![],
            vec![],
            vec![],
        );
        game.league = league;
        game
    }

    #[test]
    fn derives_preseason_context_before_first_fixture() {
        let league = League {
            id: "league1".to_string(),
            name: "Premier Division".to_string(),
            season: 2026,
            fixtures: vec![make_fixture(
                "fx1",
                "2026-08-01",
                FixtureStatus::Scheduled,
                1,
            )],
            standings: vec![
                StandingEntry::new("team1".to_string()),
                StandingEntry::new("team2".to_string()),
            ],
            transfer_log: vec![],
            transfer_rumours: vec![],
            ..Default::default()
        };
        let game = make_game((2026, 7, 10), Some(league));

        let context = derive_season_context(&game);

        assert_eq!(context.phase, SeasonPhase::Preseason);
        assert_eq!(context.season_start.as_deref(), Some("2026-08-01"));
        assert_eq!(context.days_until_season_start, Some(22));
        assert_eq!(context.transfer_window.status, TransferWindowStatus::Open);
        assert_eq!(context.transfer_window.days_remaining, Some(52));
    }

    #[test]
    fn derives_deadline_day_window_status() {
        let league = League {
            id: "league1".to_string(),
            name: "Premier Division".to_string(),
            season: 2026,
            fixtures: vec![make_fixture(
                "fx1",
                "2026-08-01",
                FixtureStatus::Scheduled,
                1,
            )],
            standings: vec![
                StandingEntry::new("team1".to_string()),
                StandingEntry::new("team2".to_string()),
            ],
            transfer_log: vec![],
            transfer_rumours: vec![],
            ..Default::default()
        };
        let game = make_game((2026, 8, 31), Some(league));

        let context = derive_season_context(&game);

        assert_eq!(
            context.transfer_window.status,
            TransferWindowStatus::DeadlineDay
        );
        assert_eq!(context.transfer_window.days_remaining, Some(0));
    }

    #[test]
    fn derives_next_window_after_current_window_has_closed() {
        let league = League {
            id: "league1".to_string(),
            name: "Premier Division".to_string(),
            season: 2026,
            fixtures: vec![make_fixture(
                "fx1",
                "2026-08-01",
                FixtureStatus::Completed,
                1,
            )],
            standings: vec![
                StandingEntry::new("team1".to_string()),
                StandingEntry::new("team2".to_string()),
            ],
            transfer_log: vec![],
            transfer_rumours: vec![],
            ..Default::default()
        };
        let game = make_game((2026, 9, 15), Some(league));

        let context = derive_season_context(&game);

        assert_eq!(context.transfer_window.status, TransferWindowStatus::Closed);
        assert_eq!(
            context.transfer_window.opens_on.as_deref(),
            Some("2027-07-02")
        );
        assert_eq!(
            context.transfer_window.closes_on.as_deref(),
            Some("2027-08-31")
        );
        assert_eq!(context.transfer_window.days_until_opens, Some(290));
        assert_eq!(context.transfer_window.days_remaining, None);
    }

    /// The day a deal agreed on `today` is registered, in a league that opens on 1 August 2026:
    /// its window runs from 2 July to 31 August.
    fn deals_register_on(today: (i32, u32, u32)) -> Option<String> {
        let opener = make_fixture("fx1", "2026-08-01", FixtureStatus::Scheduled, 1);
        let game = make_game(today, Some(make_league(vec![opener])));
        derive_season_context(&game)
            .transfer_window
            .deals_register_on
    }

    /// Given a transfer window that is shut and opens on 2 July
    /// When season context is derived the day before
    /// Then a deal agreed that day is registered on 2 July.
    #[test]
    fn a_deal_made_with_the_window_shut_is_registered_the_day_it_opens() {
        assert_eq!(
            deals_register_on((2026, 7, 1)).as_deref(),
            Some("2026-07-02")
        );
    }

    /// Given an open transfer window
    /// When season context is derived
    /// Then a deal agreed that day is registered the same day.
    #[test]
    fn a_deal_made_with_the_window_open_is_registered_the_same_day() {
        assert_eq!(
            deals_register_on((2026, 7, 10)).as_deref(),
            Some("2026-07-10")
        );
    }

    /// Given the last day of a transfer window
    /// When season context is derived
    /// Then a deal agreed that day is still registered the same day.
    #[test]
    fn a_deal_made_on_deadline_day_is_registered_the_same_day() {
        assert_eq!(
            deals_register_on((2026, 8, 31)).as_deref(),
            Some("2026-08-31")
        );
    }

    #[test]
    fn derives_in_season_context_after_matches_begin() {
        let mut alpha = StandingEntry::new("team1".to_string());
        alpha.record_result(2, 1);
        let mut beta = StandingEntry::new("team2".to_string());
        beta.record_result(1, 2);
        let league = League {
            id: "league1".to_string(),
            name: "Premier Division".to_string(),
            season: 2026,
            fixtures: vec![make_fixture(
                "fx1",
                "2026-08-01",
                FixtureStatus::Completed,
                1,
            )],
            standings: vec![alpha, beta],
            transfer_log: vec![],
            transfer_rumours: vec![],
            ..Default::default()
        };
        let game = make_game((2026, 8, 5), Some(league));

        let context = derive_season_context(&game);

        assert_eq!(context.phase, SeasonPhase::InSeason);
        assert_eq!(context.days_until_season_start, None);
        assert_eq!(context.transfer_window.status, TransferWindowStatus::Open);
    }

    #[test]
    fn derives_postseason_context_once_league_is_complete() {
        let mut alpha = StandingEntry::new("team1".to_string());
        alpha.record_result(2, 1);
        let mut beta = StandingEntry::new("team2".to_string());
        beta.record_result(1, 2);
        let league = League {
            id: "league1".to_string(),
            name: "Premier Division".to_string(),
            season: 2026,
            fixtures: vec![
                make_fixture("fx1", "2026-08-01", FixtureStatus::Completed, 1),
                make_fixture("fx2", "2026-08-08", FixtureStatus::Completed, 2),
            ],
            standings: vec![alpha, beta],
            transfer_log: vec![],
            transfer_rumours: vec![],
            ..Default::default()
        };
        let game = make_game((2026, 8, 9), Some(league));

        let context = derive_season_context(&game);

        assert_eq!(context.phase, SeasonPhase::PostSeason);
        assert_eq!(context.season_end.as_deref(), Some("2026-08-08"));
    }
}

#[cfg(test)]
mod date_tests {
    use super::derive_season_context;
    use crate::schedule::generate_league;
    use crate::test_support::game_with_user_at_user;

    /// Given a league that opened on leap day, when its next transfer window is
    /// shown, then the next opener is clamped without moving this season's bounds.
    #[test]
    fn the_next_window_counts_thirty_days_either_side_of_the_clamped_opener() {
        let mut game = game_with_user_at_user(vec![], vec![]);
        game.clock.current_date = "2025-01-01T00:00:00Z".parse().unwrap();
        game.league = Some(generate_league(
            "League",
            2024,
            &["user".into(), "away".into()],
            "2024-02-29T00:00:00Z".parse().unwrap(),
        ));
        let context = derive_season_context(&game);
        assert_eq!(context.season_start.as_deref(), Some("2024-02-29"));
        assert_eq!(context.season_end.as_deref(), Some("2024-03-07"));
        assert_eq!(
            context.transfer_window.opens_on.as_deref(),
            Some("2025-01-29")
        );
        assert_eq!(
            context.transfer_window.closes_on.as_deref(),
            Some("2025-03-30")
        );
    }
}
