use crate::end_of_season;
use crate::finances;
use crate::game::{BoardObjective, Game, ObjectiveType};
use chrono::Datelike;
use domain::board::{MandateKind, SeasonMandate};
use domain::league::{BerthRule, CompetitionType, FixtureStatus, League};
use domain::message::*;
use domain::team::Team;
use serde::Serialize;
use std::collections::HashMap;
use ts_rs::TS;

/// What the board will ask of a club's season once its manager is hired: the place and the
/// points that meet its mandate, and a description of the place. The team-selection screen and
/// the board both read it from the club's stored mandate (#1510).
#[derive(Debug, Serialize, PartialEq, Eq, TS)]
pub struct OpeningExpectation {
    #[serde(default)]
    pub target_position: u32,
    #[serde(default)]
    pub points_floor: u32,
    #[serde(default)]
    pub label_key: String,
}

/// The share of the wage budget the board lets wages take.
const WAGE_BUDGET_PERCENT: u32 = 100;
/// Places above the relegation zone a target can be and still read as a fight against the drop.
const SURVIVAL_MARGIN: u32 = 2;

/// The words for a position target in a league of `league_size` clubs whose bottom
/// `relegation_places` go down: the title, the top half, mid-table, or staying up. Only a target
/// within two places of the drop reads as a fight against it; a league nobody leaves is mid-table
/// all the way down.
fn expectation_label(target: u32, league_size: u32, relegation_places: u32) -> &'static str {
    let halfway = league_size.div_ceil(2);
    let lowest_place_clear_of_the_fight =
        league_size.saturating_sub(relegation_places + SURVIVAL_MARGIN);
    if target == 1 {
        "teamSelect.expectations.title"
    } else if target < halfway {
        "teamSelect.expectations.topHalf"
    } else if relegation_places > 0 && target > lowest_place_clear_of_the_fight {
        "teamSelect.expectations.survival"
    } else {
        "teamSelect.expectations.midTable"
    }
}

fn target_earns_continental_place(game: &Game, league: &League, target: u32) -> bool {
    league.berths.iter().any(|berth| {
        let in_range = match berth.rule {
            BerthRule::PositionRange { from, to } => (from..=to).contains(&target),
            BerthRule::CupWinner | BerthRule::PlayoffWinner { .. } => false,
        };
        in_range
            && game.competitions_in_play().iter().any(|competition| {
                competition.id == berth.target
                    && competition.kind == CompetitionType::ContinentalClub
            })
    })
}

/// How many clubs go down from `league` into the division below it, as the season rollover moves
/// them; 0 for the bottom division and for a league outside any ladder.
fn relegation_places(game: &Game, league: &League) -> u32 {
    let rungs = end_of_season::ladder_rungs(game);
    let Some((tier, _)) = rungs.iter().find(|(_, rung)| rung.id == league.id) else {
        return 0;
    };
    rungs
        .iter()
        .find(|(below_tier, below)| {
            *below_tier == tier + 1 && below.country_id == league.country_id
        })
        .map_or(0, |(_, below)| {
            crate::promotion::relegation_count(division_size(league), division_size(below)) as u32
        })
}

fn division_size(league: &League) -> usize {
    if league.participant_ids.is_empty() {
        league.standings.len()
    } else {
        league.participant_ids.len()
    }
}

/// The edition `mandate` is for, while it is still being played.
fn league_of<'a>(game: &'a Game, mandate: &SeasonMandate) -> Option<&'a League> {
    game.competitions
        .iter()
        .find(|league| league.id == mandate.competition_id && league.season == mandate.season)
}

/// The mandate of `club_id`'s current league edition for the whole edition, if the board set one.
fn edition_mandate<'a>(game: &'a Game, club_id: &str) -> Option<&'a SeasonMandate> {
    game.board.mandates.iter().find(|mandate| {
        mandate.kind == MandateKind::FullEdition
            && mandate.club_id == club_id
            && league_of(game, mandate).is_some()
    })
}

/// The mandate that binds the manager of `stint_id` at `club_id`: the contract for the matches
/// left when the stint took over mid-edition, else the club's mandate for the whole edition.
fn mandate_in_force<'a>(
    game: &'a Game,
    club_id: &str,
    stint_id: Option<u64>,
) -> Option<&'a SeasonMandate> {
    let contract = stint_id.and_then(|stint_id| {
        game.board.mandates.iter().find(|mandate| {
            mandate.kind == MandateKind::Remaining
                && mandate.stint_id == Some(stint_id)
                && league_of(game, mandate).is_some()
        })
    });
    contract.or_else(|| edition_mandate(game, club_id))
}

/// What the board will ask of `team` when it hires a manager, or `None` for a club it has set no
/// mandate for: one that cannot field a side, or whose league has none yet.
pub(crate) fn opening_expectation(game: &Game, team: &Team) -> Option<OpeningExpectation> {
    let mandate = edition_mandate(game, &team.id)?;
    let target = mandate.position_target?;
    let league = league_of(game, mandate)?;
    let label_key = if target != 1 && target_earns_continental_place(game, league, target) {
        // Winning the title stays the stronger description, even when it also earns a berth.
        "teamSelect.expectations.continental"
    } else {
        expectation_label(
            target,
            division_size(league) as u32,
            relegation_places(game, league),
        )
    };
    Some(OpeningExpectation {
        target_position: target,
        points_floor: mandate.points_floor,
        label_key: label_key.into(),
    })
}

/// Keyed on the club as well as the season: a manager who moves mid-season gets the new board's
/// briefing instead of matching the old club's already-emitted id (#1511).
fn board_message_id(team_id: &str, season: u32) -> String {
    format!("board_objectives_{}_{}", team_id, season)
}

/// The board's letter setting out its mandate, and the targets measured on the season's totals.
fn build_objectives_message(
    mandate: &SeasonMandate,
    totals: SeasonTotals,
    team_id: &str,
    season: u32,
    today: String,
) -> InboxMessage {
    let mut params = HashMap::new();
    params.insert("season".to_string(), season.to_string());
    params.insert(
        "pointsTarget".to_string(),
        (totals.points + mandate.points_floor).to_string(),
    );
    params.insert(
        "winTarget".to_string(),
        (totals.wins + mandate.expected_wins).to_string(),
    );
    params.insert("financeTarget".to_string(), WAGE_BUDGET_PERCENT.to_string());
    let body = match mandate.position_target {
        Some(target) => {
            params.insert("expectedPos".to_string(), target.to_string());
            "be.msg.boardObjectives.body"
        }
        None => {
            params.insert("games".to_string(), mandate.games.to_string());
            params.insert("pointsSoFar".to_string(), totals.points.to_string());
            "be.msg.boardObjectives.remainingBody"
        }
    };

    InboxMessage::new(
        board_message_id(team_id, season),
        "be.msg.boardObjectives.subject".to_string(),
        body.to_string(),
        "be.sender.boardOfDirectors".to_string(),
        today,
    )
    .with_category(MessageCategory::BoardDirective)
    .with_priority(MessagePriority::High)
    .with_sender_role("Chairman")
    .with_i18n("be.msg.boardObjectives.subject", body, params)
    .with_sender_i18n("be.sender.boardOfDirectors", "be.role.chairman")
}

fn satisfaction_delta(met_count: usize, total: usize) -> i8 {
    if met_count == total {
        15
    } else if met_count * 2 > total {
        5
    } else if met_count > 0 {
        -5
    } else {
        -15
    }
}

/// The club's league points, wins and goals so far this season.
#[derive(Debug, Clone, Copy, Default)]
struct SeasonTotals {
    points: u32,
    wins: u32,
    goals: u32,
}

/// The club's league totals so far, measured the same way when objectives are set and when their
/// progress is evaluated.
fn season_totals(game: &Game, team_id: &str) -> SeasonTotals {
    let league = match game.user_league() {
        Some(league) => league,
        None => return SeasonTotals::default(),
    };
    let row = league
        .standings
        .iter()
        .find(|standing| standing.team_id == team_id);
    let goals = league
        .fixtures
        .iter()
        .filter(|fixture| {
            fixture.competition.is_competitive() && fixture.status == FixtureStatus::Completed
        })
        .map(|fixture| {
            fixture.result.as_ref().map_or(0, |result| {
                if fixture.home_team_id == team_id {
                    u32::from(result.home_goals)
                } else if fixture.away_team_id == team_id {
                    u32::from(result.away_goals)
                } else {
                    0
                }
            })
        })
        .sum();
    SeasonTotals {
        points: row.map_or(0, |standing| standing.points),
        wins: row.map_or(0, |standing| standing.won),
        goals,
    }
}

/// Sets the user's objectives for the season from the board's mandate, if the club has none yet.
///
/// The targets are season totals, as the table shows them: a manager who took over mid-season
/// is asked for the club's points so far plus the contract's points from the matches left, so
/// only the run-in counts. A club the board has set no mandate for gets no objectives.
pub fn generate_objectives(game: &mut Game) {
    if !game.board_objectives.is_empty() {
        return;
    }
    let Some(user_team_id) = game.manager.team_id.clone() else {
        return;
    };
    // An appointment made today has its contract issued here, before the board reads it.
    crate::board_expectations::issue_missing_mandates(game);
    let stint_id = crate::board_state::open_stint_id(&game.board, &game.manager.id, &user_team_id);
    let Some(mandate) = mandate_in_force(game, &user_team_id, stint_id).cloned() else {
        return;
    };
    let totals = season_totals(game, &user_team_id);

    let objective = |id: &str, objective_type: ObjectiveType, target: u32| BoardObjective {
        id: id.to_string(),
        description: format!("boardObjectives.objective.{objective_type:?}"),
        target,
        objective_type,
        met: false,
    };
    let mut objectives = Vec::new();
    if let Some(target) = mandate.position_target {
        objectives.push(objective(
            "obj_position",
            ObjectiveType::LeaguePosition,
            target,
        ));
    }
    objectives.push(objective(
        "obj_points",
        ObjectiveType::LeaguePoints,
        totals.points + mandate.points_floor,
    ));
    objectives.push(objective(
        "obj_wins",
        ObjectiveType::Wins,
        totals.wins + mandate.expected_wins,
    ));
    objectives.push(objective(
        "obj_finance",
        ObjectiveType::FinancialStability,
        WAGE_BUDGET_PERCENT,
    ));
    game.board_objectives = objectives;

    let today = game.clock.current_date.format("%Y-%m-%d").to_string();
    let season = game
        .user_league()
        .map(|league| league.season)
        .unwrap_or_else(|| game.clock.current_date.year().max(0) as u32);
    let msg_id = board_message_id(&user_team_id, season);
    // The ledger, not the mailbox: a message the player deleted was still sent.
    if !game.emitted_events.contains(&msg_id) {
        let msg = build_objectives_message(&mandate, totals, &user_team_id, season, today);
        crate::inbox::emit(game, msg);
    }
}

/// Replace the manager's objectives with the current club's. A manager who moves club mid-season
/// is judged on the new board's contract for the matches left, not the old board's (#1511).
pub fn reassign_objectives(game: &mut Game) {
    game.board_objectives.clear();
    generate_objectives(game);
    // The flags start false. An appointment after the last match would otherwise reach a
    // rollover that judges the new manager on objectives that were never evaluated (#1511).
    update_objective_progress(game);
}

/// Update objective progress based on current standings. Called daily.
pub fn update_objective_progress(game: &mut Game) {
    let user_team_id = match &game.manager.team_id {
        Some(id) => id.clone(),
        None => return,
    };

    let league = match game.user_league() {
        Some(l) => l,
        None => return,
    };

    let standings = league.sorted_standings();
    let user_pos = standings
        .iter()
        .position(|s| s.team_id == user_team_id)
        .map(|i| (i + 1) as u32)
        .unwrap_or(99);
    let league_complete = end_of_season::is_league_complete(league);
    let totals = season_totals(game, &user_team_id);
    let finance_snapshot = finances::team_finance_snapshot(game, &user_team_id);

    for obj in game.board_objectives.iter_mut() {
        obj.met = league_complete
            && match obj.objective_type {
                ObjectiveType::LeaguePosition => user_pos <= obj.target,
                ObjectiveType::LeaguePoints => totals.points >= obj.target,
                ObjectiveType::Wins => totals.wins >= obj.target,
                ObjectiveType::GoalsScored => totals.goals >= obj.target,
                ObjectiveType::FinancialStability => {
                    finance_snapshot.as_ref().is_some_and(|snapshot| {
                        !snapshot.currently_in_debt
                            && finances::wage_bill_against_percent(
                                snapshot.annual_wage_bill,
                                snapshot.weekly_wage_budget,
                                obj.target,
                            ) != std::cmp::Ordering::Greater
                    })
                }
            };
    }
}

/// Evaluate objectives at end of season. Returns satisfaction delta.
pub fn evaluate_objectives(game: &Game) -> i8 {
    if game.board_objectives.is_empty() {
        return 0;
    }
    let met_count = game.board_objectives.iter().filter(|o| o.met).count();
    let total = game.board_objectives.len();

    satisfaction_delta(met_count, total)
}

#[cfg(test)]
mod tests {
    use super::{
        evaluate_objectives, generate_objectives, reassign_objectives, update_objective_progress,
    };
    use crate::clock::GameClock;
    use crate::game::{BoardObjective, Game, ObjectiveType};
    use chrono::{TimeZone, Utc};
    use domain::league::{
        CompetitionType, Fixture, FixtureCompetition, FixtureStatus, League, MatchResult,
        StandingEntry,
    };
    use domain::manager::Manager;
    use domain::message::{InboxMessage, MessageCategory, MessagePriority};
    use domain::player::{Player, PlayerAttributes, Position};
    use domain::team::Team;

    fn default_attrs() -> PlayerAttributes {
        PlayerAttributes {
            pace: 60,
            stamina: 60,
            strength: 60,
            agility: 60,
            passing: 60,
            shooting: 60,
            tackling: 60,
            dribbling: 60,
            defending: 60,
            positioning: 60,
            vision: 60,
            decisions: 60,
            composure: 60,
            aggression: 60,
            teamwork: 60,
            leadership: 60,
            handling: 30,
            reflexes: 30,
            aerial: 60,
        }
    }

    fn make_player(id: &str, team_id: &str, wage: u32) -> Player {
        let mut player = Player::new(
            id.to_string(),
            "Player".to_string(),
            "Player".to_string(),
            "1995-01-01".to_string(),
            "England".to_string(),
            Position::Forward,
            default_attrs(),
        );
        player.team_id = Some(team_id.to_string());
        player.stage_wage(wage);
        player
    }

    fn make_team(id: &str, name: &str, reputation: u32) -> Team {
        let mut team = Team::new(
            id.to_string(),
            name.to_string(),
            name.to_string(),
            "England".to_string(),
            "Testville".to_string(),
            "Test Ground".to_string(),
            20_000,
        );
        team.reputation = reputation;
        team
    }

    fn make_game(user_reputation: u32, season: u32, team_count: usize) -> Game {
        let clock = GameClock::new(Utc.with_ymd_and_hms(2025, 8, 1, 12, 0, 0).unwrap());
        let mut manager = Manager::new(
            "mgr1".to_string(),
            "Alex".to_string(),
            "Manager".to_string(),
            "1980-01-01".to_string(),
            "England".to_string(),
        );
        manager.hire("team1".to_string());

        let teams: Vec<Team> = (1..=team_count)
            .map(|idx| {
                make_team(
                    &format!("team{}", idx),
                    &format!("Team {}", idx),
                    if idx == 1 { user_reputation } else { 500 },
                )
            })
            .collect();
        let team_ids: Vec<String> = teams.iter().map(|team| team.id.clone()).collect();

        let mut game = Game::new(clock, manager, teams, vec![], vec![], vec![]);
        game.league = Some(League::new(
            "league1".to_string(),
            "Test League".to_string(),
            season,
            &team_ids,
        ));
        game
    }

    fn make_objective(
        id: &str,
        objective_type: ObjectiveType,
        target: u32,
        met: bool,
    ) -> BoardObjective {
        BoardObjective {
            id: id.to_string(),
            description: format!("Objective {}", id),
            target,
            objective_type,
            met,
        }
    }

    fn objective_by_id<'a>(game: &'a Game, id: &str) -> &'a BoardObjective {
        game.board_objectives
            .iter()
            .find(|objective| objective.id == id)
            .unwrap()
    }

    #[test]
    fn generate_objectives_creates_targets_and_board_message() {
        let mut game = make_game(800, 3, 4);

        generate_objectives(&mut game);

        assert_eq!(game.board_objectives.len(), 4);
        assert_eq!(objective_by_id(&game, "obj_position").target, 1);
        assert_eq!(
            objective_by_id(&game, "obj_position").description,
            "boardObjectives.objective.LeaguePosition"
        );
        assert_eq!(objective_by_id(&game, "obj_wins").target, 3);
        assert_eq!(
            objective_by_id(&game, "obj_wins").description,
            "boardObjectives.objective.Wins"
        );
        assert_eq!(objective_by_id(&game, "obj_goals").target, 20);
        assert_eq!(
            objective_by_id(&game, "obj_goals").description,
            "boardObjectives.objective.GoalsScored"
        );
        assert_eq!(objective_by_id(&game, "obj_finance").target, 100);
        assert_eq!(
            objective_by_id(&game, "obj_finance").description,
            "boardObjectives.objective.FinancialStability"
        );

        let message = game
            .messages
            .iter()
            .find(|message| message.id == "board_objectives_team1_3")
            .unwrap();
        assert_eq!(message.category, MessageCategory::BoardDirective);
        assert_eq!(message.priority, MessagePriority::High);
        assert_eq!(message.sender_role, "Chairman");
        assert_eq!(
            message.subject_key.as_deref(),
            Some("be.msg.boardObjectives.subject")
        );
        assert_eq!(
            message.body_key.as_deref(),
            Some("be.msg.boardObjectives.body")
        );
        assert_eq!(
            message.sender_key.as_deref(),
            Some("be.sender.boardOfDirectors")
        );
        assert_eq!(message.sender_role_key.as_deref(), Some("be.role.chairman"));
        assert_eq!(message.i18n_params.get("season"), Some(&"3".to_string()));
        assert_eq!(
            message.i18n_params.get("expectedPos"),
            Some(&"1".to_string())
        );
        assert_eq!(message.i18n_params.get("winTarget"), Some(&"3".to_string()));
        assert_eq!(
            message.i18n_params.get("goalsTarget"),
            Some(&"20".to_string())
        );
        assert_eq!(
            message.i18n_params.get("financeTarget"),
            Some(&"100".to_string())
        );
    }

    #[test]
    fn generate_objectives_stays_feasible_for_a_single_team_world() {
        // League participant counts <= 1 fall back to the raw team count, which
        // can also be 1 in a degenerate world; targets must stay achievable
        // instead of demanding wins/goals from zero matchdays.
        let mut game = make_game(500, 1, 1);

        generate_objectives(&mut game);

        assert_eq!(objective_by_id(&game, "obj_position").target, 1);
        assert_eq!(objective_by_id(&game, "obj_wins").target, 0);
        assert_eq!(objective_by_id(&game, "obj_goals").target, 0);
    }

    #[test]
    fn generate_objectives_does_not_duplicate_existing_board_message() {
        let mut game = make_game(60, 2, 4);
        crate::inbox::emit(
            &mut game,
            InboxMessage::new(
                "board_objectives_team1_2".to_string(),
                "Existing".to_string(),
                "Body".to_string(),
                "Board".to_string(),
                "2025-08-01".to_string(),
            )
            .with_category(MessageCategory::BoardDirective)
            .with_priority(MessagePriority::High),
        );

        generate_objectives(&mut game);

        assert_eq!(game.board_objectives.len(), 4);
        assert_eq!(
            game.messages
                .iter()
                .filter(|message| message.id == "board_objectives_team1_2")
                .count(),
            1
        );
    }

    /// Given a four-club league halfway through its season
    /// When the board sets objectives for a manager taking over
    /// Then the win and goal targets are pro-rated to the matches left, and the position stands
    #[test]
    fn generate_objectives_pro_rates_targets_to_the_matches_left() {
        let mut game = make_game(800, 4, 4);
        let mut league = game.league.take().expect("make_game builds a league");
        league.fixtures = vec![
            played("f1", 1, "2025-08-01", "team1", "team2", 0, 0),
            played("f2", 2, "2025-08-08", "team3", "team1", 0, 0),
            played("f3", 3, "2025-08-15", "team1", "team4", 0, 0),
            scheduled("f4", 4, "2025-08-22", "team2", "team1"),
            scheduled("f5", 5, "2025-08-29", "team1", "team3"),
            scheduled("f6", 6, "2025-09-05", "team4", "team1"),
        ];
        game.league = Some(league);

        generate_objectives(&mut game);

        // A full six-match season sets 3 wins and 20 goals; half of it is 2 and 10.
        assert_eq!(objective_by_id(&game, "obj_position").target, 1);
        assert_eq!(objective_by_id(&game, "obj_wins").target, 2);
        assert_eq!(objective_by_id(&game, "obj_goals").target, 10);
    }

    /// Given a club that already has three wins and twelve goals when a manager takes over
    /// When the board sets run-in objectives and the club then loses every remaining match
    /// Then the pre-appointment results do not meet the pro-rated targets
    #[test]
    fn pro_rated_targets_exclude_results_from_before_the_appointment() {
        let mut game = make_game(800, 4, 4);
        let mut league = game.league.take().expect("make_game builds a league");
        league.standings = vec![
            StandingEntry {
                team_id: "team1".to_string(),
                played: 3,
                won: 3,
                drawn: 0,
                lost: 0,
                goals_for: 12,
                goals_against: 0,
                points: 9,
            },
            StandingEntry::new("team2".to_string()),
            StandingEntry::new("team3".to_string()),
            StandingEntry::new("team4".to_string()),
        ];
        let mut fixtures = Vec::new();
        let mut matchday = 0;
        for home in ["team1", "team2", "team3", "team4"] {
            for away in ["team1", "team2", "team3", "team4"] {
                if home == away {
                    continue;
                }
                matchday += 1;
                let id = format!("f{}", matchday);
                // The opening three matches are the club's pre-appointment results.
                let fixture = if matchday <= 3 {
                    let goals = [4u8, 3, 5][matchday as usize - 1];
                    played(
                        &id,
                        matchday,
                        "2025-08-01",
                        home,
                        away,
                        u8::from(home == "team1") * goals,
                        u8::from(away == "team1") * goals,
                    )
                } else {
                    scheduled(&id, matchday, "2025-08-01", home, away)
                };
                fixtures.push(fixture);
            }
        }
        league.fixtures = fixtures;
        game.league = Some(league);

        generate_objectives(&mut game);

        // The run-in is two wins and ten goals, added to the three wins and twelve goals
        // the club already had when the manager arrived.
        assert_eq!(objective_by_id(&game, "obj_wins").target, 5);
        assert_eq!(objective_by_id(&game, "obj_goals").target, 22);

        let mut league = game.league.take().expect("the league");
        for fixture in league
            .fixtures
            .iter_mut()
            .filter(|fixture| fixture.status == FixtureStatus::Scheduled)
        {
            let home_won = fixture.home_team_id == "team1";
            fixture.status = FixtureStatus::Completed;
            fixture.result = Some(MatchResult {
                home_goals: u8::from(!home_won),
                away_goals: u8::from(home_won),
                home_scorers: vec![],
                away_scorers: vec![],
                report: None,
                home_penalties: None,
                away_penalties: None,
                expected_points: None,
            });
        }
        game.league = Some(league);

        update_objective_progress(&mut game);

        // The position is met, proving progress ran on a complete season; the run-in targets
        // are not, because the banked results do not count toward them.
        assert!(objective_by_id(&game, "obj_position").met);
        assert!(!objective_by_id(&game, "obj_wins").met);
        assert!(!objective_by_id(&game, "obj_goals").met);
    }

    /// Given a league season with pre-season friendlies mixed into its fixture list
    /// When the board sets run-in objectives
    /// Then only competitive matches count toward the run-in
    #[test]
    fn friendlies_do_not_count_toward_the_run_in() {
        let mut game = make_game(800, 1, 2);
        let mut league = game.league.take().expect("make_game builds a league");
        let mut friendly_one = played("p1", 0, "2025-07-10", "team1", "team2", 2, 1);
        friendly_one.competition = FixtureCompetition::Friendly;
        let mut friendly_two = played("p2", 0, "2025-07-17", "team2", "team1", 0, 2);
        friendly_two.competition = FixtureCompetition::Friendly;
        league.fixtures = vec![
            friendly_one,
            friendly_two,
            played("f1", 1, "2025-08-01", "team1", "team2", 0, 0),
            scheduled("f2", 2, "2025-08-08", "team2", "team1"),
        ];
        game.league = Some(league);

        generate_objectives(&mut game);

        // Half of a two-match league season: one win and ten goals, with no friendly goals.
        assert_eq!(objective_by_id(&game, "obj_wins").target, 1);
        assert_eq!(objective_by_id(&game, "obj_goals").target, 10);
    }

    /// Given a club whose league has already finished
    /// When a manager is appointed after the last match
    /// Then the run-in's win and goal objectives are already met, not left to fail a rollover
    #[test]
    fn reassigning_after_the_last_match_marks_the_run_in_objectives_met() {
        let mut game = make_game(60, 1, 2);
        let mut league = game.league.take().expect("make_game builds a league");
        league.standings = vec![
            StandingEntry {
                team_id: "team1".to_string(),
                played: 2,
                won: 2,
                drawn: 0,
                lost: 0,
                goals_for: 3,
                goals_against: 0,
                points: 6,
            },
            StandingEntry::new("team2".to_string()),
        ];
        league.fixtures = vec![
            played("f1", 1, "2025-08-01", "team1", "team2", 2, 0),
            played("f2", 2, "2025-08-08", "team2", "team1", 0, 1),
        ];
        game.league = Some(league);

        reassign_objectives(&mut game);

        assert!(objective_by_id(&game, "obj_wins").met);
        assert!(objective_by_id(&game, "obj_goals").met);
    }

    /// Given a manager whose old club expected the title
    /// When he takes over a mid-table club mid-season
    /// Then his objectives are the new club's, and the new board sends its own briefing
    #[test]
    fn switching_clubs_regenerates_the_new_clubs_objectives() {
        let mut game = make_game(800, 5, 4);
        generate_objectives(&mut game);
        assert_eq!(objective_by_id(&game, "obj_position").target, 1);

        crate::job_offers::switch_manager_team(&mut game, "team2", "2025-12-01")
            .expect("a vacant club");

        assert_eq!(game.board_objectives.len(), 4);
        assert_eq!(objective_by_id(&game, "obj_position").target, 2);
        assert!(
            game.messages
                .iter()
                .any(|message| message.id == "board_objectives_team2_5")
        );
    }

    #[test]
    fn generate_objectives_does_not_resend_the_briefing_the_player_deleted() {
        let mut game = make_game(60, 2, 4);
        generate_objectives(&mut game);
        assert_eq!(game.messages.len(), 1);

        game.messages.clear();
        game.board_objectives.clear();
        generate_objectives(&mut game);

        assert!(game.messages.is_empty());
    }

    #[test]
    fn update_objective_progress_keeps_all_objectives_in_progress_until_league_completion() {
        let mut game = make_game(60, 1, 3);
        game.board_objectives = vec![
            make_objective("obj_position", ObjectiveType::LeaguePosition, 1, false),
            make_objective("obj_wins", ObjectiveType::Wins, 4, false),
            make_objective("obj_goals", ObjectiveType::GoalsScored, 6, false),
            make_objective("obj_finance", ObjectiveType::FinancialStability, 100, false),
        ];

        let mut league = game.league.clone().unwrap();
        league.standings = vec![
            StandingEntry {
                team_id: "team1".to_string(),
                played: 4,
                won: 4,
                drawn: 0,
                lost: 0,
                goals_for: 5,
                goals_against: 1,
                points: 12,
            },
            StandingEntry {
                team_id: "team2".to_string(),
                played: 5,
                won: 5,
                drawn: 0,
                lost: 0,
                goals_for: 9,
                goals_against: 2,
                points: 15,
            },
            StandingEntry {
                team_id: "team3".to_string(),
                played: 4,
                won: 1,
                drawn: 0,
                lost: 3,
                goals_for: 2,
                goals_against: 7,
                points: 3,
            },
        ];
        league.fixtures = vec![
            Fixture {
                id: "f1".to_string(),
                matchday: 1,
                date: "2025-08-01".to_string(),
                home_team_id: "team1".to_string(),
                away_team_id: "team2".to_string(),
                competition: FixtureCompetition::League,
                status: FixtureStatus::Completed,
                result: Some(MatchResult {
                    home_goals: 2,
                    away_goals: 1,
                    home_scorers: vec![],
                    away_scorers: vec![],
                    report: None,
                    home_penalties: None,
                    away_penalties: None,
                    expected_points: None,
                }),
                ..Default::default()
            },
            Fixture {
                id: "f2".to_string(),
                matchday: 2,
                date: "2025-08-08".to_string(),
                home_team_id: "team3".to_string(),
                away_team_id: "team1".to_string(),
                competition: FixtureCompetition::League,
                status: FixtureStatus::Completed,
                result: Some(MatchResult {
                    home_goals: 0,
                    away_goals: 3,
                    home_scorers: vec![],
                    away_scorers: vec![],
                    report: None,
                    home_penalties: None,
                    away_penalties: None,
                    expected_points: None,
                }),
                ..Default::default()
            },
        ];
        game.league = Some(league);

        update_objective_progress(&mut game);

        assert!(!objective_by_id(&game, "obj_position").met);
        assert!(!objective_by_id(&game, "obj_wins").met);
        assert!(!objective_by_id(&game, "obj_goals").met);
        assert!(!objective_by_id(&game, "obj_finance").met);
    }

    #[test]
    fn update_objective_progress_marks_every_objective_met_once_league_is_complete() {
        let mut game = make_game(60, 1, 2);
        game.board_objectives = vec![
            make_objective("obj_position", ObjectiveType::LeaguePosition, 1, false),
            make_objective("obj_wins", ObjectiveType::Wins, 2, false),
            make_objective("obj_goals", ObjectiveType::GoalsScored, 5, false),
            make_objective("obj_finance", ObjectiveType::FinancialStability, 100, false),
        ];
        game.teams
            .iter_mut()
            .find(|team| team.id == "team1")
            .unwrap()
            .wage_budget = 300_000;
        game.players.push(make_player("player-1", "team1", 220_000));

        let mut league = game.league.clone().unwrap();
        league.standings = vec![
            StandingEntry {
                team_id: "team1".to_string(),
                played: 2,
                won: 2,
                drawn: 0,
                lost: 0,
                goals_for: 5,
                goals_against: 1,
                points: 6,
            },
            StandingEntry {
                team_id: "team2".to_string(),
                played: 2,
                won: 0,
                drawn: 0,
                lost: 2,
                goals_for: 1,
                goals_against: 5,
                points: 0,
            },
        ];
        league.fixtures = vec![
            Fixture {
                id: "f1".to_string(),
                matchday: 1,
                date: "2025-08-01".to_string(),
                home_team_id: "team1".to_string(),
                away_team_id: "team2".to_string(),
                competition: FixtureCompetition::League,
                status: FixtureStatus::Completed,
                result: Some(MatchResult {
                    home_goals: 2,
                    away_goals: 0,
                    home_scorers: vec![],
                    away_scorers: vec![],
                    report: None,
                    home_penalties: None,
                    away_penalties: None,
                    expected_points: None,
                }),
                ..Default::default()
            },
            Fixture {
                id: "f2".to_string(),
                matchday: 2,
                date: "2025-08-08".to_string(),
                home_team_id: "team2".to_string(),
                away_team_id: "team1".to_string(),
                competition: FixtureCompetition::League,
                status: FixtureStatus::Completed,
                result: Some(MatchResult {
                    home_goals: 1,
                    away_goals: 3,
                    home_scorers: vec![],
                    away_scorers: vec![],
                    report: None,
                    home_penalties: None,
                    away_penalties: None,
                    expected_points: None,
                }),
                ..Default::default()
            },
        ];
        game.league = Some(league);

        update_objective_progress(&mut game);

        assert!(objective_by_id(&game, "obj_position").met);
        assert!(objective_by_id(&game, "obj_wins").met);
        assert!(objective_by_id(&game, "obj_goals").met);
        assert!(objective_by_id(&game, "obj_finance").met);
    }

    #[test]
    fn update_objective_progress_tracks_financial_stability_from_finance_snapshot_only_after_completion()
     {
        let mut game = make_game(60, 1, 2);
        game.board_objectives = vec![make_objective(
            "obj_finance",
            ObjectiveType::FinancialStability,
            100,
            false,
        )];
        game.teams
            .iter_mut()
            .find(|team| team.id == "team1")
            .unwrap()
            .wage_budget = 100_000;
        game.players.push(make_player("player-1", "team1", 220_000));

        update_objective_progress(&mut game);

        assert!(!objective_by_id(&game, "obj_finance").met);

        let mut league = game.league.clone().unwrap();
        league.standings = vec![
            StandingEntry {
                team_id: "team1".to_string(),
                played: 2,
                won: 2,
                drawn: 0,
                lost: 0,
                goals_for: 3,
                goals_against: 1,
                points: 6,
            },
            StandingEntry {
                team_id: "team2".to_string(),
                played: 2,
                won: 0,
                drawn: 0,
                lost: 2,
                goals_for: 1,
                goals_against: 3,
                points: 0,
            },
        ];
        league.fixtures = vec![
            Fixture {
                id: "f1".to_string(),
                matchday: 1,
                date: "2025-08-01".to_string(),
                home_team_id: "team1".to_string(),
                away_team_id: "team2".to_string(),
                competition: FixtureCompetition::League,
                status: FixtureStatus::Completed,
                result: Some(MatchResult {
                    home_goals: 1,
                    away_goals: 0,
                    home_scorers: vec![],
                    away_scorers: vec![],
                    report: None,
                    home_penalties: None,
                    away_penalties: None,
                    expected_points: None,
                }),
                ..Default::default()
            },
            Fixture {
                id: "f2".to_string(),
                matchday: 2,
                date: "2025-08-08".to_string(),
                home_team_id: "team2".to_string(),
                away_team_id: "team1".to_string(),
                competition: FixtureCompetition::League,
                status: FixtureStatus::Completed,
                result: Some(MatchResult {
                    home_goals: 1,
                    away_goals: 1,
                    home_scorers: vec![],
                    away_scorers: vec![],
                    report: None,
                    home_penalties: None,
                    away_penalties: None,
                    expected_points: None,
                }),
                ..Default::default()
            },
        ];
        game.league = Some(league);

        game.teams
            .iter_mut()
            .find(|team| team.id == "team1")
            .unwrap()
            .wage_budget = 300_000;

        update_objective_progress(&mut game);

        assert!(objective_by_id(&game, "obj_finance").met);
    }

    /// Plays out the two-club league `make_game(60, 1, 2)` builds: the user's club won it.
    fn finish_the_league(game: &mut Game) {
        let mut league = game.league.clone().unwrap();
        league.standings = vec![
            StandingEntry {
                team_id: "team1".to_string(),
                played: 2,
                won: 2,
                drawn: 0,
                lost: 0,
                goals_for: 3,
                goals_against: 1,
                points: 6,
            },
            StandingEntry {
                team_id: "team2".to_string(),
                played: 2,
                won: 0,
                drawn: 0,
                lost: 2,
                goals_for: 1,
                goals_against: 3,
                points: 0,
            },
        ];
        league.fixtures = vec![
            Fixture {
                id: "f1".to_string(),
                matchday: 1,
                date: "2025-08-01".to_string(),
                home_team_id: "team1".to_string(),
                away_team_id: "team2".to_string(),
                competition: FixtureCompetition::League,
                status: FixtureStatus::Completed,
                result: Some(MatchResult {
                    home_goals: 1,
                    away_goals: 0,
                    home_scorers: vec![],
                    away_scorers: vec![],
                    report: None,
                    home_penalties: None,
                    away_penalties: None,
                    expected_points: None,
                }),
                ..Default::default()
            },
            Fixture {
                id: "f2".to_string(),
                matchday: 2,
                date: "2025-08-08".to_string(),
                home_team_id: "team2".to_string(),
                away_team_id: "team1".to_string(),
                competition: FixtureCompetition::League,
                status: FixtureStatus::Completed,
                result: Some(MatchResult {
                    home_goals: 1,
                    away_goals: 1,
                    home_scorers: vec![],
                    away_scorers: vec![],
                    report: None,
                    home_penalties: None,
                    away_penalties: None,
                    expected_points: None,
                }),
                ..Default::default()
            },
        ];
        game.league = Some(league);
    }

    /// The FinancialStability objective "wages within budget" at season end, for a club whose
    /// budget is its wage bill plus `headroom`.
    fn wages_within_budget_met_with(headroom: i64) -> bool {
        let mut game = make_game(60, 1, 2);
        game.board_objectives = vec![make_objective(
            "obj_finance",
            ObjectiveType::FinancialStability,
            100,
            false,
        )];
        game.players.push(make_player("player-1", "team1", 220_000));
        finish_the_league(&mut game);
        let bill = crate::finances::calc_wages(&game, "team1");
        game.teams
            .iter_mut()
            .find(|team| team.id == "team1")
            .unwrap()
            .wage_budget = bill + headroom;

        update_objective_progress(&mut game);

        objective_by_id(&game, "obj_finance").met
    }

    /// Given a club whose wage bill is exactly its budget at season end
    /// When the board's objectives are scored
    /// Then "wages within budget" is met
    #[test]
    fn wages_exactly_on_budget_meet_the_financial_stability_objective() {
        assert!(wages_within_budget_met_with(0));
    }

    /// Given a club whose wage bill is one over its budget at season end, a fraction of a percent
    /// the whole-number usage percentage cannot show
    /// When the board's objectives are scored
    /// Then "wages within budget" is not met: the club is over budget, as its finances say
    #[test]
    fn wages_one_over_budget_miss_the_financial_stability_objective() {
        assert!(!wages_within_budget_met_with(-1));
    }

    #[test]
    fn update_objective_progress_only_marks_league_position_met_after_all_fixtures_finish() {
        let mut game = make_game(80, 1, 4);
        game.board_objectives = vec![make_objective(
            "obj_position",
            ObjectiveType::LeaguePosition,
            1,
            false,
        )];

        let mut league = game.league.clone().unwrap();
        let fixture = |id: &str,
                       matchday: u32,
                       home_team_id: &str,
                       away_team_id: &str,
                       status: FixtureStatus,
                       score: Option<(u8, u8)>| {
            Fixture {
                id: id.to_string(),
                matchday,
                date: format!("2025-08-{:02}", matchday),
                home_team_id: home_team_id.to_string(),
                away_team_id: away_team_id.to_string(),
                competition: FixtureCompetition::League,
                status,
                result: score.map(|(home_goals, away_goals)| MatchResult {
                    home_goals,
                    away_goals,
                    home_scorers: vec![],
                    away_scorers: vec![],
                    report: None,
                    home_penalties: None,
                    away_penalties: None,
                    expected_points: None,
                }),
                ..Default::default()
            }
        };
        league.standings = vec![
            StandingEntry {
                team_id: "team1".to_string(),
                played: 6,
                won: 5,
                drawn: 1,
                lost: 0,
                goals_for: 12,
                goals_against: 3,
                points: 16,
            },
            StandingEntry {
                team_id: "team2".to_string(),
                played: 6,
                won: 3,
                drawn: 1,
                lost: 2,
                goals_for: 7,
                goals_against: 6,
                points: 10,
            },
            StandingEntry {
                team_id: "team3".to_string(),
                played: 6,
                won: 1,
                drawn: 2,
                lost: 3,
                goals_for: 4,
                goals_against: 8,
                points: 5,
            },
            StandingEntry {
                team_id: "team4".to_string(),
                played: 6,
                won: 0,
                drawn: 2,
                lost: 4,
                goals_for: 2,
                goals_against: 8,
                points: 2,
            },
        ];
        league.fixtures = vec![
            fixture(
                "f1",
                1,
                "team1",
                "team2",
                FixtureStatus::Completed,
                Some((2, 0)),
            ),
            fixture(
                "f2",
                2,
                "team3",
                "team4",
                FixtureStatus::Completed,
                Some((1, 0)),
            ),
            fixture(
                "f3",
                3,
                "team1",
                "team3",
                FixtureStatus::Completed,
                Some((3, 1)),
            ),
            fixture(
                "f4",
                4,
                "team2",
                "team4",
                FixtureStatus::Completed,
                Some((2, 1)),
            ),
            fixture(
                "f5",
                5,
                "team1",
                "team4",
                FixtureStatus::Completed,
                Some((2, 0)),
            ),
            fixture(
                "f6",
                6,
                "team2",
                "team3",
                FixtureStatus::Completed,
                Some((1, 1)),
            ),
            fixture(
                "f7",
                7,
                "team2",
                "team1",
                FixtureStatus::Completed,
                Some((0, 1)),
            ),
            fixture(
                "f8",
                8,
                "team4",
                "team3",
                FixtureStatus::Completed,
                Some((0, 0)),
            ),
            fixture(
                "f9",
                9,
                "team3",
                "team1",
                FixtureStatus::Completed,
                Some((0, 2)),
            ),
            fixture(
                "f10",
                10,
                "team4",
                "team2",
                FixtureStatus::Completed,
                Some((1, 2)),
            ),
            fixture(
                "f11",
                11,
                "team4",
                "team1",
                FixtureStatus::Completed,
                Some((1, 2)),
            ),
            fixture("f12", 12, "team3", "team2", FixtureStatus::Scheduled, None),
        ];
        game.league = Some(league.clone());

        update_objective_progress(&mut game);

        assert!(!objective_by_id(&game, "obj_position").met);

        league.fixtures[11].status = FixtureStatus::Completed;
        league.fixtures[11].result = Some(MatchResult {
            home_goals: 0,
            away_goals: 1,
            home_scorers: vec![],
            away_scorers: vec![],
            report: None,
            home_penalties: None,
            away_penalties: None,
            expected_points: None,
        });
        game.league = Some(league);

        update_objective_progress(&mut game);

        assert!(objective_by_id(&game, "obj_position").met);
    }

    #[test]
    fn evaluate_objectives_distinguishes_some_met_from_majority_met() {
        let mut game = make_game(60, 1, 3);

        assert_eq!(evaluate_objectives(&game), 0);

        game.board_objectives = vec![
            make_objective("a", ObjectiveType::LeaguePosition, 1, true),
            make_objective("b", ObjectiveType::Wins, 1, false),
            make_objective("c", ObjectiveType::GoalsScored, 1, false),
        ];
        assert_eq!(evaluate_objectives(&game), -5);

        game.board_objectives = vec![
            make_objective("a", ObjectiveType::LeaguePosition, 1, true),
            make_objective("b", ObjectiveType::Wins, 1, true),
            make_objective("c", ObjectiveType::GoalsScored, 1, false),
        ];
        assert_eq!(evaluate_objectives(&game), 5);

        game.board_objectives = vec![
            make_objective("a", ObjectiveType::LeaguePosition, 1, true),
            make_objective("b", ObjectiveType::Wins, 1, true),
            make_objective("c", ObjectiveType::GoalsScored, 1, true),
        ];
        assert_eq!(evaluate_objectives(&game), 15);

        game.board_objectives = vec![
            make_objective("a", ObjectiveType::LeaguePosition, 1, true),
            make_objective("b", ObjectiveType::Wins, 1, true),
            make_objective("c", ObjectiveType::GoalsScored, 1, false),
            make_objective("d", ObjectiveType::GoalsScored, 1, false),
        ];
        assert_eq!(evaluate_objectives(&game), -5);

        game.board_objectives = vec![
            make_objective("a", ObjectiveType::LeaguePosition, 1, false),
            make_objective("b", ObjectiveType::Wins, 1, false),
            make_objective("c", ObjectiveType::GoalsScored, 1, false),
        ];
        assert_eq!(evaluate_objectives(&game), -15);
    }

    /// The objectives' wins and goals targets for a club of reputation 800 in a 20-club world
    /// whose league holds `league_size` of those clubs.
    fn wins_and_goals_in_a_league_of(league_size: usize) -> (u32, u32) {
        wins_and_goals_in_a_league_of_legs(league_size, None)
    }

    /// The win and goal targets of a club of reputation 800 in a league of `league_size` clubs,
    /// whose calendar stored `legs` when given.
    fn wins_and_goals_in_a_league_of_legs(league_size: usize, legs: Option<u8>) -> (u32, u32) {
        let mut game = make_game(800, 1, 20);
        let league_ids: Vec<String> = (1..=league_size).map(|idx| format!("team{idx}")).collect();
        let mut league = League::new(
            "league1".to_string(),
            "Test League".to_string(),
            1,
            &league_ids,
        );
        league.calendar = legs.map(|legs| domain::competition_calendar::CalendarMetadata {
            league_legs: Some(legs),
            ..Default::default()
        });
        game.league = Some(league);

        generate_objectives(&mut game);

        (
            objective_by_id(&game, "obj_wins").target,
            objective_by_id(&game, "obj_goals").target,
        )
    }

    /// Given a club of reputation 800 in a four-club league, in a world of twenty clubs
    /// When the board sets its objectives
    /// Then the targets come from the league's six matchdays (3 wins), not the world's 38
    #[test]
    fn generate_objectives_scales_targets_to_the_user_league_not_the_whole_world() {
        assert_eq!(wins_and_goals_in_a_league_of(4).0, 3);
    }

    /// Given a club of reputation 800 in a twenty-club league authored as a single round robin
    /// When the board sets its objectives
    /// Then the targets come from its 19 matches (11 wins, 28 goals), not a double round
    ///      robin's 38 (22 wins: more than the season has games) (#1177)
    #[test]
    fn a_single_round_robins_targets_fit_its_matches() {
        assert_eq!(wins_and_goals_in_a_league_of_legs(20, Some(1)), (11, 28));
        assert_eq!(wins_and_goals_in_a_league_of_legs(20, Some(2)), (22, 57));
    }

    /// Given a club of reputation 800 whose league lists only itself, in a world of twenty clubs
    /// When the board sets its objectives
    /// Then a one-club league cannot set a season, so the targets fall back to the world's twenty
    ///      clubs, the same as a twenty-club league: 22 wins and 57 goals from 38 matchdays
    #[test]
    fn a_one_club_league_falls_back_to_the_world_team_count() {
        let twenty_clubs = wins_and_goals_in_a_league_of(20);

        assert_eq!(twenty_clubs, (22, 57));
        assert_eq!(wins_and_goals_in_a_league_of(1), twenty_clubs);
    }

    fn a_cup_in_the_mirror(game: &mut Game) {
        let mut cup = League::new(
            "cup1".to_string(),
            "Cup".to_string(),
            1,
            &["team1".to_string(), "team2".to_string()],
        );
        cup.kind = CompetitionType::Cup;
        cup.standings.clear();
        game.league = Some(cup);
    }

    /// Given the user's league season 2036 in competitions and a cup of season 1 in the mirror
    /// When the board sets its objectives
    /// Then the briefing is for season 2036, never the cup the turn loop left in the slot
    #[test]
    fn board_objectives_are_keyed_on_the_users_league_season_not_the_mirror() {
        let mut game = make_game(800, 2036, 4);
        let league = game.league.take().expect("make_game builds a league");
        game.competitions = vec![league];
        a_cup_in_the_mirror(&mut game);

        generate_objectives(&mut game);

        let message = game
            .messages
            .iter()
            .find(|message| message.id.starts_with("board_objectives_"))
            .expect("a briefing");
        assert_eq!(message.id, "board_objectives_team1_2036");
        assert_eq!(message.i18n_params.get("season"), Some(&"2036".to_string()));
    }

    fn played(
        id: &str,
        matchday: u32,
        date: &str,
        home: &str,
        away: &str,
        home_goals: u8,
        away_goals: u8,
    ) -> Fixture {
        Fixture {
            id: id.to_string(),
            matchday,
            date: date.to_string(),
            home_team_id: home.to_string(),
            away_team_id: away.to_string(),
            competition: FixtureCompetition::League,
            status: FixtureStatus::Completed,
            result: Some(MatchResult {
                home_goals,
                away_goals,
                home_scorers: vec![],
                away_scorers: vec![],
                report: None,
                home_penalties: None,
                away_penalties: None,
                expected_points: None,
            }),
            ..Default::default()
        }
    }

    fn scheduled(id: &str, matchday: u32, date: &str, home: &str, away: &str) -> Fixture {
        Fixture {
            id: id.to_string(),
            matchday,
            date: date.to_string(),
            home_team_id: home.to_string(),
            away_team_id: away.to_string(),
            competition: FixtureCompetition::League,
            status: FixtureStatus::Scheduled,
            ..Default::default()
        }
    }

    /// Given a finished domestic season in competitions where every target is met, and a cup with
    ///       no table sitting in the mirror
    /// When objective progress is updated
    /// Then every objective is met from the domestic table
    #[test]
    fn objective_progress_reads_the_users_league_not_a_cup_in_the_mirror() {
        let mut game = make_game(60, 1, 2);
        game.board_objectives = vec![
            make_objective("obj_position", ObjectiveType::LeaguePosition, 1, false),
            make_objective("obj_wins", ObjectiveType::Wins, 2, false),
            make_objective("obj_goals", ObjectiveType::GoalsScored, 5, false),
            make_objective("obj_finance", ObjectiveType::FinancialStability, 100, false),
        ];
        game.teams
            .iter_mut()
            .find(|team| team.id == "team1")
            .unwrap()
            .wage_budget = 300_000;
        game.players.push(make_player("player-1", "team1", 220_000));
        let mut league = game.league.take().expect("make_game builds a league");
        league.standings = vec![
            StandingEntry {
                team_id: "team1".to_string(),
                played: 2,
                won: 2,
                drawn: 0,
                lost: 0,
                goals_for: 5,
                goals_against: 1,
                points: 6,
            },
            StandingEntry {
                team_id: "team2".to_string(),
                played: 2,
                won: 0,
                drawn: 0,
                lost: 2,
                goals_for: 1,
                goals_against: 5,
                points: 0,
            },
        ];
        league.fixtures = vec![
            played("f1", 1, "2025-08-01", "team1", "team2", 2, 0),
            played("f2", 2, "2025-08-08", "team2", "team1", 1, 3),
        ];
        game.competitions = vec![league];
        a_cup_in_the_mirror(&mut game);

        update_objective_progress(&mut game);

        assert!(objective_by_id(&game, "obj_position").met);
        assert!(objective_by_id(&game, "obj_wins").met);
        assert!(objective_by_id(&game, "obj_goals").met);
        assert!(objective_by_id(&game, "obj_finance").met);
    }
}
