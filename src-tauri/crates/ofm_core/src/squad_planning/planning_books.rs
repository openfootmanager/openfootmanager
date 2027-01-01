//! What one pass of squad planning looks up for club after club.

use std::cell::OnceCell;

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
    leave_recruits_from: Option<String>,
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
            leave_recruits_from: None,
        }
    }

    pub(crate) fn for_emergency(game: &Game) -> Self {
        Self {
            protect_matchday_squads: true,
            ..Self::of(game)
        }
    }

    pub(crate) fn for_load(game: &Game) -> Self {
        Self {
            leave_recruits_from: Some(game.clock.today().to_iso()),
            ..Self::for_emergency(game)
        }
    }

    // The yearly repair runs before intake. Repeating it on load must see the
    // same academy, without excluding opening contracts or today's renewals.
    pub(super) fn may_promote(&self, player: &Player) -> bool {
        let Some(day) = self.leave_recruits_from.as_deref() else {
            return true;
        };
        !player.movement_history.iter().any(|entry| {
            entry.kind == domain::player::PlayerMovementKind::FreeAgentSigning
                && entry.date == day
                && entry.to_team_id == player.team_id
        })
    }

    pub(crate) fn clubs(&self) -> &ClubBooks {
        &self.clubs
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
                    has_outgrown_the_academy(player, ends_on.into())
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
