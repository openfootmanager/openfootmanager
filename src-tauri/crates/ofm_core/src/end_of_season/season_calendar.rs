use crate::clock::GameClock;
use domain::date::{Day, Moment};
use domain::league::League;

/// The break every competition keeps between two editions, in days.
pub(crate) const BREAK_DAYS: i64 = 28;

/// The edition a completed competition renews into.
pub(crate) struct NextEdition {
    pub season: u32,
    pub start: Moment,
}

/// A completed calendar edition advances once, regardless of how late the
/// user's rollover runs. Delayed fixtures must not redefine its season label.
pub(crate) fn next_edition(
    competition: &League,
    clock: &GameClock,
    earliest_start: Moment,
) -> NextEdition {
    let mut next_season = competition.season.saturating_add(1);
    // Older saves numbered seasons from the career's start instead of using
    // calendar years. Preserve their existing normalization, without treating
    // a delayed calendar edition as a legacy counter based on its fixture dates.
    let career_seasons =
        (clock.today().year() - Moment::from(clock.start_date).day().year()).max(0) as u32 + 1;
    if competition.season <= career_seasons {
        let calendar_start = crate::generator::next_season_start(
            earliest_start,
            competition.season_start_month,
            competition.season_start_day,
        );
        next_season = next_season.max(calendar_start.day().year().max(0) as u32);
    }
    let year_start = i32::try_from(next_season)
        .ok()
        .and_then(|year| Day::from_ymd(year, 1, 1))
        .map(Day::midnight)
        .unwrap_or(earliest_start);
    let configured_start = crate::generator::next_season_start(
        year_start,
        competition.season_start_month,
        competition.season_start_day,
    );
    // Keep the shared four-week break; never create an edition in the past.
    NextEdition {
        season: next_season,
        start: configured_start.max(earliest_start),
    }
}

/// The day the next edition of `competition` opens when it is renewed on `finished_on`, the day of
/// its country's last match.
pub fn next_edition_opens_on(competition: &League, clock: &GameClock, finished_on: Day) -> Day {
    let after_the_break = finished_on.add_days(BREAK_DAYS).midnight();
    next_edition(competition, clock, after_the_break)
        .start
        .day()
}

#[cfg(test)]
mod tests {
    use crate::clock::GameClock;
    use crate::end_of_season::advance_to_next_season;
    use crate::game::Game;
    use domain::date::Day;
    use domain::league::{
        CompetitionScope, CompetitionType, FixtureCompetition, FixtureStatus, League, MatchResult,
    };
    use domain::manager::Manager;
    use domain::player::{Player, PlayerAttributes, Position};
    use domain::team::Team;

    fn at(year: i32, month: u32, day: u32) -> Day {
        Day::from_ymd(year, month, day).unwrap()
    }

    fn division(id: &str, country: &str, start: Day, count: usize) -> League {
        let ids: Vec<_> = (0..count).map(|i| format!("{id}-{i}")).collect();
        let mut league =
            crate::schedule::generate_league(id, start.year() as u32, &ids, start.midnight());
        league.id = id.into();
        league.country_id = Some(country.into());
        league.region_id = Some(
            if country == "AR" {
                "south-america"
            } else {
                "europe"
            }
            .into(),
        );
        league.scope = CompetitionScope::Domestic;
        league.season_start_month = start.month() as u8;
        league.season_start_day = start.day() as u8;
        for fixture in &mut league.fixtures {
            fixture.competition_id = id.into();
        }
        complete(&mut league);
        league
    }

    fn complete(league: &mut League) {
        for fixture in &mut league.fixtures {
            fixture.status = FixtureStatus::Completed;
            fixture.result = Some(MatchResult {
                home_goals: 1,
                away_goals: 0,
                ..Default::default()
            });
        }
    }

    fn add(game: &mut Game, league: League) {
        for id in &league.participant_ids {
            if !game.teams.iter().any(|team| &team.id == id) {
                let mut team = Team::new(
                    id.clone(),
                    id.clone(),
                    "TST".into(),
                    "England".into(),
                    "City".into(),
                    "Ground".into(),
                    1000,
                );
                team.football_nation = league.country_id.clone().unwrap_or_default();
                game.teams.push(team);
            }
        }
        game.competitions.push(league);
    }

    fn game(now: Day, user_start: Day, country: &str) -> Game {
        let mut manager = Manager::new(
            "manager".into(),
            "First".into(),
            "Last".into(),
            "1980-01-01".into(),
            country.into(),
        );
        manager.hire("user-0".into());
        manager.satisfaction = 80;
        let mut game = Game::new(
            GameClock::new(now.midnight().into()),
            manager,
            vec![],
            vec![],
            vec![],
            vec![],
        );
        add(&mut game, division("user", country, user_start, 2));
        game.sync_legacy_league();
        game
    }

    fn english_game(now: Day) -> Game {
        game(now, at(now.year() - 1, 8, 1), "ENG")
    }

    fn find<'a>(game: &'a Game, id: &str) -> &'a League {
        game.competitions.iter().find(|c| c.id == id).unwrap()
    }

    fn assert_renewed(game: &Game, id: &str, season: u32, start: Day) {
        let league = find(game, id);
        assert_eq!(league.season, season, "{id} advances one edition");
        let fixtures: Vec<_> = league
            .fixtures
            .iter()
            .filter(|f| f.competition != FixtureCompetition::Friendly)
            .collect();
        assert!(!fixtures.is_empty());
        assert!(fixtures.iter().all(|f| f.status == FixtureStatus::Scheduled
            && f.result.is_none()
            && f.date >= game.clock.today().to_iso()));
        assert_eq!(
            fixtures.iter().map(|f| &f.date).min().unwrap(),
            &start.to_iso()
        );
        assert!(league.standings.iter().all(|row| row.played == 0));
    }

    /// Given an April rollover in a World Cup year, when the finals are staged, then their
    /// first match waits until the World Cup summer rather than occupying the club season.
    #[test]
    fn an_april_rollover_does_not_start_the_world_cup_before_june() {
        let mut game = english_game(at(2034, 4, 18));
        advance_to_next_season(&mut game).unwrap();
        let cup = game
            .competitions
            .iter()
            .find(|c| crate::world_cup::is_world_cup_competition(c))
            .expect("the finals are staged");
        let first = cup
            .fixtures
            .iter()
            .map(|f| f.date.as_str())
            .min()
            .expect("the finals have matches");
        assert!(
            first >= "2034-06-01",
            "World Cup started before summer: {first}"
        );
    }

    /// Given a foreign league that finished long before the user's late rollover, when the user advances, then it renews by exactly one edition with its participants and authored opener kept.
    #[test]
    fn overdue_foreign_league_advances_one_edition() {
        let now = at(2034, 4, 18);
        let mut game = english_game(now);
        let division = division("ar-d1-apertura", "AR", at(2033, 2, 1), 2);
        let participants = division.participant_ids.clone();
        add(&mut game, division);
        advance_to_next_season(&mut game).unwrap();
        assert_renewed(&game, "ar-d1-apertura", 2034, now.add_days(28));
        let renewed = find(&game, "ar-d1-apertura");
        assert_eq!(renewed.participant_ids, participants);
        assert_eq!(
            (renewed.season_start_month, renewed.season_start_day),
            (2, 1)
        );
    }

    /// Given a finished foreign knockout cup, when the user's rollover runs late, then the cup renews by one edition with a fresh single bracket.
    #[test]
    fn overdue_foreign_knockout_advances_one_edition() {
        let now = at(2034, 4, 18);
        let mut game = english_game(now);
        let mut cup = division("ar-cup", "AR", at(2033, 2, 1), 2);
        cup.kind = CompetitionType::Cup;
        cup.rules.format = domain::league::CompetitionFormat::Knockout;
        crate::schedule::regenerate_knockout_for_season(&mut cup, 2033, at(2033, 2, 1).midnight());
        complete(&mut cup);
        add(&mut game, cup);
        advance_to_next_season(&mut game).unwrap();
        assert_renewed(&game, "ar-cup", 2034, now.add_days(28));
        assert_eq!(find(&game, "ar-cup").knockout_rounds.len(), 1);
    }

    /// Given a finished foreign group-and-knockout cup, when the user's rollover runs late, then it renews by one edition with every group table reset.
    #[test]
    fn overdue_group_knockout_advances_one_edition() {
        let now = at(2034, 4, 18);
        let mut game = english_game(now);
        let mut cup = division("groups", "AR", at(2033, 2, 1), 4);
        cup.kind = CompetitionType::Cup;
        cup.rules.format = domain::league::CompetitionFormat::GroupAndKnockout;
        crate::group_stage::regenerate_for_season(&mut cup, 2033, at(2033, 2, 1));
        complete(&mut cup);
        add(&mut game, cup);
        advance_to_next_season(&mut game).unwrap();
        assert_renewed(&game, "groups", 2034, now.add_days(28));
        assert!(
            find(&game, "groups")
                .groups
                .iter()
                .flat_map(|group| &group.standings)
                .all(|row| row.played == 0)
        );
    }

    /// Given a foreign league renewed on time once, when later rollovers run late, then it advances one edition each time and never skips a year.
    #[test]
    fn foreign_renewal_keeps_advancing_after_an_on_time_rollover() {
        let mut game = english_game(at(2035, 1, 1));
        add(
            &mut game,
            division("ar-d1-apertura", "AR", at(2034, 2, 1), 2),
        );
        for (now, expected) in [
            (at(2035, 1, 1), 2035),
            (at(2036, 4, 18), 2036),
            (at(2037, 4, 18), 2037),
        ] {
            game.clock.current_date = now.midnight().into();
            for competition in &mut game.competitions {
                complete(competition);
            }
            advance_to_next_season(&mut game).unwrap();
            let start = at(expected as i32, 2, 1).max(now.add_days(28));
            assert_renewed(&game, "ar-d1-apertura", expected, start);
        }
    }

    /// Given a southern-hemisphere manager and an overdue European league, when the manager advances, then the European league renews by one edition regardless of the manager's calendar.
    #[test]
    fn southern_manager_renews_overdue_european_edition() {
        let now = at(2033, 11, 17);
        let mut game = game(now, at(2033, 2, 1), "AR");
        add(&mut game, division("eng-d1", "ENG", at(2032, 8, 1), 2));
        advance_to_next_season(&mut game).unwrap();
        assert_renewed(&game, "eng-d1", 2033, now.add_days(28));
    }

    /// Given a user league whose next opener is still in the future, when the user advances, then it renews on its authored opener, not the four-week anchor.
    #[test]
    fn future_opener_keeps_its_authored_calendar() {
        let mut game = english_game(at(2034, 4, 18));
        advance_to_next_season(&mut game).unwrap();
        assert_renewed(&game, "user", 2034, at(2034, 8, 1));
    }

    /// Given a foreign league with fixtures still to play, when the user advances, then that competition is left byte-for-byte unchanged.
    #[test]
    fn unfinished_foreign_edition_is_retained() {
        let now = at(2034, 4, 18);
        let mut game = english_game(now);
        let mut foreign = division("ar-d1-apertura", "AR", at(2034, 2, 1), 8);
        for fixture in &mut foreign.fixtures {
            if fixture.date >= now.to_iso() {
                fixture.status = FixtureStatus::Scheduled;
                fixture.result = None;
            }
        }
        // A retained real season already has its played preseason. This also
        // isolates #654 from #652's separate past-friendly bug on develop.
        let mut friendly = foreign.fixtures[0].clone();
        friendly.id = "played-preseason".into();
        friendly.competition = FixtureCompetition::Friendly;
        foreign.fixtures.insert(0, friendly);
        let before = serde_json::to_value(&foreign).unwrap();
        add(&mut game, foreign);
        advance_to_next_season(&mut game).unwrap();
        assert_eq!(
            serde_json::to_value(find(&game, "ar-d1-apertura")).unwrap(),
            before
        );
    }

    /// Given the user's own league with an unplayed fixture, when the user tries to advance, then the translated refusal is returned and nothing in the game changes.
    #[test]
    fn unfinished_user_season_refuses_without_mutation() {
        let mut game = english_game(at(2034, 4, 18));
        game.competitions[0].fixtures[1].status = FixtureStatus::Scheduled;
        game.competitions[0].fixtures[1].result = None;
        let before = serde_json::to_value(&game).unwrap();
        assert_eq!(
            advance_to_next_season(&mut game).unwrap_err(),
            "be.error.seasonNotComplete"
        );
        assert_eq!(serde_json::to_value(&game).unwrap(), before);
    }

    /// Given an overdue edition in a saved and loaded game, when the user advances, then it renews once, and a second advance is refused without any change.
    #[test]
    fn loaded_overdue_edition_renews_once() {
        let now = at(2034, 4, 18);
        let mut game = english_game(now);
        add(
            &mut game,
            division("ar-d1-apertura", "AR", at(2033, 2, 1), 2),
        );
        let mut loaded: Game =
            serde_json::from_value(crate::wire::truthful_value(&game).unwrap()).unwrap();
        advance_to_next_season(&mut loaded).unwrap();
        assert_renewed(&loaded, "ar-d1-apertura", 2034, now.add_days(28));
        let mut loaded: Game =
            serde_json::from_value(crate::wire::truthful_value(&loaded).unwrap()).unwrap();
        let before = serde_json::to_value(&loaded).unwrap();
        assert!(advance_to_next_season(&mut loaded).is_err());
        assert_eq!(serde_json::to_value(&loaded).unwrap(), before);
    }

    /// Given an edition stamped with a season far in the future, when the user advances, then it advances one edition and its dates stay aligned to that edition's year.
    #[test]
    fn future_stamped_edition_keeps_dates_aligned() {
        let mut game = english_game(at(2034, 4, 18));
        let mut future = division("future", "AR", at(2033, 8, 1), 2);
        future.season = 2038;
        add(&mut game, future);
        advance_to_next_season(&mut game).unwrap();
        assert_renewed(&game, "future", 2039, at(2039, 8, 1));
    }

    /// Given an authored February 29 opener, when the competition renews in a non-leap year, then the opener clamps exactly as the existing calendar helper does.
    #[test]
    fn leap_day_opener_uses_existing_calendar_clamping() {
        let mut game = english_game(at(2034, 1, 1));
        let mut foreign = division("leap", "AR", at(2033, 2, 28), 2);
        foreign.season_start_day = 29;
        add(&mut game, foreign);
        advance_to_next_season(&mut game).unwrap();
        assert_renewed(&game, "leap", 2034, at(2034, 2, 28));
    }

    /// Given a save that numbered seasons from the career start, when the user advances, then the renewed edition takes its calendar year from the fixture dates.
    #[test]
    fn legacy_counter_uses_its_fixture_calendar() {
        let mut game = english_game(at(2026, 5, 20));
        game.competitions[0].season = 1;
        advance_to_next_season(&mut game).unwrap();
        assert_renewed(&game, "user", 2026, at(2026, 8, 1));
    }
    /// Given a save several years behind, when it is loaded and advanced repeatedly, then each advance renews exactly one edition.
    #[test]
    fn multi_year_delayed_save_advances_one_edition_each_time() {
        let mut game = english_game(at(2037, 4, 18));
        add(
            &mut game,
            division("ar-d1-apertura", "AR", at(2033, 2, 1), 2),
        );
        for (now, expected) in [(at(2037, 4, 18), 2034), (at(2038, 4, 18), 2035)] {
            game.clock.current_date = now.midnight().into();
            for competition in &mut game.competitions {
                complete(competition);
            }
            let mut loaded: Game =
                serde_json::from_value(crate::wire::truthful_value(&game).unwrap()).unwrap();
            advance_to_next_season(&mut loaded).unwrap();
            assert_renewed(&loaded, "ar-d1-apertura", expected, now.add_days(28));
            game = loaded;
        }
    }

    /// Given a later legacy season counter on a career that started years earlier, when the user advances, then the existing normalization to the calendar year is kept.
    #[test]
    fn later_legacy_counter_keeps_calendar_normalization() {
        let mut game = english_game(at(2030, 5, 20));
        game.clock.start_date = at(2026, 7, 1).midnight().into();
        game.competitions[0].season = 5;
        advance_to_next_season(&mut game).unwrap();
        assert_renewed(&game, "user", 2030, at(2030, 8, 1));
    }

    // --- One wage budget a season, whatever the calendar (#669) ---------------------------------

    /// Twenty players of `club` rated 80 and born in 2007, under contract to 2040: a squad worth
    /// more than the budget of 400,000 the club is given. What the club earns, prize money
    /// included, supports far less than three cuts leave of it, so each budget is a tenth off.
    fn give_a_budget_and_a_squad(game: &mut Game, club: &str) {
        let team = game.teams.iter_mut().find(|team| team.id == club).unwrap();
        team.reputation = 500;
        team.wage_budget = 400_000;
        for n in 0..20 {
            let id = format!("{club}-player-{n}");
            let attributes: PlayerAttributes = serde_json::from_value(serde_json::json!({
                "pace": 80, "stamina": 80, "strength": 80, "agility": 80, "passing": 80,
                "shooting": 80, "tackling": 80, "dribbling": 80, "defending": 80,
                "positioning": 80, "vision": 80, "decisions": 80, "composure": 80,
                "aggression": 80, "teamwork": 80, "leadership": 80, "handling": 30,
                "reflexes": 30, "aerial": 80
            }))
            .unwrap();
            let mut player = Player::new(
                id.clone(),
                id.clone(),
                id,
                "2007-01-01".into(),
                "England".into(),
                Position::Midfielder,
                attributes,
            );
            player.team_id = Some(club.into());
            player.ovr = 80;
            player.stage_wage(1_000);
            player.stage_contract_end(Some("2040-06-30".into()));
            game.players.push(player);
        }
    }

    fn unplayed(mut league: League) -> League {
        for fixture in &mut league.fixtures {
            fixture.status = FixtureStatus::Scheduled;
            fixture.result = None;
        }
        league
    }

    fn play_up_to_today(game: &mut Game) {
        let today = game.clock.today().to_iso();
        for league in &mut game.competitions {
            for fixture in league.fixtures.iter_mut().filter(|f| f.date <= today) {
                if fixture.status == FixtureStatus::Scheduled {
                    fixture.status = FixtureStatus::Completed;
                    fixture.result = Some(MatchResult {
                        home_goals: 1,
                        away_goals: 0,
                        ..Default::default()
                    });
                }
            }
        }
    }

    /// The club's budget after the player's rollover of each of three summers.
    fn budgets_over_three_summers(game: &mut Game, club: &str) -> Vec<i64> {
        (2027..=2029)
            .map(|year| {
                game.clock.current_date = at(year, 5, 25).midnight().into();
                play_up_to_today(game);
                advance_to_next_season(game).expect("the player's season is over");
                game.teams
                    .iter()
                    .find(|team| team.id == club)
                    .unwrap()
                    .wage_budget
            })
            .collect()
    }

    /// Given a club whose league runs on the calendar year, under way at the player's first
    ///       rollover
    /// When the player's league rolls over three summers running
    /// Then it gets one budget, a tenth lower, for each season it has finished: none, one, two
    #[test]
    fn a_club_on_another_calendar_is_budgeted_once_for_each_season_it_finishes() {
        let mut game = english_game(at(2027, 5, 25));
        game.clock.start_date = at(2026, 8, 1).midnight().into();
        add(
            &mut game,
            unplayed(division("br-d1", "BR", at(2027, 4, 1), 20)),
        );
        give_a_budget_and_a_squad(&mut game, "br-d1-0");

        let budgets = budgets_over_three_summers(&mut game, "br-d1-0");

        assert_eq!(budgets, vec![400_000, 360_000, 324_000]);
    }

    /// Given a club whose year is two short seasons in two tables, the closing one of 2026
    ///       finished and the opening one of 2027 under way at the player's first rollover
    /// When the player's league rolls over three summers running
    /// Then it gets one budget a year: the running half does not hold it back, and the two
    ///      halves do not cut it twice
    ///
    /// Catches a rule that skips a club while either half is running. It does not tell a rule
    /// that budgets every club every year from this one: the calendar-year test above does that.
    #[test]
    fn a_split_seasons_two_halves_set_one_budget_a_year() {
        let mut game = english_game(at(2027, 5, 25));
        game.clock.start_date = at(2026, 8, 1).midnight().into();
        add(&mut game, division("ar-closing", "AR", at(2026, 8, 1), 10));
        let ids = find(&game, "ar-closing").participant_ids.clone();
        let mut opening = unplayed(crate::schedule::generate_league(
            "ar-opening",
            2027,
            &ids,
            at(2027, 2, 1).midnight(),
        ));
        let closing = find(&game, "ar-closing").clone();
        opening.id = "ar-opening".into();
        opening.country_id = closing.country_id;
        opening.region_id = closing.region_id;
        opening.scope = closing.scope;
        opening.season_start_month = 2;
        opening.season_start_day = 1;
        for fixture in &mut opening.fixtures {
            fixture.competition_id = "ar-opening".into();
        }
        add(&mut game, opening);
        give_a_budget_and_a_squad(&mut game, "ar-closing-0");

        let budgets = budgets_over_three_summers(&mut game, "ar-closing-0");

        assert_eq!(budgets, vec![360_000, 324_000, 291_600]);
    }
}
