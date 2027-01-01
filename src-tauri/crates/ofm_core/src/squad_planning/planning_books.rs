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
    protect_matchday_squads: bool,
    academy_leavers: OnceCell<AcademyLeavers>,
    expiries: OnceCell<HashMap<String, [Vec<Day>; 4]>>,
    leave_recruits_from: Vec<String>,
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
            protect_matchday_squads: false,
            academy_leavers: OnceCell::new(),
            expiries: OnceCell::new(),
            leave_recruits_from: Vec::new(),
        }
    }

    pub(crate) fn for_emergency(game: &Game) -> Self {
        Self {
            protect_matchday_squads: true,
            ..Self::of(game)
        }
    }

    pub(crate) fn for_load(game: &Game) -> Self {
        let today = game.clock.today();
        let mut leave_recruits_from = vec![today.to_iso()];
        // The anniversary runs after the daily squad check, just before the
        // clock advances. Its first save is the next morning. A season end
        // leaves the clock on intake day and records that same date for both.
        if let Some(run) = game.last_season_rollover_on.as_deref()
            && Some(run) != crate::end_of_season::last_rollover_on(game)
            && today
                .checked_add_days(-1)
                .is_some_and(|day| day.to_iso() == run)
        {
            leave_recruits_from.push(run.to_string());
        }
        Self {
            leave_recruits_from,
            ..Self::for_emergency(game)
        }
    }

    // The yearly repair runs before intake. Repeating it on load must see the
    // same academy, without excluding opening contracts or today's renewals.
    pub(super) fn may_promote(&self, player: &Player) -> bool {
        if self.leave_recruits_from.is_empty() {
            return true;
        }
        !player.movement_history.iter().any(|entry| {
            entry.kind == domain::player::PlayerMovementKind::FreeAgentSigning
                && self.leave_recruits_from.contains(&entry.date)
                && entry.to_team_id == player.team_id
        })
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
            // Emergency signings can precede a live report. Ordinary planning
            // runs after the reports and cannot field the signing again today.
            let playing = if self.protect_matchday_squads {
                crate::training::teams_playing_on(game, &game.clock.today().to_iso())
            } else {
                Default::default()
            };
            let positions = (0..game.players.len())
                .filter(|&position| {
                    let player = &game.players[position];
                    has_outgrown_the_academy(player, ends_on)
                        && player
                            .team_id
                            .as_ref()
                            .is_some_and(|club| !playing.contains(club))
                })
                .collect();
            AcademyLeavers { ends_on, positions }
        })
    }

    /// For whoever has just moved the player at `position`.
    pub(super) fn find_again(&mut self, players: &[Player], position: usize) {
        self.clubs.find_again(players, position);
    }
}
