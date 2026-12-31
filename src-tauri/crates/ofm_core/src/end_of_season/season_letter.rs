//! The board's season letter to the user (#1512): the wording follows the board's own review of
//! the season against its mandate, not the place alone.

use super::club_records::{self, PrizePayments};
use super::season_report::SeasonReport;
use super::world_year;
use crate::game::Game;
use domain::board::{MandateKind, ReviewVerdict};
use domain::message::{InboxMessage, MessageCategory, MessagePriority};

/// The board's verdict on the user's `season` at `team_id`, from its review of the last league
/// edition of that season the user's stint answered for, and which matches that review covered:
/// the whole edition, or those left when the user took over (#1512). `None` when the board
/// reviewed none, as in a season from before the reviews.
fn users_season_verdict(
    game: &Game,
    team_id: &str,
    season: u32,
) -> Option<(ReviewVerdict, MandateKind)> {
    let stint_id = crate::board_state::open_stint_id(&game.board, &game.manager.id, team_id)?;
    let stint = game
        .board
        .stints
        .iter()
        .find(|stint| stint.id == stint_id)?;
    let review = stint
        .reviews
        .iter()
        .filter(|review| review.season == season)
        .max_by(|a, b| a.reviewed_on.cmp(&b.reviewed_on))?;
    let took_over = game.board.mandates.iter().any(|mandate| {
        mandate.kind == MandateKind::Remaining
            && mandate.stint_id == Some(stint.id)
            && mandate.competition_id == review.competition_id
            && mandate.season == review.season
    });
    let kind = if took_over {
        MandateKind::Remaining
    } else {
        MandateKind::FullEdition
    };
    Some((review.verdict, kind))
}

/// The body of the board's season letter. A title is a title. Otherwise the letter follows the
/// board's verdict against its mandate, so a club that met a survival mandate in the lower half is
/// not told it fell below expectations; a season the board reviewed no mandate for keeps the
/// wording by place.
fn season_review_body(
    verdict: Option<(ReviewVerdict, MandateKind)>,
    position: u32,
    total_teams: u32,
) -> &'static str {
    if position == 1 {
        return "be.msg.seasonReview.body.champion";
    }
    match verdict {
        Some((ReviewVerdict::Met, MandateKind::FullEdition)) => "be.msg.seasonReview.body.met",
        Some((ReviewVerdict::Met, MandateKind::Remaining)) => {
            "be.msg.seasonReview.body.metSinceTakeover"
        }
        Some((ReviewVerdict::NearMiss, _)) => "be.msg.seasonReview.body.nearMiss",
        Some((ReviewVerdict::Missed, MandateKind::FullEdition)) => {
            "be.msg.seasonReview.body.missed"
        }
        Some((ReviewVerdict::Missed, MandateKind::Remaining)) => {
            "be.msg.seasonReview.body.missedSinceTakeover"
        }
        None if position <= 4 => "be.msg.seasonReview.body.topFour",
        None if position <= total_teams / 2 => "be.msg.seasonReview.body.midTable",
        None => "be.msg.seasonReview.body.lowerHalf",
    }
}

/// The id a season end's `letter` is sent under, once. A second season with the same label adds its
/// competition, or its letters would count as sent.
pub(super) fn letter_id(game: &Game, letter: &str, season: u32, competition_id: &str) -> String {
    if world_year::season_label_came_twice(game) {
        format!("{letter}_{season}_{competition_id}")
    } else {
        format!("{letter}_{season}")
    }
}

pub(super) fn send_board_letters(game: &mut Game, report: &SeasonReport, prizes: &PrizePayments) {
    let season = report.summary.season;
    let user_position = report.summary.user_position;
    let user_team_id = report.user_team_id.as_str();
    let user_team_name = game
        .teams
        .iter()
        .find(|t| t.id == user_team_id)
        .map(|t| t.name.clone())
        .unwrap_or_default();

    // Each check reads the live ledger rather than a snapshot: the three emits
    // below are interleaved with the checks, so a snapshot would go stale.
    let competition_id = report.summary.competition_id.as_str();
    let payout_msg_id = letter_id(game, "season_payout", season, competition_id);
    let user_prize_money =
        club_records::division_prize_money(user_position, prizes.user_division_tier);
    // The board writes to a manager it employs: with no club there is no finish to review or prize
    // to pay (the review would read "0th" for a club called nothing).
    let employed = game.manager.team_id.is_some();
    if employed && prizes.user_prize_posted && !crate::inbox::already_emitted(game, &payout_msg_id)
    {
        let payout_message = InboxMessage::new(
            payout_msg_id,
            String::new(),
            String::new(),
            String::new(),
            report.last_fixture_date.clone(),
        )
        .with_category(MessageCategory::Finance)
        .with_priority(MessagePriority::High)
        .with_sender_role("")
        .with_i18n("be.msg.seasonPayout.subject", "be.msg.seasonPayout.body", {
            let mut params = std::collections::HashMap::new();
            params.insert("season".to_string(), season.to_string());
            params.insert("amount".to_string(), user_prize_money.to_string());
            params.insert("position".to_string(), user_position.to_string());
            params
        })
        .with_sender_i18n("be.sender.boardOfDirectors", "be.role.chairman");
        crate::inbox::emit(game, payout_message);
    }

    let msg_id = letter_id(game, "season_end", season, competition_id);
    if employed && !crate::inbox::already_emitted(game, &msg_id) {
        let body_key = season_review_body(
            users_season_verdict(game, user_team_id, season),
            user_position,
            report.summary.total_teams,
        );
        let mut i18n_params = std::collections::HashMap::new();
        i18n_params.insert("team".to_string(), user_team_name.clone());
        i18n_params.insert("position".to_string(), user_position.to_string());
        i18n_params.insert("points".to_string(), report.summary.user_points.to_string());
        i18n_params.insert("season".to_string(), season.to_string());

        let msg = InboxMessage::new(
            msg_id,
            String::new(),
            String::new(),
            String::new(),
            report.last_fixture_date.clone(),
        )
        .with_category(MessageCategory::BoardDirective)
        .with_priority(MessagePriority::High)
        .with_sender_role("")
        .with_i18n("be.msg.seasonReview.subject", body_key, i18n_params)
        .with_sender_i18n("be.sender.boardOfDirectors", "be.role.chairman");
        crate::inbox::emit(game, msg);
    }
}

pub(super) fn send_schedule(game: &mut Game, next_season: u32, report: &SeasonReport) {
    let competition_id = report.summary.competition_id.as_str();
    let sched_msg_id = letter_id(game, "new_season", next_season, competition_id);
    if report.shows_a_league && !crate::inbox::already_emitted(game, &sched_msg_id) {
        let mut sched_params = std::collections::HashMap::new();
        sched_params.insert("season".to_string(), next_season.to_string());
        let sched_msg = InboxMessage::new(
            sched_msg_id,
            String::new(),
            String::new(),
            String::new(),
            report.last_fixture_date.clone(),
        )
        .with_category(MessageCategory::LeagueInfo)
        .with_priority(MessagePriority::Normal)
        .with_sender_role("")
        .with_i18n(
            "be.msg.newSeasonSchedule.subject",
            "be.msg.newSeasonSchedule.body",
            sched_params,
        )
        .with_sender_i18n("be.sender.leagueOffice", "be.role.competitionSecretary");
        crate::inbox::emit(game, sched_msg);
    }
}
