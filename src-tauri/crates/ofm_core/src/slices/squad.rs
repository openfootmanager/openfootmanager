use crate::game::Game;
use crate::match_day_eligibility::match_day_eligible_players;
use crate::roster::young_enough_for_youth_academy;
use crate::training::{ConditionStatus, condition_status};
use domain::player::Player;
use serde::Serialize;
use std::collections::HashSet;
use ts_rs::TS;

/// Read-only squad projection: eligibility is computed, never persisted on Player.
#[derive(Debug, Serialize, TS)]
pub struct SquadPlayer {
    #[serde(flatten)]
    pub player: Player,
    /// Whole years today; none when his date of birth cannot be read.
    pub age: Option<i32>,
    #[serde(default)]
    pub match_day_eligible: bool,
    /// Whether he is young enough for the youth academy today (`roster`'s one age rule).
    #[serde(default)]
    pub youth_age_eligible: bool,
    /// The band the player's condition is in, with the word and tone the screens show it in.
    pub condition_status: ConditionStatus,
}

/// A squad asked of a club the manager does not run.
pub const ANOTHER_CLUBS_SQUAD: &str = "be.error.anotherClubsSquad";
const NO_TEAM_ASSIGNED: &str = "be.error.noTeamAssigned";

/// Returns the complete academy and senior roster, with the same match-day
/// eligibility the squad builder uses. Views decide what to display from this flag.
///
/// Only the manager's own club: a squad row is the whole player, his rating, attributes,
/// condition, morale and wage, which the club may know only of its own players
/// (`player_knowledge`). Another club's is refused, so this projection is never a way round the
/// knowledge rule; another club's roster is read through the team and player slices.
pub fn query_squad(game: &Game, team_id: &str) -> Result<Vec<SquadPlayer>, String> {
    let own_club = game
        .manager
        .team_id
        .as_deref()
        .ok_or_else(|| NO_TEAM_ASSIGNED.to_string())?;
    if own_club != team_id {
        return Err(ANOTHER_CLUBS_SQUAD.to_string());
    }
    let eligible: HashSet<_> = match_day_eligible_players(&game.players, team_id)
        .into_iter()
        .map(|p| p.id.as_str())
        .collect();
    let today = game.clock.today();
    Ok(game
        .players
        .iter()
        .filter(|p| p.team_id.as_deref() == Some(team_id))
        .map(|p| SquadPlayer {
            // A copy for the screens: never the potential (`crate::wire`).
            player: crate::wire::without_potential(p.clone()),
            age: crate::wire::age_for_readers(today, &p.date_of_birth),
            match_day_eligible: eligible.contains(p.id.as_str()),
            youth_age_eligible: young_enough_for_youth_academy(&p.date_of_birth, today)
                .unwrap_or(false),
            condition_status: condition_status(p.condition),
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::turn::squad::match_day_pool_tests::match_day_game;
    use domain::date::Day;

    /// Given a manager at his club, and another club with players of its own
    /// When the squad of the other club is asked for
    /// Then it is refused: a squad row is the whole player, which the club may know only of its own
    #[test]
    fn another_clubs_squad_is_refused() {
        let mut game = match_day_game(true, 17, 3);
        game.players[0].team_id = Some("rival".into());

        let answer = query_squad(&game, "rival");

        assert_eq!(answer.unwrap_err(), ANOTHER_CLUBS_SQUAD);
    }

    /// Given a manager between jobs
    /// When a club's squad is asked for
    /// Then there is none for him: he runs no club
    #[test]
    fn a_manager_between_jobs_has_no_squad() {
        let mut game = match_day_game(true, 17, 3);
        game.manager.team_id = None;

        assert_eq!(query_squad(&game, "club").unwrap_err(), NO_TEAM_ASSIGNED);
    }

    /// Given a thin senior squad, when the frontend requests its roster,
    /// then the called-up youth is marked eligible without changing his squad role.
    #[test]
    fn the_squad_projection_marks_only_called_up_youth_as_eligible() {
        let game = match_day_game(true, 17, 3);
        let value = serde_json::to_value(query_squad(&game, "club").unwrap()).unwrap();
        let rows = value.as_array().unwrap();
        let row = |id| rows.iter().find(|p| p["id"] == id).unwrap();
        assert_eq!(row("youth-02")["match_day_eligible"], true);
        assert_eq!(row("youth-00")["match_day_eligible"], false);
        assert_eq!(row("youth-02")["squad_role"], "Youth");
        assert_eq!(rows.len(), 20);
    }
    /// Given a squad whose players all have a true potential, and the Wonderkid tag read from it
    /// When the squad is projected for the screens
    /// Then no row carries either: every potential reads 0, and no Wonderkid tag
    #[test]
    fn the_squad_projection_never_sends_a_players_potential() {
        let mut game = match_day_game(true, 17, 3);
        for player in &mut game.players {
            player.potential = 85;
            player.traits.push(domain::player::PlayerTrait::Wonderkid);
        }

        let value = serde_json::to_value(query_squad(&game, "club")).unwrap();

        assert!(
            !value.to_string().contains("\"Wonderkid\""),
            "no row carries the Wonderkid tag read from his potential"
        );

        let potentials = crate::wire::potentials_in(&value);
        assert_eq!(potentials.len(), 20, "every row was looked at");
        assert!(
            potentials.iter().all(|(_, potential)| *potential == 0),
            "{potentials:?}"
        );
        assert!(game.players.iter().all(|player| player.potential == 85));
    }

    /// Given a player on 74 and one on 75, either side of the fresh line,
    /// when the squad is projected for the screens,
    /// then each row carries its condition band with the word key and the tone to paint it in,
    /// so the squad list never applies a threshold of its own.
    #[test]
    fn the_squad_projection_carries_each_players_condition_band() {
        let mut game = match_day_game(true, 17, 3);
        game.players[0].condition = 74;
        game.players[1].condition = 75;
        let tiring_id = game.players[0].id.clone();
        let fresh_id = game.players[1].id.clone();

        let value = serde_json::to_value(query_squad(&game, "club").unwrap()).unwrap();
        let rows = value.as_array().unwrap();
        let status =
            |id: &str| rows.iter().find(|p| p["id"] == id).unwrap()["condition_status"].clone();

        assert_eq!(
            status(&tiring_id),
            serde_json::json!({ "band": "Tiring", "label_key": "be.condition.tiring", "tone": "fair" })
        );
        assert_eq!(
            status(&fresh_id),
            serde_json::json!({ "band": "Fresh", "label_key": "be.condition.fresh", "tone": "good" })
        );
    }

    /// Given an injury crisis and injured academy players, when the squad view is
    /// projected, then treatment-room call-ups remain visible to their manager.
    #[test]
    fn emergency_injured_youth_are_visible_in_the_squad_projection() {
        let mut game = match_day_game(true, 10, 2);
        for p in game
            .players
            .iter_mut()
            .filter(|p| p.squad_role == domain::player::SquadRole::Youth)
        {
            p.injury = Some(domain::player::Injury {
                name: "knock".into(),
                days_remaining: 3,
            });
        }
        let squad = query_squad(&game, "club").unwrap();
        assert!(
            squad
                .iter()
                .filter(|p| p.player.squad_role == domain::player::SquadRole::Youth)
                .all(|p| p.match_day_eligible)
        );
        let (side, _) = crate::turn::squad::build_team_with_bench(&game, "club");
        assert_eq!(side.players.len(), 11);
        for starter in side.players {
            assert!(
                squad
                    .iter()
                    .any(|p| p.player.id == starter.id && p.match_day_eligible)
            );
        }
    }

    /// Given a player whose birthday is today, one whose birthday is tomorrow and one whose date of
    ///       birth cannot be read
    /// When the squad is asked for
    /// Then each row gives his age on the game's date, and none for the third
    #[test]
    fn a_squad_row_gives_his_age_on_the_games_date() {
        let mut game = match_day_game(true, 17, 3);
        game.clock.current_date = Day::from_ymd(2026, 9, 15).unwrap().noon().into();
        for (player, born) in
            game.players
                .iter_mut()
                .zip(["2000-09-15", "2000-09-16", "not a date"])
        {
            player.date_of_birth = born.into();
        }

        let squad = query_squad(&game, "club").unwrap();

        let ages: Vec<_> = squad.iter().take(3).map(|row| row.age).collect();
        assert_eq!(ages, [Some(26), Some(25), None]);
    }

    /// Given two players at the club, one who turns 22 tomorrow and one who turned 22 today
    /// When the squad is asked for
    /// Then only the first is young enough for the youth academy: the rule is the game date's.
    #[test]
    fn a_squad_row_says_whether_he_is_young_enough_for_the_academy() {
        let mut game = match_day_game(true, 17, 3);
        let today = game.clock.today();
        let born = |years: i32, days_later: i64| {
            let day = today.add_days(days_later);
            day.with_year(day.year() - years)
                .expect("not a leap day")
                .to_iso()
        };
        game.players[0].date_of_birth = born(22, 1);
        game.players[1].date_of_birth = born(22, 0);
        let (young, old) = (game.players[0].id.clone(), game.players[1].id.clone());
        let team_id = game
            .manager
            .team_id
            .clone()
            .expect("the manager runs a club");

        let squad = query_squad(&game, &team_id).expect("the manager's own squad");

        let eligible = |id: &str| {
            squad
                .iter()
                .find(|row| row.player.id == id)
                .expect("the player is in the squad")
                .youth_age_eligible
        };
        assert!(eligible(&young));
        assert!(!eligible(&old));
    }
}
