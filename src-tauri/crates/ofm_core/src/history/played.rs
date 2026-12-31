//! The last seasons before a career, played by the match engine. Each is played on its own copy of
//! the world as it was built, by the squads, in the divisions and under the managers of the opening
//! day: nobody knows the ones of the time. No season reads another.

use crate::career::settle_calendar_from;
use crate::catchup::is_national_team_competition;
use crate::clock::GameClock;
use crate::game::Game;
use crate::morale::NEUTRAL_MORALE;
use crate::stable_hash::stable_hash;
use crate::turn::missed_days::{next_unplayed_day, play_past_season};
use domain::date::Day;
use domain::player::{Player, PlayerMoraleCore};

/// How long after 1 July of its year a season can last. A calendar with a match later than that is
/// one that never ends.
const LONGEST_SEASON_DAYS: i64 = 500;

/// How many threads the matches of a day may use. The seasons are spread over threads already.
const MATCH_THREADS: usize = 1;

/// A copy of `world` that has played its season of `year`: every match of its leagues and cups. The
/// cups have the clubs they open the career with.
///
/// Nobody trained, rested or was hurt between the matches, and nobody aged or changed club.
pub fn play_on_a_copy(world: &Game, year: i32) -> Game {
    let mut copy = world.clone();
    set_back(&mut copy, year);
    let end = copy.clock.today().add_days(LONGEST_SEASON_DAYS);
    if let Some(first) = next_unplayed_day(&copy, None, end) {
        settle_calendar_from(&mut copy, first);
        play_past_season(&mut copy, first..end, MATCH_THREADS);
    }
    copy
}

/// Turns `copy` into the same world on 1 July of `year`, with that season's calendars.
fn set_back(copy: &mut Game, year: i32) {
    // Dice of its own for each season: two of them can hold the same match on the same day.
    let past = stable_hash(b"history/played", copy.seed);
    copy.seed = stable_hash(&year.to_be_bytes(), past);
    copy.competitions
        .retain(|competition| !is_national_team_competition(competition));
    copy.national_teams.clear();
    // Nobody follows this season. An empty list would follow all of it, with an article per match.
    copy.active_competition_ids = vec!["none".to_string()];

    let first_of_july = Day::from(domain::age::season_midpoint(year));
    copy.clock = GameClock::at(first_of_july.noon());
    let opening = copy.clock.current_date;
    crate::world::rebuild_competitions_for_management_date(copy, opening);

    // A side is picked by its players' own positions, which a career settles as it begins.
    crate::player_identity::upgrade_game_player_identities(copy);
    copy.players.iter_mut().for_each(make_ready);
    for team in &mut copy.teams {
        team.form.clear();
    }
}

/// Puts `player` in the shape of someone who starts a season. The world's own shape is of its opening
/// day, when somebody can be out for months.
fn make_ready(player: &mut Player) {
    player.reset_season_totals();
    player.league_stats_by_competition.clear();
    player.condition = 100;
    player.morale = NEUTRAL_MORALE;
    player.morale_core = PlayerMoraleCore::default();
    player.injury = None;
}

#[cfg(test)]
mod tests {
    use super::play_on_a_copy;
    use crate::career::StartPhase;
    use crate::competition_completion::verify_completed_edition;
    use crate::game::Game;
    use crate::history::career_tests::{START_YEAR, built, club_of, everything_in, small_world};
    use crate::player_identity::upgrade_game_player_identities;
    use crate::schedule::league_table_legs;
    use domain::league::CompetitionType;
    use domain::player::PlayerAttributes;

    const LAST_SEASON: i32 = START_YEAR - 1;

    /// The world a career of 2033 opens in, with no past and no club chosen yet.
    fn world() -> Game {
        built(small_world(), 0, StartPhase::SeasonStart)
    }

    /// Given a world with leagues, state championships, national cups and a continental cup
    /// When its last season is played on a copy
    /// Then every league and every cup was played to its end, each match by the engine, and the
    ///      world is what it was
    #[test]
    fn every_match_of_a_past_season_is_played_and_the_world_is_left_alone() {
        let world = world();
        let before = everything_in(&world);

        let played = play_on_a_copy(&world, LAST_SEASON);

        for kind in [
            CompetitionType::League,
            CompetitionType::Cup,
            CompetitionType::ContinentalClub,
        ] {
            let mut competitions = played.competitions.iter();
            assert!(
                competitions.any(|competition| competition.kind == kind),
                "no {kind:?}"
            );
        }
        for competition in &played.competitions {
            let id = &competition.id;
            assert_eq!(competition.season, LAST_SEASON as u32, "{id}");
            let legs = league_table_legs(competition);
            let completed = verify_completed_edition(competition, Some(legs));
            assert!(completed.is_ok(), "{id}: {completed:?}");
            for fixture in &competition.fixtures {
                let result = fixture.result.as_ref();
                let report = result.and_then(|result| result.report.as_ref());
                let report = report.unwrap_or_else(|| panic!("{id} on {}", fixture.date));
                assert!(report.events.is_empty(), "the bulk of its memory");
            }
        }
        assert!(everything_in(&world) == before, "the world has changed");
    }

    /// Who a player is, where he plays and how good he is.
    type Facts<'a> = (
        &'a str,
        Option<&'a str>,
        &'a str,
        u8,
        u8,
        &'a PlayerAttributes,
    );

    fn facts_of(game: &Game) -> Vec<Facts<'_>> {
        game.players
            .iter()
            .map(|player| {
                (
                    player.id.as_str(),
                    player.team_id.as_deref(),
                    player.date_of_birth.as_str(),
                    player.ovr,
                    player.potential,
                    &player.attributes,
                )
            })
            .collect()
    }

    /// Given a world with a club of eleven players, so few that a kick-off in a career would sign
    ///       some of the free agents
    /// When its last season is played on a copy
    /// Then every player is at the club he was at, and as good as he was
    #[test]
    fn nobody_changes_club_or_ages_in_a_past_season() {
        let mut world = world();
        let club = club_of(&world, "ENG");
        for released in world
            .players
            .iter_mut()
            .filter(|player| player.team_id.as_ref() == Some(&club))
            .skip(11)
        {
            released.team_id = None;
        }
        // Settling the players' positions rates some of them anew, as it does when a career begins.
        upgrade_game_player_identities(&mut world);

        let played = play_on_a_copy(&world, LAST_SEASON);

        assert!(facts_of(&played) == facts_of(&world));
    }
}
