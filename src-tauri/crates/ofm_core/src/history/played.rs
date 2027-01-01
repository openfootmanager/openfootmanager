//! The last seasons before a career, played by the match engine. Each is played on its own copy of
//! the world as it was built, by the squads, in the divisions and under the managers of the opening
//! day: nobody knows the ones of the time. No season reads another, so they can be played side by side.

use super::progress::PastProgress;
use super::season_records::SeasonRecords;
use crate::career::settle_calendar_from;
use crate::catchup::is_national_team_competition;
use crate::clock::GameClock;
use crate::game::Game;
use crate::generator::opening_player_age;
use crate::morale::NEUTRAL_MORALE;
use crate::stable_hash::stable_hash;
use crate::turn::missed_days::{Progress, next_unplayed_day, play_past_season};
use domain::date::Day;
use domain::player::{Injury, Player, PlayerMoraleCore, Position, SquadRole};
use std::collections::{HashMap, HashSet};
use std::panic::resume_unwind;
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread;

const ADULT_AGE: i32 = 18;

/// Nobody younger on 1 July plays that season while his club has eleven others, a keeper among them.
const LEAST_PLAYING_AGE: i32 = 16;

/// What the `seasons` seasons before `start_year` leave on `world`, the oldest first. The world itself
/// is not changed, and has to know by now whose career its author wrote
/// (`players_with_an_authored_career`).
///
/// They are played on up to `threads` threads, the calling one among them, each thread holding one
/// copy of the world at a time. The records do not depend on how many there are. `on_progress` hears
/// of each day with a match, whichever season it is in.
pub fn play_past_seasons(
    world: &Game,
    start_year: i32,
    seasons: u32,
    threads: usize,
    on_progress: &mut (dyn FnMut(Progress) + Send),
) -> Vec<SeasonRecords> {
    let progress = PastProgress::of(seasons as usize, on_progress);
    let next = AtomicU32::new(1);
    let play_what_is_left = || {
        let mut played = Vec::new();
        loop {
            let years_back = next.fetch_add(1, Ordering::Relaxed);
            if years_back > seasons {
                return played;
            }
            let year = start_year - years_back as i32;
            let copy = play_and_tell(world, year, |day, days| progress.reached(year, day, days));
            played.push(SeasonRecords::of(copy, world, year as u32));
        }
    };
    let mut played = thread::scope(|scope| {
        // A thread the system refuses is one fewer: the others play its seasons.
        let helpers: Vec<_> = (1..threads.min(seasons as usize))
            .filter_map(|number| {
                thread::Builder::new()
                    .name(format!("past-season-{number}"))
                    .spawn_scoped(scope, play_what_is_left)
                    .ok()
            })
            .collect();
        let mut played = play_what_is_left();
        for helper in helpers {
            played.extend(helper.join().unwrap_or_else(|panic| resume_unwind(panic)));
        }
        played
    });
    played.sort_by_key(|records| records.season);
    played
}

/// A copy of `world` that has played its season of `year`: every match of its leagues and cups. The
/// cups have the clubs they open the career with.
///
/// Nobody trained, rested or was hurt between the matches, and nobody aged or changed club.
pub fn play_on_a_copy(world: &Game, year: i32) -> Game {
    play_and_tell(world, year, |_, _| {})
}

/// [`play_on_a_copy`], telling `on_day` which day of how many each match day is, and the last of them
/// at the end.
fn play_and_tell(world: &Game, year: i32, mut on_day: impl FnMut(usize, usize)) -> Game {
    let mut copy = world.clone();
    set_back(&mut copy, year);
    if let Some(first) = next_unplayed_day(&copy, None, None) {
        // Each match day settles the days after it, so only the first can still hold a club twice.
        settle_calendar_from(&mut copy, first);
        // The published dates estimate progress only. Reserve the last tick for undrawn rounds.
        let last = last_match_day(&copy).unwrap_or(first);
        let day_of = |day: Day| (day.days_since(first) + 1).max(1) as usize;
        let days = day_of(last);
        play_past_season(&mut copy, first, &mut |day| {
            on_day(day_of(day).min(days - 1), days)
        });
        on_day(days, days);
    }
    copy
}

fn last_match_day(game: &Game) -> Option<Day> {
    game.competitions
        .iter()
        .flat_map(|competition| &competition.fixtures)
        .filter_map(|fixture| Day::parse_lenient(&fixture.date))
        .max()
}

/// Turns `copy` into the same world on 1 July of `year`, with that season's calendars.
fn set_back(copy: &mut Game, year: i32) {
    // Dice of its own for each season: two of them can hold the same match on the same day.
    let past = stable_hash(b"history/played", copy.seed);
    copy.seed = stable_hash(&year.to_be_bytes(), past);
    copy.competitions
        .retain(|competition| !is_national_team_competition(competition));
    for competition in &mut copy.competitions {
        // A package can draw a cup's next round for the day of the last one. That day is over by
        // then, and the round would never be played.
        let gap_days = &mut competition.rules.knockout_round_gap_days;
        *gap_days = (*gap_days).max(1);
    }
    copy.national_teams.clear();
    // Nobody follows this season. An empty list would follow all of it, with an article per match.
    copy.active_competition_ids = vec!["none".to_string()];

    let first_of_july = Day::from(domain::age::season_midpoint(year));
    copy.clock = GameClock::at(first_of_july.noon());
    let opening = copy.clock.current_date;
    let of_this_world: HashSet<String> = copy.competitions.iter().map(|c| c.id.clone()).collect();
    crate::world::rebuild_competitions_for_management_date(copy, opening);
    // It adds the state championships a world with Brazilian clubs is missing. This one has none.
    copy.competitions
        .retain(|competition| of_this_world.contains(&competition.id));

    // A side is picked by its players' own positions, which a career settles as it begins.
    crate::player_identity::upgrade_game_player_identities(copy);
    for player in &mut copy.players {
        make_ready(player);
        hold_back_the_young(player, year);
    }
    let_the_oldest_keepers_play(&mut copy.players);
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

/// Leaves `player` out of the matches he was too young for in `year`. Under eighteen he was in the
/// academy, whose players make up a short squad.
///
/// Under sixteen he is also held to be hurt, because the match-day pool calls on the hurt in exactly
/// the case such a boy may play: his club has no eleven without him.
fn hold_back_the_young(player: &mut Player, year: i32) {
    let Some(age) = opening_player_age(&player.date_of_birth, year) else {
        return;
    };
    if age < ADULT_AGE {
        player.squad_role = SquadRole::Youth;
    }
    if age < LEAST_PLAYING_AGE {
        player.injury = Some(Injury {
            name: "too young".to_string(),
            days_remaining: 1,
        });
    }
}

/// Heals the oldest goalkeeper of each club, who is hurt only when all its keepers were too young.
/// Without him an outfield player would be in goal all season.
fn let_the_oldest_keepers_play(players: &mut [Player]) {
    let mut oldest: HashMap<&str, usize> = HashMap::new();
    for (index, player) in players.iter().enumerate() {
        if player.natural_position != Position::Goalkeeper {
            continue;
        }
        let Some(club) = player.team_id.as_deref() else {
            continue;
        };
        let keeper = oldest.entry(club).or_insert(index);
        if player.date_of_birth < players[*keeper].date_of_birth {
            *keeper = index;
        }
    }
    let oldest: Vec<usize> = oldest.into_values().collect();
    for index in oldest {
        players[index].injury = None;
    }
}

#[cfg(test)]
mod tests {
    use super::{play_on_a_copy, play_past_seasons};
    use crate::career::StartPhase;
    use crate::competition_completion::verify_completed_edition;
    use crate::game::Game;
    use crate::history::career_tests::{START_YEAR, built, club_of, everything_in, small_world};
    use crate::player_identity::upgrade_game_player_identities;
    use crate::schedule::league_table_legs;
    use domain::league::{CompetitionType, MATCH_ABANDONED_EVENT};
    use domain::player::{Player, PlayerAttributes, Position, SquadRole};
    use std::collections::{BTreeSet, HashMap};

    const LAST_SEASON: i32 = START_YEAR - 1;

    /// The world a career of 2033 opens in, with no past and no club chosen yet.
    fn world() -> Game {
        built(small_world(), 0, StartPhase::SeasonStart)
    }

    /// Given 26 clubs starting on 31 December, when the season is played,
    /// then every club plays all 50 home and away fixtures.
    #[test]
    fn a_late_starting_league_plays_beyond_five_hundred_days() {
        let mut world = built(
            crate::history::career_tests::small_world_of(6),
            0,
            StartPhase::SeasonStart,
        );
        let clubs: Vec<_> = world
            .teams
            .iter()
            .take(26)
            .map(|team| team.id.clone())
            .collect();
        assert_eq!(clubs.len(), 26);
        let mut league =
            domain::league::League::new("long".into(), "Long".into(), START_YEAR as u32, &clubs);
        league.season_start_month = 12;
        league.season_start_day = 31;
        world.competitions = vec![league];

        let played = play_on_a_copy(&world, LAST_SEASON);

        let table = &played.competitions[0];
        assert_eq!(table.fixtures.len(), 650);
        assert!(verify_completed_edition(table, Some(2)).is_ok());
        assert!(table.standings.iter().all(|row| row.played == 50));
    }

    /// Given semi-finals whose winners wait 510 days, when the final is drawn,
    /// then it is played even though the original calendar ended with the semi-finals.
    #[test]
    fn a_cup_plays_a_final_drawn_beyond_the_original_calendar() {
        let mut world = world();
        let clubs: Vec<_> = world
            .teams
            .iter()
            .take(4)
            .map(|team| team.id.clone())
            .collect();
        let mut cup = crate::schedule::generate_knockout_cup(
            "Cup",
            START_YEAR as u32,
            &clubs,
            world.clock.today().midnight(),
            CompetitionType::Cup,
            domain::league::CompetitionScope::Domestic,
        );
        cup.rules.knockout_round_gap_days = 510;
        world.competitions = vec![cup];

        let played = play_on_a_copy(&world, LAST_SEASON);

        let cup = &played.competitions[0];
        assert_eq!(cup.fixtures.len(), 3);
        assert!(verify_completed_edition(cup, None).is_ok());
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
                let mut events = report.events.iter();
                assert!(
                    events.all(|event| event.event_type == MATCH_ABANDONED_EVENT),
                    "the bulk of its memory"
                );
            }
        }
        assert!(everything_in(&world) == before, "the world has changed");
    }

    /// Given a world whose leagues and cups all open on the same day, as a package's can
    /// When its last season is played
    /// Then no club plays twice on one day, the first one included
    #[test]
    fn no_club_plays_twice_on_the_day_everything_opens() {
        let mut world = world();
        for competition in &mut world.competitions {
            competition.season_start_month = 8;
            competition.season_start_day = 1;
        }

        let played = play_on_a_copy(&world, LAST_SEASON);

        assert_no_club_plays_twice_in_a_day(&played);
    }

    /// Given a world whose cups draw each round for the day of the one before, as a package's can
    /// When its last season is played
    /// Then every cup is played to its end, and no club plays twice on one day
    #[test]
    fn a_cup_without_days_between_its_rounds_is_played_to_its_end() {
        let mut world = world();
        for competition in &mut world.competitions {
            competition.rules.knockout_round_gap_days = 0;
        }

        let played = play_on_a_copy(&world, LAST_SEASON);

        for competition in &played.competitions {
            let legs = league_table_legs(competition);
            let completed = verify_completed_edition(competition, Some(legs));
            assert!(completed.is_ok(), "{}: {completed:?}", competition.id);
        }
        assert_no_club_plays_twice_in_a_day(&played);
    }

    fn assert_no_club_plays_twice_in_a_day(played: &Game) {
        let mut matches = BTreeSet::new();
        for competition in &played.competitions {
            for fixture in &competition.fixtures {
                for club in [&fixture.home_team_id, &fixture.away_team_id] {
                    let is_new = matches.insert((fixture.date.clone(), club.clone()));
                    assert!(is_new, "{club} plays twice on {}", fixture.date);
                }
            }
        }
    }

    /// Given a world with Brazilian clubs and no state championships, as a package can be
    /// When its last season is played
    /// Then no state championship is: its players would have goals from a competition nobody can find
    #[test]
    fn a_past_season_has_no_competition_the_world_has_not() {
        let mut world = world();
        let all = world.competitions.len();
        world
            .competitions
            .retain(|competition| !competition.id.starts_with("br-state-"));
        assert!(world.competitions.len() < all);

        let played = play_on_a_copy(&world, LAST_SEASON);

        let added: Vec<&str> = played
            .competitions
            .iter()
            .map(|competition| competition.id.as_str())
            .filter(|id| world.competitions.iter().all(|own| own.id != *id))
            .collect();
        assert_eq!(added, Vec::<&str>::new());
    }

    /// Given the three seasons before a career
    /// When they are played one after another, and on three threads
    /// Then both leave the same records, the oldest season first
    #[test]
    fn three_seasons_are_the_same_on_one_thread_and_on_three() {
        let world = world();

        let in_a_row = play_past_seasons(&world, START_YEAR, 3, 1, &mut |_| {});
        let side_by_side = play_past_seasons(&world, START_YEAR, 3, 3, &mut |_| {});

        let seasons: Vec<u32> = in_a_row.iter().map(|records| records.season).collect();
        assert_eq!(seasons, [2030, 2031, 2032]);
        assert!(side_by_side == in_a_row);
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

    const GROWN: &str = "2000-01-01";
    /// Seventeen on 1 July 2032.
    const SEVENTEEN: &str = "2015-01-01";
    const FOURTEEN: &str = "2018-01-01";

    /// A world in which every club has `grown` adults and `seventeen` players of that age when its last
    /// season begins, and the rest of its squad is fourteen.
    fn world_of_ages(grown: usize, seventeen: usize) -> Game {
        let mut world = world();
        upgrade_game_player_identities(&mut world);
        // The keepers first, so that every club has a grown one.
        world
            .players
            .sort_by_key(|player| player.natural_position != Position::Goalkeeper);
        let mut counted: HashMap<String, usize> = HashMap::new();
        for player in &mut world.players {
            let Some(club) = player.team_id.clone() else {
                continue;
            };
            let place = counted.entry(club).or_default();
            let born = if *place < grown {
                GROWN
            } else if *place < grown + seventeen {
                SEVENTEEN
            } else {
                FOURTEEN
            };
            *place += 1;
            player.date_of_birth = born.to_string();
            player.squad_role = SquadRole::Senior;
        }
        world
    }

    /// The clubs that had somebody `born` that day in a match.
    fn clubs_that_fielded<'a>(played: &'a Game, born: &str) -> BTreeSet<&'a str> {
        played
            .players
            .iter()
            .filter(|player| player.date_of_birth == born && player.stats.appearances > 0)
            .filter_map(|player| player.team_id.as_deref())
            .collect()
    }

    /// Given a world whose clubs have eighteen adults each when their last season begins, a keeper
    ///       among them, and otherwise players of seventeen
    /// When that season is played
    /// Then nobody of seventeen plays
    #[test]
    fn a_club_with_enough_adults_plays_nobody_under_eighteen() {
        let world = world_of_ages(18, 100);
        assert!(
            world
                .players
                .iter()
                .any(|player| player.date_of_birth == SEVENTEEN)
        );

        let played = play_on_a_copy(&world, LAST_SEASON);

        assert_eq!(clubs_that_fielded(&played, SEVENTEEN), BTreeSet::new());
    }

    /// Given a world whose clubs have fourteen adults each, two players of seventeen, and otherwise
    ///       boys of fourteen
    /// When that season is played
    /// Then the players of seventeen fill in, and no boy plays though the squads stay short
    #[test]
    fn a_short_club_plays_its_youth_but_nobody_under_sixteen() {
        let world = world_of_ages(14, 2);

        let played = play_on_a_copy(&world, LAST_SEASON);

        assert_ne!(clubs_that_fielded(&played, SEVENTEEN), BTreeSet::new());
        assert_eq!(clubs_that_fielded(&played, FOURTEEN), BTreeSet::new());
    }

    /// Given a club of grown players whose keepers were all under sixteen when the last season began,
    ///       one of them fifteen and the others fourteen
    /// When that season is played
    /// Then the one of fifteen keeps goal, and no other boy plays
    #[test]
    fn a_club_whose_keepers_are_all_boys_plays_the_oldest() {
        const FIFTEEN: &str = "2017-01-01";
        let mut world = world_of_ages(100, 0);
        let club = club_of(&world, "ENG");
        let mut keepers: Vec<&mut Player> = world
            .players
            .iter_mut()
            .filter(|player| player.team_id.as_ref() == Some(&club))
            .filter(|player| player.natural_position == Position::Goalkeeper)
            .collect();
        assert!(keepers.len() > 1);
        for keeper in &mut keepers {
            keeper.date_of_birth = FOURTEEN.to_string();
        }
        keepers.last_mut().expect("a keeper").date_of_birth = FIFTEEN.to_string();

        let played = play_on_a_copy(&world, LAST_SEASON);

        let fielded = clubs_that_fielded(&played, FIFTEEN);
        assert_eq!(fielded, BTreeSet::from([club.as_str()]));
        assert_eq!(clubs_that_fielded(&played, FOURTEEN), BTreeSet::new());
    }

    /// Given a world whose clubs have ten players each, and otherwise boys of fourteen
    /// When that season is played
    /// Then every club puts out its boys, because it has no eleven without them
    #[test]
    fn a_club_without_eleven_others_plays_its_boys() {
        let world = world_of_ages(10, 0);

        let played = play_on_a_copy(&world, LAST_SEASON);

        let clubs: BTreeSet<&str> = world.teams.iter().map(|team| team.id.as_str()).collect();
        assert_eq!(clubs_that_fielded(&played, FOURTEEN), clubs);
    }
}
