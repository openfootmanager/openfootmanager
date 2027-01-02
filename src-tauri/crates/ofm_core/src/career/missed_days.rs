//! The matches a career opens too late for: a league that runs on the calendar year is half played
//! on 1 July, and a career can open in the middle of any season (#807).

use std::collections::HashSet;
use std::ops::Range;

use domain::date::Day;
use domain::league::{CompetitionFormat, Fixture, FixtureStatus, League};
use domain::stats::StatsState;

use crate::catchup::is_national_team_competition;
use crate::game::Game;
use crate::matchday::is_stranded;
use crate::schedule::has_drawn_its_final;
use crate::slices::teams::league_member_ids;
use crate::turn::missed_days::{self, Mode, Progress, missed_on};

/// How far back a missed match can be. No season is this long, so an older date has a mistyped year,
/// and every day from it to the opening would be played.
const LONGEST_MISSED_MONTHS: i32 = 24;

/// Plays every club match dated before the day the career opens, and adds their statistics to
/// `stats_state`. A career that missed none is left as it was, and `on_progress` is never called.
///
/// Call it with the clock on the opening day and every club under its manager.
pub(super) fn play_missed_days(
    game: &mut Game,
    mut stats_state: StatsState,
    mode: Mode,
    on_progress: &mut impl FnMut(Progress),
) -> StatsState {
    spend_missed_days(game, |game, days| {
        missed_days::play(
            game,
            days,
            mode,
            &mut |captured: StatsState| stats_state.append(captured),
            on_progress,
        );
    });
    stats_state
}

/// As [`play_missed_days`], for a copy of the game that is only asked what the board of `club_id`
/// wants (`board_preview`): each missed match counts as played and gets no score, so the match
/// engine never runs. The board reads which matches are over and how the squads rate, never a
/// score, and a missed day moves no rating, so it does not matter how the players spend the days
/// ([`Mode`]).
///
/// Returns whether that board would ask the same after the real matches. It might not in two cases:
/// - a cup round drawn on the missed days could move one of the club's league matches past the
///   opening: the clubs in that round are known only from results, and the board counts the matches
///   left;
/// - a kick-off could sign a player for a club of its league, which the board rates against it.
pub(super) fn count_missed_days_as_played(game: &mut Game, club_id: &str) -> bool {
    let mut board_is_certain = true;
    spend_missed_days(game, |game, days| {
        board_is_certain = !a_draw_may_move_a_league_match(game, club_id, &days)
            && !a_kick_off_may_change_a_leagues_squads(game, club_id, &days);
        for competition in club_competitions(&mut game.competitions) {
            for fixture in &mut competition.fixtures {
                if let Some(day) = missed_on(fixture, &days) {
                    fixture.status = FixtureStatus::Completed;
                    // The board compares the text of dates, and an imported world may write
                    // `2031-11-1`. Playing the matches writes them in full too.
                    fixture.date = day.to_iso();
                }
            }
        }
    });
    board_is_certain
}

/// Prepares the days the career missed, hands them to `spend`, and brings the boards up to what is
/// left of each season. Does nothing, and never calls `spend`, when no match was missed.
fn spend_missed_days(game: &mut Game, spend: impl FnOnce(&mut Game, Range<Day>)) {
    let opening = game.clock.today();
    let Some(first_day) = first_missed_day(game, opening) else {
        return;
    };
    let already_postponed = postponed_matches(game);
    settle_calendar_from(game, first_day);
    // A side is picked by its players' own positions, as on any day of a career.
    crate::player_identity::upgrade_game_player_identities(game);
    spend(game, first_day..opening);
    unmark_postponed_except(game, &already_postponed);
    // Issued when these editions had not kicked off. One that is over by now keeps none.
    crate::board_expectations::reissue_open_forecasts(game);
}

/// The competitions a career's missed days are about: national teams play theirs elsewhere.
fn club_competitions(competitions: &mut [League]) -> impl Iterator<Item = &mut League> {
    competitions
        .iter_mut()
        .filter(|competition| !is_national_team_competition(competition))
}

/// Whether a cup round drawn on the missed `days` could move a league match `club_id` was due to
/// play on them. A league match makes way for a cup tie of either side, and may land on another
/// match of its league, so a cup of any club of that league counts. A match only ever moves
/// forward, so a league the club had not begun keeps every match after the opening.
fn a_draw_may_move_a_league_match(game: &Game, club_id: &str, days: &Range<Day>) -> bool {
    let missed_by_the_club = |fixture: &Fixture| {
        fixture.counts_for_league_standings()
            && (fixture.home_team_id == club_id || fixture.away_team_id == club_id)
            && missed_on(fixture, days).is_some()
    };
    let leagues_under_way: Vec<&League> = game
        .competitions
        .iter()
        .filter(|league| league.fixtures.iter().any(missed_by_the_club))
        .collect();
    game.competitions
        .iter()
        .filter(|cup| draws_rounds(cup))
        .filter(|cup| {
            cup.fixtures
                .iter()
                .any(|fixture| missed_on(fixture, days).is_some())
        })
        .any(|cup| {
            leagues_under_way
                .iter()
                .flat_map(|league| league_member_ids(league))
                .any(|club| Game::club_takes_part_in(cup, club))
        })
}

/// Whether a match missed on `days` could bring a player to a club of `club_id`'s league, itself
/// included. The world build has already filled every club it could, from the same players
/// (`squad_floor::repair_squads_on_load`), so one still short of players it could have is rare: an
/// imported club past its wage cap with a player out on loan. The build counts him as back by the
/// coming 30 June and refuses the signing; before the 30 June just gone, he was not.
fn a_kick_off_may_change_a_leagues_squads(game: &Game, club_id: &str, days: &Range<Day>) -> bool {
    let missed_a_match = |club: &str| {
        game.competitions
            .iter()
            .filter(|competition| !is_national_team_competition(competition))
            .flat_map(|competition| &competition.fixtures)
            .any(|fixture| {
                (fixture.home_team_id == club || fixture.away_team_id == club)
                    && missed_on(fixture, days).is_some()
            })
    };
    game.competitions
        .iter()
        .filter(|competition| Game::club_takes_part_in(competition, club_id))
        .filter(|competition| {
            competition
                .fixtures
                .iter()
                .any(Fixture::counts_for_league_standings)
        })
        .flat_map(league_member_ids)
        .any(|club| {
            missed_a_match(club) && crate::squad_floor::a_kick_off_may_bring_someone_in(game, club)
        })
}

/// Whether `competition` has rounds still to draw, which wait for the results of the one before.
fn draws_rounds(competition: &League) -> bool {
    let has_a_bracket = competition.rules.format != CompetitionFormat::LeagueTable
        || !competition.knockout_rounds.is_empty();
    has_a_bracket && !has_drawn_its_final(competition)
}

/// The day of the earliest club match still to be played that is dated before `opening`. A match
/// dated further back than [`LONGEST_MISSED_MONTHS`] is not one of them, and stays unplayed.
fn first_missed_day(game: &Game, opening: Day) -> Option<Day> {
    let eve = opening.previous_day()?;
    let earliest = opening.checked_add_months(-LONGEST_MISSED_MONTHS)?;
    let (missed, mistyped): (Vec<Day>, Vec<Day>) = game
        .competitions_in_play()
        .iter()
        .filter(|competition| !is_national_team_competition(competition))
        .flat_map(|competition| &competition.fixtures)
        .filter(|fixture| is_stranded(fixture, eve))
        .filter_map(|fixture| Day::parse_lenient(&fixture.date))
        .partition(|day| *day >= earliest);
    if !mistyped.is_empty() {
        log::warn!(
            "[career] {} matches dated before {} are not played: their year looks mistyped",
            mistyped.len(),
            earliest.to_iso()
        );
    }
    missed.into_iter().min()
}

/// The world build keeps clubs from playing twice in a few days, but only from the opening day on.
/// The days before it need the same, and none of their dates was ever shown to the player, so a
/// match that moves is not a postponed one.
pub(crate) fn settle_calendar_from(game: &mut Game, first_day: Day) {
    let blackout = crate::national_team::international_blackout_around(game, first_day);
    crate::calendar_reconcile::settle_generated_calendar(
        &mut game.competitions,
        &blackout,
        first_day,
    );
    game.sync_legacy_league();
}

/// The competition and the id of every match shown as postponed.
fn postponed_matches(game: &Game) -> HashSet<(String, String)> {
    game.competitions
        .iter()
        .flat_map(|competition| {
            competition
                .fixtures
                .iter()
                .filter(|fixture| fixture.postponement.is_some())
                .map(move |fixture| (competition.id.clone(), fixture.id.clone()))
        })
        .collect()
}

/// A cup round drawn during the missed days moves league matches, and the daily sweep takes their
/// dates for shown ones. The player has not seen this career's calendar yet, so only the matches in
/// `already_postponed`, moved in the career the world was exported from, stay marked.
fn unmark_postponed_except(game: &mut Game, already_postponed: &HashSet<(String, String)>) {
    for competition in &mut game.competitions {
        for fixture in &mut competition.fixtures {
            let id = (competition.id.clone(), fixture.id.clone());
            if !already_postponed.contains(&id) {
                fixture.postponement = None;
            }
        }
    }
    game.sync_legacy_league();
}

#[cfg(test)]
mod tests {
    use super::super::{
        CareerScope, begin_career_with_progress, begin_career_without_playing, resume_career,
    };
    use super::play_missed_days;
    use crate::calendar_booking::too_close;
    use crate::clock::GameClock;
    use crate::game::Game;
    use crate::group_stage::{GroupStageConfig, generate_group_knockout_cup_with};
    use crate::matchday::stranded_fixtures;
    use crate::test_support::{club_in_442, rated_player, squad_of_fifteen};
    use crate::turn::missed_days::{Mode, Progress};
    use crate::world::test_fixtures::unemployed_manager;
    use domain::board::MandateKind;
    use domain::date::{Day, Moment};
    use domain::finance::CashKind;
    use domain::league::{
        CompetitionScope, CompetitionType, Fixture, FixtureStatus, League, MatchResult,
        Postponement, RescheduleReason,
    };
    use domain::player::{ActiveLoan, Injury, Player, Position, SquadRole};
    use domain::stats::StatsState;

    /// The clubs of a league with five of its six rounds dated before the career opens.
    const UNDER_WAY: [&str; 4] = ["a", "b", "c", "d"];
    /// The clubs of a league that is over by then.
    const OVER: [&str; 2] = ["e", "f"];
    /// The clubs of a league that begins after it.
    const NOT_BEGUN: [&str; 2] = ["x", "y"];
    const OPENING: &str = "2026-09-01";
    const SNAPSHOT: &str = "2027-07-01";
    /// The goalkeeper of club "b".
    const LOANEE: &str = "b-xi0";

    fn date(text: &str) -> Day {
        Day::parse_strict(text).unwrap()
    }

    fn noon(text: &str) -> Moment {
        date(text).noon()
    }

    fn league(name: &str, clubs: &[&str], first_round: &str) -> League {
        let ids: Vec<String> = clubs.iter().map(|id| (*id).to_string()).collect();
        crate::schedule::generate_league(name, 2026, &ids, noon(first_round))
    }

    /// A world made for 1 July whose career opens in mid-season, on 1 September, with nobody in
    /// charge of any club.
    fn world(competitions: Vec<League>) -> Game {
        world_opening(OPENING, competitions)
    }

    /// The same clubs in a world made for 1 July of the year of `opening`.
    fn world_opening(opening: &str, competitions: Vec<League>) -> Game {
        let clubs = || UNDER_WAY.iter().chain(&OVER).chain(&NOT_BEGUN);
        let first_of_july = Day::from_ymd(date(opening).year(), 7, 1).unwrap();
        let mut clock = GameClock::new(first_of_july.noon());
        clock.current_date = noon(opening);
        let teams = clubs().map(|id| club_in_442(id)).collect();
        let players = clubs().flat_map(|id| squad_of_fifteen(id)).collect();
        let mut game = Game::new(clock, unemployed_manager(), teams, players, vec![], vec![]);
        game.seed = 807;
        game.competitions = competitions;
        game.sync_legacy_league();
        game
    }

    /// A world exported from a career on 1 July, the day its season is dated from: a spring league
    /// with ten matches played, and the two of 10 April never played.
    fn snapshot() -> Game {
        let spring = league("Spring League", &UNDER_WAY, "2027-03-06");
        let mut game = world_opening(SNAPSHOT, vec![spring]);
        for fixture in &mut game.competitions[0].fixtures {
            if fixture.date.as_str() < "2027-04-10" {
                fixture.status = FixtureStatus::Completed;
                fixture.result = Some(MatchResult {
                    home_goals: 1,
                    ..MatchResult::default()
                });
            }
        }
        game.sync_legacy_league();
        game
    }

    fn three_leagues() -> Vec<League> {
        vec![
            league("First Division", &UNDER_WAY, "2026-08-01"),
            league("Summer League", &OVER, "2026-07-04"),
            league("Autumn League", &NOT_BEGUN, "2026-09-19"),
        ]
    }

    fn begin_at(game: &mut Game, club: &str) -> (StatsState, Vec<Progress>) {
        let mut progress = Vec::new();
        let rows = begin_career_with_progress(
            game,
            club,
            CareerScope::default(),
            StatsState::default(),
            &mut |step| progress.push(step),
        )
        .expect("the career begins");
        (rows, progress)
    }

    fn matches_before_the_opening(game: &Game) -> Vec<&Fixture> {
        game.competitions
            .iter()
            .filter(|competition| competition.kind != CompetitionType::InternationalNation)
            .flat_map(|competition| &competition.fixtures)
            .filter(|fixture| fixture.date.as_str() < OPENING)
            .collect()
    }

    /// Given a league under way and one that is over, and a career at a club of neither
    /// When it begins
    /// Then the twelve matches before its opening day have a report and their statistics, none is
    ///      left to play, and the days were counted from the first of them
    #[test]
    fn every_match_before_the_opening_day_is_played() {
        let mut game = world(three_leagues());

        let (rows, progress) = begin_at(&mut game, "x");

        let matches = matches_before_the_opening(&game);
        assert_eq!(matches.len(), 12);
        for fixture in matches {
            let result = fixture.result.as_ref().expect("a result");
            assert!(result.report.is_some(), "{} has no report", fixture.date);
            let sides = rows
                .team_matches()
                .filter(|row| row.fixture_id == fixture.id)
                .count();
            assert_eq!(sides, 2);
        }
        assert!(stranded_fixtures(&game, date("2026-08-31")).is_empty());
        // 4 July to 31 August.
        assert_eq!(
            progress.last(),
            Some(&Progress {
                days_played: 59,
                days: 59
            })
        );
        assert_eq!(game.clock.now(), noon(OPENING));
    }

    /// Given a career at a club whose league has one round left, each forecast issued before a
    ///       match was played, as a world build issues them
    /// When it begins
    /// Then the club played its five missed matches under the manager it had, so its new one was
    ///      not judged on them and answers for the last round alone
    #[test]
    fn the_chosen_club_plays_its_missed_matches_before_the_player_takes_it() {
        let mut game = world(three_leagues());
        crate::board_expectations::issue_missing_forecasts(&mut game);
        crate::board_expectations::issue_opening_mandates(&mut game);
        let fans_before = game.manager.fan_approval;

        begin_at(&mut game, "a");

        let club = game.teams.iter().find(|team| team.id == "a").unwrap();
        assert_eq!(club.form.len(), 5);
        assert_eq!(game.manager.fan_approval, fans_before);
        let stint = game
            .board
            .stints
            .iter()
            .find(|stint| stint.manager_id == game.manager.id && stint.ended_on.is_none())
            .expect("the player's stint");
        assert_eq!(stint.started_on, OPENING);
        let contract = game
            .board
            .mandates
            .iter()
            .find(|mandate| mandate.stint_id == Some(stint.id))
            .expect("the player's own mandate");
        assert_eq!((contract.kind, contract.games), (MandateKind::Remaining, 1));
    }

    /// Given a club whose saved side has a keeper no manager would pick
    /// When the player begins a career there after five of its matches
    /// Then the first keeper started all five: a computer manager names his own side, and only the
    ///      player's club fields the saved one. The other may still come on late
    #[test]
    fn the_chosen_clubs_own_manager_picks_the_side_for_its_missed_matches() {
        let mut game = world(three_leagues());
        let mut last_choice = rated_player("last-choice", "a", Position::Goalkeeper, 10);
        last_choice.potential = 10;
        game.players.push(last_choice);
        let club = game.teams.iter_mut().find(|team| team.id == "a").unwrap();
        club.starting_xi_ids = (1..11).map(|slot| format!("a-xi{slot}")).collect();
        club.starting_xi_ids.insert(0, "last-choice".to_string());

        let (rows, _) = begin_at(&mut game, "a");

        let minutes = |keeper: &str| -> Vec<u8> {
            rows.player_matches()
                .filter(|row| row.player_id == keeper)
                .map(|row| row.minutes_played)
                .collect()
        };
        let (first, last) = (minutes("a-xi0"), minutes("last-choice"));
        assert_eq!(first.iter().filter(|played| **played >= 45).count(), 5);
        assert!(last.iter().all(|played| *played < 45), "{last:?}");
    }

    /// Given the forecasts and mandates a world build issues, before a match is played
    /// When a career begins
    /// Then the league under way is forecast as one under way, and the league that is over has
    ///      neither forecast nor mandate left
    #[test]
    fn forecasts_and_mandates_are_issued_again_after_the_missed_matches() {
        let mut game = world(three_leagues());
        crate::board_expectations::issue_missing_forecasts(&mut game);
        crate::board_expectations::issue_opening_mandates(&mut game);
        let forecast_partial = |game: &Game, club: &str| {
            game.board
                .forecasts
                .iter()
                .find(|forecast| forecast.club_id == club)
                .map(|forecast| forecast.partial)
        };
        assert_eq!(forecast_partial(&game, "a"), Some(false));
        assert_eq!(forecast_partial(&game, "e"), Some(false));

        begin_at(&mut game, "x");

        assert_eq!(forecast_partial(&game, "a"), Some(true));
        assert_eq!(forecast_partial(&game, "e"), None);
        assert!(game.board.mandates.iter().all(|m| m.club_id != "e"));
    }

    /// Given leagues with matches to play before 1 September, the day the career opens
    /// When it begins, and its first day is then played
    /// Then nobody has retired or joined an academy, and the yearly work is still to come
    #[test]
    fn the_missed_days_do_not_run_the_worlds_yearly_work() {
        let mut game = world(three_leagues());

        begin_at(&mut game, "x");
        crate::turn::process_day(&mut game);

        let is_a_youngster = |player: &Player| player.squad_role == SquadRole::Youth;
        assert!(!game.players.iter().any(is_a_youngster));
        assert!(game.retired_players.is_empty());
        assert_eq!(game.last_season_rollover_on, None);
        // The day the world was made for.
        let counts_from = game.world_year.counts_from.as_deref();
        assert_eq!(counts_from, Some("2026-07-01"));
        assert!(crate::end_of_season::expected_yearly_run(&game) > Some(date(OPENING)));
    }

    /// Given a cup whose semi-finals fall on the first round of the same clubs' league
    /// When a career begins after both
    /// Then every club had its days of rest between matches, and no match is shown as postponed
    #[test]
    fn missed_matches_never_clash() {
        let mut cup = crate::schedule::generate_knockout_cup(
            "Cup",
            2026,
            &UNDER_WAY.map(String::from),
            noon("2026-08-01"),
            CompetitionType::Cup,
            CompetitionScope::Domestic,
        );
        cup.rules.knockout_round_gap_days = 10;
        for semi_final in &mut cup.fixtures {
            semi_final.date = "2026-08-01".to_string();
        }
        let mut game = world(vec![
            league("First Division", &UNDER_WAY, "2026-08-01"),
            cup,
        ]);

        begin_at(&mut game, "x");

        let matches = matches_before_the_opening(&game);
        assert!(matches.iter().all(|fixture| fixture.postponement.is_none()));
        for club in UNDER_WAY {
            let mut dates: Vec<Day> = matches
                .iter()
                .filter(|fixture| fixture.home_team_id == club || fixture.away_team_id == club)
                .map(|fixture| date(&fixture.date))
                .collect();
            dates.sort_unstable();
            assert!(dates.len() >= 6, "{club} is in both: {dates:?}");
            assert!(
                dates.windows(2).all(|pair| !too_close(pair[0], pair[1])),
                "{club} had no rest: {dates:?}"
            );
        }
    }

    /// Given a cup whose groups are over before the career opens, and whose semi-finals are drawn
    ///       onto the third round of the same clubs' league
    /// When the career begins
    /// Then that round moved out of their way, and no match is shown as postponed
    #[test]
    fn a_league_match_that_makes_way_for_a_drawn_round_is_not_postponed() {
        const THIRD_ROUND: &str = "2026-08-15";
        let on_third_round = |competitions: &[League], name: &str| {
            competitions
                .iter()
                .filter(|competition| competition.name == name)
                .flat_map(|competition| &competition.fixtures)
                .filter(|fixture| fixture.date == THIRD_ROUND)
                .count()
        };
        let cup = generate_group_knockout_cup_with(
            "Cup",
            2026,
            &UNDER_WAY.map(String::from),
            noon("2026-08-04"),
            CompetitionType::Cup,
            CompetitionScope::Domestic,
            &GroupStageConfig {
                group_size: 2,
                legs: 1,
                qualifiers_per_group: 2,
                knockout_round_gap_days: 11,
                knockout_matches_per_day: 2,
                ..GroupStageConfig::default()
            },
        );
        let mut game = world(vec![
            league("First Division", &UNDER_WAY, "2026-08-01"),
            cup,
        ]);
        assert_eq!(on_third_round(&game.competitions, "First Division"), 2);

        begin_at(&mut game, "x");

        assert_eq!(on_third_round(&game.competitions, "Cup"), 2);
        assert_eq!(on_third_round(&game.competitions, "First Division"), 0);
        assert!(
            game.competitions
                .iter()
                .flat_map(|competition| &competition.fixtures)
                .all(|fixture| fixture.postponement.is_none())
        );
    }

    /// Given a career at a club whose league has one round left
    /// When its board is asked what it wants without playing the five missed rounds
    /// Then they count as played and none has a result, no club has a form or a point, and no
    ///      player is tired or sharper, as he would be after a match or a session
    #[test]
    fn counting_the_missed_days_as_played_plays_no_match() {
        let mut game = world(three_leagues());
        let condition = |game: &Game| -> Vec<(u8, u8)> {
            game.players
                .iter()
                .map(|player| (player.condition, player.fitness))
                .collect()
        };
        let before = condition(&game);

        begin_career_without_playing(&mut game, "a").expect("no cup, so the board is certain");

        let missed = matches_before_the_opening(&game);
        assert_eq!(missed.len(), 12);
        assert!(
            missed
                .iter()
                .all(|fixture| fixture.status == FixtureStatus::Completed)
        );
        assert!(
            game.competitions
                .iter()
                .flat_map(|league| &league.fixtures)
                .all(|fixture| fixture.result.is_none())
        );
        assert!(
            game.competitions
                .iter()
                .flat_map(|league| &league.standings)
                .all(|row| row.played == 0)
        );
        assert!(game.teams.iter().all(|team| team.form.is_empty()));
        assert_eq!(condition(&game), before);
    }

    /// Given an imported league with one match dated 1926 instead of 2026
    /// When the board of another club is asked what it wants without playing the missed rounds
    /// Then the other eleven count as played, and that one does not: a real start leaves it unplayed
    #[test]
    fn a_mistyped_year_does_not_count_as_played() {
        let mut game = world(three_leagues());
        game.competitions[0].fixtures[0].date = "1926-08-01".to_string();

        begin_career_without_playing(&mut game, "x").expect("no cup, so the board is certain");

        let counted = game
            .competitions
            .iter()
            .flat_map(|league| &league.fixtures)
            .filter(|fixture| fixture.status == FixtureStatus::Completed);
        assert_eq!(counted.count(), 11);
        let mistyped = &game.competitions[0].fixtures[0];
        assert_eq!(mistyped.status, FixtureStatus::Scheduled);
    }

    /// Given a world exported on 1 July, with ten of its spring league's twelve matches played
    /// When a career begins at a club of that league, whose season would open in February
    /// Then it opens on 1 July, the ten results stand, and only the last two matches are played
    #[test]
    fn a_world_that_holds_results_keeps_its_date_and_its_results() {
        let mut game = snapshot();

        let (rows, _) = begin_at(&mut game, "a");

        assert_eq!(game.clock.now(), noon(SNAPSHOT));
        let (played_now, as_they_came): (Vec<&Fixture>, Vec<&Fixture>) =
            game.competitions[0].fixtures.iter().partition(|fixture| {
                let result = fixture.result.as_ref().expect("a result");
                result.report.is_some()
            });
        assert_eq!((played_now.len(), as_they_came.len()), (2, 10));
        assert_eq!(rows.team_matches().len(), 2 * 2);
    }

    /// Given a world exported on 1 July, with matches of April to play and a player hurt who is forty
    ///       days from playing on that day
    /// When a career begins at another club, and when the world's own manager takes it up again
    /// Then he is still forty days from playing: only the matches were missed, not the days
    #[test]
    fn a_world_that_holds_results_plays_its_missed_matches_and_not_the_days() {
        let hurt_in = |game: &Game| {
            let hurt = game.players.iter().find(|p| p.id == "b-spare3").unwrap();
            hurt.injury.as_ref().map(|injury| injury.days_remaining)
        };
        let mut world = snapshot();
        let hurt = world.players.iter_mut().find(|p| p.id == "b-spare3");
        hurt.unwrap().injury = Some(Injury {
            name: "common.injuries.hamstringTear".into(),
            days_remaining: 40,
        });
        let mut resumed = world.clone();
        resumed.manager.hire("c".to_string());
        let club = resumed.teams.iter_mut().find(|team| team.id == "c");
        club.unwrap().manager_id = Some(resumed.manager.id.clone());

        let (begun_rows, _) = begin_at(&mut world, "a");
        let resumed_rows = resume_career(&mut resumed, StatsState::default());

        assert_eq!((hurt_in(&world), hurt_in(&resumed)), (Some(40), Some(40)));
        assert_eq!(begun_rows.team_matches().len(), 2 * 2);
        assert_eq!(resumed_rows.team_matches().len(), 2 * 2);
    }

    /// Lends the best player of club "b" to club "a" from `start` to `end`.
    fn lend_the_best_of_b_to_a(game: &mut Game, start: &str, end: &str) {
        let player = game.players.iter_mut().find(|p| p.id == LOANEE).unwrap();
        *player = rated_player(LOANEE, "a", player.position.clone(), 90);
        player.active_loan = Some(ActiveLoan {
            parent_team_id: "b".to_string(),
            loan_team_id: "a".to_string(),
            start_date: start.to_string(),
            end_date: end.to_string(),
            wage_contribution_pct: 100,
            buy_option_fee: None,
            previous_seasons_minutes: 0,
            previous_seasons_appearances: 0,
            loan_start_minutes: 0,
            loan_start_appearances: 0,
            development_reported_minutes: 0,
            development_reported_appearances: 0,
        });
    }

    /// `game` with its manager already in charge of club "a".
    fn managed_at_a(mut game: Game) -> Game {
        game.manager.hire("a".to_string());
        let club = game.teams.iter_mut().find(|team| team.id == "a");
        club.unwrap().manager_id = Some(game.manager.id.clone());
        game
    }

    fn loanee(game: &Game) -> &Player {
        game.players.iter().find(|p| p.id == LOANEE).unwrap()
    }

    /// Given an exported world that opens on the last day of a loan, with a match of the borrower
    ///       left unplayed before it
    /// When a career begins at the borrower
    /// Then the player played that match for it, and is at his own club on the opening day
    #[test]
    fn a_loan_that_ends_on_the_opening_day_is_over_when_a_career_begins() {
        let mut game = snapshot();
        lend_the_best_of_b_to_a(&mut game, "2027-01-15", SNAPSHOT);

        begin_at(&mut game, "a");

        let player = loanee(&game);
        assert_eq!(player.stats.appearances, 1);
        assert_eq!(player.team_id.as_deref(), Some("b"));
        assert!(player.active_loan.is_none());
    }

    /// Given the same world, whose manager already has the borrower
    /// When he takes his career up again
    /// Then the player played that match for it, and is at his own club on the opening day
    #[test]
    fn a_loan_that_ends_on_the_opening_day_is_over_when_a_career_goes_on() {
        let mut game = managed_at_a(snapshot());
        lend_the_best_of_b_to_a(&mut game, "2027-01-15", SNAPSHOT);

        resume_career(&mut game, StatsState::default());

        let player = loanee(&game);
        assert_eq!(player.stats.appearances, 1);
        assert_eq!(player.team_id.as_deref(), Some("b"));
        assert!(player.active_loan.is_none());
    }

    /// Given an exported world that opens on the day a monthly loan report is due
    /// When a career begins in it, and when its own manager takes it up again
    /// Then the report is made that day, with the minutes played before it, and the loan runs on
    #[test]
    fn a_loan_report_due_on_the_opening_day_is_made() {
        let mut begun = snapshot();
        lend_the_best_of_b_to_a(&mut begun, "2027-06-01", "2028-06-30");
        let mut resumed = managed_at_a(begun.clone());

        begin_at(&mut begun, "a");
        resume_career(&mut resumed, StatsState::default());

        for game in [begun, resumed] {
            let player = loanee(&game);
            assert!(player.stats.minutes_played > 0);
            let loan = player.active_loan.as_ref().expect("still on loan");
            assert_eq!(
                loan.development_reported_minutes,
                player.stats.minutes_played
            );
        }
    }

    /// Given an imported league that writes the date of its first round as 2026-8-1
    /// When a career begins in September
    /// Then both matches of that round are played like the rest, and their statistics are kept
    #[test]
    fn a_match_dated_without_its_zeros_is_played() {
        let mut game = world(three_leagues());
        for fixture in &mut game.competitions[0].fixtures {
            if fixture.date == "2026-08-01" {
                fixture.date = "2026-8-1".to_string();
            }
        }

        let (rows, _) = begin_at(&mut game, "x");

        assert!(stranded_fixtures(&game, date("2026-08-31")).is_empty());
        let first_round = rows.team_matches().filter(|row| row.date == "2026-08-01");
        assert_eq!(first_round.count(), 2 * 2);
    }

    /// Given an imported league with one match dated 1926 instead of 2026
    /// When a career begins in September
    /// Then the other eleven missed matches are played, over the same 59 days, and that one is left
    #[test]
    fn a_mistyped_year_does_not_make_the_career_play_a_century() {
        let mut game = world(three_leagues());
        game.competitions[0].fixtures[0].date = "1926-08-01".to_string();

        let (rows, progress) = begin_at(&mut game, "x");

        assert_eq!(progress.len(), 59);
        assert_eq!(rows.team_matches().len(), 11 * 2);
        let mistyped = &game.competitions[0].fixtures[0];
        assert_eq!(mistyped.status, FixtureStatus::Scheduled);
    }

    /// Given a league with one round before the opening day and one on it
    /// When a career begins, and its first day is then played
    /// Then the round of the opening day waited for that day, and was played once: two matches with a
    ///      report, their statistics, and one appearance for each player in them
    #[test]
    fn the_matches_of_the_opening_day_are_played_on_it_and_once() {
        const OPENING_DAY: &str = "2027-08-21";
        let mut game = world_opening(
            OPENING_DAY,
            vec![
                league("First Division", &UNDER_WAY, "2027-08-14"),
                league("Autumn League", &NOT_BEGUN, "2027-09-18"),
            ],
        );
        let appearances = |game: &Game| -> u32 {
            game.players
                .iter()
                .filter(|p| {
                    UNDER_WAY
                        .iter()
                        .any(|club| p.team_id.as_deref() == Some(*club))
                })
                .map(|p| p.stats.appearances)
                .sum()
        };
        let reports_on_the_opening_day = |game: &Game| {
            game.competitions[0]
                .fixtures
                .iter()
                .filter(|fixture| fixture.date == OPENING_DAY)
                .filter_map(|fixture| fixture.result.as_ref())
                .filter(|result| result.report.is_some())
                .count()
        };

        let (missed_rows, _) = begin_at(&mut game, "x");

        assert_eq!(missed_rows.team_matches().len(), 2 * 2);
        assert!(
            missed_rows
                .team_matches()
                .all(|row| row.date == "2027-08-14")
        );
        assert_eq!(reports_on_the_opening_day(&game), 0);
        let before = appearances(&game);

        let mut rows = StatsState::default();
        crate::turn::process_day_with_capture(&mut game, &mut |captured: StatsState| {
            rows.append(captured);
        });

        assert_eq!(reports_on_the_opening_day(&game), 2);
        assert_eq!(rows.team_matches().len(), 2 * 2);
        assert!(rows.team_matches().all(|row| row.date == OPENING_DAY));
        let played = u32::try_from(rows.player_matches().len()).unwrap();
        assert_eq!(appearances(&game) - before, played);
    }

    /// Given a career that opens on Thursday 12 August 2027, and a club with a home match on the
    ///       Tuesday before and another on the Saturday after
    /// When its first payday comes, on Monday 16 August
    /// Then the club is paid the gate of the Saturday, once, and never that of the Tuesday
    #[test]
    fn the_first_payday_pays_no_gate_from_before_the_career() {
        let mut summer = league("Summer League", &OVER, "2027-08-10");
        let hosts = (OVER[0].to_string(), OVER[1].to_string());
        for (fixture, date) in summer.fixtures.iter_mut().zip(["2027-08-10", "2027-08-14"]) {
            (fixture.home_team_id, fixture.away_team_id) = hosts.clone();
            fixture.date = date.to_string();
        }
        let after_the_opening = format!("gate-{}", summer.fixtures[1].id);
        // Still to be played on payday: a league that has ended is renewed that day, and its
        // matches would be gone from the table.
        let mut last_match = summer.fixtures[1].clone();
        last_match.id.push_str("-last");
        last_match.date = "2027-08-28".to_string();
        summer.fixtures.push(last_match);
        let autumn = league("Autumn League", &NOT_BEGUN, "2027-09-18");
        let mut game = world_opening("2027-08-12", vec![summer, autumn]);

        begin_at(&mut game, "x");
        while game.clock.today() <= date("2027-08-16") {
            crate::turn::process_day(&mut game);
        }

        let played: Vec<&str> = game.competitions[0]
            .fixtures
            .iter()
            .filter(|fixture| fixture.status == FixtureStatus::Completed)
            .map(|fixture| fixture.date.as_str())
            .collect();
        assert_eq!(played, ["2027-08-10", "2027-08-14"]);
        let gates: Vec<&str> = game
            .cash_journal
            .iter()
            .filter(|post| post.club_id == OVER[0] && post.kind == CashKind::Matchday)
            .map(|post| post.id.as_str())
            .collect();
        assert_eq!(gates, [after_the_opening.as_str()]);
    }

    /// Given a match of 5 September that was moved, and shown as postponed, before the world was exported
    /// When a career begins on 1 September and plays its missed matches
    /// Then that match still says when it was first due, and no other is shown as postponed
    #[test]
    fn a_match_postponed_before_the_career_stays_marked() {
        let mut game = world(three_leagues());
        let moved = Postponement {
            original_date: "2026-08-30".to_string(),
            reason: RescheduleReason::CupTie,
        };
        let fixtures = &mut game.competitions[0].fixtures;
        let last_round = fixtures.iter_mut().find(|f| f.date == "2026-09-05");
        last_round.unwrap().postponement = Some(moved.clone());

        begin_at(&mut game, "x");

        let marks: Vec<&Postponement> = game
            .competitions
            .iter()
            .flat_map(|competition| &competition.fixtures)
            .filter_map(|fixture| fixture.postponement.as_ref())
            .collect();
        assert_eq!(marks, [&moved]);
    }

    /// Given a world whose only league begins after the career opens
    /// When its missed days are played
    /// Then the game is as it was, no statistics are added, and no day is counted
    #[test]
    fn a_career_that_missed_no_match_is_left_as_it_was() {
        let mut game = world(vec![league("Autumn League", &NOT_BEGUN, "2026-09-19")]);
        let before = crate::wire::truthful_value(&game).unwrap();
        let mut days = 0;

        let rows = play_missed_days(
            &mut game,
            StatsState::default(),
            Mode::CareerStart,
            &mut |_| days += 1,
        );

        assert!(crate::wire::truthful_value(&game).unwrap() == before);
        assert!(rows.team_matches().len() == 0 && rows.player_matches().len() == 0);
        assert_eq!(days, 0);
    }
}
