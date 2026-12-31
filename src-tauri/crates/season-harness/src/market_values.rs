//! What players are valued at and what clubs pay for them, season by season (#1539).
//!
//! Measurement only: nothing here judges the numbers. A deal is read from the player's own ledger
//! on the day it was made, because his worth has to be the one he had that day. The money the clubs
//! paid and received is in [`crate::economy`], which reads it from the cash journal.

use std::collections::HashSet;

use chrono::NaiveDate;
use domain::age::age_on_or_unknown;
use domain::player::{AuthoredValue, Player, PlayerMovementKind};
use ofm_core::contracts::{remember_authored_values, worth_on};
use ofm_core::end_of_season::EndOfSeasonSummary;
use ofm_core::game::Game;
use ofm_core::player_tier::{PlayerTier, player_tier};

use crate::driver::SeasonObserver;

/// How many clubs count as the richest.
const RICHEST: usize = 10;

/// The fees over worth a seller's own rules allow: he takes no less than 0.55 of a player's value and
/// asks for no more than 1.6.
pub const ORDINARY_FEE: std::ops::RangeInclusive<f64> = 0.55..=1.6;

/// From this age a player's worth is the lowest the formula gives for his rating.
pub const VETERAN_AGE: i32 = 33;

/// One player bought, a loan's purchase included.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Deal {
    pub fee: u64,
    /// What his rating and age made him worth on the day.
    pub worth: u64,
    pub age: i32,
    /// The borrower used the buy option of a loan. A harness run begins no loans, so a run has none.
    pub from_loan: bool,
    /// He was in the world the career opened with, so in the `authored` world an author priced him.
    pub opening_player: bool,
}

impl Deal {
    pub fn fee_to_worth(&self) -> f64 {
        self.fee as f64 / self.worth.max(1) as f64
    }
}

/// One season's deals, and the values after its rollover.
#[derive(Debug, Clone, PartialEq)]
pub struct ValueSeason {
    pub deals: Vec<Deal>,
    /// Players whose stored value is not what the formula gives for their rating and age.
    pub off_formula: usize,
    /// How many of the players the career opened with are still playing.
    pub opening_players: usize,
    /// Their stored values' average.
    pub opening_players_mean_value: f64,
    /// The share of the world's S and A players who play for its ten richest clubs.
    pub top_players_at_the_richest: f64,
}

impl ValueSeason {
    /// The fee over the worth of each deal that had a fee, in ascending order.
    pub fn fee_ratios(&self) -> Vec<f64> {
        fee_ratios(&self.deals)
    }

    /// [`Self::fee_ratios`], for the players the career opened with alone.
    pub fn opening_players_fee_ratios(&self) -> Vec<f64> {
        fee_ratios(self.deals.iter().filter(|deal| deal.opening_player))
    }

    pub fn veterans_bought(&self) -> usize {
        self.deals
            .iter()
            .filter(|deal| deal.age >= VETERAN_AGE)
            .count()
    }

    pub fn loan_options_used(&self) -> usize {
        self.deals.iter().filter(|deal| deal.from_loan).count()
    }
}

fn fee_ratios<'a>(deals: impl IntoIterator<Item = &'a Deal>) -> Vec<f64> {
    let mut ratios: Vec<f64> = deals
        .into_iter()
        .filter(|deal| deal.fee > 0)
        .map(Deal::fee_to_worth)
        .collect();
    ratios.sort_by(f64::total_cmp);
    ratios
}

/// Gives every player of an opening world an author's price: `factor` times what he is worth today.
pub fn author_every_player(game: &mut Game, factor: u64) {
    let today = game.clock.today();
    for player in &mut game.players {
        player.market_value = worth_on(player, today) * factor;
        player.authored_value = Some(AuthoredValue {
            value: player.market_value,
            worth_at_start: 0,
        });
    }
    remember_authored_values(game);
}

/// The deals the players' ledgers date `on`.
fn deals_on(game: &Game, on: NaiveDate, opening_players: &HashSet<String>) -> Vec<Deal> {
    let day = on.to_string();
    let mut deals = Vec::new();
    for player in &game.players {
        for entry in player.movement_history.iter().filter(|e| e.date == day) {
            let from_loan = entry.kind == PlayerMovementKind::LoanToBuy;
            if !from_loan && entry.kind != PlayerMovementKind::PermanentTransfer {
                continue;
            }
            deals.push(Deal {
                fee: entry.fee.unwrap_or(0),
                worth: worth_on(player, on.into()),
                age: age_on_or_unknown(on, &player.date_of_birth),
                from_loan,
                opening_player: opening_players.contains(&player.id),
            });
        }
    }
    deals
}

fn top_players_at_the_richest(game: &Game) -> f64 {
    let mut clubs: Vec<(i64, &str)> = game
        .teams
        .iter()
        .map(|team| (team.finance, team.id.as_str()))
        .collect();
    clubs.sort_unstable_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(b.1)));
    let richest: HashSet<&str> = clubs.iter().take(RICHEST).map(|(_, id)| *id).collect();
    let top: Vec<&Player> = game
        .players
        .iter()
        .filter(|player| !player.retired)
        .filter(|player| matches!(player_tier(player.ovr), PlayerTier::S | PlayerTier::A))
        .collect();
    if top.is_empty() {
        return 0.0;
    }
    let at_the_richest = top
        .iter()
        .filter(|player| {
            player
                .team_id
                .as_deref()
                .is_some_and(|club| richest.contains(club))
        })
        .count();
    at_the_richest as f64 / top.len() as f64
}

/// The deals of each season and the values after its rollover, in order.
pub struct ValueLog {
    pub after_each_season: Vec<ValueSeason>,
    opening_players: HashSet<String>,
    deals: Vec<Deal>,
}

impl ValueLog {
    /// A log of a run that starts from `game`.
    pub fn starting_from(game: &Game) -> Self {
        Self {
            after_each_season: Vec::new(),
            opening_players: game
                .players
                .iter()
                .map(|player| player.id.clone())
                .collect(),
            deals: Vec::new(),
        }
    }
}

impl SeasonObserver for ValueLog {
    fn on_day_end(&mut self, game: &Game, _season: u32, _day: u32) {
        // The clock already stands on the next day.
        if let Some(played) = game.clock.today().previous_day() {
            self.deals
                .extend(deals_on(game, played.into(), &self.opening_players));
        }
    }

    fn on_season_end(&mut self, game: &Game, _summary: &EndOfSeasonSummary, _season: u32) {
        let today = game.clock.today();
        let playing = || game.players.iter().filter(|player| !player.retired);
        let opening: Vec<u64> = playing()
            .filter(|player| self.opening_players.contains(&player.id))
            .map(|player| player.market_value)
            .collect();
        let total: f64 = opening.iter().map(|value| *value as f64).sum();
        self.after_each_season.push(ValueSeason {
            deals: std::mem::take(&mut self.deals),
            off_formula: playing()
                .filter(|player| player.market_value != worth_on(player, today))
                .count(),
            opening_players: opening.len(),
            opening_players_mean_value: total / opening.len().max(1) as f64,
            top_players_at_the_richest: top_players_at_the_richest(game),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{TimeZone, Utc};
    use domain::manager::Manager;
    use domain::player::{PlayerAttributes, PlayerMovementEntry, Position};
    use domain::team::Team;
    use ofm_core::clock::GameClock;

    fn player(id: &str, born: &str, ovr: u8, value: u64) -> Player {
        let mut player = Player::new(
            id.into(),
            id.into(),
            id.into(),
            born.into(),
            "England".into(),
            Position::Midfielder,
            PlayerAttributes {
                pace: 60,
                stamina: 60,
                strength: 60,
                agility: 60,
                passing: 60,
                shooting: 60,
                tackling: 60,
                dribbling: 60,
                defending: 60,
                positioning: 60,
                vision: 60,
                decisions: 60,
                composure: 60,
                aggression: 60,
                teamwork: 60,
                leadership: 60,
                handling: 60,
                reflexes: 60,
                aerial: 60,
            },
        );
        player.ovr = ovr;
        player.market_value = value;
        player
    }

    /// `players` in a world with no clubs whose clock stands on 6 September 2026.
    fn game(players: Vec<Player>) -> Game {
        let manager = Manager::new(
            "mgr".into(),
            "Una".into(),
            "User".into(),
            "1980-01-01".into(),
            "England".into(),
        );
        Game::new(
            GameClock::new(Utc.with_ymd_and_hms(2026, 9, 6, 12, 0, 0).unwrap()),
            manager,
            vec![],
            players,
            vec![],
            vec![],
        )
    }

    /// `player` bought for `fee` on `date`.
    fn bought(mut player: Player, kind: PlayerMovementKind, date: &str, fee: u64) -> Player {
        player
            .record_movement(PlayerMovementEntry {
                fee: Some(fee),
                ..PlayerMovementEntry::new(date, kind)
            })
            .unwrap();
        player
    }

    fn season_of(game: &Game, log: &mut ValueLog) -> ValueSeason {
        log.on_day_end(game, 1, 1);
        log.on_season_end(game, &EndOfSeasonSummary::default(), 1);
        log.after_each_season.last().unwrap().clone()
    }

    /// Given a player of 26 rated 80, worth 3,840,000, sold for 1,920,000 on 5 September, and
    ///       another sold two days before
    /// When 5 September has been played
    /// Then the season has the first deal alone, at half his worth
    #[test]
    fn a_sale_is_counted_on_its_day_against_what_the_player_is_worth() {
        let sold = |id: &str, date: &str| {
            bought(
                player(id, "2000-01-01", 80, 0),
                PlayerMovementKind::PermanentTransfer,
                date,
                1_920_000,
            )
        };
        let game = game(vec![
            sold("today", "2026-09-05"),
            sold("before", "2026-09-03"),
        ]);

        let season = season_of(&game, &mut ValueLog::starting_from(&game));

        assert_eq!(
            season.deals,
            [Deal {
                fee: 1_920_000,
                worth: 3_840_000,
                age: 26,
                from_loan: false,
                opening_player: true,
            }]
        );
        assert_eq!(season.fee_ratios(), [0.5]);
    }

    /// Given a player of 26 rated 80 the career opened with, sold for 15,360,000, and one like him who
    ///       joined later, sold for 3,840,000: four times their worth, and just their worth
    /// When the day has been played
    /// Then the opening player's fee is reported apart, and both are in the fees of everyone
    #[test]
    fn the_opening_players_fees_are_reported_apart() {
        let sold = |id: &str, fee: u64| {
            bought(
                player(id, "2000-01-01", 80, 0),
                PlayerMovementKind::PermanentTransfer,
                "2026-09-05",
                fee,
            )
        };
        let opening = game(vec![sold("opening", 15_360_000)]);
        let mut log = ValueLog::starting_from(&opening);
        let mut later = opening.clone();
        later.players.push(sold("later", 3_840_000));

        let season = season_of(&later, &mut log);

        assert_eq!(season.opening_players_fee_ratios(), [4.0]);
        assert_eq!(season.fee_ratios(), [1.0, 4.0]);
    }

    /// Given a player of 23 rated 80, worth 4,800,000, whom the generator valued at 3,840,000 by the
    ///       year he was born in
    /// When every player gets an author's price of four times his worth
    /// Then it is 19,200,000, measured from the 4,800,000
    #[test]
    fn an_authors_price_is_four_times_what_the_player_is_worth_that_day() {
        let mut game = game(vec![player("p", "2002-12-01", 80, 3_840_000)]);

        author_every_player(&mut game, 4);

        assert_eq!(game.players[0].market_value, 19_200_000);
        assert_eq!(
            game.players[0].authored_value,
            Some(AuthoredValue {
                value: 19_200_000,
                worth_at_start: 4_800_000,
            })
        );
    }

    /// Given a borrowed player whose club used its option to buy him, and a player lent the same day
    /// When the day has been played
    /// Then the option used is the one loan purchase, and lending is no deal
    #[test]
    fn a_buy_option_used_is_counted_as_a_loan_purchase() {
        let on = "2026-09-05";
        let game = game(vec![
            bought(
                player("kept", "2000-01-01", 70, 0),
                PlayerMovementKind::LoanToBuy,
                on,
                2_000_000,
            ),
            bought(
                player("lent", "2000-01-01", 70, 0),
                PlayerMovementKind::LoanStart,
                on,
                0,
            ),
        ]);

        let season = season_of(&game, &mut ValueLog::starting_from(&game));

        assert_eq!((season.deals.len(), season.loan_options_used()), (1, 1));
    }

    /// Given a player of 33 and one of 32, both sold on the day
    /// When the season is reported
    /// Then one veteran was bought
    #[test]
    fn only_a_player_of_thirty_three_or_more_is_a_veteran() {
        let sold = |id: &str, born: &str| {
            bought(
                player(id, born, 75, 0),
                PlayerMovementKind::PermanentTransfer,
                "2026-09-05",
                1_000_000,
            )
        };
        let game = game(vec![sold("old", "1993-01-01"), sold("prime", "1994-01-01")]);

        let season = season_of(&game, &mut ValueLog::starting_from(&game));

        assert_eq!(season.veterans_bought(), 1);
    }

    /// Given a player of 26 rated 80 still valued at the 4,800,000 he was worth at 23, and one of
    ///       the same age and rating valued at the 3,840,000 he is worth
    /// When the season ends
    /// Then one player's value is not the formula's
    #[test]
    fn a_value_left_behind_by_a_players_age_is_off_the_formula() {
        let game = game(vec![
            player("stale", "2000-01-01", 80, 4_800_000),
            player("current", "2000-01-01", 80, 3_840_000),
        ]);

        let season = season_of(&game, &mut ValueLog::starting_from(&game));

        assert_eq!(season.off_formula, 1);
    }

    /// Given two players at the start, valued 1,000,000 and 3,000,000, and a third who joins later
    /// When the season ends
    /// Then the opening players are the two, worth 2,000,000 on average
    #[test]
    fn the_opening_players_average_leaves_out_who_joined_later() {
        let opening = game(vec![
            player("a", "2000-01-01", 60, 1_000_000),
            player("b", "2000-01-01", 60, 3_000_000),
        ]);
        let mut log = ValueLog::starting_from(&opening);
        let mut later = opening.clone();
        later
            .players
            .push(player("youth", "2009-01-01", 50, 9_000_000));

        let season = season_of(&later, &mut log);

        assert_eq!(
            (season.opening_players, season.opening_players_mean_value),
            (2, 2_000_000.0)
        );
    }

    /// Given eleven clubs, the poorest with one S player and the richest with three, and a player of
    ///       no tier at the richest
    /// When the season ends
    /// Then three quarters of the best players are at the ten richest clubs
    #[test]
    fn the_best_players_are_shared_between_the_ten_richest_clubs_and_the_rest() {
        let at = |id: &str, club: &str, ovr: u8| {
            let mut player = player(id, "2000-01-01", ovr, 0);
            player.team_id = Some(club.into());
            player
        };
        let mut game = game(vec![
            at("one", "club-10", 95),
            at("two", "club-10", 95),
            at("three", "club-10", 95),
            at("squad", "club-10", 40),
            at("four", "club-0", 95),
        ]);
        for index in 0..=10_i64 {
            let id = format!("club-{index}");
            let mut team = Team::new(
                id.clone(),
                id.clone(),
                id,
                "England".into(),
                "City".into(),
                "Ground".into(),
                10_000,
            );
            team.finance = index * 1_000_000;
            game.teams.push(team);
        }

        let season = season_of(&game, &mut ValueLog::starting_from(&game));

        assert_eq!(season.top_players_at_the_richest, 0.75);
    }
}
