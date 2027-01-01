//! The computer clubs with less than nothing in the bank, season by season (#1535): how long each has
//! been there, how good its squad is beside its league's, where it finished, and how many players it
//! let go and brought in for the least anyone is paid.
//!
//! What moved is read from the players' own histories, so the figures mean the same in a game with
//! other rules. A player who has left the game since is not counted.

use std::collections::HashMap;
use std::fmt;

use domain::contract_ledger::ReleaseReason;
use domain::date::Day;
use domain::league::{CompetitionScope, CompetitionType, League, StandingEntry};
use domain::player::{PlayerMovementEntry, PlayerMovementKind, SquadRole};
use ofm_core::end_of_season::EndOfSeasonSummary;
use ofm_core::game::Game;

use crate::distribution::distribution_report;
use crate::driver::SeasonObserver;
use crate::economy::division_tier;

/// What squad planning aims for: fewer seniors than this is a short squad.
const SENIORS_PLANNED: usize = 18;

/// The least anyone is paid a week. The game keeps its own constant to itself.
const LEAST_WAGE: u32 = 500;

/// One computer club below zero on the last day before a rollover.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClubInDebt {
    pub club_id: String,
    pub league_id: String,
    pub tier: Option<u32>,
    pub place: usize,
    pub clubs_in_league: usize,
    /// How long it has been below zero without a break.
    pub days: i64,
    /// How many seasons in a row it ended below zero, this one included.
    pub seasons: u32,
    pub cash: i64,
    /// Its cash less what it had when the season before ended.
    pub cash_change: i64,
    pub seniors: usize,
    pub median_rating: u8,
    /// Players whose contract ran out at the club this season while it was below zero.
    pub let_go: usize,
    /// Free agents it signed for the least anyone is paid this season while it was below zero.
    pub brought_in: usize,
    pub wage_bill: i64,
    pub wage_budget: i64,
    /// The rollover put it in a lower tier.
    pub relegated: bool,
}

impl fmt::Display for ClubInDebt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "club={} league={} tier={} place={} of={} days={} seasons={} cash={} cash_change={} seniors={} median={} let_go={} brought_in={} bill={} budget={} relegated={}",
            self.club_id,
            self.league_id,
            self.tier.map_or("-".to_string(), |tier| tier.to_string()),
            self.place,
            self.clubs_in_league,
            self.days,
            self.seasons,
            self.cash,
            self.cash_change,
            self.seniors,
            self.median_rating,
            self.let_go,
            self.brought_in,
            self.wage_bill,
            self.wage_budget,
            self.relegated,
        )
    }
}

/// The world around the clubs in debt at the end of one season.
#[derive(Debug, Clone, PartialEq)]
pub struct DebtSeason {
    pub clubs: Vec<ClubInDebt>,
    /// The fewest seniors any computer club has, and how many have fewer than planned.
    pub least_seniors: usize,
    pub short_clubs: usize,
    /// The median rating of all seniors at the clubs in debt, and at the other clubs of their leagues.
    pub median_rating: u8,
    pub median_of_their_leagues: u8,
    pub free_agents: usize,
    /// Computer clubs the squad floor's emergency filled this season, and how often nobody was found.
    pub emergencies: usize,
    pub unfilled: usize,
    /// Of the seniors with a club after the rollover, as the settled distribution is measured.
    pub s_share: f64,
    pub a_share: f64,
}

impl fmt::Display for DebtSeason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sum = |value: fn(&ClubInDebt) -> i64| self.clubs.iter().map(value).sum::<i64>();
        let mean =
            |value: fn(&ClubInDebt) -> i64| sum(value) as f64 / self.clubs.len().max(1) as f64;
        write!(
            f,
            "clubs={} mean_days={:.0} mean_cash_change={:.0} least_seniors={} short_clubs={} mean_seniors={:.1} median={} median_of_their_leagues={} let_go={} brought_in={} free_agents={} emergencies={} unfilled={} s={:.3}% a={:.3}%",
            self.clubs.len(),
            mean(|club| club.days),
            mean(|club| club.cash_change),
            self.least_seniors,
            self.short_clubs,
            mean(|club| club.seniors as i64),
            self.median_rating,
            self.median_of_their_leagues,
            sum(|club| club.let_go as i64),
            sum(|club| club.brought_in as i64),
            self.free_agents,
            self.emergencies,
            self.unfilled,
            self.s_share * 100.0,
            self.a_share * 100.0,
        )
    }
}

/// Watches who is below zero day by day, and reads the rest when a season ends.
#[derive(Default)]
pub struct DebtLog {
    pub after_each_season: Vec<DebtSeason>,
    /// The first day any computer club ended below zero.
    pub first_day: Option<Day>,
    below_since: HashMap<String, Day>,
    seasons_below: HashMap<String, u32>,
    cash_last_season: HashMap<String, i64>,
    /// The day the season before ended.
    season_began: Option<Day>,
    emergencies_seen: usize,
    /// What the last day before a rollover showed, until the rollover is done.
    closing: Option<DebtSeason>,
}

fn computer_clubs(game: &Game) -> impl Iterator<Item = &domain::team::Team> {
    let user = game.manager.team_id.as_deref();
    game.teams
        .iter()
        .filter(move |team| user != Some(team.id.as_str()))
}

fn divisions(game: &Game) -> impl Iterator<Item = &League> {
    game.competitions.iter().filter(|league| {
        league.kind == CompetitionType::League && league.scope == CompetitionScope::Domestic
    })
}

fn division_of<'a>(game: &'a Game, club: &str) -> Option<&'a League> {
    divisions(game).find(|league| league.participant_ids.iter().any(|id| id == club))
}

/// The middle rating, the upper one of two, and 0 of none.
fn median(mut ratings: Vec<u8>) -> u8 {
    ratings.sort_unstable();
    ratings.get(ratings.len() / 2).copied().unwrap_or(0)
}

/// The ratings of each club's seniors.
fn senior_ratings(game: &Game) -> HashMap<&str, Vec<u8>> {
    let mut ratings = HashMap::<&str, Vec<u8>>::new();
    for player in &game.players {
        if let Some(club) = player.team_id.as_deref()
            && player.squad_role == SquadRole::Senior
        {
            ratings.entry(club).or_default().push(player.ovr);
        }
    }
    ratings
}

/// Whether `entry` is a player `club` let go by letting his contract run out.
fn is_let_go(entry: &PlayerMovementEntry, club: &str) -> bool {
    entry.kind == PlayerMovementKind::Released
        && entry.release_reason == Some(ReleaseReason::Expired)
        && entry.from_team_id.as_deref() == Some(club)
}

/// Whether `entry` is a free agent `club` signed for the least anyone is paid.
fn is_brought_in(entry: &PlayerMovementEntry, club: &str) -> bool {
    entry.kind == PlayerMovementKind::FreeAgentSigning
        && entry.to_team_id.as_deref() == Some(club)
        && entry
            .contract
            .as_ref()
            .is_some_and(|deal| deal.weekly_wage <= LEAST_WAGE)
}

impl DebtLog {
    fn note_who_is_below_zero(&mut self, game: &Game) {
        // The clock already shows the next day.
        let today = game.clock.today().add_days(-1);
        for team in computer_clubs(game) {
            if team.finance < 0 {
                self.below_since.entry(team.id.clone()).or_insert(today);
                self.first_day.get_or_insert(today);
            } else {
                self.below_since.remove(&team.id);
            }
        }
    }

    fn clubs_in_debt(&self, game: &Game, ratings: &HashMap<&str, Vec<u8>>) -> Vec<ClubInDebt> {
        let today = game.clock.today();
        let began = self
            .season_began
            .unwrap_or_else(|| game.clock.start_date.day());
        let bills = ofm_core::finances::wage_bills_by_club(game);
        let mut clubs = Vec::new();
        for team in computer_clubs(game) {
            let Some(&since) = self.below_since.get(&team.id) else {
                continue;
            };
            let from = since.max(began).to_iso();
            let moves = |counts: fn(&PlayerMovementEntry, &str) -> bool| {
                game.players
                    .iter()
                    .flat_map(|player| &player.movement_history)
                    .filter(|entry| entry.date >= from && counts(entry, &team.id))
                    .count()
            };
            let division = division_of(game, &team.id);
            let table = division.map_or_else(Vec::new, League::sorted_standings);
            let seniors = ratings.get(team.id.as_str()).cloned().unwrap_or_default();
            clubs.push(ClubInDebt {
                club_id: team.id.clone(),
                league_id: division.map_or_else(|| "-".to_string(), |league| league.id.clone()),
                tier: division.and_then(division_tier),
                place: place_in(&table, &team.id),
                clubs_in_league: table.len(),
                days: today.days_since(since),
                seasons: self.seasons_below.get(&team.id).copied().unwrap_or(0) + 1,
                cash: team.finance,
                cash_change: team.finance
                    - self.cash_last_season.get(&team.id).copied().unwrap_or(0),
                seniors: seniors.len(),
                median_rating: median(seniors),
                let_go: moves(is_let_go),
                brought_in: moves(is_brought_in),
                wage_bill: bills.get(&team.id).copied().unwrap_or(0),
                wage_budget: team.wage_budget,
                relegated: false,
            });
        }
        clubs
    }
}

/// From 1, or 0 for a club the table does not hold.
fn place_in(table: &[StandingEntry], club: &str) -> usize {
    table
        .iter()
        .position(|row| row.team_id == club)
        .map_or(0, |index| index + 1)
}

impl SeasonObserver for DebtLog {
    fn on_day_end(&mut self, game: &Game, _season: u32, _day: u32) {
        if self.cash_last_season.is_empty() {
            self.cash_last_season = cash_of_every_club(game);
        }
        self.note_who_is_below_zero(game);
    }

    fn on_before_rollover(&mut self, game: &Game, _season: u32) {
        let ratings = senior_ratings(game);
        let clubs = self.clubs_in_debt(game, &ratings);
        let in_debt = |club: &str| clubs.iter().any(|debtor| debtor.club_id == club);
        let all_ratings = |ids: Vec<&str>| {
            median(
                ids.iter()
                    .filter_map(|id| ratings.get(id))
                    .flatten()
                    .copied()
                    .collect(),
            )
        };
        let theirs = clubs.iter().map(|club| club.club_id.as_str()).collect();
        let others = divisions(game)
            .filter(|league| league.participant_ids.iter().any(|id| in_debt(id)))
            .flat_map(|league| &league.participant_ids)
            .map(String::as_str)
            .filter(|id| !in_debt(id))
            .collect();
        let seniors: Vec<usize> = computer_clubs(game)
            .map(|team| ratings.get(team.id.as_str()).map_or(0, Vec::len))
            .collect();
        let user = game.manager.team_id.as_deref();
        let emergencies: Vec<_> = game
            .squad_floor_top_ups
            .iter()
            .skip(self.emergencies_seen)
            .filter(|top_up| user != Some(top_up.team_id.as_str()))
            .collect();
        let season = DebtSeason {
            least_seniors: seniors.iter().copied().min().unwrap_or(0),
            short_clubs: seniors
                .iter()
                .filter(|count| **count < SENIORS_PLANNED)
                .count(),
            median_rating: all_ratings(theirs),
            median_of_their_leagues: all_ratings(others),
            free_agents: game.players.iter().filter(|p| p.team_id.is_none()).count(),
            emergencies: emergencies.len(),
            unfilled: emergencies
                .iter()
                .filter(|top_up| !top_up.unfilled.is_empty())
                .count(),
            s_share: 0.0,
            a_share: 0.0,
            clubs,
        };
        self.seasons_below = season
            .clubs
            .iter()
            .map(|club| (club.club_id.clone(), club.seasons))
            .collect();
        self.cash_last_season = cash_of_every_club(game);
        self.season_began = Some(game.clock.today());
        self.emergencies_seen = game.squad_floor_top_ups.len();
        self.closing = Some(season);
    }

    fn on_season_end(&mut self, game: &Game, _summary: &EndOfSeasonSummary, _season: u32) {
        let Some(mut season) = self.closing.take() else {
            return;
        };
        let report = distribution_report(game);
        season.s_share = report.club_senior_ovr_s_share;
        season.a_share = report.club_senior_ovr_a_share;
        for club in &mut season.clubs {
            let tier_now = division_of(game, &club.club_id).and_then(division_tier);
            club.relegated = matches!((club.tier, tier_now), (Some(was), Some(is)) if is > was);
        }
        self.after_each_season.push(season);
    }
}

fn cash_of_every_club(game: &Game) -> HashMap<String, i64> {
    game.teams
        .iter()
        .map(|team| (team.id.clone(), team.finance))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::worlds::WorldSpec;
    use domain::contract_ledger::{ContractRecord, ContractSource};

    fn play_a_season(log: &mut DebtLog, game: &mut Game, season: u32) -> DebtSeason {
        log.on_day_end(game, season, 1);
        game.clock.advance_days(10);
        log.on_before_rollover(game, season);
        log.on_season_end(game, &EndOfSeasonSummary::default(), season);
        log.after_each_season.last().unwrap().clone()
    }

    fn released_by(club: &str, date: &str, reason: ReleaseReason) -> PlayerMovementEntry {
        PlayerMovementEntry {
            from_team_id: Some(club.to_string()),
            release_reason: Some(reason),
            ..PlayerMovementEntry::new(date, PlayerMovementKind::Released)
        }
    }

    fn signed_by(club: &str, date: &str, weekly_wage: u32) -> PlayerMovementEntry {
        PlayerMovementEntry {
            to_team_id: Some(club.to_string()),
            contract: Some(ContractRecord {
                start: Some(date.to_string()),
                end: Some("2099-06-30".to_string()),
                weekly_wage,
                source: ContractSource::FreeAgent,
            }),
            ..PlayerMovementEntry::new(date, PlayerMovementKind::FreeAgentSigning)
        }
    }

    /// Given a world where one computer club is below zero for two seasons and back above it in the
    ///       third, and the player's club is below zero too
    /// When the seasons end
    /// Then that club alone is listed, with its seasons in a row, its cash against the year before, and
    ///      the one contract that ran out and the one signing on 500 since it went below zero
    #[test]
    fn a_club_below_zero_is_listed_until_it_is_back() {
        let mut game = WorldSpec::gate(1).build().expect("the world builds");
        let user = game.manager.team_id.clone().expect("the player has a club");
        let poor = game.teams.iter().position(|team| team.id != user).unwrap();
        let id = game.teams[poor].id.clone();
        for team in &mut game.teams {
            team.finance = if team.id == user { -1 } else { 1_000 };
        }
        game.teams[poor].finance = -5;
        game.clock.advance_days(1);
        let today = game.clock.today().to_iso();
        let before = game.clock.today().add_days(-30).to_iso();
        let moves = [
            released_by(&id, &today, ReleaseReason::Expired),
            released_by(&id, &before, ReleaseReason::Expired),
            released_by(&id, &today, ReleaseReason::Terminated),
            signed_by(&id, &today, 500),
            signed_by(&id, &today, 501),
        ];
        for (player, entry) in game.players.iter_mut().zip(moves) {
            player.record_movement(entry).unwrap();
        }
        let mut log = DebtLog::default();

        let first = play_a_season(&mut log, &mut game, 1);
        game.teams[poor].finance = -2;
        let second = play_a_season(&mut log, &mut game, 2);
        game.teams[poor].finance = 0;
        let third = play_a_season(&mut log, &mut game, 3);

        let listed = |season: &DebtSeason| -> Vec<(String, u32, i64, usize, usize)> {
            let row = |club: &ClubInDebt| {
                (
                    club.club_id.clone(),
                    club.seasons,
                    club.cash_change,
                    club.let_go,
                    club.brought_in,
                )
            };
            season.clubs.iter().map(row).collect()
        };
        assert_eq!(listed(&first), vec![(id.clone(), 1, 0, 1, 1)]);
        assert_eq!(listed(&second), vec![(id, 2, 3, 0, 0)]);
        assert_eq!(listed(&third), vec![]);
        assert_eq!(first.clubs[0].days, 11);
    }
}
