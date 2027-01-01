//! Which table a league shows between the last match of one season and the first of the next.

use domain::date::Day;
use domain::edition_archive::CompletedEdition;
use domain::league::League;

use super::world_year::DAYS_IN_A_YEAR;
use super::{domestic_division, season_has_started};
use crate::edition_archive::latest_edition_before;
use crate::promotion::{Direction, TableZones};
use crate::season_context::league_opens_on;
use crate::world::ladder::{division_order, is_ladder_table};

/// A league's last finished season, for as long as its new one has no result.
#[derive(Debug)]
pub struct FinalTable<'a> {
    pub edition: &'a CompletedEdition,
    /// The league `edition` was a season of.
    pub competition: &'a League,
    pub new_season_starts_on: String,
}

/// The final table `competition` shows today, or `None` when it shows its own. A league is renewed
/// the evening it ends, so without this its table is empty until the new season kicks off.
///
/// The two halves of a split season are two leagues with the same clubs. Both show the table of
/// the half that ended last, until either of them has a result. Cups show their own draw.
pub fn final_table_on_show<'a>(
    competition: &League,
    competitions: &'a [League],
    archive: &'a [CompletedEdition],
) -> Option<FinalTable<'a>> {
    let halves = halves_of(competition, competitions);
    if halves.iter().any(|half| season_has_started(half)) {
        return None;
    }
    let new_season_starts_on = halves
        .iter()
        .filter_map(|half| league_opens_on(half))
        .min()?;
    let opens = Day::parse_strict(&new_season_starts_on)?;
    let (competition, edition) = halves
        .iter()
        .filter_map(|half| Some((*half, last_season(half, opens, archive)?)))
        .max_by(|(_, one), (_, other)| one.completed_on.cmp(&other.completed_on))?;
    Some(FinalTable {
        edition,
        competition,
        new_season_starts_on,
    })
}

/// The leagues of `competition`'s division: itself alone, or the two halves of a split season. None
/// for a cup.
fn halves_of<'a>(competition: &League, competitions: &'a [League]) -> Vec<&'a League> {
    let Some(division) = domestic_division(competition) else {
        return Vec::new();
    };
    competitions
        .iter()
        .filter(|other| other.country_id == competition.country_id)
        .filter(|other| domestic_division(other).as_ref() == Some(&division))
        .collect()
}

/// The season before the one that opens on `opens`. An edition that ended more than a year before
/// is older than that: the league missed a season, or the career kept nothing of it. The numbers do
/// not say, since an old save's seasons go from 3 to the calendar year (`season_calendar`).
fn last_season<'a>(
    league: &League,
    opens: Day,
    archive: &'a [CompletedEdition],
) -> Option<&'a CompletedEdition> {
    let edition = latest_edition_before(archive, &league.id, league.season)?;
    let ended = Day::parse_strict(&edition.completed_on)?;
    (opens.days_since(ended) <= DAYS_IN_A_YEAR).then_some(edition)
}

/// The league whose table is `club`'s own today: the one it finished in while that final table is
/// on show, and otherwise `own`, the league it plays in. A club that went up or down is in another
/// division from the evening the season ends.
pub fn clubs_table_on_show<'a>(
    club: &str,
    own: Option<&'a League>,
    competitions: &'a [League],
    archive: &[CompletedEdition],
) -> Option<&'a League> {
    let finished_in = |league: &&League| {
        final_table_on_show(league, competitions, archive)
            .is_some_and(|table| table.edition.participant_ids.iter().any(|id| id == club))
    };
    let has_a_result = |league| {
        let mut halves = halves_of(league, competitions).into_iter();
        halves.any(season_has_started)
    };
    if own.is_some_and(|league| has_a_result(league) || finished_in(&league)) {
        return own;
    }
    competitions.iter().find(finished_in).or(own)
}

impl FinalTable<'_> {
    /// The places whose clubs went up or down, read from the divisions those clubs are in now.
    pub(crate) fn zones(&self, competitions: &[League]) -> TableZones {
        let ranked = division_order(competitions);
        let mut zones = TableZones::default();
        for (index, row) in self.edition.standings.iter().enumerate() {
            let club = &row.team_id;
            if self.competition.participant_ids.contains(club) {
                continue;
            }
            let Some(&(_, joined)) = ranked.iter().find(|(_, league)| {
                is_ladder_table(league) && league.participant_ids.contains(club)
            }) else {
                continue;
            };
            match Direction::between(self.competition, joined, &ranked) {
                Direction::Up => zones.promotion.push(index + 1),
                Direction::Down => zones.relegation.push(index + 1),
            }
        }
        zones
    }
}

#[cfg(test)]
pub(crate) mod test_support {
    use super::*;
    use crate::competition_test_support::table;
    use crate::edition_archive::archive_completed_edition;
    use crate::schedule::build_round_robin_fixtures_with;
    use domain::competition_calendar::CalendarMetadata;
    use domain::date::Day;
    use domain::league::FixtureCompetition;

    /// A league that finished its 2033 season, as the archive keeps it.
    pub(crate) fn finished(id: &str, completed_on: &str) -> CompletedEdition {
        let mut league = table(4, 2);
        league.id = id.into();
        for fixture in &mut league.fixtures {
            fixture.competition_id = id.into();
        }
        league.calendar = Some(CalendarMetadata {
            league_legs: Some(2),
            ..Default::default()
        });
        let mut archive = Vec::new();
        archive_completed_edition(&mut archive, &league).expect("a finished league");
        let mut edition = archive.remove(0);
        edition.completed_on = completed_on.into();
        edition
    }

    /// The season after `edition`, drawn up and not played.
    pub(crate) fn renewed(edition: &CompletedEdition, opens: (i32, u32, u32)) -> League {
        let (year, month, day) = opens;
        let mut league = League::new(
            edition.competition_id.clone(),
            edition.competition_id.clone(),
            edition.season + 1,
            &edition.participant_ids,
        );
        league.fixtures = build_round_robin_fixtures_with(
            &league.id,
            &league.participant_ids,
            Day::from_ymd(year, month, day).expect("a date"),
            FixtureCompetition::League,
            2,
            7,
        );
        league
    }
}

#[cfg(test)]
mod tests {
    use super::test_support::{finished, renewed};
    use super::*;
    use domain::league::{
        CompetitionFormat, CompetitionType, Fixture, FixtureCompetition, FixtureStatus,
    };

    const OPENS: (i32, u32, u32) = (2034, 4, 15);

    fn shown(table: Option<FinalTable>) -> Option<(String, u32, String)> {
        table.map(|table| {
            (
                table.edition.competition_id.clone(),
                table.edition.season,
                table.new_season_starts_on,
            )
        })
    }

    /// Given a league that ended its season and was renewed the same evening
    /// When its table is asked for before the new season kicks off
    /// Then it is last season's, with the date of the new season's first match.
    #[test]
    fn a_renewed_league_shows_its_final_table_and_the_new_seasons_first_date() {
        let archive = [finished("br-d1", "2033-12-04")];
        let competitions = [renewed(&archive[0], OPENS)];

        let table = final_table_on_show(&competitions[0], &competitions, &archive);

        assert_eq!(
            shown(table),
            Some(("br-d1".into(), 2033, "2034-04-15".into()))
        );
    }

    /// Given a renewed league whose last season is archived
    /// When the first match of the new season has been played
    /// Then it shows its own table again.
    #[test]
    fn the_first_result_of_the_new_season_brings_its_table_back() {
        let archive = [finished("br-d1", "2033-12-04")];
        let mut competitions = [renewed(&archive[0], OPENS)];
        competitions[0].fixtures[0].status = FixtureStatus::Completed;

        let table = final_table_on_show(&competitions[0], &competitions, &archive);

        assert_eq!(shown(table), None);
    }

    /// Given a renewed league whose last season is archived
    /// When a friendly of the new season has been played
    /// Then last season's table stays: the new season has no result.
    #[test]
    fn a_friendly_does_not_bring_the_new_table_back() {
        let archive = [finished("br-d1", "2033-12-04")];
        let mut competitions = [renewed(&archive[0], OPENS)];
        competitions[0].fixtures.push(Fixture {
            date: "2034-04-01".into(),
            competition: FixtureCompetition::Friendly,
            status: FixtureStatus::Completed,
            ..Default::default()
        });

        let table = final_table_on_show(&competitions[0], &competitions, &archive);

        assert_eq!(
            shown(table),
            Some(("br-d1".into(), 2033, "2034-04-15".into()))
        );
    }

    /// Given an old save that numbered its seasons 1, 2 and 3, and whose next one is 2034
    /// When the table is asked for before the new season kicks off
    /// Then it is that of season 3, which ended the winter before.
    #[test]
    fn a_save_that_counted_its_seasons_shows_the_last_of_them() {
        let mut third = finished("br-d1", "2033-12-04");
        third.season = 3;
        let mut second = finished("br-d1", "2032-12-04");
        second.season = 2;
        let mut league = renewed(&third, OPENS);
        league.season = 2034;
        let competitions = [league];
        let archive = [second, third];

        let table = final_table_on_show(&competitions[0], &competitions, &archive);

        assert_eq!(shown(table), Some(("br-d1".into(), 3, "2034-04-15".into())));
    }

    /// Given a career that kept nothing of a league's last season, only an older one
    /// When its table is asked for before the new season kicks off
    /// Then it shows its own table: an older season is not last season's.
    #[test]
    fn a_league_whose_last_season_was_not_kept_shows_its_own_table() {
        let mut older = finished("br-d1", "2032-12-04");
        older.season = 2032;
        let mut league = renewed(&older, OPENS);
        league.season = 2034;
        let competitions = [league];

        let archive = [older];
        let table = final_table_on_show(&competitions[0], &competitions, &archive);

        assert_eq!(shown(table), None);
    }

    /// Given the two halves of a split season, both renewed after the second half ended
    /// When either half's table is asked for
    /// Then it is that of the half that ended last, and the new season starts with the first half.
    #[test]
    fn both_halves_show_the_final_table_of_the_half_that_ended_last() {
        let archive = [
            finished("ar-d1-apertura", "2033-06-20"),
            finished("ar-d1-clausura", "2033-12-15"),
        ];
        let competitions = [
            renewed(&archive[0], (2034, 1, 20)),
            renewed(&archive[1], (2034, 7, 20)),
        ];

        for half in &competitions {
            let table = final_table_on_show(half, &competitions, &archive);
            assert_eq!(
                shown(table),
                Some(("ar-d1-clausura".into(), 2033, "2034-01-20".into())),
                "opened at {}",
                half.id
            );
        }
    }

    /// Given the two halves of a split season, both renewed after the second half ended
    /// When the new opening half has played its first match
    /// Then the closing half no longer shows last season's table either.
    #[test]
    fn a_result_in_one_half_ends_last_season_for_both() {
        let archive = [
            finished("ar-d1-apertura", "2033-06-20"),
            finished("ar-d1-clausura", "2033-12-15"),
        ];
        let mut competitions = [
            renewed(&archive[0], (2034, 1, 20)),
            renewed(&archive[1], (2034, 7, 20)),
        ];
        competitions[0].fixtures[0].status = FixtureStatus::Completed;

        let table = final_table_on_show(&competitions[1], &competitions, &archive);

        assert_eq!(shown(table), None);
    }

    /// Given a cup whose last edition is archived and whose new one is drawn
    /// When its table is asked for
    /// Then there is no final table: a cup shows its own draw.
    #[test]
    fn a_cup_shows_its_own_draw() {
        let archive = [finished("cup", "2033-12-04")];
        let mut cup = renewed(&archive[0], OPENS);
        cup.kind = CompetitionType::Cup;
        cup.rules.format = CompetitionFormat::Knockout;
        let competitions = [cup];

        let table = final_table_on_show(&competitions[0], &competitions, &archive);

        assert_eq!(shown(table), None);
    }

    /// The second division's 2033 season, and the three divisions of 2034 after its winner went up
    /// and its last club down.
    fn after_the_exchange() -> (Vec<String>, [CompletedEdition; 1], [League; 3]) {
        let archive = [finished("second", "2033-12-04")];
        let places: Vec<String> = archive[0]
            .standings
            .iter()
            .map(|row| row.team_id.clone())
            .collect();
        let division = |id: &str, priority: u32, clubs: &[String]| League {
            priority,
            fixtures: renewed(&archive[0], OPENS).fixtures,
            ..League::new(id.into(), id.into(), 2034, clubs)
        };
        let competitions = [
            division("first", 1, &[places[0].clone(), "a".into()]),
            division(
                "second",
                2,
                &["b".into(), places[1].clone(), places[2].clone(), "c".into()],
            ),
            division("third", 3, &[places[3].clone(), "d".into()]),
        ];
        (places, archive, competitions)
    }

    /// Given a second division that ended, its winner now in the first and its last club in the third
    /// When the final table's places are marked
    /// Then first place reads as promoted and last place as relegated.
    #[test]
    fn the_final_table_marks_the_clubs_that_changed_division() {
        let (_, archive, competitions) = after_the_exchange();

        let zones = final_table_on_show(&competitions[1], &competitions, &archive)
            .expect("last season's table")
            .zones(&competitions);

        assert_eq!((zones.promotion, zones.relegation), (vec![1], vec![4]));
    }

    /// Given a club that won the second division and is already in the first
    /// When its own table is asked for, before and after the first division's first result
    /// Then it is the second division's, which it finished in, and then the first's.
    #[test]
    fn a_promoted_clubs_table_is_the_one_it_finished_in_until_it_plays() {
        let (places, archive, mut competitions) = after_the_exchange();
        let own_table = |competitions: &[League; 3]| {
            clubs_table_on_show(&places[0], Some(&competitions[0]), competitions, &archive)
                .map(|league| league.id.clone())
        };

        let before = own_table(&competitions);
        competitions[0].fixtures[0].status = FixtureStatus::Completed;
        let after = own_table(&competitions);

        assert_eq!(before.as_deref(), Some("second"));
        assert_eq!(after.as_deref(), Some("first"));
    }

    /// Given the same club, whose new division plays a split season with the closing half listed
    ///       first, and whose old division has yet to kick off
    /// When the opening half has its first result
    /// Then the club's own table is its new division's
    #[test]
    fn a_result_in_the_other_half_gives_a_promoted_club_its_new_table() {
        let (places, archive, [first, second, third]) = after_the_exchange();
        let half = |id: &str| League {
            id: id.into(),
            ..first.clone()
        };
        let mut competitions = [
            half("first-clausura"),
            half("first-apertura"),
            second,
            third,
        ];
        competitions[1].fixtures[0].status = FixtureStatus::Completed;

        let own = clubs_table_on_show(&places[0], Some(&competitions[0]), &competitions, &archive);

        assert_eq!(own.map(|league| league.id.as_str()), Some("first-clausura"));
    }
}
