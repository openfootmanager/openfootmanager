//! Who captains a side and takes its set pieces when nobody is assigned, and the order the screens
//! list the eleven in for each job. One scoring gives both, so the first name listed is the pick.

use std::cmp::Reverse;

use domain::player::{Player, PlayerAttributes, Position};
use serde::Serialize;
use ts_rs::TS;

use crate::game::Game;

/// What the free-kick pick loses in the corner order, so that two men share the kicks when they are
/// about as good.
const ALREADY_ON_FREE_KICKS: u16 = 5;

/// One of the eleven in the order for a job.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
pub struct RankedTaker {
    pub player_id: String,
    /// How well he suits the job, on the attributes' own scale: the figure the order is by.
    pub score: u16,
}

/// The captain and set-piece takers the match uses when none are assigned, and the order each is the
/// first of. Goalkeepers are in the captain's order only. There is no pick for the vice-captain,
/// whom the screens list in the captain's order.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, TS)]
pub struct AutoSetPieces {
    pub captain: Option<String>,
    pub penalty_taker: Option<String>,
    pub free_kick_taker: Option<String>,
    pub corner_taker: Option<String>,
    pub captain_ranking: Vec<RankedTaker>,
    pub penalty_ranking: Vec<RankedTaker>,
    pub free_kick_ranking: Vec<RankedTaker>,
    pub corner_ranking: Vec<RankedTaker>,
}

/// The captain and set-piece takers among the players with these ids.
pub fn auto_select_set_pieces(game: &Game, player_ids: &[String]) -> AutoSetPieces {
    let players: Vec<&Player> = player_ids
        .iter()
        .filter_map(|id| game.players.iter().find(|p| &p.id == id))
        .collect();
    set_piece_takers_among(&players)
}

/// The captain and set-piece takers among `players`, who are the eleven on the pitch.
pub(crate) fn set_piece_takers_among(players: &[&Player]) -> AutoSetPieces {
    let outfielders: Vec<&Player> = players
        .iter()
        .copied()
        .filter(|player| player.position != Position::Goalkeeper)
        .collect();

    let captain_ranking = ranking(players, 2, |p| {
        sum(p.attributes.leadership, p.attributes.teamwork)
    });
    let penalty_ranking = ranking(&outfielders, 2, |p| {
        sum(p.attributes.shooting, p.attributes.composure)
    });
    // Two attributes and half of a third: doubled, a figure of five parts.
    let free_kick_ranking = ranking(&outfielders, 5, |p| {
        2 * delivery(&p.attributes) + u16::from(p.attributes.shooting)
    });
    let free_kick_taker = first(&free_kick_ranking);
    let corner_ranking = ranking(&outfielders, 2, |p| {
        let on_free_kicks = free_kick_taker.as_ref() == Some(&p.id);
        delivery(&p.attributes).saturating_sub(if on_free_kicks {
            ALREADY_ON_FREE_KICKS
        } else {
            0
        })
    });

    AutoSetPieces {
        captain: first(&captain_ranking),
        penalty_taker: first(&penalty_ranking),
        free_kick_taker,
        corner_taker: first(&corner_ranking),
        captain_ranking,
        penalty_ranking,
        free_kick_ranking,
        corner_ranking,
    }
}

fn first(ranking: &[RankedTaker]) -> Option<String> {
    ranking.first().map(|taker| taker.player_id.clone())
}

fn sum(one: u8, other: u8) -> u16 {
    u16::from(one) + u16::from(other)
}

/// How well he puts a dead ball where he means to.
fn delivery(attributes: &PlayerAttributes) -> u16 {
    sum(attributes.passing, attributes.vision)
}

/// `players` by `figure`, highest first; of two with the same figure the later in the eleven goes
/// first. The figure adds up `parts` attributes, and the score shown is their average, rounded.
fn ranking(players: &[&Player], parts: u16, figure: impl Fn(&Player) -> u16) -> Vec<RankedTaker> {
    let mut by_figure: Vec<(u16, &Player)> = players
        .iter()
        .rev()
        .map(|player| (figure(player), *player))
        .collect();
    by_figure.sort_by_key(|(figure, _)| Reverse(*figure));
    by_figure
        .into_iter()
        .map(|(figure, player)| RankedTaker {
            player_id: player.id.clone(),
            score: (2 * figure + parts) / (2 * parts),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::uniform_attributes;

    /// A player of 50 in everything, but for what `tune` sets.
    fn player(id: &str, position: Position, tune: impl Fn(&mut PlayerAttributes)) -> Player {
        let mut attributes = uniform_attributes(50);
        tune(&mut attributes);
        Player::new(
            id.to_string(),
            id.to_string(),
            id.to_string(),
            "1998-01-01".to_string(),
            "England".to_string(),
            position,
            attributes,
        )
    }

    fn takers(players: &[Player]) -> AutoSetPieces {
        set_piece_takers_among(&players.iter().collect::<Vec<_>>())
    }

    fn order(ranking: &[RankedTaker]) -> Vec<(&str, u16)> {
        ranking
            .iter()
            .map(|taker| (taker.player_id.as_str(), taker.score))
            .collect()
    }

    /// Given a playmaker best at both free kicks and corners, a winger two points behind him in
    ///       passing, a striker and a keeper who leads
    /// When the takers are picked
    /// Then the winger tops the corner order, as the playmaker is on free kicks already; the keeper
    ///      tops the captains' and is in no other; and each pick is the first of its order.
    #[test]
    fn each_pick_is_the_first_of_the_order_the_screens_show() {
        let squad = [
            player("keeper", Position::Goalkeeper, |a| a.leadership = 90),
            player("playmaker", Position::CentralMidfielder, |a| a.passing = 80),
            player("winger", Position::RightWinger, |a| a.passing = 78),
            player("striker", Position::Striker, |a| a.shooting = 81),
        ];

        let picks = takers(&squad);

        assert_eq!(
            order(&picks.corner_ranking),
            [("winger", 64), ("playmaker", 63), ("striker", 50)]
        );
        assert_eq!(
            order(&picks.free_kick_ranking),
            [("playmaker", 62), ("winger", 61), ("striker", 56)]
        );
        assert_eq!(
            order(&picks.penalty_ranking),
            [("striker", 66), ("winger", 50), ("playmaker", 50)]
        );
        assert_eq!(order(&picks.captain_ranking)[0], ("keeper", 70));
        for (pick, ranking) in [
            (&picks.captain, &picks.captain_ranking),
            (&picks.penalty_taker, &picks.penalty_ranking),
            (&picks.free_kick_taker, &picks.free_kick_ranking),
            (&picks.corner_taker, &picks.corner_ranking),
        ] {
            assert_eq!(pick.as_deref(), Some(ranking[0].player_id.as_str()));
        }
    }

    /// Given two equally good shooters, one stronger in composure and the other in decisions,
    /// When the game picks the set piece takers,
    /// Then it picks the calmer striker and lists him first for penalties.
    #[test]
    fn the_calmer_striker_tops_the_penalty_order_when_shooting_is_equal() {
        let squad = [
            player("calmer", Position::Striker, |a| {
                a.shooting = 70;
                a.composure = 90;
                a.decisions = 30;
            }),
            player("other", Position::Striker, |a| {
                a.shooting = 70;
                a.composure = 30;
                a.decisions = 90;
            }),
        ];

        let picks = takers(&squad);

        assert_eq!(picks.penalty_taker.as_deref(), Some("calmer"));
        assert_eq!(
            order(&picks.penalty_ranking),
            [("calmer", 80), ("other", 50)]
        );
    }

    /// Given two players alike but for a single point of shooting, 53 against 52
    /// When the free-kick order is made
    /// Then the point counts, though shooting counts half: the better of the two goes first.
    #[test]
    fn a_single_point_of_shooting_counts_for_free_kicks() {
        let squad = [
            player("better", Position::Striker, |a| a.shooting = 53),
            player("other", Position::Striker, |a| a.shooting = 52),
        ];

        let picks = takers(&squad);

        assert_eq!(
            order(&picks.free_kick_ranking),
            [("better", 51), ("other", 50)]
        );
    }

    /// Given two players whose averages round to the same score, and two with the same figure
    /// When the penalty order is made
    /// Then it goes by the figure, not the rounded score, and the later of the eleven goes first
    ///      where the figures are equal.
    #[test]
    fn the_order_goes_by_the_figure_and_not_by_its_rounding() {
        let squad = [
            player("sharper", Position::Striker, |a| a.shooting = 62),
            player("blunter", Position::Striker, |a| a.shooting = 61),
            player("earlier", Position::Striker, |_| ()),
            player("later", Position::Striker, |_| ()),
        ];

        let picks = takers(&squad);

        assert_eq!(
            order(&picks.penalty_ranking),
            [
                ("sharper", 56),
                ("blunter", 56),
                ("later", 50),
                ("earlier", 50)
            ]
        );
    }
}
