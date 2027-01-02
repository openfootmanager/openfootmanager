use crate::contracts::{iso, record_movement};
use crate::end_of_season::{
    EarlierRows, OpenSeason, RunAt, club_league_tables, is_league_season_ended,
    rows_behind_a_put_off_review, rows_since_the_last_run, season_has_started,
};
use crate::game::Game;
use domain::date::Day;
use domain::league::League;
use domain::player::{Player, PlayerMovementEntry, PlayerMovementKind};
use domain::team::Team;
use std::collections::HashSet;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

const FIRST_RETIREMENT_AGE: i32 = 33;

fn seeded_value(player_id: &str, season: u32, salt: &str) -> u32 {
    let mut hasher = DefaultHasher::new();
    player_id.hash(&mut hasher);
    season.hash(&mut hasher);
    salt.hash(&mut hasher);
    (hasher.finish() % u32::MAX as u64) as u32
}

fn has_expired_contract(player: &Player, current_date: Day) -> bool {
    player
        .contract_end()
        .and_then(crate::contracts::parse_contract_date)
        .is_some_and(|contract_end| contract_end < current_date)
}

/// What a retirement is judged on besides age, contract and club: the year's matches.
struct YearsFigures {
    appearances: u32,
    /// The appearances `avg_rating` is the average of.
    rated: u32,
    avg_rating: f32,
}

impl YearsFigures {
    /// This season's figures, with the `earlier` rows of the same year when a season end has
    /// cleared the figures since.
    fn of(player: &Player, earlier: Option<&EarlierRows>) -> Self {
        let this_season = Self::part(player.stats.appearances, player.stats.avg_rating);
        let rows = earlier.into_iter().flat_map(|earlier| {
            player
                .career
                .iter()
                .filter(|row| earlier.include(row))
                .map(|row| Self::part(row.appearances, row.average_rating.unwrap_or_default()))
        });
        rows.fold(this_season, Self::and)
    }

    fn part(appearances: u32, avg_rating: f32) -> Self {
        let is_rated = crate::match_rating::is_rated(avg_rating);
        Self {
            appearances,
            rated: if is_rated { appearances } else { 0 },
            avg_rating,
        }
    }

    /// Two parts of a year together: a part without a rating leaves the other's as it is.
    fn and(self, other: Self) -> Self {
        let rated = self.rated + other.rated;
        let points = self.avg_rating * self.rated as f32 + other.avg_rating * other.rated as f32;
        Self {
            appearances: self.appearances + other.appearances,
            rated,
            avg_rating: if rated > 0 {
                points / rated as f32
            } else {
                0.0
            },
        }
    }
}

fn retirement_chance(player: &Player, figures: &YearsFigures, age: i32, current_date: Day) -> u32 {
    if age < FIRST_RETIREMENT_AGE {
        return 0;
    }

    let mut chance: u32 = match age {
        33 => 12,
        34 => 24,
        35 => 42,
        36 => 60,
        37 => 78,
        _ => 100,
    };

    if player.contract_end().is_none() || has_expired_contract(player, current_date) {
        chance += 18;
    }
    if player.team_id.is_none() {
        chance += 10;
    }
    if figures.appearances < 10 {
        chance += 8;
    }
    if crate::match_rating::is_rated(figures.avg_rating) {
        if figures.avg_rating <= 6.4 {
            chance += 8;
        }
        if figures.avg_rating >= 7.4 {
            chance = chance.saturating_sub(10);
        }
    }

    chance.min(100)
}

fn should_retire(
    player: &Player,
    figures: &YearsFigures,
    age: i32,
    current_date: Day,
    season: u32,
) -> bool {
    let chance = retirement_chance(player, figures, age, current_date);
    if chance == 0 {
        return false;
    }

    let roll = seeded_value(&player.id, season, "retirement-roll") % 100;
    roll < chance
}

/// Takes a player who retires off his club's sheets and ends his career, with a row for the
/// `open_season` he does not see out. Returns the club he was under contract to, for the
/// agreements his career ends.
fn retire_from_the_game(
    player: &mut Player,
    teams: &mut [Team],
    current_date: Day,
    open_season: Option<&OpenSeason>,
) -> Option<String> {
    if let Some(season) = open_season {
        season.write_rows(player, teams);
    }
    if let Some(team_id) = player.team_id.as_deref()
        && let Some(team) = teams.iter_mut().find(|team| team.id == team_id)
    {
        team.remove_player_references(&player.id);
    }
    let contract_club = player.contract_club_id().map(str::to_string);
    retire_player(player, current_date);
    contract_club
}

fn retire_player(player: &mut Player, current_date: Day) {
    // Recorded first, while his club is still known. It ends the contract: the dates
    // and the wage follow it.
    record_movement(
        player,
        PlayerMovementEntry {
            from_team_id: player.contract_club_id().map(str::to_string),
            ..PlayerMovementEntry::new(iso(current_date), PlayerMovementKind::Retired)
        },
    );
    player.retired = true;
    player.team_id = None;
    player.transfer_listed = false;
    player.loan_listed = false;
}

/// A retiree's agreed transfers and loans end with his career: his offers are cleared, and the
/// user, on either side of a deal, gets the letter a release would send (#1202, #1242).
fn cancel_retirees_agreements(game: &mut Game, retirees: &[(usize, Option<String>)], today: &str) {
    for (index, contract_club) in retirees {
        let letters = crate::contracts::lapsed_registration_messages(
            game,
            *index,
            contract_club.as_deref(),
            today,
        );
        game.players[*index].transfer_offers.clear();
        game.players[*index].loan_offers.clear();
        for letter in letters {
            crate::inbox::emit(game, letter);
        }
    }
}

// New split seasons finish after both halves. Check the oldest started year because
// older saves can have the next Apertura under way when the previous Clausura ends.
fn waiting_for_league_end(competitions: &[League], club: &str) -> bool {
    let tables: Vec<_> = club_league_tables(competitions, club).collect();
    let Some(season) = tables
        .iter()
        .filter(|table| season_has_started(table))
        .map(|table| table.season)
        .min()
    else {
        return false;
    };
    tables.iter().any(|table| {
        table.season == season
            && !is_league_season_ended(table)
            && table
                .fixtures
                .iter()
                .any(|fixture| fixture.counts_for_league_standings())
    })
}

fn clubs_waiting_for_league_end(game: &Game) -> HashSet<String> {
    let competitions = game.competitions_in_play();
    game.teams
        .iter()
        .filter(|team| waiting_for_league_end(competitions, &team.id))
        .map(|team| team.id.clone())
        .collect()
}

pub fn apply_seasonal_aging(game: &mut Game, current_date: Day, season: u32, at: RunAt) {
    let waiting = clubs_waiting_for_league_end(game);
    // The finals this season end stages come after this, from the players who are left. Those an
    // earlier one staged, in another country, have their squads already.
    let at_a_world_cup = players_at_a_world_cup(game);
    let earlier = rows_since_the_last_run(game);
    let world_seed = game.seed;
    let mut retiring = Vec::new();
    for (index, player) in game.players.iter_mut().enumerate() {
        let age = domain::age::age_on_or_unknown(current_date, &player.date_of_birth);
        let mut stream = crate::seed::rng_for_seed(
            world_seed,
            &format!("development/{}", player.id),
            &iso(current_date),
        );
        crate::development::develop_one_season(player, age, world_seed, &mut stream);
        crate::player_rating::refresh_player_derived(player, current_date);

        // A loan follows the borrower. The missed review travels with the player even
        // if his next move puts him on another unfinished calendar. The finals he is picked for come
        // first however long he has waited.
        let playing_club = player.team_id.as_deref();
        let already_waited = player.season_stints.retirement_deferred;
        player.season_stints.retirement_deferred = age >= FIRST_RETIREMENT_AGE
            && (at_a_world_cup.contains(&player.id)
                || (!already_waited && playing_club.is_some_and(|club| waiting.contains(club))));
        if player.season_stints.retirement_deferred {
            continue;
        }
        let figures = YearsFigures::of(player, earlier.as_ref());
        if should_retire(player, &figures, age, current_date, season) {
            retiring.push(index);
        }
    }
    retire_players(game, &retiring, current_date, season, at);
}

/// Ends the careers of the players who stand at `retiring` in `game.players` and archives them under
/// `season`. Those left behind them may stand elsewhere in the list afterwards.
pub(crate) fn retire_players(
    game: &mut Game,
    retiring: &[usize],
    current_date: Day,
    season: u32,
    at: RunAt,
) {
    let open_season = (at == RunAt::MidSeason).then(|| OpenSeason::of(game));
    let today = iso(current_date);
    // Each retiree and the club he was under contract to, for the agreements his career ends.
    let retirees: Vec<(usize, Option<String>)> = retiring
        .iter()
        .map(|&index| {
            let contract_club = retire_from_the_game(
                &mut game.players[index],
                &mut game.teams,
                current_date,
                open_season.as_ref(),
            );
            (index, contract_club)
        })
        .collect();
    cancel_retirees_agreements(game, &retirees, &today);
    crate::retirees::archive_retired_players(game, &today, season);
}

/// Decides the retirements the last yearly run put off because the player's league was still being
/// played, for those whose league has ended. The roll and the season are that run's. A player
/// picked for a World Cup that is still to finish waits for the next review, and so does one who
/// has left his club since. An AI club that loses a player here fills his place the same day, as
/// after the yearly run.
pub(crate) fn hold_put_off_reviews(game: &mut Game, current_date: Day, at: RunAt) {
    let put_off = |player: &Player| player.season_stints.retirement_deferred;
    let Some(season) = game.world_year.season else {
        return;
    };
    if !game.players.iter().any(put_off) {
        return;
    }
    let waiting = clubs_waiting_for_league_end(game);
    let at_a_world_cup = players_at_a_world_cup(game);
    let earlier = rows_behind_a_put_off_review(game);
    let is_due = |player: &Player| {
        let finished = |club: &String| !waiting.contains(club);
        put_off(player)
            && player.team_id.as_ref().is_some_and(finished)
            && !at_a_world_cup.contains(&player.id)
    };
    let mut retiring = Vec::new();
    let mut clubs_left: HashSet<String> = HashSet::new();
    for (index, player) in game.players.iter_mut().enumerate() {
        if !is_due(player) {
            continue;
        }
        player.season_stints.retirement_deferred = false;
        let age = domain::age::age_on_or_unknown(current_date, &player.date_of_birth);
        let figures = YearsFigures::of(player, earlier.as_ref());
        if should_retire(player, &figures, age, current_date, season) {
            clubs_left.extend(player.team_id.clone());
            retiring.push(index);
        }
    }
    if retiring.is_empty() {
        return;
    }
    retire_players(game, &retiring, current_date, season, at);
    // The yearly run has already turned its own retirees into coaches and scouts.
    crate::end_of_season::offer_the_days_retirees(game);
    crate::squad_planning::plan_squads_after_departures(game, &clubs_left, at);
}

/// The players in a squad for World Cup finals with matches still to come. Whoever decides who leaves
/// the game lets them play those first.
pub(crate) fn players_at_a_world_cup(game: &Game) -> HashSet<String> {
    let today = game.clock.today().to_iso();
    let nations: HashSet<&str> = game
        .competitions
        .iter()
        .filter(|cup| crate::world_cup::finals_are_still_to_play(cup, &today))
        .flat_map(|cup| &cup.participant_ids)
        .map(String::as_str)
        .collect();
    game.national_teams
        .iter()
        .filter(|team| nations.contains(team.id.as_str()))
        .flat_map(|team| team.squad_player_ids.iter().cloned())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{RunAt, YearsFigures, hold_put_off_reviews};
    use crate::clock::GameClock;
    use crate::game::Game;
    use domain::date::Day;
    use domain::manager::Manager;
    use domain::player::{CareerEntry, Player, PlayerAttributes, PlayerSeasonStats, Position};
    use domain::team::Team;

    fn apply_seasonal_aging(game: &mut Game, on: Day, season: u32) {
        super::apply_seasonal_aging(game, on, season, RunAt::SeasonEnd);
    }

    fn retirement_chance(player: &Player, age: i32, on: Day) -> u32 {
        super::retirement_chance(player, &YearsFigures::of(player, None), age, on)
    }

    fn make_player(id: &str, dob: &str) -> Player {
        let mut player = Player::new(
            id.to_string(),
            id.to_string(),
            format!("Player {id}"),
            dob.to_string(),
            "England".to_string(),
            Position::Forward,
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
                handling: 20,
                reflexes: 20,
                aerial: 70,
            },
        );
        player.team_id = Some("team1".to_string());
        player
    }

    fn make_game(players: Vec<Player>) -> Game {
        let clock = GameClock::new(Day::from_ymd(2026, 5, 20).unwrap().noon());
        let mut manager = Manager::new(
            "mgr1".to_string(),
            "Alex".to_string(),
            "Manager".to_string(),
            "1980-01-01".to_string(),
            "England".to_string(),
        );
        manager.hire("team1".to_string());

        let team = Team::new(
            "team1".to_string(),
            "Test FC".to_string(),
            "TFC".to_string(),
            "England".to_string(),
            "London".to_string(),
            "Ground".to_string(),
            20_000,
        );

        Game::new(clock, manager, vec![team], players, vec![], vec![])
    }

    /// Given two players of 36 in the same situation, one rated 85 and one rated 60,
    /// When their chance of retiring this summer is read,
    /// Then it is the same: how good a player is does not keep him playing.
    #[test]
    fn a_star_retires_no_later_than_anyone_else_of_his_age() {
        let current_date = Day::from_ymd(2026, 5, 20).unwrap();
        let mut star = make_player("star", "1990-01-01");
        star.ovr = 85;
        let mut journeyman = make_player("journeyman", "1990-01-01");
        journeyman.ovr = 60;

        assert_eq!(
            retirement_chance(&star, 36, current_date),
            retirement_chance(&journeyman, 36, current_date)
        );
    }

    #[test]
    fn deterministic_retirement_favors_older_out_of_contract_players() {
        let current_date = Day::from_ymd(2026, 5, 20).unwrap();
        let mut player = make_player("older-pro", "1988-01-01");
        player.stage_contract_end(Some("2026-05-01".to_string()));
        player.stats = PlayerSeasonStats {
            appearances: 6,
            avg_rating: 6.1,
            ..PlayerSeasonStats::default()
        };

        let age = domain::age::age_on_or_unknown(current_date, &player.date_of_birth);
        let figures = YearsFigures::of(&player, None);
        assert!(super::should_retire(
            &player,
            &figures,
            age,
            current_date,
            1
        ));
    }

    #[test]
    fn apply_seasonal_aging_retires_veteran_and_reduces_pace() {
        let mut veteran = make_player("older-pro", "1988-01-01");
        veteran.stage_contract_start(Some("2023-07-01".to_string()));
        veteran.stage_contract_end(Some("2026-05-01".to_string()));
        veteran.attributes.pace = 20;
        veteran.transfer_listed = true;
        veteran.stats = PlayerSeasonStats {
            appearances: 6,
            avg_rating: 6.1,
            ..PlayerSeasonStats::default()
        };

        let mut game = make_game(vec![veteran]);
        game.teams[0].starting_xi_ids = vec!["older-pro".to_string()];
        game.teams[0].training_groups = vec![domain::team::TrainingGroup {
            id: "group-1".to_string(),
            name: "Core".to_string(),
            focus: domain::team::TrainingFocus::Tactical,
            player_ids: vec!["older-pro".to_string()],
        }];
        game.teams[0].match_roles.captain = Some("older-pro".to_string());
        let current_date = game.clock.today();

        apply_seasonal_aging(&mut game, current_date, 1);

        assert!(
            game.players.is_empty(),
            "he leaves the roster for the archive"
        );
        assert_eq!(game.retired_players.len(), 1);
        assert_eq!(game.retired_players[0].id, "older-pro");
        assert_eq!(game.retired_players[0].retired_on, current_date.to_iso());
        let veteran = game.retired_players[0].to_player();
        assert!(veteran.retired);
        assert_eq!(veteran.team_id, None);
        assert_eq!(
            veteran.contract_start(),
            None,
            "a retired player has no agreement, so neither date survives"
        );
        assert_eq!(veteran.contract_end(), None);
        assert!(!veteran.transfer_listed);
        assert!(veteran.attributes.pace < 20);
        assert!(game.teams[0].starting_xi_ids.is_empty());
        assert!(game.teams[0].training_groups[0].player_ids.is_empty());
        assert_eq!(game.teams[0].match_roles.captain, None);
    }

    /// Retirement ends the contract like any other exit: it is in the history, and
    /// the wage goes with it instead of being left on a player who will never play.
    #[test]
    fn retirement_appends_a_retired_entry_and_zeroes_the_wage() {
        use domain::player::PlayerMovementKind;
        let mut veteran = make_player("older-pro", "1988-01-01");
        veteran.stage_contract_start(Some("2023-07-01".to_string()));
        veteran.stage_contract_end(Some("2026-05-01".to_string()));
        veteran.stage_wage(9_000);
        veteran.stats = PlayerSeasonStats {
            appearances: 6,
            avg_rating: 6.1,
            ..PlayerSeasonStats::default()
        };
        let mut game = make_game(vec![veteran]);
        let current_date = game.clock.today();

        apply_seasonal_aging(&mut game, current_date, 1);

        assert!(game.players.is_empty());
        let veteran = game.retired_players[0].to_player();
        assert!(veteran.retired);
        let entry = veteran
            .movement_history
            .last()
            .expect("retirement is recorded");
        assert_eq!(entry.kind, PlayerMovementKind::Retired);
        assert_eq!(entry.from_team_id.as_deref(), Some("team1"));
        assert_eq!(veteran.wage(), 0, "no wage left on a retired player");
    }
    /// Given a contracted 34-year-old with enough appearances and an unrated season,
    /// when retirement is considered, then only the age term applies.
    #[test]
    fn an_unrated_veteran_has_no_retirement_rating_modifier() {
        let date = Day::from_ymd(2026, 5, 20).unwrap();
        let mut player = make_player("unrated-veteran", "1992-01-01");
        player.stage_contract_end(Some("2027-06-30".to_string()));
        player.stats.appearances = 20;
        player.stats.avg_rating = 0.0;
        assert_eq!(retirement_chance(&player, 34, date), 24);
        player.stats.avg_rating = 6.8;
        assert_eq!(retirement_chance(&player, 34, date), 24);
    }

    /// Given a contracted veteran at a club, with enough appearances, an unrated season and an
    /// ordinary overall,
    /// when his retirement chance is read at each age from 32 to 40,
    /// then it is 0 before 33, then 12, 24, 42, 60 and 78, and certain from 38.
    #[test]
    fn the_retirement_chance_rises_with_each_year_from_33() {
        let date = Day::from_ymd(2026, 5, 20).unwrap();
        let mut player = make_player("ageing-pro", "1990-01-01");
        player.stage_contract_end(Some("2027-06-30".to_string()));
        player.stats.appearances = 20;
        assert!(player.ovr < 80, "an 80+ overall lowers the chance");

        let by_age: Vec<(i32, u32)> = (32..=40)
            .map(|age| (age, retirement_chance(&player, age, date)))
            .collect();

        assert_eq!(
            by_age,
            vec![
                (32, 0),
                (33, 12),
                (34, 24),
                (35, 42),
                (36, 60),
                (37, 78),
                (38, 100),
                (39, 100),
                (40, 100),
            ]
        );
    }

    /// Given an old save storing the numeric zero sentinel, when the player is loaded,
    /// then his unrated season has no retirement penalty.
    #[test]
    fn a_loaded_unrated_veteran_keeps_the_neutral_retirement_chance() {
        let mut player = make_player("loaded-unrated", "1992-01-01");
        player.stage_contract_end(Some("2027-06-30".to_string()));
        player.stats.appearances = 20;
        let json = serde_json::to_string(&player).unwrap();
        let loaded: Player = serde_json::from_str(&json).unwrap();
        assert_eq!(loaded.stats.avg_rating, 0.0);
        assert_eq!(
            retirement_chance(&loaded, 34, Day::from_ymd(2026, 5, 20).unwrap()),
            24
        );
    }

    /// Given a rated veteran, when retirement is considered, then established poor/good modifiers survive.
    #[test]
    fn a_rated_veteran_keeps_the_existing_retirement_modifiers() {
        let date = Day::from_ymd(2026, 5, 20).unwrap();
        let mut player = make_player("rated-veteran", "1992-01-01");
        player.stage_contract_end(Some("2027-06-30".to_string()));
        player.stats.appearances = 20;
        player.stats.avg_rating = 6.4;
        assert_eq!(retirement_chance(&player, 34, date), 32);
        player.stats.avg_rating = 7.4;
        assert_eq!(retirement_chance(&player, 34, date), 14);
    }

    /// A 34-year-old at his club under contract to 2027, with 20 appearances and an unrated
    /// season: a chance of 24, the age term alone.
    fn contracted_veteran(id: &str) -> Player {
        let mut player = make_player(id, "1992-01-01");
        player.stage_contract_end(Some("2027-06-30".to_string()));
        player.stats.appearances = 20;
        player
    }

    fn the_season_end() -> Day {
        Day::from_ymd(2026, 5, 20).unwrap()
    }

    /// Given two contracted 34-year-olds, one with 9 appearances and one with 10,
    /// When their retirement chance is read,
    /// Then it is 32 and 24: fewer than ten appearances adds 8
    #[test]
    fn a_veteran_with_fewer_than_ten_appearances_is_likelier_to_retire() {
        let mut nine = contracted_veteran("nine");
        nine.stats.appearances = 9;
        let mut ten = contracted_veteran("ten");
        ten.stats.appearances = 10;

        assert_eq!(
            (
                retirement_chance(&nine, 34, the_season_end()),
                retirement_chance(&ten, 34, the_season_end())
            ),
            (32, 24)
        );
    }

    fn career_row(
        season: u32,
        began_on: &str,
        appearances: u32,
        rating: Option<f32>,
    ) -> CareerEntry {
        CareerEntry {
            season,
            team_id: "team1".to_string(),
            appearances,
            season_began_on: Some(began_on.to_string()),
            average_rating: rating,
            ..CareerEntry::default()
        }
    }

    /// A game whose last yearly run was on `run_on`, and whose season ended on 23 February 2027
    /// with rows for the matches since 15 May 2026.
    fn game_since(player: Player, run_on: &str) -> Game {
        let mut game = make_game(vec![player]);
        game.last_season_rollover_on = Some(run_on.to_string());
        game.world_year = crate::end_of_season::WorldYear {
            season: Some(2025),
            last_rollover_on: Some("2027-02-23".to_string()),
            rollover_before_on: Some("2026-05-15".to_string()),
            last_rollover_season: Some(2026),
            known: true,
            ..Default::default()
        };
        game
    }

    /// Given a veteran with 30 matches before a season end that did not run the yearly work, 3
    ///       since, and 20 the year before
    /// When the year's figures are read at the next run
    /// Then he has 33, rated by the match over both parts.
    #[test]
    fn a_year_cut_by_a_season_end_counts_the_matches_on_both_sides_of_it() {
        let mut veteran = contracted_veteran("mover");
        veteran.stats.appearances = 3;
        veteran.stats.avg_rating = 6.0;
        veteran.career = vec![
            career_row(2025, "2025-05-15", 20, Some(6.0)),
            career_row(2026, "2026-05-15", 30, Some(7.1)),
        ];
        let game = game_since(veteran, "2026-05-15");

        let year = YearsFigures::of(
            &game.players[0],
            crate::end_of_season::rows_since_the_last_run(&game).as_ref(),
        );

        assert_eq!(year.appearances, 33);
        assert!((year.avg_rating - 7.0).abs() < 0.001, "{}", year.avg_rating);
    }

    /// Given a yearly run at England's season end in May, season ends in Norway in November and in
    ///       Brazil in December, and a veteran with 30 matches before the first, 1 between them and
    ///       1 since
    /// When the year's figures are read at the next run
    /// Then he has 32, and not the 20 of the season before the run.
    #[test]
    fn a_year_cut_by_two_season_ends_counts_the_matches_of_all_three_parts() {
        let mut veteran = contracted_veteran("traveller");
        veteran.stats.appearances = 1;
        veteran.career = vec![
            career_row(2025, "2025-05-15", 20, None),
            career_row(2026, "2026-05-15", 30, None),
            career_row(2026, "2026-11-20", 1, None),
        ];
        let mut game = game_since(veteran, "2026-05-15");
        game.world_year.last_rollover_on = Some("2026-12-06".to_string());
        game.world_year.rollover_before_on = Some("2026-11-20".to_string());
        game.world_year.rollover_before_season = Some(2026);

        let earlier = crate::end_of_season::rows_since_the_last_run(&game);
        let year = YearsFigures::of(&game.players[0], earlier.as_ref());

        assert_eq!(year.appearances, 32);
    }

    /// Given a veteran with 20 matches nobody rated, and two spells of 10 rated 8.0 and 6.0
    /// When the year's figures are read
    /// Then he has 40, rated 7.0: the unrated matches weigh on neither side.
    #[test]
    fn matches_nobody_rated_do_not_weigh_in_the_years_rating() {
        let mut veteran = contracted_veteran("two-spells");
        veteran.stats.appearances = 20;
        veteran.stats.avg_rating = 0.0;
        veteran.career = vec![
            career_row(2026, "2026-05-15", 10, Some(8.0)),
            career_row(2026, "2026-05-15", 10, Some(6.0)),
        ];
        let game = game_since(veteran, "2026-05-15");

        let year = YearsFigures::of(
            &game.players[0],
            crate::end_of_season::rows_since_the_last_run(&game).as_ref(),
        );

        assert_eq!(year.appearances, 40);
        assert!((year.avg_rating - 7.0).abs() < 0.001, "{}", year.avg_rating);
    }

    /// Given a veteran whose season ended on the day of the last yearly run
    /// When the year's figures are read at the next run
    /// Then they are this season's alone: that season end closed the year before.
    #[test]
    fn a_manager_who_stays_has_his_players_judged_on_the_season_alone() {
        let mut veteran = contracted_veteran("stayer");
        veteran.stats.appearances = 3;
        veteran.career = vec![career_row(2026, "2026-05-15", 30, Some(7.0))];
        let game = game_since(veteran, "2027-02-23");

        assert!(crate::end_of_season::rows_since_the_last_run(&game).is_none());
    }

    /// Given two veterans whose review was put off, one with 30 matches before the season end
    ///       that put it off and one with none, and 3 each since
    /// When their year is read for the review
    /// Then only the second is short of ten matches.
    #[test]
    fn a_put_off_review_counts_the_matches_before_the_rollover() {
        let appearances_in = |rows: Vec<CareerEntry>| {
            let mut veteran = contracted_veteran("waiting");
            veteran.stats.appearances = 3;
            veteran.career = rows;
            let game = game_since(veteran, "2027-02-23");
            let earlier = crate::end_of_season::rows_behind_a_put_off_review(&game);
            YearsFigures::of(&game.players[0], earlier.as_ref()).appearances
        };

        assert_eq!(
            (
                appearances_in(vec![career_row(2026, "2026-05-15", 30, None)]),
                appearances_in(vec![]),
            ),
            (33, 3)
        );
    }

    /// A player who is sure to retire at his next review, with 3 matches and a goal since the last
    /// season end, whose review was put off on 23 February 2027.
    fn waiting_veteran(id: &str) -> Player {
        let mut player = make_player(id, "1988-01-01");
        player.season_stints.retirement_deferred = true;
        player.stats.appearances = 3;
        player.stats.goals = 1;
        player
    }

    fn hold_reviews_in_april(game: &mut Game) {
        game.clock.current_date = Day::from_ymd(2027, 4, 20).unwrap().noon();
        let today = Day::from_ymd(2027, 4, 20).unwrap();
        hold_put_off_reviews(game, today, RunAt::MidSeason);
    }

    fn ids(game: &Game) -> Vec<&str> {
        game.players.iter().map(|p| p.id.as_str()).collect()
    }

    /// Given a player whose review was put off and whose club has no league left to play, one with
    ///       no review owed, and one who has left his club since
    /// When the put-off reviews are held
    /// Then only the first has retired, under the season of the run that put it off.
    #[test]
    fn a_put_off_review_is_held_once_the_league_has_ended() {
        let mut game = game_since(waiting_veteran("waiting"), "2027-02-23");
        game.players.push(make_player("playing", "1988-01-01"));
        let mut released = waiting_veteran("released");
        released.team_id = None;
        game.players.push(released);

        hold_reviews_in_april(&mut game);

        assert_eq!(ids(&game), ["playing", "released"]);
        let retired = &game.retired_players[0];
        assert_eq!(
            (retired.retired_season, retired.retired_on.as_str()),
            (2025, "2027-04-20")
        );
    }

    /// Given a player whose review was put off and whose club still has a league match to play
    /// When another country's league closes and the put-off reviews are held
    /// Then he plays on, and his review is still owed.
    #[test]
    fn a_put_off_review_waits_while_the_players_league_goes_on() {
        let mut game = game_since(waiting_veteran("waiting"), "2027-02-23");
        let mut league = crate::schedule::generate_league(
            "League",
            2027,
            &["team1".into(), "team2".into()],
            Day::from_ymd(2027, 4, 1).unwrap().midnight(),
        );
        league.fixtures[0].status = domain::league::FixtureStatus::Completed;
        game.competitions.push(league);

        hold_reviews_in_april(&mut game);

        assert_eq!(ids(&game), ["waiting"]);
        assert!(game.players[0].season_stints.retirement_deferred);
    }

    /// Given a player who retires in the middle of the season with 3 matches and a goal in it
    /// When his put-off review is held
    /// Then his career ends with a row for them, and he is on the market as a manager.
    #[test]
    fn a_player_who_retires_mid_season_keeps_the_matches_of_that_season() {
        let mut game = game_since(waiting_veteran("waiting"), "2027-02-23");

        hold_reviews_in_april(&mut game);

        let last = game.retired_players[0].career.last().expect("a last row");
        assert_eq!((last.appearances, last.goals), (3, 1));
        assert_eq!(last.season_began_on.as_deref(), Some("2027-02-23"));
        assert!(game.managers.iter().any(|m| m.id == "mgr_retired_waiting"));
    }

    /// Given a player whose league has ended, picked for a World Cup that is still to be played
    /// When the put-off reviews are held
    /// Then he is still in the game, and his review is still owed.
    #[test]
    fn a_player_picked_for_a_world_cup_is_not_reviewed_before_it() {
        let mut game = game_since(waiting_veteran("star"), "2027-02-23");
        let kickoff = Day::from_ymd(2027, 6, 12).unwrap();
        crate::test_support::pick_for_a_world_cup(&mut game, &["star"], kickoff);

        hold_reviews_in_april(&mut game);

        assert_eq!(ids(&game), ["star"]);
        assert!(game.players[0].season_stints.retirement_deferred);
    }

    /// Given two players of 39 whose leagues have ended, one of them in the squad for a World Cup
    ///       that a season end abroad put on the calendar
    /// When a season end runs the yearly work before the finals
    /// Then only the other has retired: the review of the one picked is owed.
    #[test]
    fn a_season_end_retires_nobody_picked_for_a_world_cup_already_staged() {
        let mut star = waiting_veteran("star");
        star.season_stints.retirement_deferred = false;
        let mut game = game_since(star.clone(), "2027-02-23");
        star.id = "other".into();
        game.players.push(star);
        let kickoff = Day::from_ymd(2027, 6, 12).unwrap();
        crate::test_support::pick_for_a_world_cup(&mut game, &["star"], kickoff);

        let in_april = Day::from_ymd(2027, 4, 20).unwrap();
        apply_seasonal_aging(&mut game, in_april, 2026);

        assert_eq!(ids(&game), ["star"]);
        assert!(game.players[0].season_stints.retirement_deferred);
    }

    /// Given a player of 39 in the squad for a World Cup still to be played, whose review the season
    ///       end before had already put off
    /// When a season end runs the yearly work before the finals
    /// Then he has not retired, and his review is still owed.
    #[test]
    fn a_player_picked_for_a_world_cup_waits_for_it_a_second_time() {
        let mut game = game_since(waiting_veteran("star"), "2027-02-23");
        let kickoff = Day::from_ymd(2027, 6, 12).unwrap();
        crate::test_support::pick_for_a_world_cup(&mut game, &["star"], kickoff);

        let in_april = Day::from_ymd(2027, 4, 20).unwrap();
        apply_seasonal_aging(&mut game, in_april, 2026);

        assert_eq!(ids(&game), ["star"]);
        assert!(game.players[0].season_stints.retirement_deferred);
    }

    /// Given a 34-year-old whose contract ended on 1 May
    /// When his retirement chance is read on 20 May
    /// Then it is 42: an expired contract adds 18
    #[test]
    fn an_out_of_contract_veteran_is_likelier_to_retire() {
        let mut player = contracted_veteran("expired");
        player.stage_contract_end(Some("2026-05-01".to_string()));

        assert_eq!(retirement_chance(&player, 34, the_season_end()), 42);
    }

    /// Given a 34-year-old with no contract on record
    /// When his retirement chance is read
    /// Then it is 42: no contract adds the same 18 as an expired one
    #[test]
    fn a_veteran_with_no_contract_on_record_is_likelier_to_retire() {
        let mut player = contracted_veteran("no-contract");
        player.stage_contract_end(None);

        assert_eq!(retirement_chance(&player, 34, the_season_end()), 42);
    }

    /// Given a 34-year-old under contract but with no club
    /// When his retirement chance is read
    /// Then it is 34: having no club adds 10
    #[test]
    fn a_veteran_without_a_club_is_likelier_to_retire() {
        let mut player = contracted_veteran("clubless");
        player.team_id = None;

        assert_eq!(retirement_chance(&player, 34, the_season_end()), 34);
    }

    /// A cohort of `count` players of `age` rated like `make_player`, with the given ceiling, in a
    /// game that has played one season of ageing: the mean change in rating of the players still on
    /// the roster afterwards (the retirees leave it, and are not part of the average).
    fn mean_change_after_a_season(age: i32, potential: u8, count: usize) -> f64 {
        let born = format!("{}-01-01", 2026 - age);
        let players: Vec<Player> = (0..count)
            .map(|n| {
                let mut player = make_player(&format!("cohort-{age}-{n}"), &born);
                player.stage_contract_end(Some("2030-06-30".to_string()));
                crate::player_rating::refresh_player_derived(
                    &mut player,
                    Day::from_ymd(2026, 5, 20).unwrap(),
                );
                player.potential = potential;
                player
            })
            .collect();
        let before: std::collections::HashMap<String, f64> = players
            .iter()
            .map(|p| (p.id.clone(), f64::from(p.ovr)))
            .collect();
        let mut game = make_game(players);
        let date = game.clock.today();

        apply_seasonal_aging(&mut game, date, 1);

        let changes: Vec<f64> = game
            .players
            .iter()
            .map(|after| f64::from(after.ovr) - before[&after.id])
            .collect();
        assert!(!changes.is_empty(), "the whole cohort retired");
        changes.iter().sum::<f64>() / changes.len() as f64
    }

    /// Given a cohort of 17-year-olds with room to grow and a cohort of 35-year-olds,
    /// When a season of ageing is applied,
    /// Then the young gain rating on average and the old lose it.
    #[test]
    fn a_season_develops_the_young_and_wears_the_old() {
        assert!(mean_change_after_a_season(17, 90, 80) > 2.0);
        // Flat-70 attributes, a ceiling at the rating: the mean change of the players who stay.
        assert!(mean_change_after_a_season(35, 70, 200) < -1.0);
    }

    /// Given a save written before ceilings followed decline, in which a 32-year-old rated 70
    /// still carries a ceiling of 90,
    /// When his next summer's ageing runs (no rewrite on load),
    /// Then his ceiling has come down to his rating, and stays there the summer after.
    #[test]
    fn an_old_saves_veteran_loses_his_stale_ceiling_at_the_next_summer() {
        let mut veteran = make_player("old-save", "1994-01-01");
        veteran.stage_contract_end(Some("2031-06-30".to_string()));
        veteran.potential = 90;
        let mut game = make_game(vec![veteran]);
        let date = game.clock.today();
        assert_eq!(
            game.players[0].potential, 90,
            "the save is loaded as it was"
        );

        apply_seasonal_aging(&mut game, date, 1);

        let after = &game.players[0];
        assert_eq!(
            after.potential, after.ovr,
            "ceiling came down with the rating"
        );
        let next = date.checked_add_months(12).unwrap();
        apply_seasonal_aging(&mut game, next, 2);
        // He may retire in his second summer; if he plays on, his ceiling is still his rating.
        if let Some(after) = game.players.first() {
            assert_eq!(after.potential, after.ovr);
        }
    }

    /// Given a cohort of 26-year-olds rated 70 with a ceiling of 85,
    /// When a season of ageing is applied,
    /// Then they are still growing: development tapers, it does not stop at 26.
    #[test]
    fn development_tapers_through_the_late_twenties_and_does_not_stop_dead() {
        let at_26 = mean_change_after_a_season(26, 85, 120);
        let at_30 = mean_change_after_a_season(30, 85, 120);
        assert!(at_26 > 0.0, "26-year-olds changed by {at_26}");
        assert!(at_26 > at_30, "26: {at_26}, 30: {at_30}");
    }
}
