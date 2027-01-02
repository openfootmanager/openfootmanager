//! What one pass of squad planning looks up for club after club.

use std::cell::OnceCell;

use domain::date::Day;
use domain::player::Player;

use crate::ai_tactics::last_review_by;
use crate::club_books::ClubBooks;
use crate::contracts::keeping::last_day_before_the_next_review;
use crate::game::Game;
use crate::leaving_the_game::{academy_season_ends_on, has_outgrown_the_academy};

/// The clubs' books, and the youngsters other clubs are about to let go.
///
/// Made for one pass over the clubs, or for one club's emergency, and dropped with it.
pub(crate) struct PlanningBooks {
    clubs: ClubBooks,
    protect_matchday_squads: bool,
    academy_leavers: OnceCell<AcademyLeavers>,
    leave_recruits_from: Vec<String>,
    /// The last day whose weekly contract reviews are over, where clubs plan on another day than
    /// their own.
    reviews_ran_by: Option<Day>,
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
            leave_recruits_from: Vec::new(),
            reviews_ran_by: None,
        }
    }

    /// For clubs that plan together, whatever their review days.
    pub(super) fn between_reviews(game: &Game, reviews_ran_by: Day) -> Self {
        Self {
            reviews_ran_by: Some(reviews_ran_by),
            ..Self::of(game)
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

    /// The last day a contract with `team_id` can end that has had its last review. A club that plans
    /// on its own day has just held it.
    pub(super) fn reviewed_until(&self, game: &Game, team_id: &str) -> Day {
        let last_review = match self.reviews_ran_by {
            Some(day) => last_review_by(team_id, day),
            None => game.clock.today(),
        };
        last_day_before_the_next_review(last_review)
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
