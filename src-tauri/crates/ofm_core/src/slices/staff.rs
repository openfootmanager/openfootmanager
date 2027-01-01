use serde::{Deserialize, Serialize};

use crate::game::{Game, ScoutingAssignment, YouthScoutingAssignment};
use crate::player_tier::PlayerTier;
use crate::staff_rating::staff_rating;
use crate::staff_signing::signing_refusal;
use crate::staff_tier::staff_tier;
use domain::date::Day;
use domain::staff::Staff;
use domain::team::Team;

/// A staff member as the Staff page lists him: his record, with his rating and its tier beside it,
/// so the frontend shows the game's figure and tone instead of formulas of its own (#589).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StaffRow {
    #[serde(flatten)]
    pub staff: Staff,
    /// Whole years today; none when the date of birth cannot be read.
    #[serde(default)]
    pub age: Option<i32>,
    /// [`staff_rating`]: the attribute, or blend, his role's work runs on. Public for the hiring
    /// market's free agents too, as their attributes are.
    #[serde(default)]
    pub rating: u8,
    /// [`staff_tier`]: where that rating stands among his own role, which the page paints.
    #[serde(default)]
    pub tier: PlayerTier,
    /// The translation key that says why the club the slice is for cannot sign him (his tier is
    /// above what its reputation can attract: `staff_signing`), or none. Only the hiring market's
    /// rows carry one.
    #[serde(default)]
    pub refusal: Option<String>,
}

impl StaffRow {
    fn of(staff: &Staff, today: Day) -> Self {
        let rating = staff_rating(staff);
        Self {
            age: crate::wire::age_for_readers(today, &staff.date_of_birth),
            rating,
            tier: staff_tier(&staff.role, rating),
            refusal: None,
            staff: staff.clone(),
        }
    }

    /// A row of the hiring market, with the reason club `team_id` cannot sign him, if it cannot.
    fn of_candidate(staff: &Staff, today: Day, teams: &[Team], team_id: &str) -> Self {
        let mut row = Self::of(staff, today);
        row.refusal = signing_refusal(teams, team_id, row.tier).map(str::to_string);
        row
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StaffSlice {
    pub team_staff: Vec<StaffRow>,
    pub available_staff: Vec<StaffRow>,
    pub scouting_assignments: Vec<ScoutingAssignment>,
    pub youth_scouting_assignments: Vec<YouthScoutingAssignment>,
}

/// Returns the staff slice for a given team:
/// - `team_staff`: staff contracted to this team, each with his rating
/// - `available_staff`: unattached staff (no team_id), the hiring market, each with his rating
/// - `scouting_assignments` / `youth_scouting_assignments`: all active assignments
///   (single-manager game means all assignments belong to this team's scouts)
pub fn query_staff(game: &Game, team_id: &str) -> StaffSlice {
    let today = game.clock.today();
    StaffSlice {
        team_staff: game
            .staff
            .iter()
            .filter(|s| s.team_id.as_deref() == Some(team_id))
            .map(|s| StaffRow::of(s, today))
            .collect(),
        available_staff: game
            .staff
            .iter()
            .filter(|s| s.team_id.is_none())
            .map(|s| StaffRow::of_candidate(s, today, &game.teams, team_id))
            .collect(),
        scouting_assignments: game.scouting_assignments.clone(),
        youth_scouting_assignments: game.youth_scouting_assignments.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::GameClock;
    use domain::manager::Manager;
    use domain::staff::{StaffAttributes, StaffRole};

    fn club(id: &str, reputation: u32) -> Team {
        let mut team = Team::new(
            id.to_string(),
            id.to_string(),
            "CLB".to_string(),
            "England".to_string(),
            "London".to_string(),
            "Ground".to_string(),
            25_000,
        );
        team.reputation = reputation;
        team
    }

    fn coach(id: &str, coaching: u8, team_id: Option<&str>) -> Staff {
        let mut staff = Staff::new(
            id.to_string(),
            "Pat".to_string(),
            "Coach".to_string(),
            "1980-01-01".to_string(),
            StaffRole::Coach,
            StaffAttributes {
                coaching,
                judging_ability: 50,
                judging_potential: 50,
                physiotherapy: 30,
            },
        );
        staff.team_id = team_id.map(str::to_string);
        staff
    }

    fn game_of_two_clubs(staff: Vec<Staff>) -> Game {
        Game::new(
            GameClock::new(Day::from_ymd(2026, 8, 1).unwrap().noon().into()),
            Manager::new(
                "mgr".to_string(),
                "Test".to_string(),
                "Manager".to_string(),
                "1980-01-01".to_string(),
                "England".to_string(),
            ),
            vec![club("small", 100), club("big", 900)],
            vec![],
            staff,
            vec![],
        )
    }

    /// Given a world of two clubs, an S-tier coach (coaching 95), an A-tier coach (85), a B-tier
    ///       one (78) and a lesser one (60) on the market
    /// When the slice is asked for the small club, and for the big one
    /// Then the small club's rows say S and A are out of reach with the keys for each tier and
    ///      carry nothing for the others; the big club's carry no refusal at all.
    #[test]
    fn a_candidate_a_clubs_reputation_puts_out_of_reach_carries_the_reason() {
        let game = game_of_two_clubs(vec![
            coach("s", 95, None),
            coach("a", 85, None),
            coach("b", 78, None),
            coach("rest", 60, None),
        ]);

        let refusals = |team: &str| -> Vec<(String, Option<String>)> {
            query_staff(&game, team)
                .available_staff
                .into_iter()
                .map(|row| (row.staff.id, row.refusal))
                .collect()
        };

        assert_eq!(
            refusals("small"),
            vec![
                (
                    "s".to_string(),
                    Some("be.error.staffTierOutOfReachS".to_string())
                ),
                (
                    "a".to_string(),
                    Some("be.error.staffTierOutOfReachA".to_string())
                ),
                ("b".to_string(), None),
                ("rest".to_string(), None),
            ]
        );
        assert!(refusals("big").iter().all(|(_, refusal)| refusal.is_none()));
    }

    /// Given a club's own staff, an S-tier coach among them
    /// When the slice is asked for that club
    /// Then its own staff carry no refusal: only the hiring market's rows can be out of reach.
    #[test]
    fn the_clubs_own_staff_are_never_out_of_reach() {
        let game = game_of_two_clubs(vec![coach("mine", 95, Some("small"))]);

        let slice = query_staff(&game, "small");

        assert!(slice.team_staff.iter().all(|row| row.refusal.is_none()));
    }

    /// Given a coach of the club whose birthday is today, and two on the market: one whose birthday
    ///       is tomorrow and one whose date of birth cannot be read
    /// When the slice is asked for
    /// Then each row gives the age on the game's date, and none for the third
    #[test]
    fn a_staff_row_gives_the_age_on_the_games_date() {
        let born = |id, date: &str, team_id| {
            let mut staff = coach(id, 60, team_id);
            staff.date_of_birth = date.to_string();
            staff
        };
        let game = game_of_two_clubs(vec![
            born("today", "1980-08-01", Some("small")),
            born("tomorrow", "1980-08-02", None),
            born("unknown", "not a date", None),
        ]);

        let slice = query_staff(&game, "small");

        assert_eq!(slice.team_staff[0].age, Some(46));
        let market: Vec<_> = slice.available_staff.iter().map(|row| row.age).collect();
        assert_eq!(market, [Some(45), None]);
    }
}
