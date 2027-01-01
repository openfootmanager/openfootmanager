//! What one pass of squad planning looks up for club after club.

use std::cell::OnceCell;
use std::collections::HashMap;

use domain::date::Day;
use domain::player::Player;

use crate::club_books::ClubBooks;
use crate::game::Game;
use crate::leaving_the_game::{academy_season_ends_on, has_outgrown_the_academy};

/// The clubs' books, and the youngsters other clubs are about to let go.
///
/// Made for one pass over the clubs, or for one club's emergency, and dropped with it.
pub(crate) struct PlanningBooks {
    clubs: ClubBooks,
    academy_leavers: OnceCell<AcademyLeavers>,
    expiries: OnceCell<HashMap<String, [Vec<Day>; 4]>>,
}

/// The youngsters who are too old for an academy on the day the world is next expected to turn a year
/// older.
///
/// Nothing a pass does moves that day or puts anyone into an academy, so nobody is ever missing here.
/// One who has signed or been promoted since is still listed: whoever reads this asks the rule again.
pub(super) struct AcademyLeavers {
    pub(super) ends_on: Day,
    pub(super) positions: Vec<usize>,
}

impl PlanningBooks {
    pub(crate) fn of(game: &Game) -> Self {
        Self {
            clubs: ClubBooks::of(game),
            academy_leavers: OnceCell::new(),
            expiries: OnceCell::new(),
        }
    }

    pub(crate) fn clubs(&self) -> &ClubBooks {
        &self.clubs
    }

    /// A player who left after an earlier review can now be at any club. Read the
    /// histories once, only when a minimum signing might already cover a departure.
    pub(crate) fn recent_expiries(
        &self,
        game: &Game,
        club: &str,
        group: &domain::player::Position,
    ) -> &[Day] {
        let expiries = self.expiries.get_or_init(|| {
            let since = game
                .clock
                .today()
                .add_days(-crate::contracts::RENEWAL_HORIZON_DAYS);
            let mut by_club = HashMap::<String, [Vec<Day>; 4]>::new();
            for player in &game.players {
                for entry in &player.movement_history {
                    if entry.release_reason == Some(domain::contract_ledger::ReleaseReason::Expired)
                        && let Some(parent) = &entry.from_team_id
                        && let Some(day) = crate::contracts::parse_contract_date(&entry.date)
                        && day >= since
                    {
                        let dates = by_club.entry(parent.clone()).or_default();
                        dates[crate::squad_floor::group_index(&player.position)].push(day);
                    }
                }
            }
            for dates in by_club.values_mut().flatten() {
                dates.sort_unstable();
            }
            by_club
        });
        expiries.get(club).map_or(&[], |dates| {
            dates[crate::squad_floor::group_index(group)].as_slice()
        })
    }

    /// Found when the first lower club asks: no other club may sign them.
    pub(super) fn academy_leavers(&self, game: &Game) -> &AcademyLeavers {
        self.academy_leavers.get_or_init(|| {
            let ends_on = academy_season_ends_on(game);
            let positions = (0..game.players.len())
                .filter(|&position| has_outgrown_the_academy(&game.players[position], ends_on))
                .collect();
            AcademyLeavers { ends_on, positions }
        })
    }

    /// For whoever has just moved the player at `position`.
    pub(super) fn find_again(&mut self, players: &[Player], position: usize) {
        self.clubs.find_again(players, position);
    }
}
