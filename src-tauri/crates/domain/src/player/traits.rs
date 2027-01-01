use super::AttributeKey::{self, *};
use super::{PlayerAttributes, PlayerTrait, Position};
use serde::Serialize;

/// Which side of its limit an attribute has to be on, written by the sign the screens compare by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum LimitOperator {
    #[serde(rename = ">=")]
    AtLeast,
    #[serde(rename = "<")]
    Below,
}

/// What a trait asks of one attribute.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct TraitRequirement {
    pub attribute: AttributeKey,
    pub operator: LimitOperator,
    pub value: u8,
}

impl TraitRequirement {
    fn is_met_by(&self, attributes: &PlayerAttributes) -> bool {
        let value = self.attribute.value_in(attributes);
        match self.operator {
            LimitOperator::AtLeast => value >= self.value,
            LimitOperator::Below => value < self.value,
        }
    }
}

const fn at_least(attribute: AttributeKey, value: u8) -> TraitRequirement {
    TraitRequirement {
        attribute,
        operator: LimitOperator::AtLeast,
        value,
    }
}

const fn below(attribute: AttributeKey, value: u8) -> TraitRequirement {
    TraitRequirement {
        attribute,
        operator: LimitOperator::Below,
        value,
    }
}

/// Every trait a player earns from attributes alone, in the order a player's traits are listed,
/// with all it asks. The badges' tooltips state the same limits, exported from here. Wonderkid is
/// not one of them: it goes by age and potential (`ofm_core::player_rating`).
pub const TRAIT_REQUIREMENTS: &[(PlayerTrait, &[TraitRequirement])] = &[
    (PlayerTrait::Speedster, &[at_least(Pace, 85)]),
    (
        PlayerTrait::Tank,
        &[at_least(Strength, 85), at_least(Stamina, 75)],
    ),
    (PlayerTrait::Agile, &[at_least(Agility, 85)]),
    (PlayerTrait::Tireless, &[at_least(Stamina, 90)]),
    (
        PlayerTrait::Playmaker,
        &[at_least(Passing, 80), at_least(Vision, 80)],
    ),
    (PlayerTrait::Sharpshooter, &[at_least(Shooting, 85)]),
    (PlayerTrait::Dribbler, &[at_least(Dribbling, 85)]),
    (
        PlayerTrait::BallWinner,
        &[at_least(Tackling, 80), at_least(Aggression, 70)],
    ),
    (
        PlayerTrait::Rock,
        &[at_least(Defending, 85), at_least(Positioning, 75)],
    ),
    (
        PlayerTrait::Leader,
        &[at_least(Leadership, 85), at_least(Teamwork, 75)],
    ),
    (
        PlayerTrait::CoolHead,
        &[at_least(Composure, 85), at_least(Decisions, 80)],
    ),
    (PlayerTrait::Visionary, &[at_least(Vision, 85)]),
    (
        PlayerTrait::HotHead,
        &[at_least(Aggression, 85), below(Composure, 50)],
    ),
    (PlayerTrait::TeamPlayer, &[at_least(Teamwork, 85)]),
    (PlayerTrait::SafeHands, &[at_least(Handling, 85)]),
    (PlayerTrait::CatReflexes, &[at_least(Reflexes, 85)]),
    (PlayerTrait::AerialDominance, &[at_least(Aerial, 85)]),
    (
        PlayerTrait::CompleteForward,
        &[
            at_least(Shooting, 75),
            at_least(Dribbling, 75),
            at_least(Pace, 70),
            at_least(Strength, 70),
        ],
    ),
    (
        PlayerTrait::Engine,
        &[
            at_least(Stamina, 85),
            at_least(Pace, 70),
            at_least(Teamwork, 75),
        ],
    ),
    (
        PlayerTrait::SetPieceSpecialist,
        &[
            at_least(Passing, 80),
            at_least(Shooting, 75),
            at_least(Vision, 75),
        ],
    ),
];

/// The traits a player's attributes earn, whatever position the player has.
pub fn compute_traits(attrs: &PlayerAttributes, _position: &Position) -> Vec<PlayerTrait> {
    TRAIT_REQUIREMENTS
        .iter()
        .filter(|(_, requirements)| requirements.iter().all(|limit| limit.is_met_by(attrs)))
        .map(|(earned, _)| earned.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A player with the same value in every attribute.
    fn every_attribute_at(value: u8) -> PlayerAttributes {
        PlayerAttributes {
            pace: value,
            stamina: value,
            strength: value,
            agility: value,
            passing: value,
            shooting: value,
            tackling: value,
            dribbling: value,
            defending: value,
            positioning: value,
            vision: value,
            decisions: value,
            composure: value,
            aggression: value,
            teamwork: value,
            leadership: value,
            handling: value,
            reflexes: value,
            aerial: value,
        }
    }

    fn traits_of(attributes: &PlayerAttributes) -> Vec<PlayerTrait> {
        compute_traits(attributes, &Position::Midfielder)
    }

    /// One test for each limit of each trait.
    ///
    /// Given a player exactly at every limit of the trait, and one who misses a single limit by
    /// one point
    /// When their traits are worked out
    /// Then the first has the trait and the second does not.
    macro_rules! trait_limits {
        ($($name:ident: $earned:ident at { $($key:ident: $limit:literal),+ },
           lost with $missed:ident: $short:literal;)+) => {
            $(
                #[test]
                fn $name() {
                    let at_the_limits = PlayerAttributes {
                        $($key: $limit,)+
                        ..every_attribute_at(1)
                    };
                    let just_short = PlayerAttributes {
                        $missed: $short,
                        ..at_the_limits.clone()
                    };

                    assert!(traits_of(&at_the_limits).contains(&PlayerTrait::$earned));
                    assert!(!traits_of(&just_short).contains(&PlayerTrait::$earned));
                }
            )+
        };
    }

    trait_limits! {
        speedster_has_a_limit_on_pace: Speedster at { pace: 85 }, lost with pace: 84;
        tank_has_a_limit_on_strength: Tank at { strength: 85, stamina: 75 }, lost with strength: 84;
        tank_has_a_limit_on_stamina: Tank at { strength: 85, stamina: 75 }, lost with stamina: 74;
        agile_has_a_limit_on_agility: Agile at { agility: 85 }, lost with agility: 84;
        tireless_has_a_limit_on_stamina: Tireless at { stamina: 90 }, lost with stamina: 89;
        playmaker_has_a_limit_on_passing: Playmaker at { passing: 80, vision: 80 }, lost with passing: 79;
        playmaker_has_a_limit_on_vision: Playmaker at { passing: 80, vision: 80 }, lost with vision: 79;
        sharpshooter_has_a_limit_on_shooting: Sharpshooter at { shooting: 85 }, lost with shooting: 84;
        dribbler_has_a_limit_on_dribbling: Dribbler at { dribbling: 85 }, lost with dribbling: 84;
        ball_winner_has_a_limit_on_tackling: BallWinner at { tackling: 80, aggression: 70 }, lost with tackling: 79;
        ball_winner_has_a_limit_on_aggression: BallWinner at { tackling: 80, aggression: 70 }, lost with aggression: 69;
        rock_has_a_limit_on_defending: Rock at { defending: 85, positioning: 75 }, lost with defending: 84;
        rock_has_a_limit_on_positioning: Rock at { defending: 85, positioning: 75 }, lost with positioning: 74;
        leader_has_a_limit_on_leadership: Leader at { leadership: 85, teamwork: 75 }, lost with leadership: 84;
        leader_has_a_limit_on_teamwork: Leader at { leadership: 85, teamwork: 75 }, lost with teamwork: 74;
        cool_head_has_a_limit_on_composure: CoolHead at { composure: 85, decisions: 80 }, lost with composure: 84;
        cool_head_has_a_limit_on_decisions: CoolHead at { composure: 85, decisions: 80 }, lost with decisions: 79;
        visionary_has_a_limit_on_vision: Visionary at { vision: 85 }, lost with vision: 84;
        hot_head_has_a_limit_on_aggression: HotHead at { aggression: 85, composure: 49 }, lost with aggression: 84;
        hot_head_has_a_limit_on_composure: HotHead at { aggression: 85, composure: 49 }, lost with composure: 50;
        team_player_has_a_limit_on_teamwork: TeamPlayer at { teamwork: 85 }, lost with teamwork: 84;
        safe_hands_has_a_limit_on_handling: SafeHands at { handling: 85 }, lost with handling: 84;
        cat_reflexes_has_a_limit_on_reflexes: CatReflexes at { reflexes: 85 }, lost with reflexes: 84;
        aerial_dominance_has_a_limit_on_aerial: AerialDominance at { aerial: 85 }, lost with aerial: 84;
        complete_forward_has_a_limit_on_shooting: CompleteForward at { shooting: 75, dribbling: 75, pace: 70, strength: 70 }, lost with shooting: 74;
        complete_forward_has_a_limit_on_dribbling: CompleteForward at { shooting: 75, dribbling: 75, pace: 70, strength: 70 }, lost with dribbling: 74;
        complete_forward_has_a_limit_on_pace: CompleteForward at { shooting: 75, dribbling: 75, pace: 70, strength: 70 }, lost with pace: 69;
        complete_forward_has_a_limit_on_strength: CompleteForward at { shooting: 75, dribbling: 75, pace: 70, strength: 70 }, lost with strength: 69;
        engine_has_a_limit_on_stamina: Engine at { stamina: 85, pace: 70, teamwork: 75 }, lost with stamina: 84;
        engine_has_a_limit_on_pace: Engine at { stamina: 85, pace: 70, teamwork: 75 }, lost with pace: 69;
        engine_has_a_limit_on_teamwork: Engine at { stamina: 85, pace: 70, teamwork: 75 }, lost with teamwork: 74;
        set_piece_specialist_has_a_limit_on_passing: SetPieceSpecialist at { passing: 80, shooting: 75, vision: 75 }, lost with passing: 79;
        set_piece_specialist_has_a_limit_on_shooting: SetPieceSpecialist at { passing: 80, shooting: 75, vision: 75 }, lost with shooting: 74;
        set_piece_specialist_has_a_limit_on_vision: SetPieceSpecialist at { passing: 80, shooting: 75, vision: 75 }, lost with vision: 74;
    }

    /// Given a player with 99 in everything
    /// When their traits are worked out
    /// Then they include every trait attributes can earn but the one that asks for a low composure,
    ///      in the order the screens list them.
    #[test]
    fn traits_come_in_their_fixed_order() {
        assert_eq!(
            traits_of(&every_attribute_at(99)),
            [
                PlayerTrait::Speedster,
                PlayerTrait::Tank,
                PlayerTrait::Agile,
                PlayerTrait::Tireless,
                PlayerTrait::Playmaker,
                PlayerTrait::Sharpshooter,
                PlayerTrait::Dribbler,
                PlayerTrait::BallWinner,
                PlayerTrait::Rock,
                PlayerTrait::Leader,
                PlayerTrait::CoolHead,
                PlayerTrait::Visionary,
                PlayerTrait::TeamPlayer,
                PlayerTrait::SafeHands,
                PlayerTrait::CatReflexes,
                PlayerTrait::AerialDominance,
                PlayerTrait::CompleteForward,
                PlayerTrait::Engine,
                PlayerTrait::SetPieceSpecialist,
            ]
        );
    }
}
