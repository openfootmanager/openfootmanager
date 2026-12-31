use super::{Taper, TeamTrainingPlan, TrainingScope, teams_playing_on};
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
pub(crate) struct TrainingSquads<'a> {
    pub(super) scope: TrainingScope<'a>,
    playing_today: HashSet<String>,
    starters: HashMap<String, StartingEleven>,
}

impl<'a> TrainingSquads<'a> {
    pub(crate) fn new(game: &Game, weekday_num: u32, scope: TrainingScope<'a>) -> Self {
        let mut squads = Self {
            scope,
            playing_today: teams_playing_on(
                game,
                &game.clock.current_date.format("%Y-%m-%d").to_string(),
            ),
            starters: HashMap::new(),
        };
        let clubs = players_by_club(&game.players);
        for team in &game.teams {
            if !squads.train_today(&team.id) || !team.training_schedule.is_training_day(weekday_num)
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
            squads.starters.insert(
                team.id.clone(),
                StartingEleven {
                    condition: likely_starters_condition(&eleven),
                    ids: eleven.into_iter().map(|p| p.id.clone()).collect(),
                },
            );
        }
        squads
    }

    /// Whether the day's session, or rest, is for `team_id`: a club in scope with no match today.
    pub(super) fn train_today(&self, team_id: &str) -> bool {
        self.scope.covers(Some(team_id)) && !self.playing_today.contains(team_id)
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
/// An injured player doesn't train, so the setting never reaches him.
pub(super) fn trains_at_high(player: &Player, plan: &TeamTrainingPlan) -> bool {
    f64::from(player.condition) > HIGH_INTENSITY_MIN
        && plan.intensity != TrainingIntensity::Low
        && plan.taper != Some(Taper::Congested)
        && !plan.starters.contains(&player.id)
}

#[cfg(test)]
mod tests {
    use crate::game::Game;
    use crate::test_support::{club_in_442, game_with_user_at_user, natural_eleven, rated_player};
    use crate::training::{TrainingScope, process_training};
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

    /// The reserve's condition after his club trains on `weekday`. He starts on 90.
    fn reserve_after(mut game: Game, weekday: u32) -> u8 {
        process_training(&mut game, weekday);
        game.players[RESERVE].condition
    }

    /// Given a fresh reserve and a free week, when the club trains, then he does the High session.
    #[test]
    fn an_unrestricted_session_costs_the_reserve_more() {
        assert_eq!(reserve_after(training_game(), TUESDAY), 82);
    }

    /// Given a fresh reserve, when his club has a rest day, then he rests too.
    #[test]
    fn a_reserve_rests_on_a_rest_day() {
        assert_eq!(reserve_after(training_game(), 2), 99);
    }

    /// Given a reserve on exactly 85, when the club trains, then he keeps the club's session.
    #[test]
    fn a_reserve_on_the_condition_limit_keeps_the_club_session() {
        let mut game = training_game();
        game.players[RESERVE].condition = 85;
        assert_eq!(reserve_after(game, TUESDAY), 81);
    }

    /// Given an injured reserve, when the club trains, then he recovers.
    #[test]
    fn an_injured_reserve_recovers() {
        let mut game = training_game();
        game.players[RESERVE].injury = Some(Injury {
            name: "strain".into(),
            days_remaining: 5,
        });
        assert_eq!(reserve_after(game, TUESDAY), 91);
    }

    /// Given a club on Low, when it trains, then the fresh reserve stays on a light session.
    #[test]
    fn low_intensity_keeps_the_reserve_on_light_sessions() {
        let mut game = training_game();
        game.teams[0].training_intensity = TrainingIntensity::Low;
        assert_eq!(reserve_after(game, TUESDAY), 89);
    }

    /// Given a reserve whose own focus is Recovery, when the club trains, then he recovers.
    #[test]
    fn a_reserve_on_recovery_focus_recovers() {
        let mut game = training_game();
        game.players[RESERVE].training_focus = Some(TrainingFocus::Recovery);
        assert_eq!(reserve_after(game, TUESDAY), 98);
    }

    /// Given two matches in the next seven days, when the club trains, then the reserve recovers.
    #[test]
    fn a_busy_week_gives_the_reserve_recovery_work() {
        let mut game = training_game();
        fixtures(&mut game, &["2026-09-02", "2026-09-08"]);
        assert_eq!(reserve_after(game, TUESDAY), 98);
    }

    /// Given a match today, when the day is processed, then the reserve doesn't train.
    #[test]
    fn a_reserve_does_not_train_on_a_match_day() {
        let mut game = training_game();
        fixtures(&mut game, &["2026-09-01"]);
        assert_eq!(reserve_after(game, TUESDAY), 90);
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

    /// Trains `game` on a Tuesday for `club` alone, with attribute gains or without.
    fn train_only(game: &mut Game, club: &str, raises_attributes: bool) {
        let clubs = std::collections::HashSet::from([club.to_string()]);
        let scope = TrainingScope {
            clubs: Some(&clubs),
            raises_attributes,
        };
        let squads = crate::ai_training::plan_training(game, TUESDAY, scope);
        crate::training::process_training_with_squads(game, TUESDAY, squads);
    }

    /// Given two clubs, one of them the computer's with its training set to Defending
    /// When a day's training is for the other alone
    /// Then the other trains, and the computer's club keeps its settings and its players as they were
    #[test]
    fn a_club_out_of_scope_neither_plans_nor_trains() {
        let mut game = two_clubs();
        game.teams[1].training_focus = TrainingFocus::Defending;
        let as_json = |players: &[Player]| serde_json::to_value(players).unwrap();
        let away_before = as_json(&game.players[12..]);

        train_only(&mut game, "user", true);

        assert_eq!(game.players[0].condition, 86);
        assert_eq!(game.teams[1].training_focus, TrainingFocus::Defending);
        assert_eq!(as_json(&game.players[12..]), away_before);
    }

    /// Given a player whose author rated him 88, above what his attributes come to
    /// When his club trains, without attribute gains and then with them
    /// Then without them he pays for the session and keeps his attributes and his 88, which an
    ///      ordinary session works out again from the attributes
    #[test]
    fn a_session_without_attribute_gains_costs_condition_and_leaves_the_rating() {
        let mut game = training_game();
        game.players[0].ovr = 88;
        let attributes_before = game.players[0].attributes.clone();

        train_only(&mut game, "user", false);

        assert_eq!(game.players[0].condition, 86);
        assert_eq!(game.players[0].attributes, attributes_before);
        assert_eq!(game.players[0].ovr, 88);

        train_only(&mut game, "user", true);

        assert_ne!(game.players[0].ovr, 88);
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
        let squads =
            crate::ai_training::plan_training(&mut planned, TUESDAY, TrainingScope::WHOLE_WORLD);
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
