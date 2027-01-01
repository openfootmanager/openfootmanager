//! What the team-selection screen shows of every club's squad before a career begins: each
//! player's rating, the squad's average, club facts and the board's opening expectation.
//!
//! The knowledge rule (`player_knowledge`) decides what a manager sees of other clubs' players
//! once he has one; before a career there is no club whose knowledge could apply, and choosing a
//! club blind is no choice (maintainer, wire-knowledge Q1, 2 Nov). So the screen gets its own
//! answer, and only while no career has begun: a manager between jobs later in a career sees
//! players through the knowledge rule, not through this.

use serde::Serialize;
use ts_rs::TS;

use crate::board_objectives::{OpeningExpectation, opening_expectation};
use crate::slices::teams::TeamCardColors;
use domain::league::{CompetitionScope, CompetitionType};
use domain::player::Position;
use domain::team::Team;

use crate::game::Game;
use crate::slices::teams::players_by_club;
use domain::player::Player;

/// Every club's squad as the team-selection screen rates it; no club at all once a career has
/// begun.
#[derive(Debug, Serialize, PartialEq, Eq, TS)]
pub struct TeamSelectionRatings {
    pub clubs: Vec<ClubSquadRatings>,
}

/// One club's squad: its Club OVR (the club card's rule) and its players, best rated first, so the
/// first eleven are its likely starting side.
#[derive(Debug, Serialize, PartialEq, Eq, TS)]
pub struct ClubSquadRatings {
    pub team_id: String,
    /// None for a club that cannot field eleven.
    pub club_ovr: Option<u8>,
    pub players: Vec<RatedPlayer>,
    #[serde(default)]
    pub stadium_name: String,
    #[serde(default)]
    pub stadium_capacity: u32,
    /// Integer euros, as held by the club.
    #[serde(default)]
    pub transfer_budget: i64,
    /// Integer euros per week, as held by the club.
    #[serde(default)]
    pub weekly_wage_budget: i64,
    /// Cash on hand in integer euros; may be negative.
    #[serde(default)]
    pub balance: i64,
    #[serde(default)]
    pub colors: TeamCardColors,
    #[serde(default)]
    pub founded_year: u32,
    #[serde(default)]
    pub competitions: Vec<ClubCompetition>,
    #[serde(default)]
    pub key_players: Vec<KeyPlayer>,
    #[serde(default)]
    pub reputation_key: String,
    /// `None` for a club the board has set no mandate for.
    #[serde(default)]
    pub opening_expectation: Option<OpeningExpectation>,
}

#[derive(Debug, Serialize, PartialEq, Eq, TS)]
pub struct RatedPlayer {
    pub player_id: String,
    pub ovr: u8,
}

/// Public identity of a competition the club actually contests.
#[derive(Debug, Serialize, PartialEq, Eq, TS)]
pub struct ClubCompetition {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub name_key: Option<String>,
    #[serde(default)]
    pub season: u32,
    #[serde(default)]
    pub kind: CompetitionType,
    #[serde(default)]
    pub scope: CompetitionScope,
}

#[derive(Debug, Serialize, PartialEq, Eq, TS)]
pub struct KeyPlayer {
    #[serde(default)]
    pub player_id: String,
    #[serde(default)]
    pub name: String,
    /// Natural position, independent of the slot the club currently deploys the player in.
    #[serde(default)]
    pub position: Position,
    #[serde(default)]
    pub ovr: u8,
}

/// The existing club-selection reputation words, now decided alongside the club's facts.
fn reputation_key(reputation: u32) -> &'static str {
    match reputation {
        750.. => "teamSelect.repWorldClass",
        600.. => "teamSelect.repStrong",
        400.. => "teamSelect.repAverage",
        _ => "teamSelect.repDeveloping",
    }
}

fn club_competitions(game: &Game, club_id: &str) -> Vec<ClubCompetition> {
    game.competitions_in_play()
        .iter()
        .filter(|competition| Game::club_takes_part_in(competition, club_id))
        .map(|competition| ClubCompetition {
            id: competition.id.clone(),
            name: competition.name.clone(),
            name_key: competition.name_key.clone(),
            season: competition.season,
            kind: competition.kind.clone(),
            scope: competition.scope.clone(),
        })
        .collect()
}

fn project_club(
    game: &Game,
    team: &Team,
    squad: &[&Player],
    relegation: &crate::board_expectations::RelegationPlaces<'_>,
) -> ClubSquadRatings {
    ClubSquadRatings {
        team_id: team.id.clone(),
        club_ovr: crate::club_rating::displayed_squad_ovr(squad, &team.formation),
        players: squad
            .iter()
            .map(|player| RatedPlayer {
                player_id: player.id.clone(),
                ovr: player.ovr,
            })
            .collect(),
        stadium_name: team.stadium_name.clone(),
        stadium_capacity: team.stadium_capacity,
        transfer_budget: team.transfer_budget,
        weekly_wage_budget: team.wage_budget,
        balance: team.finance,
        colors: TeamCardColors {
            primary: team.colors.primary.clone(),
            secondary: team.colors.secondary.clone(),
        },
        founded_year: team.founded_year,
        competitions: club_competitions(game, &team.id),
        key_players: squad
            .iter()
            .take(5)
            .map(|player| KeyPlayer {
                player_id: player.id.clone(),
                name: player.match_name.clone(),
                position: player.natural_position.clone(),
                ovr: player.ovr,
            })
            .collect(),
        reputation_key: reputation_key(team.reputation).into(),
        opening_expectation: opening_expectation(game, team, relegation),
    }
}

/// Before a career has begun: the manager has no club and has never had one.
fn before_a_career(game: &Game) -> bool {
    game.manager.team_id.is_none() && game.manager.career_history.is_empty()
}

/// Every club's squad as the team-selection screen rates it, before a career begins; no club once
/// one has begun (see [`TeamSelectionRatings`]). The players are grouped by club in one pass, since
/// this runs under the game's lock and a world holds thousands of them.
pub fn query_team_selection(game: &Game) -> TeamSelectionRatings {
    if !before_a_career(game) {
        return TeamSelectionRatings { clubs: Vec::new() };
    }
    let by_club = players_by_club(&game.players);
    let relegation = crate::board_expectations::RelegationPlaces::new(&game.competitions);
    let clubs = game
        .teams
        .iter()
        .map(|team| {
            let mut squad: Vec<&Player> =
                by_club.get(team.id.as_str()).cloned().unwrap_or_default();
            squad.sort_by(|left, right| right.ovr.cmp(&left.ovr).then(left.id.cmp(&right.id)));
            project_club(game, team, &squad, &relegation)
        })
        .collect();
    TeamSelectionRatings { clubs }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::GameClock;
    use domain::date::Day;
    use domain::manager::{Manager, ManagerCareerEntry};
    use domain::player::Position;
    use domain::team::Team;

    fn team(id: &str) -> Team {
        Team::new(
            id.into(),
            id.into(),
            id.into(),
            "ENG".into(),
            "Town".into(),
            "Ground".into(),
            20_000,
        )
    }

    fn rated(id: &str, club: &str, ovr: u8) -> Player {
        let mut player = Player::new(
            id.into(),
            id.into(),
            id.into(),
            "2000-01-01".into(),
            "ENG".into(),
            Position::Midfielder,
            crate::test_support::uniform_attributes(60),
        );
        player.team_id = Some(club.into());
        player.ovr = ovr;
        player
    }

    /// A world before any career: two clubs, a fresh manager with no club.
    fn world() -> Game {
        let manager = Manager::new(
            "m".into(),
            "A".into(),
            "B".into(),
            "1980-01-01".into(),
            "ENG".into(),
        );
        let clock = GameClock::new(Day::from_ymd(2026, 7, 1).unwrap().noon().into());
        Game::new(
            clock,
            manager,
            vec![team("north"), team("south")],
            vec![
                rated("n1", "north", 70),
                rated("n2", "north", 81),
                rated("n3", "north", 74),
                rated("n4", "north", 73),
                rated("s1", "south", 60),
            ],
            vec![],
            vec![],
        )
    }

    /// Given two clubs with distinct non-default facts, when selection is queried by team ID,
    /// then each club carries its own stadium, finances, colours and founding year.
    #[test]
    fn club_facts_come_from_the_selected_club() {
        let mut game = world();
        let north = &mut game.teams[0];
        north.stadium_name = "North End".into();
        north.stadium_capacity = 18_432;
        north.transfer_budget = 8_765_432;
        north.wage_budget = 123_456;
        north.finance = -654_321;
        north.colors.primary = "#123456".into();
        north.colors.secondary = "#abcdef".into();
        north.founded_year = 1897;
        let south = &mut game.teams[1];
        south.stadium_name = "South Park".into();
        south.stadium_capacity = 31_678;
        south.transfer_budget = 2_345_678;
        south.wage_budget = 98_765;
        south.finance = 543_210;
        south.colors.primary = "#654321".into();
        south.colors.secondary = "#fedcba".into();
        south.founded_year = 1923;

        let wire = serde_json::to_value(query_team_selection(&game)).unwrap();
        let clubs = wire["clubs"].as_array().unwrap();
        assert_eq!(clubs.len(), 2);
        let expected_clubs = [
            serde_json::json!({
                "team_id": "north",
                "stadium_name": "North End",
                "stadium_capacity": 18_432,
                "transfer_budget": 8_765_432,
                "weekly_wage_budget": 123_456,
                "balance": -654_321,
                "colors": { "primary": "#123456", "secondary": "#abcdef" },
                "founded_year": 1897,
            }),
            serde_json::json!({
                "team_id": "south",
                "stadium_name": "South Park",
                "stadium_capacity": 31_678,
                "transfer_budget": 2_345_678,
                "weekly_wage_budget": 98_765,
                "balance": 543_210,
                "colors": { "primary": "#654321", "secondary": "#fedcba" },
                "founded_year": 1923,
            }),
        ];
        for expected in expected_clubs {
            let team_id = expected["team_id"].as_str().unwrap();
            let facts = clubs
                .iter()
                .find(|club| club["team_id"] == team_id)
                .unwrap();
            for (field, value) in expected.as_object().unwrap() {
                assert_eq!(&facts[field], value, "{team_id}.{field}");
            }
            assert!(
                facts.get("wage_budget").is_none(),
                "{team_id}: ambiguous wage-budget key"
            );
        }
    }

    /// Given more than five players, a tie, and a better rival, when selection is queried,
    /// then the five strongest own players carry their real position, name and OVR in stable order.
    #[test]
    fn key_players_are_the_best_five_of_the_clubs_own_squad() {
        let mut game = world();
        game.players.extend([
            rated("n5", "north", 81),
            rated("n6", "north", 69),
            rated("n7", "north", 72),
            rated("rival", "south", 99),
        ]);
        game.players[1].position = Position::Defender;
        game.players[1].natural_position = Position::Striker;
        game.players[1].match_name = "Ada North".into();
        game.players[1].full_name = "Ada Maria North".into();
        game.players.reverse();
        let wire = serde_json::to_value(query_team_selection(&game)).unwrap();
        let keys = wire["clubs"][0]["key_players"]
            .as_array()
            .expect("key players");
        assert_eq!(keys.len(), 5);
        let ids: Vec<_> = keys
            .iter()
            .map(|p| p["player_id"].as_str().unwrap())
            .collect();
        assert_eq!(ids, ["n2", "n5", "n3", "n4", "n7"]);
        assert_eq!(keys[0]["name"], "Ada North");
        assert_eq!(keys[0]["position"], "Striker");
        assert_eq!(keys[0]["ovr"], 81);
    }

    /// Given empty and short squads, when selection is queried, then key players are not padded.
    #[test]
    fn short_and_empty_squads_only_return_existing_key_players() {
        let mut game = world();
        game.players
            .retain(|player| player.team_id.as_deref() == Some("south"));
        let wire = serde_json::to_value(query_team_selection(&game)).unwrap();
        assert_eq!(wire["clubs"][0]["key_players"], serde_json::json!([]));
        assert_eq!(wire["clubs"][1]["key_players"].as_array().unwrap().len(), 1);
    }

    /// Given league, cup and continental entries plus an unrelated cup and a legacy mirror,
    /// when selection is queried, then membership and translated competition metadata are preserved.
    #[test]
    fn competitions_are_only_the_clubs_actual_entries() {
        use domain::league::{CompetitionType, League};
        let mut game = world();
        let mut league = League::new(
            "league".into(),
            "Northern League".into(),
            2026,
            &["north".into()],
        );
        league.name_key = Some("custom.league".into());
        let mut cup = League::new("cup".into(), "Northern Cup".into(), 2026, &["north".into()]);
        cup.kind = CompetitionType::Cup;
        let mut continental = cup.clone();
        continental.id = "continental".into();
        continental.kind = CompetitionType::ContinentalClub;
        continental.scope = domain::league::CompetitionScope::Continental;
        let mut unrelated = cup.clone();
        unrelated.id = "other".into();
        unrelated.participant_ids = vec!["south".into()];
        unrelated.standings.clear();
        game.league = Some(league.clone());
        game.competitions = vec![league, cup, continental, unrelated];
        let wire = serde_json::to_value(query_team_selection(&game)).unwrap();
        let entries = wire["clubs"][0]["competitions"]
            .as_array()
            .expect("competitions");
        let ids: Vec<_> = entries.iter().map(|c| c["id"].as_str().unwrap()).collect();
        assert_eq!(ids, ["league", "cup", "continental"]);
        assert_eq!(entries[0]["name"], "Northern League");
        assert_eq!(entries[0]["name_key"], "custom.league");
        assert_eq!(entries[0]["season"], 2026);
        assert_eq!(entries[0]["kind"], "League");
        assert_eq!(entries[1]["kind"], "Cup");
        assert_eq!(entries[2]["kind"], "ContinentalClub");
        assert_eq!(entries[2]["scope"], "Continental");
    }

    /// Given a legacy league with no modern competition list, when selection is queried,
    /// then its standings still identify the club's competition without inventing any entries.
    #[test]
    fn legacy_competitions_use_standings_when_participants_are_absent() {
        use domain::league::League;
        let mut game = world();
        let mut league = League::new(
            "legacy".into(),
            "Legacy League".into(),
            2026,
            &["north".into()],
        );
        league.participant_ids.clear();
        game.league = Some(league);
        let wire = serde_json::to_value(query_team_selection(&game)).unwrap();
        assert_eq!(wire["clubs"][0]["competitions"][0]["id"], "legacy");
        assert_eq!(wire["clubs"][1]["competitions"], serde_json::json!([]));
    }

    /// The board's mandate for north in `league_id`'s 2026 edition: `place`, or `points`.
    fn mandate_north(game: &mut Game, league_id: &str, place: u32, points: u32) {
        game.board.mandates.push(domain::board::SeasonMandate {
            club_id: "north".into(),
            competition_id: league_id.into(),
            season: 2026,
            kind: domain::board::MandateKind::FullEdition,
            position_target: Some(place),
            points_floor: points,
            games: 38,
            ..Default::default()
        });
    }

    fn twenty_club_ids() -> Vec<String> {
        (0..20)
            .map(|index| {
                if index == 0 {
                    "north".into()
                } else {
                    format!("club{index}")
                }
            })
            .collect()
    }

    /// Hires a manager at north, whose board asks for `place` in a twenty-club league nobody is
    /// relegated from, with an unrelated league in the mirror and a smaller split table listing
    /// north too, and checks the preview named the place, its words and the points the board
    /// then sets.
    fn assert_the_preview_matches_the_board(place: u32, word: &str) {
        use domain::league::League;
        let mut game = world();
        let ids = twenty_club_ids();
        let league = League::new("north-league".into(), "League".into(), 2026, &ids);
        let other = League::new(
            "other-league".into(),
            "Other".into(),
            2026,
            &["south".into(), "rival".into()],
        );
        let later_split = League::new("later-split".into(), "Later split".into(), 2026, &ids[..4]);
        game.league = Some(other.clone());
        game.competitions = vec![other, league, later_split];
        mandate_north(&mut game, "north-league", place, 40 + place);

        let wire = serde_json::to_value(query_team_selection(&game)).unwrap();
        let preview = &wire["clubs"][0]["opening_expectation"];
        crate::job_offers::hire_manager(&mut game, "north", "2026-07-01").unwrap();
        crate::board_objectives::generate_objectives(&mut game);
        let target = |objective_type: crate::game::ObjectiveType| {
            game.board_objectives
                .iter()
                .find(|objective| objective.objective_type == objective_type)
                .unwrap()
                .target
        };

        let position = target(crate::game::ObjectiveType::LeaguePosition);
        assert_eq!(position, place);
        assert_eq!(preview["target_position"], position, "place {place}");
        assert_eq!(
            preview["points_floor"],
            target(crate::game::ObjectiveType::LeaguePoints)
        );
        assert_eq!(
            preview["label_key"],
            format!("teamSelect.expectations.{word}")
        );
    }

    /// Given north's board asking for the title
    /// When north is previewed, then hired and set its objectives
    /// Then the preview names 1st, the title, and the points the board then sets
    #[test]
    fn a_title_preview_matches_the_board_after_hiring() {
        assert_the_preview_matches_the_board(1, "title");
    }

    /// Given north's board asking for 5th of twenty
    /// When north is previewed, then hired and set its objectives
    /// Then the preview names 5th, the top half, and the points the board then sets
    #[test]
    fn a_top_half_preview_matches_the_board_after_hiring() {
        assert_the_preview_matches_the_board(5, "topHalf");
    }

    /// Given north's board asking for 10th of twenty
    /// When north is previewed, then hired and set its objectives
    /// Then the preview names 10th as mid-table, halfway down being where mid-table starts
    #[test]
    fn a_halfway_preview_reads_mid_table() {
        assert_the_preview_matches_the_board(10, "midTable");
    }

    /// Given north's board asking for 15th of twenty in a league nobody is relegated from
    /// When north is previewed, then hired and set its objectives
    /// Then the preview names 15th as mid-table: there is no drop to fight
    #[test]
    fn a_low_preview_in_a_league_nobody_leaves_reads_mid_table() {
        assert_the_preview_matches_the_board(15, "midTable");
    }

    /// Given north's board asking for 44 points and no place, as it asks a lone rated club among
    ///       clubs that cannot field a side
    /// When north is previewed, then hired and set its objectives
    /// Then the preview shows the 44 points the board then sets, with no place and the words for
    ///      a points target, rather than nothing
    #[test]
    fn a_points_only_mandate_previews_its_points() {
        use domain::league::League;
        let mut game = world();
        let league = League::new("league".into(), "League".into(), 2026, &twenty_club_ids());
        game.competitions = vec![league];
        mandate_north(&mut game, "league", 1, 44);
        game.board.mandates[0].position_target = None;

        let preview = norths_opening_expectation(&game);
        crate::job_offers::hire_manager(&mut game, "north", "2026-07-01").unwrap();
        crate::board_objectives::generate_objectives(&mut game);

        assert_eq!(preview.target_position, None);
        assert_eq!(preview.points_floor, 44);
        assert_eq!(preview.label_key, "teamSelect.expectations.points");
        let points = game
            .board_objectives
            .iter()
            .find(|objective| objective.objective_type == crate::game::ObjectiveType::LeaguePoints)
            .map(|objective| objective.target);
        assert_eq!(points, Some(44));
    }

    /// Given a club the board has set no mandate for
    /// When selection is queried
    /// Then its preview is empty: the screen shows no expectation rather than an invented one
    #[test]
    fn a_club_with_no_mandate_has_no_opening_expectation() {
        let game = world();

        let wire = serde_json::to_value(query_team_selection(&game)).unwrap();

        assert!(wire["clubs"][0]["opening_expectation"].is_null());
    }

    /// Given a top-quarter target that earns a continental berth, when selection is queried,
    /// then its label names continental qualification without changing the board target.
    #[test]
    fn a_continental_expectation_requires_a_berth_at_the_target_position() {
        use domain::league::{Berth, BerthRule, CompetitionType, League};
        for (last_qualifying_position, word) in [(4, "topHalf"), (5, "continental")] {
            let mut game = world();
            let mut league =
                League::new("league".into(), "League".into(), 2026, &twenty_club_ids());
            league.berths.push(Berth {
                target: "continental".into(),
                rule: BerthRule::PositionRange {
                    from: 1,
                    to: last_qualifying_position,
                },
                fallback_to: None,
            });
            let mut continental = League::new(
                "continental".into(),
                "Champions Cup".into(),
                2026,
                &eight_continental_clubs(),
            );
            continental.kind = CompetitionType::ContinentalClub;
            game.competitions = vec![league, continental];
            mandate_north(&mut game, "league", 5, 60);
            let wire = serde_json::to_value(query_team_selection(&game)).unwrap();
            let preview = &wire["clubs"][0]["opening_expectation"];
            assert_eq!(preview["target_position"], 5);
            assert_eq!(
                preview["label_key"],
                format!("teamSelect.expectations.{word}")
            );
        }
    }

    /// The field of a cup with room for the five clubs the league sends it.
    fn eight_continental_clubs() -> Vec<String> {
        (0..8).map(|index| format!("entrant{index}")).collect()
    }

    fn world_with_continental_berth(place: u32) -> Game {
        use domain::league::{Berth, BerthRule, CompetitionScope, CompetitionType, League};
        let mut game = world();
        let mut league = League::new("league".into(), "League".into(), 2026, &twenty_club_ids());
        league.berths.push(Berth {
            target: "continental".into(),
            rule: BerthRule::PositionRange { from: 1, to: 5 },
            fallback_to: None,
        });
        let mut continental = League::new(
            "continental".into(),
            "Champions Cup".into(),
            2026,
            &eight_continental_clubs(),
        );
        continental.kind = CompetitionType::ContinentalClub;
        continental.scope = CompetitionScope::Continental;
        game.competitions = vec![league, continental];
        mandate_north(&mut game, "league", place, 60);
        game
    }

    fn norths_opening_expectation(game: &Game) -> OpeningExpectation {
        query_team_selection(game)
            .clubs
            .into_iter()
            .find(|club| club.team_id == "north")
            .unwrap()
            .opening_expectation
            .expect("north has a mandate")
    }

    /// Given a target of 5th, the last of five places with a berth, and a continental cup of four
    /// When selection is queried
    /// Then the label is the top half: a club that finishes 5th can be left out of the cup
    #[test]
    fn a_cup_too_small_for_its_berths_does_not_promise_a_continental_place() {
        let mut game = world_with_continental_berth(5);
        game.competitions[1].participant_ids.truncate(4);

        let expectation = norths_opening_expectation(&game);

        assert_eq!(expectation.target_position, Some(5));
        assert_eq!(expectation.label_key, "teamSelect.expectations.topHalf");
    }

    /// Given a continental berth including first place, when the board's target becomes the title,
    /// then the title label takes precedence over continental qualification.
    #[test]
    fn a_title_target_keeps_its_label_when_it_also_earns_a_continental_place() {
        let qualifying = norths_opening_expectation(&world_with_continental_berth(5));
        assert_eq!(qualifying.target_position, Some(5));
        assert_eq!(qualifying.label_key, "teamSelect.expectations.continental");

        let title = norths_opening_expectation(&world_with_continental_berth(1));
        assert_eq!(title.target_position, Some(1));
        assert_eq!(title.label_key, "teamSelect.expectations.title");
    }

    /// Given a position target earning a continental berth, when the berth requires a cup win,
    /// then reaching that league position no longer promises continental qualification.
    #[test]
    fn a_cup_winner_berth_does_not_promise_a_continental_place_for_league_position() {
        let mut game = world_with_continental_berth(5);
        assert_eq!(
            norths_opening_expectation(&game).label_key,
            "teamSelect.expectations.continental"
        );

        game.competitions[0].berths[0].rule = domain::league::BerthRule::CupWinner;
        let expectation = norths_opening_expectation(&game);
        assert_eq!(expectation.target_position, Some(5));
        assert_eq!(expectation.label_key, "teamSelect.expectations.topHalf");
    }

    /// Given a position target earning a continental berth, when the berth requires a playoff win,
    /// then reaching that league position no longer promises continental qualification.
    #[test]
    fn a_playoff_winner_berth_does_not_promise_a_continental_place_for_league_position() {
        let mut game = world_with_continental_berth(5);
        assert_eq!(
            norths_opening_expectation(&game).label_key,
            "teamSelect.expectations.continental"
        );

        game.competitions[0].berths[0].rule =
            domain::league::BerthRule::PlayoffWinner { from: 1, to: 5 };
        let expectation = norths_opening_expectation(&game);
        assert_eq!(expectation.target_position, Some(5));
        assert_eq!(expectation.label_key, "teamSelect.expectations.topHalf");
    }

    /// Given a generated two-country world whose English clubs can each field eleven, opened by
    ///       the board as a world build opens it
    /// When a career starts at north through its real bootstrap
    /// Then the board has set north a mandate before the first match, and the opening preview and
    ///      the first board objectives name the same place and points
    #[test]
    fn opening_expectation_survives_the_real_career_bootstrap() {
        let mut game = world();
        for club in ["north", "south"] {
            game.players.extend(crate::test_support::natural_eleven(
                &format!("{club}-xi"),
                club,
                70,
            ));
        }
        for id in ["brazil-a", "brazil-b"] {
            let mut club = team(id);
            club.country = "BR".into();
            club.football_nation = "BR".into();
            game.teams.push(club);
        }
        crate::world::ensure_multi_competition_foundations(&mut game);
        crate::board_expectations::issue_missing_forecasts(&mut game);
        crate::board_expectations::issue_opening_mandates(&mut game);
        let preview = norths_opening_expectation(&game);
        crate::career::begin_career(
            &mut game,
            "north",
            crate::career::CareerScope::default(),
            domain::stats::StatsState::default(),
        )
        .unwrap();
        crate::board_objectives::generate_objectives(&mut game);
        let target = |objective_type: crate::game::ObjectiveType| {
            game.board_objectives
                .iter()
                .find(|objective| objective.objective_type == objective_type)
                .map(|objective| objective.target)
        };

        assert_eq!(
            target(crate::game::ObjectiveType::LeaguePosition),
            preview.target_position
        );
        assert_eq!(
            target(crate::game::ObjectiveType::LeaguePoints),
            Some(preview.points_floor)
        );
    }

    /// Given the existing reputation boundaries, when selection is queried,
    /// then the backend selects the same translated reputation word the screen already uses.
    #[test]
    fn reputation_words_follow_the_existing_boundaries() {
        for (reputation, key) in [
            (0, "repDeveloping"),
            (399, "repDeveloping"),
            (400, "repAverage"),
            (599, "repAverage"),
            (600, "repStrong"),
            (749, "repStrong"),
            (750, "repWorldClass"),
            (1000, "repWorldClass"),
        ] {
            let mut game = world();
            game.teams[0].reputation = reputation;
            let wire = serde_json::to_value(query_team_selection(&game)).unwrap();
            assert_eq!(
                wire["clubs"][0]["reputation_key"],
                format!("teamSelect.{key}")
            );
        }
    }

    /// Given a world before any career
    /// When the team-selection screen asks for the squads
    /// Then every club comes with its players best rated first, and a club of four players, which
    ///      cannot field eleven, carries no Club OVR
    #[test]
    fn before_a_career_every_club_is_rated() {
        let ratings = query_team_selection(&world());

        let north = &ratings.clubs[0];
        assert_eq!(north.team_id, "north");
        let order: Vec<(&str, u8)> = north
            .players
            .iter()
            .map(|rated| (rated.player_id.as_str(), rated.ovr))
            .collect();
        assert_eq!(order, vec![("n2", 81), ("n3", 74), ("n4", 73), ("n1", 70)]);
        assert_eq!(north.club_ovr, None);
        assert_eq!(ratings.clubs[1].club_ovr, None);
    }

    /// Given a club with eleven naturals rated 70 and five reserves rated 40
    /// When the team-selection screen asks for the squads
    /// Then the club carries its Club OVR, the rating of the eleven it would pick, not the roster's
    ///      mean, which the reserves would drag to about 61
    #[test]
    fn a_club_is_shown_with_its_club_ovr_not_its_roster_mean() {
        let mut game = world();
        game.players
            .extend(crate::test_support::natural_eleven("x", "south", 70));
        game.players.extend((0..5).map(|index| {
            crate::test_support::rated_player(
                &format!("y{index}"),
                "south",
                Position::Midfielder,
                40,
            )
        }));

        let ratings = query_team_selection(&game);

        let south = ratings
            .clubs
            .iter()
            .find(|club| club.team_id == "south")
            .and_then(|club| club.club_ovr)
            .unwrap_or_default();
        assert!(south >= 65, "{south}: the roster mean was shown");
    }

    /// Given the manager has taken a club
    /// When the squads are asked for
    /// Then none comes: from then on the club's knowledge decides what he sees
    #[test]
    fn once_a_career_has_a_club_nothing_is_rated_here() {
        let mut game = world();
        game.manager.hire("north".into());

        assert!(query_team_selection(&game).clubs.is_empty());
    }

    /// Given a manager between jobs later in his career (no club, but a career behind him)
    /// When the squads are asked for
    /// Then none comes: being out of work is not a new career's team selection
    #[test]
    fn a_manager_between_jobs_is_not_shown_every_rating() {
        let mut game = world();
        game.manager.career_history.push(ManagerCareerEntry {
            team_id: "north".into(),
            team_name: "north".into(),
            start_date: "2024-07-01".into(),
            end_date: Some("2026-05-30".into()),
            matches: 76,
            wins: 30,
            draws: 20,
            losses: 26,
            best_league_position: Some(5),
            stint_id: None,
        });

        assert!(query_team_selection(&game).clubs.is_empty());
    }
}
