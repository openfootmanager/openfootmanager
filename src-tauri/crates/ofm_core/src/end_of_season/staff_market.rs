use crate::game::Game;
use domain::date::Day;
use domain::manager::Manager;
use domain::retired_player::RetiredPlayer;
use domain::staff::{Staff, StaffAttributes, StaffRole};

/// The start of the id of a scout made from a retired player (the player's id follows), so a
/// measurement that counts them reads the same convention the end of season writes.
pub const RETIRED_PLAYER_SCOUT_ID_PREFIX: &str = "staff_retired_scout_";

pub(super) fn renew_candidates(game: &mut Game, season: u32) {
    convert_retired_players_to_candidates(game, |p| p.retired_season == season);
    crate::manager_retirement::retire_unemployed_managers(game);
    crate::generator::replenish_manager_market(game);
}

/// Puts the players who retired today on the market, on a day that is not the yearly work's.
pub(crate) fn offer_the_days_retirees(game: &mut Game) {
    let today = game.clock.today().to_iso();
    convert_retired_players_to_candidates(game, |p| p.retired_on == today);
}

struct RetiredSnapshot {
    player_id: String,
    first_name: String,
    last_name: String,
    date_of_birth: String,
    nationality: String,
    ovr: u8,
    seasons_played: u32,
    vision: u8,
    decisions: u8,
    positioning: u8,
    teamwork: u8,
    leadership: u8,
}

/// Whoever leaves the game younger than this never had a playing career to teach from: he is a
/// youngster his academy let go, not a veteran.
const YOUNGEST_TO_STAY_IN_FOOTBALL: i32 = 23;

fn left_too_young_to_teach(retiree: &RetiredPlayer) -> bool {
    Day::parse_lenient(&retiree.retired_on).is_some_and(|day| {
        domain::age::age_on_or_unknown(day.into(), &retiree.date_of_birth)
            < YOUNGEST_TO_STAY_IN_FOOTBALL
    })
}

// Keep the players in archive order without borrowing the archive while adding staff.
fn eligible_retirees(
    archive: &[RetiredPlayer],
    due: impl Fn(&RetiredPlayer) -> bool,
) -> Vec<RetiredSnapshot> {
    archive
        .iter()
        .filter(|p| due(p) && !p.career.is_empty() && !left_too_young_to_teach(p))
        .map(|p| {
            let mut name_parts = p.full_name.splitn(2, ' ');
            let first_name = name_parts.next().unwrap_or(&p.full_name).to_string();
            let last_name = name_parts.next().unwrap_or("").to_string();
            RetiredSnapshot {
                player_id: p.id.clone(),
                first_name,
                last_name,
                date_of_birth: p.date_of_birth.clone(),
                nationality: p.nationality.clone(),
                ovr: p.ovr,
                seasons_played: crate::manager_reputation::seasons_played(&p.career),
                vision: p.attributes.vision,
                decisions: p.attributes.decisions,
                positioning: p.attributes.positioning,
                teamwork: p.attributes.teamwork,
                leadership: p.attributes.leadership,
            }
        })
        .collect()
}

/// For every archived player who is `due`, has at least one career entry and was a grown player:
/// * Creates an unemployed manager candidate with deterministic ID `mgr_retired_{player_id}`.
/// * Creates an unattached scout with deterministic ID `staff_retired_scout_{player_id}`
///   ([`RETIRED_PLAYER_SCOUT_ID_PREFIX`]).
///
/// Both checks are idempotent. If the ID already exists the entry is not duplicated.
fn convert_retired_players_to_candidates(game: &mut Game, due: impl Fn(&RetiredPlayer) -> bool) {
    let retirees = eligible_retirees(&game.retired_players, due);

    if retirees.is_empty() {
        return;
    }

    // The archive counts: a retired manager must not be converted afresh every season.
    let existing_mgr_ids: std::collections::HashSet<String> = game
        .managers
        .iter()
        .chain(&game.retired_managers)
        .map(|m| m.id.clone())
        .collect();
    let existing_staff_ids: std::collections::HashSet<String> =
        game.staff.iter().map(|s| s.id.clone()).collect();

    let mut new_managers: Vec<Manager> = Vec::new();
    let mut new_scouts: Vec<Staff> = Vec::new();

    for r in &retirees {
        let mgr_id = format!("mgr_retired_{}", r.player_id);
        if !existing_mgr_ids.contains(&mgr_id) {
            let reputation =
                crate::manager_reputation::retired_player_reputation(r.ovr, r.seasons_played);

            let mut mgr = Manager::new(
                mgr_id,
                r.first_name.clone(),
                r.last_name.clone(),
                r.date_of_birth.clone(),
                r.nationality.clone(),
            );
            mgr.reputation = reputation;
            mgr.satisfaction = 50;
            mgr.fan_approval = 50;
            new_managers.push(mgr);
        }

        let scout_id = format!("{RETIRED_PLAYER_SCOUT_ID_PREFIX}{}", r.player_id);
        if !existing_staff_ids.contains(&scout_id) {
            let judging_ability = ((r.vision as u16 + r.decisions as u16) / 2).min(100) as u8;
            let judging_potential = ((r.positioning as u16 + r.teamwork as u16) / 2).min(100) as u8;
            let coaching = (r.leadership / 2).max(10);

            let mut scout = Staff::new(
                scout_id,
                r.first_name.clone(),
                r.last_name.clone(),
                r.date_of_birth.clone(),
                StaffRole::Scout,
                StaffAttributes {
                    coaching,
                    judging_ability,
                    judging_potential,
                    physiotherapy: 10,
                },
            );
            scout.nationality = r.nationality.clone();
            crate::football_identity::initialize_unattached_staff_identity(&mut scout);
            scout.wage = crate::generator::generated_staff_weekly_wage(
                &StaffRole::Scout,
                crate::generator::UNATTACHED_STAFF_REPUTATION,
                &scout.attributes,
            );
            new_scouts.push(scout);
        }
    }

    game.managers.extend(new_managers);
    game.staff.extend(new_scouts);
}
