//! The awards of a league whose season was under way when the manager took a job in it.

use super::league_awards::recorded;
use super::*;
use domain::stats::{PlayerMatchStatsRecord, StatsState};
use domain::world_history::HistoricalPlayerAwardWinner;
use ofm_core::{firing, job_offers, matchday, schedule, turn};

const NEW_CLUB: &str = "bra-new";
const MATCHDAY_HE_ARRIVES: u32 = 20;

/// Two players or more for every place, so injuries over a season still leave a side to field.
fn squad(club: &str) -> Vec<Player> {
    [
        (Position::Goalkeeper, 2),
        (Position::RightBack, 2),
        (Position::CenterBack, 4),
        (Position::LeftBack, 2),
        (Position::CentralMidfielder, 6),
        (Position::Forward, 4),
    ]
    .into_iter()
    .flat_map(|(position, count)| vec![position; count])
    .enumerate()
    .map(|(index, position)| {
        let id = format!("{club}-{index}");
        make_player(&id, &id, club, position)
    })
    .collect()
}

/// A manager sacked in England, on the day a Brazilian league of twelve clubs opens its 22 matchdays.
/// The career follows only England, which has a match left in December, so Brazil's season ends first.
fn out_of_work_as_brazil_kicks_off() -> Game {
    let mut game = sacked_from("team1");
    game.seed = 57;
    game.clock = GameClock::new(Utc.with_ymd_and_hms(2027, 2, 6, 12, 0, 0).unwrap());
    game.competitions.truncate(1);
    let mut in_december = make_completed_fixture("in-december", "team2", "team1", 0, 0);
    in_december.date = "2027-12-04".into();
    in_december.status = FixtureStatus::Scheduled;
    in_december.result = None;
    game.competitions[0].fixtures.push(in_december);

    let mut clubs = vec![NEW_CLUB.to_string()];
    clubs.extend((2..=12).map(|place| format!("bra-{place}")));
    let mut brazil = schedule::generate_league("Brazil", 2027, &clubs, game.clock.get_date());
    brazil.id = "bra-1".into();
    brazil.country_id = Some("BR".into());
    brazil.priority = 1;
    brazil.season_start_month = 2;
    brazil.season_start_day = 6;
    for fixture in &mut brazil.fixtures {
        fixture.competition_id = "bra-1".into();
    }
    game.competitions.push(brazil);
    game.followed_competition_ids = vec!["eng-1".into()];

    game.teams.truncate(2);
    game.teams
        .extend(clubs.iter().map(|club| make_club(club, "BR", 500)));
    game.players = game.teams.iter().flat_map(|team| squad(&team.id)).collect();
    game.sync_legacy_league();
    game
}

fn brazil(game: &Game) -> &League {
    game.competition_by_id("bra-1").unwrap()
}

/// Plays days while `goes_on`, the user's own matches as he plays them, and gives the row each match
/// left for each of its players.
fn play_while(game: &mut Game, goes_on: impl Fn(&Game) -> bool) -> StatsState {
    let mut rows = StatsState::default();
    for _ in 0..250 {
        if !goes_on(game) {
            return rows;
        }
        let today = game.clock.today().to_iso();
        let mut keep = |played: StatsState| rows.append(played);
        match game.scheduled_user_fixture_on(&today) {
            Some((competition, fixture)) => {
                matchday::play_user_matchday_with_capture(game, competition, fixture, &mut keep)
                    .expect("the user's match is played");
            }
            None => turn::process_day_with_capture(game, &mut keep),
        }
    }
    panic!("still playing on {}", game.clock.today().to_iso());
}

fn take_over_the_new_club(game: &mut Game) {
    let today = game.clock.today().to_iso();
    // The club found a manager of its own in the months it had none.
    firing::fire_ai_manager_for_team(game, NEW_CLUB, &today);
    job_offers::hire_manager(game, NEW_CLUB, &today).expect("the post is vacant");
}

/// One figure of each player, added up from his league matches in `parts` of a season.
fn totals(
    parts: &[&StatsState],
    figure: fn(&PlayerMatchStatsRecord<&str>) -> u8,
) -> HashMap<String, u32> {
    let mut totals: HashMap<String, u32> = HashMap::new();
    for row in parts.iter().flat_map(|part| part.player_matches()) {
        if row.competition == FixtureCompetition::League {
            *totals.entry(row.player_id.to_string()).or_insert(0) += u32::from(figure(&row));
        }
    }
    totals
}

/// `winner` has the most of `figure` over the whole season, with each match counted once. The most
/// anyone has since the job has to be less, or a count that began there would pass too.
fn assert_won_over_the_whole_season(
    winner: &Option<HistoricalPlayerAwardWinner>,
    [before_the_job, since_the_job]: [&StatsState; 2],
    figure: fn(&PlayerMatchStatsRecord<&str>) -> u8,
) {
    let most = |totals: &HashMap<String, u32>| totals.values().copied().max().unwrap_or(0);
    let season = totals(&[before_the_job, since_the_job], figure);
    let most_in_the_season = most(&season);
    assert!(most(&totals(&[since_the_job], figure)) < most_in_the_season);

    let winner = winner.as_ref().expect("a winner");
    assert_eq!(winner.value, f64::from(most_in_the_season));
    assert_eq!(season[&winner.player_id], most_in_the_season);
}

/// Given a manager out of work, and a league the career does not follow, played up to matchday 20
/// When he takes over one of its clubs that day, and the season is played out and rolls over
/// Then its top scorer, its top assister and the player with the most appearances are those of all its
///      matches, the ones before he came included, and none is counted twice
#[test]
fn a_league_joined_in_mid_season_gives_its_awards_for_the_whole_season() {
    let mut game = out_of_work_as_brazil_kicks_off();
    let arrives_on = brazil(&game)
        .fixtures
        .iter()
        .find(|fixture| fixture.matchday == MATCHDAY_HE_ARRIVES)
        .map(|fixture| fixture.date.clone())
        .expect("a matchday 20");
    let before_the_job = play_while(&mut game, |game| game.clock.today().to_iso() < arrives_on);
    assert_eq!(game.followed_competition_ids, ["eng-1"]);

    take_over_the_new_club(&mut game);
    let since_the_job = play_while(&mut game, |game| {
        brazil(game)
            .fixtures
            .iter()
            .any(|fixture| fixture.status == FixtureStatus::Scheduled)
    });
    assert_eq!(game.manager.team_id.as_deref(), Some(NEW_CLUB));
    advance_to_next_season(&mut game).expect("Brazil's season is over");

    let awards = recorded(&game, "bra-1", 2027);
    let season = [&before_the_job, &since_the_job];
    assert_won_over_the_whole_season(&awards.golden_boot, season, |row| row.goals);
    assert_won_over_the_whole_season(&awards.assist_king, season, |row| row.assists);
    // A row is a match he came on in, whatever he did in it.
    assert_won_over_the_whole_season(&awards.most_appearances, season, |_| 1);
}
