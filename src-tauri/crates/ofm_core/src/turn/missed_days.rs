//! The days a career missed: the club matches of competitions already under way when it opens are
//! played, a day at a time, as they would have been (#807).
//!
//! The clubs in those competitions train, rest, tire and get hurt between their matches, so the
//! player joins a season with real results and players who have been through it. Everything else a
//! day does (money, contracts, the market, the boards, the staff, events, national teams) belongs
//! to the career, which has not begun.

use std::collections::{BTreeSet, HashSet};
use std::ops::Range;

use chrono::{DateTime, NaiveDate, Utc};
use domain::board::BoardState;
use domain::league::Fixture;
use domain::message::InboxMessage;
use domain::news::NewsArticle;
use domain::stats::StatsState;

use super::calendar_sweep;
use crate::catchup::is_national_team_competition;
use crate::game::Game;
use crate::matchday::is_stranded;
use crate::training::{self, TrainingScope};

/// How far through the missed days the game is. Days, because they are known from the start; the
/// matches are not, since a cup draws its next round as it goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    pub days_played: usize,
    pub days: usize,
}

/// Plays every club match still scheduled on one of `days`, the last of which is the day before
/// `days.end`, and gives the clubs of those competitions the days between. The clock ends where it
/// was, and nothing is played when no match was missed.
///
/// `on_capture` receives the statistics of each match, and `on_progress` is told after each day.
///
/// The usual kick-off gate applies, so a club below the squad floor calls up its academy or signs
/// a free agent.
pub fn play<C, P>(game: &mut Game, days: Range<NaiveDate>, on_capture: &mut C, on_progress: &mut P)
where
    C: FnMut(StatsState),
    P: FnMut(Progress),
{
    let clubs = clubs_with_a_missed_match(game, &days);
    if clubs.is_empty() {
        return;
    }
    let dates: Vec<NaiveDate> = days
        .start
        .iter_days()
        .take_while(|date| *date < days.end)
        .collect();
    let set_aside = SetAside::take(game);
    let time_of_day = set_aside.now.time();
    for (index, date) in dates.iter().enumerate() {
        game.clock.current_date = date.and_time(time_of_day).and_utc();
        play_day(game, &clubs, on_capture);
        on_progress(Progress {
            days_played: index + 1,
            days: dates.len(),
        });
    }
    set_aside.put_back(game);
    // The user's league may have begun in the meantime.
    crate::season_context::refresh_game_context(game);
}

/// One missed day, its steps in the order an ordinary day takes them.
fn play_day<C>(game: &mut Game, clubs: &HashSet<String>, on_capture: &mut C)
where
    C: FnMut(StatsState),
{
    let scope = TrainingScope {
        clubs: Some(clubs),
        // A player's rating describes him on the day the career opens, so training before that day
        // never raises it.
        raises_attributes: false,
    };
    let today = game.clock.current_date.format("%Y-%m-%d").to_string();
    let shown_fixtures = calendar_sweep::shown_bracket_fixtures(game);
    super::play_club_matches_due(game, &today, on_capture);
    // A cup round drawn today may fall on a league match of the same club.
    calendar_sweep::reconcile_calendar(game, &today, &shown_fixtures);
    super::train_clubs(game, scope);
    crate::morale::settle_morale_weekly(game, scope);
    super::progress_injury_recovery(game, scope);
    training::roll_training_injuries_in(game, scope);
}

/// Every club in a competition with a club match still scheduled on one of `days`. A club with a
/// bye has no fixture yet, so the participants count too.
fn clubs_with_a_missed_match(game: &Game, days: &Range<NaiveDate>) -> HashSet<String> {
    let (Some(day_before), Some(last_day)) = (days.start.pred_opt(), days.end.pred_opt()) else {
        return HashSet::new();
    };
    let missed =
        |fixture: &Fixture| is_stranded(fixture, last_day) && !is_stranded(fixture, day_before);
    game.competitions_in_play()
        .iter()
        .filter(|competition| !is_national_team_competition(competition))
        .filter(|competition| competition.fixtures.iter().any(missed))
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

/// What a match writes that the missed days must leave alone, kept out of its reach while they are
/// played. With no board there is no stint a result could be judged for.
struct SetAside {
    now: DateTime<Utc>,
    messages: Vec<InboxMessage>,
    news: Vec<NewsArticle>,
    emitted_events: BTreeSet<String>,
    board: BoardState,
    fan_approval: u8,
}

impl SetAside {
    fn take(game: &mut Game) -> Self {
        Self {
            now: game.clock.current_date,
            messages: std::mem::take(&mut game.messages),
            news: std::mem::take(&mut game.news),
            emitted_events: std::mem::take(&mut game.emitted_events),
            board: std::mem::take(&mut game.board),
            fan_approval: game.manager.fan_approval,
        }
    }

    fn put_back(self, game: &mut Game) {
        game.clock.current_date = self.now;
        game.messages = self.messages;
        game.news = self.news;
        game.emitted_events = self.emitted_events;
        game.board = self.board;
        game.manager.fan_approval = self.fan_approval;
    }
}

#[cfg(test)]
mod tests {
    use super::{Progress, play};
    use crate::game::Game;
    use crate::test_support::{
        club_in_442, game_with_user_at_user, natural_eleven, rated_player, uniform_attributes,
    };
    use chrono::{DateTime, NaiveDate, Utc};
    use domain::league::{
        CompetitionScope, CompetitionType, Fixture, FixtureStatus, League, UnplayedReason,
    };
    use domain::message::InboxMessage;
    use domain::news::{NewsArticle, NewsCategory};
    use domain::player::{Injury, Player, Position};
    use domain::stats::StatsState;
    use std::ops::Range;

    /// The clubs of the league that began a month before the career opens: five rounds are missed.
    const UNDER_WAY: [&str; 4] = ["a", "b", "c", "d"];
    /// The clubs of a league that begins after it.
    const NOT_BEGUN: [&str; 2] = ["x", "y"];
    const DAYS_MISSED: u32 = 31;

    fn date(text: &str) -> NaiveDate {
        NaiveDate::parse_from_str(text, "%Y-%m-%d").unwrap()
    }

    fn noon(text: &str) -> DateTime<Utc> {
        date(text).and_hms_opt(12, 0, 0).unwrap().and_utc()
    }

    /// From the first round of the league under way to the day before the career opens.
    fn missed_days() -> Range<NaiveDate> {
        date("2026-08-01")..date("2026-09-01")
    }

    /// Fifteen seniors, the squad floor's number in each group, with room to grow.
    fn squad(club: &str) -> Vec<Player> {
        let spares = [
            Position::Goalkeeper,
            Position::Defender,
            Position::Midfielder,
            Position::Forward,
        ];
        let mut squad = natural_eleven(&format!("{club}-xi"), club, 65);
        for (index, position) in spares.into_iter().enumerate() {
            squad.push(rated_player(
                &format!("{club}-spare{index}"),
                club,
                position,
                60,
            ));
        }
        for player in &mut squad {
            player.potential = 95;
        }
        squad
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
        let mut players: Vec<Player> = clubs.flat_map(|id| squad(id)).collect();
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
        let mut rows = StatsState::default();
        let mut progress = Vec::new();
        play(
            game,
            missed_days(),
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
                rows.team_matches
                    .iter()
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

    /// Given a manager at one of the clubs under way, with a message, an article and one event
    ///       already announced
    /// When the missed days are played
    /// Then the inbox, the news and the record of what was announced hold those and nothing else
    #[test]
    fn missed_days_send_no_message_and_make_no_news() {
        let mut game = world();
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

        assert_eq!(game.clock.current_date, noon("2026-09-01"));
        assert_eq!(game.clock.start_date, noon("2026-09-01"));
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

    /// Given a cup of the same four clubs whose semi-finals are missed, and whose final is then
    ///       drawn for the day of a league round
    /// When the missed days are played
    /// Then the final is played that day, and no club plays twice on one day
    #[test]
    fn a_cup_draw_never_gives_a_club_two_matches_in_a_day() {
        let mut game = world();
        let mut cup = crate::schedule::generate_knockout_cup(
            "Cup",
            2026,
            &UNDER_WAY.map(String::from),
            noon("2026-08-05"),
            CompetitionType::Cup,
            CompetitionScope::Domestic,
        );
        cup.rules.knockout_round_gap_days = 3;
        for semi_final in &mut cup.fixtures {
            semi_final.date = "2026-08-05".to_string();
        }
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
            &mut |_| {},
            &mut |_| days_lived += 1,
        );

        assert_eq!(days_lived, 0);
        assert!(whole_game(&game) == before);
    }
}
