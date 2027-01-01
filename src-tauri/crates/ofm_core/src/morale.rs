//! How a player's morale moves, in one place.

use crate::game::Game;
use crate::training::TrainingScope;
use chrono::{Datelike, NaiveDate, Weekday};
use domain::league::FixtureStatus;
use domain::player::Player;
use std::collections::HashSet;

/// Bad news stops here. A knock takes a player no lower than this, and a player already below
/// it, which only the transfer market's knocks can do, is not lifted by bad news either.
pub const MORALE_FLOOR: u8 = 10;

const MORALE_CEILING: i16 = 100;

/// Where morale heads when nothing else moves it.
pub(crate) const NEUTRAL_MORALE: u8 = 50;

/// The share of the way back to [`NEUTRAL_MORALE`] a player covers at a time: one part in this.
const PARTS_OF_THE_WAY_BACK: i16 = 10;

/// The morale a player ends on after a change of `delta`.
///
/// A change never moves morale against its sign, and never by more than its size. Good news
/// lifts by `delta` and stops at 100. Bad news lowers by `-delta` and stops at
/// [`MORALE_FLOOR`], so a player who is already below the floor stays where he is.
///
/// Every morale event with a floor used to clamp to `(10, 100)` or `(5, 100)` on its own. A
/// clamp lifts whatever is below its floor, so a player at 3 who lost a match, or was told he
/// could leave, was raised to 10, and the same player gaining 2 jumped to 10 as well.
pub fn apply_morale_change(morale: u8, delta: i16) -> u8 {
    let current = i16::from(morale);
    let moved = current.saturating_add(delta);
    let bounded = if delta < 0 {
        moved.max(current.min(i16::from(MORALE_FLOOR)))
    } else {
        moved
    };
    bounded.clamp(0, MORALE_CEILING) as u8
}

/// Every Monday, the players of each club in `scope` that played for something in the last seven
/// days go a tenth of the way back to neutral, so that a run of results fades instead of adding up
/// for ever.
///
/// A club without a match has no results to fade. Its players go the same step back only once a
/// month, so a squad starts the new season somewhat calmer than it ended the old one but keeps
/// most of what it built up.
pub(crate) fn settle_morale_weekly(game: &mut Game, scope: TrainingScope<'_>) {
    let monday = game.clock.current_date.date_naive();
    if monday.weekday() != Weekday::Mon {
        return;
    }
    let first_of_the_month = monday.day() <= 7;
    let played = if first_of_the_month {
        HashSet::new()
    } else {
        clubs_that_played_in_the_week_to(game, monday)
    };
    for player in &mut game.players {
        let Some(club) = player.team_id.as_deref() else {
            continue;
        };
        if scope.covers(Some(club)) && (first_of_the_month || played.contains(club)) {
            player.morale = one_step_to_neutral(player);
        }
    }
}

/// The clubs that played for something in the seven days that end on `monday`. A renewed
/// competition's fixtures are in the archive, so the editions finished in that week count too.
fn clubs_that_played_in_the_week_to(game: &Game, monday: NaiveDate) -> HashSet<String> {
    let today = monday.to_string();
    let a_week_ago = (monday - chrono::Duration::days(7)).to_string();
    let archived = game
        .edition_archive
        .iter()
        .filter(|edition| edition.completed_on > a_week_ago)
        .flat_map(|edition| &edition.fixtures);
    game.competitions_in_play()
        .iter()
        .flat_map(|competition| &competition.fixtures)
        .chain(archived)
        .filter(|fixture| {
            fixture.status == FixtureStatus::Completed
                && fixture.is_competitive()
                && fixture.date > a_week_ago
                && fixture.date <= today
        })
        .flat_map(|fixture| [fixture.home_team_id.clone(), fixture.away_team_id.clone()])
        .collect()
}

/// A player's morale a tenth of the way nearer to neutral, to the nearest whole point. Time does
/// not lift a player with an unresolved issue: his manager has to deal with it.
fn one_step_to_neutral(player: &Player) -> u8 {
    let distance = i16::from(NEUTRAL_MORALE) - i16::from(player.morale);
    let half = PARTS_OF_THE_WAY_BACK / 2 * distance.signum();
    let step = (distance + half) / PARTS_OF_THE_WAY_BACK;
    if step > 0 && player.morale_core.unresolved_issue.is_some() {
        return player.morale;
    }
    apply_morale_change(player.morale, step)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
pub struct MoraleStatus {
    pub label_key: &'static str,
    pub tone: crate::rated_tone::RatedTone,
    pub low: bool,
    pub high: bool,
}

// Display only. Contract talks, events and the match engine have their own rules.
pub(crate) fn morale_status(score: u8) -> MoraleStatus {
    use crate::rated_tone::RatedTone;
    let (label_key, tone, low, high) = match score {
        0..=29 => ("tactics.moraleLevels.veryPoor", RatedTone::Bad, true, false),
        30..=39 => ("tactics.moraleLevels.poor", RatedTone::Low, true, false),
        40..=60 => ("tactics.moraleLevels.okay", RatedTone::Fair, false, false),
        61..=79 => ("tactics.moraleLevels.good", RatedTone::Good, false, false),
        _ => ("tactics.moraleLevels.veryGood", RatedTone::Top, false, true),
    };
    MoraleStatus {
        label_key,
        tone,
        low,
        high,
    }
}

/// Indexed by the score shown to the manager.
pub fn morale_bands() -> Vec<MoraleStatus> {
    (0..=100).map(morale_status).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::GameClock;
    use crate::test_support::uniform_attributes;
    use chrono::{TimeZone, Utc};
    use domain::edition_archive::CompletedEdition;
    use domain::league::{Fixture, FixtureCompetition, League};
    use domain::manager::Manager;
    use domain::player::{PlayerIssue, PlayerIssueCategory, Position};

    fn player(id: &str, club: Option<&str>, morale: u8) -> Player {
        let mut player = Player::new(
            id.into(),
            id.into(),
            id.into(),
            "1995-01-01".into(),
            "ENG".into(),
            Position::Midfielder,
            uniform_attributes(65),
        );
        player.team_id = club.map(Into::into);
        player.morale = morale;
        player
    }

    /// `players` on the given day of 2025, in a world where "played" met "rival" in a match of
    /// `competition` on 11 June, a Wednesday.
    fn world_on(
        month: u32,
        day: u32,
        competition: FixtureCompetition,
        players: Vec<Player>,
    ) -> Game {
        let manager = Manager::new(
            "manager".into(),
            "Test".into(),
            "Manager".into(),
            "1980-01-01".into(),
            "ENG".into(),
        );
        let clock = GameClock::new(Utc.with_ymd_and_hms(2025, month, day, 12, 0, 0).unwrap());
        let mut game = Game::new(clock, manager, vec![], players, vec![], vec![]);
        game.competitions = vec![League {
            id: "league".into(),
            fixtures: vec![Fixture {
                id: "fixture".into(),
                date: "2025-06-11".into(),
                home_team_id: "played".into(),
                away_team_id: "rival".into(),
                competition,
                status: FixtureStatus::Completed,
                ..Default::default()
            }],
            ..Default::default()
        }];
        game
    }

    fn morale_after_settling(mut game: Game) -> Vec<u8> {
        settle_morale_weekly(&mut game, TrainingScope::WHOLE_WORLD);
        game.players.iter().map(|player| player.morale).collect()
    }

    /// Given a club that played a league match last Wednesday, with players at 100, 90, 54, 50,
    ///       46, 20 and 0
    /// When Monday comes
    /// Then each goes a tenth of the way to 50, to the nearest point, and nobody passes it
    #[test]
    fn a_week_with_a_match_takes_morale_a_tenth_of_the_way_to_neutral() {
        let players = [100, 90, 54, 50, 46, 20, 0]
            .map(|morale| player("p", Some("played"), morale))
            .to_vec();
        let game = world_on(6, 16, FixtureCompetition::League, players);

        assert_eq!(morale_after_settling(game), [95, 86, 54, 50, 46, 23, 5]);
    }

    /// Given a club that played last week
    /// When any day but Monday comes
    /// Then morale stays where it is
    #[test]
    fn morale_settles_on_mondays_only() {
        let players = vec![player("p", Some("played"), 90)];
        let game = world_on(6, 17, FixtureCompetition::League, players);

        assert_eq!(morale_after_settling(game), [90]);
    }

    /// Given a club whose only match is on a Monday
    /// When that Monday ends, and then the next
    /// Then the match counts on the day itself and not a second time
    #[test]
    fn a_monday_match_settles_morale_once() {
        let mut game = world_on(
            6,
            9,
            FixtureCompetition::League,
            vec![player("p", Some("played"), 90)],
        );
        game.competitions[0].fixtures[0].date = "2025-06-09".into();

        settle_morale_weekly(&mut game, TrainingScope::WHOLE_WORLD);
        assert_eq!(game.players[0].morale, 86);

        game.clock.current_date += chrono::Duration::days(7);
        assert_eq!(morale_after_settling(game), [86]);
    }

    /// Given two clubs whose league ended on a Wednesday and was renewed before the next Monday
    /// When that Monday comes
    /// Then the match in the archive still counts, for both of them
    #[test]
    fn a_season_renewed_before_monday_still_counts_its_last_round() {
        let players = vec![
            player("home", Some("played"), 90),
            player("away", Some("rival"), 90),
        ];
        let mut game = world_on(6, 16, FixtureCompetition::League, players);
        let fixtures = std::mem::take(&mut game.competitions[0].fixtures);
        game.edition_archive.push(CompletedEdition {
            competition_id: "league".into(),
            season: 1,
            completed_on: "2025-06-11".into(),
            champion_id: "played".into(),
            participant_ids: vec!["played".into(), "rival".into()],
            standings: vec![],
            groups: vec![],
            knockout_rounds: vec![],
            fixtures,
        });

        assert_eq!(morale_after_settling(game), [86, 86]);
    }

    /// Given a club without a match last week, beside one whose only match was a friendly
    /// When a Monday comes that is not the first of its month
    /// Then the players of both keep their morale
    #[test]
    fn a_week_without_a_match_that_counts_leaves_morale_alone() {
        let players = vec![
            player("idle", Some("idle"), 90),
            player("friendly", Some("played"), 90),
        ];
        let game = world_on(6, 16, FixtureCompetition::Friendly, players);

        assert_eq!(morale_after_settling(game), [90, 90]);
    }

    /// Given a squad at 90 when its last match is behind it
    /// When a summer from 16 June to 31 August passes without another
    /// Then it goes back a step a month, to 82, and is nowhere near 50
    #[test]
    fn a_summer_keeps_most_of_what_a_season_built() {
        let mut game = world_on(
            6,
            16,
            FixtureCompetition::Friendly,
            vec![player("p", Some("played"), 90)],
        );
        for _ in 0..77 {
            settle_morale_weekly(&mut game, TrainingScope::WHOLE_WORLD);
            game.clock.current_date += chrono::Duration::days(1);
        }

        assert_eq!(game.players[0].morale, 82);
    }

    /// Given two players of a club that played, both with an unresolved issue, at 20 and at 90
    /// When Monday comes
    /// Then time does not lift the unhappy one, and the happy one still settles
    #[test]
    fn time_does_not_lift_a_player_with_an_unresolved_issue() {
        let players = [20, 90]
            .map(|morale| {
                let mut player = player("p", Some("played"), morale);
                player.morale_core.unresolved_issue = Some(PlayerIssue {
                    category: PlayerIssueCategory::PlayingTime,
                    severity: 40,
                });
                player
            })
            .to_vec();
        let game = world_on(6, 16, FixtureCompetition::League, players);

        assert_eq!(morale_after_settling(game), [20, 86]);
    }

    /// Given a player without a club
    /// When the first Monday of a month comes
    /// Then his morale stays: he has no club whose weeks could settle it
    #[test]
    fn a_player_without_a_club_does_not_settle() {
        let game = world_on(
            7,
            7,
            FixtureCompetition::League,
            vec![player("p", None, 90)],
        );

        assert_eq!(morale_after_settling(game), [90]);
    }

    /// Given every possible morale, when indexed by score, then each entry has its approved word, tone and groups.
    #[test]
    fn every_score_has_one_approved_description() {
        use crate::rated_tone::RatedTone::*;
        let bands = morale_bands();
        assert_eq!(bands.len(), 101);
        for (range, key, tone, low, high) in [
            (
                0usize..=29,
                "tactics.moraleLevels.veryPoor",
                Bad,
                true,
                false,
            ),
            (30..=39, "tactics.moraleLevels.poor", Low, true, false),
            (40..=60, "tactics.moraleLevels.okay", Fair, false, false),
            (61..=79, "tactics.moraleLevels.good", Good, false, false),
            (80..=100, "tactics.moraleLevels.veryGood", Top, false, true),
        ] {
            for score in range {
                let entry = bands[score];
                assert_eq!(
                    (entry.label_key, entry.tone, entry.low, entry.high),
                    (key, tone, low, high),
                    "morale {score}"
                );
            }
        }
    }

    /// Given a player at 50
    /// When bad news worth 5 lands
    /// Then he drops by 5, to 45
    #[test]
    fn bad_news_lowers_morale_by_its_size() {
        assert_eq!(apply_morale_change(50, -5), 45);
    }

    /// Given a player at 12
    /// When bad news worth 5 lands
    /// Then he stops at the floor of 10
    #[test]
    fn bad_news_stops_at_the_floor() {
        assert_eq!(apply_morale_change(12, -5), 10);
    }

    /// Given a player at 3, already below the floor
    /// When bad news worth 1 or worth 20 lands
    /// Then he stays at 3: bad news never lifts anyone
    #[test]
    fn bad_news_never_lifts_a_player_already_below_the_floor() {
        assert_eq!(
            (apply_morale_change(3, -1), apply_morale_change(3, -20)),
            (3, 3)
        );
    }

    /// Given a player at 3, below the floor
    /// When good news worth 2 lands
    /// Then he rises by 2, to 5, not to the floor
    #[test]
    fn good_news_lifts_morale_by_its_size_even_below_the_floor() {
        assert_eq!(apply_morale_change(3, 2), 5);
    }

    /// Given a player at 98
    /// When good news worth 5 lands
    /// Then he stops at 100
    #[test]
    fn good_news_stops_at_one_hundred() {
        assert_eq!(apply_morale_change(98, 5), 100);
    }

    /// Given a player at 3
    /// When a change of nothing is applied
    /// Then he stays at 3
    #[test]
    fn no_news_leaves_morale_where_it_is() {
        assert_eq!(apply_morale_change(3, 0), 3);
    }

    /// The hand-written morale changes outside this file that are meant to be there: knocks with a
    /// floor of 0, which the transfer market and a free agent's signing deal in. Each is its
    /// file and the statement's text (whitespace collapsed, no `;`), so moving one does not break
    /// the scan, but changing it does.
    const FLOOR_ZERO_CLAMPS: [(&str, &str); 3] = [
        (
            "contracts/free_agent.rs",
            "player.morale = (i16::from(player.morale) + 6).clamp(0, 100) as u8",
        ),
        (
            "transfers/execution.rs",
            "player.morale = (i16::from(player.morale) - 4).clamp(0, 100) as u8",
        ),
        (
            "transfers/market.rs",
            "player.morale = (i16::from(player.morale) - morale_drop).clamp(0, 100) as u8",
        ),
    ];

    /// A file's statements, whitespace collapsed: rustfmt wraps a long assignment over two lines,
    /// so a scan of lines would miss it.
    fn statements(source: &str) -> Vec<String> {
        source
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .split(';')
            .map(|statement| statement.trim().to_string())
            .collect()
    }

    /// The assignment in a statement that changes a player's morale by hand, from its target on: a
    /// compound assignment, or one that reads the target's own morale on its right, other than
    /// through the one rule. Setting a value outright (a fixture, a new player) is not a change.
    ///
    /// Two shapes are known to pass unseen, because catching them would flag every fixture that
    /// sets a morale from a variable: a change computed into a binding first and assigned after
    /// (`let knocked = …; player.morale = knocked`), and a helper that writes through `&mut u8`.
    fn morale_change_in(statement: &str) -> Option<String> {
        if statement.contains("apply_morale_change(") {
            return None;
        }
        let assignment = [".morale += ", ".morale -= ", ".morale = "]
            .into_iter()
            .find_map(|operator| statement.find(operator).map(|at| (at, operator)))?;
        let (at, operator) = assignment;
        let target_start = statement[..at]
            .rfind(|c: char| c.is_whitespace() || "{}(".contains(c))
            .map_or(0, |found| found + 1);
        let target = &statement[target_start..at];
        let value = &statement[at + operator.len()..];
        let changes = operator != ".morale = " || value.contains(&format!("{target}.morale"));
        changes.then(|| statement[target_start..].to_string())
    }

    fn morale_changes_under(
        dir: &std::path::Path,
        root: &std::path::Path,
        label: &str,
        found: &mut Vec<(String, String)>,
    ) {
        let mut entries: Vec<_> = std::fs::read_dir(dir)
            .expect("the source directory can be read")
            .map(|entry| entry.expect("a directory entry").path())
            .collect();
        entries.sort();
        for path in entries {
            if path.is_dir() {
                morale_changes_under(&path, root, label, found);
                continue;
            }
            let relative = path
                .strip_prefix(root)
                .expect("under the source root")
                .to_string_lossy()
                .replace('\\', "/");
            let file = format!("{label}{relative}");
            if path.extension().is_none_or(|ext| ext != "rs") || file == "morale.rs" {
                continue;
            }
            let source = std::fs::read_to_string(&path).expect("a source file can be read");
            for statement in statements(&source) {
                if let Some(change) = morale_change_in(&statement) {
                    found.push((file.clone(), change));
                }
            }
        }
    }

    /// Given a knock long enough that rustfmt lays it over two lines
    /// When the statements of that source are scanned
    /// Then it is found as one statement: the scan reads statements, not lines
    #[test]
    fn a_morale_change_rustfmt_wraps_over_two_lines_is_still_found() {
        let wrapped = "fn knock(game: &mut Game, i: usize) {\n    game.players[i].morale =\n        (i16::from(game.players[i].morale) - 3).clamp(10, 100) as u8;\n}\n";

        let found: Vec<String> = statements(wrapped)
            .iter()
            .filter_map(|statement| morale_change_in(statement))
            .collect();

        assert_eq!(
            found,
            vec![
                "game.players[i].morale = (i16::from(game.players[i].morale) - 3).clamp(10, 100) as u8"
            ]
        );
    }

    /// Given every source file in ofm_core outside this one, and in the app crate
    /// When each statement that changes a player's morale by hand, clamped or not, is listed
    /// Then the list is exactly the three floor-0 knocks: every other morale change goes through
    ///      apply_morale_change, so its floor is the one rule
    #[test]
    fn every_morale_change_with_a_floor_goes_through_apply_morale_change() {
        let core = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let app = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src");
        let mut found = Vec::new();
        morale_changes_under(&core, &core, "", &mut found);
        morale_changes_under(&app, &app, "app/", &mut found);

        let expected: Vec<(String, String)> = FLOOR_ZERO_CLAMPS
            .iter()
            .map(|(file, statement)| (file.to_string(), statement.to_string()))
            .collect();
        assert_eq!(found, expected);
    }
}
