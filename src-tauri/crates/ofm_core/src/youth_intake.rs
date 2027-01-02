//! A club's annual youth intake: the youngsters who join its academy at each
//! season's end.
//!
//! The intake is the world's one ordinary source of new players. Without it a
//! world only loses them: players retire, the academies the generator seeded
//! empty within a few seasons, the free-agent pool drains, and from then on
//! clubs live on the squad floor's emergency top-up.
//!
//! One rule for every club, the player's included. It is split in two on
//! purpose: [`plan_for`] decides how many youngsters a club takes and where they
//! play, from its academy alone and with no randomness, so a later academy cost
//! can price a plan before anything is generated; [`apply_youth_intake`] then
//! brings the planned youngsters in.

use crate::game::Game;
use crate::squad_floor::{group_index, thinnest_first};
use domain::contract_ledger::ContractSource;
use domain::date::Day;
use domain::message::{InboxMessage, MessageCategory, MessagePriority};
use domain::player::{Player, PlayerMovementKind, Position, SquadRole};
use domain::team::Team;
use std::collections::HashMap;

/// Academy players a club aims to hold in each position group, in the squad
/// floor's `[GK, DEF, MID, FWD]` order. Shaped like a squad, a keeper included,
/// so the players who graduate from it can replace the ones who retire.
const ACADEMY_TARGET_PER_GROUP: [usize; 4] = [1, 2, 2, 1];

/// Youngsters every club takes in a season, however full its academy is. A
/// club always renews itself a little; the minimum is what keeps one whose
/// academy is full from going a whole season without a newcomer.
const MIN_INTAKE: usize = 1;

/// Youngsters a club takes in a season at most, however empty its academy is.
/// A club rebuilding an academy does it over a few seasons, not in one summer.
const MAX_INTAKE: usize = 3;

/// The age a youngster joins an academy at. Younger than a youth scout's
/// recruit, who is found ready to play: an intake joins to be brought on, and
/// has until he is 21 for a club to pick him (`leaving_the_game`).
const INTAKE_AGE: u32 = 14;

/// Which youngsters a club takes in this season: one position group per
/// recruit, a keeper first when the academy has none.
///
/// Pure and free: what the finance epic will attach an academy cost to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IntakePlan {
    pub groups: Vec<Position>,
}

/// The intake a club with `academy` takes: as many youngsters as it is short of
/// [`ACADEMY_TARGET_PER_GROUP`], between [`MIN_INTAKE`] and [`MAX_INTAKE`]; a
/// keeper first when it has none, then its thinnest groups.
pub fn plan_for<'a>(academy: impl IntoIterator<Item = &'a Player>) -> IntakePlan {
    let mut have = [0usize; 4];
    for player in academy {
        have[group_index(&player.position)] += 1;
    }
    let size = intake_size(have);

    let keeper = group_index(&Position::Goalkeeper);
    let mut groups = Vec::with_capacity(size);
    if have[keeper] == 0 {
        groups.push(Position::Goalkeeper);
        have[keeper] += 1;
    }
    while groups.len() < size {
        let thinnest = thinnest_first(have, ACADEMY_TARGET_PER_GROUP).remove(0);
        have[group_index(&thinnest)] += 1;
        groups.push(thinnest);
    }
    IntakePlan { groups }
}

/// How many youngsters a club whose academy holds `have` per group takes: what
/// it lacks of [`ACADEMY_TARGET_PER_GROUP`], between [`MIN_INTAKE`] and
/// [`MAX_INTAKE`]. The one place an intake's size is decided.
fn intake_size(have: [usize; 4]) -> usize {
    let lacking: usize = ACADEMY_TARGET_PER_GROUP
        .iter()
        .zip(have)
        .map(|(target, have)| target.saturating_sub(have))
        .sum();
    lacking.clamp(MIN_INTAKE, MAX_INTAKE)
}

/// Every club takes its season's intake into its academy on `date`, the end of
/// `season`.
pub fn apply_youth_intake(game: &mut Game, date: Day, season: u32) {
    let clubs: Vec<String> = game.teams.iter().map(|team| team.id.clone()).collect();
    for club in clubs {
        take_youth_intake(game, &club, date, season);
    }
}

/// One club takes its season's intake into its academy on `date`, the end of its
/// `season`. The player's club is told who joined.
pub fn take_youth_intake(game: &mut Game, team_id: &str, date: Day, season: u32) {
    let Some(team_index) = game.teams.iter().position(|team| team.id == team_id) else {
        log::error!("[youth_intake] no club {team_id} to take an intake");
        return;
    };
    // An academy player out on loan belongs to the academy of the club that
    // owns him and gets him back, not the one borrowing him for a season.
    let plan = plan_for(game.players.iter().filter(|player| {
        player.squad_role == SquadRole::Youth && player.contract_club_id() == Some(team_id)
    }));

    let recruits = draw_recruits(game, team_index, &plan, date);
    if recruits.len() < plan.groups.len() {
        log::error!(
            "[youth_intake] no contract end can be worked out from {date} for {} of {team_id}'s {} recruits",
            plan.groups.len() - recruits.len(),
            plan.groups.len()
        );
    }
    let joined = sign_recruits(game, team_index, recruits, date);
    if game.manager.team_id.as_deref() == Some(team_id) && !joined.is_empty() {
        tell_the_player(game, team_index, &joined, date, season);
    }
}

/// What a recruit is offered when the board will not pay what he asks: the least
/// any player in the game is paid a week.
const YOUTH_MINIMUM_WAGE: u32 = crate::contracts::MINIMUM_DEFAULT_WAGE as u32;

/// The wage `team` pays a recruit who asks `asking` a week: what he asks when
/// the board's one wage rule permits it, judging him as a newcomer to the bill,
/// else the youth minimum. The minimum needs no permission: a club can always
/// sign its own recruits on it, however far over its wage limit it is (the
/// maintainer's ruling, 29 Dec 2026, #1694).
fn agreed_wage(game: &Game, team: &Team, recruit: &Player, asking: u32) -> u32 {
    let verdict =
        crate::contract_wage_policy::joining_wage_policy_verdict(game, team, recruit, asking);
    if verdict.permits() {
        asking
    } else {
        YOUTH_MINIMUM_WAGE
    }
}

/// One planned recruit, drawn: the youngster, the wage he asks, and when the
/// contract he asks for ends.
struct Drawn {
    recruit: Player,
    asking: u32,
    end: Day,
}

/// Draw `plan`'s youngsters for the club at `team_index`, in plan order, each
/// with the terms he asks: those he was generated with when they run past
/// `date`, the club's standard terms otherwise. One with neither is left out: his
/// contract's end would be past the last year the calendar has.
fn draw_recruits(game: &Game, team_index: usize, plan: &IntakePlan, date: Day) -> Vec<Drawn> {
    // The club's own stream of the save's seed for the day, so a replayed season
    // end draws the same youngsters whatever order the clubs come in (their ids
    // are still fresh), and two careers from one package do not.
    let mut rng = game.rng_for(
        &format!("youth-intake/{}", game.teams[team_index].id),
        &date.to_iso(),
    );
    let team = &game.teams[team_index];
    let reputations = crate::generator::ReputationScale::of_clubs(&game.teams);
    let mut drawn: Vec<Drawn> = plan
        .groups
        .iter()
        .filter_map(|group| {
            let mut recruit = crate::generator::generate_youth_intake_recruit(
                team,
                &reputations,
                group,
                INTAKE_AGE,
                date.year() as u32,
                &mut rng,
            );
            be_of_intake_age_by(&mut recruit, date);
            let own_terms = recruit
                .contract_end()
                .and_then(crate::contracts::parse_contract_date)
                .filter(|end| *end > date)
                .map(|end| (recruit.wage(), end))
                .filter(|(wage, _)| *wage > 0);
            let (asking, end) = own_terms
                .or_else(|| crate::contracts::standard_contract_terms(&recruit, team, date, 0))?;
            Some(Drawn {
                recruit,
                asking,
                end,
            })
        })
        .collect();
    crate::generator::tell_apart_from_team_mates(
        drawn.iter_mut().map(|one| &mut one.recruit),
        &team.id,
        game,
        &mut rng,
    );
    drawn
}

/// A recruit is generated to be [`INTAKE_AGE`] in the year he joins. One whose birthday is still to
/// come is born a year earlier, so that he is that age on the day.
fn be_of_intake_age_by(recruit: &mut Player, date: Day) {
    let born = Day::parse_lenient(&recruit.date_of_birth);
    if domain::age::playing_age(date, &recruit.date_of_birth) < INTAKE_AGE
        && let Some(a_year_earlier) = born.and_then(|born| born.checked_add_months(-12))
    {
        recruit.date_of_birth = a_year_earlier.to_iso();
    }
}

/// Sign `recruits` into the academy of the club at `team_index`, in order, each
/// on his [`agreed_wage`], and name them. Joining is a contract made mid-career,
/// so it goes in his history, as a scouted youngster's signing does.
fn sign_recruits(
    game: &mut Game,
    team_index: usize,
    recruits: Vec<Drawn>,
    date: Day,
) -> Vec<String> {
    let mut joined = Vec::with_capacity(recruits.len());
    for Drawn {
        mut recruit,
        asking,
        end,
    } in recruits
    {
        let team = &game.teams[team_index];
        let wage = agreed_wage(game, team, &recruit, asking);
        crate::contracts::record_movement(
            &mut recruit,
            crate::contracts::contract_entry(
                PlayerMovementKind::FreeAgentSigning,
                date,
                team,
                crate::contracts::contract_record(date, end, wage, ContractSource::FreeAgent),
            ),
        );
        recruit.jersey_number = crate::roster::resolve_jersey_for(game, &recruit, team);
        joined.push(recruit.full_name.clone());
        game.players.push(recruit);
    }
    joined
}

/// Tell the player who joined the academy. Saves made before #1694 may still hold
/// this message with the body `bodyPartlyRefused` or `bodyAllRefused`, from when
/// the board could turn recruits away, so the locales keep both texts.
fn tell_the_player(game: &mut Game, team_index: usize, joined: &[String], date: Day, season: u32) {
    let team = &game.teams[team_index];
    let mut params = HashMap::new();
    params.insert("team".to_string(), team.name.clone());
    params.insert("players".to_string(), joined.join(", "));
    let message = InboxMessage::new(
        format!("youth_intake_{}_{season}", team.id),
        String::new(),
        String::new(),
        String::new(),
        date.to_iso(),
    )
    .with_category(MessageCategory::ScoutReport)
    .with_priority(MessagePriority::Normal)
    .with_sender_role("")
    .with_i18n(
        "be.msg.youthIntake.subject",
        "be.msg.youthIntake.body",
        params,
    )
    .with_sender_i18n("be.sender.assistantManager", "be.role.assistantManager");
    crate::inbox::emit(game, message);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::GameClock;
    use crate::squad_floor::MIN_PLAYERS_PER_GROUP;
    use crate::test_support::uniform_attributes;
    use domain::manager::Manager;
    use domain::team::Team;

    const SEASON: u32 = 2026;

    fn season_end() -> Day {
        Day::from_ymd(2027, 5, 30).unwrap()
    }

    fn youngster(id: &str, team_id: &str, position: Position) -> Player {
        let mut player = Player::new(
            id.to_string(),
            id.to_string(),
            id.to_string(),
            "2009-03-01".to_string(),
            "ENG".to_string(),
            position,
            uniform_attributes(50),
        );
        player.team_id = Some(team_id.to_string());
        player.squad_role = SquadRole::Youth;
        player
    }

    /// An academy with `per_group` youngsters, `[GK, DEF, MID, FWD]`.
    fn academy(team_id: &str, per_group: [usize; 4]) -> Vec<Player> {
        MIN_PLAYERS_PER_GROUP
            .iter()
            .zip(per_group)
            .flat_map(|((group, _), count)| {
                (0..count).map(move |n| {
                    youngster(&format!("{team_id}-{group:?}-{n}"), team_id, group.clone())
                })
            })
            .collect()
    }

    fn team(id: &str) -> Team {
        Team::new(
            id.to_string(),
            format!("{id} FC"),
            "CLB".to_string(),
            "England".to_string(),
            "London".to_string(),
            "Ground".to_string(),
            20_000,
        )
    }

    /// The player's club `user` and an AI club `rival`, with these academies.
    fn world(user_academy: [usize; 4], rival_academy: [usize; 4]) -> Game {
        let clock = GameClock::new(Day::from_ymd(2027, 5, 30).unwrap().noon());
        let mut manager = Manager::new(
            "mgr".to_string(),
            "Test".to_string(),
            "Manager".to_string(),
            "1980-01-01".to_string(),
            "England".to_string(),
        );
        manager.hire("user".to_string());
        let mut players = academy("user", user_academy);
        players.extend(academy("rival", rival_academy));
        Game::new(
            clock,
            manager,
            vec![team("user"), team("rival")],
            players,
            vec![],
            vec![],
        )
    }

    fn newcomers<'a>(before: &Game, after: &'a Game, team_id: &str) -> Vec<&'a Player> {
        after
            .players
            .iter()
            .filter(|player| player.team_id.as_deref() == Some(team_id))
            .filter(|player| !before.players.iter().any(|old| old.id == player.id))
            .collect()
    }

    fn intake(game: &Game) -> Game {
        let mut after = game.clone();
        apply_youth_intake(&mut after, season_end(), SEASON);
        after
    }

    // -- the rule ------------------------------------------------------------

    #[test]
    fn every_club_takes_youngsters_in_each_season() {
        let before = world([1, 3, 3, 2], [0, 1, 1, 0]);
        let after = intake(&before);
        for club in ["user", "rival"] {
            assert!(
                !newcomers(&before, &after, club).is_empty(),
                "{club} took nobody into its academy"
            );
        }
    }

    /// Given a youngster who would join with the surname of a player already in the academy
    /// When the club takes its intake
    /// Then he joins with another surname.
    #[test]
    fn a_recruit_does_not_share_a_surname_with_a_player_of_the_club() {
        let mut before = world([1, 3, 3, 2], [0, 1, 1, 0]);
        let surname = newcomers(&before, &intake(&before), "user")[0]
            .match_name
            .clone();
        before.players[0].match_name = surname.clone();

        let after = intake(&before);

        let joined = newcomers(&before, &after, "user");
        assert!(!joined.is_empty());
        assert!(joined.iter().all(|player| player.match_name != surname));
    }

    #[test]
    fn the_intake_fills_what_the_academy_lacks() {
        let at_target = academy("club", ACADEMY_TARGET_PER_GROUP);
        assert_eq!(plan_for(&at_target).groups.len(), MIN_INTAKE);

        let empty: Vec<Player> = Vec::new();
        assert_eq!(plan_for(&empty).groups.len(), MAX_INTAKE);

        // A defender and a forward short, between the bounds: exactly those two.
        let mut shape = ACADEMY_TARGET_PER_GROUP;
        shape[group_index(&Position::Defender)] -= 1;
        shape[group_index(&Position::Forward)] -= 1;
        let two_short = academy("club", shape);
        assert_eq!(
            plan_for(&two_short).groups,
            vec![Position::Defender, Position::Forward]
        );
    }

    #[test]
    fn a_club_with_a_full_academy_still_takes_the_minimum() {
        let overfull = academy("club", [2, 5, 5, 3]);
        assert_eq!(plan_for(&overfull).groups.len(), MIN_INTAKE);
    }

    #[test]
    fn the_intake_includes_a_keeper_when_the_academy_has_none() {
        // Further short of defenders and midfielders than of a keeper, and at
        // the maximum intake: the keeper is still the first recruit.
        let no_keeper = academy("club", [0, 0, 0, 1]);
        let plan = plan_for(&no_keeper);
        assert_eq!(plan.groups.len(), MAX_INTAKE);
        assert_eq!(plan.groups[0], Position::Goalkeeper);

        let with_keeper = academy("club", [1, 1, 1, 1]);
        assert!(
            !plan_for(&with_keeper)
                .groups
                .contains(&Position::Goalkeeper)
        );
    }

    /// Given two clubs with empty academies
    /// When their intakes join on a day early in the year, in the middle and at its end, for ten years
    /// Then every recruit is 14 that day
    #[test]
    fn recruits_join_at_14() {
        let before = world([0, 0, 0, 0], [0, 0, 0, 0]);
        for year in 2027..2037 {
            for (month, day) in [(1, 1), (2, 28), (5, 30), (12, 31)] {
                let joined_on = Day::from_ymd(year, month, day).unwrap();
                let mut after = before.clone();
                apply_youth_intake(&mut after, joined_on, SEASON);
                let ages: Vec<_> = ["user", "rival"]
                    .iter()
                    .flat_map(|club| newcomers(&before, &after, club))
                    .map(|recruit| domain::age::age_on(joined_on, &recruit.date_of_birth))
                    .collect();
                assert_eq!(ages, vec![Some(14); 2 * MAX_INTAKE], "{joined_on}");
            }
        }
    }

    #[test]
    fn recruits_are_academy_players_of_the_club() {
        let mut before = world([0, 0, 0, 0], [0, 0, 0, 0]);
        // A senior squad already wearing the shirts a generated player's
        // squad slot would hand him.
        for number in 1..=40u8 {
            let mut senior = youngster(&format!("senior-{number}"), "rival", Position::Midfielder);
            senior.squad_role = SquadRole::Senior;
            senior.jersey_number = Some(number);
            before.players.push(senior);
        }
        let after = intake(&before);
        let recruits = newcomers(&before, &after, "rival");
        assert_eq!(recruits.len(), MAX_INTAKE);
        let mut shirts: std::collections::HashSet<u8> = (1..=40).collect();
        for recruit in recruits {
            assert_eq!(recruit.squad_role, SquadRole::Youth);
            let age = crate::generator::opening_player_age(&recruit.date_of_birth, 2027)
                .expect("a recruit has a date of birth");
            assert!(
                (INTAKE_AGE as i32..=INTAKE_AGE as i32 + 1).contains(&age),
                "a recruit of 14 in May is 14 or 15 in July, not {age}"
            );
            assert_eq!(recruit.contract_start(), Some("2027-05-30"));
            assert!(
                recruit.contract_end().is_some_and(|end| end > "2027-05-30"),
                "a recruit holds a contract that runs past the day he joins"
            );
            assert!(recruit.wage() > 0);
            // Joining is a contract made mid-career, recorded in his history as
            // a signing from no club, for this club.
            let entry = recruit
                .movement_history
                .last()
                .expect("joining is in his history");
            assert_eq!(
                entry.kind,
                domain::player::PlayerMovementKind::FreeAgentSigning
            );
            assert_eq!(entry.to_team_id.as_deref(), Some("rival"));
            assert_eq!(
                entry.contract.as_ref().map(|record| &record.source),
                Some(&ContractSource::FreeAgent)
            );
            assert!(!recruit.transfer_listed && !recruit.loan_listed);
            let shirt = recruit.jersey_number.expect("a recruit wears a shirt");
            assert!(
                shirts.insert(shirt),
                "shirt {shirt} is already worn at the club"
            );
        }
    }

    #[test]
    fn the_intake_is_one_plan_a_cost_can_attach_to() {
        let before = world([0, 2, 1, 2], [1, 3, 3, 2]);
        let after = intake(&before);
        // No money moves today: the finance epic prices the plan later.
        for (old, new) in before.teams.iter().zip(&after.teams) {
            assert_eq!(old.finance, new.finance, "{} paid for its intake", old.id);
        }
        // What was taken in is exactly the plan.
        for club in ["user", "rival"] {
            let academy: Vec<&Player> = before
                .players
                .iter()
                .filter(|player| player.team_id.as_deref() == Some(club))
                .collect();
            let mut planned = plan_for(academy).groups;
            let mut taken: Vec<Position> = newcomers(&before, &after, club)
                .into_iter()
                .map(|recruit| recruit.position.to_group_position())
                .collect();
            planned.sort_by_key(group_index);
            taken.sort_by_key(group_index);
            assert_eq!(
                taken, planned,
                "{club} took in something other than its plan"
            );
        }
    }

    #[test]
    fn a_replayed_season_end_takes_in_the_same_youngsters() {
        let before = world([0, 0, 0, 0], [0, 1, 1, 1]);
        let names = |game: &Game| {
            newcomers(&before, game, "rival")
                .into_iter()
                .map(|recruit| (recruit.full_name.clone(), recruit.date_of_birth.clone()))
                .collect::<Vec<_>>()
        };
        assert_eq!(names(&intake(&before)), names(&intake(&before)));
    }

    /// Given two careers in the same world — the same club ids, as two careers
    /// started from one package have — but different saves, when a season
    /// ends, then each draws its own intake: the draw comes from the save's
    /// seed, not from the club id alone.
    #[test]
    fn two_saves_of_one_world_draw_different_intakes() {
        let drawn = |seed: u64| {
            let mut before = world([0, 0, 0, 0], [0, 0, 0, 0]);
            before.seed = seed;
            let after = intake(&before);
            newcomers(&before, &after, "rival")
                .into_iter()
                .map(|recruit| (recruit.full_name.clone(), recruit.date_of_birth.clone()))
                .collect::<Vec<_>>()
        };
        assert_ne!(drawn(1), drawn(2));
    }

    /// Given an AI club with no seniors to spare and nothing on the market, when
    /// the world's yearly work runs, then the youngsters it takes in are
    /// still in its academy afterwards: a fourteen-year-old joins to be brought
    /// on, not to be promoted by the rebuild on the day he arrives.
    #[test]
    fn a_recruit_is_not_promoted_on_the_day_he_joins() {
        let before = world([0, 0, 0, 0], [0, 0, 0, 0]);
        let mut after = before.clone();
        crate::end_of_season::run_the_worlds_year(
            &mut after,
            season_end(),
            SEASON,
            crate::end_of_season::RunAt::SeasonEnd,
        );

        let recruits = newcomers(&before, &after, "rival");
        assert_eq!(recruits.len(), MAX_INTAKE);
        for recruit in recruits {
            assert_eq!(
                recruit.squad_role,
                SquadRole::Youth,
                "{} was promoted the day he joined",
                recruit.full_name
            );
        }
    }

    /// Given a youth forward the rival owns, out on loan at the player's club,
    /// when the season ends, then he counts for the academy he belongs to and
    /// returns to: the rival, which has its forward, takes a keeper; the
    /// borrower, which has none of its own, takes a forward.
    #[test]
    fn a_loaned_youngster_counts_for_the_club_that_owns_him() {
        let mut shape = ACADEMY_TARGET_PER_GROUP;
        shape[group_index(&Position::Forward)] = 0;
        let mut before = world(shape, shape);
        let mut loanee = youngster("loanee", "user", Position::Forward);
        loanee.active_loan = Some(domain::player::ActiveLoan {
            parent_team_id: "rival".to_string(),
            loan_team_id: "user".to_string(),
            start_date: "2026-08-01".to_string(),
            end_date: "2027-06-30".to_string(),
            wage_contribution_pct: 100,
            buy_option_fee: None,
            previous_seasons_minutes: 0,
            previous_seasons_appearances: 0,
            loan_start_minutes: 0,
            loan_start_appearances: 0,
            development_reported_minutes: 0,
            development_reported_appearances: 0,
        });
        before.players.push(loanee);

        let after = intake(&before);
        let groups = |club: &str| {
            newcomers(&before, &after, club)
                .into_iter()
                .map(|recruit| recruit.position.to_group_position())
                .collect::<Vec<_>>()
        };
        assert_eq!(groups("user"), vec![Position::Forward]);
        assert_eq!(groups("rival"), vec![Position::Goalkeeper]);
    }

    // -- the board and the wages ------------------------------------------------

    /// Both clubs with empty academies, a weekly wage budget of `budget`, and
    /// one senior paid `senior_wage` — the rest of the wage bill.
    fn world_on_a_budget(budget: i64, senior_wage: u32) -> Game {
        let mut game = world([0, 0, 0, 0], [0, 0, 0, 0]);
        for team in &mut game.teams {
            team.wage_budget = budget;
        }
        for club in ["user", "rival"] {
            let mut senior = youngster(&format!("{club}-senior"), club, Position::Midfielder);
            senior.squad_role = SquadRole::Senior;
            senior.stage_wage(senior_wage);
            game.players.push(senior);
        }
        game
    }

    /// A youngster registered to `club`'s academy, as a recruit is when the
    /// board judges him.
    fn a_recruit_of(club: &str) -> Player {
        youngster("recruit", club, Position::Forward)
    }

    fn rival(game: &Game) -> &Team {
        game.teams.iter().find(|team| team.id == "rival").unwrap()
    }

    /// Given a club the board lets spend, a recruit joins on the wage he asks.
    #[test]
    fn a_recruit_the_board_can_afford_joins_on_the_wage_he_asks() {
        let game = world_on_a_budget(200_000, 1_000);
        let recruit = a_recruit_of("rival");
        assert_eq!(agreed_wage(&game, rival(&game), &recruit, 3_000), 3_000);
    }

    /// Given a club whose board would refuse a recruit's asking wage but not the
    /// youth minimum, he joins on the minimum.
    #[test]
    fn a_recruit_the_board_refuses_at_his_wage_joins_on_the_youth_minimum() {
        // A budget of 10,000 lets the bill reach 11,000: 9,000 + 3,000 is over,
        // 9,000 + the minimum is not.
        let game = world_on_a_budget(10_000, 9_000);
        let recruit = a_recruit_of("rival");
        assert_eq!(
            agreed_wage(&game, rival(&game), &recruit, 3_000),
            YOUTH_MINIMUM_WAGE
        );
    }

    /// Given a club in debt whose budget has no room for what a recruit asks, though 110% of it has
    /// When he joins
    /// Then he joins on the minimum
    #[test]
    fn a_recruit_of_a_club_in_debt_gets_what_he_asks_only_within_its_budget() {
        let mut game = world_on_a_budget(10_000, 7_500);
        let recruit = a_recruit_of("rival");
        assert_eq!(agreed_wage(&game, rival(&game), &recruit, 3_000), 3_000);

        for team in &mut game.teams {
            team.finance = -1;
        }
        assert_eq!(
            agreed_wage(&game, rival(&game), &recruit, 3_000),
            YOUTH_MINIMUM_WAGE
        );
    }

    /// Given a club so far over its wage limit that the board would refuse even the
    /// youth minimum, a recruit joins on the minimum all the same.
    #[test]
    fn a_recruit_joins_on_the_minimum_when_the_board_would_refuse_even_that() {
        let game = world_on_a_budget(1_000, 50_000);
        let recruit = a_recruit_of("rival");
        assert_eq!(
            agreed_wage(&game, rival(&game), &recruit, 3_000),
            YOUTH_MINIMUM_WAGE
        );
    }

    /// Given a recruit registered to the club before the board judges him, his
    /// own wage still counts as new to the bill — the renewal verdict takes a
    /// registered player's wage off first, which would let him pay for himself.
    #[test]
    fn a_recruit_is_judged_as_a_newcomer_whose_wage_is_new_to_the_bill() {
        let game = world_on_a_budget(1_000, 1_000);
        let mut recruit = a_recruit_of("rival");
        recruit.stage_wage(3_000);
        assert_eq!(
            agreed_wage(&game, rival(&game), &recruit, 3_000),
            YOUTH_MINIMUM_WAGE
        );
    }

    /// The wages the rival pays recruits who ask `asking`, in order, when it signs
    /// them into its academy.
    fn wages_agreed_with(game: &mut Game, asking: &[u32]) -> Vec<u32> {
        let end = season_end().checked_add_months(36).unwrap();
        let recruits = asking
            .iter()
            .enumerate()
            .map(|(n, &asking)| Drawn {
                recruit: youngster(&format!("drawn-{n}"), "rival", Position::Forward),
                asking,
                end,
            })
            .collect();
        let rival_index = game
            .teams
            .iter()
            .position(|team| team.id == "rival")
            .unwrap();
        sign_recruits(game, rival_index, recruits, season_end());
        game.players
            .iter()
            .filter(|player| player.id.starts_with("drawn-"))
            .map(Player::wage)
            .collect()
    }

    /// Given a club with room on its bill for one recruit's asking wage and not a
    /// second's, when both sign, then the second joins on the minimum: each is
    /// judged with the season's earlier ones already on the bill.
    #[test]
    fn each_recruit_is_judged_with_the_earlier_ones_on_the_bill() {
        // A budget of 10,000 lets the bill reach 11,000: 5,000 + 4,000 fits, and
        // another 4,000 does not.
        let mut game = world_on_a_budget(10_000, 5_000);
        assert_eq!(
            wages_agreed_with(&mut game, &[4_000, 4_000]),
            vec![4_000, YOUTH_MINIMUM_WAGE]
        );
    }

    /// Given a recruit the board will not pay what he asks, when a later one asks
    /// a wage that still fits, then the later one joins on what he asks: each
    /// recruit gets his own answer.
    #[test]
    fn a_recruit_on_the_minimum_does_not_cost_the_next_one_his_wage() {
        // A budget of 10,000 lets the bill reach 11,000: 9,000 + 3,000 is over;
        // with the first on the minimum, 9,500 + 1,000 fits.
        let mut game = world_on_a_budget(10_000, 9_000);
        assert_eq!(
            wages_agreed_with(&mut game, &[3_000, 1_000]),
            vec![YOUTH_MINIMUM_WAGE, 1_000]
        );
    }

    /// The wages of the recruits `club` takes in when it is far over its wage
    /// limit and its academy is empty.
    fn intake_wages_far_over_the_limit(club: &str) -> Vec<u32> {
        let before = world_on_a_budget(1_000, 50_000);
        let after = intake(&before);
        newcomers(&before, &after, club)
            .into_iter()
            .map(Player::wage)
            .collect()
    }

    /// Given an AI club far over its wage limit, when the season ends, then it
    /// takes its whole planned intake, each on the youth minimum.
    #[test]
    fn an_ai_club_far_over_its_wage_limit_takes_its_whole_intake_on_the_minimum() {
        assert_eq!(
            intake_wages_far_over_the_limit("rival"),
            vec![500; MAX_INTAKE]
        );
    }

    /// Given the player's club far over its wage limit, when the season ends, then
    /// it takes its whole planned intake, each on the youth minimum.
    #[test]
    fn the_players_club_far_over_its_wage_limit_takes_its_whole_intake_on_the_minimum() {
        assert_eq!(
            intake_wages_far_over_the_limit("user"),
            vec![500; MAX_INTAKE]
        );
    }

    /// Given clubs with seniors to spare, far over their wage limit, when each has
    /// taken its intake on the minimum, then the board still refuses a senior: a
    /// raise for one of its own, a free agent and a purchase, all but the raise at
    /// that same minimum. The minimum is for the academy's recruits alone.
    #[test]
    fn the_board_still_refuses_a_senior_at_a_club_that_takes_its_intake() {
        use crate::contract_wage_policy::{
            WagePolicyVerdict, joining_wage_policy_verdict, purchase_wage_policy_verdict,
            wage_policy_verdict,
        };
        const SENIOR_WAGE: u32 = 5_000;
        let mut before = world([0, 0, 0, 0], [0, 0, 0, 0]);
        for club in ["user", "rival"] {
            // Above the squad floor in every group and in all, so its waiver is
            // not what answers.
            for mut senior in academy(club, [3, 6, 6, 3]) {
                senior.squad_role = SquadRole::Senior;
                senior.stage_wage(SENIOR_WAGE);
                before.players.push(senior);
            }
        }
        for team in &mut before.teams {
            team.wage_budget = 1_000;
        }
        let after = intake(&before);

        let mut stranger = youngster("stranger", "elsewhere", Position::Midfielder);
        stranger.squad_role = SquadRole::Senior;
        let mut free_agent = stranger.clone();
        free_agent.team_id = None;
        for team in &after.teams {
            assert_eq!(newcomers(&before, &after, &team.id).len(), MAX_INTAKE);
            let own = after
                .players
                .iter()
                .find(|player| {
                    player.team_id.as_deref() == Some(team.id.as_str())
                        && player.squad_role == SquadRole::Senior
                })
                .unwrap();
            for (deal, verdict) in [
                (
                    "a raise",
                    wage_policy_verdict(&after, team, own, SENIOR_WAGE + 1),
                ),
                (
                    "a free agent",
                    wage_policy_verdict(&after, team, &free_agent, YOUTH_MINIMUM_WAGE),
                ),
                (
                    "a newcomer",
                    joining_wage_policy_verdict(&after, team, &free_agent, YOUTH_MINIMUM_WAGE),
                ),
                (
                    "a purchase",
                    purchase_wage_policy_verdict(&after, team, &stranger, YOUTH_MINIMUM_WAGE),
                ),
            ] {
                assert_eq!(
                    verdict,
                    WagePolicyVerdict::OverPolicy,
                    "{deal} at {}",
                    team.id
                );
            }
        }
    }

    /// Given clubs far over their wage limit, when they take their intake, then no
    /// money is found for them: the wages go on the bill and nothing else moves.
    #[test]
    fn an_intake_over_the_wage_limit_moves_no_money() {
        let before = world_on_a_budget(1_000, 50_000);
        let after = intake(&before);
        for (old, new) in before.teams.iter().zip(&after.teams) {
            assert_eq!(old.finance, new.finance, "{} was given money", old.id);
            assert_eq!(
                old.wage_budget, new.wage_budget,
                "{} was given a bigger wage budget",
                old.id
            );
        }
    }

    fn intake_message(game: &Game) -> &InboxMessage {
        let told: Vec<&InboxMessage> = game
            .messages
            .iter()
            .filter(|message| message.subject_key.as_deref() == Some("be.msg.youthIntake.subject"))
            .collect();
        assert_eq!(told.len(), 1, "one intake message for the player's club");
        told[0]
    }

    /// Given the player's club far over its wage limit, when it takes its intake on
    /// the minimum, then the message names everyone who joined and says nothing of
    /// a refusal: there was none.
    #[test]
    fn the_player_is_told_of_a_whole_intake_when_the_club_is_over_its_wage_limit() {
        let before = world_on_a_budget(1_000, 50_000);
        let after = intake(&before);
        let message = intake_message(&after);
        assert_eq!(message.body_key.as_deref(), Some("be.msg.youthIntake.body"));
        let joined = newcomers(&before, &after, "user");
        assert_eq!(joined.len(), MAX_INTAKE);
        for recruit in joined {
            assert!(
                message.i18n_params["players"].contains(recruit.full_name.as_str()),
                "{} joined but was not named",
                recruit.full_name
            );
        }
    }

    /// Given a season end in the last year the calendar has, so no contract can end
    /// after it, when the clubs take their intake, then nobody joins without a
    /// contract, and the player is not sent a message that names nobody.
    #[test]
    fn no_one_joins_when_no_contract_end_can_be_worked_out() {
        let before = world([0, 0, 0, 0], [0, 0, 0, 0]);
        let mut after = before.clone();
        apply_youth_intake(&mut after, Day::MAX, SEASON);
        assert_eq!(after.players.len(), before.players.len());
        assert_eq!(after.messages.len(), before.messages.len());
    }

    // -- the player's club -----------------------------------------------------

    #[test]
    fn the_player_is_told_who_joined_the_academy() {
        let before = world([0, 0, 0, 0], [0, 0, 0, 0]);
        let after = intake(&before);
        let joined: Vec<String> = newcomers(&before, &after, "user")
            .into_iter()
            .map(|recruit| recruit.full_name.clone())
            .collect();
        let told: Vec<&InboxMessage> = after
            .messages
            .iter()
            .filter(|message| message.subject_key.as_deref() == Some("be.msg.youthIntake.subject"))
            .collect();
        assert_eq!(told.len(), 1, "one message, for the player's club only");
        assert_eq!(told[0].body_key.as_deref(), Some("be.msg.youthIntake.body"));
        let named = told[0]
            .i18n_params
            .get("players")
            .expect("the message names them");
        for name in &joined {
            assert!(
                named.contains(name.as_str()),
                "{name} joined but was not named"
            );
        }
    }

    #[test]
    fn the_players_club_takes_the_same_intake_as_an_ai_club() {
        let before = world([0, 2, 1, 2], [0, 2, 1, 2]);
        let after = intake(&before);
        let groups = |club: &str| {
            let mut groups: Vec<Position> = newcomers(&before, &after, club)
                .into_iter()
                .map(|recruit| recruit.position.to_group_position())
                .collect();
            groups.sort_by_key(group_index);
            groups
        };
        assert!(!groups("user").is_empty());
        assert_eq!(groups("user"), groups("rival"));
    }
}
