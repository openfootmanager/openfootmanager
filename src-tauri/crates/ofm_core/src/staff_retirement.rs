//! Staff age out of the game (the AI staff management plan, slice 2).
//!
//! At each season's end every member of staff, at a club or on the market, may retire: never
//! before 60, with a chance that rises with age, certainly by 70. Who goes is a seeded roll of the
//! world seed, the member and the year of the rollover, never of the day's draws, so the same
//! world retires the same people and the roll for the coming rollover can be read a year ahead.
//!
//! The roll and the notice go by the calendar year of the rollover, not by the competition's
//! season label: a legacy save counts its seasons from 1 and renumbers them to calendar years at
//! its next rollover (`next_edition`), so a label read now is not the label the next rollover
//! carries, while the date's year is.
//!
//! That is how the player's own staff get their notice. A member of the player's club who will
//! retire at the end of next season is announced in the inbox now, and he leaves only once that
//! notice has been sent (it is in the ledger, `Game::emitted_events`, which a save keeps): a
//! member hired after the notices went out, or who is already old in a save from before this
//! rule, is announced at the next rollover and leaves a season later, never without notice.
//! AI clubs and the market take no notice. A vacancy an AI club is left with is filled by the
//! hiring review that goes with this rule.
//!
//! The assistant who is standing in as an AI club's interim manager is never retired here: the
//! stand-in is covering a post, and who covers it is the manager rules' to decide (#1164).

use std::collections::HashSet;

use chrono::{Datelike, NaiveDate};
use domain::message::{
    ActionType, InboxMessage, MessageAction, MessageCategory, MessageContext, MessagePriority,
};
use domain::staff::{Staff, StaffRole};
use rand::RngExt;

use crate::game::Game;
use crate::seed::rng_for_seed;

/// The age from which a member of staff may retire.
#[cfg(test)]
const FIRST_RETIREMENT_AGE: i32 = 60;
/// The age by which every member of staff has retired.
#[cfg(test)]
const CERTAIN_RETIREMENT_AGE: i32 = 70;

/// The chance, in percent, that a member of staff of `age` retires at a season's end: nothing below
/// 60, rising to certain at 70 (8% at 60, 15% at 62, 25% at 64, 40% at 66, 60% at 68).
fn retirement_chance_percent(age: i32) -> u32 {
    match age {
        ..=59 => 0,
        60 => 8,
        61 => 11,
        62 => 15,
        63 => 20,
        64 => 25,
        65 => 32,
        66 => 40,
        67 => 50,
        68 => 60,
        69 => 80,
        _ => 100,
    }
}

/// How old `staff` is in the season of `year`, reckoned on 1 July as the game reckons a season's
/// ages; a birth date that cannot be read reads as 30, which retires nobody.
fn age_in_season(staff: &Staff, year: i32) -> i32 {
    domain::age::age_on_or_unknown(domain::age::season_midpoint(year), &staff.date_of_birth)
}

/// Whether `staff` retires at the rollover of `year`.
fn retires_at_the_end_of(world_seed: u64, staff: &Staff, year: i32) -> bool {
    let chance = retirement_chance_percent(age_in_season(staff, year));
    if chance == 0 {
        return false;
    }
    let tag = format!("staff-retirement/{}", staff.id);
    let mut rng = rng_for_seed(world_seed, &tag, &year.to_string());
    rng.random_range(0..100u32) < chance
}

/// Whether `staff` is the assistant standing in as the interim manager of his own club: the
/// stand-in keeps his staff record and is the same person (name and birth date) as the manager.
fn is_standing_in(game: &Game, staff: &Staff) -> bool {
    let Some(club) = staff.team_id.as_deref() else {
        return false;
    };
    staff.role == StaffRole::AssistantManager
        && game.managers.iter().any(|manager| {
            manager.interim
                && manager.team_id.as_deref() == Some(club)
                && manager.first_name == staff.first_name
                && manager.last_name == staff.last_name
                && manager.date_of_birth == staff.date_of_birth
        })
}

/// The id of the notice that `staff_id`, of the player's club, retires at the rollover of `year`.
fn notice_id(year: i32, staff_id: &str) -> String {
    format!("staff_retiring_{year}_{staff_id}")
}

/// The letter telling the player that `staff` retires at the end of next season.
fn notice(staff: &Staff, club_id: &str, leaves_in: i32, date: &str) -> InboxMessage {
    let name = if staff.display_name.is_empty() {
        format!("{} {}", staff.first_name, staff.last_name)
    } else {
        staff.display_name.clone()
    };
    let mut params = std::collections::HashMap::new();
    params.insert("name".to_string(), name);
    params.insert("role".to_string(), format!("staff.roles.{:?}", staff.role));
    InboxMessage::new(
        notice_id(leaves_in, &staff.id),
        String::new(),
        String::new(),
        String::new(),
        date.to_string(),
    )
    .with_category(MessageCategory::System)
    .with_priority(MessagePriority::Normal)
    .with_sender_role("")
    .with_action(MessageAction {
        id: "view_staff".to_string(),
        label: String::new(),
        action_type: ActionType::NavigateTo {
            route: "/dashboard?tab=Staff".to_string(),
        },
        resolved: false,
        label_key: Some("be.msg.staffAdvice.actionView".to_string()),
    })
    .with_context(MessageContext {
        team_id: Some(club_id.to_string()),
        ..Default::default()
    })
    .with_i18n(
        "be.msg.staffRetiring.subject",
        "be.msg.staffRetiring.body",
        params,
    )
    .with_sender_i18n("be.sender.directorOfFootball", "be.role.directorOfFootball")
}

/// Retires the staff whose year this is, and tells the player whose staff retire at the next
/// rollover. Returns how many left the game. Run at the rollover, `date` being its day.
pub(crate) fn apply_staff_retirement(game: &mut Game, date: NaiveDate) -> usize {
    let year = date.year();
    let seed = game.seed;
    let user_club = game.manager.team_id.clone();
    let belongs_to_user = |staff: &Staff| user_club.is_some() && staff.team_id == user_club;

    let leaving: HashSet<String> = game
        .staff
        .iter()
        .filter(|staff| retires_at_the_end_of(seed, staff, year))
        .filter(|staff| !is_standing_in(game, staff))
        // The player's own staff go only once their notice has been sent.
        .filter(|staff| {
            !belongs_to_user(staff)
                || crate::inbox::already_emitted(game, &notice_id(year, &staff.id))
        })
        .map(|staff| staff.id.clone())
        .collect();
    game.staff.retain(|staff| !leaving.contains(&staff.id));

    if let Some(club_id) = user_club.as_deref() {
        let today = date.format("%Y-%m-%d").to_string();
        let letters: Vec<InboxMessage> = game
            .staff
            .iter()
            .filter(|staff| staff.team_id.as_deref() == Some(club_id))
            .filter(|staff| retires_at_the_end_of(seed, staff, year + 1))
            .filter(|staff| !is_standing_in(game, staff))
            .map(|staff| notice(staff, club_id, year + 1, &today))
            .collect();
        crate::inbox::emit_all(game, letters);
    }
    leaving.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::GameClock;
    use chrono::{NaiveDate, TimeZone, Utc};
    use domain::manager::Manager;
    use domain::staff::{StaffAttributes, StaffRole};
    use domain::team::Team;

    fn rollover_day() -> NaiveDate {
        NaiveDate::from_ymd_opt(2030, 6, 30).unwrap()
    }

    fn club(id: &str) -> Team {
        Team::new(
            id.to_string(),
            id.to_string(),
            id.to_string(),
            "England".to_string(),
            "City".to_string(),
            "Ground".to_string(),
            10_000,
        )
    }

    /// A member of staff born on 1 January of `born_year`: 72 at the 2030 rollover when born in
    /// 1958 (certain to retire), 69 when born in 1961 (80%, and certain the season after), 45 when
    /// born in 1985.
    fn member(id: &str, role: StaffRole, born_year: i32, club_id: Option<&str>) -> Staff {
        let mut staff = Staff::new(
            id.to_string(),
            "Sam".to_string(),
            format!("Staff {id}"),
            format!("{born_year}-01-01"),
            role,
            StaffAttributes {
                coaching: 50,
                judging_ability: 50,
                judging_potential: 50,
                physiotherapy: 50,
            },
        );
        staff.team_id = club_id.map(str::to_string);
        staff
    }

    /// A world on 30 June 2030 with the clubs "mine" and "ai", whose player manages `users_club`.
    fn game_of(staff: Vec<Staff>, users_club: Option<&str>) -> Game {
        let clock = GameClock::new(Utc.with_ymd_and_hms(2030, 6, 30, 12, 0, 0).unwrap());
        let mut manager = Manager::new(
            "mgr".to_string(),
            "Una".to_string(),
            "User".to_string(),
            "1980-01-01".to_string(),
            "England".to_string(),
        );
        if let Some(club_id) = users_club {
            manager.hire(club_id.to_string());
        }
        Game::new(
            clock,
            manager,
            vec![club("mine"), club("ai")],
            vec![],
            staff,
            vec![],
        )
    }

    fn staff_ids(game: &Game) -> Vec<&str> {
        game.staff.iter().map(|staff| staff.id.as_str()).collect()
    }

    /// Given the ages of the plan (8% at 60, 15% at 62, 25% at 64, 40% at 66, 60% at 68, certain at 70)
    /// When the chance of retiring is read
    /// Then it is nothing below 60, those figures at those ages, rising with every year, and
    ///      certain from 70.
    #[test]
    fn nobody_retires_before_sixty_and_everybody_has_by_seventy() {
        assert_eq!(retirement_chance_percent(40), 0);
        assert_eq!(retirement_chance_percent(59), 0);
        assert_eq!(retirement_chance_percent(60), 8);
        assert_eq!(retirement_chance_percent(62), 15);
        assert_eq!(retirement_chance_percent(64), 25);
        assert_eq!(retirement_chance_percent(66), 40);
        assert_eq!(retirement_chance_percent(68), 60);
        assert_eq!(retirement_chance_percent(CERTAIN_RETIREMENT_AGE), 100);
        assert_eq!(retirement_chance_percent(85), 100);
        for age in FIRST_RETIREMENT_AGE..CERTAIN_RETIREMENT_AGE {
            assert!(retirement_chance_percent(age) < retirement_chance_percent(age + 1));
        }
    }

    /// Given a coach of 72 and one of 45 at an AI club
    /// When the season ends
    /// Then the old one has left the game and the young one stays.
    #[test]
    fn an_old_member_at_an_ai_club_retires_and_a_young_one_stays() {
        let mut game = game_of(
            vec![
                member("old", StaffRole::Coach, 1958, Some("ai")),
                member("young", StaffRole::Coach, 1985, Some("ai")),
            ],
            Some("mine"),
        );

        let left = apply_staff_retirement(&mut game, rollover_day());

        assert_eq!(left, 1);
        assert_eq!(staff_ids(&game), vec!["young"]);
    }

    /// Given a scout of 75 on the market, attached to no club
    /// When the season ends
    /// Then he retires too: the market ages like the clubs.
    #[test]
    fn a_member_on_the_market_retires_too() {
        let mut game = game_of(
            vec![member("free", StaffRole::Scout, 1955, None)],
            Some("mine"),
        );

        apply_staff_retirement(&mut game, rollover_day());

        assert!(game.staff.is_empty());
    }

    /// Given a hundred physios of 59 on the market
    /// When the season ends
    /// Then none retires, whatever the roll: the table has no chance below 60.
    #[test]
    fn nobody_under_sixty_retires() {
        let staff = (0..100)
            .map(|n| member(&format!("m{n}"), StaffRole::Physio, 1971, None))
            .collect();
        let mut game = game_of(staff, Some("mine"));

        let left = apply_staff_retirement(&mut game, rollover_day());

        assert_eq!(left, 0);
        assert_eq!(game.staff.len(), 100);
    }

    /// Given a coach whose birth date cannot be read, and one of 72 beside him
    /// When the season ends
    /// Then the unreadable one stays (he reads as 30), and the old one leaves.
    #[test]
    fn a_birth_date_that_cannot_be_read_never_retires() {
        let mut unreadable = member("unreadable", StaffRole::Coach, 1958, Some("ai"));
        unreadable.date_of_birth = String::new();
        let mut game = game_of(
            vec![
                unreadable,
                member("old", StaffRole::Coach, 1958, Some("ai")),
            ],
            Some("mine"),
        );

        apply_staff_retirement(&mut game, rollover_day());

        assert_eq!(staff_ids(&game), vec!["unreadable"]);
    }

    /// Given the same world twice, with members of every age from 66 to 72
    /// When the season ends in each
    /// Then the same members retire in both (the roll is the world's seed, the member and the
    ///      season), and some of them do.
    #[test]
    fn the_same_world_retires_the_same_people() {
        let build = || {
            game_of(
                (0..40)
                    .map(|n| {
                        member(
                            &format!("m{n}"),
                            StaffRole::Coach,
                            1964 - (n % 7),
                            Some("ai"),
                        )
                    })
                    .collect(),
                Some("mine"),
            )
        };
        let (mut first, mut second) = (build(), build());

        let left = apply_staff_retirement(&mut first, rollover_day());
        apply_staff_retirement(&mut second, rollover_day());

        assert!(left > 0);
        assert_eq!(staff_ids(&first), staff_ids(&second));
    }

    /// Given an assistant of 76 standing in as the interim manager of his AI club, and an old
    ///       coach of the same club
    /// When the season ends
    /// Then the coach retires and the stand-in stays: he is covering a post, and who covers it is
    ///      the manager rules' to say.
    #[test]
    fn an_assistant_standing_in_as_interim_manager_is_not_retired() {
        let assistant = member("asst", StaffRole::AssistantManager, 1954, Some("ai"));
        let mut stand_in = Manager::new(
            "mgr_ai_asst".to_string(),
            assistant.first_name.clone(),
            assistant.last_name.clone(),
            assistant.date_of_birth.clone(),
            "England".to_string(),
        );
        stand_in.interim = true;
        stand_in.hire("ai".to_string());
        let mut game = game_of(
            vec![
                assistant,
                member("coach", StaffRole::Coach, 1954, Some("ai")),
            ],
            Some("mine"),
        );
        game.managers.push(stand_in);

        apply_staff_retirement(&mut game, rollover_day());

        assert_eq!(staff_ids(&game), vec!["asst"]);
    }

    /// Given a coach of the player's club who is 69 now and will be 70 next season
    /// When the season ends
    /// Then he is still on the staff (no notice had been sent), and the player is told he retires
    ///      at the end of next season: the notice is in the inbox, names him and his role, and is in
    ///      the ledger.
    #[test]
    fn the_player_is_told_a_season_ahead_and_the_member_stays_this_year() {
        let mut game = game_of(
            vec![member("coach", StaffRole::Coach, 1961, Some("mine"))],
            Some("mine"),
        );

        let left = apply_staff_retirement(&mut game, rollover_day());

        assert_eq!(left, 0);
        assert_eq!(staff_ids(&game), vec!["coach"]);
        let letter = game
            .messages
            .iter()
            .find(|message| message.id == "staff_retiring_2031_coach")
            .expect("the player is told");
        assert_eq!(
            letter.subject_key.as_deref(),
            Some("be.msg.staffRetiring.subject")
        );
        assert_eq!(
            letter.body_key.as_deref(),
            Some("be.msg.staffRetiring.body")
        );
        assert_eq!(
            letter.i18n_params.get("name"),
            Some(&game.staff[0].display_name)
        );
        assert_eq!(
            letter.i18n_params.get("role").map(String::as_str),
            Some("staff.roles.Coach")
        );
        assert!(game.emitted_events.contains("staff_retiring_2031_coach"));
    }

    /// Given a coach of the player's club, 72 now, whose notice was sent last season
    /// When the season ends
    /// Then he retires.
    #[test]
    fn a_member_who_was_given_notice_retires_when_his_season_comes() {
        let mut game = game_of(
            vec![member("coach", StaffRole::Coach, 1958, Some("mine"))],
            Some("mine"),
        );
        game.emitted_events
            .insert("staff_retiring_2030_coach".to_string());

        let left = apply_staff_retirement(&mut game, rollover_day());

        assert_eq!(left, 1);
        assert!(game.staff.is_empty());
    }

    /// Given a coach of the player's club who is 72 and was never given notice (hired after the
    ///       notices went out, or already old in a save from before the rule)
    /// When the season ends
    /// Then he stays this year and is told of for next season: he leaves a season later, never
    ///      without notice.
    #[test]
    fn a_member_nobody_gave_notice_of_stays_a_season_and_is_told_of() {
        let mut game = game_of(
            vec![member("coach", StaffRole::Coach, 1958, Some("mine"))],
            Some("mine"),
        );

        let left = apply_staff_retirement(&mut game, rollover_day());

        assert_eq!(left, 0);
        assert_eq!(staff_ids(&game), vec!["coach"]);
        assert!(game.emitted_events.contains("staff_retiring_2031_coach"));
    }

    /// Given a coach who was given notice at the player's club and was then released, 72 now
    /// When the season ends
    /// Then he retires all the same: he is on the market, and the market takes no notice.
    #[test]
    fn a_noticed_member_the_player_released_retires_all_the_same() {
        let mut game = game_of(
            vec![member("coach", StaffRole::Coach, 1958, None)],
            Some("mine"),
        );
        game.emitted_events
            .insert("staff_retiring_2030_coach".to_string());

        apply_staff_retirement(&mut game, rollover_day());

        assert!(game.staff.is_empty());
    }

    /// Given a coach of the player's club who will retire next season
    /// When two season ends are run for the same season (a rollover run twice)
    /// Then the player has one notice for him, not two.
    #[test]
    fn the_notice_is_sent_once() {
        let mut game = game_of(
            vec![member("coach", StaffRole::Coach, 1961, Some("mine"))],
            Some("mine"),
        );

        apply_staff_retirement(&mut game, rollover_day());
        apply_staff_retirement(&mut game, rollover_day());

        let notices = game
            .messages
            .iter()
            .filter(|message| message.id == "staff_retiring_2031_coach")
            .count();
        assert_eq!(notices, 1);
    }

    /// Given a player with no club, and an old coach at an AI club
    /// When the season ends
    /// Then the coach retires and nobody is written to.
    #[test]
    fn a_player_without_a_club_has_nobody_to_tell() {
        let mut game = game_of(
            vec![member("coach", StaffRole::Coach, 1958, Some("ai"))],
            None,
        );

        let left = apply_staff_retirement(&mut game, rollover_day());

        assert_eq!(left, 1);
        assert!(game.messages.is_empty());
    }

    /// Given a coach of an AI club who will retire next season
    /// When the season ends
    /// Then the player is not written to about him.
    #[test]
    fn an_ai_clubs_retirement_next_season_is_not_the_players_news() {
        let mut game = game_of(
            vec![member("coach", StaffRole::Coach, 1961, Some("ai"))],
            Some("mine"),
        );

        apply_staff_retirement(&mut game, rollover_day());

        assert!(game.messages.is_empty());
    }

    /// Given a legacy save whose season labels count from 1, and a coach of the player's club who is
    ///       69 now and certain to retire the next summer
    /// When the notice is given at the rollover labelled season 1, and the next rollover is
    ///      labelled 2026 (the calendar edition a legacy season is renumbered to, `next_edition`)
    /// Then he retires at that next rollover, and the player is not told of him a second time: the
    ///      roll and the notice go by the rollover's year, which the label does not change.
    #[test]
    fn a_legacy_save_renumbering_its_season_does_not_lose_the_notice() {
        let mut game = game_of(
            vec![member("coach", StaffRole::Coach, 1961, Some("mine"))],
            Some("mine"),
        );
        let next_summer = NaiveDate::from_ymd_opt(2031, 6, 30).unwrap();

        apply_staff_retirement(&mut game, rollover_day());
        assert_eq!(game.messages.len(), 1);
        let left = apply_staff_retirement(&mut game, next_summer);

        assert_eq!(left, 1);
        assert!(game.staff.is_empty());
        assert_eq!(game.messages.len(), 1);
    }

    /// The ids of the coaches that left `game` between the clone `before` and now.
    fn retired_ids(before: &Game, game: &Game) -> Vec<String> {
        before
            .staff
            .iter()
            .filter(|staff| !game.staff.iter().any(|kept| kept.id == staff.id))
            .map(|staff| staff.id.clone())
            .collect()
    }

    /// Two hundred coaches of an AI club, all born in `born_year`.
    fn two_hundred_coaches(born_year: i32) -> Vec<Staff> {
        (0..200)
            .map(|n| member(&format!("m{n}"), StaffRole::Coach, born_year, Some("ai")))
            .collect()
    }

    /// Given two hundred coaches who are 61 (an 11% chance each)
    /// When the season ends
    /// Then some retire and most stay: far from nobody and far from everybody, so neither "nobody
    ///      rolls" nor "everyone eligible retires" passes.
    #[test]
    fn at_a_non_certain_age_some_retire_and_most_stay() {
        let mut game = game_of(two_hundred_coaches(1969), Some("mine"));

        let left = apply_staff_retirement(&mut game, rollover_day());

        assert!((5..=50).contains(&left), "{left} of 200 retired at 61");
        assert_eq!(game.staff.len(), 200 - left);
    }

    /// Given the same two hundred coaches of 61 in two worlds with different seeds
    /// When the season ends in each
    /// Then not the same coaches retire: the roll is the world's seed.
    #[test]
    fn a_different_world_seed_retires_different_people() {
        let mut first = game_of(two_hundred_coaches(1969), Some("mine"));
        let mut second = game_of(two_hundred_coaches(1969), Some("mine"));
        first.seed = 1;
        second.seed = 2;
        let (before_first, before_second) = (first.clone(), second.clone());

        apply_staff_retirement(&mut first, rollover_day());
        apply_staff_retirement(&mut second, rollover_day());

        assert_ne!(
            retired_ids(&before_first, &first),
            retired_ids(&before_second, &second)
        );
    }

    /// Given the same two hundred coaches, 61 at each of two successive rollovers
    /// When each season ends
    /// Then not the same coaches retire: the roll is the season's.
    #[test]
    fn a_different_season_retires_different_people() {
        let mut this_year = game_of(two_hundred_coaches(1969), Some("mine"));
        let mut next_year = game_of(two_hundred_coaches(1970), Some("mine"));
        let (before_this, before_next) = (this_year.clone(), next_year.clone());

        apply_staff_retirement(&mut this_year, rollover_day());
        apply_staff_retirement(
            &mut next_year,
            NaiveDate::from_ymd_opt(2031, 6, 30).unwrap(),
        );

        assert_ne!(
            retired_ids(&before_this, &this_year),
            retired_ids(&before_next, &next_year)
        );
    }
}
