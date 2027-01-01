//! Who leaves the game because no club wants him: a youngster who outgrows the academy, and a free
//! agent nobody signs for seasons. Both leave when the world turns a year older, and neither rule
//! touches a player who is A tier or can be, or one a package author made.

use std::cmp::Reverse;
use std::collections::HashMap;

use domain::age::age_on_or_unknown;
use domain::date::Day;
use domain::player::{LoanOfferStatus, Player, PlayerMovementKind, SquadRole};

use crate::aging::{players_at_a_world_cup, retire_players};
use crate::end_of_season::RunAt;
use crate::game::Game;
use crate::player_tier::{B_TIER_MIN_RATING, is_a_tier};
use crate::roster::YOUTH_ACADEMY_MAX_AGE;
use crate::transfers::has_pending_transfer_registration;
use crate::without_a_club::days_without_a_club;
use crate::world_cup::{TOPPED_UP_POOL, nation_of};

/// How long a free agent looks for a club, in days: a little short of two years, so that one released
/// in June has had two whole seasons when the second season end comes, in May. It is asked once a
/// year, when the world turns a year older, whatever day that is after a manager has moved abroad.
const TWO_SEASONS: i64 = 600;
/// The same for a B-tier player, who has three.
const THREE_SEASONS: i64 = 965;
/// How many free agents the market keeps for each club before anyone retires for waiting too long.
/// Around the fourteenth season more players retire of age than the academies bring in, and without
/// this the early retirements drain what is left: a world of 16 clubs came down to two or three free
/// agents (#1883).
pub(crate) const FREE_AGENTS_KEPT_PER_CLUB: usize = 4;

/// The part of the yearly work that comes before the clubs plan their squads: free agents who have
/// waited too long retire, and the youngsters who need nobody to pick them become seniors. Whoever
/// the review of his age retires has gone before this, so it only ever takes one who would stay.
pub(crate) fn before_the_clubs_plan(game: &mut Game, date: Day, season: u32, at: RunAt) {
    let retiring = done_waiting(game, date);
    if !retiring.is_empty() {
        retire_players(game, &retiring, date, season, at);
    }
    for player in &mut game.players {
        if has_outgrown_the_academy(player, date) && moves_up_by_himself(player) {
            player.squad_role = SquadRole::Senior;
        }
    }
}

/// The part that comes after: the youngsters who have outgrown the academy, and whom no club
/// promoted when it planned, leave the game, unless a move keeps them ([`a_move_keeps_him`]). The
/// user's go only once a letter has said so, and another one says who went.
pub(crate) fn after_the_clubs_planned(game: &mut Game, date: Day, season: u32, at: RunAt) {
    let leaving = picked_by_nobody(game, date);
    if leaving.is_empty() {
        return;
    }
    let the_users: Vec<String> = leaving
        .iter()
        .map(|&index| &game.players[index])
        .filter(|player| is_the_users(game, player))
        .map(|player| player.full_name.clone())
        .collect();
    retire_players(game, &leaving, date, season, at);
    crate::last_academy_season::tell_who_left(game, &the_users, date, season);
}

/// Whether the user's club holds `player`'s contract, wherever he plays.
fn is_the_users(game: &Game, player: &Player) -> bool {
    player.team_id.is_some() && player.contract_club_id() == game.manager.team_id.as_deref()
}

/// Where the youngsters no club picked before they outgrew the academy stand in `game.players`, of
/// those their nations can spare. The oldest go first: the order must not turn on who is the more
/// promising, which a manager could read from who stayed.
fn picked_by_nobody(game: &Game, today: Day) -> Vec<usize> {
    let at_a_world_cup = players_at_a_world_cup(game);
    let mut unpicked: Vec<(&str, &str, usize)> = game
        .players
        .iter()
        .enumerate()
        .filter(|(_, player)| has_outgrown_the_academy(player, today))
        .filter(|(_, player)| !moves_up_by_himself(player))
        .filter(|(_, player)| !a_move_keeps_him(game, player, today))
        .filter(|(_, player)| {
            !is_the_users(game, player) || crate::last_academy_season::was_announced(game, player)
        })
        .filter(|(_, player)| !at_a_world_cup.contains(&player.id))
        .map(|(index, player)| (player.date_of_birth.as_str(), player.id.as_str(), index))
        .collect();
    unpicked.sort_unstable();
    spared_by_their_nations(game, unpicked.into_iter().map(|(_, _, index)| index))
}

/// Where the free agents who have waited too long stand in `game.players`, of those their nations and
/// the market can spare. The longest waiting go first.
fn done_waiting(game: &Game, today: Day) -> Vec<usize> {
    let at_a_world_cup = players_at_a_world_cup(game);
    let mut waited: Vec<(Reverse<i64>, &str, usize)> = game
        .players
        .iter()
        .enumerate()
        .filter(|(_, player)| player.team_id.is_none() && !player.retired)
        .filter(|(_, player)| !player.protected_from_leaving && !is_a_tier(player))
        .filter(|(_, player)| !at_a_world_cup.contains(&player.id))
        .map(|(index, player)| (days_without_a_club(player, today), player, index))
        .filter(|(days, player, _)| *days >= days_he_looks_for_a_club(player))
        .map(|(days, player, index)| (Reverse(days), player.id.as_str(), index))
        .collect();
    waited.sort_unstable();
    let mut going = spared_by_their_nations(game, waited.into_iter().map(|(_, _, index)| index));
    going.truncate(free_agents_to_spare(game));
    going
}

/// How many free agents there are beyond those the market keeps for its clubs.
fn free_agents_to_spare(game: &Game) -> usize {
    let free = game
        .players
        .iter()
        .filter(|player| player.team_id.is_none() && !player.retired)
        .count();
    free.saturating_sub(FREE_AGENTS_KEPT_PER_CLUB * game.teams.len())
}

/// Those of `going`, asked in that order, who can leave the game early: nobody does who would leave
/// his nation with fewer players than a World Cup squad is topped up to, for the game would only make
/// a new one in his place. Whoever stays is asked again when the next year turns.
fn spared_by_their_nations(game: &Game, going: impl Iterator<Item = usize>) -> Vec<usize> {
    let mut left_in: HashMap<&str, usize> = HashMap::new();
    for player in game.players.iter().filter(|player| !player.retired) {
        *left_in.entry(nation_of(player)).or_default() += 1;
    }
    going
        .filter(|&index| {
            let left = left_in.entry(nation_of(&game.players[index])).or_default();
            let can_spare_him = *left > TOPPED_UP_POOL;
            if can_spare_him {
                *left -= 1;
            }
            can_spare_him
        })
        .collect()
}

fn days_he_looks_for_a_club(player: &Player) -> i64 {
    if player.ovr >= B_TIER_MIN_RATING {
        THREE_SEASONS
    } else {
        TWO_SEASONS
    }
}

/// The day the current academy season ends: the next time the world turns a year older.
pub(crate) fn academy_season_ends_on(game: &Game) -> Day {
    let today = game.clock.today();
    let turned_today = game.last_season_rollover_on.as_deref() == Some(today.to_iso().as_str());
    match crate::end_of_season::expected_yearly_run(game) {
        Some(expected) if expected > today => expected,
        // The season's last match is behind us: the season end is due any day, or it is today and
        // what the clubs plan now is the season after it.
        _ if turned_today => today.checked_add_months(12).unwrap_or(today),
        _ => today,
    }
}

/// Whether `player` is in an academy and, on `date`, has the age it keeps nobody past.
pub(crate) fn has_outgrown_the_academy(player: &Player, date: Day) -> bool {
    player.squad_role == SquadRole::Youth
        && !player.retired
        && age_on_or_unknown(date, &player.date_of_birth) >= YOUTH_ACADEMY_MAX_AGE
}

/// Whether a youngster who outgrows the academy becomes a senior though his club never promoted him:
/// he is A tier or can be, another club paid for him, or he may never leave the game.
pub(crate) fn moves_up_by_himself(player: &Player) -> bool {
    player.protected_from_leaving || is_a_tier(player) || was_bought(player)
}

/// Whether a move keeps `player` in the game for another year, should the world turn a year older on
/// `day`.
///
/// A sale agreed does: a club has picked him, and the deal only waits for the window. So does a loan
/// into or out of the user's club, begun or agreed, that has not ended by then: a manager can not
/// promote a player who is away, and has one he borrowed until the day he was promised. Lent by one
/// computer club to another, a youngster has nobody waiting for him, and leaves all the same.
pub(crate) fn a_move_keeps_him(game: &Game, player: &Player, day: Day) -> bool {
    has_pending_transfer_registration(player)
        || game
            .manager
            .team_id
            .as_deref()
            .is_some_and(|club| is_on_loan_through(player, club, day))
}

/// Whether `club` has lent or borrowed `player`, or agreed to, until `day` or longer. A loan that
/// ends on `day` counts, for the year can turn before he is sent back.
fn is_on_loan_through(player: &Player, club: &str, day: Day) -> bool {
    let lasts = |end_date: &str| Day::parse_lenient(end_date).is_none_or(|end| end >= day);
    let on_loan = player.active_loan.as_ref().is_some_and(|loan| {
        (loan.parent_team_id == club || loan.loan_team_id == club) && lasts(&loan.end_date)
    });
    on_loan
        || player.loan_offers.iter().any(|offer| {
            offer.status == LoanOfferStatus::PendingRegistration
                && offer.involves(club)
                && lasts(&offer.end_date)
        })
}

fn was_bought(player: &Player) -> bool {
    player.movement_history.iter().any(|entry| {
        matches!(
            entry.kind,
            PlayerMovementKind::PermanentTransfer | PlayerMovementKind::LoanToBuy
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::end_of_season::run_the_worlds_year;
    use crate::squad_planning::test_fixtures::{
        self, academy, add_club_of_reputation, agree_a_loan, agree_a_sale, fill_the_market, found,
        free_agent, lend, player, waiting_for,
    };
    use domain::player::{CareerEntry, PlayerMovementEntry, Position, TransferOfferStatus};

    const SEASON: u32 = 2026;

    /// The fixtures' two clubs, with all the free agents the market keeps for them.
    fn world() -> Game {
        let mut game = test_fixtures::world();
        fill_the_market(&mut game);
        game
    }

    /// The world's yearly work, today.
    fn a_year_turns(game: &mut Game) {
        let today = game.clock.today();
        run_the_worlds_year(game, today, SEASON, RunAt::SeasonEnd);
    }

    fn is_in_the_game(game: &Game, id: &str) -> bool {
        game.players.iter().any(|player| player.id == id)
    }

    /// A midfielder of 21 in the academy of "ai", who has no gap for him.
    fn of_21(ratings: (u8, u8)) -> Player {
        academy("youngster", "ai", Position::Midfielder, ratings, 21)
    }

    fn after_a_year(youngster: Player) -> Game {
        let mut game = world();
        game.players.push(youngster);
        a_year_turns(&mut game);
        game
    }

    // -- the academy ---------------------------------------------------------

    /// Given academy players of 21 rated 64 with a potential of 78, one at a computer club and one at
    ///       the user's
    /// When the youngsters who need nobody to pick them move up
    /// Then each is a senior at his club
    #[test]
    fn a_youngster_of_21_with_a_tier_potential_moves_up() {
        let mut game = world();
        for club in ["ai", "user"] {
            let id = format!("{club}_youngster");
            let talent = academy(&id, club, Position::Midfielder, (64, 78), 21);
            game.players.push(talent);
        }
        let today = game.clock.today();

        before_the_clubs_plan(&mut game, today, SEASON, RunAt::SeasonEnd);
        after_the_clubs_planned(&mut game, today, SEASON, RunAt::SeasonEnd);

        for club in ["ai", "user"] {
            let talent = found(&game, &format!("{club}_youngster"));
            assert_eq!(talent.squad_role, SquadRole::Senior, "{club}");
            assert_eq!(talent.team_id.as_deref(), Some(club));
        }
    }

    /// Given academy players of 21 rated and promising 76, and 77
    /// When it is asked who moves up by himself
    /// Then only the A tier does, whether by rating or by potential
    #[test]
    fn the_a_tier_begins_at_77() {
        assert_eq!(
            [(76, 76), (70, 77), (77, 77)].map(|ratings| moves_up_by_himself(&of_21(ratings))),
            [false, true, true]
        );
    }

    /// Given an academy player of 21 rated 66 with a potential of 72 whom his club has no place for
    /// When a year turns
    /// Then he is in no club, academy or free-agent list: he is among those who have retired
    #[test]
    fn a_youngster_of_21_nobody_picked_leaves_the_game() {
        let game = after_a_year(of_21((66, 72)));

        assert!(!is_in_the_game(&game, "youngster"));
        assert!(game.retired_players.iter().any(|p| p.id == "youngster"));
    }

    /// Given the same youngster out of a club, released from an academy
    /// When a year turns
    /// Then he leaves the game too
    #[test]
    fn a_youngster_of_21_without_a_club_leaves_the_game() {
        let mut released = of_21((66, 72));
        released.team_id = None;
        released.stage_contract_end(None);

        assert!(!is_in_the_game(&after_a_year(released), "youngster"));
    }

    /// Given the same youngster, once bought by another club, once bought out of a loan, and once
    ///       only lent
    /// When a year turns
    /// Then the two a club paid for are seniors, and the one it borrowed leaves the game
    #[test]
    fn a_youngster_another_club_bought_moves_up() {
        let after = |kind: PlayerMovementKind| {
            let mut youngster = of_21((66, 72));
            youngster
                .record_movement(PlayerMovementEntry::new("2025-07-01".to_string(), kind))
                .expect("a move with no contract block is always recorded");
            let game = after_a_year(youngster);
            is_in_the_game(&game, "youngster").then(|| found(&game, "youngster").squad_role)
        };

        assert_eq!(
            after(PlayerMovementKind::PermanentTransfer),
            Some(SquadRole::Senior)
        );
        assert_eq!(
            after(PlayerMovementKind::LoanToBuy),
            Some(SquadRole::Senior)
        );
        assert_eq!(after(PlayerMovementKind::LoanStart), None);
    }

    /// Given the same youngster, whom the user has agreed to buy when the window opens
    /// When a year turns
    /// Then he is still in the academy he comes from, and the deal still stands
    #[test]
    fn a_youngster_the_user_has_agreed_to_buy_stays_for_the_deal() {
        let mut youngster = of_21((66, 72));
        agree_a_sale(&mut youngster, "user");

        let game = after_a_year(youngster);

        let bought = found(&game, "youngster");
        assert_eq!(bought.team_id.as_deref(), Some("ai"));
        assert_eq!(bought.squad_role, SquadRole::Youth);
        assert_eq!(
            bought.transfer_offers[0].status,
            TransferOfferStatus::PendingRegistration
        );
    }

    /// The day a loan ends that outlasts the year's turn on 3 August 2026.
    fn next_june() -> Day {
        Day::from_ymd(2027, 6, 30).unwrap()
    }

    /// Given the same youngster of a computer club, on loan at the user's
    /// When a year turns
    /// Then he is still there, and still belongs to the academy he comes from
    #[test]
    fn a_youngster_the_user_has_borrowed_stays_another_year() {
        let mut borrowed = of_21((66, 72));
        lend(&mut borrowed, "user", next_june());

        let game = after_a_year(borrowed);

        let borrowed = found(&game, "youngster");
        assert_eq!(borrowed.team_id.as_deref(), Some("user"));
        assert_eq!(borrowed.contract_club_id(), Some("ai"));
        assert_eq!(borrowed.squad_role, SquadRole::Youth);
    }

    /// Given the same youngster, whom the user has agreed to borrow when the window opens
    /// When a year turns
    /// Then he is still in the academy: the loan waits for him
    #[test]
    fn a_youngster_the_user_has_agreed_to_borrow_stays_for_the_loan() {
        let mut youngster = of_21((66, 72));
        agree_a_loan(&mut youngster, "user", next_june());

        let game = after_a_year(youngster);

        assert_eq!(found(&game, "youngster").squad_role, SquadRole::Youth);
    }

    /// Given the same youngster, on loan at another computer club, or due to go there
    /// When a year turns
    /// Then he leaves the game
    #[test]
    fn a_youngster_one_computer_club_lent_another_still_leaves() {
        for send in [lend, agree_a_loan] {
            let mut game = world();
            add_club_of_reputation(&mut game, "big", 900);
            let mut lent = of_21((66, 72));
            send(&mut lent, "big", next_june());
            game.players.push(lent);

            a_year_turns(&mut game);

            assert!(!is_in_the_game(&game, "youngster"));
        }
    }

    /// Given a club with a gap in goal, and its keeper of 21 rated 66 with a potential of 72
    /// When a year turns
    /// Then he is promoted and stays
    #[test]
    fn his_club_can_still_promote_him_the_same_day() {
        let mut game = world();
        game.players.retain(|p| p.id != "ai_Goalkeeper2");
        let keeper = academy("youngster", "ai", Position::Goalkeeper, (66, 72), 21);
        game.players.push(keeper);

        a_year_turns(&mut game);

        let keeper = found(&game, "youngster");
        assert_eq!(keeper.squad_role, SquadRole::Senior);
        assert_eq!(keeper.team_id.as_deref(), Some("ai"));
    }

    /// Given an academy player who turns 21 the day after, and one who turns 21 that day
    /// When a year turns
    /// Then the first stays in the academy and the second leaves the game
    #[test]
    fn a_youngster_of_20_stays_in_the_academy() {
        let mut younger = of_21((66, 72));
        younger.date_of_birth = "2005-08-04".to_string();
        let mut older = of_21((66, 72));
        older.date_of_birth = "2005-08-03".to_string();

        let game = after_a_year(younger);
        assert_eq!(found(&game, "youngster").squad_role, SquadRole::Youth);
        assert!(!is_in_the_game(&after_a_year(older), "youngster"));
    }

    // -- the free agents -----------------------------------------------------

    /// Whether a free agent rated `ovr`, `days` without a club, is still there after a year turns.
    fn stays_after_waiting(ovr: u8, potential: u8, days: i64) -> bool {
        let mut agent = free_agent("agent", Position::Midfielder, ovr);
        agent.potential = potential;
        is_in_the_game(&after_a_year(waiting_for(days, agent)), "agent")
    }

    /// Given a free agent of 66, without a club for 599 days, and for 600
    /// When a year turns
    /// Then the first stays and the second has retired
    #[test]
    fn a_free_agent_under_70_retires_after_two_seasons() {
        assert!(stays_after_waiting(66, 66, 599));
        assert!(!stays_after_waiting(66, 66, 600));
    }

    /// Given a free agent of 72, without a club for 964 days, and for 965
    /// When a year turns
    /// Then the first stays and the second has retired
    #[test]
    fn a_free_agent_of_70_to_76_has_three_seasons() {
        assert!(stays_after_waiting(72, 72, 964));
        assert!(!stays_after_waiting(72, 72, 965));
    }

    /// Given free agents rated 69 and 70
    /// When it is asked how long each looks for a club
    /// Then the B-tier one has a season more
    #[test]
    fn the_third_season_begins_at_70() {
        assert_eq!(
            [69, 70].map(|ovr| {
                days_he_looks_for_a_club(&free_agent("agent", Position::Midfielder, ovr))
            }),
            [600, 965]
        );
    }

    /// Given a free agent of 60 with a potential of 77, without a club for 2,000 days
    /// When a year turns
    /// Then he stays
    #[test]
    fn an_a_tier_free_agent_never_retires_for_waiting() {
        assert!(stays_after_waiting(60, 77, 2_000));
    }

    /// Given two clubs and nine free agents who have all waited long enough
    /// When a year turns
    /// Then only the one who waited longest retires: the market keeps four for each club
    #[test]
    fn the_market_keeps_four_free_agents_for_each_club() {
        let mut game = test_fixtures::world();
        for n in 0..9 {
            let agent = free_agent(&format!("agent{n}"), Position::Midfielder, 66);
            game.players.push(waiting_for(700 + n, agent));
        }

        a_year_turns(&mut game);

        let free = game.players.iter().filter(|p| p.team_id.is_none());
        assert_eq!(free.count(), 8);
        assert!(!is_in_the_game(&game, "agent8"));
    }

    /// Given a nation of 19 players, two of them free agents who have waited long enough
    /// When a year turns
    /// Then only the one who waited longest retires, though the other comes first in the list
    #[test]
    fn a_nation_keeps_18_players() {
        let mut game = world();
        for player in game.players.iter_mut().take(17) {
            player.football_nation = "SMR".to_string();
        }
        for (id, days) in [("a_shorter", 700), ("b_longest", 900)] {
            let mut agent = free_agent(id, Position::Midfielder, 60);
            agent.football_nation = "SMR".to_string();
            game.players.push(waiting_for(days, agent));
        }

        a_year_turns(&mut game);

        assert!(is_in_the_game(&game, "a_shorter"));
        assert!(!is_in_the_game(&game, "b_longest"));
        let left = game
            .players
            .iter()
            .filter(|p| nation_of(p) == "SMR")
            .count();
        assert_eq!(left, 18);
    }

    /// Given a nation of 19 players, two of them academy players of 21 nobody picked, the younger
    ///       rated higher and first in the list, and a year later two players more
    /// When the year turns, and turns again
    /// Then only the older leaves at first, and the younger, who stayed in the academy, a year later
    #[test]
    fn a_nation_keeps_18_players_of_its_youngsters_too() {
        let mut game = world();
        for player in game.players.iter_mut().take(17) {
            player.football_nation = "SMR".to_string();
        }
        for (id, ratings, born) in [
            ("a_younger", (68, 74), "2005-06-01"),
            ("b_older", (60, 62), "2005-02-01"),
        ] {
            let mut youngster = of_21(ratings);
            youngster.id = id.to_string();
            youngster.date_of_birth = born.to_string();
            youngster.football_nation = "SMR".to_string();
            game.players.push(youngster);
        }
        let today = game.clock.today();

        after_the_clubs_planned(&mut game, today, SEASON, RunAt::SeasonEnd);
        assert!(!is_in_the_game(&game, "b_older"));
        assert_eq!(found(&game, "a_younger").squad_role, SquadRole::Youth);
        let of_the_nation = game.players.iter().filter(|p| nation_of(p) == "SMR");
        assert_eq!(of_the_nation.count(), 18);

        for player in game.players.iter_mut().skip(17).take(2) {
            player.football_nation = "SMR".to_string();
        }
        game.clock.advance_days(365);
        let today = game.clock.today();
        after_the_clubs_planned(&mut game, today, SEASON + 1, RunAt::SeasonEnd);
        assert!(!is_in_the_game(&game, "a_younger"));
    }

    /// Given a nation of 19 players, one of them a free agent who has waited long enough and one an
    ///       academy player of 21 nobody picked
    /// When a year turns
    /// Then the free agent retires and the youngster stays: both are counted against the same 18
    #[test]
    fn a_nation_counts_its_free_agents_and_youngsters_together() {
        let mut game = world();
        for player in game.players.iter_mut().take(17) {
            player.football_nation = "SMR".to_string();
        }
        let agent = free_agent("agent", Position::Midfielder, 66);
        for mut leaver in [waiting_for(700, agent), of_21((66, 72))] {
            leaver.football_nation = "SMR".to_string();
            game.players.push(leaver);
        }

        a_year_turns(&mut game);

        assert!(!is_in_the_game(&game, "agent"));
        assert_eq!(found(&game, "youngster").squad_role, SquadRole::Youth);
    }

    /// Given a free agent of 66, 165 days without a club when a year turns
    /// When the next one turns 335 days later, as it can for a manager who moves to another country
    /// Then he stays: 500 days are not two seasons, however many years have turned
    #[test]
    fn a_move_between_countries_costs_nobody_a_season() {
        let mut game = world();
        let agent = free_agent("agent", Position::Midfielder, 66);
        game.players.push(waiting_for(165, agent));

        a_year_turns(&mut game);
        game.clock.advance_days(335);
        let today = game.clock.today();
        run_the_worlds_year(&mut game, today, SEASON + 1, RunAt::MidSeason);

        assert_eq!(days_without_a_club(found(&game, "agent"), today), 500);
    }

    // -- both ----------------------------------------------------------------

    /// Given a marked free agent of 66 after 2,000 days, and a marked youngster of 21 with a potential
    ///       of 70
    /// When a year turns
    /// Then the first is still free and the second is a senior
    #[test]
    fn a_package_player_never_leaves_for_waiting_or_at_21() {
        let mut game = world();
        let agent = free_agent("agent", Position::Midfielder, 66);
        game.players.push(waiting_for(2_000, agent));
        game.players.push(of_21((60, 70)));
        for id in ["agent", "youngster"] {
            let authored = game.players.iter_mut().find(|p| p.id == id).unwrap();
            authored.protected_from_leaving = true;
        }

        a_year_turns(&mut game);

        assert_eq!(found(&game, "agent").team_id, None);
        assert_eq!(found(&game, "youngster").squad_role, SquadRole::Senior);
    }

    /// Given a marked player of 38
    /// When a year turns
    /// Then he retires: the mark is no protection from age
    #[test]
    fn a_package_player_still_retires_of_age() {
        let mut veteran = player("veteran", "ai", Position::Midfielder, 70, 38, 1_000);
        veteran.protected_from_leaving = true;

        assert!(!is_in_the_game(&after_a_year(veteran), "veteran"));
    }

    /// Has a youngster of 21 and a free agent of 66 who would both leave picked for a World Cup that is
    /// still to be played, turns the year, and checks that both are still there.
    fn assert_a_world_cup_squad_stays(at: RunAt) {
        let mut game = world();
        let agent = free_agent("agent", Position::Midfielder, 66);
        game.players.push(waiting_for(700, agent));
        game.players.push(of_21((66, 72)));
        let today = game.clock.today();
        crate::test_support::pick_for_a_world_cup(
            &mut game,
            &["agent", "youngster"],
            today.add_days(30),
        );

        before_the_clubs_plan(&mut game, today, SEASON, at);
        after_the_clubs_planned(&mut game, today, SEASON, at);

        assert!(is_in_the_game(&game, "agent"));
        assert_eq!(found(&game, "youngster").squad_role, SquadRole::Youth);
    }

    /// Given a youngster of 21 and a free agent of 66 who would both leave, picked for a World Cup
    ///       that is still to be played
    /// When a year turns in the middle of the season
    /// Then both stay until the next one
    #[test]
    fn nobody_leaves_a_world_cup_squad() {
        assert_a_world_cup_squad_stays(RunAt::MidSeason);
    }

    /// Given the same two, picked for a World Cup another country's season end put on the calendar
    /// When a season end turns the year before the finals
    /// Then both stay until the next one
    #[test]
    fn nobody_leaves_a_world_cup_squad_at_a_season_end() {
        assert_a_world_cup_squad_stays(RunAt::SeasonEnd);
    }

    /// Given twenty free agents of 34 rated 66, all 700 days without a club, of whom the review of
    ///       their age retires some and leaves others
    /// When a year turns
    /// Then all twenty have retired, each once: who stays after that review has still waited too long
    #[test]
    fn a_veteran_who_has_waited_too_long_retires_whatever_the_review_of_his_age_says() {
        let mut game = world();
        for n in 0..20 {
            let mut agent = free_agent(&format!("veteran{n}"), Position::Midfielder, 66);
            agent.date_of_birth = "1992-01-01".to_string();
            game.players.push(waiting_for(700, agent));
        }

        a_year_turns(&mut game);

        for n in 0..20 {
            let id = format!("veteran{n}");
            assert!(!is_in_the_game(&game, &id), "{id}");
            let retired = game.retired_players.iter().filter(|p| p.id == id);
            assert_eq!(retired.count(), 1, "{id}");
        }
    }

    /// Given a nation of 18 players, two of them free agents who have waited 900 days, one of 27 and
    ///       one of 38
    /// When a year turns
    /// Then only the one of 38 has retired: his nation keeps nobody from retiring of age
    #[test]
    fn a_nation_of_18_keeps_a_free_agent_but_not_past_his_age() {
        let mut game = world();
        for player in game.players.iter_mut().take(16) {
            player.football_nation = "SMR".to_string();
        }
        for (id, born) in [("younger", "1999-01-01"), ("old", "1988-01-01")] {
            let mut agent = free_agent(id, Position::Midfielder, 66);
            agent.football_nation = "SMR".to_string();
            agent.date_of_birth = born.to_string();
            game.players.push(waiting_for(900, agent));
        }

        a_year_turns(&mut game);

        assert!(is_in_the_game(&game, "younger"));
        assert!(!is_in_the_game(&game, "old"));
    }

    /// Given a youngster of 21 and a free agent of 27 who leave the game, each with matches behind him
    /// When the day's retirees are offered as managers and scouts
    /// Then only the older one is
    #[test]
    fn a_youngster_let_go_becomes_neither_manager_nor_scout() {
        let mut game = world();
        let agent = free_agent("agent", Position::Midfielder, 66);
        for mut leaver in [waiting_for(700, agent), of_21((66, 72))] {
            leaver.career.push(CareerEntry {
                season: 2024,
                appearances: 10,
                ..Default::default()
            });
            game.players.push(leaver);
        }
        a_year_turns(&mut game);

        crate::end_of_season::offer_the_days_retirees(&mut game);

        let became = |id: &str| {
            [
                game.managers
                    .iter()
                    .any(|m| m.id == format!("mgr_retired_{id}")),
                game.staff
                    .iter()
                    .any(|s| s.id == format!("staff_retired_scout_{id}")),
            ]
        };
        assert_eq!(became("agent"), [true, true]);
        assert_eq!(became("youngster"), [false, false]);
    }

    /// Given a career whose year is expected to turn on 3 August 2027
    /// When it is asked when the academy season ends, before that day, after it with the season end
    ///      still to come, and on the day itself once the year has turned
    /// Then it is that day, then today, and then a year on
    #[test]
    fn the_academy_season_ends_when_the_year_turns() {
        let day = |year| Day::from_ymd(year, 8, 3).unwrap();
        let mut game = world();
        assert_eq!(academy_season_ends_on(&game), day(2027));

        game.clock.advance_days(400);
        let today = game.clock.today();
        assert_eq!(academy_season_ends_on(&game), today);

        game.last_season_rollover_on = Some(today.to_iso());
        assert_eq!(
            Some(academy_season_ends_on(&game)),
            today.checked_add_months(12)
        );
    }
}
