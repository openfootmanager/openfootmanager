use crate::game::Game;
use domain::career_stints::ClosedStint;
use domain::league::{FixtureStatus, League, UnplayedReason};
use domain::manager::Manager;
use domain::player::{CareerEntry, Player, PlayerMovementKind, PlayerSeasonStats, Position};
use domain::world_history::{
    DepartedContender, HistoricalManagerAwardWinner, HistoricalPlayerAwardWinner,
    HistoricalSeasonAwardsRecord,
};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// A single award entry (player + stat value).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AwardEntry {
    pub player_id: String,
    pub player_name: String,
    pub team_id: String,
    pub team_name: String,
    pub value: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ManagerAwardEntry {
    pub manager_id: String,
    pub manager_name: String,
    pub team_id: String,
    pub team_name: String,
    pub value: f64,
    #[serde(default)]
    pub win_rate: Option<f64>,
}

/// Season award standings — top 5 in each category.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SeasonAwards {
    pub golden_boot: Vec<AwardEntry>,      // Top scorers
    pub assist_king: Vec<AwardEntry>,      // Top assists
    pub player_of_year: Vec<AwardEntry>,   // Best avg rating over half the club's season
    pub clean_sheet_king: Vec<AwardEntry>, // Most clean sheets (GKs only)
    pub most_appearances: Vec<AwardEntry>,
    pub young_player: Vec<AwardEntry>, // Best avg rating, age <= 21
    pub manager_of_season: Vec<ManagerAwardEntry>,
}

impl AwardEntry {
    fn as_winner(&self) -> HistoricalPlayerAwardWinner {
        HistoricalPlayerAwardWinner {
            player_id: self.player_id.clone(),
            player_name: self.player_name.clone(),
            team_id: self.team_id.clone(),
            team_name: self.team_name.clone(),
            value: self.value,
        }
    }
}

impl ManagerAwardEntry {
    fn as_winner(&self) -> HistoricalManagerAwardWinner {
        HistoricalManagerAwardWinner {
            manager_id: self.manager_id.clone(),
            manager_name: self.manager_name.clone(),
            team_id: self.team_id.clone(),
            team_name: self.team_name.clone(),
            value: self.value,
            win_rate: self.win_rate,
        }
    }
}

impl SeasonAwards {
    /// The first of each category, as the world's history keeps them. `competition_id` is the
    /// league they were won in, `None` when they are the whole world's.
    pub fn winners(
        &self,
        season: u32,
        competition_id: Option<String>,
    ) -> HistoricalSeasonAwardsRecord {
        let winner = |entries: &[AwardEntry]| entries.first().map(AwardEntry::as_winner);
        HistoricalSeasonAwardsRecord {
            season,
            competition_id,
            golden_boot: winner(&self.golden_boot),
            assist_king: winner(&self.assist_king),
            player_of_year: winner(&self.player_of_year),
            clean_sheet_king: winner(&self.clean_sheet_king),
            most_appearances: winner(&self.most_appearances),
            young_player: winner(&self.young_player),
            manager_of_season: self
                .manager_of_season
                .first()
                .map(ManagerAwardEntry::as_winner),
        }
    }
}

/// A rating-based award goes to someone who played a real share of his club's
/// season: a handful of brilliant matches is not a season.
const AWARD_MIN_SHARE_OF_MATCHES: f64 = 0.5;
/// The least a rating-based award asks, however short the season.
const PLAYER_OF_YEAR_MIN_RATED_MATCHES: u32 = 5;
const YOUNG_PLAYER_MIN_RATED_MATCHES: u32 = 3;

struct PlayerAwardContext<'a> {
    player_id: &'a str,
    player_name: &'a str,
    position: &'a Position,
    /// The stats the awards rank him by: a division's league matches, or every competitive
    /// match for the whole world (`compute_season_awards`).
    stats: &'a PlayerSeasonStats,
    team_id: String,
    team_name: String,
    age: i32,
    club_matches_played: u32,
}

impl PlayerAwardContext<'_> {
    fn has_rated_share_of_season(&self, floor: u32) -> bool {
        let share = (AWARD_MIN_SHARE_OF_MATCHES * self.club_matches_played as f64).ceil() as u32;
        crate::match_rating::is_rated(self.stats.avg_rating)
            && self.stats.rated_appearances >= share.max(floor)
    }
}

struct ManagerAwardContext<'a> {
    manager: &'a Manager,
    team_id: String,
    team_name: String,
    league_position: u32,
    points: u32,
    win_rate: Option<f64>,
}

fn resolve_team_info(game: &Game, team_id: Option<&str>) -> (String, String) {
    let team_name = team_id
        .and_then(|team_id| game.teams.iter().find(|team| team.id == team_id))
        .map(|team| team.name.clone())
        .unwrap_or_default();

    (team_id.unwrap_or_default().to_string(), team_name)
}

/// Team ids contesting a division, falling back to the standings for legacy
/// leagues that never recorded a participant list.
pub(crate) fn division_team_ids(division: &League) -> HashSet<String> {
    if !division.participant_ids.is_empty() {
        division.participant_ids.iter().cloned().collect()
    } else {
        division
            .standings
            .iter()
            .map(|standing| standing.team_id.clone())
            .collect()
    }
}

/// Matches each club has played. Inside a division that is its table; across
/// the world a club may sit in a league and several cups, and the league is
/// the competition it plays most matches in.
fn matches_played_by_club<'a>(
    game: &'a Game,
    division: Option<&'a League>,
) -> std::collections::HashMap<&'a str, u32> {
    let tables: Vec<&League> = match division {
        Some(division) => vec![division],
        None => game.competitions_in_play().iter().collect(),
    };
    let mut played = std::collections::HashMap::new();
    for standing in tables.iter().flat_map(|table| &table.standings) {
        let most = played.entry(standing.team_id.as_str()).or_insert(0);
        *most = (*most).max(standing.played);
    }
    played
}

/// A departure does not change the share of his former club's season he played. The saved
/// movement ledger covers transfers, loans and releases; only legacy records without that
/// membership evidence fall back to the division's longest season. `former_clubs` are the clubs he
/// moved from, the latest first.
fn player_club_matches<'a>(
    club: Option<&str>,
    mut former_clubs: impl Iterator<Item = &'a str>,
    division: Option<&League>,
    played: &std::collections::HashMap<&str, u32>,
) -> u32 {
    club.and_then(|club| played.get(club).copied())
        .or_else(|| division.and_then(|_| former_clubs.find_map(|club| played.get(club).copied())))
        .or_else(|| division.and_then(|_| played.values().copied().max()))
        .unwrap_or(0)
}

/// The most recent former club with playing evidence wins over a recorded move alone.
/// Legacy records without playing evidence retain the movement lookup.
pub(crate) fn former_club_in_division<'a>(
    clubs: &HashSet<String>,
    played_club: Option<&'a str>,
    mut former_clubs: impl Iterator<Item = &'a str>,
) -> Option<&'a str> {
    played_club.or_else(|| former_clubs.find(|former| clubs.contains(*former)))
}

struct AwardDivision<'a> {
    clubs: HashSet<String>,
    match_dates: Option<(&'a str, &'a str)>,
}

impl<'a> AwardDivision<'a> {
    fn new(division: &'a League) -> Self {
        let match_dates = division
            .fixtures
            .iter()
            .filter(|fixture| {
                fixture.counts_for_league_standings() && fixture.status == FixtureStatus::Completed
            })
            .map(|fixture| fixture.date.as_str())
            .fold(None, |dates: Option<(&str, &str)>, date| {
                Some(dates.map_or((date, date), |(first, last)| {
                    (first.min(date), last.max(date))
                }))
            });
        Self {
            clubs: division_team_ids(division),
            match_dates,
        }
    }

    /// A stint records appearances for a club; a movement through it alone does not. These
    /// tallies are across competitions, so limit historical evidence to the edition's dates.
    fn last_played_club<'p>(
        &self,
        stints: &'p [ClosedStint],
        career: &'p [CareerEntry],
        last_career_end: Option<(u32, &str)>,
    ) -> Option<&'p str> {
        let overlaps_edition = |from: Option<&str>, until: Option<&str>| {
            self.match_dates.is_none_or(|(first, last)| {
                from.is_none_or(|from| from <= last) && until.is_some_and(|until| until >= first)
            })
        };
        if let Some(stint) = stints.iter().rev().find(|stint| {
            stint.tally.appearances > 0
                && self.clubs.contains(&stint.team_id)
                && overlaps_edition(stint.from.as_deref(), stint.until.as_deref())
        }) {
            return Some(&stint.team_id);
        }
        // Only dated historical rows can be placed in a retained foreign league's edition.
        self.match_dates?;
        career.iter().rev().find_map(|entry| {
            let from = entry.from.as_deref().or(entry.season_began_on.as_deref());
            if from.is_none() && entry.until.is_none() {
                // Imported and legacy rows with only a season number have no date evidence.
                return None;
            }
            let until = entry.until.as_deref().or_else(|| {
                last_career_end
                    .filter(|(season, _)| *season == entry.season)
                    .map(|(_, day)| day)
            });
            (entry.appearances > 0
                && self.clubs.contains(&entry.team_id)
                && overlaps_edition(from, until))
            .then_some(entry.team_id.as_str())
        })
    }
}

/// A current club in this division, an active free agent, a world award, or a legacy record
/// without former-club evidence keeps its label.
fn player_award_club<'a>(
    club: Option<&'a str>,
    division: Option<&AwardDivision<'_>>,
    former_club: impl FnOnce(&AwardDivision<'_>) -> Option<&'a str>,
) -> Option<&'a str> {
    let club = club?;
    let Some(division) = division else {
        return Some(club);
    };
    if division.clubs.contains(club) {
        return Some(club);
    }
    former_club(division).or(Some(club))
}

fn active_award_club<'a>(
    player: &'a Player,
    division: Option<&AwardDivision<'_>>,
    last_career_end: Option<(u32, &str)>,
    former_clubs: impl Iterator<Item = &'a str>,
) -> Option<&'a str> {
    player_award_club(player.team_id.as_deref(), division, |division| {
        former_club_in_division(
            &division.clubs,
            division.last_played_club(
                &player.season_stints.closed,
                &player.career,
                last_career_end,
            ),
            former_clubs,
        )
    })
}

fn departed_award_club<'a>(
    game: &'a Game,
    departed: &'a DepartedContender,
    division: Option<&AwardDivision<'_>>,
) -> Option<&'a str> {
    let club = departed.team_id.as_deref();
    // Rollover records the playing stints before retirement, then keeps those career rows in
    // the immutable archive. The contender's original club still drives rating eligibility.
    let retired = game
        .retired_players
        .iter()
        .find(|retired| retired.id == departed.player_id);
    let released = retired.is_some_and(|retired| {
        retired.movements.last().is_some_and(|movement| {
            movement.kind == PlayerMovementKind::Retired && movement.from_team_id.is_none()
        })
    });
    let former_club = |division: &AwardDivision<'_>| {
        let played_club = retired.and_then(|retired| {
            division.last_played_club(
                &[],
                &retired.career,
                Some((retired.retired_season, retired.retired_on.as_str())),
            )
        });
        former_club_in_division(
            &division.clubs,
            played_club,
            departed.former_team_ids.iter().map(String::as_str),
        )
    };
    // A retiree released before retirement is credited to a former club; an active free
    // agent is deliberately handled differently in `active_award_club`.
    if released {
        division.and_then(former_club).or(club)
    } else {
        player_award_club(club, division, former_club)
    }
}

fn build_player_award_contexts<'a>(
    game: &'a Game,
    division: Option<&League>,
) -> Vec<PlayerAwardContext<'a>> {
    let today = game.clock.current_date.date_naive();
    let matches_played_by_club = matches_played_by_club(game, division);
    let award_division = division.map(AwardDivision::new);
    let last_career_end = crate::end_of_season::rollover_division(game)
        .and_then(|league| league.season.checked_sub(1))
        .zip(game.last_season_rollover_on.as_deref());
    let context = |player_id: &'a str,
                   player_name: &'a str,
                   position: &'a Position,
                   date_of_birth: &str,
                   stats: &'a PlayerSeasonStats,
                   club: Option<&str>,
                   club_matches_played: u32| {
        let (team_id, team_name) = resolve_team_info(game, club);
        PlayerAwardContext {
            player_id,
            player_name,
            position,
            stats,
            team_id,
            team_name,
            age: domain::age::age_on_or_unknown(today, date_of_birth),
            club_matches_played,
        }
    };

    // A division's awards count its own matches, as its tables do; the world's count every
    // competitive match (#1212).
    let active = |player: &'a Player| {
        let stats = match division {
            Some(division) => player.division_stats(&division.id)?,
            None => &player.stats,
        };
        if stats.appearances == 0 {
            return None;
        }
        let club = player.team_id.as_deref();
        let former_clubs = player
            .movement_history
            .iter()
            .rev()
            .filter_map(|movement| movement.from_team_id.as_deref());
        Some(context(
            &player.id,
            &player.match_name,
            &player.position,
            &player.date_of_birth,
            stats,
            active_award_club(
                player,
                award_division.as_ref(),
                last_career_end,
                former_clubs.clone(),
            ),
            player_club_matches(club, former_clubs, division, &matches_played_by_club),
        ))
    };
    let departed = |departed: &'a DepartedContender| {
        let club = departed.team_id.as_deref();
        let former_clubs = departed.former_team_ids.iter().map(String::as_str);
        context(
            &departed.player_id,
            &departed.player_name,
            &departed.position,
            &departed.date_of_birth,
            &departed.stats,
            departed_award_club(game, departed, award_division.as_ref()),
            player_club_matches(club, former_clubs, division, &matches_played_by_club),
        )
    };

    // Those who left the game while this division was being played compete by the same rule, each
    // from the place he had in the roster: it is what separates two who are level.
    let mut departures = game
        .world_history
        .departed_contenders
        .iter()
        .filter(|contender| {
            division.is_some_and(|division| {
                (&division.id, division.season) == (&contender.competition_id, contender.season)
            })
        })
        .peekable();
    let mut contexts = Vec::new();
    for (index, player) in game.players.iter().enumerate() {
        while let Some(contender) =
            departures.next_if(|contender| contender.players_ahead as usize <= index)
        {
            contexts.push(departed(contender));
        }
        contexts.extend(active(player));
    }
    contexts.extend(departures.map(departed));
    contexts
}

fn award_entry<'a>(context: &PlayerAwardContext<'a>, value: f64) -> AwardEntry {
    AwardEntry {
        player_id: context.player_id.to_string(),
        player_name: context.player_name.to_string(),
        team_id: context.team_id.clone(),
        team_name: context.team_name.clone(),
        value,
    }
}

fn manager_award_entry<'a>(context: &ManagerAwardContext<'a>) -> ManagerAwardEntry {
    ManagerAwardEntry {
        manager_id: context.manager.id.clone(),
        manager_name: context.manager.full_name(),
        team_id: context.team_id.clone(),
        team_name: context.team_name.clone(),
        value: context.points as f64,
        win_rate: context.win_rate,
    }
}

fn build_manager_award_contexts<'a>(
    game: &'a Game,
    division: Option<&League>,
) -> Vec<ManagerAwardContext<'a>> {
    let mut standings_by_team = std::collections::HashMap::new();
    let scope = division.map(division_team_ids);

    if let Some(league) = division.or(game.league.as_ref()) {
        for (index, standing) in league.sorted_standings().into_iter().enumerate() {
            standings_by_team.insert(
                standing.team_id.clone(),
                (
                    (index + 1) as u32,
                    standing.points,
                    standing.played,
                    standing.won,
                ),
            );
        }
    }

    game.managers
        .iter()
        .filter_map(|manager| {
            let team_id = manager.team_id.clone()?;
            if let Some(team_ids) = &scope
                && !team_ids.contains(&team_id)
            {
                return None;
            }
            let team = game.teams.iter().find(|team| team.id == team_id)?;
            let (league_position, points, matches_played, wins) =
                if let Some((league_position, points, matches_played, wins)) =
                    standings_by_team.get(&team_id)
                {
                    (*league_position, *points, *matches_played, *wins)
                } else {
                    let latest_record = team.history.iter().max_by_key(|record| record.season)?;
                    let points = latest_record.won * 3 + latest_record.drawn;
                    (
                        latest_record.league_position,
                        points,
                        latest_record.played,
                        latest_record.won,
                    )
                };
            let win_rate =
                (matches_played > 0).then(|| f64::from(wins) / f64::from(matches_played) * 100.0);

            Some(ManagerAwardContext {
                manager,
                team_id,
                team_name: team.name.clone(),
                league_position,
                points,
                win_rate,
            })
        })
        .collect()
}

fn top_manager_awards(contexts: &[ManagerAwardContext<'_>]) -> Vec<ManagerAwardEntry> {
    let mut awards: Vec<_> = contexts.iter().map(manager_award_entry).collect();

    awards.sort_by(|left, right| {
        let left_position = contexts
            .iter()
            .find(|context| context.manager.id == left.manager_id)
            .map(|context| context.league_position)
            .unwrap_or(u32::MAX);
        let right_position = contexts
            .iter()
            .find(|context| context.manager.id == right.manager_id)
            .map(|context| context.league_position)
            .unwrap_or(u32::MAX);

        left_position
            .cmp(&right_position)
            .then_with(|| {
                right
                    .value
                    .partial_cmp(&left.value)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .then_with(|| {
                right
                    .win_rate
                    .unwrap_or_default()
                    .partial_cmp(&left.win_rate.unwrap_or_default())
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .then_with(|| left.manager_name.cmp(&right.manager_name))
    });
    awards.truncate(5);
    awards
}

fn top_awards<'a, F, G>(
    contexts: &[PlayerAwardContext<'a>],
    include: F,
    value: G,
) -> Vec<AwardEntry>
where
    F: Fn(&PlayerAwardContext<'a>) -> bool,
    G: Fn(&PlayerAwardContext<'a>) -> f64,
{
    let mut awards: Vec<_> = contexts
        .iter()
        .filter(|context| include(context))
        .map(|context| award_entry(context, value(context)))
        .collect();

    awards.sort_by(|a, b| {
        b.value
            .partial_cmp(&a.value)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    awards.truncate(5);
    awards
}

/// Compute current season award standings from player stats, across the whole
/// game world (legacy behaviour, used for transfers).
pub fn compute_season_awards(game: &Game) -> SeasonAwards {
    compute_awards(game, None)
}

/// The season's awards as the awards screen shows them: the race within the division the user
/// follows (`end_of_season::user_division`), and none for a manager who follows no league (one
/// who has never had a club).
pub fn user_division_season_awards(game: &Game) -> SeasonAwards {
    match crate::end_of_season::user_division(game) {
        Some(division) => compute_division_season_awards(game, division),
        None => SeasonAwards::default(),
    }
}

/// Compute award standings from a division's league matches, including players who have
/// since left it. Its manager award ranks the participating clubs by that division's table.
pub fn compute_division_season_awards(game: &Game, division: &League) -> SeasonAwards {
    compute_awards(game, Some(division))
}

/// The awards of a league whose season is over, for its record and for the season-end screen and
/// news alike. During the season the awards screen shows `compute_division_season_awards`, the
/// current leaders.
///
/// A league whose season was partly scoreline-only has no player awards: nobody was credited with
/// those matches, so its stats leave part of the season out. Its manager award rests on the
/// table, which has every result.
pub(crate) fn final_season_awards(game: &Game, league: &League) -> SeasonAwards {
    let awards = compute_division_season_awards(game, league);
    if is_partly_scoreline_only(league) {
        SeasonAwards {
            manager_of_season: awards.manager_of_season,
            ..SeasonAwards::default()
        }
    } else {
        awards
    }
}

/// The most matchdays of a season a league can have missed matches on and still name player awards.
const MISSED_MATCHDAYS_ALLOWED: usize = 1;

/// Whether part of `league`'s season was given scores and never played: before the career began, or
/// in a build that settled the leagues nobody followed that way, which left no reason.
///
/// An odd match in a season that was played costs the league nothing (maintainer ruling, 23 Dec
/// 2026): one a side could not be fielded for, or one missed on its day. A league that missed
/// matches on more than [`MISSED_MATCHDAYS_ALLOWED`] matchdays lost weeks of its season (#608), and
/// that counts, whichever loads settled them.
fn is_partly_scoreline_only(league: &League) -> bool {
    let mut missed_matchdays = HashSet::new();
    for fixture in &league.fixtures {
        let Some(result) = fixture
            .result
            .as_ref()
            .filter(|result| fixture.counts_for_league_standings() && result.report.is_none())
        else {
            continue;
        };
        match result.unplayed {
            None | Some(UnplayedReason::BeforeTheCareer) => return true,
            Some(UnplayedReason::MissedDay) => {
                missed_matchdays.insert(fixture.matchday);
            }
            Some(UnplayedReason::NoSideToField) => {}
        }
    }
    missed_matchdays.len() > MISSED_MATCHDAYS_ALLOWED
}

fn compute_awards(game: &Game, division: Option<&League>) -> SeasonAwards {
    let contexts = build_player_award_contexts(game, division);
    let manager_contexts = build_manager_award_contexts(game, division);

    // Golden Boot — top scorers
    let golden_boot = top_awards(
        &contexts,
        |context| context.stats.goals > 0,
        |context| context.stats.goals as f64,
    );

    // Assist King
    let assist_king = top_awards(
        &contexts,
        |context| context.stats.assists > 0,
        |context| context.stats.assists as f64,
    );

    // Player of the Year — best avg rating over a real share of the season
    let player_of_year = top_awards(
        &contexts,
        |context| context.has_rated_share_of_season(PLAYER_OF_YEAR_MIN_RATED_MATCHES),
        |context| context.stats.avg_rating as f64,
    );

    // Clean Sheet King — GKs only
    let clean_sheet_king = top_awards(
        &contexts,
        |context| *context.position == Position::Goalkeeper && context.stats.clean_sheets > 0,
        |context| context.stats.clean_sheets as f64,
    );

    // Most Appearances
    let most_appearances = top_awards(
        &contexts,
        |_| true,
        |context| context.stats.appearances as f64,
    );

    // Young Player of the Year — age <= 21, best avg rating over the same share
    let young_player = top_awards(
        &contexts,
        |context| {
            context.age <= 21 && context.has_rated_share_of_season(YOUNG_PLAYER_MIN_RATED_MATCHES)
        },
        |context| context.stats.avg_rating as f64,
    );
    let manager_of_season = top_manager_awards(&manager_contexts);

    SeasonAwards {
        golden_boot,
        assist_king,
        player_of_year,
        clean_sheet_king,
        most_appearances,
        young_player,
        manager_of_season,
    }
}

#[cfg(test)]
mod tests {
    use super::{compute_division_season_awards, compute_season_awards};
    use chrono::{TimeZone, Utc};
    use domain::league::{Fixture, FixtureStatus, League};
    use domain::manager::{Manager, ManagerCareerStats};
    use domain::player::{CareerEntry, Player, PlayerAttributes, PlayerSeasonStats, Position};
    use domain::team::Team;

    use crate::clock::GameClock;
    use crate::game::Game;

    fn default_attrs() -> PlayerAttributes {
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
        }
    }

    fn make_team(id: &str, name: &str) -> Team {
        Team::new(
            id.to_string(),
            name.to_string(),
            name.to_string(),
            "England".to_string(),
            "Testville".to_string(),
            "Test Ground".to_string(),
            20_000,
        )
    }

    fn make_player(
        id: &str,
        name: &str,
        team_id: Option<&str>,
        position: Position,
        dob: &str,
        stats: PlayerSeasonStats,
    ) -> Player {
        let mut player = Player::new(
            id.to_string(),
            name.to_string(),
            name.to_string(),
            dob.to_string(),
            "England".to_string(),
            position,
            default_attrs(),
        );
        player.team_id = team_id.map(str::to_string);
        // The default test division has an empty id.
        player
            .league_stats_by_competition
            .insert(String::new(), stats.clone());
        player.stats = stats;
        player
    }

    fn make_game(players: Vec<Player>, teams: Vec<Team>) -> Game {
        let clock = GameClock::new(Utc.with_ymd_and_hms(2025, 6, 15, 12, 0, 0).unwrap());
        let manager = Manager::new(
            "mgr1".to_string(),
            "Alex".to_string(),
            "Manager".to_string(),
            "1980-01-01".to_string(),
            "England".to_string(),
        );

        Game::new(clock, manager, teams, players, vec![], vec![])
    }

    fn make_manager(id: &str, first_name: &str, last_name: &str, team_id: Option<&str>) -> Manager {
        let mut manager = Manager::new(
            id.to_string(),
            first_name.to_string(),
            last_name.to_string(),
            "1980-01-01".to_string(),
            "England".to_string(),
        );
        manager.team_id = team_id.map(str::to_string);
        manager.career_stats = ManagerCareerStats {
            matches_managed: 38,
            wins: 25,
            draws: 8,
            losses: 5,
            trophies: 1,
            best_finish: Some(1),
        };
        manager
    }

    /// Given players with matches in different divisions, when one division ranks awards,
    /// then only its own match records count and its participating managers are eligible.
    #[test]
    fn division_awards_only_consider_matches_played_in_the_division() {
        let team1 = make_team("team1", "Alpha FC");
        let team2 = make_team("team2", "Beta FC");
        let mut players = vec![
            make_player(
                "p1",
                "Division Scorer",
                Some("team1"),
                Position::Forward,
                "2000-01-01",
                PlayerSeasonStats {
                    appearances: 8,
                    goals: 10,
                    ..PlayerSeasonStats::default()
                },
            ),
            make_player(
                "p2",
                "Foreign Scorer",
                Some("team2"),
                Position::Forward,
                "2000-01-01",
                PlayerSeasonStats {
                    appearances: 8,
                    goals: 25,
                    ..PlayerSeasonStats::default()
                },
            ),
        ];
        for (player, competition_id) in players.iter_mut().zip(["div1", "div2"]) {
            player.league_stats_by_competition =
                [(competition_id.to_string(), player.stats.clone())].into();
        }
        let mut game = make_game(players, vec![team1, team2]);
        game.managers
            .push(make_manager("m1", "Division", "Boss", Some("team1")));
        game.managers
            .push(make_manager("m2", "Foreign", "Boss", Some("team2")));

        let division = League::new(
            "div1".to_string(),
            "Division One".to_string(),
            2025,
            &["team1".to_string()],
        );

        let awards = compute_division_season_awards(&game, &division);

        assert_eq!(
            awards.golden_boot.first().map(|e| e.player_id.as_str()),
            Some("p1"),
            "only the division's own scorer is eligible"
        );
        assert!(awards.golden_boot.iter().all(|e| e.team_id == "team1"));
        assert_eq!(
            awards
                .manager_of_season
                .iter()
                .map(|e| e.manager_id.as_str())
                .collect::<Vec<_>>(),
            vec!["m1"],
            "manager award is scoped to the division, and its own manager is in it"
        );

        // The unscoped computation still sees the whole world.
        let global = compute_season_awards(&game);
        assert_eq!(
            global.golden_boot.first().map(|e| e.player_id.as_str()),
            Some("p2")
        );
    }

    #[test]
    fn golden_boot_is_sorted_descending_and_limited_to_top_five() {
        let team = make_team("team1", "Test FC");
        let mut players = vec![
            make_player(
                "p1",
                "Player 1",
                Some("team1"),
                Position::Forward,
                "2000-01-01",
                PlayerSeasonStats {
                    appearances: 8,
                    goals: 4,
                    ..PlayerSeasonStats::default()
                },
            ),
            make_player(
                "p2",
                "Player 2",
                Some("team1"),
                Position::Forward,
                "2000-01-01",
                PlayerSeasonStats {
                    appearances: 8,
                    goals: 6,
                    ..PlayerSeasonStats::default()
                },
            ),
            make_player(
                "p3",
                "Player 3",
                Some("team1"),
                Position::Forward,
                "2000-01-01",
                PlayerSeasonStats {
                    appearances: 8,
                    goals: 1,
                    ..PlayerSeasonStats::default()
                },
            ),
            make_player(
                "p4",
                "Player 4",
                Some("team1"),
                Position::Forward,
                "2000-01-01",
                PlayerSeasonStats {
                    appearances: 8,
                    goals: 5,
                    ..PlayerSeasonStats::default()
                },
            ),
            make_player(
                "p5",
                "Player 5",
                Some("team1"),
                Position::Forward,
                "2000-01-01",
                PlayerSeasonStats {
                    appearances: 8,
                    goals: 2,
                    ..PlayerSeasonStats::default()
                },
            ),
            make_player(
                "p6",
                "Player 6",
                Some("team1"),
                Position::Forward,
                "2000-01-01",
                PlayerSeasonStats {
                    appearances: 8,
                    goals: 3,
                    ..PlayerSeasonStats::default()
                },
            ),
        ];
        players.push(make_player(
            "p7",
            "Zero Apps",
            Some("team1"),
            Position::Forward,
            "2000-01-01",
            PlayerSeasonStats {
                appearances: 0,
                goals: 99,
                ..PlayerSeasonStats::default()
            },
        ));

        let awards = compute_season_awards(&make_game(players, vec![team]));

        let top_ids: Vec<_> = awards
            .golden_boot
            .iter()
            .map(|entry| entry.player_id.as_str())
            .collect();
        assert_eq!(top_ids, vec!["p2", "p4", "p1", "p6", "p5"]);
        assert_eq!(awards.golden_boot.len(), 5);
        assert!(
            awards
                .golden_boot
                .iter()
                .all(|entry| entry.player_name != "Zero Apps")
        );
    }

    #[test]
    fn player_of_year_and_young_player_apply_their_thresholds_and_age_rules() {
        let team = make_team("team1", "Test FC");
        let players = vec![
            make_player(
                "older-star",
                "Older Star",
                Some("team1"),
                Position::Midfielder,
                "2001-02-10",
                PlayerSeasonStats {
                    appearances: 6,
                    rated_appearances: 6,
                    avg_rating: 8.4,
                    ..PlayerSeasonStats::default()
                },
            ),
            make_player(
                "young-eligible",
                "Young Eligible",
                Some("team1"),
                Position::Forward,
                "2004-06-15",
                PlayerSeasonStats {
                    appearances: 5,
                    rated_appearances: 5,
                    avg_rating: 7.8,
                    ..PlayerSeasonStats::default()
                },
            ),
            make_player(
                "young-four-apps",
                "Young Four Apps",
                Some("team1"),
                Position::Forward,
                "2004-09-10",
                PlayerSeasonStats {
                    appearances: 4,
                    rated_appearances: 4,
                    avg_rating: 9.0,
                    ..PlayerSeasonStats::default()
                },
            ),
            make_player(
                "young-low-apps",
                "Young Low Apps",
                Some("team1"),
                Position::Forward,
                "2005-03-10",
                PlayerSeasonStats {
                    appearances: 2,
                    rated_appearances: 2,
                    avg_rating: 9.5,
                    ..PlayerSeasonStats::default()
                },
            ),
            make_player(
                "invalid-dob",
                "Invalid DOB",
                Some("team1"),
                Position::Midfielder,
                "unknown",
                PlayerSeasonStats {
                    appearances: 6,
                    rated_appearances: 6,
                    avg_rating: 8.1,
                    ..PlayerSeasonStats::default()
                },
            ),
        ];

        let awards = compute_season_awards(&make_game(players, vec![team]));

        let player_of_year_ids: Vec<_> = awards
            .player_of_year
            .iter()
            .map(|entry| entry.player_id.as_str())
            .collect();
        assert_eq!(
            player_of_year_ids,
            vec!["older-star", "invalid-dob", "young-eligible"]
        );

        let young_player_ids: Vec<_> = awards
            .young_player
            .iter()
            .map(|entry| entry.player_id.as_str())
            .collect();
        assert_eq!(young_player_ids, vec!["young-four-apps", "young-eligible"]);
    }

    fn standing_after(team_id: &str, played: u32) -> domain::league::StandingEntry {
        let mut standing = domain::league::StandingEntry::new(team_id.to_string());
        standing.played = played;
        standing
    }

    fn rated_player(id: &str, dob: &str, rated_appearances: u32, avg_rating: f32) -> Player {
        make_player(
            id,
            id,
            Some("team1"),
            Position::Forward,
            dob,
            PlayerSeasonStats {
                appearances: rated_appearances,
                rated_appearances,
                avg_rating,
                ..PlayerSeasonStats::default()
            },
        )
    }

    fn division_awards(players: Vec<Player>, club_played: u32) -> super::SeasonAwards {
        let game = make_game(players, vec![make_team("team1", "Test FC")]);
        let division = League {
            standings: vec![standing_after("team1", club_played)],
            ..Default::default()
        };
        compute_division_season_awards(&game, &division)
    }

    /// Given six rated matches in A and fourteen in B during twenty-match seasons,
    /// when both divisions rank a young transferred player, then only B qualifies him,
    /// using B's rating rather than his whole-season rating.
    #[test]
    fn rating_awards_use_the_rated_appearances_and_average_from_that_competition() {
        let player = make_player(
            "traveller",
            "Traveller",
            Some("team2"),
            Position::Forward,
            "2006-01-01",
            PlayerSeasonStats {
                appearances: 20,
                rated_appearances: 20,
                avg_rating: 8.0,
                ..Default::default()
            },
        );
        let mut value = serde_json::to_value(player).unwrap();
        value["league_stats_by_competition"] = serde_json::json!({
            "a": PlayerSeasonStats { appearances: 6, rated_appearances: 6, avg_rating: 9.0, ..Default::default() },
            "b": PlayerSeasonStats { appearances: 14, rated_appearances: 14, avg_rating: 6.5, ..Default::default() }
        });
        let game = make_game(
            vec![serde_json::from_value(value).unwrap()],
            vec![make_team("team1", "A FC"), make_team("team2", "B FC")],
        );
        let division = |id: &str, club: &str| League {
            id: id.into(),
            participant_ids: vec![club.into()],
            standings: vec![standing_after(club, 20)],
            ..Default::default()
        };

        let awards_b = compute_division_season_awards(&game, &division("b", "team2"));
        assert_eq!(awards_b.player_of_year[0].value, 6.5);
        assert_eq!(awards_b.young_player[0].value, 6.5);
        let awards_a = compute_division_season_awards(&game, &division("a", "team1"));
        assert!(awards_a.player_of_year.is_empty());
        assert!(awards_a.young_player.is_empty());
    }

    /// Given a 38-match season and a forward who was brilliant in six matches,
    /// when awards are computed, then the regular starter wins Player of the Year.
    #[test]
    fn a_six_match_forward_cannot_win_player_of_the_year() {
        let cameo_star = rated_player("cameo-star", "1998-01-01", 6, 8.7);
        let regular = rated_player("regular", "1998-01-01", 35, 7.2);

        let awards = division_awards(vec![cameo_star, regular], 38);

        let ids: Vec<_> = awards
            .player_of_year
            .iter()
            .map(|e| e.player_id.as_str())
            .collect();
        assert_eq!(ids, vec!["regular"]);
    }

    /// Given a 38-match season, when a player has exactly half the club's matches rated
    /// and another one fewer, then only the first is eligible.
    #[test]
    fn half_of_the_clubs_matches_is_the_player_of_the_year_line() {
        let on_the_line = rated_player("on-the-line", "1998-01-01", 19, 7.0);
        let just_short = rated_player("just-short", "1998-01-01", 18, 9.0);

        let awards = division_awards(vec![on_the_line, just_short], 38);

        let ids: Vec<_> = awards
            .player_of_year
            .iter()
            .map(|e| e.player_id.as_str())
            .collect();
        assert_eq!(ids, vec!["on-the-line"]);
    }

    /// Given a world-wide ranking and a club that sits in a league and a short cup table, when
    /// awards are computed without a division, then its league matches set the threshold.
    #[test]
    fn world_awards_measure_a_club_by_its_league_matches() {
        let mut game = make_game(
            vec![
                rated_player("cameo-star", "1998-01-01", 6, 8.7),
                rated_player("regular", "1998-01-01", 35, 7.2),
            ],
            vec![make_team("team1", "Test FC")],
        );
        game.competitions = vec![
            League {
                standings: vec![standing_after("team1", 38)],
                ..Default::default()
            },
            League {
                standings: vec![standing_after("team1", 6)],
                ..Default::default()
            },
        ];

        let awards = compute_season_awards(&game);

        let ids: Vec<_> = awards
            .player_of_year
            .iter()
            .map(|e| e.player_id.as_str())
            .collect();
        assert_eq!(ids, vec!["regular"]);
    }

    /// Given a player born on a leap-year 15 June who turns 22 today in a common year, when awards
    /// are computed, then he is no longer a young player (day-of-year would call him 21).
    #[test]
    fn a_player_turning_twenty_two_today_is_no_longer_young() {
        let birthday_boy = rated_player("turns-22", "2004-06-15", 30, 7.9);
        let still_21 = rated_player("still-21", "2004-06-16", 30, 7.0);
        let mut game = make_game(
            vec![birthday_boy, still_21],
            vec![make_team("team1", "Test FC")],
        );
        game.clock = GameClock::new(Utc.with_ymd_and_hms(2026, 6, 15, 12, 0, 0).unwrap());

        let awards = compute_season_awards(&game);

        let ids: Vec<_> = awards
            .young_player
            .iter()
            .map(|e| e.player_id.as_str())
            .collect();
        assert_eq!(ids, vec!["still-21"]);
    }

    /// Given a stale legacy league mirror that disagrees with the competitions, when world awards
    /// are computed, then the competitions are the source of the club's matches played.
    #[test]
    fn world_awards_ignore_a_stale_legacy_league_mirror() {
        let mut game = make_game(
            vec![rated_player("regular", "1998-01-01", 19, 7.2)],
            vec![make_team("team1", "Test FC")],
        );
        game.competitions = vec![League {
            standings: vec![standing_after("team1", 38)],
            ..Default::default()
        }];
        game.league = Some(League {
            standings: vec![standing_after("team1", 60)],
            ..Default::default()
        });

        let awards = compute_season_awards(&game);

        assert_eq!(
            awards.player_of_year.len(),
            1,
            "19 of 38 is half the season"
        );
    }

    /// Given a club with no table anywhere, when world awards are computed, then the
    /// absolute floor is all that is asked of its players.
    #[test]
    fn a_club_without_a_table_falls_back_to_the_floor() {
        let game = make_game(
            vec![rated_player("tableless", "1998-01-01", 5, 7.0)],
            vec![make_team("team1", "Test FC")],
        );

        let awards = compute_season_awards(&game);

        assert_eq!(awards.player_of_year.len(), 1);
    }

    /// Given a season so short that half the matches is under the absolute floor,
    /// when awards are computed, then the floor decides.
    #[test]
    fn a_short_season_keeps_the_absolute_floor() {
        let at_floor = rated_player("at-floor", "1998-01-01", 5, 7.0);
        let under_floor = rated_player("under-floor", "1998-01-01", 4, 9.0);

        let awards = division_awards(vec![at_floor, under_floor], 6);

        let ids: Vec<_> = awards
            .player_of_year
            .iter()
            .map(|e| e.player_id.as_str())
            .collect();
        assert_eq!(ids, vec!["at-floor"]);
    }

    /// Given a young forward with a few brilliant matches, when awards are computed in a
    /// full season, then Young Player of the Year needs the same share of matches.
    #[test]
    fn young_player_of_the_year_needs_the_same_share_of_matches() {
        let cameo_prospect = rated_player("cameo-prospect", "2006-01-01", 3, 9.0);
        let regular_prospect = rated_player("regular-prospect", "2006-01-01", 25, 6.8);

        let awards = division_awards(vec![cameo_prospect, regular_prospect], 38);

        let ids: Vec<_> = awards
            .young_player
            .iter()
            .map(|e| e.player_id.as_str())
            .collect();
        assert_eq!(ids, vec!["regular-prospect"]);
    }

    /// Given a player with many appearances but few of them rated, when awards are computed,
    /// then only the rated ones count towards the threshold.
    #[test]
    fn unrated_appearances_do_not_count_towards_the_threshold() {
        let mut mostly_unrated = rated_player("mostly-unrated", "1998-01-01", 3, 8.9);
        mostly_unrated.stats.appearances = 30;
        mostly_unrated
            .league_stats_by_competition
            .get_mut("")
            .unwrap()
            .appearances = 30;

        let awards = division_awards(vec![mostly_unrated], 38);

        assert!(awards.player_of_year.is_empty());
    }

    #[test]
    fn archived_retirees_are_excluded_from_award_tables() {
        let team = make_team("team1", "Test FC");
        let mut retired_star = make_player(
            "retired-star",
            "Retired Star",
            Some("team1"),
            Position::Forward,
            "1990-01-01",
            PlayerSeasonStats {
                appearances: 30,
                goals: 25,
                rated_appearances: 30,
                avg_rating: 8.5,
                ..PlayerSeasonStats::default()
            },
        );
        retired_star.retired = true;
        let archived_star =
            domain::retired_player::RetiredPlayer::from_player(&retired_star, "2025-06-01", 2024);

        let active_player = make_player(
            "active-star",
            "Active Star",
            Some("team1"),
            Position::Forward,
            "2000-01-01",
            PlayerSeasonStats {
                appearances: 28,
                goals: 18,
                rated_appearances: 28,
                avg_rating: 7.8,
                ..PlayerSeasonStats::default()
            },
        );

        let mut game = make_game(vec![active_player], vec![team]);
        game.retired_players.push(archived_star);
        let awards = compute_season_awards(&game);

        assert_eq!(awards.golden_boot[0].player_id, "active-star");
        assert_eq!(awards.player_of_year[0].player_id, "active-star");
        assert!(
            awards
                .golden_boot
                .iter()
                .all(|entry| entry.player_id != "retired-star")
        );
    }

    #[test]
    fn manager_of_season_prefers_title_winning_manager() {
        let mut alpha = make_team("team1", "Alpha FC");
        alpha.history.push(domain::team::TeamSeasonRecord {
            season: 2025,
            league_position: 1,
            played: 38,
            won: 25,
            drawn: 8,
            lost: 5,
            goals_for: 72,
            goals_against: 30,
            competition_id: String::new(),
        });
        alpha.manager_id = Some("mgr1".to_string());

        let mut beta = make_team("team2", "Beta FC");
        beta.history.push(domain::team::TeamSeasonRecord {
            season: 2025,
            league_position: 2,
            played: 38,
            won: 22,
            drawn: 9,
            lost: 7,
            goals_for: 65,
            goals_against: 35,
            competition_id: String::new(),
        });
        beta.manager_id = Some("mgr2".to_string());

        let mut game = make_game(vec![], vec![alpha, beta]);
        game.managers = vec![
            make_manager("mgr1", "Alex", "Winner", Some("team1")),
            make_manager("mgr2", "Ben", "Runner", Some("team2")),
        ];
        game.manager = game.managers[0].clone();

        let awards = compute_season_awards(&game);

        assert_eq!(awards.manager_of_season[0].manager_name, "Alex Winner");
        assert_eq!(awards.manager_of_season[0].team_name, "Alpha FC");
        assert_eq!(
            awards.manager_of_season[0].value, 83.0,
            "25 wins and 8 draws"
        );
    }

    fn team_with_season(id: &str, name: &str, place: u32, won: u32, drawn: u32) -> Team {
        let mut team = make_team(id, name);
        team.history.push(domain::team::TeamSeasonRecord {
            season: 2025,
            league_position: place,
            played: 38,
            won,
            drawn,
            lost: 38 - won - drawn,
            goals_for: 50,
            goals_against: 40,
            competition_id: String::new(),
        });
        team
    }

    fn manager_ids(awards: &super::SeasonAwards) -> Vec<&str> {
        awards
            .manager_of_season
            .iter()
            .map(|entry| entry.manager_id.as_str())
            .collect()
    }

    /// Given two clubs with no table this season, read from their records: Alpha first on 60
    ///       points, Beta second on 70 in another league
    /// When the world's manager of the season is ranked
    /// Then Alpha's manager comes first: finishing place outranks points
    #[test]
    fn world_manager_award_ranks_by_finishing_place_before_points() {
        let mut game = make_game(
            vec![],
            vec![
                team_with_season("alpha", "Alpha FC", 1, 18, 6),
                team_with_season("beta", "Beta FC", 2, 22, 4),
            ],
        );
        game.managers = vec![
            make_manager("m-alpha", "Ann", "Alpha", Some("alpha")),
            make_manager("m-beta", "Bo", "Beta", Some("beta")),
        ];

        let awards = compute_season_awards(&game);

        assert_eq!(manager_ids(&awards), vec!["m-alpha", "m-beta"]);
    }

    /// Given the league mirror's table, A first and B second, and a club C outside it whose
    ///       record says it won its own league on fewer points than B
    /// When the world's manager of the season is ranked
    /// Then the two champions come first, A on more points ahead of C, and then B: a place in
    ///      the mirror's table counts from 1, like every other league's
    #[test]
    fn a_mirror_league_champion_ties_with_other_leagues_champions_on_place() {
        let mut game = make_game(
            vec![],
            vec![
                make_team("a", "A FC"),
                make_team("b", "B FC"),
                team_with_season("c", "C FC", 1, 10, 0),
            ],
        );
        let mut league = League::new(
            "mirror".to_string(),
            "Mirror League".to_string(),
            2025,
            &["a".to_string(), "b".to_string()],
        );
        league.standings = vec![
            domain::league::StandingEntry {
                team_id: "a".to_string(),
                played: 20,
                won: 16,
                drawn: 2,
                lost: 2,
                points: 50,
                ..domain::league::StandingEntry::new("a".to_string())
            },
            domain::league::StandingEntry {
                team_id: "b".to_string(),
                played: 20,
                won: 13,
                drawn: 1,
                lost: 6,
                points: 40,
                ..domain::league::StandingEntry::new("b".to_string())
            },
        ];
        game.league = Some(league);
        game.managers = vec![
            make_manager("m-a", "Ana", "A", Some("a")),
            make_manager("m-b", "Ben", "B", Some("b")),
            make_manager("m-c", "Cy", "C", Some("c")),
        ];

        let awards = compute_season_awards(&game);

        assert_eq!(manager_ids(&awards), vec!["m-a", "m-c", "m-b"]);
    }

    /// Given a club yet to play, when the award is recorded, then neither copy invents a rate.
    #[test]
    fn an_unplayed_season_has_no_win_rate_in_the_race_or_archive() {
        let mut game = make_game(vec![], vec![make_team("a", "Alpha")]);
        game.managers = vec![make_manager("m", "Alex", "Boss", Some("a"))];
        game.league = Some(League::new(
            "league".into(),
            "League".into(),
            1,
            &["a".into()],
        ));
        let awards = compute_season_awards(&game);
        assert_eq!(awards.manager_of_season[0].win_rate, None);
        assert_eq!(
            awards.winners(1, None).manager_of_season.unwrap().win_rate,
            None
        );
    }

    #[test]
    fn manager_of_season_uses_current_season_win_rate() {
        let mut alpha = make_team("team1", "Alpha FC");
        alpha.history.push(domain::team::TeamSeasonRecord {
            season: 2025,
            league_position: 1,
            played: 20,
            won: 10,
            drawn: 5,
            lost: 5,
            goals_for: 30,
            goals_against: 18,
            competition_id: String::new(),
        });
        alpha.manager_id = Some("mgr1".to_string());

        let mut game = make_game(vec![], vec![alpha]);
        let mut manager = make_manager("mgr1", "Alex", "Winner", Some("team1"));
        manager.career_stats = ManagerCareerStats {
            matches_managed: 120,
            wins: 90,
            draws: 15,
            losses: 15,
            trophies: 3,
            best_finish: Some(1),
        };
        game.managers = vec![manager.clone()];
        game.manager = manager;

        let awards = compute_season_awards(&game);

        assert_eq!(awards.manager_of_season[0].win_rate, Some(50.0));
    }

    #[test]
    fn clean_sheet_king_only_counts_goalkeepers_and_uses_free_agent_fallback() {
        let team = make_team("team1", "Test FC");
        let players = vec![
            make_player(
                "team-gk",
                "Team Keeper",
                Some("team1"),
                Position::Goalkeeper,
                "1998-01-01",
                PlayerSeasonStats {
                    appearances: 10,
                    clean_sheets: 8,
                    ..PlayerSeasonStats::default()
                },
            ),
            make_player(
                "free-agent-gk",
                "Free Agent Keeper",
                None,
                Position::Goalkeeper,
                "1996-01-01",
                PlayerSeasonStats {
                    appearances: 9,
                    clean_sheets: 9,
                    ..PlayerSeasonStats::default()
                },
            ),
            make_player(
                "defender",
                "Defender",
                Some("team1"),
                Position::Defender,
                "1999-01-01",
                PlayerSeasonStats {
                    appearances: 12,
                    clean_sheets: 12,
                    ..PlayerSeasonStats::default()
                },
            ),
        ];

        let awards = compute_season_awards(&make_game(players, vec![team]));

        assert_eq!(awards.clean_sheet_king.len(), 2);
        assert_eq!(awards.clean_sheet_king[0].player_id, "free-agent-gk");
        assert_eq!(awards.clean_sheet_king[0].team_id, "");
        assert_eq!(awards.clean_sheet_king[0].team_name, "");
        assert!(
            awards
                .clean_sheet_king
                .iter()
                .all(|entry| entry.player_id != "defender")
        );
    }
    /// Given two forwards, one who scored four and one who played all season without scoring
    /// When the golden boot and the assist king are ranked
    /// Then only the scorer is in the golden boot, and only the forward with an assist is in the
    ///      assist king: a season without one is no claim to either
    #[test]
    fn scoring_and_assist_awards_exclude_players_without_one() {
        let forward = |id: &str, goals: u32, assists: u32| {
            make_player(
                id,
                id,
                Some("team1"),
                Position::Forward,
                "1998-01-01",
                PlayerSeasonStats {
                    appearances: 20,
                    goals,
                    assists,
                    ..PlayerSeasonStats::default()
                },
            )
        };
        let game = make_game(
            vec![forward("scorer", 4, 0), forward("provider", 0, 3)],
            vec![make_team("team1", "Test FC")],
        );

        let awards = compute_season_awards(&game);

        let ids = |entries: &[super::AwardEntry]| -> Vec<String> {
            entries
                .iter()
                .map(|entry| entry.player_id.clone())
                .collect()
        };
        assert_eq!(
            (ids(&awards.golden_boot), ids(&awards.assist_king)),
            (vec!["scorer".to_string()], vec!["provider".to_string()])
        );
    }

    /// Given a regular goalkeeper who kept no clean sheet all season, and one who kept three
    /// When the clean sheet king is ranked
    /// Then only the keeper with a clean sheet is listed: none is no claim to the award
    #[test]
    fn clean_sheet_king_excludes_goalkeepers_without_a_clean_sheet() {
        let keeper = |id: &str, clean_sheets: u32| {
            make_player(
                id,
                id,
                Some("team1"),
                Position::Goalkeeper,
                "1998-01-01",
                PlayerSeasonStats {
                    appearances: 20,
                    clean_sheets,
                    ..PlayerSeasonStats::default()
                },
            )
        };
        let game = make_game(
            vec![keeper("blank", 0), keeper("three", 3)],
            vec![make_team("team1", "Test FC")],
        );

        let awards = compute_season_awards(&game);

        assert_eq!(
            awards
                .clean_sheet_king
                .iter()
                .map(|entry| entry.player_id.as_str())
                .collect::<Vec<_>>(),
            vec!["three"]
        );
    }

    /// Given unrated player seasons, when world and division awards are computed,
    /// then both rating awards are absent and counting awards survive.
    #[test]
    fn unrated_seasons_keep_counting_awards_without_rating_awards() {
        let players = vec![
            make_player(
                "scorer",
                "Scorer",
                Some("team1"),
                Position::Forward,
                "2006-01-01",
                PlayerSeasonStats {
                    appearances: 10,
                    goals: 4,
                    assists: 3,
                    ..Default::default()
                },
            ),
            make_player(
                "keeper",
                "Keeper",
                Some("team1"),
                Position::Goalkeeper,
                "1995-01-01",
                PlayerSeasonStats {
                    appearances: 10,
                    clean_sheets: 5,
                    ..Default::default()
                },
            ),
        ];
        let game = make_game(players, vec![make_team("team1", "One FC")]);
        let division = League {
            standings: vec![domain::league::StandingEntry::new("team1".to_string())],
            ..Default::default()
        };
        for awards in [
            compute_season_awards(&game),
            compute_division_season_awards(&game, &division),
        ] {
            assert!(awards.player_of_year.is_empty());
            assert!(awards.young_player.is_empty());
            assert_eq!(awards.golden_boot[0].player_id, "scorer");
            assert_eq!(awards.assist_king[0].player_id, "scorer");
            assert_eq!(awards.clean_sheet_king[0].player_id, "keeper");
            assert_eq!(awards.most_appearances.len(), 2);
        }
    }

    /// Given a non-finite imported average, when world or division awards are computed,
    /// then the unavailable rating cannot win either rating award.
    #[test]
    fn non_finite_unrated_averages_cannot_win_rating_awards() {
        let player = make_player(
            "invalid",
            "Invalid",
            Some("team1"),
            Position::Forward,
            "2006-01-01",
            PlayerSeasonStats {
                appearances: 10,
                avg_rating: f32::INFINITY,
                ..Default::default()
            },
        );
        let game = make_game(vec![player], vec![make_team("team1", "One FC")]);
        let division = League {
            standings: vec![domain::league::StandingEntry::new("team1".to_string())],
            ..Default::default()
        };
        for awards in [
            compute_season_awards(&game),
            compute_division_season_awards(&game, &division),
        ] {
            assert!(awards.player_of_year.is_empty());
            assert!(awards.young_player.is_empty());
        }
    }
    /// Given nine rated appearances for an 18-match club and another club on 20 matches,
    /// when the player leaves the division, then his former club still supplies the threshold.
    #[test]
    fn a_departed_players_rating_eligibility_uses_his_former_clubs_matches() {
        use domain::player::{PlayerMovementEntry, PlayerMovementKind};
        let player = rated_player("departed", "2006-01-01", 9, 7.5);
        let mut game = make_game(
            vec![],
            vec![
                make_team("team1", "Old FC"),
                make_team("team2", "Other FC"),
                make_team("outside", "New FC"),
            ],
        );
        let division = League {
            standings: vec![standing_after("team1", 18), standing_after("team2", 20)],
            ..Default::default()
        };
        game.players.push(player.clone());
        assert_eq!(
            compute_division_season_awards(&game, &division)
                .player_of_year
                .len(),
            1
        );
        for kind in [
            PlayerMovementKind::PermanentTransfer,
            PlayerMovementKind::LoanStart,
            PlayerMovementKind::LoanReturn,
            PlayerMovementKind::Released,
        ] {
            let mut departed = player.clone();
            let destination = if kind == PlayerMovementKind::Released {
                None
            } else {
                Some("outside".into())
            };
            departed.team_id = destination.clone();
            departed
                .record_movement(PlayerMovementEntry {
                    from_team_id: Some("team1".into()),
                    to_team_id: destination,
                    ..PlayerMovementEntry::new("2025-06-01", kind)
                })
                .unwrap();
            game.players = vec![departed];
            let awards = compute_division_season_awards(&game, &division);
            assert_eq!(
                awards.player_of_year.len(),
                1,
                "nine of his former club's 18 still qualifies"
            );
            assert_eq!(awards.young_player.len(), 1);
            let expected = if game.players[0].team_id.is_none() {
                ("", "")
            } else {
                ("team1", "Old FC")
            };
            let winner = &awards.player_of_year[0];
            assert_eq!(
                (winner.team_id.as_str(), winner.team_name.as_str()),
                expected
            );
            let winner = &awards.young_player[0];
            assert_eq!(
                (winner.team_id.as_str(), winner.team_name.as_str()),
                expected
            );
        }
    }

    /// Given a leading scorer who played for two clubs in a division before leaving it,
    /// when the division's and the world's awards are computed,
    /// then the division names his last club there and the world names his current club.
    #[test]
    fn a_scorer_who_left_a_division_is_credited_to_his_last_club_there() {
        use domain::player::{PlayerMovementEntry, PlayerMovementKind};
        let mut player = make_player(
            "scorer",
            "Scorer",
            Some("team1"),
            Position::Forward,
            "2000-01-01",
            PlayerSeasonStats {
                appearances: 6,
                goals: 4,
                ..Default::default()
            },
        );
        for (date, from, to) in [
            ("2025-01-01", "team1", "team2"),
            ("2025-03-01", "team2", "transit"),
            ("2025-05-01", "transit", "outside"),
        ] {
            player
                .record_movement(PlayerMovementEntry {
                    from_team_id: Some(from.into()),
                    to_team_id: Some(to.into()),
                    ..PlayerMovementEntry::new(date, PlayerMovementKind::PermanentTransfer)
                })
                .unwrap();
            player.team_id = Some(to.into());
            if to == "team2" {
                player.stats.appearances = 12;
                player.stats.goals = 9;
                player
                    .league_stats_by_competition
                    .insert(String::new(), player.stats.clone());
            }
        }
        let game = make_game(
            vec![player],
            vec![
                make_team("team1", "First FC"),
                make_team("team2", "Last FC"),
                make_team("transit", "Transit FC"),
                make_team("outside", "New FC"),
            ],
        );
        let division = League {
            participant_ids: vec!["team1".into(), "team2".into()],
            ..Default::default()
        };
        let division_awards = compute_division_season_awards(&game, &division);
        let winner = &division_awards.golden_boot[0];
        assert_eq!(
            (
                winner.player_id.as_str(),
                winner.team_id.as_str(),
                winner.team_name.as_str(),
                winner.value
            ),
            ("scorer", "team2", "Last FC", 9.0)
        );
        let world_awards = compute_season_awards(&game);
        let winner = &world_awards.golden_boot[0];
        assert_eq!(
            (winner.team_id.as_str(), winner.team_name.as_str()),
            ("outside", "New FC")
        );
    }

    /// Given a leading scorer who left a division after moving through a club he never played for,
    /// when the division's awards are computed,
    /// then the award names the club he actually played for, not the transit club.
    #[test]
    fn a_scorer_is_not_credited_to_a_club_he_never_played_for() {
        use domain::player::{PlayerMovementEntry, PlayerMovementKind};
        let mut player = make_player(
            "scorer",
            "Scorer",
            Some("team1"),
            Position::Forward,
            "2000-01-01",
            PlayerSeasonStats {
                appearances: 12,
                goals: 9,
                ..Default::default()
            },
        );
        for (date, from, to) in [
            ("2025-04-01", "team1", "team2"),
            ("2025-05-01", "team2", "outside"),
        ] {
            player
                .record_movement(PlayerMovementEntry {
                    from_team_id: Some(from.into()),
                    to_team_id: Some(to.into()),
                    ..PlayerMovementEntry::new(date, PlayerMovementKind::PermanentTransfer)
                })
                .unwrap();
            player.team_id = Some(to.into());
        }
        let game = make_game(
            vec![player],
            vec![
                make_team("team1", "First FC"),
                make_team("team2", "Transit FC"),
                make_team("outside", "New FC"),
            ],
        );
        let division = League {
            participant_ids: vec!["team1".into(), "team2".into()],
            ..Default::default()
        };
        let awards = compute_division_season_awards(&game, &division);
        let winner = &awards.golden_boot[0];
        assert_eq!(
            (
                winner.player_id.as_str(),
                winner.team_id.as_str(),
                winner.team_name.as_str(),
                winner.value
            ),
            ("scorer", "team1", "First FC", 9.0)
        );
    }

    /// Given a leading scorer who moved within the division,
    /// when its awards are computed,
    /// then his current club in the division keeps the award.
    #[test]
    fn a_current_division_club_stays_unchanged() {
        use domain::player::{PlayerMovementEntry, PlayerMovementKind};
        let mut inside = make_player(
            "inside",
            "Inside",
            Some("team1"),
            Position::Forward,
            "2000-01-01",
            PlayerSeasonStats {
                appearances: 12,
                goals: 9,
                ..Default::default()
            },
        );
        inside
            .record_movement(PlayerMovementEntry {
                from_team_id: Some("team1".into()),
                to_team_id: Some("team2".into()),
                ..PlayerMovementEntry::new("2025-04-01", PlayerMovementKind::PermanentTransfer)
            })
            .unwrap();
        inside.team_id = Some("team2".into());
        let game = make_game(
            vec![inside],
            vec![
                make_team("team1", "First FC"),
                make_team("team2", "Last FC"),
            ],
        );
        let division = League {
            participant_ids: vec!["team1".into(), "team2".into()],
            ..Default::default()
        };
        let awards = compute_division_season_awards(&game, &division);
        let winner = &awards.golden_boot[0];
        assert_eq!(
            (winner.team_id.as_str(), winner.team_name.as_str()),
            ("team2", "Last FC")
        );
    }

    /// Given a leading scorer whose former club is unknown in a legacy record,
    /// when the division's awards are computed,
    /// then his existing attribution stays unchanged.
    #[test]
    fn a_legacy_scorers_club_without_movement_evidence_stays_unchanged() {
        let legacy = make_player(
            "legacy",
            "Legacy",
            Some("outside"),
            Position::Forward,
            "2000-01-01",
            PlayerSeasonStats {
                appearances: 12,
                goals: 9,
                ..Default::default()
            },
        );
        let game = make_game(
            vec![legacy],
            vec![
                make_team("team1", "First FC"),
                make_team("outside", "New FC"),
            ],
        );
        let division = League {
            participant_ids: vec!["team1".into()],
            ..Default::default()
        };
        let awards = compute_division_season_awards(&game, &division);
        let winner = &awards.golden_boot[0];
        assert_eq!(
            (winner.team_id.as_str(), winner.team_name.as_str()),
            ("outside", "New FC")
        );
    }
    fn legacy_scorer_with_career_row(entry: CareerEntry) -> (Game, League) {
        use domain::player::{PlayerMovementEntry, PlayerMovementKind};
        let mut player = make_player(
            "legacy",
            "Legacy",
            Some("team2"),
            Position::Forward,
            "2000-01-01",
            PlayerSeasonStats {
                appearances: 12,
                goals: 9,
                ..Default::default()
            },
        );
        player
            .record_movement(PlayerMovementEntry {
                from_team_id: Some("team2".into()),
                to_team_id: Some("outside".into()),
                ..PlayerMovementEntry::new("2025-06-01", PlayerMovementKind::PermanentTransfer)
            })
            .unwrap();
        player.team_id = Some("outside".into());
        player.career.push(entry);
        // The legacy JSON has the movement history but no stored season stints.
        let player = serde_json::from_value(serde_json::to_value(player).unwrap()).unwrap();
        let division = League {
            season: 2,
            participant_ids: vec!["team1".into(), "team2".into()],
            fixtures: vec![Fixture {
                id: "played".into(),
                home_team_id: "team1".into(),
                away_team_id: "team2".into(),
                date: "2025-05-01".into(),
                competition: domain::league::FixtureCompetition::League,
                status: FixtureStatus::Completed,
                result: Some(domain::league::MatchResult::default()),
                ..Default::default()
            }],
            ..Default::default()
        };
        let mut game = make_game(
            vec![player],
            vec![
                make_team("team1", "Old FC"),
                make_team("team2", "Last FC"),
                make_team("outside", "New FC"),
            ],
        );
        game.competitions.push(division.clone());
        game.last_season_rollover_on = Some("2025-05-20".into());
        assert!(game.players[0].season_stints.closed.is_empty());
        (game, division)
    }

    /// Given a scorer with only movement evidence for this edition and a played stint in an older edition,
    /// when the division's awards are computed,
    /// then the older stint does not replace the current league's movement fallback.
    #[test]
    fn a_dated_career_stint_before_the_edition_does_not_replace_the_movement_fallback() {
        let (game, division) = legacy_scorer_with_career_row(CareerEntry {
            season: 1,
            team_id: "team1".into(),
            appearances: 20,
            from: Some("2024-08-01".into()),
            until: Some("2024-12-01".into()),
            ..Default::default()
        });
        let awards = compute_division_season_awards(&game, &division);
        let winner = &awards.golden_boot[0];
        assert_eq!(
            (winner.team_id.as_str(), winner.team_name.as_str()),
            ("team2", "Last FC")
        );
    }

    /// Given a scorer with an undated legacy career row whose season number happens to match the last rollover,
    /// when an award is computed in a league without reliable appearance evidence,
    /// then the movement fallback is kept rather than guessing when that older stint happened.
    #[test]
    fn an_undated_legacy_career_stint_does_not_replace_the_movement_fallback() {
        let (game, division) = legacy_scorer_with_career_row(CareerEntry {
            season: 1,
            team_id: "team1".into(),
            appearances: 20,
            ..Default::default()
        });
        let awards = compute_division_season_awards(&game, &division);
        let winner = &awards.golden_boot[0];
        assert_eq!(
            (winner.team_id.as_str(), winner.team_name.as_str()),
            ("team2", "Last FC")
        );
    }
}
