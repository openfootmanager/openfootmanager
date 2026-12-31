//! Renewing a cup the day its edition is finished.
//!
//! The rollover renews every competition together, when the user's league ends. A cup is not the
//! user's league: its last tie can be played long before the rollover, or, when the calendar
//! postpones a tie past the league's last round, after it. Waiting for the rollover left the first
//! idle for months and the second a whole rollover late. So a finished cup is archived and
//! renewed by the same rule the rollover uses, but on its own day: the day its next edition is
//! four weeks from starting. Until then the finished bracket stays where the player can see who
//! won; renewing on the day of the final would replace it with the next edition at once.
//!
//! A domestic or regional cup keeps its entrants. A continental cup's field comes from the domestic
//! results of several countries. The rollover fills it when all of them have finished their season
//! by then; when one is still playing, or the cup itself is, it is filled here from the last season
//! each has finished. A league needs its whole pyramid finished, so it is renewed elsewhere
//! (`end_of_season::closing`).

use domain::date::{Day, Moment};
use domain::league::{CompetitionFormat, CompetitionScope, CompetitionType, League};
use log::{debug, warn};

use crate::edition_archive::archive_completed_edition;
use crate::end_of_season::{
    field_from_last_finished, is_cup_edition_finished, refresh_user_competition_scope,
    season_calendar::{BREAK_DAYS, next_edition},
};
use crate::game::Game;

pub(crate) fn is_continental_cup(competition: &League) -> bool {
    competition.kind == CompetitionType::ContinentalClub
        && competition.scope == CompetitionScope::Continental
}

fn is_domestic_cup(competition: &League) -> bool {
    competition.kind == CompetitionType::Cup
        && matches!(
            competition.scope,
            CompetitionScope::Domestic | CompetitionScope::Regional
        )
}

/// Whether the day loop renews this cup once its edition has finished. A cup with no configured
/// start (month 0), or with nothing drawn yet, is left to the rollover.
pub(crate) fn is_renewed_by_the_day(competition: &League) -> bool {
    (is_domestic_cup(competition) || is_continental_cup(competition))
        && matches!(
            competition.rules.format,
            CompetitionFormat::Knockout | CompetitionFormat::GroupAndKnockout
        )
        && !competition.fixtures.is_empty()
        && competition.season_start_month != 0
}

/// Whether the cup's next edition is due to start within the shared break.
fn next_edition_is_near(
    cup: &League,
    clock: &crate::clock::GameClock,
    today_start: Moment,
    earliest_start: Moment,
) -> bool {
    next_edition(cup, clock, today_start).start <= earliest_start
}

/// Archives and renews every cup whose edition finished and whose next edition is near, and returns how many it renewed. A cup
/// whose edition cannot be archived is left as it is: renewing it would lose the edition.
pub(crate) fn renew_finished_cups(game: &mut Game, today: &str) -> usize {
    let Some(day) = Day::parse_lenient(today) else {
        return 0;
    };
    let Some(after_break) = day.checked_add_days(BREAK_DAYS) else {
        return 0;
    };
    let today_start = day.midnight();
    let earliest_start = after_break.midnight();
    let mut renewed = 0;
    let mut drew_a_new_field = false;
    for index in 0..game.competitions.len() {
        let cup = &game.competitions[index];
        if !is_renewed_by_the_day(cup)
            || !is_cup_edition_finished(cup)
            || !next_edition_is_near(cup, &game.clock, today_start, earliest_start)
        {
            continue;
        }
        if let Err(failure) = archive_completed_edition(&mut game.edition_archive, cup) {
            warn!(
                "[cup-renewal] {} season {} not renewed, its edition cannot be archived: {failure:?}",
                cup.id, cup.season
            );
            continue;
        }
        let edition = next_edition(cup, &game.clock, earliest_start);
        let next_field = is_continental_cup(cup)
            .then(|| field_from_last_finished(game, cup))
            .filter(|field| field.len() >= 2);
        let cup = &mut game.competitions[index];
        if let Some(field) = next_field {
            cup.participant_ids = field;
            drew_a_new_field = true;
        }
        debug!(
            "[cup-renewal] {} season {} finished on {today}; renewing as season {}",
            cup.id, cup.season, edition.season
        );
        match cup.rules.format {
            CompetitionFormat::Knockout => {
                crate::schedule::regenerate_knockout_for_season(cup, edition.season, edition.start)
            }
            CompetitionFormat::GroupAndKnockout => {
                crate::group_stage::regenerate_for_season(cup, edition.season, edition.start.day())
            }
            CompetitionFormat::LeagueTable => continue,
        }
        renewed += 1;
    }
    if drew_a_new_field {
        refresh_user_competition_scope(game);
    }
    renewed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::GameClock;
    use crate::competition_test_support::{cup, group_cup};

    use domain::league::{Berth, BerthRule, FixtureStatus};
    use domain::manager::Manager;

    fn game_with(competitions: Vec<League>) -> Game {
        let manager = Manager::new(
            "m".into(),
            "A".into(),
            "B".into(),
            "1980-01-01".into(),
            "ENG".into(),
        );
        let clock = GameClock::new(Day::from_ymd(2033, 5, 20).unwrap().noon().into());
        let mut game = Game::new(clock, manager, vec![], vec![], vec![], vec![]);
        game.competitions = competitions;
        game
    }

    /// Given an unpadded date, when renewal is due, then the new cup waits the full four weeks.
    #[test]
    fn an_unpadded_date_still_starts_the_full_break() {
        let mut game = game_with(vec![september_cup()]);
        assert_eq!(renew_finished_cups(&mut game, "2034-8-10"), 1);
        assert_eq!(game.competitions[0].fixtures[0].date, "2034-09-07");
    }

    /// Given the last possible day, when a break would overflow, then no edition is archived.
    #[test]
    fn an_impossible_break_leaves_the_cup_alone() {
        let mut game = game_with(vec![september_cup()]);
        assert_eq!(renew_finished_cups(&mut game, &Day::MAX.to_iso()), 0);
        assert!(game.edition_archive.is_empty());
    }

    /// A finished cup whose next edition starts on 1 September 2034.
    fn september_cup() -> League {
        let mut finished = cup(8);
        finished.season = 2033;
        finished.season_start_month = 9;
        finished.season_start_day = 1;
        finished
    }

    /// Given a finished domestic cup whose next edition is four weeks from starting,
    /// When the day ends,
    /// Then its edition is archived with its champion and the cup starts its next edition.
    #[test]
    fn a_finished_cup_renews_when_its_next_edition_is_near() {
        let mut game = game_with(vec![september_cup()]);

        let renewed = renew_finished_cups(&mut game, "2034-08-10");

        assert_eq!(renewed, 1);
        let next = &game.competitions[0];
        assert!(next.season > 2033, "a new edition");
        assert!(!next.fixtures.is_empty());
        assert!(
            next.fixtures
                .iter()
                .all(|f| f.status == FixtureStatus::Scheduled)
        );
        let [edition] = game.edition_archive.as_slice() else {
            panic!("the finished edition is archived once");
        };
        assert_eq!(
            (edition.competition_id.as_str(), edition.season),
            (next.id.as_str(), 2033)
        );
    }

    /// Given a finished cup whose next edition is months away, When the day ends, Then the
    /// finished bracket stays: the player can still see who won it.
    #[test]
    fn a_finished_cup_keeps_its_bracket_until_the_next_edition_is_near() {
        let mut game = game_with(vec![september_cup()]);

        assert_eq!(renew_finished_cups(&mut game, "2034-05-20"), 0);

        assert_eq!(game.competitions[0].season, 2033);
        assert!(
            game.competitions[0]
                .fixtures
                .iter()
                .all(|f| f.status == FixtureStatus::Completed)
        );
        assert!(game.edition_archive.is_empty());
    }

    /// Given a cup with no configured start, When the day ends, Then it is left to the rollover.
    #[test]
    fn a_cup_with_no_configured_start_waits_for_the_rollover() {
        let mut unscheduled = cup(8);
        unscheduled.season_start_month = 0;
        let mut game = game_with(vec![unscheduled]);

        assert_eq!(renew_finished_cups(&mut game, "2034-08-10"), 0);
    }

    /// Given a cup that has just been renewed, When the next day ends, Then it is not renewed (or
    /// archived) again.
    #[test]
    fn a_renewed_cup_is_not_renewed_twice() {
        let mut game = game_with(vec![september_cup()]);
        renew_finished_cups(&mut game, "2034-08-10");
        let once = serde_json::to_string(&game.competitions).unwrap();

        let again = renew_finished_cups(&mut game, "2034-08-11");

        assert_eq!(again, 0);
        assert_eq!(serde_json::to_string(&game.competitions).unwrap(), once);
        assert_eq!(game.edition_archive.len(), 1);
    }

    /// Given a cup with a tie still to play, When the day ends, Then it is left alone.
    #[test]
    fn a_cup_with_a_tie_to_play_is_not_renewed() {
        let mut unfinished = september_cup();
        unfinished.fixtures[0].status = FixtureStatus::Scheduled;
        unfinished.fixtures[0].result = None;
        let mut game = game_with(vec![unfinished]);

        assert_eq!(renew_finished_cups(&mut game, "2034-08-10"), 0);
        assert!(game.edition_archive.is_empty());
    }

    /// Given a finished group-and-knockout cup whose next edition is near, When the day ends,
    /// Then it renews with fresh groups.
    #[test]
    fn a_finished_group_cup_renews_with_fresh_groups() {
        let mut group = group_cup();
        group.season = 2033;
        group.season_start_month = 9;
        group.season_start_day = 1;
        let mut game = game_with(vec![group]);

        assert_eq!(renew_finished_cups(&mut game, "2034-08-10"), 1);
        assert!(
            game.competitions[0]
                .groups
                .iter()
                .flat_map(|group| &group.standings)
                .all(|row| row.played == 0)
        );
    }

    /// A top division of the 2034 season with a match still to play, led by the last of `clubs`.
    fn division_in_play(id: &str, clubs: &[String]) -> League {
        let start = Day::from_ymd(2034, 9, 1).unwrap().midnight();
        let mut league = crate::schedule::generate_league(id, 2034, clubs, start);
        league.id = id.into();
        league.country_id = Some(id.into());
        league.region_id = Some("everywhere".into());
        league.scope = CompetitionScope::Domestic;
        league.standings = table_led_by(clubs.iter().rev());
        league
    }

    fn table_led_by<'a>(
        clubs: impl Iterator<Item = &'a String>,
    ) -> Vec<domain::league::StandingEntry> {
        clubs
            .zip((0..30).rev())
            .map(|(id, points)| {
                let mut row = domain::league::StandingEntry::new(id.clone());
                row.points = points;
                row.played = 10;
                row
            })
            .collect()
    }

    fn six_clubs(country: &str) -> Vec<String> {
        (1..=6).map(|n| format!("{country}-{n}")).collect()
    }

    /// Given a finished continental cup four weeks from opening, fed by a country in the middle of
    ///       a season and by one whose season has just ended
    /// When the day ends
    /// Then the first sends the top four of its last finished season, the second those of the one
    ///      that has ended.
    #[test]
    fn a_continental_cup_is_filled_from_final_tables() {
        let mut continental = september_cup();
        continental.kind = CompetitionType::ContinentalClub;
        continental.scope = CompetitionScope::Continental;
        continental.required_region_ids = vec!["everywhere".into()];
        let (playing, ended) = (six_clubs("br"), six_clubs("eng"));
        let in_play = division_in_play("br", &playing);
        let mut finished = division_in_play("eng", &ended);
        for fixture in &mut finished.fixtures {
            fixture.status = FixtureStatus::Completed;
        }
        let mut game = game_with(vec![continental, in_play, finished]);
        game.edition_archive
            .push(domain::edition_archive::CompletedEdition {
                competition_id: "br".into(),
                season: 2033,
                completed_on: "2033-12-05".into(),
                champion_id: "br-1".into(),
                participant_ids: playing.clone(),
                standings: table_led_by(playing.iter()),
                groups: vec![],
                knockout_rounds: vec![],
                fixtures: vec![],
            });

        assert_eq!(renew_finished_cups(&mut game, "2034-08-10"), 1);

        let cup = &game.competitions[0];
        let mut field = cup.participant_ids.clone();
        field.sort();
        let expected = [
            "br-1", "br-2", "br-3", "br-4", "eng-3", "eng-4", "eng-5", "eng-6",
        ];
        assert_eq!(field, expected);
        assert_eq!((cup.season, cup.fixtures.is_empty()), (2034, false));
    }

    /// A finished cup of eight whose next edition opens on `opens_in_september` 2034.
    fn continental_cup(id: &str, priority: u32, opens_in_september: u8) -> League {
        let mut continental = september_cup();
        continental.id = id.into();
        for fixture in &mut continental.fixtures {
            fixture.competition_id = id.into();
        }
        continental.kind = CompetitionType::ContinentalClub;
        continental.scope = CompetitionScope::Continental;
        continental.priority = priority;
        continental.season_start_day = opens_in_september;
        continental
    }

    /// Two continental cups, of which `first` was drawn on 4 August and the other opens on 20
    /// September. The top two of England's finished table, eng-6 and eng-5, and its cup winner go to
    /// the Champions Cup, and eng-4 and eng-3 to the Europa Cup. The cup was won by eng-4 on 12
    /// August.
    fn one_cup_drawn_before_a_cup_final(first: &str) -> Game {
        let opens = |id: &str| if id == first { 1 } else { 20 };
        let berth = |target: &str, rule: BerthRule| Berth {
            target: target.into(),
            rule,
            fallback_to: None,
        };
        let mut league = division_in_play("eng", &six_clubs("eng"));
        for fixture in &mut league.fixtures {
            fixture.status = FixtureStatus::Completed;
        }
        league.berths = vec![
            berth("champions", BerthRule::PositionRange { from: 1, to: 2 }),
            berth("europa", BerthRule::PositionRange { from: 3, to: 4 }),
        ];
        let mut national = League::new("eng-cup".into(), "Cup".into(), 2034, &[]);
        national.kind = CompetitionType::Cup;
        national.scope = CompetitionScope::Domestic;
        national.berths = vec![berth("champions", BerthRule::CupWinner)];
        let mut game = game_with(vec![
            continental_cup("champions", 0, opens("champions")),
            continental_cup("europa", 1, opens("europa")),
            league,
            national,
        ]);
        assert_eq!(renew_finished_cups(&mut game, "2034-08-04"), 1);
        game.edition_archive
            .push(domain::edition_archive::CompletedEdition {
                competition_id: "eng-cup".into(),
                season: 2033,
                completed_on: "2034-08-12".into(),
                champion_id: "eng-4".into(),
                participant_ids: vec![],
                standings: vec![],
                groups: vec![],
                knockout_rounds: vec![],
                fixtures: vec![],
            });
        game
    }

    /// The same with the other cup drawn too, on 23 August.
    fn two_cups_drawn_around_a_cup_final(first: &str) -> Game {
        let mut game = one_cup_drawn_before_a_cup_final(first);
        assert_eq!(renew_finished_cups(&mut game, "2034-08-23"), 1);
        game
    }

    fn sorted_field(game: &Game, id: &str) -> Vec<String> {
        let mut field = game.competition_by_id(id).unwrap().participant_ids.clone();
        field.sort();
        field
    }

    /// Given a career that follows England's league only, and a user whose club has qualified for a
    ///       continental cup
    /// When the cup is drawn
    /// Then the career follows the cup too, and the region it is played in.
    #[test]
    fn the_users_club_follows_a_continental_cup_it_is_drawn_into() {
        let mut league = division_in_play("eng", &six_clubs("eng"));
        for fixture in &mut league.fixtures {
            fixture.status = FixtureStatus::Completed;
        }
        let mut continental = continental_cup("champions", 0, 1);
        continental.required_region_ids = vec!["everywhere".into()];
        let mut game = game_with(vec![continental, league]);
        game.manager.team_id = Some("eng-6".into());
        game.active_competition_ids = vec!["eng".into()];
        game.active_region_ids = vec!["england".into()];

        assert_eq!(renew_finished_cups(&mut game, "2034-08-04"), 1);

        assert!(sorted_field(&game, "champions").contains(&"eng-6".to_string()));
        assert_eq!(game.active_competition_ids, ["eng", "champions"]);
        assert!(game.active_region_ids.contains(&"everywhere".to_string()));
    }

    /// Given a club already drawn into the Europa Cup that then wins its national cup
    /// When the Champions Cup is drawn 19 days later
    /// Then it stays in the Europa Cup only: no club plays in both.
    #[test]
    fn a_club_drawn_into_one_continental_cup_is_not_drawn_into_another() {
        let game = two_cups_drawn_around_a_cup_final("europa");

        assert_eq!(sorted_field(&game, "europa"), ["eng-3", "eng-4"]);
        assert_eq!(sorted_field(&game, "champions"), ["eng-5", "eng-6"]);
    }

    /// Given a club that wins its national cup after it is drawn into a Europa Cup of two clubs, and
    ///       the Europa Cup's only match played on 1 September
    /// When the Champions Cup of that season is drawn on 4 October
    /// Then the club is not in it: it has played its continental season.
    #[test]
    fn a_club_is_not_drawn_into_a_second_continental_cup_when_its_first_is_over() {
        let mut game = one_cup_drawn_before_a_cup_final("europa");
        for cup in &mut game.competitions {
            match cup.id.as_str() {
                "champions" => (cup.season_start_month, cup.season_start_day) = (11, 1),
                "europa" => cup.fixtures[0].status = FixtureStatus::Completed,
                _ => {}
            }
        }
        assert!(is_cup_edition_finished(
            game.competition_by_id("europa").unwrap()
        ));

        assert_eq!(renew_finished_cups(&mut game, "2034-10-04"), 1);

        assert_eq!(sorted_field(&game, "europa"), ["eng-3", "eng-4"]);
        assert_eq!(sorted_field(&game, "champions"), ["eng-5", "eng-6"]);
    }

    /// Given a club that wins its national cup after the Champions Cup has been drawn without it
    /// When the Europa Cup is drawn
    /// Then it takes the place its league finish earned there: it is not left without a cup.
    #[test]
    fn a_club_too_late_for_one_continental_cup_takes_its_place_in_the_next() {
        let game = two_cups_drawn_around_a_cup_final("champions");

        assert_eq!(sorted_field(&game, "champions"), ["eng-5", "eng-6"]);
        assert_eq!(sorted_field(&game, "europa"), ["eng-3", "eng-4"]);
    }

    /// Given a finished World Cup, When the day ends, Then it is not renewed: the rollover stages it.
    #[test]
    fn a_world_cup_is_left_to_the_rollover() {
        let mut world_cup = september_cup();
        world_cup.kind = CompetitionType::InternationalNation;
        world_cup.scope = CompetitionScope::International;
        let mut game = game_with(vec![world_cup]);

        assert_eq!(renew_finished_cups(&mut game, "2034-08-10"), 0);
        assert!(game.edition_archive.is_empty());
    }

    /// Given a finished domestic knockout that is not a cup (a friendly tournament), When the day
    /// ends, Then it is not renewed: only cups are.
    #[test]
    fn a_friendly_tournament_is_not_a_cup_and_is_not_renewed() {
        let mut tournament = september_cup();
        tournament.kind = CompetitionType::FriendlyCup;
        tournament.scope = CompetitionScope::Domestic;
        let mut game = game_with(vec![tournament]);

        assert_eq!(renew_finished_cups(&mut game, "2034-08-10"), 0);
    }

    /// Given a finished cup whose next edition starts on 1 September, When the day ends on 4 August
    /// (28 days before) and on 3 August (29 days before), Then it renews on the first and not the
    /// second: the four-week lead time is exact.
    #[test]
    fn a_cup_renews_on_the_exact_day_its_four_week_lead_begins() {
        let mut too_early = game_with(vec![september_cup()]);
        assert_eq!(renew_finished_cups(&mut too_early, "2034-08-03"), 0);

        let mut on_time = game_with(vec![september_cup()]);
        assert_eq!(renew_finished_cups(&mut on_time, "2034-08-04"), 1);
    }

    /// Given a finished cup whose next edition is near, When the world's day is processed,
    /// Then the cup has started its next edition: the hook is wired into the day.
    #[test]
    fn processing_a_day_renews_a_finished_cup_whose_next_edition_is_near() {
        let mut game = game_with(vec![september_cup()]);
        game.clock = GameClock::new(Day::from_ymd(2034, 8, 10).unwrap().noon().into());

        crate::turn::process_day(&mut game);

        assert!(game.competitions[0].season > 2033, "the cup was renewed");
        assert_eq!(game.edition_archive.len(), 1);
    }
}
