use std::collections::HashMap;

use crate::game::Game;
use chrono::{Datelike, NaiveDate};
use domain::league::FixtureStatus;
use domain::manager::{Manager, ManagerCareerEntry};
use domain::staff::{Staff, StaffRole};

pub(crate) const BASE_AI_MANAGER_SATISFACTION: i32 = 50;
const AI_MANAGER_REPLACEMENT_DELAY_DAYS: u32 = 7;
const USER_RIVALRY_SATISFACTION_PENALTY: i32 = 10;
const USER_RIVALRY_LOOKBACK_DAYS: i64 = 14;

/// The club's assistant manager, who steps up when an AI club falls vacant.
///
/// Only ever consulted for a club that has actually fallen vacant mid-career —
/// never at world start, where clubs get a newly invented manager instead. An
/// assistant manager exists to be an assistant manager; promoting one at setup
/// simply because the club had no manager yet took a hand-authored person and
/// put them in a job the author never wrote.
///
/// The assistant and nobody else. This used to fall back to whichever staff
/// member's id sorted first, which put a physio in the dugout — a promotion the
/// role never implies, and one both the modding docs and the editor's help text
/// say does not happen. A club with staff but no assistant gets an invented
/// manager instead, the same as a club with no staff at all.
///
/// The stand-in keeps their staff record. They are covering the post, not
/// vacating their own, so the same person appears as both — deliberately, and
/// as one record referenced twice rather than a copy.
fn manager_seed_staff<'a>(staff: &'a [Staff], team_id: &str) -> Option<&'a Staff> {
    staff.iter().find(|member| {
        member.team_id.as_deref() == Some(team_id) && member.role == StaffRole::AssistantManager
    })
}

fn next_seeded_manager_id(game: &Game, team_id: &str, source_staff: &Staff) -> String {
    let base_id = format!("mgr_{}_{}", team_id, source_staff.id);
    if !manager_id_in_use(game, &base_id) {
        return base_id;
    }

    let mut sequence = 2;
    loop {
        let candidate = format!("{}_{}", base_id, sequence);
        if !manager_id_in_use(game, &candidate) {
            return candidate;
        }
        sequence += 1;
    }
}

/// A stand-in's standing, derived from the stand-in.
///
/// Deliberately not the club's reputation, which is what this used to take: a
/// manager carried a standing they had not earned, and being at a big club was
/// itself what made them well regarded. `coaching` is the attribute that most
/// directly says "can run a football team", mapped onto `CREATED_REPUTATION`, the
/// band `generate_random_unemployed_manager` draws from, so that a stand-in and
/// a manager off the market are comparable.
fn stand_in_manager_reputation(source_staff: &Staff) -> u32 {
    const PER_POINT: u32 = 5;
    domain::manager::CREATED_REPUTATION.start()
        + u32::from(source_staff.attributes.coaching.min(100)) * PER_POINT
}

/// A stable id for a club's invented manager, in the shape of the stand-in ids.
fn next_generated_manager_id(game: &Game, team_id: &str) -> String {
    let base_id = format!("mgr_{}", team_id);
    if !manager_id_in_use(game, &base_id) {
        return base_id;
    }

    let mut sequence = 2;
    loop {
        let candidate = format!("{}_{}", base_id, sequence);
        if !manager_id_in_use(game, &candidate) {
            return candidate;
        }
        sequence += 1;
    }
}

/// Whether `id` belongs to anyone on record, the archive included: an archived record is
/// insert-only by id, so a new manager reusing its id would never be saved.
fn manager_id_in_use(game: &Game, id: &str) -> bool {
    game.managers
        .iter()
        .chain(&game.retired_managers)
        .any(|manager| manager.id == id)
}

/// Invent a manager for a club that has none, leaving its staff untouched.
fn create_generated_manager(game: &Game, team_id: &str) -> Option<Manager> {
    let team = game.teams.iter().find(|team| team.id == team_id)?;
    let opening_year = game.clock.current_date.year().max(0) as u32;

    // The generator mints a v4 UUID, which no seed controls — and a manager id
    // reaches `season_awards`, so leaving it random made `generate_past_world_history`
    // non-reproducible. Derived from the club instead: stable, unique, readable.
    //
    // The id is also what seeds the person, rather than the club: a club that
    // falls vacant twice in one year would otherwise be handed a byte-identical
    // twin of the manager it just sacked, differing only in the `_2` suffix.
    let manager_id = next_generated_manager_id(game, team_id);
    let mut manager = crate::generator::generated_manager_for(team, &manager_id, opening_year);
    manager.id = manager_id;
    // From the constant rather than left at the generator's own 50, which is the
    // same number today. Both ways of appointing an AI manager have to start them
    // at the same standing with the board: this is the vacancy path now too, and
    // a manager appointed below the sacking threshold would be dismissed by the
    // club that had just hired them.
    manager.satisfaction = BASE_AI_MANAGER_SATISFACTION as u8;
    manager.hire(team.id.clone());
    manager.career_history.push(ManagerCareerEntry::open(
        team.id.clone(),
        team.name.clone(),
        game.clock.current_date.format("%Y-%m-%d").to_string(),
    ));
    Some(manager)
}

fn create_seeded_manager(
    game: &Game,
    team_id: &str,
    source_staff: &Staff,
    manager_id: String,
) -> Option<Manager> {
    let team = game.teams.iter().find(|team| team.id == team_id)?;
    let nationality = if source_staff.nationality.is_empty() {
        // The club's footballing nation where it has one, matching every other
        // path that derives a person's nationality from their club; `country`
        // alone would quietly disagree with them.
        crate::generator::team_local_nationality(team).to_string()
    } else {
        source_staff.nationality.clone()
    };

    let mut manager = Manager::new(
        manager_id,
        source_staff.first_name.clone(),
        source_staff.last_name.clone(),
        source_staff.date_of_birth.clone(),
        nationality,
    );
    manager.reputation = stand_in_manager_reputation(source_staff);
    manager.satisfaction = BASE_AI_MANAGER_SATISFACTION as u8;
    manager.fan_approval = 50;
    manager.interim = true;
    manager.hire(team.id.clone());
    manager.career_history.push(ManagerCareerEntry::open(
        team.id.clone(),
        team.name.clone(),
        game.clock.current_date.format("%Y-%m-%d").to_string(),
    ));
    Some(manager)
}

fn ai_manager_satisfaction(form: &[String]) -> u8 {
    let mut satisfaction = BASE_AI_MANAGER_SATISFACTION;

    for result in form {
        match result.as_str() {
            "W" => satisfaction += 8,
            "D" => satisfaction += 1,
            "L" => satisfaction -= 12,
            _ => {}
        }
    }

    if form.iter().rev().take(4).count() == 4
        && form.iter().rev().take(4).all(|result| result == "L")
    {
        satisfaction -= 12;
    }

    satisfaction.clamp(0, 100) as u8
}

/// League dates on which each club lost to the user in the last fortnight. Built once per
/// daily satisfaction pass so each manager only applies his own appointment cutoff.
fn recent_defeats_to_user(game: &Game) -> HashMap<&str, Vec<&str>> {
    let Some(user_team_id) = game.manager.team_id.as_deref() else {
        return HashMap::new();
    };
    let current_date = game.clock.current_date.date_naive();
    let mut dates: HashMap<&str, Vec<&str>> = HashMap::new();
    for fixture in game
        .competitions_in_play()
        .iter()
        .flat_map(|competition| &competition.fixtures)
        .filter(|fixture| {
            fixture.counts_for_league_standings()
                && fixture.status == domain::league::FixtureStatus::Completed
        })
    {
        let Some(result) = fixture.result.as_ref() else {
            continue;
        };
        let (opponent_id, opponent_lost) = if fixture.home_team_id == user_team_id {
            (
                fixture.away_team_id.as_str(),
                result.away_goals < result.home_goals,
            )
        } else if fixture.away_team_id == user_team_id {
            (
                fixture.home_team_id.as_str(),
                result.home_goals < result.away_goals,
            )
        } else {
            continue;
        };
        if !opponent_lost {
            continue;
        }
        let within_lookback = NaiveDate::parse_from_str(&fixture.date, "%Y-%m-%d")
            .ok()
            .is_some_and(|date| {
                (0..=USER_RIVALRY_LOOKBACK_DAYS).contains(&(current_date - date).num_days())
            });
        if !within_lookback {
            continue;
        }
        dates
            .entry(opponent_id)
            .or_default()
            .push(fixture.date.as_str());
    }
    dates
}

/// A defeat to the user's club in the last fortnight, if it came after the manager took charge
/// (`since`, an ISO date): his predecessor's defeat is not his.
fn rivalry_penalty_from(
    defeats: &HashMap<&str, Vec<&str>>,
    team_id: &str,
    since: Option<&str>,
) -> i32 {
    let recent_loss = defeats.get(team_id).is_some_and(|dates| {
        dates
            .iter()
            .any(|date| since.is_none_or(|since| !played_before_he_took_charge(date, since)))
    });
    if recent_loss {
        USER_RIVALRY_SATISFACTION_PENALTY
    } else {
        0
    }
}

#[cfg(test)]
fn recent_loss_to_user_penalty(game: &Game, team_id: &str, since: Option<&str>) -> i32 {
    rivalry_penalty_from(&recent_defeats_to_user(game), team_id, since)
}

/// The day a manager took charge of his current club: the start of his open stint there. None for
/// a manager out of work, or a record without one (an old save).
pub(crate) fn took_charge_on(manager: &Manager) -> Option<&str> {
    let club = manager.team_id.as_deref()?;
    manager
        .current_stint(club)
        .map(|entry| entry.start_date.as_str())
}

/// Whether a match on `date` was played before the manager took charge on `since`. Both are ISO
/// dates, which order as strings. A match on the day he took charge was played before it: a club
/// appoints at the end of the day, after its matches.
fn played_before_he_took_charge(date: &str, since: &str) -> bool {
    date <= since
}

/// The dates of every league match each club has played through the match engine: the matches its
/// `form` records, so the count and the form cover the same matches. `turn::post_match` writes
/// form for league fixtures only, and only for a match the engine played, which keeps a report. A
/// fixture settled by scoreline alone (a dormant league, a stranded fixture repaired) has no report
/// and writes no form; nor does a cup tie. Counting either would pull one of the predecessor's
/// results into the new manager's window.
fn finished_match_dates(game: &Game) -> HashMap<&str, Vec<&str>> {
    let mut dates: HashMap<&str, Vec<&str>> = HashMap::new();
    for fixture in game
        .competitions
        .iter()
        .flat_map(|competition| &competition.fixtures)
        .filter(|fixture| {
            fixture.status == FixtureStatus::Completed
                && fixture.counts_for_league_standings()
                && fixture
                    .result
                    .as_ref()
                    .is_some_and(|result| result.report.is_some())
        })
    {
        for team_id in [fixture.home_team_id.as_str(), fixture.away_team_id.as_str()] {
            dates
                .entry(team_id)
                .or_default()
                .push(fixture.date.as_str());
        }
    }
    dates
}

/// The club's results under its current manager: its latest `form`, cut to the matches it has
/// finished since he took charge (league matches, as form is). A manager with no open stint is judged
/// on the whole form.
///
/// The board judges the manager on his own results. It used to read the club's last five whoever
/// had played them, so the assistant who covered after a sacking inherited the run that got his
/// predecessor sacked and was sacked in turn two days later, again and again until the club won
/// (#1164).
fn results_in_charge<'a>(
    form: &'a [String],
    club_match_dates: Option<&[&str]>,
    since: Option<&str>,
) -> &'a [String] {
    let Some(since) = since else {
        return form;
    };
    let matches_in_charge = club_match_dates.map_or(0, |dates| {
        dates
            .iter()
            .filter(|date| !played_before_he_took_charge(date, since))
            .count()
    });
    &form[form.len().saturating_sub(matches_in_charge)..]
}

fn team_has_manager_history(game: &Game, team_id: &str) -> bool {
    game.managers
        .iter()
        .chain(&game.retired_managers)
        .any(|manager| {
            manager.team_id.as_deref() == Some(team_id)
                || manager
                    .career_history
                    .iter()
                    .any(|entry| entry.team_id == team_id)
        })
}

pub fn seed_ai_managers(game: &mut Game) {
    if game.manager_id.is_empty() {
        game.manager_id = game.manager.id.clone();
    }
    game.sync_user_manager_record();

    let user_team_id = game.manager.team_id.clone();

    let team_ids_to_seed: Vec<String> = game
        .teams
        .iter()
        .filter(|team| Some(team.id.clone()) != user_team_id)
        .filter(|team| {
            team.manager_id
                .as_ref()
                .and_then(|manager_id| {
                    game.managers
                        .iter()
                        .find(|manager| &manager.id == manager_id)
                })
                .is_none()
        })
        .filter(|team| !team_has_manager_history(game, &team.id))
        .map(|team| team.id.clone())
        .collect();

    for team_id in team_ids_to_seed {
        let Some(manager) = create_generated_manager(game, &team_id) else {
            continue;
        };
        if let Some(team) = game.teams.iter_mut().find(|team| team.id == team_id) {
            team.manager_id = Some(manager.id.clone());
        }
        crate::job_offers::expire_outstanding_job_offers_for_team(game, &team_id);
        game.managers.push(manager);
    }

    game.sync_user_manager_record();
}

pub fn process_vacant_ai_clubs(game: &mut Game) {
    let user_team_id = game.manager.team_id.clone();

    let occupied_team_ids: Vec<String> = game
        .teams
        .iter()
        .filter(|team| team.manager_id.is_some())
        .map(|team| team.id.clone())
        .collect();
    for team_id in occupied_team_ids {
        game.vacant_team_days.remove(&team_id);
    }

    let vacant_team_ids: Vec<String> = game
        .teams
        .iter()
        .filter(|team| Some(team.id.clone()) != user_team_id)
        .filter(|team| team.manager_id.is_none())
        .map(|team| team.id.clone())
        .collect();

    for team_id in vacant_team_ids {
        let days_vacant = game.vacant_team_days.get(&team_id).copied().unwrap_or(0) + 1;
        game.vacant_team_days.insert(team_id.clone(), days_vacant);

        if days_vacant < AI_MANAGER_REPLACEMENT_DELAY_DAYS {
            continue;
        }

        // The assistant covers the post if the club has one; otherwise the club
        // appoints someone new. Never a coach or a physio moved sideways into the
        // dugout, and never left vacant either — nothing else fills an AI club's
        // post today (issue #477), so returning early here would strand it.
        let appointment = match manager_seed_staff(&game.staff, &team_id) {
            Some(source_staff) => {
                let manager_id = next_seeded_manager_id(game, &team_id, source_staff);
                create_seeded_manager(game, &team_id, source_staff, manager_id)
            }
            None => create_generated_manager(game, &team_id),
        };
        let Some(manager) = appointment else {
            continue;
        };
        let team_name = game
            .teams
            .iter()
            .find(|team| team.id == team_id)
            .map(|team| team.name.clone())
            .unwrap_or_else(|| team_id.clone());
        let today = game.clock.current_date.format("%Y-%m-%d").to_string();

        if let Some(team) = game.teams.iter_mut().find(|team| team.id == team_id) {
            team.manager_id = Some(manager.id.clone());
        }
        crate::job_offers::expire_outstanding_job_offers_for_team(game, &team_id);
        game.news.push(crate::news::managerial_appointment_article(
            &manager.id,
            &manager.full_name(),
            &team_id,
            &team_name,
            &today,
        ));
        game.managers.push(manager);
        game.vacant_team_days.remove(&team_id);
    }

    game.sync_user_manager_record();
}

pub fn update_ai_manager_satisfaction(game: &mut Game) {
    let user_manager_id = if game.manager_id.is_empty() {
        game.manager.id.clone()
    } else {
        game.manager_id.clone()
    };

    let match_dates = finished_match_dates(game);
    let defeats = recent_defeats_to_user(game);
    let judged: Vec<(usize, u8)> = game
        .managers
        .iter()
        .enumerate()
        .filter(|(_, manager)| manager.id != user_manager_id)
        .filter_map(|(index, manager)| {
            let team_id = manager.team_id.as_deref()?;
            let team = game.teams.iter().find(|team| team.id == team_id)?;
            let since = took_charge_on(manager);
            let results = results_in_charge(
                &team.form,
                match_dates.get(team_id).map(Vec::as_slice),
                since,
            );
            let base_satisfaction = i32::from(ai_manager_satisfaction(results));
            let adjusted_satisfaction = (base_satisfaction
                - rivalry_penalty_from(&defeats, team_id, since))
            .clamp(0, 100) as u8;
            Some((index, adjusted_satisfaction))
        })
        .collect();

    for (index, satisfaction) in judged {
        game.managers[index].satisfaction = satisfaction;
    }
}

#[cfg(test)]
mod tests {
    use super::{
        BASE_AI_MANAGER_SATISFACTION, process_vacant_ai_clubs, seed_ai_managers,
        update_ai_manager_satisfaction,
    };
    use crate::clock::GameClock;
    use crate::game::Game;
    use chrono::{TimeZone, Utc};
    use domain::league::{Fixture, FixtureCompetition, FixtureStatus, League, MatchResult};
    use domain::manager::Manager;
    use domain::message::{ActionType, InboxMessage, MessageAction, MessageContext};
    use domain::staff::{Staff, StaffAttributes, StaffRole};
    use domain::team::Team;

    fn make_team(id: &str, name: &str) -> Team {
        Team::new(
            id.to_string(),
            name.to_string(),
            name[..3].to_string(),
            "England".to_string(),
            "Testville".to_string(),
            "Test Ground".to_string(),
            20_000,
        )
    }

    fn make_staff(
        id: &str,
        team_id: &str,
        role: StaffRole,
        first_name: &str,
        last_name: &str,
    ) -> Staff {
        let mut staff = Staff::new(
            id.to_string(),
            first_name.to_string(),
            last_name.to_string(),
            "1980-01-01".to_string(),
            role,
            StaffAttributes {
                coaching: 60,
                judging_ability: 60,
                judging_potential: 60,
                physiotherapy: 20,
            },
        );
        staff.nationality = "England".to_string();
        staff.team_id = Some(team_id.to_string());
        staff
    }

    /// Sack a club's manager, one day short of the replacement delay.
    ///
    /// Through the real firing path rather than by emptying `game.managers`: a
    /// sacked manager's record *stays*, unemployed, and that is what makes the
    /// club's next invented manager id collide and so be a different person.
    /// A fixture that deleted the record would hide the collision entirely.
    ///
    /// `process_vacant_ai_clubs` does nothing until a club has been vacant for
    /// `AI_MANAGER_REPLACEMENT_DELAY_DAYS`, and it counts the current day itself —
    /// so priming the count is what makes a single call actually appoint someone.
    fn vacate_club(game: &mut Game, team_id: &str) {
        let today = game.clock.current_date.format("%Y-%m-%d").to_string();
        assert!(
            crate::firing::fire_ai_manager_for_team(game, team_id, &today),
            "the fixture's club had no manager to sack"
        );
        game.vacant_team_days.insert(
            team_id.to_string(),
            super::AI_MANAGER_REPLACEMENT_DELAY_DAYS - 1,
        );
    }

    fn make_game() -> Game {
        let clock = GameClock::new(Utc.with_ymd_and_hms(2026, 7, 1, 12, 0, 0).unwrap());
        let mut manager = Manager::new(
            "mgr1".to_string(),
            "Alex".to_string(),
            "Boss".to_string(),
            "1980-01-01".to_string(),
            "England".to_string(),
        );
        manager.hire("team1".to_string());

        let mut user_team = make_team("team1", "Test FC");
        user_team.manager_id = Some("mgr1".to_string());
        let rival_team = make_team("team2", "Rival FC");

        Game::new(
            clock,
            manager,
            vec![user_team, rival_team],
            vec![],
            vec![
                make_staff(
                    "staff1",
                    "team1",
                    StaffRole::AssistantManager,
                    "Amy",
                    "Assistant",
                ),
                make_staff(
                    "staff2",
                    "team2",
                    StaffRole::AssistantManager,
                    "Marco",
                    "Rossi",
                ),
            ],
            vec![],
        )
    }

    /// The club's manager took charge on `date` (his open stint's start).
    fn in_charge_since(game: &mut Game, team_id: &str, date: &str) {
        let manager = game
            .managers
            .iter_mut()
            .find(|manager| manager.team_id.as_deref() == Some(team_id))
            .expect("the club has a manager");
        let stint = manager
            .career_history
            .iter_mut()
            .find(|entry| entry.end_date.is_none())
            .expect("the manager has an open stint");
        stint.start_date = date.to_string();
    }

    /// A report as the match engine keeps one for a match it played.
    fn engine_report() -> domain::league::CompactMatchReport {
        let stats = domain::league::CompactTeamMatchStats {
            possession_pct: 50,
            shots: 10,
            shots_on_target: 4,
            fouls: 10,
            corners: 5,
            yellow_cards: 1,
            red_cards: 0,
        };
        domain::league::CompactMatchReport {
            total_minutes: 90,
            home_stats: stats.clone(),
            away_stats: stats,
            events: vec![],
        }
    }

    /// The club played a league match through the engine on `date` against a club the user does not
    /// manage, and its form records the result ("W" or "L"), as `turn::post_match` writes form for
    /// a league match the engine played.
    fn finished_a_match(game: &mut Game, team_id: &str, date: &str, result: &str) {
        if game.competitions.is_empty() {
            game.competitions.push(League {
                id: "league".to_string(),
                name: "League".to_string(),
                season: 1,
                ..Default::default()
            });
        }
        let won = result == "W";
        game.competitions[0].fixtures.push(Fixture {
            id: format!("{team_id}-{date}"),
            date: date.to_string(),
            home_team_id: team_id.to_string(),
            away_team_id: "elsewhere".to_string(),
            status: FixtureStatus::Completed,
            result: Some(MatchResult {
                home_goals: u8::from(won),
                away_goals: u8::from(!won),
                home_scorers: vec![],
                away_scorers: vec![],
                report: Some(engine_report()),
                home_penalties: None,
                away_penalties: None,
            }),
            ..Fixture::default()
        });
        game.teams
            .iter_mut()
            .find(|team| team.id == team_id)
            .expect("the club exists")
            .form
            .push(result.to_string());
    }

    fn satisfaction_at(game: &Game, team_id: &str) -> u8 {
        game.managers
            .iter()
            .find(|manager| manager.team_id.as_deref() == Some(team_id))
            .expect("the club has a manager")
            .satisfaction
    }

    fn on_record(game: &mut Game, id: &str) {
        game.retired_managers.push(Manager::new(
            id.to_string(),
            "Former".to_string(),
            "Manager".to_string(),
            "1950-01-01".to_string(),
            "England".to_string(),
        ));
    }

    fn manager_id_of(game: &Game, team_id: &str) -> Option<String> {
        game.teams
            .iter()
            .find(|team| team.id == team_id)
            .and_then(|team| team.manager_id.clone())
    }

    fn vacant_long_enough(game: &mut Game, team_id: &str) {
        game.vacant_team_days.insert(
            team_id.to_string(),
            super::AI_MANAGER_REPLACEMENT_DELAY_DAYS - 1,
        );
    }

    /// Given an AI club with no manager at world start
    /// When managers are seeded
    /// Then the invented manager's id is the club's own readable one, `mgr_<club>`
    #[test]
    fn a_clubs_first_invented_manager_is_named_after_the_club() {
        let mut game = make_game();

        seed_ai_managers(&mut game);

        assert_eq!(manager_id_of(&game, "team2").as_deref(), Some("mgr_team2"));
    }

    /// Given a vacant AI club with no assistant, whose readable id `mgr_<club>` is already on record
    /// When the vacancy is filled
    /// Then the invented manager takes the next free id, not the one on record
    #[test]
    fn an_invented_manager_whose_id_is_on_record_takes_the_next_free_one() {
        let mut game = make_game();
        game.staff
            .retain(|member| member.team_id.as_deref() != Some("team2"));
        on_record(&mut game, "mgr_team2");
        vacant_long_enough(&mut game, "team2");

        process_vacant_ai_clubs(&mut game);

        assert_eq!(
            manager_id_of(&game, "team2").as_deref(),
            Some("mgr_team2_2")
        );
    }

    /// Given a vacant AI club with an assistant manager
    /// When the vacancy is filled
    /// Then the stand-in's id is the readable `mgr_<club>_<assistant>`
    #[test]
    fn a_clubs_first_stand_in_is_named_after_the_club_and_the_assistant() {
        let mut game = make_game();
        vacant_long_enough(&mut game, "team2");

        process_vacant_ai_clubs(&mut game);

        assert_eq!(
            manager_id_of(&game, "team2").as_deref(),
            Some("mgr_team2_staff2")
        );
    }

    /// Given a vacant AI club with an assistant, whose readable stand-in id is already on record
    /// When the vacancy is filled
    /// Then the stand-in takes the next free id, not the one on record
    #[test]
    fn a_stand_in_whose_id_is_on_record_takes_the_next_free_one() {
        let mut game = make_game();
        on_record(&mut game, "mgr_team2_staff2");
        vacant_long_enough(&mut game, "team2");

        process_vacant_ai_clubs(&mut game);

        assert_eq!(
            manager_id_of(&game, "team2").as_deref(),
            Some("mgr_team2_staff2_2")
        );
    }

    #[test]
    fn seed_ai_managers_assigns_missing_manager_to_ai_club() {
        let mut game = make_game();

        seed_ai_managers(&mut game);

        let rival_team = game.teams.iter().find(|team| team.id == "team2").unwrap();
        assert!(rival_team.manager_id.is_some());
        assert_eq!(game.managers.len(), 2);
    }

    /// A club without a manager gets a new person, not its assistant manager.
    ///
    /// Clubs used to be given a manager copied from the identity of their
    /// assistant, which left one person holding two jobs — and where the
    /// assistant was hand-authored, handed a package author's work to a role
    /// they never wrote.
    ///
    /// Asserted field by field against the assistant read out of `game.staff`,
    /// not against a name literal: the old code copied name *and* date of birth,
    /// so a check that only one of them differs would pass a half-regression.
    /// Nationality is deliberately not asserted — an English club's invented
    /// manager may legitimately also be English.
    #[test]
    fn world_start_invents_a_manager_instead_of_promoting_the_assistant() {
        let mut game = make_game();
        let assistant = game
            .staff
            .iter()
            .find(|member| member.id == "staff2")
            .cloned()
            .expect("team2 has an authored assistant");

        seed_ai_managers(&mut game);

        let manager = game
            .managers
            .iter()
            .find(|manager| manager.team_id.as_deref() == Some("team2"))
            .expect("team2 has a manager");
        assert_ne!(
            (&manager.first_name, &manager.last_name),
            (&assistant.first_name, &assistant.last_name),
            "the manager took the assistant's name"
        );
        assert_ne!(
            manager.date_of_birth, assistant.date_of_birth,
            "the manager took the assistant's date of birth"
        );
    }

    #[test]
    fn an_authored_assistant_manager_is_untouched_by_world_start() {
        let mut game = make_game();
        let before = game.staff.len();

        seed_ai_managers(&mut game);

        assert_eq!(before, game.staff.len(), "staff were added or removed");
        let assistant = game
            .staff
            .iter()
            .find(|member| member.id == "staff2")
            .expect("the authored assistant is still on the staff list");
        assert_eq!(assistant.role, StaffRole::AssistantManager);
        assert_eq!(assistant.team_id.as_deref(), Some("team2"));
    }

    /// A manager's standing is their own. Taking the club's meant a manager
    /// carried a reputation they had not earned.
    #[test]
    fn a_generated_managers_reputation_is_not_the_clubs() {
        let mut game = make_game();
        if let Some(team) = game.teams.iter_mut().find(|team| team.id == "team2") {
            team.reputation = 913;
        }

        seed_ai_managers(&mut game);

        let manager = game
            .managers
            .iter()
            .find(|manager| manager.team_id.as_deref() == Some("team2"))
            .expect("team2 has a manager");
        assert_ne!(manager.reputation, 913, "the club's reputation was copied");
        assert!(
            (200..=700).contains(&manager.reputation),
            "outside the band the manager market draws from: {}",
            manager.reputation
        );
    }

    /// The one case where a stand-in is right: an AI club left without a
    /// manager. The assistant covers the post and keeps their own job.
    #[test]
    fn an_assistant_steps_up_when_an_ai_club_falls_vacant_and_stays_on_staff() {
        let mut game = make_game();
        seed_ai_managers(&mut game);
        let assistant = game
            .staff
            .iter()
            .find(|member| member.id == "staff2")
            .cloned()
            .expect("team2 has an authored assistant");

        vacate_club(&mut game, "team2");

        process_vacant_ai_clubs(&mut game);

        let stand_in = game
            .managers
            .iter()
            .find(|manager| manager.team_id.as_deref() == Some("team2"))
            .expect("the vacant club has a manager again");
        assert_eq!(
            (&stand_in.first_name, &stand_in.last_name),
            (&assistant.first_name, &assistant.last_name),
            "the assistant did not step up for the vacant club"
        );
        assert!(
            game.staff.iter().any(|member| member.id == "staff2"),
            "the stand-in was taken off the staff list"
        );
    }

    /// A vacant club with staff but no assistant appoints someone new.
    ///
    /// The stand-in lookup used to fall back to whichever staff member's id
    /// sorted first, so a club whose only employee was a physio put the physio in
    /// the dugout. Returning nothing instead is no better: nothing else fills an
    /// AI club's post (issue #477), so the club would stay vacant for good.
    #[test]
    fn a_vacant_club_with_no_assistant_appoints_a_new_manager_rather_than_its_physio() {
        let mut game = make_game();
        game.staff
            .retain(|member| member.team_id.as_deref() != Some("team2"));
        game.staff.push(make_staff(
            "staff-physio",
            "team2",
            StaffRole::Physio,
            "Pat",
            "Physio",
        ));
        seed_ai_managers(&mut game);

        vacate_club(&mut game, "team2");

        process_vacant_ai_clubs(&mut game);

        let manager = game
            .managers
            .iter()
            .find(|manager| manager.team_id.as_deref() == Some("team2"))
            .expect("the vacant club has a manager again");
        assert_ne!(
            (&manager.first_name, &manager.last_name),
            (&"Pat".to_string(), &"Physio".to_string()),
            "the physio was moved sideways into the dugout"
        );
        let physio = game
            .staff
            .iter()
            .find(|member| member.id == "staff-physio")
            .expect("the physio is still on the staff list");
        assert_eq!(physio.role, StaffRole::Physio, "the physio's role changed");
    }

    /// Two spells at one club must be two people, not the same one twice.
    ///
    /// An invented manager is seeded so the world reproduces, and seeding on the
    /// club id meant a club that went through two managers in a year was handed a
    /// byte-identical twin of the one it had just lost.
    #[test]
    fn a_club_that_falls_vacant_twice_gets_two_different_managers() {
        let mut game = make_game();
        game.staff
            .retain(|member| member.team_id.as_deref() != Some("team2"));
        seed_ai_managers(&mut game);
        let first = game
            .managers
            .iter()
            .find(|manager| manager.team_id.as_deref() == Some("team2"))
            .cloned()
            .expect("team2 has a manager");

        vacate_club(&mut game, "team2");
        process_vacant_ai_clubs(&mut game);

        let second = game
            .managers
            .iter()
            .find(|manager| manager.team_id.as_deref() == Some("team2"))
            .expect("team2 has a manager again");
        assert_ne!(first.id, second.id, "the same manager record was reused");
        assert_ne!(
            (
                &first.first_name,
                &first.last_name,
                &first.date_of_birth,
                first.reputation
            ),
            (
                &second.first_name,
                &second.last_name,
                &second.date_of_birth,
                second.reputation
            ),
            "the replacement is a twin of the manager the club just lost"
        );
    }

    /// Taking over a club fires its manager to make room for the player, so the
    /// post is filled. The assistant must not be handed a job the user holds.
    #[test]
    fn the_users_own_club_is_never_given_another_manager() {
        let mut game = make_game();

        seed_ai_managers(&mut game);

        let user_team = game.teams.iter().find(|team| team.id == "team1").unwrap();
        assert_eq!(
            user_team.manager_id.as_deref(),
            Some("mgr1"),
            "the user's club was given a different manager"
        );
        assert!(
            !game.managers.iter().any(|manager| {
                manager.team_id.as_deref() == Some("team1") && manager.id != "mgr1"
            }),
            "a second manager was created for the user's club"
        );
    }

    #[test]
    fn update_ai_manager_satisfaction_penalizes_heavy_losing_run() {
        let mut game = make_game();
        seed_ai_managers(&mut game);
        in_charge_since(&mut game, "team2", "2026-06-01");
        for date in ["2026-06-05", "2026-06-12", "2026-06-19", "2026-06-26"] {
            finished_a_match(&mut game, "team2", date, "L");
        }

        update_ai_manager_satisfaction(&mut game);

        let rival_manager = game
            .managers
            .iter()
            .find(|manager| manager.team_id.as_deref() == Some("team2"))
            .unwrap();
        assert!(
            rival_manager.satisfaction <= 10,
            "Four straight defeats should push an AI manager into the firing zone"
        );
    }

    #[test]
    fn update_ai_manager_satisfaction_penalizes_recent_loss_to_user_more_heavily() {
        let mut baseline_game = make_game();
        seed_ai_managers(&mut baseline_game);
        in_charge_since(&mut baseline_game, "team2", "2026-06-01");
        finished_a_match(&mut baseline_game, "team2", "2026-06-10", "W");
        finished_a_match(&mut baseline_game, "team2", "2026-06-20", "L");

        let mut rivalry_game = baseline_game.clone();
        rivalry_game.competitions[0].fixtures.push(Fixture {
            id: "fixture-user-rival".to_string(),
            matchday: 1,
            date: "2026-07-01".to_string(),
            home_team_id: "team2".to_string(),
            away_team_id: "team1".to_string(),
            status: FixtureStatus::Completed,
            result: Some(MatchResult {
                home_goals: 0,
                away_goals: 1,
                home_scorers: vec![],
                away_scorers: vec![],
                report: None,
                home_penalties: None,
                away_penalties: None,
            }),
            ..Fixture::default()
        });

        update_ai_manager_satisfaction(&mut baseline_game);
        update_ai_manager_satisfaction(&mut rivalry_game);

        let baseline = baseline_game
            .managers
            .iter()
            .find(|manager| manager.team_id.as_deref() == Some("team2"))
            .unwrap()
            .satisfaction;
        let rivalry = rivalry_game
            .managers
            .iter()
            .find(|manager| manager.team_id.as_deref() == Some("team2"))
            .unwrap()
            .satisfaction;

        assert!(
            rivalry < baseline,
            "A recent defeat to the user should hit AI manager satisfaction harder than the same form alone"
        );
    }

    /// Given a club that lost its last five matches, and a manager who took charge the day after
    ///      the fifth
    /// When the board judges its managers, and then decides whom to warn or sack
    /// Then he keeps the standing a new manager starts with (50), and is neither warned nor
    ///      sacked: his predecessor's results are not his (#1164: he was sacked two days in)
    #[test]
    fn a_new_manager_is_not_judged_on_his_predecessors_results() {
        let mut game = make_game();
        seed_ai_managers(&mut game);
        for date in [
            "2026-06-02",
            "2026-06-06",
            "2026-06-10",
            "2026-06-14",
            "2026-06-18",
        ] {
            finished_a_match(&mut game, "team2", date, "L");
        }
        in_charge_since(&mut game, "team2", "2026-06-19");

        update_ai_manager_satisfaction(&mut game);
        crate::firing::check_manager_firing(&mut game);

        let manager = game
            .managers
            .iter()
            .find(|manager| manager.team_id.as_deref() == Some("team2"))
            .expect("the club still has its manager");
        assert_eq!(
            (manager.satisfaction, manager.warning_stage),
            (BASE_AI_MANAGER_SATISFACTION as u8, 0)
        );
    }

    /// Given a club that lost its last five league matches, and a manager who took charge after
    ///      them and has played one cup tie since
    /// When the board judges him
    /// Then he keeps 50: the cup tie is not in the club's form, so it does not pull one of his
    ///      predecessor's league defeats into his window
    #[test]
    fn a_cup_tie_does_not_pull_a_predecessors_result_into_his_window() {
        let mut game = make_game();
        seed_ai_managers(&mut game);
        for date in [
            "2026-06-02",
            "2026-06-06",
            "2026-06-10",
            "2026-06-14",
            "2026-06-18",
        ] {
            finished_a_match(&mut game, "team2", date, "L");
        }
        in_charge_since(&mut game, "team2", "2026-06-19");
        game.competitions[0].fixtures.push(Fixture {
            id: "team2-cup-tie".to_string(),
            date: "2026-06-24".to_string(),
            home_team_id: "team2".to_string(),
            away_team_id: "elsewhere".to_string(),
            competition: FixtureCompetition::Cup,
            status: FixtureStatus::Completed,
            result: Some(MatchResult {
                home_goals: 1,
                away_goals: 0,
                home_scorers: vec![],
                away_scorers: vec![],
                report: None,
                home_penalties: None,
                away_penalties: None,
            }),
            ..Fixture::default()
        });

        update_ai_manager_satisfaction(&mut game);

        assert_eq!(
            satisfaction_at(&game, "team2"),
            BASE_AI_MANAGER_SATISFACTION as u8
        );
    }

    /// Given a manager from an old save, with no open stint on record, whose club lost its last
    ///      four league matches
    /// When the board judges him
    /// Then he is judged on the club's whole form, as before stints were kept: four defeats and the
    ///      losing-run penalty take him to 0
    #[test]
    fn a_manager_without_an_open_stint_is_judged_on_the_whole_form() {
        let mut game = make_game();
        seed_ai_managers(&mut game);
        for date in ["2026-06-05", "2026-06-12", "2026-06-19", "2026-06-26"] {
            finished_a_match(&mut game, "team2", date, "L");
        }
        game.managers
            .iter_mut()
            .find(|manager| manager.team_id.as_deref() == Some("team2"))
            .expect("the club has a manager")
            .career_history
            .clear();

        update_ai_manager_satisfaction(&mut game);

        assert_eq!(satisfaction_at(&game, "team2"), 0);
    }

    /// Given a club that lost its last five league matches through the engine, and a manager who took
    ///      charge after them and whose first league match was settled by scoreline (a dormant
    ///      league: no report, no form entry)
    /// When the board judges him
    /// Then he keeps 50: the settled match is not in the form, so it does not pull one of his
    ///      predecessor's defeats into his window
    #[test]
    fn a_match_settled_by_scoreline_does_not_pull_a_predecessors_result_into_his_window() {
        let mut game = make_game();
        seed_ai_managers(&mut game);
        for date in [
            "2026-06-02",
            "2026-06-06",
            "2026-06-10",
            "2026-06-14",
            "2026-06-18",
        ] {
            finished_a_match(&mut game, "team2", date, "L");
        }
        in_charge_since(&mut game, "team2", "2026-06-19");
        game.competitions[0].fixtures.push(Fixture {
            id: "team2-settled".to_string(),
            date: "2026-06-24".to_string(),
            home_team_id: "team2".to_string(),
            away_team_id: "elsewhere".to_string(),
            status: FixtureStatus::Completed,
            result: Some(MatchResult {
                home_goals: 0,
                away_goals: 1,
                home_scorers: vec![],
                away_scorers: vec![],
                report: None,
                home_penalties: None,
                away_penalties: None,
            }),
            ..Fixture::default()
        });

        update_ai_manager_satisfaction(&mut game);

        assert_eq!(
            satisfaction_at(&game, "team2"),
            BASE_AI_MANAGER_SATISFACTION as u8
        );
    }

    /// Given a club that lost three matches under its last manager and two under the new one
    /// When the board judges him
    /// Then only his two count: 50 - 2×12 = 26
    #[test]
    fn a_manager_is_judged_on_the_matches_since_he_took_charge() {
        let mut game = make_game();
        seed_ai_managers(&mut game);
        for date in ["2026-06-02", "2026-06-06", "2026-06-10"] {
            finished_a_match(&mut game, "team2", date, "L");
        }
        in_charge_since(&mut game, "team2", "2026-06-12");
        for date in ["2026-06-15", "2026-06-20"] {
            finished_a_match(&mut game, "team2", date, "L");
        }

        update_ai_manager_satisfaction(&mut game);

        assert_eq!(satisfaction_at(&game, "team2"), 26);
    }

    /// Given a club that lost a league match to the user's club a week ago, in the league's own
    ///      record and in its mirror, before its manager took charge
    /// When the board judges him
    /// Then neither the defeat nor the rivalry penalty counts against him: he has played nobody
    ///      yet and stays at 50 (counting it in his results would be 38; the penalty, 40)
    #[test]
    fn a_defeat_to_the_user_before_he_took_charge_is_not_his() {
        let mut game = make_game();
        seed_ai_managers(&mut game);
        let defeat = Fixture {
            id: "fixture-user-rival".to_string(),
            matchday: 1,
            date: "2026-06-24".to_string(),
            home_team_id: "team2".to_string(),
            away_team_id: "team1".to_string(),
            status: FixtureStatus::Completed,
            result: Some(MatchResult {
                home_goals: 0,
                away_goals: 1,
                home_scorers: vec![],
                away_scorers: vec![],
                report: Some(engine_report()),
                home_penalties: None,
                away_penalties: None,
            }),
            ..Fixture::default()
        };
        let league = League {
            id: "league-1".to_string(),
            name: "Test League".to_string(),
            season: 1,
            fixtures: vec![defeat],
            ..Default::default()
        };
        game.competitions = vec![league.clone()];
        game.league = Some(league);
        game.teams
            .iter_mut()
            .find(|team| team.id == "team2")
            .expect("the club exists")
            .form = vec!["L".to_string()];
        in_charge_since(&mut game, "team2", "2026-06-25");

        update_ai_manager_satisfaction(&mut game);

        assert_eq!(
            satisfaction_at(&game, "team2"),
            BASE_AI_MANAGER_SATISFACTION as u8
        );
    }

    /// Given a club that lost a league match to the user's club on the day its manager took
    ///      charge and another one a few days later
    /// When the board judges him
    /// Then the later defeat still draws the rivalry penalty: 50 - 12 for his one result since,
    ///      then - 10 (38 would mean the penalty was skipped for a manager with a known start)
    #[test]
    fn a_defeat_to_the_user_after_he_took_charge_still_counts_with_the_cutoff_set() {
        let mut game = make_game();
        seed_ai_managers(&mut game);
        let user_defeat = |id: &str, date: &str| Fixture {
            id: id.to_string(),
            matchday: 1,
            date: date.to_string(),
            home_team_id: "team2".to_string(),
            away_team_id: "team1".to_string(),
            status: FixtureStatus::Completed,
            result: Some(MatchResult {
                home_goals: 0,
                away_goals: 1,
                home_scorers: vec![],
                away_scorers: vec![],
                report: Some(engine_report()),
                home_penalties: None,
                away_penalties: None,
            }),
            ..Fixture::default()
        };
        let league = League {
            id: "league-1".to_string(),
            name: "Test League".to_string(),
            season: 1,
            fixtures: vec![
                user_defeat("before-he-took-charge", "2026-06-20"),
                user_defeat("after-he-took-charge", "2026-06-25"),
            ],
            ..Default::default()
        };
        game.competitions = vec![league.clone()];
        game.league = Some(league);
        game.teams
            .iter_mut()
            .find(|team| team.id == "team2")
            .expect("the club exists")
            .form = vec!["L".to_string(), "L".to_string()];
        in_charge_since(&mut game, "team2", "2026-06-20");

        update_ai_manager_satisfaction(&mut game);

        assert_eq!(satisfaction_at(&game, "team2"), 28);
    }

    /// Given a club whose only defeat to the user is on the day its manager took charge
    /// When the board judges him
    /// Then neither a result nor the rivalry penalty counts: he keeps 50, not 40.
    #[test]
    fn a_defeat_on_the_appointment_day_carries_no_rivalry_penalty() {
        let mut game = make_game();
        seed_ai_managers(&mut game);
        let defeat = Fixture {
            id: "on-his-first-day".to_string(),
            matchday: 1,
            date: "2026-06-20".to_string(),
            home_team_id: "team2".to_string(),
            away_team_id: "team1".to_string(),
            status: FixtureStatus::Completed,
            result: Some(MatchResult {
                home_goals: 0,
                away_goals: 1,
                home_scorers: vec![],
                away_scorers: vec![],
                report: Some(engine_report()),
                home_penalties: None,
                away_penalties: None,
            }),
            ..Fixture::default()
        };
        let league = League {
            id: "league-1".to_string(),
            name: "Test League".to_string(),
            season: 1,
            fixtures: vec![defeat],
            ..Default::default()
        };
        game.competitions = vec![league.clone()];
        game.league = Some(league);
        game.teams
            .iter_mut()
            .find(|team| team.id == "team2")
            .expect("the club exists")
            .form = vec!["L".to_string()];
        in_charge_since(&mut game, "team2", "2026-06-20");

        update_ai_manager_satisfaction(&mut game);

        assert_eq!(satisfaction_at(&game, "team2"), 50);
    }

    #[test]
    fn seed_ai_managers_does_not_refill_historic_vacancy() {
        let mut game = make_game();
        seed_ai_managers(&mut game);

        let previous_manager_id = game
            .teams
            .iter()
            .find(|team| team.id == "team2")
            .and_then(|team| team.manager_id.clone())
            .unwrap();

        if let Some(team) = game.teams.iter_mut().find(|team| team.id == "team2") {
            team.manager_id = None;
        }
        if let Some(manager) = game
            .managers
            .iter_mut()
            .find(|manager| manager.id == previous_manager_id)
        {
            manager.fire("2026-07-15");
        }

        seed_ai_managers(&mut game);

        assert!(
            game.teams
                .iter()
                .find(|team| team.id == "team2")
                .and_then(|team| team.manager_id.clone())
                .is_none()
        );
        assert!(
            game.managers
                .iter()
                .all(|manager| manager.id != format!("{}_2", previous_manager_id))
        );
    }

    #[test]
    fn process_vacant_ai_clubs_hires_replacement_after_delay() {
        let mut game = make_game();
        seed_ai_managers(&mut game);

        let previous_manager_id = game
            .teams
            .iter()
            .find(|team| team.id == "team2")
            .and_then(|team| team.manager_id.clone())
            .unwrap();

        if let Some(team) = game.teams.iter_mut().find(|team| team.id == "team2") {
            team.manager_id = None;
        }
        if let Some(manager) = game
            .managers
            .iter_mut()
            .find(|manager| manager.id == previous_manager_id)
        {
            manager.fire("2026-07-15");
        }
        game.vacant_team_days.insert("team2".to_string(), 6);

        process_vacant_ai_clubs(&mut game);

        let replacement_manager_id = game
            .teams
            .iter()
            .find(|team| team.id == "team2")
            .and_then(|team| team.manager_id.clone())
            .expect("vacant AI club should get a replacement manager after the delay");

        assert_ne!(replacement_manager_id, previous_manager_id);
        assert!(
            game.managers
                .iter()
                .any(|manager| manager.id == replacement_manager_id
                    && manager.team_id.as_deref() == Some("team2"))
        );
        assert!(!game.vacant_team_days.contains_key("team2"));
    }

    #[test]
    fn process_vacant_ai_clubs_creates_managerial_appointment_news_for_replacement() {
        let mut game = make_game();
        seed_ai_managers(&mut game);

        let previous_manager_id = game
            .teams
            .iter()
            .find(|team| team.id == "team2")
            .and_then(|team| team.manager_id.clone())
            .unwrap();

        if let Some(team) = game.teams.iter_mut().find(|team| team.id == "team2") {
            team.manager_id = None;
        }
        if let Some(manager) = game
            .managers
            .iter_mut()
            .find(|manager| manager.id == previous_manager_id)
        {
            manager.fire("2026-07-15");
        }
        game.vacant_team_days.insert("team2".to_string(), 6);

        process_vacant_ai_clubs(&mut game);

        assert!(game.news.iter().any(|article| {
            article.category == domain::news::NewsCategory::ManagerialChange
                && article.team_ids.contains(&"team2".to_string())
                && article.headline_key.as_deref() == Some("be.news.managerialAppointment.headline")
                && article.body_key.as_deref() == Some("be.news.managerialAppointment.body")
        }));
    }

    #[test]
    fn process_vacant_ai_clubs_expires_outstanding_job_offer_for_filled_team() {
        let mut game = make_game();
        seed_ai_managers(&mut game);

        let previous_manager_id = game
            .teams
            .iter()
            .find(|team| team.id == "team2")
            .and_then(|team| team.manager_id.clone())
            .unwrap();

        if let Some(team) = game.teams.iter_mut().find(|team| team.id == "team2") {
            team.manager_id = None;
        }
        if let Some(manager) = game
            .managers
            .iter_mut()
            .find(|manager| manager.id == previous_manager_id)
        {
            manager.fire("2026-07-15");
        }
        game.vacant_team_days.insert("team2".to_string(), 6);
        game.messages.push(
            InboxMessage::new(
                "job_offer_team2_2026-07-15".to_string(),
                "Offer".to_string(),
                "Join us".to_string(),
                "Board".to_string(),
                "2026-07-15".to_string(),
            )
            .with_context(MessageContext {
                team_id: Some("team2".to_string()),
                ..Default::default()
            })
            .with_action(MessageAction {
                id: "respond_team2".to_string(),
                label: "Respond".to_string(),
                action_type: ActionType::ChooseOption { options: vec![] },
                resolved: false,
                label_key: None,
            }),
        );

        process_vacant_ai_clubs(&mut game);

        let offer = game
            .messages
            .iter()
            .find(|message| message.id == "job_offer_team2_2026-07-15")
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
    }

    /// Given a club whose only manager on record has since retired into the archive
    /// When managers are seeded
    /// Then the club still counts as having had a manager, so nobody is conjured for it.
    #[test]
    fn a_retired_managers_club_is_not_seeded_as_if_it_never_had_one() {
        let mut game = make_game();
        let mut retired = Manager::new(
            "retired".to_string(),
            "Old".to_string(),
            "Boss".to_string(),
            "1950-01-01".to_string(),
            "England".to_string(),
        );
        retired
            .career_history
            .push(domain::manager::ManagerCareerEntry::open(
                "team2".to_string(),
                "Rival FC".to_string(),
                "2020-07-01".to_string(),
            ));
        game.retired_managers.push(retired);

        seed_ai_managers(&mut game);

        let rival = game.teams.iter().find(|t| t.id == "team2").unwrap();
        assert_eq!(rival.manager_id, None);
    }

    /// Given an AI club that falls vacant and has an assistant
    /// When the assistant steps up
    /// Then the stand-in is marked interim, while an invented manager (no assistant) is not.
    #[test]
    fn only_a_stand_in_is_marked_interim() {
        let mut game = make_game();
        seed_ai_managers(&mut game);
        vacate_club(&mut game, "team2");
        process_vacant_ai_clubs(&mut game);
        let stand_in = game
            .managers
            .iter()
            .find(|m| m.team_id.as_deref() == Some("team2"))
            .unwrap();
        assert!(stand_in.interim);

        game.staff.retain(|s| s.team_id.as_deref() != Some("team2"));
        vacate_club(&mut game, "team2");
        process_vacant_ai_clubs(&mut game);
        let invented = game
            .managers
            .iter()
            .find(|m| m.team_id.as_deref() == Some("team2"))
            .unwrap();
        assert!(!invented.interim);
    }

    /// Given an assistant who stood in once and whose manager record was then archived
    /// When the club falls vacant again and the same assistant steps up
    /// Then the new stand-in gets a fresh id instead of colliding with the archived one.
    #[test]
    fn a_second_stand_in_does_not_reuse_an_archived_id() {
        let mut game = make_game();
        seed_ai_managers(&mut game);
        vacate_club(&mut game, "team2");
        process_vacant_ai_clubs(&mut game);
        let first = game
            .managers
            .iter()
            .position(|m| m.team_id.as_deref() == Some("team2"))
            .unwrap();
        let first = game.managers.remove(first);
        let first_id = first.id.clone();
        game.teams
            .iter_mut()
            .find(|t| t.id == "team2")
            .unwrap()
            .manager_id = None;
        game.retired_managers.push(first);

        game.vacant_team_days.insert(
            "team2".to_string(),
            super::AI_MANAGER_REPLACEMENT_DELAY_DAYS - 1,
        );
        process_vacant_ai_clubs(&mut game);

        let second = game
            .managers
            .iter()
            .find(|m| m.team_id.as_deref() == Some("team2"))
            .unwrap();
        assert_ne!(second.id, first_id);
    }

    /// Given an assistant standing in for a vacant club
    /// When the board sacks them
    /// Then they leave the active pool at once for the archive, not at the season end (an ordinary
    ///      sacked manager stays on the market: see `vacate_club`).
    #[test]
    fn a_sacked_stand_in_is_archived_at_once() {
        let mut game = make_game();
        seed_ai_managers(&mut game);
        vacate_club(&mut game, "team2");
        process_vacant_ai_clubs(&mut game);
        let stand_in_id = game
            .managers
            .iter()
            .find(|m| m.team_id.as_deref() == Some("team2"))
            .map(|m| m.id.clone())
            .unwrap();

        let today = game.clock.current_date.format("%Y-%m-%d").to_string();
        assert!(crate::firing::fire_ai_manager_for_team(
            &mut game, "team2", &today
        ));

        assert!(game.managers.iter().all(|m| m.id != stand_in_id));
        let archived = game
            .retired_managers
            .iter()
            .find(|m| m.id == stand_in_id)
            .expect("the sacked stand-in is archived");
        assert_eq!(archived.team_id, None);
        assert_eq!(
            archived
                .career_history
                .last()
                .and_then(|e| e.end_date.as_deref()),
            Some(today.as_str())
        );
    }

    /// An AI manager's standing from a form written as a string of results, e.g. "WDL".
    fn standing(results: &str) -> i32 {
        let form: Vec<String> = results.chars().map(String::from).collect();
        i32::from(super::ai_manager_satisfaction(&form))
    }

    /// Given an AI club with no results yet, as every club is after the season's reset
    /// When its manager's standing is worked out
    /// Then it is the 50 they were appointed with: an empty form is not a losing run
    #[test]
    fn an_ai_manager_with_no_results_yet_keeps_the_standing_they_were_appointed_with() {
        assert_eq!(standing(""), 50);
    }

    /// Given a form of one win
    /// When the manager's standing is worked out
    /// Then it is 8 better than with no results
    #[test]
    fn a_win_lifts_an_ai_managers_standing_by_eight() {
        assert_eq!(standing("W") - standing(""), 8);
    }

    /// Given a form of one draw
    /// When the manager's standing is worked out
    /// Then it is 1 better than with no results
    #[test]
    fn a_draw_lifts_an_ai_managers_standing_by_one() {
        assert_eq!(standing("D") - standing(""), 1);
    }

    /// Given a form of one defeat
    /// When the manager's standing is worked out
    /// Then it is 12 worse than with no results
    #[test]
    fn a_defeat_costs_an_ai_manager_twelve() {
        assert_eq!(standing("L") - standing(""), -12);
    }

    /// Given four straight wins
    /// When the manager's standing is worked out
    /// Then it is 32 better than with no results: four wins, and no losing-run penalty
    #[test]
    fn four_straight_wins_earn_no_losing_run_penalty() {
        assert_eq!(standing("WWWW") - standing(""), 32);
    }

    /// A completed match played on 1 July 2026, the fixture's day.
    fn played(home: &str, away: &str, home_goals: u8, away_goals: u8) -> Fixture {
        Fixture {
            id: format!("{home}-v-{away}"),
            matchday: 1,
            date: "2026-07-01".to_string(),
            home_team_id: home.to_string(),
            away_team_id: away.to_string(),
            status: FixtureStatus::Completed,
            result: Some(MatchResult {
                home_goals,
                away_goals,
                ..MatchResult::default()
            }),
            ..Fixture::default()
        }
    }

    /// The AI club team2's rivalry penalty on 1 July 2026, with these matches in the league.
    fn rivalry_penalty_with(fixtures: Vec<Fixture>) -> i32 {
        let mut game = make_game();
        game.league = Some(League {
            fixtures,
            ..Default::default()
        });
        super::recent_loss_to_user_penalty(&game, "team2", None)
    }

    /// The game on 1 July 2026 with a completed league match that day: the AI club, team2, away
    /// at the user's club, team1.
    fn rival_away_at_the_user(home_goals: u8, away_goals: u8) -> Game {
        let mut game = make_game();
        game.league = Some(League {
            fixtures: vec![played("team1", "team2", home_goals, away_goals)],
            ..Default::default()
        });
        game
    }

    /// Given the AI club beaten 1-0 in the user's league, which lives in competitions, while the
    ///       legacy mirror holds a cup with no results
    /// When its rivalry penalty is worked out
    /// Then it is 10: a league defeat is not lost because the turn loop left a cup in the slot
    #[test]
    fn a_league_defeat_in_competitions_counts_when_the_mirror_is_a_cup() {
        let mut game = rival_away_at_the_user(1, 0);
        let league = game.league.take().expect("the helper builds a league");
        game.competitions = vec![league];
        let mut cup = League::new(
            "cup1".to_string(),
            "Cup".to_string(),
            1,
            &["team1".to_string(), "team2".to_string()],
        );
        cup.kind = domain::league::CompetitionType::Cup;
        game.league = Some(cup);

        assert_eq!(super::recent_loss_to_user_penalty(&game, "team2", None), 10);
    }

    /// Given the AI club beaten 1-0 away at the user's club today
    /// When its rivalry penalty is worked out
    /// Then it is 10: a defeat to the user counts away from home too
    #[test]
    fn an_ai_club_beaten_away_by_the_user_is_penalised() {
        assert_eq!(
            super::recent_loss_to_user_penalty(&rival_away_at_the_user(1, 0), "team2", None),
            10
        );
    }

    /// Given the AI club held 1-1 away at the user's club today
    /// When its rivalry penalty is worked out
    /// Then it is 0: a draw is not a defeat
    #[test]
    fn an_ai_club_held_to_a_draw_away_at_the_user_is_not_penalised() {
        assert_eq!(
            super::recent_loss_to_user_penalty(&rival_away_at_the_user(1, 1), "team2", None),
            0
        );
    }

    /// Given a vacant AI club with an assistant, whose stand-in id and the one after it are both
    ///       on record
    /// When the vacancy is filled
    /// Then the stand-in takes the third: `mgr_team2_staff2_3`
    #[test]
    fn a_third_stand_in_takes_the_next_free_id_after_two_on_record() {
        let mut game = make_game();
        on_record(&mut game, "mgr_team2_staff2");
        on_record(&mut game, "mgr_team2_staff2_2");
        vacant_long_enough(&mut game, "team2");

        let game = within_five_seconds(game, process_vacant_ai_clubs);

        assert_eq!(
            manager_id_of(&game, "team2").as_deref(),
            Some("mgr_team2_staff2_3")
        );
    }

    /// Given a vacant AI club with no assistant, whose invented manager's id and the one after it
    ///       are both on record
    /// When the vacancy is filled
    /// Then the invented manager takes the third: `mgr_team2_3`
    #[test]
    fn a_third_invented_manager_takes_the_next_free_id_after_two_on_record() {
        let mut game = make_game();
        game.staff
            .retain(|member| member.team_id.as_deref() != Some("team2"));
        on_record(&mut game, "mgr_team2");
        on_record(&mut game, "mgr_team2_2");
        vacant_long_enough(&mut game, "team2");

        let game = within_five_seconds(game, process_vacant_ai_clubs);

        assert_eq!(
            manager_id_of(&game, "team2").as_deref(),
            Some("mgr_team2_3")
        );
    }

    /// Runs `step` on `game` in a thread and hands the game back, failing the test if the step has
    /// not finished within five seconds.
    ///
    /// The id loops search upward until they find a free id, so a regression that stops them
    /// advancing hangs rather than fails, and `cargo test` has no timeout of its own: the suite
    /// would sit until CI's job limit. This turns such a hang into a named failure. A step that
    /// panics instead is re-raised with its own message, not reported as a hang. A thread left
    /// spinning dies with the test process.
    fn within_five_seconds(mut game: Game, step: fn(&mut Game)) -> Game {
        let (sender, receiver) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || {
            step(&mut game);
            let _ = sender.send(game);
        });
        match receiver.recv_timeout(std::time::Duration::from_secs(5)) {
            Ok(game) => game,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => panic!(
                "the step did not finish within five seconds: an id search may have stopped advancing"
            ),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => match worker.join() {
                Err(panic) => std::panic::resume_unwind(panic),
                Ok(()) => panic!("the step returned without handing the game back"),
            },
        }
    }

    /// Given a step that panics with its own message
    /// When it runs under the five-second guard
    /// Then the test fails with that message at once, not with the guard's "did not finish"
    #[test]
    #[should_panic(expected = "a step that fails on its own")]
    fn a_step_that_panics_fails_with_its_own_message_not_as_a_hang() {
        within_five_seconds(make_game(), |_| panic!("a step that fails on its own"));
    }

    /// Given a vacant AI club whose assistant has coaching 60
    /// When the assistant steps up
    /// Then the stand-in's reputation is 500: 200, plus 5 a point of coaching
    #[test]
    fn a_stand_ins_reputation_comes_from_their_coaching() {
        let mut game = make_game();
        vacant_long_enough(&mut game, "team2");

        process_vacant_ai_clubs(&mut game);

        let stand_in = manager_id_of(&game, "team2").expect("the assistant stepped up");
        let reputation = game
            .managers
            .iter()
            .find(|manager| manager.id == stand_in)
            .map(|manager| manager.reputation);
        assert_eq!(reputation, Some(500));
    }

    /// Given the AI club held 1-1 at home by the user's club today
    /// When its rivalry penalty is worked out
    /// Then it is 0: a draw is not a defeat at home either
    #[test]
    fn an_ai_club_held_to_a_draw_at_home_by_the_user_is_not_penalised() {
        assert_eq!(
            rivalry_penalty_with(vec![played("team2", "team1", 1, 1)]),
            0
        );
    }

    /// Given the AI club beaten 1-0 away by the user's club today, in the cup
    /// When its rivalry penalty is worked out
    /// Then it is 0: only league defeats to the user count
    #[test]
    fn a_cup_defeat_to_the_user_carries_no_rivalry_penalty() {
        let cup_tie = Fixture {
            competition: domain::league::FixtureCompetition::Cup,
            ..played("team1", "team2", 1, 0)
        };

        assert_eq!(rivalry_penalty_with(vec![cup_tie]), 0);
    }

    /// Given the AI club beaten today by a third club, once at home and once away, and never by
    ///       the user
    /// When its rivalry penalty is worked out
    /// Then it is 0: only a defeat to the user's club counts
    #[test]
    fn a_defeat_to_another_club_carries_no_rivalry_penalty() {
        assert_eq!(
            rivalry_penalty_with(vec![
                played("team2", "team3", 0, 1),
                played("team3", "team2", 1, 0),
            ]),
            0
        );
    }
}
