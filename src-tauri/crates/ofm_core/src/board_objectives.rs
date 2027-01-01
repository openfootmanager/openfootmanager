use crate::end_of_season;
use crate::finances;
use crate::game::{BoardObjective, Game, ObjectiveType};
use domain::board::{MandateKind, SeasonMandate, Stint};
use domain::league::{BerthRule, CompetitionType, FixtureStatus, League};
use domain::message::*;
use domain::team::Team;
use serde::Serialize;
use std::collections::HashMap;
use ts_rs::TS;

/// What the board will ask of a club's season once its manager is hired: the place and the
/// points that meet its mandate, and a description of the place. The team-selection screen and
/// the board both read it from the club's stored mandate (#1510). A mandate with no place (a lone
/// rated club among clubs that cannot field a side) asks for its points alone.
#[derive(Debug, Serialize, PartialEq, Eq, TS)]
pub struct OpeningExpectation {
    #[serde(default)]
    pub target_position: Option<u32>,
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

/// Whether a club that finishes at `target` in `league` is sure of a place in a continental cup. A
/// berth promises nothing when more clubs have one than the cup has places.
fn target_earns_continental_place(game: &Game, league: &League, target: u32) -> bool {
    let competitions = game.competitions_in_play();
    league.berths.iter().any(|berth| {
        let in_range = match berth.rule {
            BerthRule::PositionRange { from, to } => (from..=to).contains(&target),
            BerthRule::CupWinner | BerthRule::PlayoffWinner { .. } => false,
        };
        in_range
            && competitions.iter().any(|competition| {
                competition.id == berth.target
                    && competition.kind == CompetitionType::ContinentalClub
                    && end_of_season::has_room_for_every_berth(competitions, competition)
            })
    })
}

/// What the board will ask of `team` when it hires a manager, or `None` for a club it has set no
/// mandate for: one that cannot field a side, or whose league has none yet.
pub(crate) fn opening_expectation(
    game: &Game,
    team: &Team,
    relegation: &crate::board_expectations::RelegationPlaces<'_>,
) -> Option<OpeningExpectation> {
    let (mandate, league) = crate::board_expectations::club_edition_mandate(game, &team.id, None)?;
    let Some(target) = mandate.position_target else {
        return Some(OpeningExpectation {
            target_position: None,
            points_floor: mandate.points_floor,
            label_key: "teamSelect.expectations.points".into(),
        });
    };
    let label_key = if target != 1 && target_earns_continental_place(game, league, target) {
        // Winning the title stays the stronger description, even when it also earns a berth.
        "teamSelect.expectations.continental"
    } else {
        expectation_label(
            target,
            crate::board_expectations::division_size(league) as u32,
            relegation.of(league),
        )
    };
    Some(OpeningExpectation {
        target_position: Some(target),
        points_floor: mandate.points_floor,
        label_key: label_key.into(),
    })
}

/// Keyed on the club as well as the season: a manager who moves mid-season gets the new board's
/// briefing instead of matching the old club's already-emitted id (#1511). A contract for the
/// matches left is keyed on its stint too: a manager who leaves and comes back in the same season
/// gets the new contract's letter.
fn board_message_id(team_id: &str, season: u32, mandate: &SeasonMandate) -> String {
    match mandate.stint_id {
        Some(stint_id) => format!("board_objectives_{team_id}_{season}_stint{stint_id}"),
        None => format!("board_objectives_{team_id}_{season}"),
    }
}

/// What a mandate's points and wins are added to: the club's totals so far for a contract for the
/// matches left, which asks only for the run-in; nothing for a mandate for the whole edition, which
/// already covers every match of it.
fn banked(mandate: &SeasonMandate, totals: SeasonTotals) -> SeasonTotals {
    match mandate.kind {
        MandateKind::Remaining => totals,
        MandateKind::FullEdition => SeasonTotals::default(),
    }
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
    let banked = banked(mandate, totals);
    params.insert("season".to_string(), season.to_string());
    params.insert(
        "pointsTarget".to_string(),
        (banked.points + mandate.points_floor).to_string(),
    );
    params.insert(
        "winTarget".to_string(),
        (banked.wins + mandate.expected_wins).to_string(),
    );
    params.insert("financeTarget".to_string(), WAGE_BUDGET_PERCENT.to_string());
    // `body` stays the letter of the objectives set before the mandates, which saves still hold
    // with its own parameters.
    let body = match (mandate.kind, mandate.position_target) {
        (MandateKind::Remaining, _) => {
            params.insert("games".to_string(), mandate.games.to_string());
            params.insert("pointsSoFar".to_string(), totals.points.to_string());
            "be.msg.boardObjectives.remainingBody"
        }
        (MandateKind::FullEdition, Some(target)) => {
            params.insert("expectedPos".to_string(), target.to_string());
            "be.msg.boardObjectives.mandateBody"
        }
        // A whole season asked in points alone, where no place could be fairly set: the run-in
        // letter would tell a manager there from the start that they inherited a table.
        (MandateKind::FullEdition, None) => "be.msg.boardObjectives.pointsBody",
    };

    InboxMessage::new(
        board_message_id(team_id, season, mandate),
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

/// The club's totals so far in `league`, measured the same way when objectives are set and when
/// their progress is evaluated.
fn season_totals(league: &League, team_id: &str) -> SeasonTotals {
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
    let Some((mandate, league)) = users_mandate(game, &user_team_id) else {
        return;
    };
    let (mandate, totals, season) = (
        mandate.clone(),
        season_totals(league, &user_team_id),
        league.season,
    );
    let banked = banked(&mandate, totals);

    let objective = |id: &str, objective_type: ObjectiveType, target: u32| BoardObjective {
        id: id.to_string(),
        description: match objective_type {
            // A mandate's wins are a milestone; `Wins` stays the demand of older saves.
            ObjectiveType::Wins => "boardObjectives.objective.WinsMilestone".to_string(),
            _ => format!("boardObjectives.objective.{objective_type:?}"),
        },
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
        banked.points + mandate.points_floor,
    ));
    objectives.push(objective(
        "obj_wins",
        ObjectiveType::Wins,
        banked.wins + mandate.expected_wins,
    ));
    objectives.push(objective(
        "obj_finance",
        ObjectiveType::FinancialStability,
        WAGE_BUDGET_PERCENT,
    ));
    game.board_objectives = objectives;

    let today = game.clock.today().to_iso();
    let msg_id = board_message_id(&user_team_id, season, &mandate);
    // The ledger, not the mailbox: a message the player deleted was still sent.
    if !game.emitted_events.contains(&msg_id) {
        let msg = build_objectives_message(&mandate, totals, &user_team_id, season, today);
        crate::inbox::emit(game, msg);
    }
}

/// The mandate that binds the user at `team_id`, through their open stint there, and the edition
/// their objectives are measured on.
fn users_mandate<'a>(game: &'a Game, team_id: &str) -> Option<(&'a SeasonMandate, &'a League)> {
    crate::board_expectations::mandate_in_force(game, team_id, users_open_stint(game, team_id))
}

/// The user's open stint at `team_id`.
pub(crate) fn users_open_stint<'a>(game: &'a Game, team_id: &str) -> Option<&'a Stint> {
    game.board.stints.iter().find(|stint| {
        stint.ended_on.is_none() && stint.manager_id == game.manager.id && stint.club_id == team_id
    })
}

/// The league the user's objectives are measured on: the edition of the mandate they were set
/// from, or, for objectives set before the mandates (no points row), the user's league, where
/// they were set. A later edition's mandate never re-binds an older save's objectives.
pub(crate) fn objectives_league<'a>(game: &'a Game, team_id: &str) -> Option<&'a League> {
    if !set_from_a_mandate(&game.board_objectives) {
        return game.user_league();
    }
    users_mandate(game, team_id)
        .map(|(_, league)| league)
        .or_else(|| game.user_league())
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

    let Some(league) = objectives_league(game, &user_team_id) else {
        return;
    };

    let standings = league.sorted_standings();
    let user_pos = standings
        .iter()
        .position(|s| s.team_id == user_team_id)
        .map(|i| (i + 1) as u32)
        .unwrap_or(99);
    let league_complete = end_of_season::is_league_complete(league);
    let totals = season_totals(league, &user_team_id);
    let target_of = |kind: ObjectiveType| {
        game.board_objectives
            .iter()
            .find(|objective| objective.objective_type == kind)
            .map(|objective| objective.target)
    };
    // The place and the points are one mandate, either of which meets it: a crowded table does
    // not fail a club that collected what was asked. A save from before the mandates has no
    // points row, and its place stands alone.
    let place_target = target_of(ObjectiveType::LeaguePosition);
    let mandate_met = match target_of(ObjectiveType::LeaguePoints) {
        Some(points_target) => crate::board_expectations::mandate_met(
            user_pos,
            totals.points,
            place_target.unwrap_or(0),
            points_target,
        ),
        None => place_target.is_some_and(|target| user_pos <= target),
    };
    let out_of_debt = game
        .teams
        .iter()
        .any(|team| team.id == user_team_id && team.finance >= 0);
    let finances_sound = league_complete
        && out_of_debt
        && target_of(ObjectiveType::FinancialStability).is_some_and(|percent| {
            finances::wages_within_budget(game, &user_team_id, percent) == Some(true)
        });

    for obj in game.board_objectives.iter_mut() {
        obj.met = league_complete
            && match obj.objective_type {
                ObjectiveType::LeaguePosition | ObjectiveType::LeaguePoints => mandate_met,
                ObjectiveType::Wins => totals.wins >= obj.target,
                ObjectiveType::GoalsScored => totals.goals >= obj.target,
                ObjectiveType::FinancialStability => finances_sound,
            };
    }
}

/// What the rollover moves the board by for the season's objectives: the count of demands met,
/// for objectives set before the mandates only (an old save's season under way when they began,
/// #1510 Q5). A season set from a mandate was judged by the season review when its edition ended
/// (`board_judgement::review_completed_editions`, #1514), so here it moves nothing.
pub fn evaluate_objectives(game: &Game) -> i8 {
    if game.board_objectives.is_empty() || set_from_a_mandate(&game.board_objectives) {
        return 0;
    }
    let demands = demands_met(&game.board_objectives);
    let met_count = demands.iter().filter(|met| **met).count();

    satisfaction_delta(met_count, demands.len())
}

/// How many of the board's demands of the season are met so far, as the board counts them. In a
/// season set from a mandate that is the season target alone, met by the place or the points, as
/// the season review judges it: the wins milestone is not a demand, and the wage budget is shown
/// apart (maintainer ruling, 23 Dec). The Home screen's count reads it, so it never says one of
/// two where the review sees one of one.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, TS)]
pub struct BoardDemands {
    pub met: u32,
    pub total: u32,
    /// Whether the wage bill is within the wage budget today, shown on its own line, outside the
    /// count. It is read live all season, the wages alone: the row the board judges is only met once
    /// the league is complete. A club in debt is told so by the dashboard's finance alert and the
    /// board's finance warnings, not by this line: the card names no debt (ruled 24 Dec).
    /// `None` on objectives set before the mandates, which count the wage budget as
    /// one of their demands, and when the club's finances cannot be read.
    pub wage_budget_kept: Option<bool>,
}

/// The board's demands of the user's season at `team_id`, and how many are met, with the wage
/// budget read from the club's wages today. Only a mandate season shows it, so only that one scans
/// the wages.
pub(crate) fn board_demands(game: &Game, team_id: &str) -> BoardDemands {
    let objectives = &game.board_objectives;
    let demands = demands_met(objectives);
    let wage_budget_kept = if set_from_a_mandate(objectives) {
        objectives
            .iter()
            .find(|objective| objective.objective_type == ObjectiveType::FinancialStability)
            .and_then(|objective| finances::wages_within_budget(game, team_id, objective.target))
    } else {
        None
    };
    BoardDemands {
        met: demands.iter().filter(|met| **met).count() as u32,
        total: demands.len() as u32,
        wage_budget_kept,
    }
}

/// Whether `objectives` were set from a mandate, which always sets a points row; objectives set
/// before the mandates never had one.
pub(crate) fn set_from_a_mandate(objectives: &[BoardObjective]) -> bool {
    objectives
        .iter()
        .any(|objective| objective.objective_type == ObjectiveType::LeaguePoints)
}

/// What the board judges a season on: one entry per demand, and whether it was met. A mandate is
/// one demand, met by its place or its points, as the season review judges it: its wins are a
/// milestone it names but does not demand, and its wage budget is shown apart. Objectives set
/// before the mandates (no points row) are each a demand, as set, as their rollover judges them.
fn demands_met(objectives: &[BoardObjective]) -> Vec<bool> {
    if !set_from_a_mandate(objectives) {
        return objectives.iter().map(|objective| objective.met).collect();
    }
    vec![objectives.iter().any(|objective| {
        matches!(
            objective.objective_type,
            ObjectiveType::LeaguePosition | ObjectiveType::LeaguePoints
        ) && objective.met
    })]
}

#[cfg(test)]
mod tests {
    use super::{
        BoardDemands, board_demands, evaluate_objectives, expectation_label, generate_objectives,
        reassign_objectives, update_objective_progress,
    };
    use crate::clock::GameClock;
    use crate::game::{BoardObjective, Game, ObjectiveType};
    use domain::board::{MandateKind, SeasonMandate};
    use domain::date::Day;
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
        let clock = GameClock::new(Day::from_ymd(2025, 8, 1).unwrap().noon().into());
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

    /// The board's mandate for team1's current league edition: `place` or `points`, with `wins`
    /// as the milestone, over six matches.
    fn mandate_for(game: &mut Game, club_id: &str, place: Option<u32>, points: u32, wins: u32) {
        let league = game
            .competitions
            .first()
            .or(game.league.as_ref())
            .expect("make_game builds a league");
        let mandate = SeasonMandate {
            club_id: club_id.to_string(),
            competition_id: league.id.clone(),
            season: league.season,
            kind: MandateKind::FullEdition,
            position_target: place,
            points_floor: points,
            games: 6,
            expected_wins: wins,
            ..SeasonMandate::default()
        };
        game.board.mandates.push(mandate);
    }

    /// The contract of the user's stint at team1, from `started_on`, for `games` matches left.
    fn contract_from(game: &mut Game, started_on: &str, games: u32, points: u32, wins: u32) {
        mandate_for(game, "team1", Some(1), 12, 3);
        let stint_id = crate::board_state::open_stint(game, "mgr1", "team1", started_on);
        let edition = game.board.mandates[0].clone();
        game.board.mandates.push(SeasonMandate {
            kind: MandateKind::Remaining,
            stint_id: Some(stint_id),
            position_target: None,
            points_floor: points,
            games,
            expected_wins: wins,
            ..edition
        });
    }

    /// Given a club the board asks for the title or 20 points, with three wins as its milestone
    /// When the board sets its objectives
    /// Then they are the place, the points, the wins and the wage budget, and the board's letter
    ///      names each
    #[test]
    fn generate_objectives_creates_targets_and_board_message() {
        let mut game = make_game(800, 3, 4);
        mandate_for(&mut game, "team1", Some(1), 20, 3);

        generate_objectives(&mut game);

        let targets: Vec<(&str, u32)> = game
            .board_objectives
            .iter()
            .map(|objective| (objective.description.as_str(), objective.target))
            .collect();
        assert_eq!(
            targets,
            vec![
                ("boardObjectives.objective.LeaguePosition", 1),
                ("boardObjectives.objective.LeaguePoints", 20),
                ("boardObjectives.objective.WinsMilestone", 3),
                ("boardObjectives.objective.FinancialStability", 100),
            ]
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
            Some("be.msg.boardObjectives.mandateBody")
        );
        assert_eq!(
            message.sender_key.as_deref(),
            Some("be.sender.boardOfDirectors")
        );
        assert_eq!(message.sender_role_key.as_deref(), Some("be.role.chairman"));
        let param = |name: &str| message.i18n_params.get(name).map(String::as_str);
        assert_eq!(param("season"), Some("3"));
        assert_eq!(param("expectedPos"), Some("1"));
        assert_eq!(param("pointsTarget"), Some("20"));
        assert_eq!(param("winTarget"), Some("3"));
        assert_eq!(param("financeTarget"), Some("100"));
    }

    /// Given a club the board asks for 30 points over the whole season and no place, as where no
    ///       place below the drop zone can be fairly set
    /// When the board sets its objectives
    /// Then its letter is the season's points letter, not the run-in letter that says the manager
    ///      inherited a table (#1514)
    #[test]
    fn a_season_asked_in_points_alone_gets_the_season_letter() {
        let mut game = make_game(800, 3, 4);
        mandate_for(&mut game, "team1", None, 30, 8);

        generate_objectives(&mut game);

        let message = game
            .messages
            .iter()
            .find(|message| message.id == "board_objectives_team1_3")
            .unwrap();
        assert_eq!(
            message.body_key.as_deref(),
            Some("be.msg.boardObjectives.pointsBody")
        );
        let param = |name: &str| message.i18n_params.get(name).map(String::as_str);
        assert_eq!(param("pointsTarget"), Some("30"));
        assert_eq!(param("winTarget"), Some("8"));
        assert_eq!(param("pointsSoFar"), None);
    }

    /// Given a club the board has set no mandate for (one that could not field a side)
    /// When the board sets its objectives
    /// Then it sets none, and sends no letter: there is nothing to judge the season against
    #[test]
    fn a_club_the_board_set_no_mandate_for_gets_no_objectives() {
        let mut game = make_game(800, 1, 4);

        generate_objectives(&mut game);

        assert!(game.board_objectives.is_empty());
        assert!(game.messages.is_empty());
    }

    #[test]
    fn generate_objectives_does_not_duplicate_existing_board_message() {
        let mut game = make_game(60, 2, 4);
        mandate_for(&mut game, "team1", Some(3), 9, 2);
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

    /// Given a club on 9 points and 3 wins when a manager takes over, with a contract of 7 points
    ///       and 2 wins from its 3 matches left
    /// When the board sets the manager's objectives
    /// Then they are the club's totals plus the contract's, 16 points and 5 wins, with no place
    ///      to answer for, and the letter is the newcomer's
    #[test]
    fn a_manager_taking_over_is_set_the_contracts_points_on_top_of_the_clubs() {
        let mut game = make_game(800, 4, 4);
        let mut league = game.league.take().expect("make_game builds a league");
        league.standings[0] = StandingEntry {
            team_id: "team1".to_string(),
            played: 3,
            won: 3,
            drawn: 0,
            lost: 0,
            goals_for: 6,
            goals_against: 0,
            points: 9,
        };
        league.fixtures = vec![
            played("f1", 1, "2025-08-01", "team1", "team2", 2, 0),
            played("f2", 2, "2025-08-08", "team3", "team1", 0, 2),
            played("f3", 3, "2025-08-15", "team1", "team4", 2, 0),
            scheduled("f4", 4, "2025-08-22", "team2", "team1"),
            scheduled("f5", 5, "2025-08-29", "team1", "team3"),
            scheduled("f6", 6, "2025-09-05", "team4", "team1"),
        ];
        game.league = Some(league);
        contract_from(&mut game, "2025-08-20", 3, 7, 2);
        let stint_id = game.board.mandates[1]
            .stint_id
            .expect("the contract's stint");

        generate_objectives(&mut game);

        assert!(
            game.board_objectives
                .iter()
                .all(|objective| objective.objective_type != ObjectiveType::LeaguePosition)
        );
        assert_eq!(objective_by_id(&game, "obj_points").target, 16);
        assert_eq!(objective_by_id(&game, "obj_wins").target, 5);
        let message = game
            .messages
            .iter()
            .find(|message| message.id == format!("board_objectives_team1_4_stint{stint_id}"))
            .unwrap();
        assert_eq!(
            message.body_key.as_deref(),
            Some("be.msg.boardObjectives.remainingBody")
        );
        let param = |name: &str| message.i18n_params.get(name).map(String::as_str);
        assert_eq!(param("games"), Some("3"));
        assert_eq!(param("pointsSoFar"), Some("9"));
        assert_eq!(param("pointsTarget"), Some("16"));
        assert_eq!(param("expectedPos"), None);
    }

    /// A two-club season in which team1 won its first match (3 points) before its manager took
    /// over with a contract of 2 more from the one match left, then finished on `final_points`.
    fn run_in_finished_on(final_points: u32) -> Game {
        let mut game = make_game(800, 4, 2);
        let mut league = game.league.take().expect("make_game builds a league");
        let won_once = StandingEntry {
            team_id: "team1".to_string(),
            played: 1,
            won: 1,
            goals_for: 2,
            points: 3,
            ..StandingEntry::new("team1".to_string())
        };
        league.standings[0] = won_once.clone();
        league.fixtures = vec![
            played("f1", 1, "2025-08-01", "team1", "team2", 2, 0),
            scheduled("f2", 2, "2025-08-22", "team2", "team1"),
        ];
        game.league = Some(league);
        contract_from(&mut game, "2025-08-20", 1, 2, 1);
        generate_objectives(&mut game);

        let mut league = game.league.take().expect("the league");
        let won_again = final_points > won_once.points;
        league.fixtures[1] = played(
            "f2",
            2,
            "2025-08-22",
            "team2",
            "team1",
            u8::from(!won_again),
            u8::from(won_again),
        );
        league.standings[0] = StandingEntry {
            played: 2,
            won: 1 + u32::from(won_again),
            points: final_points,
            ..won_once
        };
        game.league = Some(league);
        update_objective_progress(&mut game);
        // The season is over, so a miss is a miss and not a season still being played.
        assert!(crate::end_of_season::is_league_complete(
            game.user_league().unwrap()
        ));
        game
    }

    /// Given a manager who took over a club on 3 points with a contract of 2 more from its last
    ///       match
    /// When the club loses that match
    /// Then the points objective (5) is missed: the club's points from before the takeover do not
    ///      meet the contract
    #[test]
    fn the_clubs_points_from_before_the_takeover_do_not_meet_the_contract() {
        let game = run_in_finished_on(3);

        assert_eq!(objective_by_id(&game, "obj_points").target, 5);
        assert!(!objective_by_id(&game, "obj_points").met);
    }

    /// Given the same manager and contract
    /// When the club wins its last match
    /// Then the points objective is met
    #[test]
    fn a_manager_who_collects_the_contracts_points_meets_it() {
        let game = run_in_finished_on(6);

        assert!(objective_by_id(&game, "obj_points").met);
    }

    /// Given a club on 9 points and 3 wins after three matches, whose manager was in charge from
    ///       before the first, and the board's mandate for the edition of 20 points and 6 wins
    /// When the board sets the objectives
    /// Then they are 20 points and 6 wins, and the letter asks for 20 and 6: the mandate covers
    ///      the matches already played, so the club's totals are not added on top
    #[test]
    fn a_mandate_for_the_whole_edition_is_not_added_to_the_points_already_won() {
        let mut game = make_game(800, 4, 4);
        let mut league = game.league.take().expect("make_game builds a league");
        league.standings[0] = StandingEntry {
            team_id: "team1".to_string(),
            played: 3,
            won: 3,
            points: 9,
            ..StandingEntry::new("team1".to_string())
        };
        league.fixtures = vec![
            played("f1", 1, "2025-08-01", "team1", "team2", 2, 0),
            played("f2", 2, "2025-08-08", "team3", "team1", 0, 2),
            played("f3", 3, "2025-08-15", "team1", "team4", 2, 0),
            scheduled("f4", 4, "2025-08-22", "team2", "team1"),
        ];
        game.league = Some(league);
        crate::board_state::open_stint(&mut game, "mgr1", "team1", "2025-07-01");
        mandate_for(&mut game, "team1", Some(3), 20, 6);

        generate_objectives(&mut game);

        assert_eq!(objective_by_id(&game, "obj_points").target, 20);
        assert_eq!(objective_by_id(&game, "obj_wins").target, 6);
        let message = game
            .messages
            .iter()
            .find(|message| message.id == "board_objectives_team1_4")
            .expect("the board's letter");
        let param = |name: &str| message.i18n_params.get(name).map(String::as_str);
        assert_eq!(param("pointsTarget"), Some("20"));
        assert_eq!(param("winTarget"), Some("6"));
    }

    /// Given a two-club split season whose first phase team1 finished on 6 points, listed first,
    ///       and a second phase in which team1 won its first match before its manager took over
    ///       with a contract of 2 more points from the one match left
    /// When the board sets the objectives, and the second phase ends with team1 losing that match
    /// Then the points objective is 5, the second phase's 3 plus the contract's 2, and it is
    ///      missed: the first phase's points neither set the contract nor meet it
    #[test]
    fn a_contract_is_measured_on_the_phase_that_issued_it() {
        let mut game = make_game(800, 4, 2);
        let mut second_phase = game.league.take().expect("make_game builds a league");
        let mut first_phase = second_phase.clone();
        first_phase.id = "first-phase".to_string();
        first_phase.standings[0] = StandingEntry {
            team_id: "team1".to_string(),
            played: 2,
            won: 2,
            points: 6,
            ..StandingEntry::new("team1".to_string())
        };
        first_phase.fixtures = vec![
            played("a1", 1, "2025-02-01", "team1", "team2", 1, 0),
            played("a2", 2, "2025-02-08", "team2", "team1", 0, 1),
        ];
        second_phase.standings[0] = StandingEntry {
            team_id: "team1".to_string(),
            played: 1,
            won: 1,
            points: 3,
            ..StandingEntry::new("team1".to_string())
        };
        second_phase.fixtures = vec![
            played("b1", 1, "2025-08-01", "team1", "team2", 2, 0),
            scheduled("b2", 2, "2025-08-22", "team2", "team1"),
        ];
        let edition = |competition: &League| SeasonMandate {
            club_id: "team1".to_string(),
            competition_id: competition.id.clone(),
            season: competition.season,
            kind: MandateKind::FullEdition,
            position_target: Some(1),
            points_floor: 10,
            games: 4,
            expected_wins: 3,
            ..SeasonMandate::default()
        };
        game.board.mandates = vec![edition(&first_phase), edition(&second_phase)];
        game.competitions = vec![first_phase, second_phase.clone()];
        let stint_id = crate::board_state::open_stint(&mut game, "mgr1", "team1", "2025-08-20");
        game.board.mandates.push(SeasonMandate {
            kind: MandateKind::Remaining,
            stint_id: Some(stint_id),
            position_target: None,
            points_floor: 2,
            games: 1,
            expected_wins: 1,
            ..edition(&second_phase)
        });

        generate_objectives(&mut game);
        assert_eq!(objective_by_id(&game, "obj_points").target, 5);
        let second_phase = &mut game.competitions[1];
        second_phase.fixtures[1] = played("b2", 2, "2025-08-22", "team2", "team1", 1, 0);
        second_phase.standings[0].played = 2;
        second_phase.standings[0].lost = 1;
        update_objective_progress(&mut game);

        assert!(crate::end_of_season::is_league_complete(
            &game.competitions[1]
        ));
        assert!(!objective_by_id(&game, "obj_points").met);
    }

    /// Given an old two-club split-season save: team1 won the Apertura, listed first, whose
    ///       objectives were set before the mandates (1st place and 2 wins), and the Clausura, not
    ///       yet started, holding the board's mandate for team1
    /// When objective progress is updated
    /// Then the old objectives are measured on the Apertura that set them, and are met: the
    ///      Clausura's mandate does not re-bind them
    #[test]
    fn an_old_saves_objectives_stay_with_the_phase_that_set_them() {
        let mut game = make_game(800, 4, 2);
        let mut opening_phase = game.league.take().expect("make_game builds a league");
        let mut closing_phase = opening_phase.clone();
        closing_phase.id = "closing-phase".to_string();
        opening_phase.standings[0] = StandingEntry {
            team_id: "team1".to_string(),
            played: 2,
            won: 2,
            points: 6,
            ..StandingEntry::new("team1".to_string())
        };
        opening_phase.standings[1].played = 2;
        opening_phase.standings[1].lost = 2;
        opening_phase.fixtures = vec![
            played("a1", 1, "2025-02-01", "team1", "team2", 1, 0),
            played("a2", 2, "2025-02-08", "team2", "team1", 0, 1),
        ];
        closing_phase.fixtures = vec![
            scheduled("b1", 1, "2025-08-01", "team1", "team2"),
            scheduled("b2", 2, "2025-08-08", "team2", "team1"),
        ];
        game.board.mandates.push(SeasonMandate {
            club_id: "team1".to_string(),
            competition_id: closing_phase.id.clone(),
            season: closing_phase.season,
            kind: MandateKind::FullEdition,
            position_target: Some(2),
            points_floor: 3,
            games: 2,
            ..SeasonMandate::default()
        });
        game.competitions = vec![opening_phase, closing_phase];
        crate::board_state::open_stint(&mut game, "mgr1", "team1", "2025-01-01");
        game.board_objectives = vec![
            make_objective("obj_position", ObjectiveType::LeaguePosition, 1, false),
            make_objective("obj_wins", ObjectiveType::Wins, 2, false),
        ];

        update_objective_progress(&mut game);

        assert!(objective_by_id(&game, "obj_position").met);
        assert!(objective_by_id(&game, "obj_wins").met);
    }

    /// Given a club whose league has already finished, with a mandate for its edition
    /// When a manager is appointed after the last match
    /// Then the board sets no objectives: the season was not the newcomer's, and the rollover has
    ///      nothing to judge them on (#1511)
    #[test]
    fn a_manager_appointed_after_the_last_match_is_set_no_objectives() {
        let mut game = make_game(60, 1, 2);
        let mut league = game.league.take().expect("make_game builds a league");
        league.fixtures = vec![
            played("f1", 1, "2025-08-01", "team1", "team2", 2, 0),
            played("f2", 2, "2025-08-08", "team2", "team1", 0, 1),
        ];
        game.league = Some(league);
        mandate_for(&mut game, "team1", Some(1), 4, 1);
        crate::board_state::open_stint(&mut game, "mgr1", "team1", "2025-08-20");

        reassign_objectives(&mut game);

        assert!(game.board_objectives.is_empty());
    }

    /// Given a manager whose club's board asks for the title
    /// When the manager takes over another club before its season starts
    /// Then the objectives are the new club's mandate, and the new board sends its own letter
    #[test]
    fn switching_clubs_regenerates_the_new_clubs_objectives() {
        let mut game = make_game(800, 5, 4);
        mandate_for(&mut game, "team1", Some(1), 14, 4);
        mandate_for(&mut game, "team2", Some(2), 11, 3);
        generate_objectives(&mut game);
        assert_eq!(objective_by_id(&game, "obj_position").target, 1);

        crate::job_offers::switch_manager_team(&mut game, "team2", "2025-12-01")
            .expect("a vacant club");

        assert_eq!(objective_by_id(&game, "obj_position").target, 2);
        assert_eq!(objective_by_id(&game, "obj_points").target, 11);
        assert!(
            game.messages
                .iter()
                .any(|message| message.id == "board_objectives_team2_5")
        );
    }

    #[test]
    fn generate_objectives_does_not_resend_the_briefing_the_player_deleted() {
        let mut game = make_game(60, 2, 4);
        mandate_for(&mut game, "team1", Some(3), 9, 2);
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
                    unplayed: None,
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
                    unplayed: None,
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
                    unplayed: None,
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
                    unplayed: None,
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
                    unplayed: None,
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
                    unplayed: None,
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
                    unplayed: None,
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
                    unplayed: None,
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
                    unplayed: None,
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
            unplayed: None,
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
        mandate_for(&mut game, "team1", Some(1), 30, 8);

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
                unplayed: None,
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

    /// The user's club on `objectives`, with a wage bill `headroom` under its wage budget (over it
    /// when negative) and a balance in debt or not.
    fn a_club_on(objectives: Vec<BoardObjective>, headroom: i64, in_debt: bool) -> Game {
        let mut game = make_game(60, 1, 2);
        game.board_objectives = objectives;
        game.players.push(make_player("player-1", "team1", 220_000));
        let bill = crate::finances::calc_wages(&game, "team1");
        let team = game
            .teams
            .iter_mut()
            .find(|team| team.id == "team1")
            .unwrap();
        team.wage_budget = bill + headroom;
        team.finance = if in_debt { -1 } else { 1_000_000 };
        game
    }

    /// The rows a mandate sets, none of them met yet, as they read before the league is complete.
    fn a_mandate_under_way() -> Vec<BoardObjective> {
        vec![
            make_objective("obj_position", ObjectiveType::LeaguePosition, 5, false),
            make_objective("obj_points", ObjectiveType::LeaguePoints, 52, false),
            make_objective("obj_wins", ObjectiveType::Wins, 15, false),
            make_objective("obj_finance", ObjectiveType::FinancialStability, 100, false),
        ]
    }

    /// Given a mandate season under way, its wage-budget row not met because the league is not
    ///       complete, and the club's wage bill within its budget
    /// When its demands are counted
    /// Then the wage budget reads kept: the line is today's wages, not the season's end
    #[test]
    fn the_wage_budget_line_reads_the_wages_today_not_the_seasons_end() {
        assert_eq!(
            board_demands(&a_club_on(a_mandate_under_way(), 0, false), "team1"),
            BoardDemands {
                met: 0,
                total: 1,
                wage_budget_kept: Some(true),
            }
        );
    }

    /// Given a mandate season under way and the club's wage bill one over its budget
    /// When its demands are counted
    /// Then the wage budget reads overspent mid-season
    #[test]
    fn a_wage_bill_over_budget_reads_overspent_mid_season() {
        assert_eq!(
            board_demands(&a_club_on(a_mandate_under_way(), -1, false), "team1"),
            BoardDemands {
                met: 0,
                total: 1,
                wage_budget_kept: Some(false),
            }
        );
    }

    /// Given a mandate season under way and a club in debt whose wage bill is within its budget
    /// When its demands are counted
    /// Then the wage budget reads kept: the line is the wages alone. The card names no debt
    ///      (ruled 24 Dec): the dashboard's finance alert and the board's finance warnings tell it
    #[test]
    fn a_club_in_debt_within_its_wage_budget_reads_kept() {
        assert_eq!(
            board_demands(&a_club_on(a_mandate_under_way(), 0, true), "team1").wage_budget_kept,
            Some(true)
        );
    }

    /// Given a club in debt whose wage bill is within its budget, at the season's end
    /// When the board's objectives are scored
    /// Then the FinancialStability row is still not met: the row the board judges keeps its debt
    ///      condition
    #[test]
    fn a_club_in_debt_still_misses_the_financial_stability_row() {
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
        let team = game
            .teams
            .iter_mut()
            .find(|team| team.id == "team1")
            .unwrap();
        team.wage_budget = bill;
        team.finance = -1;

        update_objective_progress(&mut game);

        assert!(!objective_by_id(&game, "obj_finance").met);
    }

    /// Given a club the game does not have, so no wages to read
    /// When a mandate season's demands are counted
    /// Then no wage-budget line is claimed either way
    #[test]
    fn without_wages_to_read_the_wage_budget_is_not_claimed() {
        assert_eq!(
            board_demands(&a_club_on(a_mandate_under_way(), 0, false), "nobody").wage_budget_kept,
            None
        );
    }

    /// Given a season set from a mandate whose place and points were both met, its wins milestone
    ///       missed and its wage budget kept
    /// When its demands are counted
    /// Then the one demand is met, the mandate: the milestone is not a demand, and the wage budget
    ///      is shown apart, kept
    #[test]
    fn the_wins_milestone_is_not_a_demand() {
        let objectives = vec![
            make_objective("obj_position", ObjectiveType::LeaguePosition, 3, true),
            make_objective("obj_points", ObjectiveType::LeaguePoints, 40, true),
            make_objective("obj_wins", ObjectiveType::Wins, 12, false),
            make_objective("obj_finance", ObjectiveType::FinancialStability, 100, true),
        ];

        assert_eq!(
            board_demands(&a_club_on(objectives, 0, false), "team1"),
            BoardDemands {
                met: 1,
                total: 1,
                wage_budget_kept: Some(true),
            }
        );
    }

    /// Given a season set from a mandate that was met, with its wins milestone met too, and its
    ///       wage budget overspent
    /// When its demands are counted
    /// Then the season target is met, one of one, as the season review judges it, and the wage
    ///      budget is shown apart, not kept (maintainer ruling, 23 Dec)
    #[test]
    fn a_met_mandate_counts_as_met_whatever_the_wage_budget() {
        let objectives = vec![
            make_objective("obj_position", ObjectiveType::LeaguePosition, 3, true),
            make_objective("obj_points", ObjectiveType::LeaguePoints, 40, true),
            make_objective("obj_wins", ObjectiveType::Wins, 12, true),
            make_objective("obj_finance", ObjectiveType::FinancialStability, 100, false),
        ];

        assert_eq!(
            board_demands(&a_club_on(objectives, -1, false), "team1"),
            BoardDemands {
                met: 1,
                total: 1,
                wage_budget_kept: Some(false),
            }
        );
    }

    /// Given a season on objectives set before the mandates (no points row), two of its four rows
    ///       met and its wage budget overspent
    /// When its demands are counted
    /// Then every row is a demand, the wage budget among them, as its rollover still judges them:
    ///      two of four, and no wage-budget line apart
    #[test]
    fn a_season_on_older_objectives_counts_every_row() {
        let objectives = vec![
            make_objective("obj_position", ObjectiveType::LeaguePosition, 3, true),
            make_objective("obj_wins", ObjectiveType::Wins, 12, true),
            make_objective("obj_goals", ObjectiveType::GoalsScored, 50, false),
            make_objective("obj_finance", ObjectiveType::FinancialStability, 100, false),
        ];

        assert_eq!(
            board_demands(&a_club_on(objectives, -1, false), "team1"),
            BoardDemands {
                met: 2,
                total: 4,
                wage_budget_kept: None,
            }
        );
    }

    /// Given a season set from a mandate, every row of it missed
    /// When the rollover evaluates the objectives
    /// Then it moves the board by nothing: the season review judged that season when its edition
    ///      ended, and judging it again would count it twice
    #[test]
    fn the_rollover_leaves_a_mandate_season_to_the_season_review() {
        let mut game = make_game(60, 1, 2);
        game.board_objectives = vec![
            make_objective("obj_position", ObjectiveType::LeaguePosition, 3, false),
            make_objective("obj_points", ObjectiveType::LeaguePoints, 40, false),
            make_objective("obj_finance", ObjectiveType::FinancialStability, 100, false),
        ];

        assert_eq!(evaluate_objectives(&game), 0);
    }

    /// A finished two-club season in which team1 came second on `points`, team2 first on 9, with
    /// the board's place of 1st and floor of 4 points as team1's objectives.
    fn second_place_on(points: u32) -> Game {
        let mut game = make_game(60, 1, 2);
        let mut league = game.league.take().expect("make_game builds a league");
        league.fixtures = vec![
            played("f1", 1, "2025-08-01", "team1", "team2", 1, 1),
            played("f2", 2, "2025-08-08", "team2", "team1", 2, 1),
        ];
        league.standings = vec![
            StandingEntry {
                team_id: "team1".to_string(),
                played: 2,
                points,
                ..StandingEntry::new("team1".to_string())
            },
            StandingEntry {
                team_id: "team2".to_string(),
                played: 2,
                points: 9,
                ..StandingEntry::new("team2".to_string())
            },
        ];
        game.league = Some(league);
        game.board_objectives = vec![
            make_objective("obj_position", ObjectiveType::LeaguePosition, 1, false),
            make_objective("obj_points", ObjectiveType::LeaguePoints, 4, false),
        ];
        game
    }

    /// Given a club asked for 1st or 4 points that finished 2nd on 4
    /// When its finished season is measured
    /// Then it met the mandate: the place and the points both read as met
    #[test]
    fn a_season_that_collects_the_points_meets_the_mandate_below_its_place() {
        let mut game = second_place_on(4);

        update_objective_progress(&mut game);

        assert!(objective_by_id(&game, "obj_position").met);
        assert!(objective_by_id(&game, "obj_points").met);
    }

    /// Given a club asked for 1st or 4 points that finished 2nd on 3
    /// When its finished season is measured
    /// Then it missed the mandate on both counts
    #[test]
    fn a_season_short_of_the_place_and_the_points_misses_the_mandate() {
        let mut game = second_place_on(3);

        update_objective_progress(&mut game);

        assert!(!objective_by_id(&game, "obj_position").met);
        assert!(!objective_by_id(&game, "obj_points").met);
    }

    /// Given a twenty-club league that relegates four
    /// When each target is described
    /// Then the title is 1st, the top half up to 9th, mid-table from 10th to 14th, and a fight
    ///      against the drop only from 15th, two places above it
    #[test]
    fn a_target_reads_as_a_fight_against_the_drop_only_within_two_places_of_it() {
        let word = |target: u32| expectation_label(target, 20, 4).rsplit('.').next().unwrap();

        assert_eq!(word(1), "title");
        assert_eq!(word(9), "topHalf");
        assert_eq!(word(10), "midTable");
        assert_eq!(word(14), "midTable");
        assert_eq!(word(15), "survival");
        assert_eq!(word(19), "survival");
    }

    /// Given a twenty-club league nobody is relegated from
    /// When its lowest targets are described
    /// Then they are mid-table all the way down
    #[test]
    fn a_league_nobody_leaves_is_mid_table_all_the_way_down() {
        let word = |target: u32| expectation_label(target, 20, 0).rsplit('.').next().unwrap();

        assert_eq!(word(15), "midTable");
        assert_eq!(word(20), "midTable");
    }
}
