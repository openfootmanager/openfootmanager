use super::{Taper, TeamTrainingPlan, teams_playing_on};
use crate::ai_training::{HIGH_INTENSITY_MIN, likely_starters, likely_starters_condition};
use crate::game::Game;
use crate::match_day_eligibility::players_by_club;
use crate::turn::squad::match_day_selection;
use domain::player::Player;
use domain::team::TrainingIntensity;
use std::collections::{HashMap, HashSet};

struct StartingEleven {
    ids: HashSet<String>,
    condition: f64,
}

/// The planner and the session share one selection. Only ids and the reading
/// survive the lookup, so training can update the players in their usual order.
pub(crate) struct TrainingSquads {
    pub(super) playing_today: HashSet<String>,
    starters: HashMap<String, StartingEleven>,
}

impl TrainingSquads {
    pub(crate) fn new(game: &Game, weekday_num: u32) -> Self {
        let playing_today = teams_playing_on(
            game,
            &game.clock.current_date.format("%Y-%m-%d").to_string(),
        );
        let clubs = players_by_club(&game.players);
        let mut starters = HashMap::new();
        for team in &game.teams {
            if playing_today.contains(&team.id)
                || !team.training_schedule.is_training_day(weekday_num)
            {
                continue;
            }
            let club = clubs.get(team.id.as_str()).map_or(&[][..], Vec::as_slice);
            let eleven = if game.manager.team_id.as_ref() == Some(&team.id) {
                // Honour saved slots, including the same replacements as kick-off.
                match_day_selection(game, &team.id, club, None).eleven
            } else {
                likely_starters(&team.formation, club)
            };
            starters.insert(
                team.id.clone(),
                StartingEleven {
                    condition: likely_starters_condition(&eleven),
                    ids: eleven.into_iter().map(|p| p.id.clone()).collect(),
                },
            );
        }
        Self {
            playing_today,
            starters,
        }
    }

    pub(crate) fn starters_condition(&self, team_id: &str) -> Option<f64> {
        self.starters.get(team_id).map(|eleven| eleven.condition)
    }

    pub(super) fn take_starters(&mut self, team_id: &str) -> HashSet<String> {
        self.starters
            .remove(team_id)
            .map(|eleven| eleven.ids)
            .unwrap_or_default()
    }
}

/// One match calls for a taper for the starters. With two, even a reserve
/// may be needed. Low always lets the manager ease off for the whole squad.
pub(super) fn trains_at_high(player: &Player, plan: &TeamTrainingPlan) -> bool {
    player.injury.is_none()
        && f64::from(player.condition) > HIGH_INTENSITY_MIN
        && plan.intensity != TrainingIntensity::Low
        && plan.taper != Some(Taper::Congested)
        && !plan.starters.contains(&player.id)
}

#[cfg(test)]
mod tests {
    use crate::game::Game;
    use crate::test_support::{club_in_442, game_with_user_at_user, natural_eleven, rated_player};
    use crate::training::process_training;
    use domain::league::{Fixture, League};
    use domain::player::{Injury, Player, Position};
    use domain::team::{TrainingFocus, TrainingIntensity, TrainingSchedule};

    const TUESDAY: u32 = 1;
    const RESERVE: usize = 11;

    // Identical recovery throughout: 80 stamina, neutral age, morale and fitness,
    // no staff. A session restores 2 after its cost, Recovery 8, a day off 9.
    fn squad(club: &str) -> Vec<Player> {
        let mut squad = natural_eleven(club, club, 75);
        squad.push(rated_player(
            &format!("{club}-spare"),
            club,
            Position::Goalkeeper,
            70,
        ));
        for player in &mut squad {
            player.date_of_birth = "1999-01-01".into();
            player.attributes.stamina = 80;
            player.morale = 50;
            player.fitness = 60;
            player.condition = 90;
            player.potential = 95;
        }
        squad
    }

    fn training_club(id: &str) -> domain::team::Team {
        let mut team = club_in_442(id);
        team.training_focus = TrainingFocus::Technical;
        team.training_schedule = TrainingSchedule::Balanced;
        team.training_intensity = TrainingIntensity::Medium;
        team
    }

    fn training_game() -> Game {
        game_with_user_at_user(vec![training_club("user")], squad("user"))
    }

    fn two_clubs() -> Game {
        let mut game = training_game();
        game.teams.push(training_club("away"));
        game.players.extend(squad("away"));
        game
    }

    fn fixtures(game: &mut Game, dates: &[&str]) {
        game.league = Some(League {
            fixtures: dates
                .iter()
                .map(|date| Fixture {
                    id: (*date).into(),
                    date: (*date).into(),
                    home_team_id: "user".into(),
                    away_team_id: "away".into(),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        });
    }

    /// Given a Medium club, when a reserve at 86 trains, then he pays for High
    /// and gains more than the same keeper on Medium from the same rolls.
    #[test]
    fn a_fresh_reserve_trains_at_high() {
        // Use paired draws until one falls between the two gain rates.
        let extra_gain = (1..=512).any(|seed| {
            let mut fresh = training_game();
            fresh.seed = seed;
            fresh.players[RESERVE].condition = 86;
            let mut normal = fresh.clone();
            normal.players[RESERVE].condition = 85;
            process_training(&mut fresh, TUESDAY);
            process_training(&mut normal, TUESDAY);

            assert_eq!(fresh.players[RESERVE].condition, 78);
            assert_eq!(normal.players[RESERVE].condition, 81);
            let skills = |p: &Player| {
                let a = &p.attributes;
                i32::from(a.passing) + i32::from(a.handling) + i32::from(a.reflexes)
            };
            skills(&fresh.players[RESERVE]) > skills(&normal.players[RESERVE])
        });
        assert!(
            extra_gain,
            "the fresh reserve never gained more than at Medium"
        );
    }

    /// Given a saved XI starting the weaker keeper, when the club trains,
    /// then all eleven keep Medium and the displaced keeper works harder.
    #[test]
    fn the_saved_eleven_keep_the_club_session() {
        let mut game = training_game();
        game.teams[0].starting_xi_ids = game.players[..11].iter().map(|p| p.id.clone()).collect();
        game.teams[0].starting_xi_ids[0] = game.players[RESERVE].id.clone();
        process_training(&mut game, TUESDAY);

        for starter in &game.players[1..] {
            assert_eq!(starter.condition, 86, "{}", starter.id);
        }
        assert_eq!(game.players[0].condition, 82);
    }

    /// Given one fixture tomorrow, when the club trains, then the starters
    /// taper from either setting while the fresh reserve still does High.
    #[test]
    fn a_single_match_spares_the_starters_but_not_the_reserves() {
        for (setting, expected) in [
            (TrainingIntensity::Medium, 98),
            (TrainingIntensity::High, 86),
        ] {
            let mut game = training_game();
            game.teams[0].training_intensity = setting.clone();
            fixtures(&mut game, &["2026-09-02"]);
            process_training(&mut game, TUESDAY);

            assert_eq!(game.teams[0].training_intensity, setting);
            for starter in &game.players[..11] {
                assert_eq!(starter.condition, expected, "{}", starter.id);
            }
            assert_eq!(game.players[RESERVE].condition, 82);
        }
    }

    /// Given a fresh reserve, when injury, condition, the calendar or the manager
    /// calls for rest, then only the unrestricted session costs him ten.
    #[test]
    fn reserves_who_need_rest_keep_their_normal_load() {
        let train = |mut game: Game, weekday| {
            process_training(&mut game, weekday);
            game.players[RESERVE].condition
        };
        let mut game = training_game();
        assert_eq!(train(game.clone(), TUESDAY), 82);
        assert_eq!(train(game.clone(), 2), 99);
        game.players[RESERVE].condition = 85;
        assert_eq!(train(game, TUESDAY), 81);

        let mut injured = training_game();
        injured.players[RESERVE].injury = Some(Injury {
            name: "strain".into(),
            days_remaining: 5,
        });
        assert_eq!(train(injured, TUESDAY), 91);
        let mut low = training_game();
        low.teams[0].training_intensity = TrainingIntensity::Low;
        assert_eq!(train(low, TUESDAY), 89);
        let mut recovery = training_game();
        recovery.players[RESERVE].training_focus = Some(TrainingFocus::Recovery);
        assert_eq!(train(recovery, TUESDAY), 98);
        let mut busy = training_game();
        fixtures(&mut busy, &["2026-09-02", "2026-09-08"]);
        assert_eq!(train(busy, TUESDAY), 98);
        let mut playing = training_game();
        fixtures(&mut playing, &["2026-09-01"]);
        assert_eq!(train(playing, TUESDAY), 90);
    }

    /// Given identical squads and plans, when both clubs train, then the same
    /// eleven at each keep Medium and both spare keepers train at High.
    #[test]
    fn the_user_and_computer_clubs_share_the_same_sessions() {
        let mut game = two_clubs();
        process_training(&mut game, TUESDAY);

        assert_eq!(game.players.len(), 24);
        for club in game.players.chunks_exact(12) {
            for starter in &club[..11] {
                assert_eq!(starter.condition, 86, "{}", starter.id);
            }
            assert_eq!(club[RESERVE].condition, 82);
        }
    }

    /// Given a Tuesday when the computer would choose Technical at Medium,
    /// when clubs plan in reverse order, then reusing the picks gives each
    /// player the same session and draws as training on those settings directly.
    #[test]
    fn reusing_the_planners_eleven_preserves_each_players_draws() {
        let mut direct = two_clubs();
        // The first choice is tired enough to rotate at kick-off. Reading
        // his deputy instead would lift the mean from 84.7 to 89.1 (High).
        direct.players[12].condition = 42;
        for player in &mut direct.players[13..23] {
            player.condition = 89;
        }
        let mut planned = direct.clone();
        planned.teams.reverse();
        planned.teams[0].training_intensity = TrainingIntensity::Low;
        process_training(&mut direct, TUESDAY);
        let squads = crate::ai_training::plan_training(&mut planned, TUESDAY);
        crate::training::process_training_with_squads(&mut planned, TUESDAY, squads);

        assert_eq!(
            planned.teams[0].training_intensity,
            TrainingIntensity::Medium
        );
        assert_eq!(planned.players[12].condition, 38);
        assert_eq!(planned.players[23].condition, 82);
        for (a, b) in direct.players.iter().zip(&planned.players) {
            assert_eq!(a.id, b.id);
            assert_eq!(a.condition, b.condition, "{}", a.id);
            assert_eq!(a.fitness, b.fitness, "{}", a.id);
            assert_eq!(
                serde_json::to_value(&a.attributes).unwrap(),
                serde_json::to_value(&b.attributes).unwrap(),
                "{}",
                a.id
            );
        }
    }
}
