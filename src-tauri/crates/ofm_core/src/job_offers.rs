use crate::game::Game;
use domain::manager::ManagerCareerEntry;
use domain::message::*;
use log::info;
use rand::RngExt;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use ts_rs::TS;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobOpportunity {
    pub team_id: String,
    pub team_name: String,
    pub city: String,
    pub reputation: u32,
    pub last_league_position: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
#[serde(rename_all = "snake_case")]
pub enum JobApplicationResult {
    Hired,
    Rejected,
    InvalidTeam,
    AlreadyEmployed,
    SameTeam,
    NotBetterClub,
}

/// Predicate used while the manager is already employed: defines when a target
/// club counts as a "better" job worth surfacing as an offer or application.
/// Strict improvement is the default — any tuning lives here.
fn is_better_club(current_team_reputation: u32, target_team_reputation: u32) -> bool {
    target_team_reputation > current_team_reputation
}

fn opportunity_from(team: &domain::team::Team) -> JobOpportunity {
    JobOpportunity {
        team_id: team.id.clone(),
        team_name: team.name.clone(),
        city: team.city.clone(),
        reputation: team.reputation,
        last_league_position: team.history.last().map(|h| h.league_position),
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct JobOfferResponseEffect {
    pub message: String,
    pub i18n_key: String,
    pub i18n_params: HashMap<String, String>,
}

fn params(pairs: &[(&str, &str)]) -> HashMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

fn response_effect(i18n_key: &str, team_name: &str) -> JobOfferResponseEffect {
    JobOfferResponseEffect {
        message: String::new(),
        i18n_key: i18n_key.to_string(),
        i18n_params: params(&[("team", team_name)]),
    }
}

const VACANCY_SUBSTRING: &str = "is not vacant";

/// The job offer category also includes rejection letters. Only offer IDs can lead to a hire.
pub fn is_job_offer_id(message_id: &str) -> bool {
    message_id.starts_with("job_offer_")
}

/// Whether `message` is a job offer the manager has still to answer.
pub fn is_open_job_offer(message: &InboxMessage) -> bool {
    is_job_offer_id(&message.id) && message.actions.iter().any(|action| !action.resolved)
}

/// Whether the job at `team_id` is open to the manager today: its club has made an offer that is
/// still to be answered, or would consider an application. An offer stands whatever the club's
/// reputation; whether the club still has the vacancy is the appointment's own check.
pub(crate) fn job_is_open_to_the_manager(game: &Game, team_id: &str) -> bool {
    let today = game.clock.today().to_iso();
    let offered = game.messages.iter().any(|message| {
        is_open_job_offer(message)
            && message.context.team_id.as_deref() == Some(team_id)
            && crate::slices::inbox::message_is_visible(&message.date, &today)
    });
    offered || application_refusal(game, team_id).is_none()
}

pub(crate) fn expire_outstanding_job_offers_for_team(game: &mut Game, team_id: &str) {
    let team_name = game
        .teams
        .iter()
        .find(|team| team.id == team_id)
        .map(|team| team.name.clone())
        .unwrap_or_else(|| team_id.to_string());

    for message in game.messages.iter_mut().filter(|message| {
        is_job_offer_id(&message.id) && message.context.team_id.as_deref() == Some(team_id)
    }) {
        message.read = true;
        message.subject = String::new();
        message.body = String::new();
        message.subject_key = Some("be.msg.jobOfferExpired.subject".to_string());
        message.body_key = Some("be.msg.jobOfferExpired.body".to_string());
        message.i18n_params = params(&[("team", &team_name)]);
        for action in &mut message.actions {
            action.resolved = true;
        }
    }
}

/// Shared hiring flow used by both offer-accept and application-accept paths.
pub fn hire_manager(game: &mut Game, team_id: &str, date: &str) -> Result<String, String> {
    let team = game
        .teams
        .iter()
        .find(|t| t.id == team_id)
        .ok_or_else(|| format!("Team {} not found", team_id))?;
    if team.manager_id.is_some() {
        return Err(format!("Team {} {}", team_id, VACANCY_SUBSTRING));
    }
    let team_name = team.name.clone();
    let manager_id = game.manager.id.clone();
    let manager_name = game.manager.display_name.clone();

    // Assign manager to team
    game.manager.hire(team_id.to_string());
    if let Some(team) = game.teams.iter_mut().find(|t| t.id == team_id) {
        team.manager_id = Some(manager_id.clone());
        // The moved slots belong to a tenure: a manager taking the club over (again, after the AI
        // ran it) starts from the formation's own slots.
        team.slot_positions.clear();
    }

    game.manager.career_history.push(ManagerCareerEntry::open(
        team_id.to_string(),
        team_name.clone(),
        date.to_string(),
    ));
    crate::board_state::open_stint(game, &manager_id, team_id, date);

    // Reset satisfaction to neutral
    game.manager.satisfaction = 50;
    game.sync_user_manager_record();
    game.vacant_team_days.remove(team_id);
    expire_outstanding_job_offers_for_team(game, team_id);

    // Clear job offer timer
    game.days_since_last_job_offer = None;

    // Send welcome message
    let msg = InboxMessage::new(
        format!("job_welcome_{}_{}", team_id, date),
        String::new(),
        String::new(),
        String::new(),
        date.to_string(),
    )
    .with_category(MessageCategory::BoardDirective)
    .with_priority(MessagePriority::High)
    .with_sender_role("")
    .with_i18n(
        "be.msg.jobHired.subject",
        "be.msg.jobHired.body",
        params(&[("team", &team_name)]),
    )
    .with_sender_i18n("be.sender.boardOfDirectors", "be.role.chairman");

    game.messages.push(msg);
    game.news.push(crate::news::managerial_appointment_article(
        &manager_id,
        &manager_name,
        team_id,
        &team_name,
        date,
    ));

    // The manager's club decides which competitions are theirs, which season
    // the game is waiting on, and which league the legacy mirror points at.
    // Every appointment goes through here, so this is the one place all three
    // have to be brought up to date: a context left over from the previous club
    // can show the end-of-season screen for a season that is not over, and a
    // scope that never mentions the new club makes the day loop resolve the
    // user's own matches as if nobody were watching.
    //
    // Only once there are competitions to mirror: `sync_legacy_league` clears
    // the mirror when it finds none, and a club is hired during bootstrap
    // before the competition set exists, where `game.league` is the only copy.
    if !game.competitions.is_empty() {
        game.sync_legacy_league();
    }
    crate::end_of_season::refresh_user_competition_scope(game);
    crate::season_context::refresh_game_context(game);

    // Objectives belong to the club that set them. Starting the old club's targets would judge
    // this tenure on another board's season, so every appointment replaces them (#1511).
    crate::board_objectives::reassign_objectives(game);

    Ok(team_name)
}

/// Switches an employed manager from their current club to `new_team_id`.
/// Closes the open career entry, clears the previous team's `manager_id`, then
/// delegates to `hire_manager` for the new appointment. Safe to call when the
/// manager is already employed; reuses `Manager::fire` to keep the
/// "all departures go through the same path" invariant.
pub fn switch_manager_team(
    game: &mut Game,
    new_team_id: &str,
    date: &str,
) -> Result<String, String> {
    let previous_team_id = game
        .manager
        .team_id
        .clone()
        .ok_or_else(|| "Manager has no current team to switch from".to_string())?;

    if previous_team_id == new_team_id {
        return Err(format!(
            "Manager is already employed at {}",
            previous_team_id
        ));
    }

    // Validate the destination *before* mutating any state. Without this,
    // a failure inside `hire_manager` would leave the manager unemployed and
    // the previous club's `manager_id` cleared, with no way to recover.
    let new_team = game
        .teams
        .iter()
        .find(|t| t.id == new_team_id)
        .ok_or_else(|| format!("Team {} not found", new_team_id))?;
    if new_team.manager_id.is_some() {
        return Err(format!("Team {} is not vacant", new_team_id));
    }

    let previous_team_name = game
        .teams
        .iter()
        .find(|t| t.id == previous_team_id)
        .map(|t| t.name.clone())
        .unwrap_or_default();

    game.manager
        .ensure_open_career_entry(&previous_team_id, &previous_team_name, date);

    if let Some(t) = game.teams.iter_mut().find(|t| t.id == previous_team_id) {
        t.manager_id = None;
    }
    game.manager.fire(date);
    let manager_id = game.manager.id.clone();
    crate::board_state::close_stint(game, &manager_id, &previous_team_id, date);

    hire_manager(game, new_team_id, date)
}

/// Single entry point for moving the manager into `new_team_id`, used by both
/// the inbox-accept and active-application paths, and by the board preview on a
/// copy of the game (`board_preview`). Dispatches to `switch_manager_team` when
/// employed and `hire_manager` when not.
pub(crate) fn appoint_manager(
    game: &mut Game,
    new_team_id: &str,
    date: &str,
) -> Result<String, String> {
    if game.manager.team_id.is_some() {
        switch_manager_team(game, new_team_id, date)
    } else {
        hire_manager(game, new_team_id, date)
    }
}

/// Called daily. Generates passive job offers for the manager — to unemployed
/// managers from any club within the reputation gap, and to employed managers
/// only from clubs that are a step up (per `is_better_club`).
pub fn check_job_offers(game: &mut Game) {
    let mut rng = game.rng_today("job-offers");
    let days = game.days_since_last_job_offer.unwrap_or(0);

    let threshold = if days == 0 {
        if game.days_since_last_job_offer.is_none() {
            game.days_since_last_job_offer = Some(0);
        }
        rng.random_range(1..=3)
    } else {
        rng.random_range(5..=10)
    };

    if days < threshold {
        game.days_since_last_job_offer = Some(days + 1);
        return;
    }

    let candidates = get_offer_candidates(game, &mut rng);
    if let Some(team) = candidates.first() {
        send_job_offer(game, team, &mut rng);
    }

    game.days_since_last_job_offer = Some(0);
}

/// Returns clubs the manager could plausibly take on, applying:
///   - reputation-gap filter (200, widening to 400 if fewer than 2 candidates)
///   - employed-manager filter: must be a "better club" and not the current one
fn find_eligible_clubs(game: &Game) -> Vec<JobOpportunity> {
    let mgr_rep = game.manager.reputation;
    let current = game.manager.team_id.as_ref().and_then(|id| {
        game.teams
            .iter()
            .find(|t| &t.id == id)
            .map(|t| (t.id.clone(), t.reputation))
    });

    let eligible = |t: &domain::team::Team, gap: u32| -> bool {
        if t.manager_id.is_some() {
            return false;
        }
        let diff = (t.reputation as i32 - mgr_rep as i32).unsigned_abs();
        if diff > gap {
            return false;
        }
        match &current {
            Some((cur_id, cur_rep)) => &t.id != cur_id && is_better_club(*cur_rep, t.reputation),
            None => true,
        }
    };

    let mut clubs: Vec<JobOpportunity> = game
        .teams
        .iter()
        .filter(|t| eligible(t, 200))
        .map(opportunity_from)
        .collect();

    if clubs.len() < 2 {
        clubs = game
            .teams
            .iter()
            .filter(|t| eligible(t, 400))
            .map(opportunity_from)
            .collect();
    }

    clubs
}

fn get_offer_candidates(game: &Game, rng: &mut impl rand::Rng) -> Vec<JobOpportunity> {
    let mut candidates = find_eligible_clubs(game);
    let len = candidates.len();
    if len > 1 {
        for i in (1..len).rev() {
            let j = rng.random_range(0..=(i as u32)) as usize;
            candidates.swap(i, j);
        }
    }
    candidates
}

fn send_job_offer(game: &mut Game, opportunity: &JobOpportunity, _rng: &mut impl rand::Rng) {
    let today = game.clock.today().to_iso();
    let msg_id = format!("job_offer_{}_{}", opportunity.team_id, today);

    if crate::inbox::already_emitted(game, &msg_id) {
        return;
    }

    let pos_label = opportunity
        .last_league_position
        .map(|p| p.to_string())
        .unwrap_or_else(|| "-".to_string());

    let msg = InboxMessage::new(
        msg_id,
        String::new(),
        String::new(),
        String::new(),
        today.clone(),
    )
    .with_category(MessageCategory::JobOffer)
    .with_priority(MessagePriority::High)
    .with_sender_role("")
    .with_context(MessageContext {
        team_id: Some(opportunity.team_id.clone()),
        team_name: Some(opportunity.team_name.clone()),
        ..Default::default()
    })
    .with_i18n(
        "be.msg.jobOffer.subject",
        "be.msg.jobOffer.body",
        params(&[
            ("team", &opportunity.team_name),
            ("city", &opportunity.city),
            ("league_position", &pos_label),
        ]),
    )
    .with_sender_i18n("be.sender.boardOfDirectors", "be.role.chairman")
    .with_action(MessageAction {
        id: format!("respond_{}", opportunity.team_id),
        label: String::new(),
        action_type: ActionType::ChooseOption {
            options: vec![
                ActionOption {
                    id: "accept".to_string(),
                    label: String::new(),
                    description: String::new(),
                    label_key: Some("be.msg.jobOffer.accept".to_string()),
                    description_key: Some("be.msg.jobOffer.acceptDescription".to_string()),
                },
                ActionOption {
                    id: "decline".to_string(),
                    label: String::new(),
                    description: String::new(),
                    label_key: Some("be.msg.jobOffer.decline".to_string()),
                    description_key: Some("be.msg.jobOffer.declineDescription".to_string()),
                },
            ],
        },
        resolved: false,
        label_key: Some("be.msg.event.respond".to_string()),
    });

    info!(
        "[job_offers] Sent offer from {} to {} (rep: {} vs {})",
        opportunity.team_name,
        game.manager.full_name(),
        opportunity.reputation,
        game.manager.reputation
    );

    crate::inbox::emit(game, msg);
}

/// Returns up to 4 job opportunities suitable for the manager. For an
/// unemployed manager, every club within the reputation gap is listed. For an
/// employed manager, only clubs that count as a step up (per `is_better_club`)
/// and that are not the current club are listed.
pub fn get_available_jobs(game: &Game) -> Vec<JobOpportunity> {
    let mut jobs = find_eligible_clubs(game);

    jobs.sort_by_key(|job| std::cmp::Reverse(job.reputation));
    jobs.truncate(4);
    jobs
}

/// Why an application to `team_id` is refused before anyone considers it, or `None` when only
/// chance decides it.
fn application_refusal(game: &Game, team_id: &str) -> Option<JobApplicationResult> {
    if game.manager.team_id.as_deref() == Some(team_id) {
        return Some(JobApplicationResult::SameTeam);
    }
    let Some(team) = game
        .teams
        .iter()
        .find(|team| team.id == team_id && team.manager_id.is_none())
    else {
        return Some(JobApplicationResult::InvalidTeam);
    };
    let current_team = game
        .manager
        .team_id
        .as_deref()
        .and_then(|id| game.teams.iter().find(|team| team.id == id));
    current_team
        .is_some_and(|current| !is_better_club(current.reputation, team.reputation))
        .then_some(JobApplicationResult::NotBetterClub)
}

/// Active application by the manager for a specific team's job. Works for both
/// unemployed managers (any team within the rep gap) and employed managers
/// (only "better" clubs per `is_better_club`, hire path goes through
/// `switch_manager_team`).
pub fn apply_for_job(game: &mut Game, team_id: &str) -> JobApplicationResult {
    if let Some(refusal) = application_refusal(game, team_id) {
        return refusal;
    }
    let Some(team) = game.teams.iter().find(|team| team.id == team_id) else {
        return JobApplicationResult::InvalidTeam;
    };

    let team_rep = team.reputation;
    let mgr_rep = game.manager.reputation;
    let team_name = team.name.clone();

    let gap = team_rep.saturating_sub(mgr_rep);

    let success_pct = if gap == 0 {
        90
    } else if gap <= 100 {
        70
    } else if gap <= 200 {
        50
    } else if gap <= 300 {
        30
    } else {
        10
    };

    let mut rng = game.rng_today(&format!("job-application/{team_id}"));
    let roll = rng.random_range(1..=100);

    let today = game.clock.today().to_iso();

    if roll <= success_pct {
        match appoint_manager(game, team_id, &today) {
            Ok(_) => {
                info!(
                    "[job_offers] Application accepted: {} at {} (gap={}, roll={}/{})",
                    game.manager.full_name(),
                    team_name,
                    gap,
                    roll,
                    success_pct
                );
                JobApplicationResult::Hired
            }
            Err(_) => JobApplicationResult::InvalidTeam,
        }
    } else {
        let msg = InboxMessage::new(
            format!("job_rejection_{}_{}", team_id, today),
            String::new(),
            String::new(),
            String::new(),
            today,
        )
        .with_category(MessageCategory::JobOffer)
        .with_priority(MessagePriority::Normal)
        .with_sender_role("")
        .with_i18n(
            "be.msg.jobRejection.subject",
            "be.msg.jobRejection.body",
            params(&[("team", &team_name)]),
        )
        .with_sender_i18n("be.sender.boardOfDirectors", "be.role.chairman");

        game.messages.push(msg);

        info!(
            "[job_offers] Application rejected: {} at {} (gap={}, roll={}/{})",
            game.manager.full_name(),
            team_name,
            gap,
            roll,
            success_pct
        );
        JobApplicationResult::Rejected
    }
}

/// Handles accept/decline response to an inbox job offer message.
pub fn apply_job_offer_response(
    game: &mut Game,
    message_id: &str,
    action_id: &str,
    option_id: &str,
) -> Option<JobOfferResponseEffect> {
    if !is_job_offer_id(message_id) {
        return None;
    }

    let team_id = game
        .messages
        .iter()
        .find(|m| m.id == message_id)
        .and_then(|m| m.context.team_id.clone())?;

    let team_name = game
        .teams
        .iter()
        .find(|t| t.id == team_id)
        .map(|t| t.name.clone())
        .unwrap_or_default();

    if let Some(msg) = game.messages.iter_mut().find(|m| m.id == message_id)
        && let Some(action) = msg.actions.iter_mut().find(|a| a.id == action_id)
    {
        action.resolved = true;
    }

    match option_id {
        "accept" => {
            // Defensive guard: an inbox offer may have been targeted at the
            // manager's current club (e.g. via stale state). Decline silently
            // rather than create a no-op career entry.
            if game.manager.team_id.as_deref() == Some(team_id.as_str()) {
                return Some(response_effect(
                    "be.msg.jobOffer.effects.alreadyEmployed",
                    &team_name,
                ));
            }
            let today = game.clock.today().to_iso();
            match appoint_manager(game, &team_id, &today) {
                Ok(name) => {
                    info!(
                        "[job_offers] Offer accepted: {} at {}",
                        game.manager.full_name(),
                        name
                    );
                    Some(response_effect("be.msg.jobOffer.effects.accepted", &name))
                }
                Err(e) if e.contains(VACANCY_SUBSTRING) => Some(response_effect(
                    "be.msg.jobOffer.effects.unavailable",
                    &team_name,
                )),
                Err(_) => Some(response_effect(
                    "be.msg.jobOffer.effects.failed",
                    &team_name,
                )),
            }
        }
        "decline" => Some(response_effect(
            "be.msg.jobOffer.effects.declined",
            &team_name,
        )),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::GameClock;
    use domain::date::Day;
    use domain::manager::Manager;
    use domain::team::Team;

    /// How many days pass between offers, and which offers come, for two months.
    fn two_months_of_offers(seed: u64) -> Vec<String> {
        let mut game = make_game(50, true);
        game.seed = seed;
        let mut days = Vec::new();
        for _ in 0..60 {
            check_job_offers(&mut game);
            days.push(format!(
                "{:?} {}",
                game.days_since_last_job_offer,
                game.messages.len()
            ));
            game.clock.advance_days(1);
        }
        days
    }

    /// Given a manager and two months of days,
    /// When job offers are checked each day, twice, from the same seed,
    /// Then the offers come on the same days.
    #[test]
    fn job_offers_come_on_the_same_days_from_the_same_seed() {
        assert_eq!(two_months_of_offers(11), two_months_of_offers(11));
    }

    /// The control: the seed is what spaces the offers out.
    #[test]
    fn the_seed_decides_when_job_offers_come() {
        let runs: std::collections::BTreeSet<Vec<String>> =
            (0..20).map(two_months_of_offers).collect();

        assert!(runs.len() > 1, "twenty seeds all spaced the offers alike");
    }

    /// Given an unemployed manager applying for a club a little below their reputation,
    /// When they apply, twice, from the same seed,
    /// Then the club gives the same answer.
    #[test]
    fn an_application_is_answered_the_same_way_from_the_same_seed() {
        let answer = |seed: u64| {
            let mut game = make_game(50, false);
            game.seed = seed;
            format!("{:?}", apply_for_job(&mut game, "team2"))
        };

        // Every seed, not one: a single seed would pass by chance nine times in ten, the
        // club saying yes more often than no.
        for seed in 0..100 {
            assert_eq!(answer(seed), answer(seed), "seed {seed}");
        }
        let answers: std::collections::BTreeSet<String> = (0..100).map(answer).collect();
        assert!(answers.len() > 1, "a hundred seeds all got the same answer");
    }

    /// The dashboard trusts `season_context.season_complete` and disables
    /// Continue on it, while the rollover command recomputes the predicate and
    /// refuses. Taking a new job changes the answer — the new club's country
    /// has its own calendar — so a context left over from the old club can show
    /// the end-of-season screen for a season that is not over, with no way
    /// forward until something else happens to recompute it.
    #[test]
    fn taking_a_new_job_recomputes_the_season_context() {
        use domain::league::{FixtureStatus, League};

        let mut game = make_game(50, true);

        // The old club's league is finished; the new club's is not.
        let mut finished = League::new(
            "eng-d1".to_string(),
            "eng-d1".to_string(),
            2026,
            &["team1".to_string(), "team2".to_string()],
        );
        finished.country_id = Some("ENG".to_string());
        let mut played = domain::league::Fixture {
            id: "f1".to_string(),
            date: "2026-05-01".to_string(),
            home_team_id: "team1".to_string(),
            away_team_id: "team2".to_string(),
            status: FixtureStatus::Completed,
            ..Default::default()
        };
        played.matchday = 1;
        let mut played_back = played.clone();
        played_back.id = "f2".to_string();
        played_back.home_team_id = "team2".to_string();
        played_back.away_team_id = "team1".to_string();
        finished.fixtures = vec![played, played_back];
        finished.standings = vec![
            domain::league::StandingEntry::new("team1".to_string()),
            domain::league::StandingEntry::new("team2".to_string()),
        ];
        finished.standings[0].played = 2;
        finished.standings[1].played = 2;

        let mut running = League::new(
            "bra-d1".to_string(),
            "bra-d1".to_string(),
            2026,
            &["team3".to_string()],
        );
        running.country_id = Some("BR".to_string());
        let mut upcoming = domain::league::Fixture {
            id: "b1".to_string(),
            date: "2026-12-20".to_string(),
            home_team_id: "team3".to_string(),
            away_team_id: "team1".to_string(),
            status: FixtureStatus::Scheduled,
            ..Default::default()
        };
        upcoming.matchday = 1;
        let mut done = upcoming.clone();
        done.id = "b0".to_string();
        done.date = "2026-03-01".to_string();
        done.status = FixtureStatus::Completed;
        running.fixtures = vec![done, upcoming];
        running.standings = vec![domain::league::StandingEntry::new("team3".to_string())];
        running.standings[0].played = 1;

        game.league = Some(finished.clone());
        game.competitions = vec![finished, running];
        crate::season_context::refresh_game_context(&mut game);
        assert!(
            game.season_context.season_complete,
            "precondition: the old club's season is over"
        );

        switch_manager_team(&mut game, "team3", "2026-11-01").expect("a vacant club");

        assert!(
            !game.season_context.season_complete,
            "the new club's season is still running"
        );
    }

    fn make_game(satisfaction: u8, has_team: bool) -> Game {
        let clock = GameClock::new(Day::from_ymd(2026, 11, 1).unwrap().noon());
        let mut manager = Manager::new(
            "mgr1".to_string(),
            "Alex".to_string(),
            "Boss".to_string(),
            "1980-01-01".to_string(),
            "England".to_string(),
        );
        manager.reputation = 500;
        manager.satisfaction = satisfaction;
        if has_team {
            manager.hire("team1".to_string());
        }

        let mut team1 = Team::new(
            "team1".to_string(),
            "Old FC".to_string(),
            "OLD".to_string(),
            "England".to_string(),
            "Oldville".to_string(),
            "Old Ground".to_string(),
            20_000,
        );
        team1.reputation = 500;
        if has_team {
            team1.manager_id = Some("mgr1".to_string());
        }

        let mut team2 = Team::new(
            "team2".to_string(),
            "New FC".to_string(),
            "NEW".to_string(),
            "England".to_string(),
            "Newville".to_string(),
            "New Ground".to_string(),
            25_000,
        );
        team2.reputation = 450;

        let mut team3 = Team::new(
            "team3".to_string(),
            "Elite FC".to_string(),
            "ELT".to_string(),
            "England".to_string(),
            "Elitetown".to_string(),
            "Elite Arena".to_string(),
            40_000,
        );
        team3.reputation = 800;

        Game::new(
            clock,
            manager,
            vec![team1, team2, team3],
            vec![],
            vec![],
            vec![],
        )
    }

    #[test]
    fn hire_manager_sets_team_id_and_manager_id() {
        let mut game = make_game(10, false);
        let result = hire_manager(&mut game, "team2", "2026-11-01");
        assert!(result.is_ok());
        assert_eq!(game.manager.team_id, Some("team2".to_string()));
        assert_eq!(
            game.teams
                .iter()
                .find(|t| t.id == "team2")
                .unwrap()
                .manager_id,
            Some("mgr1".to_string())
        );
    }

    /// Given a vacant club that holds slots its last manager moved
    /// When the manager takes the club over (again, after it was run by the AI)
    /// Then the club has no moved slots: the moves belong to a tenure, so a returning manager does
    ///      not get an old tenure's moves back.
    #[test]
    fn a_manager_taking_a_club_over_finds_no_moved_slots() {
        let mut game = make_game(10, false);
        let mut moved = crate::player_rating::formation_slots("4-4-2");
        moved[6] = domain::player::Position::DefensiveMidfielder;
        let team = game.teams.iter_mut().find(|t| t.id == "team2").unwrap();
        team.formation = "4-4-2".to_string();
        team.slot_positions = moved;

        hire_manager(&mut game, "team2", "2026-11-01").unwrap();

        let team = game.teams.iter().find(|t| t.id == "team2").unwrap();
        assert!(team.slot_positions.is_empty());
    }

    /// Given a manager known as Gaffer
    /// When a club appoints them
    /// Then the news of the appointment calls them Gaffer, as every other article does
    #[test]
    fn the_news_of_an_appointment_uses_the_name_the_manager_is_known_by() {
        let mut game = make_game(10, false);
        game.manager.set_known_as(Some("Gaffer".to_string()));

        hire_manager(&mut game, "team2", "2026-11-01").unwrap();

        let appointment = game.news.last().unwrap();
        assert_eq!(appointment.i18n_params["manager"], "Gaffer");
    }

    #[test]
    fn hire_manager_syncs_user_manager_record() {
        let mut game = make_game(10, false);

        hire_manager(&mut game, "team2", "2026-11-01").unwrap();

        let stored_manager = game
            .managers
            .iter()
            .find(|manager| manager.id == "mgr1")
            .unwrap();
        assert_eq!(stored_manager.team_id.as_deref(), Some("team2"));
    }

    #[test]
    fn hire_manager_creates_career_entry() {
        let mut game = make_game(10, false);
        hire_manager(&mut game, "team2", "2026-11-01").unwrap();
        let entry = game.manager.career_history.last().unwrap();
        assert_eq!(entry.team_id, "team2");
        assert_eq!(entry.team_name, "New FC");
        assert_eq!(entry.start_date, "2026-11-01");
        assert!(entry.end_date.is_none());
        assert_eq!(entry.matches, 0);
        assert_eq!(entry.wins, 0);
    }

    #[test]
    fn hire_manager_resets_satisfaction_to_50() {
        let mut game = make_game(10, false);
        hire_manager(&mut game, "team2", "2026-11-01").unwrap();
        assert_eq!(game.manager.satisfaction, 50);
    }

    #[test]
    fn hire_manager_clears_job_offer_timer() {
        let mut game = make_game(10, false);
        game.days_since_last_job_offer = Some(5);
        hire_manager(&mut game, "team2", "2026-11-01").unwrap();
        assert!(game.days_since_last_job_offer.is_none());
    }

    #[test]
    fn hire_manager_sends_welcome_message() {
        let mut game = make_game(10, false);
        hire_manager(&mut game, "team2", "2026-11-01").unwrap();
        assert!(
            game.messages
                .iter()
                .any(|m| m.id.starts_with("job_welcome_"))
        );
    }

    #[test]
    fn hire_manager_creates_managerial_appointment_news_article() {
        let mut game = make_game(10, false);

        hire_manager(&mut game, "team2", "2026-11-01").unwrap();

        assert!(game.news.iter().any(|article| {
            article.category == domain::news::NewsCategory::ManagerialChange
                && article.team_ids.contains(&"team2".to_string())
                && article.headline_key.as_deref() == Some("be.news.managerialAppointment.headline")
                && article.body_key.as_deref() == Some("be.news.managerialAppointment.body")
        }));
    }

    #[test]
    fn hire_manager_resolves_outstanding_offer_for_team() {
        let mut game = make_game(10, false);
        let msg = InboxMessage::new(
            "job_offer_team2_2026-11-01".to_string(),
            String::new(),
            String::new(),
            String::new(),
            "2026-11-01".to_string(),
        )
        .with_context(MessageContext {
            team_id: Some("team2".to_string()),
            ..Default::default()
        })
        .with_action(MessageAction {
            id: "respond_team2".to_string(),
            label: String::new(),
            action_type: ActionType::ChooseOption { options: vec![] },
            resolved: false,
            label_key: Some("be.msg.event.respond".to_string()),
        });
        game.messages.push(msg);

        hire_manager(&mut game, "team2", "2026-11-01").unwrap();

        let offer = game
            .messages
            .iter()
            .find(|message| message.id == "job_offer_team2_2026-11-01")
            .unwrap();
        assert!(offer.read);
        assert!(offer.actions.iter().all(|action| action.resolved));
        assert_eq!(
            offer.subject_key.as_deref(),
            Some("be.msg.jobOfferExpired.subject")
        );
        assert_eq!(
            offer.body_key.as_deref(),
            Some("be.msg.jobOfferExpired.body")
        );
        assert!(offer.subject.is_empty());
        assert!(offer.body.is_empty());
    }

    #[test]
    fn hire_manager_invalid_team_returns_error() {
        let mut game = make_game(10, false);
        let result = hire_manager(&mut game, "nonexistent", "2026-11-01");
        assert!(result.is_err());
    }

    #[test]
    fn check_job_offers_when_employed_initializes_timer() {
        let mut game = make_game(50, true);
        check_job_offers(&mut game);
        // Timer is now started for employed managers too — opportunities can
        // arrive while in post (e.g. headhunting from a bigger club).
        assert!(game.days_since_last_job_offer.is_some());
    }

    #[test]
    fn check_job_offers_initializes_timer_when_unemployed() {
        let mut game = make_game(10, false);
        game.days_since_last_job_offer = None;
        check_job_offers(&mut game);
        assert!(game.days_since_last_job_offer.is_some());
    }

    #[test]
    fn get_available_jobs_when_employed_returns_better_clubs_only() {
        // make_game(_, true) employs the manager at team1 (rep 500).
        // team2 has rep 450 (worse) → must not appear.
        // team3 has rep 800 (better) → must appear (within widened gap).
        let game = make_game(50, true);
        let jobs = get_available_jobs(&game);
        assert!(jobs.iter().any(|j| j.team_id == "team3"));
        assert!(!jobs.iter().any(|j| j.team_id == "team1"));
        assert!(!jobs.iter().any(|j| j.team_id == "team2"));
    }

    #[test]
    fn get_available_jobs_filters_by_reputation() {
        let game = make_game(10, false);
        let jobs = get_available_jobs(&game);
        assert!(jobs.iter().any(|j| j.team_id == "team1"));
        assert!(jobs.iter().any(|j| j.team_id == "team2"));
        assert!(!jobs.iter().any(|j| j.team_id == "team3"));
    }

    #[test]
    fn get_available_jobs_only_returns_vacant_clubs() {
        let mut game = make_game(10, false);
        game.teams
            .iter_mut()
            .find(|team| team.id == "team2")
            .unwrap()
            .manager_id = Some("mgr-ai".to_string());

        let jobs = get_available_jobs(&game);

        assert!(jobs.iter().any(|job| job.team_id == "team1"));
        assert!(!jobs.iter().any(|job| job.team_id == "team2"));
    }

    #[test]
    fn get_available_jobs_capped_at_4() {
        let mut game = make_game(10, false);
        for i in 4..=10 {
            let mut t = Team::new(
                format!("team{}", i),
                format!("Team {}", i),
                format!("T{}", i),
                "England".to_string(),
                format!("City{}", i),
                format!("Ground{}", i),
                10_000,
            );
            t.reputation = 480;
            game.teams.push(t);
        }
        let jobs = get_available_jobs(&game);
        assert!(jobs.len() <= 4);
    }

    #[test]
    fn apply_for_job_when_employed_at_worse_club_returns_not_better() {
        // team2 (rep 450) is worse than current team1 (rep 500) — can't apply.
        let mut game = make_game(50, true);
        let result = apply_for_job(&mut game, "team2");
        assert_eq!(result, JobApplicationResult::NotBetterClub);
        // Manager still at team1; no career change.
        assert_eq!(game.manager.team_id, Some("team1".to_string()));
    }

    #[test]
    fn apply_for_job_when_employed_at_same_club_returns_same_team() {
        let mut game = make_game(50, true);
        let result = apply_for_job(&mut game, "team1");
        assert_eq!(result, JobApplicationResult::SameTeam);
        assert_eq!(game.manager.team_id, Some("team1".to_string()));
    }

    #[test]
    fn apply_for_job_invalid_team_returns_invalid() {
        let mut game = make_game(10, false);
        let result = apply_for_job(&mut game, "nonexistent");
        assert_eq!(result, JobApplicationResult::InvalidTeam);
    }

    #[test]
    fn apply_for_job_occupied_team_returns_invalid() {
        let mut game = make_game(10, false);
        game.teams
            .iter_mut()
            .find(|team| team.id == "team2")
            .unwrap()
            .manager_id = Some("mgr-ai".to_string());

        let result = apply_for_job(&mut game, "team2");

        assert_eq!(result, JobApplicationResult::InvalidTeam);
        assert!(
            game.messages.is_empty(),
            "occupied clubs should not generate application responses"
        );
    }

    #[test]
    fn apply_job_offer_response_accept_hires_manager() {
        let mut game = make_game(10, false);
        let msg = InboxMessage::new(
            "job_offer_team2_2026-11-01".to_string(),
            String::new(),
            String::new(),
            String::new(),
            "2026-11-01".to_string(),
        )
        .with_context(MessageContext {
            team_id: Some("team2".to_string()),
            ..Default::default()
        })
        .with_action(MessageAction {
            id: "respond_team2".to_string(),
            label: String::new(),
            action_type: ActionType::ChooseOption {
                options: vec![
                    ActionOption {
                        id: "accept".to_string(),
                        label: String::new(),
                        description: String::new(),
                        label_key: None,
                        description_key: None,
                    },
                    ActionOption {
                        id: "decline".to_string(),
                        label: String::new(),
                        description: String::new(),
                        label_key: None,
                        description_key: None,
                    },
                ],
            },
            resolved: false,
            label_key: None,
        });
        game.messages.push(msg);

        let effect = apply_job_offer_response(
            &mut game,
            "job_offer_team2_2026-11-01",
            "respond_team2",
            "accept",
        );
        let effect = effect.expect("effect");
        assert!(effect.message.is_empty());
        assert_eq!(effect.i18n_key, "be.msg.jobOffer.effects.accepted");
        assert_eq!(
            effect.i18n_params.get("team").map(String::as_str),
            Some("New FC")
        );
        assert_eq!(game.manager.team_id, Some("team2".to_string()));
        assert_eq!(game.manager.satisfaction, 50);
    }

    #[test]
    fn apply_job_offer_response_decline_no_state_change() {
        let mut game = make_game(10, false);
        let msg = InboxMessage::new(
            "job_offer_team2_2026-11-01".to_string(),
            String::new(),
            String::new(),
            String::new(),
            "2026-11-01".to_string(),
        )
        .with_context(MessageContext {
            team_id: Some("team2".to_string()),
            ..Default::default()
        })
        .with_action(MessageAction {
            id: "respond_team2".to_string(),
            label: String::new(),
            action_type: ActionType::ChooseOption { options: vec![] },
            resolved: false,
            label_key: Some("be.msg.event.respond".to_string()),
        });
        game.messages.push(msg);

        let effect = apply_job_offer_response(
            &mut game,
            "job_offer_team2_2026-11-01",
            "respond_team2",
            "decline",
        );
        let effect = effect.expect("effect");
        assert!(effect.message.is_empty());
        assert_eq!(effect.i18n_key, "be.msg.jobOffer.effects.declined");
        assert_eq!(
            effect.i18n_params.get("team").map(String::as_str),
            Some("New FC")
        );
        assert!(game.manager.team_id.is_none());
    }

    #[test]
    fn apply_job_offer_response_ignores_non_job_messages() {
        let mut game = make_game(10, false);
        let result = apply_job_offer_response(&mut game, "sponsor_123", "action1", "accept");
        assert!(result.is_none());
    }

    #[test]
    fn apply_job_offer_response_accept_when_employed_switches_teams() {
        // Manager employed at team1; receives offer from team3 (better club).
        // Inbox accept always succeeds (formal invitation).
        let mut game = make_game(50, true);
        // Seed an open career entry at the current team so we can verify it closes.
        game.manager.career_history.push(ManagerCareerEntry {
            team_id: "team1".to_string(),
            team_name: "Old FC".to_string(),
            start_date: "2026-07-01".to_string(),
            end_date: None,
            matches: 0,
            wins: 0,
            draws: 0,
            losses: 0,
            best_league_position: None,
            stint_id: None,
        });

        let msg = InboxMessage::new(
            "job_offer_team3_2026-11-01".to_string(),
            "Offer".to_string(),
            "Join us".to_string(),
            "Board".to_string(),
            "2026-11-01".to_string(),
        )
        .with_context(MessageContext {
            team_id: Some("team3".to_string()),
            ..Default::default()
        })
        .with_action(MessageAction {
            id: "respond_team3".to_string(),
            label: "Respond".to_string(),
            action_type: ActionType::ChooseOption { options: vec![] },
            resolved: false,
            label_key: Some("be.msg.event.respond".to_string()),
        });
        game.messages.push(msg);

        let effect = apply_job_offer_response(
            &mut game,
            "job_offer_team3_2026-11-01",
            "respond_team3",
            "accept",
        );
        let effect = effect.expect("effect");
        assert!(effect.message.is_empty());
        assert_eq!(effect.i18n_key, "be.msg.jobOffer.effects.accepted");
        // Manager moved to the new club.
        assert_eq!(game.manager.team_id, Some("team3".to_string()));
        // Old team's manager_id cleared.
        assert!(
            game.teams
                .iter()
                .find(|t| t.id == "team1")
                .unwrap()
                .manager_id
                .is_none()
        );
        // New team's manager_id set.
        assert_eq!(
            game.teams
                .iter()
                .find(|t| t.id == "team3")
                .unwrap()
                .manager_id,
            Some("mgr1".to_string())
        );
        // Old career entry closed; new career entry opened and still open.
        assert_eq!(game.manager.career_history.len(), 2);
        let old = &game.manager.career_history[0];
        let new = &game.manager.career_history[1];
        assert_eq!(old.team_id, "team1");
        assert_eq!(old.end_date.as_deref(), Some("2026-11-01"));
        assert_eq!(new.team_id, "team3");
        assert!(new.end_date.is_none());
        // Satisfaction reset on rehire.
        assert_eq!(game.manager.satisfaction, 50);
    }

    #[test]
    fn apply_job_offer_response_accept_rejects_offer_for_current_club() {
        // Defensive: a stale offer pointing at the manager's own club must not
        // create a no-op career entry.
        let mut game = make_game(50, true);
        let msg = InboxMessage::new(
            "job_offer_team1_2026-11-01".to_string(),
            "Offer".to_string(),
            "Stay with us".to_string(),
            "Board".to_string(),
            "2026-11-01".to_string(),
        )
        .with_context(MessageContext {
            team_id: Some("team1".to_string()),
            ..Default::default()
        })
        .with_action(MessageAction {
            id: "respond_team1".to_string(),
            label: "Respond".to_string(),
            action_type: ActionType::ChooseOption { options: vec![] },
            resolved: false,
            label_key: None,
        });
        game.messages.push(msg);

        let effect = apply_job_offer_response(
            &mut game,
            "job_offer_team1_2026-11-01",
            "respond_team1",
            "accept",
        );
        let effect = effect.expect("effect");
        assert!(effect.message.is_empty());
        assert_eq!(effect.i18n_key, "be.msg.jobOffer.effects.alreadyEmployed");
        // No state change.
        assert_eq!(game.manager.team_id, Some("team1".to_string()));
        assert_eq!(game.manager.career_history.len(), 0);
    }

    #[test]
    fn switch_manager_team_closes_old_career_entry_and_opens_new_one() {
        let mut game = make_game(50, true);
        game.manager.career_history.push(ManagerCareerEntry {
            team_id: "team1".to_string(),
            team_name: "Old FC".to_string(),
            start_date: "2026-07-01".to_string(),
            end_date: None,
            matches: 0,
            wins: 0,
            draws: 0,
            losses: 0,
            best_league_position: None,
            stint_id: None,
        });

        let result = switch_manager_team(&mut game, "team3", "2026-11-01");
        assert!(result.is_ok());
        assert_eq!(game.manager.career_history.len(), 2);
        assert_eq!(
            game.manager.career_history[0].end_date.as_deref(),
            Some("2026-11-01")
        );
        assert!(game.manager.career_history[1].end_date.is_none());
    }

    /// Given the user on an open board stint at team1, his career entry there naming it
    /// When he switches to team3
    /// Then the team1 stint ends on the day of the switch, a new stint opens at team3 that day,
    ///      and each career entry names its own stint
    #[test]
    fn switch_manager_team_ends_the_old_board_stint_and_names_each_entry_its_own() {
        let mut game = make_game(50, true);
        game.manager.career_history.push(ManagerCareerEntry::open(
            "team1".to_string(),
            "Old FC".to_string(),
            "2026-07-01".to_string(),
        ));
        let manager_id = game.manager.id.clone();
        let old_stint =
            crate::board_state::open_stint(&mut game, &manager_id, "team1", "2026-07-01");

        switch_manager_team(&mut game, "team3", "2026-11-01").expect("the switch");

        let stint = |id: u64| {
            game.board
                .stints
                .iter()
                .find(|stint| stint.id == id)
                .expect("the stint")
        };
        let entries: Vec<(&str, Option<u64>)> = game
            .manager
            .career_history
            .iter()
            .map(|entry| (entry.team_id.as_str(), entry.stint_id))
            .collect();
        let new_stint = entries[1].1.expect("the new entry names its stint");
        assert_eq!(
            entries,
            vec![("team1", Some(old_stint)), ("team3", Some(new_stint))]
        );
        assert_eq!(stint(old_stint).ended_on.as_deref(), Some("2026-11-01"));
        assert_eq!(
            (
                stint(new_stint).club_id.as_str(),
                stint(new_stint).started_on.as_str(),
                stint(new_stint).ended_on.as_deref()
            ),
            ("team3", "2026-11-01", None)
        );
    }

    #[test]
    fn switch_manager_team_clears_old_team_manager_id() {
        let mut game = make_game(50, true);
        switch_manager_team(&mut game, "team3", "2026-11-01").unwrap();
        let old = game.teams.iter().find(|t| t.id == "team1").unwrap();
        assert!(old.manager_id.is_none());
    }

    #[test]
    fn switch_manager_team_sets_new_team_manager_id_and_team_id() {
        let mut game = make_game(50, true);
        switch_manager_team(&mut game, "team3", "2026-11-01").unwrap();
        assert_eq!(game.manager.team_id, Some("team3".to_string()));
        let new = game.teams.iter().find(|t| t.id == "team3").unwrap();
        assert_eq!(new.manager_id, Some("mgr1".to_string()));
    }

    #[test]
    fn switch_manager_team_resets_satisfaction_and_warnings() {
        let mut game = make_game(20, true);
        game.manager.warning_stage = 2;
        switch_manager_team(&mut game, "team3", "2026-11-01").unwrap();
        assert_eq!(game.manager.satisfaction, 50);
        assert_eq!(game.manager.warning_stage, 0);
    }

    #[test]
    fn switch_manager_team_errors_when_unemployed() {
        let mut game = make_game(10, false);
        let result = switch_manager_team(&mut game, "team3", "2026-11-01");
        assert!(result.is_err());
    }

    #[test]
    fn switch_manager_team_errors_for_same_team() {
        let mut game = make_game(50, true);
        let result = switch_manager_team(&mut game, "team1", "2026-11-01");
        assert!(result.is_err());
    }

    #[test]
    fn switch_manager_team_unknown_team_leaves_state_intact() {
        let mut game = make_game(50, true);
        let before_team_id = game.manager.team_id.clone();
        let before_old_team_manager = game
            .teams
            .iter()
            .find(|t| t.id == "team1")
            .and_then(|t| t.manager_id.clone());

        let result = switch_manager_team(&mut game, "no_such_team", "2026-11-01");

        assert!(result.is_err());
        // Manager is still at the old club; old club still references them.
        assert_eq!(game.manager.team_id, before_team_id);
        assert_eq!(
            game.teams
                .iter()
                .find(|t| t.id == "team1")
                .and_then(|t| t.manager_id.clone()),
            before_old_team_manager
        );
    }

    #[test]
    fn switch_manager_team_occupied_target_leaves_state_intact() {
        let mut game = make_game(50, true);
        // Park another manager at team3 so it isn't vacant.
        if let Some(t) = game.teams.iter_mut().find(|t| t.id == "team3") {
            t.manager_id = Some("mgr-other".to_string());
        }
        let before_team_id = game.manager.team_id.clone();

        let result = switch_manager_team(&mut game, "team3", "2026-11-01");

        assert!(result.is_err());
        assert_eq!(game.manager.team_id, before_team_id);
        // Old team's manager_id must NOT have been cleared by the failed switch.
        assert_eq!(
            game.teams
                .iter()
                .find(|t| t.id == "team1")
                .unwrap()
                .manager_id,
            Some("mgr1".to_string())
        );
    }

    #[test]
    fn switch_manager_team_backfills_missing_previous_career_entry() {
        // Reproduces a legacy save: manager is employed but no career_history
        // entry was ever pushed for the current tenure. The switch must still
        // close out the previous tenure rather than dropping it on the floor.
        let mut game = make_game(50, true);
        assert!(game.manager.career_history.is_empty());

        switch_manager_team(&mut game, "team3", "2026-11-01").unwrap();

        // Two entries: backfilled (now closed) for team1 + new open one for team3.
        assert_eq!(game.manager.career_history.len(), 2);
        let prev = &game.manager.career_history[0];
        assert_eq!(prev.team_id, "team1");
        assert_eq!(prev.end_date.as_deref(), Some("2026-11-01"));
        let next = &game.manager.career_history[1];
        assert_eq!(next.team_id, "team3");
        assert!(next.end_date.is_none());
    }

    #[test]
    fn check_job_offers_when_employed_generates_offer_from_better_club() {
        // make_game(_, true): manager rep 500, employed at team1 (rep 500),
        // team2 (rep 450, worse), team3 (rep 800, better).
        // Set days past the upper threshold to bypass the "not yet" branch.
        let mut game = make_game(50, true);
        game.days_since_last_job_offer = Some(20);

        check_job_offers(&mut game);

        let offers: Vec<_> = game
            .messages
            .iter()
            .filter(|m| m.id.starts_with("job_offer_"))
            .collect();
        assert_eq!(offers.len(), 1);
        // Only "better" club is team3 — never team1 (current) or team2 (worse).
        assert_eq!(offers[0].context.team_id.as_deref(), Some("team3"));
        // Timer reset after sending an offer.
        assert_eq!(game.days_since_last_job_offer, Some(0));
    }

    #[test]
    fn check_job_offers_when_employed_no_better_clubs_does_not_offer() {
        // Make every club worse than the current one.
        let mut game = make_game(50, true);
        game.days_since_last_job_offer = Some(20);
        for team in &mut game.teams {
            if team.id != "team1" {
                team.reputation = 100;
            }
        }

        check_job_offers(&mut game);

        let offers: Vec<_> = game
            .messages
            .iter()
            .filter(|m| m.id.starts_with("job_offer_"))
            .collect();
        assert!(offers.is_empty());
    }

    #[test]
    fn appoint_manager_dispatches_to_hire_when_unemployed() {
        let mut game = make_game(10, false);
        appoint_manager(&mut game, "team2", "2026-11-01").unwrap();
        assert_eq!(game.manager.team_id, Some("team2".to_string()));
        assert_eq!(game.manager.career_history.len(), 1);
        assert!(game.manager.career_history[0].end_date.is_none());
    }

    #[test]
    fn appoint_manager_dispatches_to_switch_when_employed() {
        let mut game = make_game(50, true);
        game.manager.career_history.push(ManagerCareerEntry {
            team_id: "team1".to_string(),
            team_name: "Old FC".to_string(),
            start_date: "2026-07-01".to_string(),
            end_date: None,
            matches: 0,
            wins: 0,
            draws: 0,
            losses: 0,
            best_league_position: None,
            stint_id: None,
        });

        appoint_manager(&mut game, "team3", "2026-11-01").unwrap();

        assert_eq!(game.manager.team_id, Some("team3".to_string()));
        // Old entry closed AND new entry opened — proof the switch path ran.
        assert_eq!(game.manager.career_history.len(), 2);
        assert_eq!(
            game.manager.career_history[0].end_date.as_deref(),
            Some("2026-11-01")
        );
        assert!(game.manager.career_history[1].end_date.is_none());
    }

    #[test]
    fn job_application_result_serializes_to_snake_case() {
        // Locks in the serde rename so the frontend wire format stays stable.
        assert_eq!(
            serde_json::to_string(&JobApplicationResult::Hired).unwrap(),
            "\"hired\""
        );
        assert_eq!(
            serde_json::to_string(&JobApplicationResult::SameTeam).unwrap(),
            "\"same_team\""
        );
        assert_eq!(
            serde_json::to_string(&JobApplicationResult::NotBetterClub).unwrap(),
            "\"not_better_club\""
        );
        assert_eq!(
            serde_json::to_string(&JobApplicationResult::AlreadyEmployed).unwrap(),
            "\"already_employed\""
        );
    }

    #[test]
    fn apply_job_offer_response_accept_returns_unavailable_effect_when_team_filled() {
        let mut game = make_game(10, false);
        game.teams
            .iter_mut()
            .find(|team| team.id == "team2")
            .unwrap()
            .manager_id = Some("mgr-ai".to_string());

        let msg = InboxMessage::new(
            "job_offer_team2_2026-11-01".to_string(),
            String::new(),
            String::new(),
            String::new(),
            "2026-11-01".to_string(),
        )
        .with_context(MessageContext {
            team_id: Some("team2".to_string()),
            ..Default::default()
        })
        .with_action(MessageAction {
            id: "respond_team2".to_string(),
            label: String::new(),
            action_type: ActionType::ChooseOption { options: vec![] },
            resolved: false,
            label_key: Some("be.msg.event.respond".to_string()),
        });
        game.messages.push(msg);

        let effect = apply_job_offer_response(
            &mut game,
            "job_offer_team2_2026-11-01",
            "respond_team2",
            "accept",
        )
        .expect("effect");

        assert_eq!(effect.i18n_key, "be.msg.jobOffer.effects.unavailable");
        assert_eq!(
            effect.i18n_params.get("team").map(String::as_str),
            Some("New FC")
        );
        assert!(effect.message.is_empty());
        assert_eq!(game.manager.team_id, None);
    }
}
