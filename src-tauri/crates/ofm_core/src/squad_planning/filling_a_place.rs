//! Who takes an open place in a club's senior squad: one of its own youngsters, or a free agent.

use domain::player::{Position, SquadRole};
use domain::team::Team;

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
/// first one the board lets the club pay ([`wage_policy_verdict`] — which
/// always yields for a club below the floor). The shared source for the
/// emergency top-up and an AI club's ordinary squad planning.
///
/// [`wage_policy_verdict`]: crate::contract_wage_policy::wage_policy_verdict
pub(crate) fn bring_in_one(game: &mut Game, team: &Team, group: &Position) -> Option<BroughtIn> {
    if let Some(index) = best_academy_player(game, &team.id, group) {
        game.players[index].squad_role = SquadRole::Senior;
        return Some(BroughtIn::Promoted(game.players[index].id.clone()));
    }

    let current_date = game.clock.today();
    let is_users_club = game.manager.team_id.as_deref() == Some(team.id.as_str());
    // A club past its cap is refused every free agent in the pool: its bill and who stays are
    // found once, and again only if a signing that failed may have changed them.
    let mut facts = crate::contract_wage_policy::ClubWageFacts::of(game, &team.id);
    for index in free_agents_best_first(game, group) {
        let wage = crate::contracts::expected_wage(&game.players[index], team, current_date);
        if !facts.verdict(team, &game.players[index], wage).permits() {
            continue;
        }
        let Some(years) = crate::contracts::squad_signing_years(
            &game.players[index],
            current_date,
            is_users_club,
        ) else {
            continue;
        };
        match crate::contracts::sign_free_agent(game, index, team, wage, years, current_date) {
            Ok(()) => return Some(BroughtIn::Signed(game.players[index].id.clone())),
            Err(error) => {
                log::error!(
                    "[squad_planning] could not sign {} for {}: {error}",
                    game.players[index].id,
                    team.id
                );
                facts = crate::contract_wage_policy::ClubWageFacts::of(game, &team.id);
            }
        }
    }
    None
}

/// Whether [`bring_in_one`] would find a player of `group` to try, whatever the board says of his wage.
pub(crate) fn has_someone_to_bring_in(game: &Game, team_id: &str, group: &Position) -> bool {
    best_academy_player(game, team_id, group).is_some()
        || !free_agents_best_first(game, group).is_empty()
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
