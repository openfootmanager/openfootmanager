//! Where each club stands in its own league table, for the league-position sponsorship bonus
//! (#1363).

use std::collections::HashMap;

use domain::league::League;

use crate::end_of_season::club_league_table;
use crate::game::Game;

/// The table a club's position is read from: the league table it contests, whichever league the
/// user follows. A legacy save has no `competitions`, and its one league is the `game.league`
/// mirror.
fn own_table<'a>(game: &'a Game, club_id: &str) -> Option<&'a League> {
    if game.competitions.is_empty() {
        return game.league.as_ref();
    }
    club_league_table(game, club_id)
}

/// Each club of `league` by its place in the table, first place is 1.
fn ranking(league: &League) -> HashMap<String, u32> {
    league
        .sorted_standings()
        .into_iter()
        .enumerate()
        .map(|(index, standing)| (standing.team_id, index as u32 + 1))
        .collect()
}

/// A club's place in its own league table, `None` when no league table lists it.
pub(super) fn league_position(game: &Game, club_id: &str) -> Option<u32> {
    own_table(game, club_id).and_then(|league| ranking(league).remove(club_id))
}

/// The tier of the division a club plays in (1 is the top flight), from the one ranking the game
/// has (`ladder_tiers`: each country's league tables by `priority`, which works in every save, not
/// only in worlds generated with a calendar identity). `None` when no table lists the club. A
/// legacy save's one table, which has no ladder, is the top flight.
pub(super) fn division_tier(
    game: &Game,
    ladder_tiers: &HashMap<&str, u32>,
    only_ladder_table: Option<&str>,
    club_id: &str,
) -> Option<u32> {
    // A legacy save's one table is every club's `own_table`, so membership is checked here as
    // `league_position` checks it through the ranking: a club the table does not list has no tier.
    let table =
        own_table(game, club_id).filter(|league| Game::club_takes_part_in(league, club_id))?;
    if game.competitions.is_empty() {
        return Some(1);
    }
    if let Some(tier) = ladder_tiers.get(table.id.as_str()) {
        return Some(tier + 1);
    }
    // A legacy save's one league table loads with no country, so it is on no country's ladder; as
    // the only table the game has, it is the top flight. Several tables with no country are
    // authored divisions that have no ladder to say which is which, and take the lowest rate.
    (only_ladder_table == Some(table.id.as_str())).then_some(1)
}

/// The id of the game's one league table, when it has exactly one.
pub(super) fn only_ladder_table(game: &Game) -> Option<&str> {
    let mut tables = game
        .competitions
        .iter()
        .filter(|competition| crate::world::ladder::is_ladder_table(competition));
    let first = tables.next()?;
    tables.next().is_none().then_some(first.id.as_str())
}

/// Every club's place in its own league table, each table ranked once. A club in no league table
/// has no entry.
pub(super) fn league_positions(game: &Game) -> HashMap<String, u32> {
    let mut rankings: HashMap<&str, HashMap<String, u32>> = HashMap::new();
    let mut positions = HashMap::new();
    for team in &game.teams {
        let Some(table) = own_table(game, &team.id) else {
            continue;
        };
        let ranked = rankings
            .entry(table.id.as_str())
            .or_insert_with(|| ranking(table));
        if let Some(position) = ranked.get(&team.id) {
            positions.insert(team.id.clone(), *position);
        }
    }
    positions
}

#[cfg(test)]
mod tests {
    use crate::clock::GameClock;
    use crate::game::Game;
    use chrono::{TimeZone, Utc};
    use domain::finance::CashKind;
    use domain::league::League;
    use domain::manager::Manager;
    use domain::team::{Sponsorship, SponsorshipBonusCriterion, Team};

    const BASE: i64 = 10_000;
    const BONUS: i64 = 7_000;

    fn club(id: &str) -> Team {
        let mut team = Team::new(
            id.to_string(),
            id.to_string(),
            id[..3].to_string(),
            "England".to_string(),
            "Testville".to_string(),
            "Ground".to_string(),
            22_000,
        );
        team.finance = 1_000_000;
        team.sponsorship = Some(Sponsorship {
            sponsor_name: "Acme".to_string(),
            base_value: BASE,
            remaining_weeks: 10,
            bonus_criteria: vec![SponsorshipBonusCriterion::LeaguePosition {
                max_position: 1,
                bonus_amount: BONUS,
            }],
        });
        team
    }

    fn table(id: &str, ranked: [(&str, u32); 2]) -> League {
        let ids: Vec<String> = ranked.iter().map(|(club, _)| club.to_string()).collect();
        let mut league = League::new(id.to_string(), id.to_string(), 2026, &ids);
        for (club, points) in ranked {
            if let Some(entry) = league
                .standings
                .iter_mut()
                .find(|entry| entry.team_id == club)
            {
                entry.points = points;
            }
        }
        league
    }

    /// Monday 16 February 2026; the user manages "alpha", in league A. League B is another
    /// country's, run by the same game.
    fn two_league_game() -> Game {
        let clock = GameClock::new(Utc.with_ymd_and_hms(2026, 2, 16, 12, 0, 0).unwrap());
        let mut manager = Manager::new(
            "mgr".to_string(),
            "Alex".to_string(),
            "Boss".to_string(),
            "1980-01-01".to_string(),
            "England".to_string(),
        );
        manager.hire("alpha".to_string());
        let mut game = Game::new(
            clock,
            manager,
            vec![club("alpha"), club("bravo"), club("charlie"), club("delta")],
            vec![],
            vec![],
            vec![],
        );
        let league_a = table("league-a", [("alpha", 30), ("bravo", 10)]);
        let league_b = table("league-b", [("charlie", 25), ("delta", 5)]);
        game.league = Some(league_a.clone());
        game.competitions = vec![league_a, league_b];
        game
    }

    /// Given two leagues of two clubs each
    /// When every club's position is read at once
    /// Then each is the position the club's own lookup gives, so a batched reader sees the same
    ///      tables as a single one
    #[test]
    fn every_clubs_position_read_at_once_matches_its_own_lookup() {
        let game = two_league_game();

        let positions = super::league_positions(&game);

        for club in ["alpha", "bravo", "charlie", "delta"] {
            assert_eq!(
                positions.get(club).copied(),
                super::league_position(&game, club),
                "{club}"
            );
        }
        assert_eq!(positions.len(), 4);
    }

    fn sponsorship_paid(game: &Game, club_id: &str) -> i64 {
        game.cash_journal
            .iter()
            .filter(|post| post.club_id == club_id && post.kind == CashKind::Sponsorship)
            .map(|post| post.amount)
            .sum()
    }

    /// Given a world of two leagues, the user following league A, and "charlie" top of league B
    /// When the week's finances are processed
    /// Then "charlie" is paid the position bonus as "alpha" is: a club is judged on its own table.
    #[test]
    fn a_club_topping_the_league_the_user_does_not_follow_gets_the_bonus() {
        let mut game = two_league_game();

        crate::finances::process_weekly_finances(&mut game);

        assert_eq!(sponsorship_paid(&game, "charlie"), BASE + BONUS);
        assert_eq!(sponsorship_paid(&game, "alpha"), BASE + BONUS);
    }

    /// Given the same world
    /// When the week's finances are processed
    /// Then the clubs below the top of either league are paid the base only.
    #[test]
    fn a_club_below_the_top_of_its_own_league_gets_the_base_only() {
        let mut game = two_league_game();

        crate::finances::process_weekly_finances(&mut game);

        assert_eq!(sponsorship_paid(&game, "bravo"), BASE);
        assert_eq!(sponsorship_paid(&game, "delta"), BASE);
    }

    /// Given a legacy save with no competitions, whose only league is the `game.league` mirror
    /// When the week's finances are processed
    /// Then the mirror's leader is still paid the bonus.
    #[test]
    fn a_legacy_save_with_only_the_mirror_still_pays_its_leader() {
        let mut game = two_league_game();
        game.competitions.clear();

        crate::finances::process_weekly_finances(&mut game);

        assert_eq!(sponsorship_paid(&game, "alpha"), BASE + BONUS);
        assert_eq!(sponsorship_paid(&game, "bravo"), BASE);
    }

    /// Given the same world, "charlie" top of league B and "delta" below him, with the user in A
    /// When the Finances screen's snapshot is taken for each
    /// Then "charlie" projects the position bonus and "delta" the base only: the screen reads the
    ///      club's own table as the week's payment does.
    #[test]
    fn the_snapshot_projects_the_bonus_of_a_club_in_the_league_the_user_does_not_follow() {
        let game = two_league_game();

        let charlie = crate::finances::team_finance_snapshot(&game, "charlie").expect("a snapshot");
        let delta = crate::finances::team_finance_snapshot(&game, "delta").expect("a snapshot");

        assert_eq!(charlie.weekly_sponsor_income, BASE + BONUS);
        assert_eq!(delta.weekly_sponsor_income, BASE);
    }

    /// Given two otherwise identical clubs in debt and with no sponsor, first and second of the
    ///      league the user does not follow
    /// When each is shown a sponsor pitch
    /// Then the leader's offer is higher by the difference between the first and the second
    ///      place's league-position component (18,000 - 12,000).
    #[test]
    fn the_sponsor_pitch_reads_the_position_of_a_club_in_the_league_the_user_does_not_follow() {
        let mut game = two_league_game();
        for team in game
            .teams
            .iter_mut()
            .filter(|team| team.id == "charlie" || team.id == "delta")
        {
            team.finance = -10_000;
            team.sponsorship = None;
        }

        let charlie = crate::finances::preview_sponsor_pitch(&game, "charlie").expect("a pitch");
        let delta = crate::finances::preview_sponsor_pitch(&game, "delta").expect("a pitch");

        assert_eq!(charlie.weekly_amount - delta.weekly_amount, 6_000);
    }
}
