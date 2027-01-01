//! The computer clubs that have less than nothing in the bank at a season's end, and what becomes of
//! them (#1535): whether they recover, whether they fall again, how good their squads are beside their
//! leagues', and whether they go down.
//!
//! A count of the clubs below zero cannot tell a good rule from a bad one: where clubs recover within
//! a season or two, those below zero are the ones that have just fallen. So a club is followed from its
//! first fall to the end of the run, whatever its balance.

use std::collections::HashMap;
use std::fmt;

use domain::league::League;
use domain::player::SquadRole;
use ofm_core::end_of_season::EndOfSeasonSummary;
use ofm_core::game::Game;
use ofm_core::world::ladder::is_ladder_table;

use crate::distribution::distribution_report;
use crate::driver::SeasonObserver;
use crate::economy::division_tier;

/// What squad planning aims for: fewer seniors than this is a short squad.
const SENIORS_PLANNED: usize = 18;

/// A computer club on the last day before a rollover, from its first season end below zero onwards.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FallenClub {
    pub club_id: String,
    pub league_id: String,
    pub tier: Option<u32>,
    pub cash: i64,
    pub first_below_season: u32,
    /// How many seasons in a row it ended below zero, this one included, and 0 above zero.
    pub seasons_below_in_a_row: u32,
    pub seniors: usize,
    /// The median rating of its seniors, and of all seniors of its league.
    pub median: u8,
    pub median_of_its_league: u8,
    /// The rollover put it in a lower tier.
    pub relegated: bool,
}

impl FallenClub {
    pub fn is_below_zero(&self) -> bool {
        self.cash < 0
    }

    pub fn line(&self, world: &str, seed: u64, season: u32) -> String {
        format!(
            "FALLEN world={world} seed={seed} season={season} club={} league={} tier={} cash={} below={} first_below_season={} seasons_below_in_a_row={} seniors={} median={} median_of_its_league={} relegated={}",
            self.club_id,
            self.league_id,
            self.tier
                .map_or_else(|| "-".to_string(), |tier| tier.to_string()),
            self.cash,
            self.is_below_zero(),
            self.first_below_season,
            self.seasons_below_in_a_row,
            self.seniors,
            self.median,
            self.median_of_its_league,
            self.relegated,
        )
    }
}

/// The fallen clubs and the world around them at the end of one season.
#[derive(Debug, Clone, PartialEq)]
pub struct DebtSeason {
    pub fallen: Vec<FallenClub>,
    pub computer_clubs: usize,
    /// The fewest seniors any computer club has, and how many have fewer than planned.
    pub least_seniors: usize,
    pub short_clubs: usize,
    pub free_agents: usize,
    /// Computer clubs the squad floor's emergency filled this season, and how often nobody was found.
    pub emergencies: usize,
    pub unfilled: usize,
    /// Of the seniors with a club after the rollover, as the settled distribution is measured.
    pub s_share: f64,
    pub a_share: f64,
}

impl DebtSeason {
    /// How many computer clubs ended the season with less than nothing in the bank.
    pub fn clubs_below_zero(&self) -> usize {
        self.fallen
            .iter()
            .filter(|club| club.is_below_zero())
            .count()
    }
}

impl fmt::Display for DebtSeason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "below_zero={} computer_clubs={} least_seniors={} short_clubs={} free_agents={} emergencies={} unfilled={} s_share={} a_share={}",
            self.clubs_below_zero(),
            self.computer_clubs,
            self.least_seniors,
            self.short_clubs,
            self.free_agents,
            self.emergencies,
            self.unfilled,
            self.s_share,
            self.a_share,
        )
    }
}

/// Reads who is below zero when a season ends, and keeps every club that ever was.
#[derive(Default)]
pub struct DebtLog {
    pub after_each_season: Vec<DebtSeason>,
    first_below: HashMap<String, u32>,
    seasons_below: HashMap<String, u32>,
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

/// The division each club plays in.
fn divisions_by_club(game: &Game) -> HashMap<&str, &League> {
    let mut divisions = HashMap::new();
    for league in game.competitions.iter().filter(|it| is_ladder_table(it)) {
        for club in &league.participant_ids {
            divisions.entry(club.as_str()).or_insert(league);
        }
    }
    divisions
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

impl DebtLog {
    fn fallen_clubs(
        &mut self,
        game: &Game,
        season: u32,
        ratings: &HashMap<&str, Vec<u8>>,
    ) -> Vec<FallenClub> {
        let divisions = divisions_by_club(game);
        let mut fallen = Vec::new();
        for team in computer_clubs(game) {
            let run = self.seasons_below.entry(team.id.clone()).or_default();
            *run = if team.finance < 0 { *run + 1 } else { 0 };
            if *run > 0 {
                self.first_below.entry(team.id.clone()).or_insert(season);
            }
            let Some(&first_below_season) = self.first_below.get(&team.id) else {
                continue;
            };
            let division = divisions.get(team.id.as_str()).copied();
            let own = ratings.get(team.id.as_str()).cloned().unwrap_or_default();
            let of_its_league = division
                .into_iter()
                .flat_map(|league| &league.participant_ids)
                .filter_map(|club| ratings.get(club.as_str()))
                .flatten()
                .copied()
                .collect();
            fallen.push(FallenClub {
                club_id: team.id.clone(),
                league_id: division.map_or_else(|| "-".to_string(), |league| league.id.clone()),
                tier: division.and_then(division_tier),
                cash: team.finance,
                first_below_season,
                seasons_below_in_a_row: *run,
                seniors: own.len(),
                median: median(own),
                median_of_its_league: median(of_its_league),
                relegated: false,
            });
        }
        fallen
    }
}

impl SeasonObserver for DebtLog {
    fn on_before_rollover(&mut self, game: &Game, season: u32) {
        let ratings = senior_ratings(game);
        let fallen = self.fallen_clubs(game, season, &ratings);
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
        self.emergencies_seen = game.squad_floor_top_ups.len();
        self.closing = Some(DebtSeason {
            fallen,
            computer_clubs: seniors.len(),
            least_seniors: seniors.iter().copied().min().unwrap_or(0),
            short_clubs: seniors
                .iter()
                .filter(|count| **count < SENIORS_PLANNED)
                .count(),
            free_agents: game.players.iter().filter(|p| p.team_id.is_none()).count(),
            emergencies: emergencies.len(),
            unfilled: emergencies
                .iter()
                .filter(|top_up| !top_up.unfilled.is_empty())
                .count(),
            s_share: 0.0,
            a_share: 0.0,
        });
    }

    fn on_season_end(&mut self, game: &Game, _summary: &EndOfSeasonSummary, _season: u32) {
        let Some(mut season) = self.closing.take() else {
            return;
        };
        let report = distribution_report(game);
        season.s_share = report.club_senior_ovr_s_share;
        season.a_share = report.club_senior_ovr_a_share;
        let divisions = divisions_by_club(game);
        for club in &mut season.fallen {
            let division = divisions.get(club.club_id.as_str()).copied();
            let tier_now = division.and_then(division_tier);
            club.relegated = matches!((club.tier, tier_now), (Some(was), Some(is)) if is > was);
        }
        self.after_each_season.push(season);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::worlds::WorldSpec;

    fn close_a_season(log: &mut DebtLog, game: &Game, season: u32) -> DebtSeason {
        log.on_before_rollover(game, season);
        log.on_season_end(game, &EndOfSeasonSummary::default(), season);
        log.after_each_season.last().unwrap().clone()
    }

    fn trial_world() -> (Game, usize, String) {
        let mut game = WorldSpec::gate(3).build().unwrap();
        let user = game.manager.team_id.clone().unwrap();
        let club = game.teams.iter().position(|team| team.id != user).unwrap();
        for team in &mut game.teams {
            team.finance = if team.id == user { -10 } else { 100 };
        }
        (game, club, user)
    }

    /// Given the manager's club in debt and a computer club with nothing in the bank,
    /// when the season closes, then neither is a fallen club.
    #[test]
    fn only_a_computer_club_below_zero_joins_the_list() {
        let (mut game, club, _) = trial_world();
        game.teams[club].finance = 0;
        let season = close_a_season(&mut DebtLog::default(), &game, 1);

        assert!(season.fallen.is_empty());
        assert_eq!(season.computer_clubs, game.teams.len() - 1);
    }

    /// Given a club first below zero in season two,
    /// when it breaks even, recovers and falls again, then only its current run starts over.
    #[test]
    fn recovery_keeps_the_first_fall_and_resets_the_run() {
        let (mut game, club, _) = trial_world();
        let mut log = DebtLog::default();
        assert!(close_a_season(&mut log, &game, 1).fallen.is_empty());
        for (season, cash, run) in [(2, -8, 1), (3, -3, 2), (4, 0, 0), (5, 5, 0), (6, -1, 1)] {
            game.teams[club].finance = cash;
            let end = close_a_season(&mut log, &game, season);
            assert_eq!(end.fallen.len(), 1);
            let row = &end.fallen[0];
            assert_eq!(row.club_id, game.teams[club].id);
            assert_eq!(row.first_below_season, 2);
            assert_eq!(row.seasons_below_in_a_row, run);
            assert_eq!(row.cash, cash);
            assert_eq!(end.clubs_below_zero(), usize::from(cash < 0));
        }
    }

    /// Given one club back above zero and another newly below,
    /// when the season closes, then both have one row with their own first season.
    #[test]
    fn a_second_club_joins_without_displacing_the_first() {
        let (mut game, club, user) = trial_world();
        let mut log = DebtLog::default();
        game.teams[club].finance = -1;
        close_a_season(&mut log, &game, 1);
        game.teams[club].finance = 1;
        let second = game
            .teams
            .iter()
            .position(|team| team.id != user && team.id != game.teams[club].id)
            .unwrap();
        game.teams[second].finance = -2;

        let end = close_a_season(&mut log, &game, 2);
        let rows: Vec<_> = end
            .fallen
            .iter()
            .map(|row| (&row.club_id, row.first_below_season))
            .collect();
        assert_eq!(
            rows,
            [(&game.teams[club].id, 1), (&game.teams[second].id, 2)]
        );
    }

    fn league_at(tier: u32, clubs: &[String]) -> League {
        use domain::competition_calendar::{CalendarMetadata, DivisionIdentity, SeasonCalendar};
        let mut league = League::new(format!("league{tier}"), "Division".into(), 2033, clubs);
        league.calendar = Some(CalendarMetadata {
            season: SeasonCalendar {
                division: Some(DivisionIdentity {
                    family_id: "family".into(),
                    tier,
                    phase: Default::default(),
                }),
                ..Default::default()
            },
            ..Default::default()
        });
        league
    }

    /// Given a recovered club with two seniors rated 50 and 60,
    /// when it drops a tier, then its row keeps the league it played in, its cash and both medians.
    #[test]
    fn a_relegated_club_reports_the_league_it_played_in() {
        let (mut game, club, user) = trial_world();
        let id = game.teams[club].id.clone();
        let mut log = DebtLog::default();
        game.teams[club].finance = -1;
        close_a_season(&mut log, &game, 1);
        game.teams[club].finance = 42;
        game.competitions = vec![league_at(1, &[id.clone(), user.clone()])];
        game.players.truncate(5);
        for (player, (team, rating)) in
            game.players
                .iter_mut()
                .zip([(&id, 50), (&id, 60), (&user, 70), (&user, 90), (&id, 1)])
        {
            player.team_id = Some(team.clone());
            player.ovr = rating;
            player.squad_role = if rating == 1 {
                SquadRole::Youth
            } else {
                SquadRole::Senior
            };
        }

        log.on_before_rollover(&game, 2);
        game.teams[club].finance = -5;
        game.competitions = vec![league_at(2, std::slice::from_ref(&id))];
        log.on_season_end(&game, &EndOfSeasonSummary::default(), 2);

        let row = &log.after_each_season[1].fallen[0];
        assert_eq!(
            row.line("gate", 3, 2),
            format!(
                "FALLEN world=gate seed=3 season=2 club={id} league=league1 tier=1 cash=42 below=false first_below_season=1 seasons_below_in_a_row=0 seniors=2 median=60 median_of_its_league=70 relegated=true"
            )
        );
    }

    /// Given tier shares just either side of their lower limits,
    /// when the summary is printed, then both exact fractions and the club count survive.
    #[test]
    fn the_debt_summary_keeps_the_precision_needed_at_a_band_edge() {
        let (game, _, _) = trial_world();
        let mut end = close_a_season(&mut DebtLog::default(), &game, 1);
        end.s_share = 0.0110001;
        end.a_share = 0.0832999;
        let line = end.to_string();
        assert!(line.contains(&format!("computer_clubs={} ", game.teams.len() - 1)));
        assert!(line.contains("s_share=0.0110001 a_share=0.0832999"));
    }
}
