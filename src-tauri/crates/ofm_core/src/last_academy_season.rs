//! What the manager is told about the youngsters who grow too old for the academy.
//!
//! At 21 a youngster leaves the game unless he is promoted or moves up by himself
//! ([`crate::leaving_the_game`]). At a computer club that needs no warning. The manager's own leave
//! only once a letter has said so, early enough to act on, and the letter is remembered after it has
//! been deleted. It goes to everyone who will be too old, also to those who will move up by
//! themselves, and says the same about each: who has the talent for it is a scout's to judge.

use std::collections::HashMap;

use domain::age::age_on_or_unknown;
use domain::date::Day;
use domain::message::{
    ActionType, InboxMessage, MessageAction, MessageCategory, MessageContext, MessagePriority,
};
use domain::player::Player;

use crate::game::Game;
use crate::leaving_the_game::{a_move_keeps_him, has_outgrown_the_academy};

/// The letter comes this many days before the academy season ends.
const NOTICE_DAYS: i64 = 90;
/// With fewer days left than this it is too late for a letter: a manager who has just taken the club,
/// or has just sent a player of 21 to its academy, hears next season.
const SHORTEST_NOTICE_DAYS: i64 = 30;

/// Announce each youngster of the manager's club who will be too old for the academy when the world
/// next turns a year older. One whom a move would keep that day (a sale agreed, or a loan that still
/// runs) gets no letter, unless it falls through in time for one. Called every day; each is announced
/// once a season.
pub(crate) fn announce_last_seasons(game: &mut Game) {
    let Some(club_id) = game.manager.team_id.clone() else {
        return;
    };
    let today = game.clock.today();
    let Some(ends_on) = crate::end_of_season::expected_yearly_run(game) else {
        return;
    };
    if !(SHORTEST_NOTICE_DAYS..=NOTICE_DAYS).contains(&ends_on.days_since(today)) {
        return;
    }
    let letters: Vec<InboxMessage> = game
        .players
        .iter()
        .filter(|player| player.team_id.is_some())
        .filter(|player| player.contract_club_id() == Some(club_id.as_str()))
        .filter(|player| has_outgrown_the_academy(player, ends_on.into()))
        .filter(|player| !a_move_keeps_him(game, player, ends_on))
        .map(|player| last_season_letter(game, player, &club_id, today, ends_on))
        .collect();
    crate::inbox::emit_all(game, letters);
}

/// Whether the manager has been told that this is `player`'s last season in the academy.
pub(crate) fn was_announced(game: &Game, player: &Player) -> bool {
    crate::inbox::already_emitted(game, &letter_id(game, player))
}

/// Tell the manager which of the club's youngsters left the game when the year turned. No letter when
/// nobody did.
pub(crate) fn tell_who_left(game: &mut Game, names: &[String], date: Day, season: u32) {
    if names.is_empty() {
        return;
    }
    let Some(club_id) = game.manager.team_id.clone() else {
        return;
    };
    let params = HashMap::from([
        ("team".to_string(), game.team_name_or_id(&club_id)),
        ("players".to_string(), names.join(", ")),
    ]);
    let context = MessageContext {
        team_id: Some(club_id),
        ..Default::default()
    };
    let letter = letter(format!("academy_leavers_{season}"), date)
        .with_context(context)
        .with_i18n(
            "be.msg.academyLeavers.subject",
            "be.msg.academyLeavers.body",
            params,
        );
    crate::inbox::emit(game, letter);
}

/// The id of `player`'s letter for the year the world is in. Named after the last year that turned,
/// because that is known and stays the same until the next one has.
fn letter_id(game: &Game, player: &Player) -> String {
    match game.world_year.season {
        Some(last) => format!("last_academy_season_{}_after_{last}", player.id),
        None => format!("last_academy_season_{}_first", player.id),
    }
}

/// The letter about `player`. The day it gives is the one the world is expected to turn on, which the
/// text calls approximate; his age is the one he has that day, 22 or more for one who stayed longer.
fn last_season_letter(
    game: &Game,
    player: &Player,
    club_id: &str,
    today: Day,
    ends_on: Day,
) -> InboxMessage {
    let age = age_on_or_unknown(ends_on.into(), &player.date_of_birth);
    letter(letter_id(game, player), today)
        .with_action(MessageAction {
            id: "view_academy".to_string(),
            label: String::new(),
            action_type: ActionType::NavigateTo {
                route: "/dashboard?tab=Youth".to_string(),
            },
            resolved: false,
            label_key: Some("be.msg.lastAcademySeason.actionView".to_string()),
        })
        .with_context(MessageContext {
            team_id: Some(club_id.to_string()),
            player_id: Some(player.id.clone()),
            ..Default::default()
        })
        .with_i18n(
            "be.msg.lastAcademySeason.subject",
            "be.msg.lastAcademySeason.body",
            HashMap::from([
                ("player".to_string(), player.full_name.clone()),
                ("age".to_string(), age.to_string()),
                ("date".to_string(), ends_on.to_iso()),
            ]),
        )
}

/// A letter about the academy, still without its text.
fn letter(id: String, date: Day) -> InboxMessage {
    InboxMessage::new(
        id,
        String::new(),
        String::new(),
        String::new(),
        date.to_iso(),
    )
    .with_category(MessageCategory::System)
    .with_priority(MessagePriority::Normal)
    .with_sender_role("")
    .with_sender_i18n("be.sender.directorOfFootball", "be.role.directorOfFootball")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::end_of_season::{RunAt, expected_yearly_run, run_the_worlds_year};
    use crate::squad_planning::test_fixtures::{
        academy, agree_a_loan, agree_a_sale, found, lend, world,
    };
    use domain::player::{Position, SquadRole};

    /// The fixtures' career opens on 3 August 2026, and its year turns twelve months later. Someone
    /// of 20 there is 21 by then.
    fn with_youngsters(club: &str, youngsters: &[(&str, (u8, u8), i32)]) -> Game {
        let mut game = world();
        for &(id, ratings, age) in youngsters {
            game.players
                .push(academy(id, club, Position::Midfielder, ratings, age));
        }
        game
    }

    fn go_to_days_before_the_year_turns(game: &mut Game, days: i64) {
        let turns_on = expected_yearly_run(game).unwrap();
        let ahead = turns_on.days_since(game.clock.today()) - days;
        game.clock.advance_days(ahead);
    }

    fn a_year_turns(game: &mut Game) {
        go_to_days_before_the_year_turns(game, 0);
        let today = game.clock.today();
        let season = u32::try_from(today.year()).unwrap();
        run_the_worlds_year(game, today, season, RunAt::SeasonEnd);
    }

    fn find<'a>(game: &'a mut Game, id: &str) -> &'a mut Player {
        game.players.iter_mut().find(|p| p.id == id).unwrap()
    }

    fn letters<'a>(game: &'a Game, subject_key: &str) -> Vec<&'a InboxMessage> {
        game.messages
            .iter()
            .filter(|letter| letter.subject_key.as_deref() == Some(subject_key))
            .collect()
    }

    fn last_season_letters(game: &Game) -> Vec<&InboxMessage> {
        letters(game, "be.msg.lastAcademySeason.subject")
    }

    fn is_in_the_game(game: &Game, id: &str) -> bool {
        game.players.iter().any(|player| player.id == id)
    }

    /// Given three academy players of the manager, two of whom will be 21 when the year turns, one
    ///       with a potential of 80 and one of 70
    /// When 91 and then 90 days are left
    /// Then nothing comes on the first day, and on the second a letter for each of the two, with the
    ///      same text, linking to him and to the academy
    #[test]
    fn the_manager_is_told_90_days_before_the_yearly_run() {
        let mut game = with_youngsters(
            "user",
            &[
                ("star", (64, 80), 20),
                ("squad_man", (64, 70), 20),
                ("younger", (64, 70), 19),
            ],
        );

        go_to_days_before_the_year_turns(&mut game, 91);
        announce_last_seasons(&mut game);
        assert!(last_season_letters(&game).is_empty());

        go_to_days_before_the_year_turns(&mut game, 90);
        announce_last_seasons(&mut game);
        let told = last_season_letters(&game);
        let about: Vec<_> = told
            .iter()
            .map(|letter| letter.context.player_id.as_deref())
            .collect();
        assert_eq!(about, [Some("star"), Some("squad_man")]);
        let said_besides_the_name = |letter: &InboxMessage| {
            let mut params = letter.i18n_params.clone();
            params.remove("player");
            params
        };
        assert_eq!(
            said_besides_the_name(told[0]),
            said_besides_the_name(told[1]),
            "only the name tells them apart"
        );
        for letter in told {
            assert_eq!(
                letter.body_key.as_deref(),
                Some("be.msg.lastAcademySeason.body")
            );
            assert!(matches!(
                &letter.actions[0].action_type,
                ActionType::NavigateTo { route } if route == "/dashboard?tab=Youth"
            ));
        }
    }

    /// Given a youngster of the manager who turns 21 in June, before the year turns on 3 August 2027, and
    ///       one who stayed a year longer and will be 22
    /// When the letters about them come
    /// Then each gives that day and the age he will have on it
    #[test]
    fn the_letter_gives_the_day_and_his_age_on_it() {
        let mut game = with_youngsters(
            "user",
            &[("first_time", (50, 60), 20), ("stayed", (50, 60), 21)],
        );
        find(&mut game, "first_time").date_of_birth = "2006-06-01".to_string();
        go_to_days_before_the_year_turns(&mut game, 90);

        announce_last_seasons(&mut game);

        let told: Vec<_> = last_season_letters(&game)
            .into_iter()
            .map(|letter| ["player", "age", "date"].map(|name| letter.i18n_params[name].as_str()))
            .collect();
        assert_eq!(
            told,
            [
                ["first_time", "21", "2027-08-03"],
                ["stayed", "22", "2027-08-03"]
            ]
        );
    }

    /// Given a youngster of the manager who will be 21 when the year turns, 60 days from now
    /// When a day is played
    /// Then his letter is in the inbox
    #[test]
    fn the_letter_comes_in_the_course_of_a_day() {
        let mut game = with_youngsters("user", &[("youngster", (50, 60), 20)]);
        go_to_days_before_the_year_turns(&mut game, 60);

        crate::turn::process_day(&mut game);

        assert_eq!(last_season_letters(&game).len(), 1);
    }

    /// Given a youngster of a computer club who will be 21 when the year turns
    /// When 90 days are left
    /// Then the manager hears nothing about him
    #[test]
    fn the_manager_hears_nothing_about_other_clubs_youngsters() {
        let mut game = with_youngsters("ai", &[("youngster", (50, 60), 20)]);
        go_to_days_before_the_year_turns(&mut game, 90);

        announce_last_seasons(&mut game);

        assert!(last_season_letters(&game).is_empty());
    }

    /// Given two youngsters the manager was told about, one of whom he promoted
    /// When the year turns
    /// Then that one is in the senior squad and the other has left the game
    #[test]
    fn a_youngster_the_manager_promoted_stays() {
        let mut game = with_youngsters(
            "user",
            &[("promoted", (50, 60), 20), ("left_there", (50, 60), 20)],
        );
        go_to_days_before_the_year_turns(&mut game, 90);
        announce_last_seasons(&mut game);
        find(&mut game, "promoted").squad_role = SquadRole::Senior;

        a_year_turns(&mut game);

        assert_eq!(found(&game, "promoted").squad_role, SquadRole::Senior);
        assert!(!is_in_the_game(&game, "left_there"));
    }

    /// Given a manager who takes a club a week before the year turns, with a youngster of 21
    /// When the year turns, and then the next one, with its letter 90 days before
    /// Then he is still in the academy after the first and has left the game after the second
    #[test]
    fn a_youngster_the_manager_was_not_told_about_stays_another_year() {
        let mut game = with_youngsters("ai", &[("youngster", (50, 60), 20)]);
        go_to_days_before_the_year_turns(&mut game, 7);
        game.manager.hire("ai".to_string());

        announce_last_seasons(&mut game);
        assert!(last_season_letters(&game).is_empty());
        a_year_turns(&mut game);
        assert_eq!(found(&game, "youngster").squad_role, SquadRole::Youth);

        go_to_days_before_the_year_turns(&mut game, 90);
        announce_last_seasons(&mut game);
        assert_eq!(last_season_letters(&game).len(), 1);
        a_year_turns(&mut game);
        assert!(!is_in_the_game(&game, "youngster"));
    }

    /// Given a youngster the manager was told about, and then agreed to sell when the window opens
    /// When the year turns
    /// Then he is still in the academy: the deal waits for him
    #[test]
    fn a_youngster_the_manager_has_agreed_to_sell_stays_for_the_deal() {
        let mut game = with_youngsters("user", &[("youngster", (50, 60), 20)]);
        go_to_days_before_the_year_turns(&mut game, 90);
        announce_last_seasons(&mut game);
        assert_eq!(last_season_letters(&game).len(), 1);
        agree_a_sale(find(&mut game, "youngster"), "ai");

        a_year_turns(&mut game);

        assert_eq!(found(&game, "youngster").squad_role, SquadRole::Youth);
    }

    /// Given a youngster the manager has agreed to sell, who will be 21 when the year turns
    /// When 90 days are left, and the deal falls through with 60 left
    /// Then no letter comes on the first day, and one comes on the second
    #[test]
    fn a_youngster_already_sold_gets_a_letter_only_if_the_deal_falls_through() {
        let mut game = with_youngsters("user", &[("youngster", (50, 60), 20)]);
        agree_a_sale(find(&mut game, "youngster"), "ai");

        go_to_days_before_the_year_turns(&mut game, 90);
        announce_last_seasons(&mut game);
        assert!(last_season_letters(&game).is_empty());

        find(&mut game, "youngster").transfer_offers.clear();
        go_to_days_before_the_year_turns(&mut game, 60);
        announce_last_seasons(&mut game);
        assert_eq!(last_season_letters(&game).len(), 1);
    }

    /// Given youngsters of the manager who will be 21 when the year turns on 3 August 2027, out on
    ///       loan, or due to go, until the day before and until the day itself
    /// When 90 days are left
    /// Then a letter comes about those who are back the day before, and about no other
    #[test]
    fn no_letter_comes_about_a_youngster_who_will_still_be_on_loan() {
        let mut game = with_youngsters(
            "user",
            &[
                ("back_before", (50, 60), 20),
                ("still_away", (50, 60), 20),
                ("agreed_back_before", (50, 60), 20),
                ("agreed_still_away", (50, 60), 20),
            ],
        );
        let turns_on = expected_yearly_run(&game).unwrap();
        let day_before = turns_on.add_days(-1);
        lend(find(&mut game, "back_before"), "ai", day_before);
        lend(find(&mut game, "still_away"), "ai", turns_on);
        agree_a_loan(find(&mut game, "agreed_back_before"), "ai", day_before);
        agree_a_loan(find(&mut game, "agreed_still_away"), "ai", turns_on);

        go_to_days_before_the_year_turns(&mut game, 90);
        announce_last_seasons(&mut game);

        let about: Vec<_> = last_season_letters(&game)
            .into_iter()
            .map(|letter| letter.context.player_id.as_deref())
            .collect();
        assert_eq!(about, [Some("back_before"), Some("agreed_back_before")]);
    }

    /// Given a youngster the manager was told about, and then sent on loan for longer than the year
    /// When the year turns
    /// Then he is still in the game: the manager can not promote him while he is away
    #[test]
    fn a_youngster_sent_on_loan_after_the_letter_stays_another_year() {
        let mut game = with_youngsters("user", &[("youngster", (50, 60), 20)]);
        go_to_days_before_the_year_turns(&mut game, 90);
        announce_last_seasons(&mut game);
        assert_eq!(last_season_letters(&game).len(), 1);
        let ends_on = expected_yearly_run(&game).unwrap().add_days(30);
        lend(find(&mut game, "youngster"), "ai", ends_on);

        a_year_turns(&mut game);

        assert_eq!(found(&game, "youngster").squad_role, SquadRole::Youth);
    }

    /// Given a letter the manager deleted
    /// When the next day comes, and the year turns
    /// Then it is not sent again, and the youngster leaves all the same
    #[test]
    fn the_letter_is_sent_once() {
        let mut game = with_youngsters("user", &[("youngster", (50, 60), 20)]);
        go_to_days_before_the_year_turns(&mut game, 90);
        announce_last_seasons(&mut game);
        game.messages.clear();

        go_to_days_before_the_year_turns(&mut game, 89);
        announce_last_seasons(&mut game);
        assert!(last_season_letters(&game).is_empty());

        a_year_turns(&mut game);
        assert!(!is_in_the_game(&game, "youngster"));
    }

    /// Given a club two of whose youngsters leave the game when the year turns, and one with no
    ///       youngsters
    /// When it turns
    /// Then the manager of the first gets one letter naming both, and the other's gets none
    #[test]
    fn the_manager_hears_who_left() {
        let after = |youngsters: &[(&str, (u8, u8), i32)]| {
            let mut game = with_youngsters("user", youngsters);
            go_to_days_before_the_year_turns(&mut game, 90);
            announce_last_seasons(&mut game);
            a_year_turns(&mut game);
            letters(&game, "be.msg.academyLeavers.subject")
                .iter()
                .map(|letter| letter.i18n_params["players"].clone())
                .collect::<Vec<_>>()
        };

        assert_eq!(
            after(&[("Ada", (50, 60), 20), ("Bo", (50, 60), 20)]),
            ["Ada, Bo"]
        );
        assert!(after(&[]).is_empty());
    }
}
