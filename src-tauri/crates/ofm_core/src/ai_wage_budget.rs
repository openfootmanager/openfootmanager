//! An AI club's wage budget follows its squad (#1535).
//!
//! A club's wage budget was written once, at world generation, as a little more than its opening
//! bill, and never again, while its squad grew into the ratings it was generated under. By the third
//! season the squads were worth a quarter more than the budgets they were set against, and the
//! board's wage rule refused the AI clubs everything. The budget is now set again at each season's
//! end by the rule world generation used, from what the club's squad is worth at its ratings and
//! ages (`player_worth`) with its staff, so a club whose players improve may spend more and one whose
//! players age less.
//!
//! It is the AI clubs' only: the player's own budget is the player's to set (the finance lever),
//! and `wage_budget_income` trims it. The squad's worth is the ceiling; what the club earns trims
//! it (`wage_budget_income::trimmed_budget`).

use std::collections::{HashMap, HashSet};

use crate::contracts::{player_worth, weekly_wage_for_worth};
use crate::end_of_season::RunAt;
use crate::finances::weekly_commitment_at_wage;
use crate::game::Game;
use crate::generator::normalized_wage_budget;

/// Set the weekly wage budget of every AI club among `clubs` whose season has finished from its
/// squad's worth now and its staff's wages. A club with neither keeps the budget it has.
pub(crate) fn restamp_ai_wage_budgets(game: &mut Game, clubs: &HashSet<String>, at: RunAt) {
    let on = game.clock.today();
    let mut worth_bills: HashMap<String, i64> = HashMap::new();
    for player in game.players.iter().filter(|player| !player.retired) {
        let age = domain::age::age_on_or_unknown(on, &player.date_of_birth);
        let worth_wage = i64::from(weekly_wage_for_worth(player_worth(
            u32::from(player.ovr),
            age,
        )));
        // The clubs that pay him, by the split the wage bill makes: on loan the borrower pays its
        // share and the parent the rest, else the club he is registered with pays it all.
        let payers: Vec<&str> = match &player.active_loan {
            Some(loan) => vec![loan.loan_team_id.as_str(), loan.parent_team_id.as_str()],
            None => player.team_id.as_deref().into_iter().collect(),
        };
        for team_id in payers {
            *worth_bills.entry(team_id.to_string()).or_default() +=
                weekly_commitment_at_wage(player, team_id, worth_wage);
        }
    }
    for member in &game.staff {
        if let Some(team_id) = &member.team_id {
            *worth_bills.entry(team_id.clone()).or_default() += i64::from(member.wage);
        }
    }
    let user_club = game.manager.team_id.clone();
    let income = crate::wage_budget_income::weekly_income_by_club_at(game, at);
    let due = crate::wage_budget_income::clubs_due_a_budget(game);
    for team in &mut game.teams {
        if user_club.as_deref() == Some(team.id.as_str()) || !clubs.contains(&team.id) {
            continue;
        }
        // A budget is a season's: a club whose own season is not over, or already has one, keeps it.
        let Some(&season) = due.get(&team.id) else {
            continue;
        };
        game.board
            .wage_budgets_judged
            .insert(team.id.clone(), season);
        if let Some(&bill) = worth_bills.get(&team.id) {
            // What the squad is worth is the ceiling. What the club earns trims the budget toward
            // it by at most a tenth a season, though a squad worth less than that takes it lower.
            let squad_based = normalized_wage_budget(bill, team.reputation);
            team.wage_budget = crate::wage_budget_income::trimmed_budget(
                squad_based,
                team.wage_budget,
                income.get(&team.id).copied(),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::GameClock;
    use domain::date::Day;
    use domain::manager::Manager;
    use domain::player::{Player, PlayerAttributes, Position};
    use domain::staff::{Staff, StaffAttributes, StaffRole};
    use domain::team::Team;

    fn restamp_ai_wage_budgets(game: &mut Game) {
        let everyone = game.teams.iter().map(|team| team.id.clone()).collect();
        super::restamp_ai_wage_budgets(game, &everyone, RunAt::SeasonEnd);
    }

    /// Given an AI club due a budget that is not among the clubs whose season ends now
    /// When the budgets are set
    /// Then it keeps the one it has.
    #[test]
    fn a_club_whose_country_is_still_playing_waits_for_its_budget() {
        let mut game = game_of(vec![player("p", "ai", 80)], vec![]);

        super::restamp_ai_wage_budgets(&mut game, &HashSet::new(), RunAt::SeasonEnd);

        assert_eq!(budget_of(&game, "ai"), 1);
    }

    fn club(id: &str, reputation: u32, wage_budget: i64) -> Team {
        let mut team = Team::new(
            id.to_string(),
            id.to_string(),
            id.to_string(),
            "England".to_string(),
            "City".to_string(),
            "Ground".to_string(),
            10_000,
        );
        team.reputation = reputation;
        team.wage_budget = wage_budget;
        team
    }

    /// A player of `club_id`, born 1 January 2000 (26 on the day the game is set), rated `ovr`.
    fn player(id: &str, club_id: &str, ovr: u8) -> Player {
        let mut player = Player::new(
            id.to_string(),
            id.to_string(),
            id.to_string(),
            "2000-01-01".to_string(),
            "England".to_string(),
            Position::Midfielder,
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
            },
        );
        player.team_id = Some(club_id.to_string());
        player.ovr = ovr;
        player.stage_wage(1_000);
        player
    }

    fn coach(id: &str, club_id: &str, wage: u32) -> Staff {
        let mut staff = Staff::new(
            id.to_string(),
            "Sam".to_string(),
            id.to_string(),
            "1985-01-01".to_string(),
            StaffRole::Coach,
            StaffAttributes {
                coaching: 50,
                judging_ability: 50,
                judging_potential: 50,
                physiotherapy: 50,
            },
        );
        staff.wage = wage;
        staff.team_id = Some(club_id.to_string());
        staff
    }

    /// The player's club "user" and the AI club "ai" (reputation 500, so the world generator's rule
    /// sizes a budget at 93% usage), on 1 August 2026.
    fn game_of(players: Vec<Player>, staff: Vec<Staff>) -> Game {
        let clock = GameClock::new(Day::from_ymd(2026, 8, 1).unwrap().noon());
        let mut manager = Manager::new(
            "mgr".to_string(),
            "Una".to_string(),
            "User".to_string(),
            "1980-01-01".to_string(),
            "England".to_string(),
        );
        manager.hire("user".to_string());
        Game::new(
            clock,
            manager,
            vec![club("user", 500, 77_777), club("ai", 500, 1)],
            players,
            staff,
            vec![],
        )
    }

    fn budget_of(game: &Game, club_id: &str) -> i64 {
        game.teams
            .iter()
            .find(|team| team.id == club_id)
            .expect("the club exists")
            .wage_budget
    }

    /// Given an AI club with two players rated 60 and 70 at 26 (worth 2,160,000 and 2,940,000, wages
    ///       of 10,800 and 14,700) and a coach on 1,000, whose budget is 1
    /// When the budgets are set at a season's end
    /// Then its budget is the squad's 26,500 sized at 93% usage, 28,495: from what the squad is
    ///      worth, not from the 1,000 each player is paid
    #[test]
    fn an_ai_clubs_budget_follows_what_its_squad_is_worth() {
        let mut game = game_of(
            vec![player("a", "ai", 60), player("b", "ai", 70)],
            vec![coach("c", "ai", 1_000)],
        );

        restamp_ai_wage_budgets(&mut game);

        assert_eq!(budget_of(&game, "ai"), 28_495);
    }

    /// Given the same club after its players improve to 70 and 80
    /// When the budgets are set again
    /// Then the budget is larger: worth 2,940,000 and 3,840,000, wages of 14,700 and 19,200 and the
    ///      coach's 1,000, 34,900 sized at 93%, 37,527
    #[test]
    fn a_squad_that_improves_may_spend_more() {
        let mut game = game_of(
            vec![player("a", "ai", 70), player("b", "ai", 80)],
            vec![coach("c", "ai", 1_000)],
        );

        restamp_ai_wage_budgets(&mut game);

        assert_eq!(budget_of(&game, "ai"), 37_527);
    }

    /// Given an AI club whose player rated 60 is worth 2,160,000 and stored at 90,000,000
    /// When the values are updated before the budgets are set
    /// Then its budget is the 11,613 it is without the update: a budget never reads a stored value
    #[test]
    fn an_update_of_the_values_moves_no_budget() {
        let mut dear = player("a", "ai", 60);
        dear.market_value = 90_000_000;
        let mut game = game_of(vec![dear], vec![]);
        let mut updated = game.clone();
        crate::contracts::refresh_market_values(&mut updated);

        restamp_ai_wage_budgets(&mut game);
        restamp_ai_wage_budgets(&mut updated);

        assert_eq!(updated.players[0].market_value, 2_160_000);
        assert_eq!(
            [budget_of(&game, "ai"), budget_of(&updated, "ai")],
            [11_613, 11_613]
        );
    }

    /// Given the player's own club with a squad and a budget of 77,777
    /// When the budgets are set at a season's end
    /// Then the player's budget is untouched: it is the player's to set
    #[test]
    fn the_players_own_budget_is_not_touched() {
        let mut game = game_of(vec![player("a", "user", 70)], vec![]);

        restamp_ai_wage_budgets(&mut game);

        assert_eq!(budget_of(&game, "user"), 77_777);
    }

    /// Given an AI club with a retired player on its books, and another club's player
    /// When the budgets are set
    /// Then neither is counted: only the club's own active players are
    #[test]
    fn retired_players_and_other_clubs_players_are_not_counted() {
        let mut retired = player("old", "ai", 80);
        retired.retired = true;
        let mut game = game_of(
            vec![player("a", "ai", 60), retired, player("other", "user", 90)],
            vec![],
        );

        restamp_ai_wage_budgets(&mut game);

        // One player rated 60: a wage of 10,800, sized at 93%: 11,613.
        assert_eq!(budget_of(&game, "ai"), 11_613);
    }

    /// Given an AI club's player rated 70 at 26 (a worth wage of 14,700) loaned to another AI club
    ///       at 40% of his wage
    /// When the budgets are restamped
    /// Then the borrower is sized on 40% of his worth wage (5,880, a budget of 6,323) and the parent
    ///      on the other 60% (8,820, a budget of 9,484): each club's budget holds what its bill holds
    #[test]
    fn a_loaned_players_worth_is_split_between_the_clubs_that_pay_him() {
        let mut loaned = player("loaned", "ai2", 70);
        loaned.active_loan = Some(domain::player::ActiveLoan {
            parent_team_id: "ai".to_string(),
            loan_team_id: "ai2".to_string(),
            start_date: "2026-02-01".to_string(),
            end_date: "2027-01-31".to_string(),
            wage_contribution_pct: 40,
            buy_option_fee: None,
            previous_seasons_minutes: 0,
            previous_seasons_appearances: 0,
            loan_start_minutes: 0,
            loan_start_appearances: 0,
            development_reported_minutes: 0,
            development_reported_appearances: 0,
        });
        let mut game = game_of(vec![loaned], vec![]);
        game.teams.push(club("ai2", 500, 1));

        restamp_ai_wage_budgets(&mut game);

        assert_eq!(
            (budget_of(&game, "ai2"), budget_of(&game, "ai")),
            (6_323, 9_484)
        );
    }

    /// Given an AI club with no players and no staff
    /// When the budgets are set
    /// Then it keeps the budget it has: a club with nothing to price is not given none
    #[test]
    fn a_club_with_nothing_to_price_keeps_its_budget() {
        let mut game = game_of(vec![], vec![]);

        restamp_ai_wage_budgets(&mut game);

        assert_eq!(budget_of(&game, "ai"), 1);
    }

    /// An AI club "ai" of ten players rated 80 at 26 (wages of 19,200 each, 192,000, which the
    /// generator's rule sizes at 93% usage) on a budget of `previous`, in a game a year old.
    fn ai_club_a_year_in(previous: i64) -> Game {
        let players = (0..10)
            .map(|n| player(&format!("p{n}"), "ai", 80))
            .collect();
        let mut game = game_of(players, vec![]);
        game.clock.start_date = Day::from_ymd(2025, 8, 1).unwrap().noon();
        game.teams[1].wage_budget = previous;
        game
    }

    fn squads_budget() -> i64 {
        crate::generator::normalized_wage_budget(192_000, 500)
    }

    /// Given an AI club on a budget of 200,000 whose squad is worth a budget above it and whose
    ///       income (the standing income alone) supports only 43,470
    /// When the budgets are set at a season's end
    /// Then its budget is 180,000: a tenth below what it had, not what the squad would give it
    #[test]
    fn an_ai_clubs_budget_above_what_its_income_supports_falls_a_tenth_a_season() {
        let mut game = ai_club_a_year_in(200_000);
        assert!(squads_budget() > 180_000, "the squad alone would give more");

        restamp_ai_wage_budgets(&mut game);

        assert_eq!(budget_of(&game, "ai"), 180_000);
    }

    /// Given the same club whose gate over the year supports far more than its squad is worth
    /// When the budgets are set
    /// Then it is the squad's: income never gives a club more than its squad is worth
    #[test]
    fn an_ai_club_that_earns_more_than_its_squad_is_worth_has_the_squads_budget() {
        let mut game = ai_club_a_year_in(200_000);
        crate::finances::post(
            &mut game,
            "ai",
            52_000_000,
            domain::finance::CashKind::Matchday,
            Day::from_ymd(2026, 3, 1).unwrap(),
        )
        .unwrap();

        restamp_ai_wage_budgets(&mut game);

        assert_eq!(budget_of(&game, "ai"), squads_budget());
    }

    /// Given the player's club on a budget of 77,777, in the same game
    /// When the AI budgets are set
    /// Then it is untouched: the player's budget is trimmed by its own rule, with the board's word
    #[test]
    fn the_ai_restamp_leaves_the_players_budget_to_its_own_rule() {
        let mut game = ai_club_a_year_in(200_000);

        restamp_ai_wage_budgets(&mut game);

        assert_eq!(budget_of(&game, "user"), 77_777);
    }

    /// A league season of the one club `club_id`: finished, or with a match still to play.
    fn league_of(club_id: &str, season: u32, under_way: bool) -> domain::league::League {
        use domain::league::{Fixture, FixtureCompetition, FixtureStatus, League};
        let id = format!("league-{club_id}");
        let mut league = League::new(id.clone(), id.clone(), season, &[club_id.to_string()]);
        league.standings[0].played = 1;
        if under_way {
            league.fixtures.push(Fixture {
                id: format!("{id}-next"),
                competition_id: id,
                matchday: 2,
                date: "2026-09-01".to_string(),
                home_team_id: club_id.to_string(),
                away_team_id: "other".to_string(),
                competition: FixtureCompetition::League,
                status: FixtureStatus::Scheduled,
                result: None,
                postponement: None,
            });
        }
        league
    }

    fn join_the_ai_club(game: &mut Game) {
        game.manager.hire("ai".to_string());
        crate::wage_budget_income::trim_users_wage_budget(game);
    }

    /// Given an AI club above what its income supports, its own league season still under way
    /// When another league's rollover sets the budgets
    /// Then its budget is untouched: its season has not been played yet
    #[test]
    fn a_club_whose_season_is_under_way_keeps_its_budget() {
        let mut game = ai_club_a_year_in(200_000);
        game.competitions = vec![league_of("user", 2026, false), league_of("ai", 2027, true)];

        restamp_ai_wage_budgets(&mut game);

        assert_eq!(budget_of(&game, "ai"), 200_000);
    }

    /// Given an AI club above what its income supports, in an old save's league that lists it
    /// only in the standings, the season still under way
    /// When the budgets are set
    /// Then its budget is untouched, as for any club whose season has not been played
    #[test]
    fn a_club_listed_only_in_the_standings_is_in_that_league() {
        let mut game = ai_club_a_year_in(200_000);
        let mut league = league_of("ai", 2027, true);
        league.participant_ids.clear();
        game.competitions.clear();
        game.league = Some(league);

        restamp_ai_wage_budgets(&mut game);

        assert_eq!(budget_of(&game, "ai"), 200_000);
    }

    /// Given an AI club trimmed at the end of its season, which the manager then joins
    /// When the player's rule runs for the same season
    /// Then the budget is not cut again and the board says nothing
    #[test]
    fn a_manager_who_joins_a_club_does_not_have_its_season_cut_twice() {
        let mut game = ai_club_a_year_in(200_000);
        game.competitions = vec![league_of("user", 2026, false), league_of("ai", 2026, false)];
        restamp_ai_wage_budgets(&mut game);

        join_the_ai_club(&mut game);

        assert_eq!(budget_of(&game, "ai"), 180_000);
        assert!(game.messages.is_empty());
    }

    /// Given the same club after it has finished its next season
    /// When the player's rule runs
    /// Then that season is judged: a tenth off again
    #[test]
    fn the_clubs_next_finished_season_is_judged_again() {
        let mut game = ai_club_a_year_in(200_000);
        game.competitions = vec![league_of("user", 2026, false), league_of("ai", 2026, false)];
        restamp_ai_wage_budgets(&mut game);
        join_the_ai_club(&mut game);

        game.competitions[1].season = 2027;
        crate::wage_budget_income::trim_users_wage_budget(&mut game);

        assert_eq!(budget_of(&game, "ai"), 162_000);
    }
}
