use super::indices::StandingByTeam;
use super::{TeamCard, TeamCardColors, TeamCardManager, TeamCardMedia, TeamCardTeam, TeamStanding};
use crate::player_knowledge::{KnowledgeView, VisibleValue};
use domain::league::StandingEntry;
use domain::manager::Manager;
use domain::player::Player;
use domain::team::{PlayStyle, Team};
use std::collections::HashMap;

pub(super) fn project_card(
    team: &Team,
    players_by_team: &HashMap<&str, Vec<&Player>>,
    standing_by_team: &StandingByTeam,
    view: &KnowledgeView,
    manager: Option<&Manager>,
) -> TeamCard {
    let roster: &[&Player] = players_by_team
        .get(team.id.as_str())
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let roster_size = roster.len();
    // Of the values the club may see: an exact total would tell an unknown squad's worth.
    let total_value: VisibleValue = roster
        .iter()
        .map(|p| VisibleValue::of(&view.knowledge(p), p.market_value))
        .sum();
    // The rating of a squad the club does not know is withheld, never made from the few players
    // it has scouted (maintainer, L2c).
    let club_ovr = view
        .knows_squad_at(&team.id)
        .then(|| crate::club_rating::displayed_squad_ovr(roster, &team.formation))
        .flatten();

    let (league_pos, standing) = match standing_by_team.get(team.id.as_str()).cloned() {
        Some((pos, standing)) => (pos, Some(standing)),
        None => (0, None),
    };

    TeamCard {
        team: project_team_data(team),
        roster_size,
        club_ovr,
        total_value: total_value.from,
        total_value_to: total_value.to,
        league_pos,
        standing,
        form: team.form.clone(),
        manager: manager.map(|manager| TeamCardManager {
            id: manager.id.clone(),
            name: manager.display_name.clone(),
        }),
    }
}

fn project_team_data(team: &Team) -> TeamCardTeam {
    TeamCardTeam {
        id: team.id.clone(),
        name: team.name.clone(),
        short_name: team.short_name.clone(),
        city: team.city.clone(),
        country: team.country.clone(),
        colors: TeamCardColors {
            primary: team.colors.primary.clone(),
            secondary: team.colors.secondary.clone(),
        },
        formation: team.formation.clone(),
        play_style: play_style_name(&team.play_style),
        founded_year: team.founded_year,
        reputation: team.reputation,
        media: TeamCardMedia {
            logo: team.media.logo.clone(),
        },
    }
}

pub(super) fn project_standing(entry: &StandingEntry) -> TeamStanding {
    TeamStanding {
        played: entry.played,
        won: entry.won,
        drawn: entry.drawn,
        lost: entry.lost,
        goals_for: entry.goals_for,
        goals_against: entry.goals_against,
        points: entry.points,
    }
}

fn play_style_name(style: &PlayStyle) -> String {
    match style {
        PlayStyle::Balanced => "Balanced",
        PlayStyle::Attacking => "Attacking",
        PlayStyle::Defensive => "Defensive",
        PlayStyle::Possession => "Possession",
        PlayStyle::Counter => "Counter",
        PlayStyle::HighPress => "HighPress",
    }
    .to_string()
}
