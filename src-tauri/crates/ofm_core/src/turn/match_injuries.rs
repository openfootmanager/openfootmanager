//! Injuries a club match really inflicts.
//!
//! The engine records an injury event when a player is hurt on the pitch. This is where that event
//! stops being a line in the match report and becomes an injury on the player, with a name and a
//! time out, and where the user's physio tells them about it.

use crate::game::Game;
use crate::messages;
use crate::player_wear::{is_serious, roll_injury};
use crate::seed::rng_for_seed;
use domain::player::{Injury, Player};
use std::collections::HashSet;

/// The dice that decide how bad the injuries of one match are, and the only place they are rolled.
/// They are seeded from the career, the day, the fixture and the player, so an injury rolled while
/// the match is played is the one the result applies afterwards.
#[derive(Debug, Clone)]
struct InjuryDice {
    seed: u64,
    day: String,
    fixture_id: String,
}

impl InjuryDice {
    /// The dice of today's match `fixture_id`.
    fn today(game: &Game, fixture_id: &str) -> Self {
        Self {
            seed: game.seed,
            day: game.clock.today().to_iso(),
            fixture_id: fixture_id.to_string(),
        }
    }

    /// The injury `player_id` has if the match hurts him: the same one however often it is asked.
    fn roll(&self, player_id: &str) -> Injury {
        let tag = format!("post-match/injury/{}/{player_id}", self.fixture_id);
        roll_injury(&mut rng_for_seed(self.seed, &tag, &self.day))
    }
}

/// What an injury does to a player while a match is being played.
#[derive(Debug, Clone)]
pub(crate) struct MatchInjuries {
    dice: InjuryDice,
    /// The players who came into the match with an injury, pressed into service by a club with
    /// nobody else. The result gives them no second injury, so being hurt again takes none off.
    already_injured: HashSet<String>,
}

impl MatchInjuries {
    /// For today's match `fixture_id` between `clubs`, each given as its players.
    pub(crate) fn at_kick_off(game: &Game, fixture_id: &str, clubs: &[&[&Player]]) -> Self {
        Self {
            dice: InjuryDice::today(game, fixture_id),
            already_injured: clubs
                .iter()
                .flat_map(|club| club.iter())
                .filter(|player| player.injury.is_some())
                .map(|player| player.id.clone())
                .collect(),
        }
    }

    /// Whether `player_id`, hurt in this match, is too badly hurt to play on.
    pub(crate) fn end_the_match_of(&self, player_id: &str) -> bool {
        !self.already_injured.contains(player_id) && is_serious(&self.dice.roll(player_id))
    }
}

/// Turns the engine's injury events into player injuries.
///
/// One injury per player per match, never on an already injured player, and never one the engine
/// did not produce. How bad each one is comes from the match's [`InjuryDice`].
pub(super) fn apply_match_injuries(
    game: &mut Game,
    fixture_id: &str,
    report: &engine::MatchReport,
) {
    let user_team_id = game.manager.team_id.clone();
    let today = game.clock.today().to_iso();
    let dice = InjuryDice::today(game, fixture_id);
    let mut physio_reports = Vec::new();

    for event in report
        .events
        .iter()
        .filter(|event| event.event_type == engine::EventType::Injury)
    {
        let Some(player_id) = event.player_id.as_deref() else {
            continue;
        };

        let Some(player) = game
            .players
            .iter_mut()
            .find(|player| player.id == player_id)
        else {
            continue;
        };
        if player.injury.is_some() {
            continue;
        }

        let injury = dice.roll(player_id);
        if user_team_id.is_some() && player.team_id == user_team_id {
            physio_reports.push((player.id.clone(), player.match_name.clone(), injury.clone()));
        }
        player.injury = Some(injury);
    }

    for (player_id, player_name, injury) in physio_reports {
        let message_id = format!("match_injury_{fixture_id}_{player_id}");
        crate::inbox::emit_once(game, &message_id, || {
            messages::match_injury_message(
                &message_id,
                &player_id,
                &player_name,
                &injury.name,
                injury.days_remaining,
                &today,
            )
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{clock::GameClock, test_support::uniform_attributes};
    use domain::date::Day;
    use domain::{manager::Manager, player::Position, team::Team};
    use engine::{EventType, MatchEvent, MatchReport, Side, TeamStats, Zone};
    use std::collections::HashMap;

    fn game() -> Game {
        let clock = GameClock::new(Day::from_ymd(2025, 6, 15).unwrap().noon().into());
        let mut manager = Manager::new(
            "manager".into(),
            "Test".into(),
            "Manager".into(),
            "1980-01-01".into(),
            "ENG".into(),
        );
        manager.hire("home".into());
        let mut teams = Vec::new();
        let mut players = Vec::new();
        for id in ["home", "away"] {
            teams.push(Team::new(
                id.into(),
                format!("{id} FC"),
                id.into(),
                "ENG".into(),
                "London".into(),
                "Ground".into(),
                20_000,
            ));
            for index in 0..3 {
                let mut player = Player::new(
                    format!("{id}-{index}"),
                    "Player".into(),
                    format!("{id} Player {index}"),
                    "1995-01-01".into(),
                    "ENG".into(),
                    Position::Midfielder,
                    uniform_attributes(65),
                );
                player.team_id = Some(id.into());
                players.push(player);
            }
        }
        let mut game = Game::new(clock, manager, teams, players, vec![], vec![]);
        game.seed = 77;
        game
    }

    fn report_with_events(events: &[(EventType, &str)]) -> MatchReport {
        MatchReport {
            home_goals: 0,
            away_goals: 0,
            home_stats: TeamStats::default(),
            away_stats: TeamStats::default(),
            events: events
                .iter()
                .map(|(event_type, id)| {
                    MatchEvent::new(30, event_type.clone(), Side::Home, Zone::Midfield)
                        .with_player(id)
                })
                .collect(),
            goals: vec![],
            player_stats: HashMap::new(),
            home_possession: 50.0,
            total_minutes: 90,
            home_penalties: None,
            away_penalties: None,
        }
    }

    fn report_with_injuries(player_ids: &[&str]) -> MatchReport {
        let events: Vec<_> = player_ids
            .iter()
            .map(|id| (EventType::Injury, *id))
            .collect();
        report_with_events(&events)
    }

    fn injury_of<'a>(game: &'a Game, id: &str) -> Option<&'a Injury> {
        game.players
            .iter()
            .find(|player| player.id == id)
            .and_then(|player| player.injury.as_ref())
    }

    fn physio_messages(game: &Game) -> Vec<&domain::message::InboxMessage> {
        game.messages
            .iter()
            .filter(|message| message.id.starts_with("match_injury_"))
            .collect()
    }

    /// Given a career, a fixture and a player,
    /// When the match's dice are rolled for the player,
    /// Then the injury is the one the career's own stream of that day, fixture and player gives: a
    ///      career in progress keeps the injuries it would have had.
    #[test]
    fn the_match_dice_are_the_careers_own_stream_for_the_day_fixture_and_player() {
        let game = game();

        for player in ["home-0", "home-1", "away-2"] {
            let rolled = InjuryDice::today(&game, "fixture-1").roll(player);
            let expected = roll_injury(&mut game.rng_for(
                &format!("post-match/injury/fixture-1/{player}"),
                "2025-06-15",
            ));
            assert_eq!(
                (rolled.name, rolled.days_remaining),
                (expected.name, expected.days_remaining)
            );
        }
    }

    /// Given a player whose injury in a match would be serious,
    /// When he is hurt in it, having come into it fit or already injured,
    /// Then it ends his match only if he was fit: a second injury never reaches his record, so it
    ///      does not take him off either.
    #[test]
    fn a_player_who_kicked_off_injured_is_not_taken_off_by_another_injury() {
        let mut game = game();
        let fixture = (0..100)
            .map(|n| format!("fixture-{n}"))
            .find(|id| is_serious(&InjuryDice::today(&game, id).roll("home-1")))
            .expect("one roll in a hundred is serious");
        let ends_his_match = |game: &Game| {
            let players: Vec<&Player> = game.players.iter().collect();
            MatchInjuries::at_kick_off(game, &fixture, &[&players]).end_the_match_of("home-1")
        };
        assert!(ends_his_match(&game));

        game.players[1].injury = Some(Injury {
            name: "common.injuries.calfStrain".into(),
            days_remaining: 3,
        });

        assert!(!ends_his_match(&game));
    }

    /// Given a club match in which the engine records an injury to a player
    /// When the match result is applied
    /// Then that player is injured, with a translated name and an expected time out.
    #[test]
    fn an_injury_in_a_club_match_sticks() {
        let mut game = game();

        apply_match_injuries(&mut game, "fixture-1", &report_with_injuries(&["home-1"]));

        let injury = injury_of(&game, "home-1").expect("injured");
        assert!(injury.name.starts_with("common.injuries."));
        assert!(injury.days_remaining >= 1);
    }

    /// Given a club match in which players score, foul, are booked and tackle, but the engine
    ///       records no injury
    /// When the result is applied
    /// Then no player is injured and the physio says nothing: only an injury event injures.
    #[test]
    fn nothing_is_invented_when_the_engine_recorded_no_injury() {
        let mut game = game();
        let report = report_with_events(&[
            (EventType::Goal, "home-1"),
            (EventType::Foul, "home-1"),
            (EventType::YellowCard, "home-1"),
            (EventType::Tackle, "home-1"),
            (EventType::Foul, "away-1"),
            (EventType::RedCard, "away-1"),
        ]);

        apply_match_injuries(&mut game, "fixture-1", &report);

        assert!(game.players.iter().all(|player| player.injury.is_none()));
        assert!(physio_messages(&game).is_empty());
    }

    /// Given a player who is already injured
    /// When an injury event names them again
    /// Then they keep exactly the injury they had.
    #[test]
    fn an_already_injured_player_is_not_injured_twice() {
        let mut game = game();
        let existing = Injury {
            name: "common.injuries.calfStrain".into(),
            days_remaining: 40,
        };
        game.players[1].injury = Some(existing.clone());

        apply_match_injuries(&mut game, "fixture-1", &report_with_injuries(&["home-1"]));

        let injury = injury_of(&game, "home-1").expect("still injured");
        assert_eq!(injury.name, existing.name);
        assert_eq!(injury.days_remaining, 40);
        assert!(physio_messages(&game).is_empty());
    }

    /// Given a player named by two injury events in one match
    /// When the result is applied
    /// Then they carry one injury and the physio reports it once.
    #[test]
    fn two_events_for_one_player_make_one_injury_and_one_message() {
        let mut game = game();

        apply_match_injuries(
            &mut game,
            "fixture-1",
            &report_with_injuries(&["home-1", "home-1"]),
        );

        assert!(injury_of(&game, "home-1").is_some());
        assert_eq!(physio_messages(&game).len(), 1);
    }

    /// Given a player of the user's club injured in a match
    /// When the result is applied, the message is deleted, the game is saved and reloaded, and the
    ///      injury is cleared and the same match is applied again
    /// Then exactly one physio message was ever sent, naming the injury and the time out.
    #[test]
    fn the_physio_tells_the_manager_once_even_after_delete_and_reload() {
        let mut game = game();
        apply_match_injuries(&mut game, "fixture-1", &report_with_injuries(&["home-1"]));
        let injury = injury_of(&game, "home-1").expect("injured").clone();
        let sent = physio_messages(&game);
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].id, "match_injury_fixture-1_home-1");
        assert_eq!(
            sent[0].subject_key.as_deref(),
            Some("be.msg.matchInjury.subject")
        );
        assert_eq!(sent[0].i18n_params.get("injury"), Some(&injury.name));
        assert_eq!(
            sent[0].i18n_params.get("days"),
            Some(&injury.days_remaining.to_string())
        );

        game.messages.clear();
        let mut reloaded: Game =
            serde_json::from_value(crate::wire::truthful_value(&game).unwrap()).unwrap();
        reloaded.players[1].injury = None;
        apply_match_injuries(
            &mut reloaded,
            "fixture-1",
            &report_with_injuries(&["home-1"]),
        );

        assert!(physio_messages(&reloaded).is_empty());
    }

    /// Given a player of another club injured in a match
    /// When the result is applied
    /// Then they are injured and the user receives no message.
    #[test]
    fn other_clubs_injuries_are_silent() {
        let mut game = game();

        apply_match_injuries(&mut game, "fixture-1", &report_with_injuries(&["away-1"]));

        assert!(injury_of(&game, "away-1").is_some());
        assert!(physio_messages(&game).is_empty());
    }

    /// Given the same seed
    /// When the same match is applied to two identical games
    /// Then the same players are injured for the same durations.
    #[test]
    fn the_same_seed_gives_the_same_injuries() {
        let mut first = game();
        let mut second = game();
        let report = report_with_injuries(&["home-0", "away-2"]);

        apply_match_injuries(&mut first, "fixture-1", &report);
        apply_match_injuries(&mut second, "fixture-1", &report);

        for id in ["home-0", "away-2"] {
            let a = injury_of(&first, id).expect("injured");
            let b = injury_of(&second, id).expect("injured");
            assert_eq!((&a.name, a.days_remaining), (&b.name, b.days_remaining));
        }
    }
}
