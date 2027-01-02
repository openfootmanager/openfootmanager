//! The world's yearly work and the leagues that end after a rollover, through a season end and the
//! days that follow it.

use super::league_awards::{advance_in_may, play_out, spring};
use super::*;
use domain::date::Moment;

fn brazil(game: &Game) -> &League {
    game.competition_by_id("bra-1").unwrap()
}

fn noon(year: i32, month: u32, day: u32) -> Moment {
    Day::from_ymd(year, month, day).unwrap().noon()
}

/// Given a manager in England when the season ends on 20 May 2026, who then takes a Brazilian club
/// When Brazil's season ends in August, and the days of the next May are played
/// Then a player grows on 20 May 2026 and on 20 May 2027, and not in August.
#[test]
fn a_move_to_another_calendar_gives_one_year_of_growth_a_year() {
    let mut game = spring();
    let mut youth = make_player("youth", "Junior", "bra-b", Position::Midfielder);
    youth.date_of_birth = "2009-01-01".into();
    youth.potential = 95;
    let before = youth.attributes.clone();
    game.players.push(youth);
    let attributes = |game: &Game| {
        let youth = game.players.iter().find(|p| p.id == "youth").unwrap();
        youth.attributes.clone()
    };
    advance_in_may(&mut game, 2026);
    let grown = attributes(&game);
    assert_ne!(grown, before);
    game.manager.hire("bra-a".into());

    game.clock.current_date = noon(2026, 8, 16);
    play_out(&mut game, "bra-1");
    advance_to_next_season(&mut game).unwrap();

    assert_eq!(attributes(&game), grown);
    assert_eq!(game.last_season_rollover_on.as_deref(), Some("2026-05-20"));

    // A Brazilian season of 38 rounds is still going on in May.
    let league = game.competitions.iter_mut().find(|l| l.id == "bra-1");
    for fixture in &mut league.unwrap().fixtures {
        fixture.date = "2027-08-15".into();
    }
    game.clock.current_date = noon(2027, 5, 19);
    ofm_core::turn::process_day(&mut game);
    assert_eq!(game.last_season_rollover_on.as_deref(), Some("2026-05-20"));
    ofm_core::turn::process_day(&mut game);
    assert_eq!(game.last_season_rollover_on.as_deref(), Some("2027-05-20"));
}

/// Given Brazil's last match played on 15 August, three months after England's season end
/// When that day ends after a match the manager played live, or as a day that was simulated
/// Then Brazil has the same next season either way.
#[test]
fn a_live_match_day_closes_a_league_as_a_simulated_day_does() {
    let mut simulated = spring();
    advance_in_may(&mut simulated, 2026);
    simulated.clock.current_date = noon(2026, 8, 15);
    play_out(&mut simulated, "bra-1");
    let mut live = simulated.clone();

    ofm_core::turn::process_day(&mut simulated);
    ofm_core::turn::finish_live_match_day(&mut live);

    assert_eq!(brazil(&simulated).season, 2027);
    let dates = |game: &Game| -> Vec<String> {
        let fixtures = &brazil(game).fixtures;
        fixtures
            .iter()
            .map(|fixture| fixture.date.clone())
            .collect()
    };
    assert_eq!(brazil(&live).season, 2027);
    assert_eq!(dates(&live), dates(&simulated));
}
