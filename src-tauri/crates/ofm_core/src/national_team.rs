//! National-team scheduling and simulation.
//!
//! National teams are non-playable in this milestone. They contest FIFA-style
//! friendlies during international windows; results are derived from squad
//! strength and the called-up players carry fatigue, fitness, morale, and
//! injury risk back to their clubs (full carry-back over the shared
//! [`Player`](domain::player::Player) records).

mod calendar;
pub(crate) use calendar::{
    published_tournament_fixtures, settle_drawn_tournaments, settle_for_replay, settle_friendlies,
    settle_retained_calendar, settle_tournaments,
};
mod strength;
pub(crate) use strength::{called_up, nation_strength};

use std::collections::HashMap;

use domain::date::Day;
use domain::league::{FixtureStatus, GoalEvent, MatchResult};
use domain::national_team::NationalTeam;
use domain::player::Player;
use rand::{Rng, RngExt};

use crate::game::Game;

/// Synthetic competition id used to tag national-team friendly fixtures.
pub const INTERNATIONAL_FRIENDLY_COMPETITION_ID: &str = "international-friendlies";

/// International break dates for a season. FIFA-style: autumn windows in
/// September, October and November, then spring windows in March and June of
/// the following calendar year. `season_start` is the club season's start
/// (around August), so all five windows fall within the season.
pub fn international_window_dates(season_start: Day) -> Vec<String> {
    let start_year = season_start.year();
    let windows = [
        (start_year, 9, 9),
        (start_year, 10, 14),
        (start_year, 11, 18),
        (start_year + 1, 3, 24),
        (start_year + 1, 6, 9),
    ];
    windows
        .iter()
        .filter_map(|(year, month, day)| Day::from_ymd(*year, *month, *day).map(Day::to_iso))
        .collect()
}

/// Consecutive days a single international window spans. When many national
/// matches share a window (e.g. World Cup qualifying, with every group playing
/// the same matchday), they are spread across this block instead of piling
/// onto the opening date.
pub const INTERNATIONAL_WINDOW_SPAN_DAYS: i64 = 5;

/// Every calendar date covered by the international windows, expanding each
/// window into its [`INTERNATIONAL_WINDOW_SPAN_DAYS`]-day block. National-team
/// match nights spread across this block, so club fixtures must keep clear of
/// the whole span — not just each window's opening date.
pub fn international_window_span_dates(window_dates: &[String]) -> Vec<String> {
    window_dates
        .iter()
        .filter_map(|date| Day::parse_lenient(date))
        .flat_map(|date| {
            (0..INTERNATIONAL_WINDOW_SPAN_DAYS)
                .filter_map(move |offset| date.checked_add_days(offset).map(Day::to_iso))
        })
        .collect()
}

/// Every date club football must keep clear of in the season starting at `season_start`: the
/// international windows, expanded to their whole multi-day block when national-team qualifying
/// is (or is about to be) played on them. The one definition, shared by world creation and the
/// season rollover.
pub fn international_blackout_dates(
    season_start: Day,
    qualifying_in_progress: bool,
) -> std::collections::BTreeSet<Day> {
    let window_dates = international_window_dates(season_start);
    let blocks = qualifying_in_progress
        || crate::world_cup::season_leads_into_world_cup(season_start)
        || crate::world_cup::season_starts_world_cup_qualifying(season_start);
    let dates = if blocks {
        international_window_span_dates(&window_dates)
    } else {
        window_dates
    };
    dates
        .iter()
        .filter_map(|date| Day::parse_lenient(date))
        .collect()
}

fn finals_days(first: Day, last: Day) -> impl Iterator<Item = Day> {
    (0..=last.days_since(first)).map(move |offset| first.add_days(offset))
}

/// Dates club football keeps clear of from the season before `today` to the season of the last
/// fixture any competition holds: a calendar already generated for next season, or the one after,
/// has its windows kept clear as much as this season's. National-team qualifying widens each
/// window to its whole block.
pub fn international_blackout_around(game: &Game, today: Day) -> std::collections::BTreeSet<Day> {
    let competitions = &game.competitions;
    let qualifying = competitions
        .iter()
        .any(crate::world_cup::is_world_cup_qualifying);
    let last_fixture_year = competitions
        .iter()
        .flat_map(|competition| &competition.fixtures)
        .filter_map(|fixture| fixture.date.get(..4)?.parse::<i32>().ok())
        .max()
        .unwrap_or(today.year())
        .max(today.year());
    let mut blackout: std::collections::BTreeSet<_> = (today.year() - 1..=last_fixture_year)
        .filter_map(|year| Day::from_ymd(year, 7, 1))
        .flat_map(|start| international_blackout_dates(start, qualifying))
        .collect();
    for (first, last) in competitions
        .iter()
        .filter_map(crate::world_cup::finals_period)
    {
        blackout.extend(finals_days(first, last));
    }
    let rest = crate::calendar_booking::CONFLICT_RADIUS_DAYS;
    let horizon = crate::calendar_booking::first_conflicting_day(today);
    for fixture in game
        .national_teams
        .iter()
        .flat_map(|team| &team.fixtures)
        .chain(
            competitions
                .iter()
                .filter(|c| c.kind == domain::league::CompetitionType::InternationalNation)
                .flat_map(|c| &c.fixtures),
        )
    {
        if let Some(date) = Day::parse_lenient(&fixture.date)
            && date >= horizon
        {
            for offset in -rest..=rest {
                if let Some(day) = date.checked_add_days(offset) {
                    blackout.insert(day);
                }
            }
        }
    }
    blackout
}

/// Schedule one friendly per international window for every national team that
/// can field a squad. Fixtures are stored on the **home** team only so each
/// match is simulated exactly once during day processing.
pub fn schedule_national_team_friendlies(
    national_teams: &mut [NationalTeam],
    window_dates: &[String],
    rng: &mut impl Rng,
) {
    for (home, fixture) in calendar::draw_friendlies(national_teams, window_dates, rng) {
        national_teams[home].fixtures.push(fixture);
    }
}

/// Simulate every national-team fixture due on `today`, applying full carry-back
/// to the called-up club players. Returns the number of fixtures simulated.
pub fn process_national_team_fixtures_due(game: &mut Game, today: &str) -> usize {
    if let Some(day) = Day::parse_lenient(today) {
        settle_for_replay(game, day);
    }
    let due: Vec<(usize, usize)> = game
        .national_teams
        .iter()
        .enumerate()
        .flat_map(|(team_index, team)| {
            team.fixtures
                .iter()
                .enumerate()
                .filter(|(_, fixture)| {
                    fixture.date == today && fixture.status == FixtureStatus::Scheduled
                })
                .map(move |(fixture_index, _)| (team_index, fixture_index))
        })
        .collect();

    if due.is_empty() {
        return 0;
    }
    let squads = NationalSquads::new(&game.players, &game.national_teams);
    let mut simulated = 0;
    for (team_index, fixture_index) in due {
        let (home_id, away_id) = {
            let fixture = &game.national_teams[team_index].fixtures[fixture_index];
            (fixture.home_team_id.clone(), fixture.away_team_id.clone())
        };

        // A stream per fixture, told apart by the two nations: a stream shared by the day would
        // hand each fixture whatever the ones before it left, and the order they come in is the
        // order of `game.national_teams`, which a save reloads by name.
        let mut rng = game.rng_for(&format!("national-match/{home_id}/{away_id}"), today);
        let result = play_squads(
            &mut game.players,
            squads.get(&home_id),
            squads.get(&away_id),
            false,
            &mut rng,
        );
        let (home_goals, away_goals) = (result.home_goals, result.away_goals);
        let fixture = &mut game.national_teams[team_index].fixtures[fixture_index];
        fixture.status = FixtureStatus::Completed;
        fixture.result = Some(result);
        game.world_history.apply_national_result(
            &crate::world_cup::nation_code_of_national_team(&home_id),
            &crate::world_cup::nation_code_of_national_team(&away_id),
            home_goals,
            away_goals,
            false,
        );
        simulated += 1;
    }
    simulated
}

/// Play one national-team match between two squads: derive the scoreline from
/// squad strength and apply full carry-back (fatigue, fitness, injuries,
/// morale) to the involved club players.
pub fn play_national_match(
    game: &mut Game,
    home_national_team_id: &str,
    away_national_team_id: &str,
    rng: &mut impl Rng,
) -> (u8, u8, Vec<GoalEvent>, Vec<GoalEvent>) {
    let (home_squad, away_squad) =
        squad_positions_of(game, home_national_team_id, away_national_team_id);
    let result = play_squads(&mut game.players, &home_squad, &away_squad, false, rng);
    (
        result.home_goals,
        result.away_goals,
        result.home_scorers,
        result.away_scorers,
    )
}

/// Each match picks its XI from live player data, but squad changes during the
/// pass would go unseen. Keep squads fixed and leave players in place until the
/// pass ends so these positions still identify the same players.
pub(crate) struct NationalSquads(HashMap<String, Vec<usize>>);

impl NationalSquads {
    pub(crate) fn new(players: &[Player], teams: &[NationalTeam]) -> Self {
        let positions = player_positions(players);
        let mut squads = HashMap::with_capacity(teams.len());
        for team in teams {
            // The first entry wins, just as in the single-match lookup.
            squads
                .entry(team.id.clone())
                .or_insert_with(|| positions_in(team, &positions));
        }
        Self(squads)
    }

    pub(crate) fn get(&self, nation: &str) -> &[usize] {
        self.0.get(nation).map_or(&[][..], Vec::as_slice)
    }
}

fn player_positions(players: &[Player]) -> HashMap<&str, usize> {
    players
        .iter()
        .enumerate()
        .map(|(index, player)| (player.id.as_str(), index))
        .collect()
}

fn positions_in(team: &NationalTeam, positions: &HashMap<&str, usize>) -> Vec<usize> {
    let mut squad = Vec::with_capacity(team.squad_player_ids.len());
    for id in &team.squad_player_ids {
        if let Some(&position) = positions.get(id.as_str()) {
            squad.push(position);
        }
    }
    squad
}

fn squad_positions_of(
    game: &Game,
    home_national_team_id: &str,
    away_national_team_id: &str,
) -> (Vec<usize>, Vec<usize>) {
    let positions = player_positions(&game.players);
    let squad = |id: &str| {
        game.national_teams
            .iter()
            .find(|team| team.id == id)
            .map(|team| positions_in(team, &positions))
            .unwrap_or_default()
    };
    (squad(home_national_team_id), squad(away_national_team_id))
}

/// The XI a squad fields ([`strength::fielded_eleven`]), as positions in `players`.
fn match_day_xi(players: &[Player], squad_positions: &[usize]) -> Vec<usize> {
    let squad: Vec<&Player> = squad_positions.iter().map(|&p| &players[p]).collect();
    let position_of: HashMap<&str, usize> = squad_positions
        .iter()
        .map(|&p| (players[p].id.as_str(), p))
        .collect();
    strength::fielded_eleven(&squad)
        .into_iter()
        .filter_map(|player| position_of.get(player.id.as_str()).copied())
        .collect()
}

/// The strength a match is played at by an XI given as positions in `players`.
fn xi_strength(players: &[Player], xi: &[usize]) -> f64 {
    let eleven: Vec<&Player> = xi.iter().map(|&p| &players[p]).collect();
    strength::eleven_strength(&eleven)
}

/// Derive a scoreline from the two sides' strengths.
fn simulate_scoreline(home_strength: f64, away_strength: f64, rng: &mut impl Rng) -> (u8, u8) {
    let edge = (home_strength - away_strength) / 10.0;
    let home_xg = (1.3 + 0.25 * edge).clamp(0.2, 4.0);
    let away_xg = (1.1 - 0.25 * edge).clamp(0.2, 4.0);
    (sample_goals(home_xg, rng), sample_goals(away_xg, rng))
}

/// Extra-time scoreline for a knockout tie still level after 90 minutes: a
/// shorter, lower-scoring period derived from the same strengths.
pub(crate) fn simulate_extra_time(
    home_strength: f64,
    away_strength: f64,
    rng: &mut impl Rng,
) -> (u8, u8) {
    let edge = (home_strength - away_strength) / 10.0;
    // ~30 minutes at roughly a third of a full match's expected goals.
    let home_xg = (0.45 + 0.1 * edge).clamp(0.05, 1.5);
    let away_xg = (0.40 - 0.1 * edge).clamp(0.05, 1.5);
    (sample_goals(home_xg, rng), sample_goals(away_xg, rng))
}

/// A penalty shootout decided from squad strength: five kicks each, then sudden
/// death until one side leads after equal kicks. Returns `(home, away)` — never
/// a tie.
fn simulate_shootout(home_strength: f64, away_strength: f64, rng: &mut impl Rng) -> (u8, u8) {
    // Conversion rates nudged a little by the strength edge around a ~0.75 base.
    let edge = (home_strength - away_strength) / 100.0;
    let home_rate = (0.75 + edge).clamp(0.55, 0.92);
    let away_rate = (0.75 - edge).clamp(0.55, 0.92);
    let mut home = 0u8;
    let mut away = 0u8;
    for _ in 0..5 {
        if rng.random_range(0.0..1.0) < home_rate {
            home += 1;
        }
        if rng.random_range(0.0..1.0) < away_rate {
            away += 1;
        }
    }
    while home == away {
        if rng.random_range(0.0..1.0) < home_rate {
            home += 1;
        }
        if rng.random_range(0.0..1.0) < away_rate {
            away += 1;
        }
    }
    (home, away)
}

/// Play a national-team **knockout** match: regulation, then extra time if
/// level, then a penalty shootout if still level — so a winner always emerges.
/// Returns the (possibly extra-time) goals and scorers plus the shootout score
/// when one was needed. Applies the same carry-back as a normal match.
pub fn play_national_knockout_match(
    game: &mut Game,
    home_national_team_id: &str,
    away_national_team_id: &str,
    rng: &mut impl Rng,
) -> (
    u8,
    u8,
    Vec<GoalEvent>,
    Vec<GoalEvent>,
    Option<u8>,
    Option<u8>,
) {
    let (home_squad, away_squad) =
        squad_positions_of(game, home_national_team_id, away_national_team_id);
    let result = play_squads(&mut game.players, &home_squad, &away_squad, true, rng);
    (
        result.home_goals,
        result.away_goals,
        result.home_scorers,
        result.away_scorers,
        result.home_penalties,
        result.away_penalties,
    )
}

pub(crate) fn play_squads(
    players: &mut [Player],
    home_squad: &[usize],
    away_squad: &[usize],
    knockout: bool,
    rng: &mut impl Rng,
) -> MatchResult {
    let home_xi = match_day_xi(players, home_squad);
    let away_xi = match_day_xi(players, away_squad);
    let home_strength = xi_strength(players, &home_xi);
    let away_strength = xi_strength(players, &away_xi);

    let (mut home_goals, mut away_goals) = simulate_scoreline(home_strength, away_strength, rng);
    if knockout && home_goals == away_goals {
        let (extra_home, extra_away) = simulate_extra_time(home_strength, away_strength, rng);
        home_goals = home_goals.saturating_add(extra_home);
        away_goals = away_goals.saturating_add(extra_away);
    }
    let (home_penalties, away_penalties) = if knockout && home_goals == away_goals {
        let (home, away) = simulate_shootout(home_strength, away_strength, rng);
        (Some(home), Some(away))
    } else {
        (None, None)
    };

    let home_scorers = simulate_goal_scorers(players, home_squad, home_goals, rng);
    let away_scorers = simulate_goal_scorers(players, away_squad, away_goals, rng);

    apply_carry_back(players, &home_xi, home_goals, away_goals, rng);
    apply_carry_back(players, &away_xi, away_goals, home_goals, rng);
    MatchResult {
        home_goals,
        away_goals,
        home_scorers,
        away_scorers,
        home_penalties,
        away_penalties,
        ..Default::default()
    }
}

/// Distribute `goal_count` goals among squad players, weighted by OVR.
/// Returns sorted `GoalEvent` entries (ascending minute). `squad_positions` are positions in
/// `players` (every squad member is a candidate, not only the XI), so each must be a valid index.
pub fn simulate_goal_scorers(
    players: &[Player],
    squad_positions: &[usize],
    goal_count: u8,
    rng: &mut impl Rng,
) -> Vec<GoalEvent> {
    if goal_count == 0 || squad_positions.is_empty() {
        return Vec::new();
    }
    // Clamp OVR to at least 1 so zero-rated players still get a uniform chance
    // rather than being silently collapsed to candidates[0].
    let candidates: Vec<(&String, u8)> = squad_positions
        .iter()
        .map(|&p| (&players[p].id, players[p].ovr.max(1)))
        .collect();
    let total_weight: u32 = candidates.iter().map(|(_, ovr)| *ovr as u32).sum();
    let mut scorers = Vec::with_capacity(goal_count as usize);
    for _ in 0..goal_count {
        let roll: u32 = rng.random_range(0..total_weight.max(1));
        let mut cumulative = 0u32;
        let scorer_id = candidates
            .iter()
            .find(|(_, ovr)| {
                cumulative += *ovr as u32;
                roll < cumulative
            })
            .map(|(pid, _)| (*pid).clone())
            .unwrap_or_else(|| candidates[0].0.clone());
        let minute = rng.random_range(1u8..=90);
        scorers.push(GoalEvent {
            player_id: scorer_id,
            minute,
        });
    }
    scorers.sort_by_key(|g| g.minute);
    scorers
}

/// Sample a goal count from an expected-goals mean (Knuth's Poisson), capped.
fn sample_goals(mean: f64, rng: &mut impl Rng) -> u8 {
    let threshold = (-mean).exp();
    let mut goals = 0u8;
    let mut product = 1.0;
    loop {
        product *= rng.random_range(0.0..1.0);
        if product <= threshold || goals >= 9 {
            break;
        }
        goals += 1;
    }
    goals
}

/// Apply fatigue, fitness, injury risk, and a small morale nudge to a national
/// team's match-day side. `goals_for`/`goals_against` drive the morale change.
fn apply_carry_back(
    players: &mut [Player],
    xi: &[usize],
    goals_for: u8,
    goals_against: u8,
    rng: &mut impl Rng,
) {
    let morale_delta: i16 = match goals_for.cmp(&goals_against) {
        std::cmp::Ordering::Greater => 2,
        std::cmp::Ordering::Equal => 0,
        std::cmp::Ordering::Less => -1,
    };

    for &position in xi {
        let player = &mut players[position];
        crate::player_wear::apply_match_wear(player, 90, rng);
        crate::player_wear::roll_match_injury(player, rng);
        if morale_delta != 0 {
            player.morale = crate::morale::apply_morale_change(player.morale, morale_delta);
        }
    }
}

fn shuffle(items: &mut [usize], rng: &mut impl Rng) {
    for i in (1..items.len()).rev() {
        let j = rng.random_range(0..=i);
        items.swap(i, j);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::GameClock;
    use crate::test_support::{natural_eleven, rated_player};

    use domain::league::{Fixture, FixtureCompetition};
    use domain::manager::Manager;
    use domain::player::{Player, PlayerAttributes, Position};
    use rand::SeedableRng;
    use rand::rngs::StdRng;

    /// Given an active World Cup, when its blackout is calculated, then club football is
    /// kept clear throughout its scheduled group-stage dates, including gaps between matchdays.
    #[test]
    fn an_active_world_cup_reserves_its_tournament_dates() {
        let mut game = empty_game();
        let kickoff = Day::from_ymd(2026, 6, 20).unwrap().midnight();
        crate::world_cup::schedule_world_cup(&mut game, kickoff, &crate::world_cup::FORMAT_48);
        let cup = game
            .competitions
            .iter()
            .find(|c| crate::world_cup::is_world_cup_competition(c))
            .expect("the finals exist");
        let mut dates: Vec<_> = cup
            .fixtures
            .iter()
            .map(|f| Day::parse_lenient(&f.date).unwrap())
            .collect();
        dates.sort();
        let first = *dates.first().expect("the finals have fixtures");
        let last = *dates.last().unwrap();
        assert!(last > first);
        let blackout = international_blackout_around(&game, kickoff.day());
        // A 48-team finals has five knockout rounds; with the configured gaps and
        // four ties per day, the final lands 19 days after the last group game.
        let final_day = last.add_days(19);
        for day in 0..=final_day.days_since(first) {
            let date = first.add_days(day);
            assert!(
                blackout.contains(&date),
                "World Cup date {date:?} is not reserved"
            );
        }
    }

    #[test]
    fn penalty_shootout_always_produces_a_winner() {
        for seed in 0..50u64 {
            let mut rng = StdRng::seed_from_u64(seed);
            let (home, away) = simulate_shootout(75.0, 75.0, &mut rng);
            assert_ne!(home, away, "a shootout must not end level (seed {seed})");
        }
    }

    fn attrs() -> PlayerAttributes {
        PlayerAttributes {
            pace: 70,
            stamina: 70,
            strength: 70,
            agility: 70,
            passing: 70,
            shooting: 70,
            tackling: 70,
            dribbling: 70,
            defending: 70,
            positioning: 70,
            vision: 70,
            decisions: 70,
            composure: 70,
            aggression: 70,
            teamwork: 70,
            leadership: 70,
            handling: 50,
            reflexes: 50,
            aerial: 60,
        }
    }

    fn make_player(id: &str, ovr: u8) -> Player {
        let mut player = Player::new(
            id.to_string(),
            format!("{id} name"),
            format!("{id} fullname"),
            "2000-01-01".to_string(),
            "ENG".to_string(),
            Position::Midfielder,
            attrs(),
        );
        player.ovr = ovr;
        player.condition = 100;
        player.fitness = 80;
        player
    }

    fn make_national_team(id: &str, nation: &str, squad: &[&str]) -> NationalTeam {
        let mut team = NationalTeam::new(
            id.to_string(),
            format!("{nation} National Team"),
            nation.to_string(),
            None,
        );
        team.squad_player_ids = squad.iter().map(|s| s.to_string()).collect();
        team
    }

    fn empty_game() -> Game {
        let clock = GameClock::new(Day::from_ymd(2026, 9, 9).unwrap().noon());
        let manager = Manager::new(
            "mgr".to_string(),
            "Alex".to_string(),
            "Boss".to_string(),
            "1980-01-01".to_string(),
            "ENG".to_string(),
        );
        Game::new(clock, manager, vec![], vec![], vec![], vec![])
    }

    fn make_positioned_player(id: &str, position: Position, ovr: u8) -> Player {
        let mut player = make_player(id, ovr);
        player.position = position.clone();
        player.natural_position = position;
        player
    }

    #[test]
    fn match_day_xi_fields_one_goalkeeper_even_when_keepers_rate_highest() {
        let mut keepers = Vec::new();
        for (id, handling) in [("gk-best", 92), ("gk-2", 88), ("gk-3", 86)] {
            let mut keeper = make_positioned_player(id, Position::Goalkeeper, 90);
            keeper.attributes.handling = handling;
            keeper.attributes.reflexes = handling;
            keepers.push(keeper);
        }
        let outfield = [
            Position::Defender,
            Position::Defender,
            Position::Defender,
            Position::Defender,
            Position::Midfielder,
            Position::Midfielder,
            Position::Midfielder,
            Position::Midfielder,
            Position::Forward,
            Position::Forward,
            Position::Forward,
        ]
        .into_iter()
        .enumerate()
        .map(|(index, position)| make_positioned_player(&format!("out-{index}"), position, 70));
        let players: Vec<Player> = keepers.into_iter().chain(outfield).collect();
        let squad: Vec<usize> = (0..players.len()).collect();

        let xi = match_day_xi(&players, &squad);

        let keepers_in_xi: Vec<&str> = xi
            .iter()
            .map(|&position| players[position].id.as_str())
            .filter(|id| id.starts_with("gk-"))
            .collect();
        assert_eq!(xi.len(), 11);
        assert_eq!(keepers_in_xi, vec!["gk-best"]);
    }

    /// Eleven strikers rated `rating`, named `{prefix}0..10`.
    fn eleven_strikers(prefix: &str, rating: u8) -> Vec<Player> {
        (0..11)
            .map(|n| rated_player(&format!("{prefix}{n}"), "none", Position::Forward, rating))
            .collect()
    }

    /// The strength of the side a nation with `players` fields.
    fn fielded_strength(players: &[Player]) -> f64 {
        let squad: Vec<usize> = (0..players.len()).collect();
        xi_strength(players, &match_day_xi(players, &squad))
    }

    /// Given a natural eleven and eleven strikers, all rated 80
    /// When each side's match strength is worked out
    /// Then the strikers are weaker: each player is rated in the slot he plays
    #[test]
    fn a_side_out_of_position_is_weaker_than_one_in_position() {
        let in_position = fielded_strength(&natural_eleven("xi", "none", 80));
        let out_of_position = fielded_strength(&eleven_strikers("st", 80));

        assert!(
            out_of_position < in_position,
            "{out_of_position} against {in_position}"
        );
    }

    /// Given a squad picked from a nation's players
    /// When its match strength and the nation's strength at the World Cup draw are worked out
    /// Then they are the same number
    #[test]
    fn a_nation_plays_at_the_strength_it_is_seeded_at() {
        let mut players = natural_eleven("xi", "none", 75);
        players.extend(eleven_strikers("st", 82));
        let pool: Vec<&Player> = players.iter().collect();

        assert_eq!(fielded_strength(&players), nation_strength(&pool));
    }

    /// The goals a nation with a natural eleven rated `rating` scores and concedes at home to a
    /// nation with nobody, over `matches` matches. Nobody is named as a scorer for the empty side.
    fn goals_against_a_nation_with_nobody(rating: u8, matches: u32) -> (u32, u32) {
        let mut game = empty_game();
        game.players = natural_eleven("home", "none", rating);
        let squad: Vec<String> = game.players.iter().map(|p| p.id.clone()).collect();
        let squad: Vec<&str> = squad.iter().map(String::as_str).collect();
        game.national_teams = vec![
            make_national_team("nt-home", "ENG", &squad),
            make_national_team("nt-nobody", "FR", &[]),
        ];
        let mut rng = StdRng::seed_from_u64(11);
        let (mut scored, mut conceded) = (0, 0);
        for _ in 0..matches {
            let (home, away, _, away_scorers) =
                play_national_match(&mut game, "nt-home", "nt-nobody", &mut rng);
            assert!(away_scorers.is_empty());
            scored += u32::from(home);
            conceded += u32::from(away);
        }
        (scored, conceded)
    }

    /// Given a side rated 90 at home to a nation with nobody
    /// When they meet 400 times
    /// Then it wins by an ordinary score: between two and four goals a match, and under half a goal
    ///      against
    #[test]
    fn a_strong_side_beats_a_nation_with_nobody_by_an_ordinary_score() {
        let (scored, conceded) = goals_against_a_nation_with_nobody(90, 400);

        assert!((800..=1600).contains(&scored), "{scored} scored in 400");
        assert!(conceded < 200, "{conceded} conceded in 400");
    }

    /// Given a side rated 30 at home to a nation with nobody
    /// When they meet 400 times
    /// Then it scores more than it concedes: an empty nation is weaker than any side with players
    #[test]
    fn the_weakest_side_outscores_a_nation_with_nobody() {
        let (scored, conceded) = goals_against_a_nation_with_nobody(30, 400);

        assert!(scored > conceded, "{scored} scored, {conceded} conceded");
    }

    /// Given two nations whose squads list players out of world order and name one player who is
    /// not in the world, When their positions are resolved, Then each squad keeps its own order
    /// and the unknown id is skipped.
    #[test]
    fn squad_positions_follow_squad_order_and_skip_unknown_players() {
        let mut game = empty_game();
        game.players = ["a", "b", "c", "d"]
            .iter()
            .map(|id| make_player(id, 70))
            .collect();
        game.national_teams = vec![
            make_national_team("nt-home", "ENG", &["d", "ghost", "a"]),
            make_national_team("nt-away", "FRA", &["c", "b"]),
        ];

        let (home, away) = squad_positions_of(&game, "nt-home", "nt-away");

        assert_eq!(home, vec![3, 0]);
        assert_eq!(away, vec![2, 1]);
    }

    /// Given a window at the calendar limit, when expanded, then only representable days remain.
    #[test]
    fn an_international_window_stops_at_the_last_day() {
        let last = Day::MAX.to_iso();
        assert_eq!(
            international_window_span_dates(std::slice::from_ref(&last)),
            vec![last]
        );
    }

    #[test]
    fn international_window_dates_are_five_in_season_order() {
        let season_start = Day::from_ymd(2026, 8, 1).unwrap();
        let dates = international_window_dates(season_start);

        assert_eq!(dates.len(), 5);
        assert_eq!(
            dates,
            vec![
                "2026-09-09".to_string(),
                "2026-10-14".to_string(),
                "2026-11-18".to_string(),
                "2027-03-24".to_string(),
                "2027-06-09".to_string(),
            ]
        );
        let mut sorted = dates.clone();
        sorted.sort();
        assert_eq!(dates, sorted, "windows should already be chronological");
    }

    /// Given old national history and a fixture on the oldest relevant rest date,
    /// When the club blackout is built, then old dates are skipped and the boundary still blocks today.
    #[test]
    fn national_blackouts_skip_history_before_the_rest_horizon() {
        let mut game = empty_game();
        game.clock.current_date = Day::from_ymd(2031, 6, 11).unwrap().noon();
        let mut team = make_national_team("nt-eng", "ENG", &["p1"]);
        for (id, date) in [
            ("old", "2020-01-01"),
            ("outside-rest", "2031-06-08"),
            ("boundary", "2031-06-09"),
        ] {
            team.fixtures.push(Fixture {
                id: id.into(),
                date: date.into(),
                status: FixtureStatus::Completed,
                competition_id: INTERNATIONAL_FRIENDLY_COMPETITION_ID.into(),
                home_team_id: "nt-eng".into(),
                away_team_id: "nt-fr".into(),
                competition: FixtureCompetition::InternationalNation,
                result: Some(MatchResult::default()),
                ..Default::default()
            });
        }
        game.national_teams.push(team);
        let blackout = international_blackout_around(&game, game.clock.today());
        assert!(blackout.contains(&Day::from_ymd(2031, 6, 11).unwrap()));
        assert!(
            !blackout.contains(&Day::from_ymd(2020, 1, 1).unwrap()),
            "old history must not enlarge the blackout"
        );
        assert!(
            !blackout.contains(&Day::from_ymd(2031, 6, 6).unwrap()),
            "a fixture before the cutoff contributes no blackout dates"
        );
        assert_eq!(game.national_teams[0].fixtures.len(), 3);
    }

    #[test]
    fn schedule_assigns_one_friendly_per_team_per_window() {
        let mut teams = vec![
            make_national_team("nt-eng", "ENG", &["p1"]),
            make_national_team("nt-bra", "BRA", &["p2"]),
            make_national_team("nt-fra", "FRA", &["p3"]),
            make_national_team("nt-ger", "GER", &["p4"]),
        ];
        let windows = vec!["2026-09-09".to_string(), "2026-10-14".to_string()];
        let mut rng = StdRng::seed_from_u64(7);

        schedule_national_team_friendlies(&mut teams, &windows, &mut rng);

        let all_fixtures: Vec<&Fixture> = teams.iter().flat_map(|t| t.fixtures.iter()).collect();
        // 4 teams -> 2 fixtures per window, 2 windows -> 4 fixtures total.
        assert_eq!(all_fixtures.len(), 4);
        for window in &windows {
            let in_window: Vec<&&Fixture> =
                all_fixtures.iter().filter(|f| &f.date == window).collect();
            assert_eq!(in_window.len(), 2);
            let mut participants: Vec<&str> = in_window
                .iter()
                .flat_map(|f| [f.home_team_id.as_str(), f.away_team_id.as_str()])
                .collect();
            participants.sort();
            participants.dedup();
            assert_eq!(participants.len(), 4, "every team plays once per window");
        }
        assert!(all_fixtures.iter().all(|f| {
            f.competition == FixtureCompetition::InternationalNation
                && f.status == FixtureStatus::Scheduled
        }));
    }

    /// Given the same national teams held in two different orders — a save reloads them by name,
    ///       a new game has them in the order they were made —
    /// When the friendlies are scheduled from the same stream,
    /// Then the same pairings are drawn on the same dates.
    #[test]
    fn friendlies_do_not_depend_on_the_order_the_teams_are_held_in() {
        let teams = |ids: &[&str]| -> Vec<NationalTeam> {
            ids.iter()
                .map(|id| make_national_team(id, &id.to_uppercase(), &[id]))
                .collect()
        };
        let ids = [
            "nt-a", "nt-b", "nt-c", "nt-d", "nt-e", "nt-f", "nt-g", "nt-h",
        ];
        let mut reversed = ids;
        reversed.reverse();
        let windows: Vec<String> = (1..=5).map(|n| format!("2026-09-{:02}", n)).collect();
        let pairings = |mut held: Vec<NationalTeam>| {
            let mut rng = StdRng::seed_from_u64(9);
            schedule_national_team_friendlies(&mut held, &windows, &mut rng);
            let mut out: Vec<String> = held
                .iter()
                .flat_map(|team| team.fixtures.iter())
                .map(|f| format!("{} {}-{}", f.date, f.home_team_id, f.away_team_id))
                .collect();
            out.sort();
            out
        };

        assert_eq!(pairings(teams(&ids)), pairings(teams(&reversed)));
    }

    /// Given a published friendly and four available nations, when the same windows are
    /// scheduled twice, then only the missing pair is added and every identity stays unique.
    #[test]
    fn friendlies_fill_only_missing_nations_in_each_window() {
        let mut teams = vec![
            make_national_team("nt-eng", "ENG", &["p1"]),
            make_national_team("nt-fra", "FR", &["p2"]),
            make_national_team("nt-br", "BR", &["p3"]),
            make_national_team("nt-ar", "AR", &["p4"]),
        ];
        teams[0].fixtures.push(Fixture {
            id: "published".into(),
            competition_id: INTERNATIONAL_FRIENDLY_COMPETITION_ID.into(),
            date: "2031-06-09".into(),
            home_team_id: "nt-eng".into(),
            away_team_id: "nt-fra".into(),
            competition: FixtureCompetition::InternationalNation,
            ..Default::default()
        });
        let windows = vec!["2031-06-09".into()];
        for _ in 0..2 {
            schedule_national_team_friendlies(&mut teams, &windows, &mut StdRng::seed_from_u64(7));
        }
        let fixtures: Vec<_> = teams.iter().flat_map(|team| &team.fixtures).collect();
        assert_eq!(
            fixtures.len(),
            2,
            "one existing pairing and one missing pairing"
        );
        assert!(fixtures.iter().any(|f| f.id == "published"));
        let participants: std::collections::HashSet<_> = fixtures
            .iter()
            .flat_map(|f| [&f.home_team_id, &f.away_team_id])
            .collect();
        assert_eq!(participants.len(), 4);
    }

    /// Given the same two nations playing the same window in consecutive years,
    /// when the friendlies are scheduled, then both fixtures have durable distinct IDs.
    #[test]
    fn national_friendly_ids_are_unique_across_seasons() {
        let mut teams = vec![
            make_national_team("nt-eng", "ENG", &["p1"]),
            make_national_team("nt-fr", "FR", &["p2"]),
        ];
        for year in [2031, 2032] {
            schedule_national_team_friendlies(
                &mut teams,
                &[format!("{year}-09-09")],
                &mut StdRng::seed_from_u64(7),
            );
        }
        let fixtures: Vec<_> = teams.iter().flat_map(|t| &t.fixtures).collect();
        assert_eq!(fixtures.len(), 2);
        assert_ne!(fixtures[0].id, fixtures[1].id);
    }

    #[test]
    fn schedule_skips_teams_without_a_squad() {
        let mut teams = vec![
            make_national_team("nt-eng", "ENG", &["p1"]),
            make_national_team("nt-bra", "BRA", &[]),
        ];
        let windows = vec!["2026-09-09".to_string()];
        let mut rng = StdRng::seed_from_u64(1);

        schedule_national_team_friendlies(&mut teams, &windows, &mut rng);

        assert!(teams.iter().all(|t| t.fixtures.is_empty()));
    }

    #[test]
    fn process_due_fixtures_completes_match_and_carries_fatigue_back() {
        let mut game = empty_game();
        game.players = vec![make_player("p1", 80), make_player("p2", 60)];
        let mut home = make_national_team("nt-eng", "ENG", &["p1"]);
        home.fixtures.push(Fixture {
            postponement: None,
            id: "ntf-0".to_string(),
            competition_id: INTERNATIONAL_FRIENDLY_COMPETITION_ID.to_string(),
            matchday: 1,
            date: "2026-09-09".to_string(),
            home_team_id: "nt-eng".to_string(),
            away_team_id: "nt-bra".to_string(),
            competition: FixtureCompetition::InternationalNation,
            status: FixtureStatus::Scheduled,
            result: None,
        });
        let away = make_national_team("nt-bra", "BRA", &["p2"]);
        game.national_teams = vec![home, away];

        let simulated = process_national_team_fixtures_due(&mut game, "2026-09-09");

        assert_eq!(simulated, 1);
        let fixture = &game.national_teams[0].fixtures[0];
        assert_eq!(fixture.status, FixtureStatus::Completed);
        assert!(fixture.result.is_some());
        // Both called-up players carried fatigue back to their clubs.
        assert!(game.players.iter().all(|p| p.condition < 100));
    }

    #[test]
    fn process_ignores_fixtures_on_other_days() {
        let mut game = empty_game();
        game.players = vec![make_player("p1", 80), make_player("p2", 70)];
        let mut home = make_national_team("nt-eng", "ENG", &["p1"]);
        home.fixtures.push(Fixture {
            postponement: None,
            id: "ntf-0".to_string(),
            competition_id: INTERNATIONAL_FRIENDLY_COMPETITION_ID.to_string(),
            matchday: 1,
            date: "2026-10-14".to_string(),
            home_team_id: "nt-eng".to_string(),
            away_team_id: "nt-bra".to_string(),
            competition: FixtureCompetition::InternationalNation,
            status: FixtureStatus::Scheduled,
            result: None,
        });
        game.national_teams = vec![home, make_national_team("nt-bra", "BRA", &["p2"])];

        let simulated = process_national_team_fixtures_due(&mut game, "2026-09-09");

        assert_eq!(simulated, 0);
        assert_eq!(
            game.national_teams[0].fixtures[0].status,
            FixtureStatus::Scheduled
        );
        assert!(game.players.iter().all(|p| p.condition == 100));
    }

    #[test]
    fn stronger_team_outscores_weaker_over_many_friendlies() {
        let mut rng = StdRng::seed_from_u64(99);
        let mut home_total = 0u32;
        let mut away_total = 0u32;
        for _ in 0..400 {
            let (home, away) = simulate_scoreline(85.0, 60.0, &mut rng);
            home_total += home as u32;
            away_total += away as u32;
        }
        assert!(
            home_total > away_total,
            "a much stronger home side should outscore the weaker one (home {home_total} vs away {away_total})"
        );
    }

    /// Given two internationals at morale 3, below the floor of 10 that bad news stops at
    /// When one plays in a defeat and the other in a win
    /// Then the defeat leaves the first at 3, and the win lifts the second by its 2 to 5: neither
    ///      is lifted to 10
    #[test]
    fn an_international_result_moves_a_very_unhappy_player_by_what_it_is_worth() {
        let mut players = vec![make_player("lost", 70), make_player("won", 70)];
        for player in &mut players {
            player.morale = 3;
        }
        let mut rng = StdRng::seed_from_u64(3);

        apply_carry_back(&mut players, &[0], 0, 1, &mut rng);
        apply_carry_back(&mut players, &[1], 1, 0, &mut rng);

        assert_eq!((players[0].morale, players[1].morale), (3, 5));
    }
}
