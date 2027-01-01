use super::{PlayerAttributes, PlayerTrait, Position};

/// Derive traits purely from a player's attributes (position-independent).
pub fn compute_traits(attrs: &PlayerAttributes, _position: &Position) -> Vec<PlayerTrait> {
    let mut traits = Vec::new();

    // Physical
    if attrs.pace >= 85 {
        traits.push(PlayerTrait::Speedster);
    }
    if attrs.strength >= 85 && attrs.stamina >= 75 {
        traits.push(PlayerTrait::Tank);
    }
    if attrs.agility >= 85 {
        traits.push(PlayerTrait::Agile);
    }
    if attrs.stamina >= 90 {
        traits.push(PlayerTrait::Tireless);
    }

    // Technical
    if attrs.passing >= 80 && attrs.vision >= 80 {
        traits.push(PlayerTrait::Playmaker);
    }
    if attrs.shooting >= 85 {
        traits.push(PlayerTrait::Sharpshooter);
    }
    if attrs.dribbling >= 85 {
        traits.push(PlayerTrait::Dribbler);
    }
    if attrs.tackling >= 80 && attrs.aggression >= 70 {
        traits.push(PlayerTrait::BallWinner);
    }
    if attrs.defending >= 85 && attrs.positioning >= 75 {
        traits.push(PlayerTrait::Rock);
    }

    // Mental
    if attrs.leadership >= 85 && attrs.teamwork >= 75 {
        traits.push(PlayerTrait::Leader);
    }
    if attrs.composure >= 85 && attrs.decisions >= 80 {
        traits.push(PlayerTrait::CoolHead);
    }
    if attrs.vision >= 85 {
        traits.push(PlayerTrait::Visionary);
    }
    if attrs.aggression >= 85 && attrs.composure < 50 {
        traits.push(PlayerTrait::HotHead);
    }
    if attrs.teamwork >= 85 {
        traits.push(PlayerTrait::TeamPlayer);
    }

    // Goalkeeper-oriented (any player with high GK stats can earn these)
    if attrs.handling >= 85 {
        traits.push(PlayerTrait::SafeHands);
    }
    if attrs.reflexes >= 85 {
        traits.push(PlayerTrait::CatReflexes);
    }
    if attrs.aerial >= 85 {
        traits.push(PlayerTrait::AerialDominance);
    }

    // Combo / Special — purely attribute-based
    if attrs.shooting >= 75 && attrs.dribbling >= 75 && attrs.pace >= 70 && attrs.strength >= 70 {
        traits.push(PlayerTrait::CompleteForward);
    }
    if attrs.stamina >= 85 && attrs.pace >= 70 && attrs.teamwork >= 75 {
        traits.push(PlayerTrait::Engine);
    }
    if attrs.passing >= 80 && attrs.shooting >= 75 && attrs.vision >= 75 {
        traits.push(PlayerTrait::SetPieceSpecialist);
    }

    traits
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
