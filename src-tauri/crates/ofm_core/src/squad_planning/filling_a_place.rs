//! Who takes an open place in a club's senior squad: one of its own youngsters, or a free agent.

use domain::date::Day;
use domain::player::{Player, Position, SquadRole};
use domain::team::Team;

use super::signing_terms::{wage_for_the_floor, wage_to_join};
use crate::contract_wage_policy::ClubWageFacts;
use crate::game::Game;

/// How one player came into a club's senior squad.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum BroughtIn {
    Promoted(String),
    Signed(String),
}

/// Bring one senior of `group` into `team`'s squad from where the rules allow,
/// or `None` when nowhere has anyone.
///
/// The club's own academy comes first: promotion costs no new wages, and the
/// player is already the club's. Then the free-agent market, best first, the
/// first one who joins for what the club may pay ([`wage_to_join`]). When
/// nobody does, a club below the floor pays the best what he asks
/// ([`wage_for_the_floor`]). The shared source for the emergency top-up and an
/// AI club's ordinary squad planning.
pub(crate) fn bring_in_one(game: &mut Game, team: &Team, group: &Position) -> Option<BroughtIn> {
    if let Some(index) = best_academy_player(game, &team.id, group) {
        game.players[index].squad_role = SquadRole::Senior;
        return Some(BroughtIn::Promoted(game.players[index].id.clone()));
    }

    let candidates = free_agents_best_first(game, group);
    sign_the_first_at(game, team, &candidates, wage_to_join)
        .or_else(|| sign_the_first_at(game, team, &candidates, wage_for_the_floor))
}

/// Signs the first of `candidates` who has a wage under `terms`, for that wage.
fn sign_the_first_at(
    game: &mut Game,
    team: &Team,
    candidates: &[usize],
    terms: fn(&ClubWageFacts, &Team, &Player, Day) -> Option<u32>,
) -> Option<BroughtIn> {
    let today = game.clock.today();
    // A club past its cap is refused every free agent in the pool: its bill and who stays are
    // found once, and again only if a signing that failed may have changed them.
    let mut club = ClubWageFacts::of(game, &team.id);
    for &index in candidates {
        let Some(wage) = terms(&club, team, &game.players[index], today) else {
            continue;
        };
        if let Some(signed) = sign(game, team, index, wage) {
            return Some(signed);
        }
        club = ClubWageFacts::of(game, &team.id);
    }
    None
}

fn sign(game: &mut Game, team: &Team, index: usize, wage: u32) -> Option<BroughtIn> {
    let today = game.clock.today();
    let is_users_club = game.manager.team_id.as_deref() == Some(team.id.as_str());
    let years = crate::contracts::squad_signing_years(&game.players[index], today, is_users_club)?;
    if let Err(error) = crate::contracts::sign_free_agent(game, index, team, wage, years, today) {
        log::error!(
            "[squad_planning] could not sign {} for {}: {error}",
            game.players[index].id,
            team.id
        );
        return None;
    }
    Some(BroughtIn::Signed(game.players[index].id.clone()))
}

/// The club's academy player of this group it would promote first: the best
/// rated, then the oldest, then the lowest id, so the answer does not depend
/// on the order players are stored in.
fn best_academy_player(game: &Game, team_id: &str, group: &Position) -> Option<usize> {
    game.players
        .iter()
        .enumerate()
        .filter(|(_, player)| player.team_id.as_deref() == Some(team_id))
        .filter(|(_, player)| player.squad_role == SquadRole::Youth)
        .filter(|(_, player)| player.position.to_group_position() == *group)
        .max_by(|(_, left), (_, right)| {
            left.ovr
                .cmp(&right.ovr)
                .then_with(|| right.date_of_birth.cmp(&left.date_of_birth))
                .then_with(|| right.id.cmp(&left.id))
        })
        .map(|(index, _)| index)
}

/// Free agents of this group in the order a club would try to sign them: not
/// retired, fit before injured, then the highest rating, then the lowest id.
fn free_agents_best_first(game: &Game, group: &Position) -> Vec<usize> {
    let mut candidates: Vec<usize> = game
        .players
        .iter()
        .enumerate()
        // Retiring archives a player at once, so none should be here; the filter keeps this
        // list honest if one ever is (the same check free-agent signing makes).
        .filter(|(_, player)| player.team_id.is_none() && !player.retired)
        .filter(|(_, player)| player.position.to_group_position() == *group)
        .map(|(index, _)| index)
        .collect();
    candidates.sort_by(|left, right| {
        let (left, right) = (&game.players[*left], &game.players[*right]);
        right
            .injury
            .is_none()
            .cmp(&left.injury.is_none())
            .then(right.ovr.cmp(&left.ovr))
            .then_with(|| left.id.cmp(&right.id))
    });
    candidates
}
