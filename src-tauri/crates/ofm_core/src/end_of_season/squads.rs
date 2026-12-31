use super::world_year;
use crate::game::Game;
use std::collections::HashSet;

pub(super) fn renew_squads_and_budgets(
    game: &mut Game,
    season: u32,
    renewed_envelope_clubs: &HashSet<String>,
) {
    crate::transfers::fold_settled_spend_into_unrenewed_limits(game, renewed_envelope_clubs);
    world_year::note_rollover(game, season);
    let decided_by = world_year::deciding_country(game);
    apply_season_end_squad_turnover(game, game.clock.current_date.date_naive(), season);
    world_year::note_yearly_run(game, season, decided_by);
    // After every EOS journal post: later settlements, including on this calendar
    // day, belong to the new season. Date-only comparison cannot split the day.
    game.last_season_rollover_journal_len =
        Some(u32::try_from(game.cash_journal.len()).unwrap_or(u32::MAX));
    // After the turnover, so a value is from the rating and the age he starts the next season with.
    crate::contracts::refresh_market_values(game);
    // After the turnover, so the squad each club's budget is set from is the one it starts the next
    // season with.
    crate::ai_wage_budget::restamp_ai_wage_budgets(game);
    // The player's club answers to the same income, and is told.
    crate::wage_budget_income::trim_users_wage_budget(game);
}

/// Development runs once at each rollover, after the career snapshots. Retirement
/// waits for the playing league to finish, for at most one rollover. Staff age out
/// here too. Several players can leave one club at once, so every AI club
/// rebuilds immediately. Youth intake comes last so a club cannot promote
/// a fifteen-year-old on the day he joins based on his rating alone.
pub fn apply_season_end_squad_turnover(game: &mut Game, date: chrono::NaiveDate, season: u32) {
    crate::aging::apply_seasonal_aging(game, date, season);
    crate::staff_retirement::apply_staff_retirement(game, date);
    crate::ai_staff_hiring::hire_for_every_ai_club(game);
    game.last_season_rollover_on = Some(date.format("%Y-%m-%d").to_string());
    crate::ai_contracts::plan_every_ai_squad(game);
    crate::youth_intake::apply_youth_intake(game, date, season);
}

#[cfg(test)]
mod tests {
    use super::{apply_season_end_squad_turnover, renew_squads_and_budgets};
    use crate::end_of_season::tests::{at, calendar_game};
    use crate::game::Game;
    use crate::test_support::{club_in_442, natural_eleven, rated_player};
    use domain::player::Position;
    use domain::staff::{Staff, StaffAttributes, StaffRole};

    /// Given a coach of 80 at a club and the season's end on 30 June 2030
    /// When the season's squad turnover runs
    /// Then he has retired, as part of that turnover: the rollover is where staff age out.
    #[test]
    fn the_season_end_retires_the_staff_who_are_due() {
        let mut game = calendar_game(at(2030, 6, 30));
        game.teams.push(domain::team::Team::new(
            "ai".into(),
            "AI FC".into(),
            "AI".into(),
            "ENG".into(),
            "City".into(),
            "Ground".into(),
            10_000,
        ));
        let mut coach = Staff::new(
            "old-coach".into(),
            "Old".into(),
            "Coach".into(),
            "1950-01-01".into(),
            StaffRole::Coach,
            StaffAttributes {
                coaching: 50,
                judging_ability: 50,
                judging_potential: 50,
                physiotherapy: 50,
            },
        );
        coach.team_id = Some("ai".into());
        game.staff.push(coach);

        apply_season_end_squad_turnover(
            &mut game,
            chrono::NaiveDate::from_ymd_opt(2030, 6, 30).unwrap(),
            2030,
        );

        assert!(game.staff.iter().all(|staff| staff.id != "old-coach"));
    }

    /// Given an AI club whose only coach is 80, and a younger coach on the market
    /// When the season's squad turnover runs
    /// Then the old coach has retired and the club has the market's coach in his place the same
    ///      day: it does not wait a week for its review.
    #[test]
    fn the_season_end_fills_the_post_a_retirement_left() {
        let mut game = calendar_game(at(2030, 6, 30));
        let mut ai_club = domain::team::Team::new(
            "ai".into(),
            "AI FC".into(),
            "AI".into(),
            "ENG".into(),
            "City".into(),
            "Ground".into(),
            10_000,
        );
        ai_club.wage_budget = 1_000_000;
        game.teams.push(ai_club);
        let coach = |id: &str, born: &str, club: Option<&str>| {
            let mut staff = Staff::new(
                id.into(),
                "Some".into(),
                id.into(),
                born.into(),
                StaffRole::Coach,
                StaffAttributes {
                    coaching: 60,
                    judging_ability: 50,
                    judging_potential: 50,
                    physiotherapy: 50,
                },
            );
            staff.wage = 100;
            staff.team_id = club.map(str::to_string);
            staff
        };
        game.staff.push(coach("old", "1950-01-01", Some("ai")));
        game.staff.push(coach("young", "1990-01-01", None));

        apply_season_end_squad_turnover(
            &mut game,
            chrono::NaiveDate::from_ymd_opt(2030, 6, 30).unwrap(),
            2030,
        );

        assert!(game.staff.iter().all(|staff| staff.id != "old"));
        let young = game.staff.iter().find(|staff| staff.id == "young").unwrap();
        assert_eq!(young.team_id.as_deref(), Some("ai"));
    }

    /// Given a season that ends on 30 May 2027
    /// When its squad turnover runs, and every player ages and develops
    /// Then the game keeps that day as its last rollover, so a scout's report from before it reads
    ///      as out of date
    #[test]
    fn a_season_end_records_the_day_players_developed() {
        let mut game = calendar_game(at(2027, 5, 30));
        game.last_season_rollover_on = Some("2026-05-28".to_string());

        apply_season_end_squad_turnover(
            &mut game,
            chrono::NaiveDate::from_ymd_opt(2027, 5, 30).unwrap(),
            2026,
        );

        assert_eq!(game.last_season_rollover_on.as_deref(), Some("2027-05-30"));
    }

    /// Given a season that has ended
    /// When the squads are renewed
    /// Then the new season's spending is counted from after every post already in the journal.
    #[test]
    fn the_new_seasons_spending_starts_after_the_season_ends_own_posts() {
        let game = a_season_ended_with_stale_values();

        assert_eq!(
            game.last_season_rollover_journal_len,
            Some(game.cash_journal.len() as u32)
        );
    }

    /// The end of the season on 30 May 2027 for clubs "ai" and "borrower", every player stored at a
    /// value of 1: an eleven at "ai", one of them lent to "borrower", and a free agent.
    fn a_season_ended_with_stale_values() -> Game {
        let mut game = calendar_game(at(2027, 5, 30));
        game.teams = vec![club_in_442("ai"), club_in_442("borrower")];
        for team in &mut game.teams {
            team.wage_budget = 1_000_000;
        }
        game.players = natural_eleven("ai-p", "ai", 65);
        let lent = game.players.last_mut().unwrap();
        lent.id = "lent".into();
        lent.team_id = Some("borrower".into());
        lent.active_loan = Some(domain::player::ActiveLoan {
            parent_team_id: "ai".into(),
            loan_team_id: "borrower".into(),
            start_date: "2027-02-01".into(),
            end_date: "2027-06-30".into(),
            wage_contribution_pct: 40,
            buy_option_fee: None,
            loan_start_minutes: 0,
            loan_start_appearances: 0,
            development_reported_minutes: 0,
            development_reported_appearances: 0,
        });
        let mut free = rated_player("free", "", Position::Striker, 65);
        free.team_id = None;
        game.players.push(free);
        for player in &mut game.players {
            player.market_value = 1;
        }
        renew_squads_and_budgets(&mut game, 2026, &Default::default());
        game
    }

    fn values_off_the_formula(game: &Game) -> Vec<(&str, u64)> {
        let today = game.clock.current_date.date_naive();
        game.players
            .iter()
            .filter(|player| player.market_value != crate::contracts::worth_on(player, today))
            .map(|player| (player.id.as_str(), player.market_value))
            .collect()
    }

    /// Given a season that ends with every player stored at a value of 1: at his own club, on loan
    ///       or without a club
    /// When the squads are renewed
    /// Then each is valued at what he is worth that day, by the rating and the age he goes on with,
    ///      and so are the recruits who joined the academies the same day
    #[test]
    fn the_season_end_values_every_player_at_what_he_is_worth() {
        let game = a_season_ended_with_stale_values();

        assert!(game.players.len() > 12, "the academies took their recruits");
        assert_eq!(values_off_the_formula(&game), vec![]);
    }
}
