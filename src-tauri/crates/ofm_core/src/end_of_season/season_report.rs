use super::{EndOfSeasonSummary, rollover_division, user_division};
use crate::game::Game;
use crate::season_awards::final_season_awards;
use domain::league::{FixtureStatus, StandingEntry};
use domain::news::NewsArticle;
use std::collections::HashSet;

pub(super) struct SeasonReport {
    pub summary: EndOfSeasonSummary,
    pub user_team_id: String,
    pub user_standing: Option<StandingEntry>,
    pub last_fixture_date: String,
    pub shows_a_league: bool,
}

// The article needs the finished table now, but publishing it must wait until old news is cleared.
pub(super) fn prepare(game: &Game) -> Option<(SeasonReport, Option<NewsArticle>)> {
    // The summary, board review, and manager career must reflect the division
    // the user's club actually contests, even when another competition comes first.
    let user_team_id = game.manager.team_id.clone().unwrap_or_default();
    // Whether the screens have a league of his to show; the rollover below runs either way.
    let shows_a_league = user_division(game).is_some();
    let league = rollover_division(game)?;

    let season = league.season;
    let league_name = league.name.clone();
    let today = game.clock.current_date.format("%Y-%m-%d").to_string();
    // Messages should be dated on the last match day, not on the clock date
    // (which may already be one day ahead due to process_day advancing the clock).
    let last_fixture_date = league
        .fixtures
        .iter()
        .filter(|f| f.counts_for_league_standings() && f.status == FixtureStatus::Completed)
        .map(|f| f.date.as_str())
        .max()
        .unwrap_or(today.as_str())
        .to_string();

    let final_standings = league.sorted_standings();
    let awards = final_season_awards(game, league);

    let user_position = final_standings
        .iter()
        .position(|s| s.team_id == user_team_id)
        .map(|i| i + 1)
        .unwrap_or(0) as u32;
    let user_standing = final_standings
        .iter()
        .find(|s| s.team_id == user_team_id)
        .cloned();

    let champion_id = final_standings
        .first()
        .map(|s| s.team_id.clone())
        .unwrap_or_default();
    let champion_name = game
        .teams
        .iter()
        .find(|t| t.id == champion_id)
        .map(|t| t.name.clone())
        .unwrap_or_default();

    let summary = EndOfSeasonSummary {
        season,
        league_name: league_name.clone(),
        competition_id: league.id.clone(),
        champion_id: champion_id.clone(),
        champion_name,
        user_position,
        user_points: user_standing.as_ref().map(|s| s.points).unwrap_or(0),
        user_won: user_standing.as_ref().map(|s| s.won).unwrap_or(0),
        user_drawn: user_standing.as_ref().map(|s| s.drawn).unwrap_or(0),
        user_lost: user_standing.as_ref().map(|s| s.lost).unwrap_or(0),
        user_goals_for: user_standing.as_ref().map(|s| s.goals_for).unwrap_or(0),
        user_goals_against: user_standing.as_ref().map(|s| s.goals_against).unwrap_or(0),
        golden_boot_player: awards
            .golden_boot
            .first()
            .map(|e| e.player_name.clone())
            .unwrap_or_default(),
        golden_boot_goals: awards
            .golden_boot
            .first()
            .map(|e| e.value as u32)
            .unwrap_or(0),
        poty_player: awards
            .player_of_year
            .first()
            .map(|e| e.player_name.clone())
            .unwrap_or_default(),
        poty_rating: awards
            .player_of_year
            .first()
            .map(|e| e.value)
            .unwrap_or(0.0),
        total_teams: final_standings.len() as u32,
        season_awards: awards,
    };
    let awards_article =
        crate::news::season_awards_article(&summary.season_awards, league, &last_fixture_date);

    let report = SeasonReport {
        summary,
        user_team_id,
        user_standing,
        last_fixture_date,
        shows_a_league,
    };
    Some((report, awards_article))
}

pub(super) fn publish_awards(
    game: &mut Game,
    shows_a_league: bool,
    awards_article: Option<NewsArticle>,
    closing: &HashSet<String>,
) {
    // A press conference about a match that stays in the game (a cup with a tie still
    // to play) must stay too. Its article stops a second one.
    let mut news = std::mem::take(&mut game.news);
    news.retain(|article| {
        crate::news::press_conference::is_about_a_kept_match(game, article, closing)
    });
    game.news = news;

    // The ceremony is of the user's league, so a manager who follows none has none to read.
    if shows_a_league {
        game.news.extend(awards_article);
    }
}

// A manager who follows no league should not see the results of the fallback division.
pub(super) fn summary_for_user(
    summary: EndOfSeasonSummary,
    shows_a_league: bool,
) -> EndOfSeasonSummary {
    if shows_a_league {
        summary
    } else {
        EndOfSeasonSummary {
            season: summary.season,
            ..EndOfSeasonSummary::default()
        }
    }
}
