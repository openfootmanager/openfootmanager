use ofm_core::game::Game;

/// Whether the user had a club before the game moved on, kept to tell afterwards whether the board
/// sacked him on the way.
///
/// His career history doesn't tell a sacking from a spell he ended himself. What does is when he lost
/// the club: while days pass only the board takes it from him, and he leaves of his own accord
/// between them. A manager already out of work has no club to lose, so he is never told of the same
/// sacking twice (#1208).
#[derive(Debug, Clone, Copy)]
pub(crate) struct JobAtStart {
    had_club: bool,
}

impl JobAtStart {
    pub(crate) fn of(game: &Game) -> Self {
        Self {
            had_club: game.manager.team_id.is_some(),
        }
    }

    /// Whether `game`, moved on since, has him sacked.
    pub(crate) fn was_lost(self, game: &Game) -> bool {
        self.had_club && game.manager.team_id.is_none()
    }
}

#[cfg(test)]
mod tests {
    use super::JobAtStart;
    use domain::date::Day;
    use domain::manager::Manager;
    use ofm_core::clock::GameClock;
    use ofm_core::game::Game;

    fn game_with_a_manager_at(club: Option<&str>) -> Game {
        let mut manager = Manager::new(
            "mgr".to_string(),
            "Test".to_string(),
            "Manager".to_string(),
            "1980-01-01".to_string(),
            "England".to_string(),
        );
        if let Some(club) = club {
            manager.hire(club.to_string());
        }
        let clock = GameClock::new(Day::from_ymd(2036, 5, 1).unwrap().noon());
        Game::new(clock, manager, vec![], vec![], vec![], vec![])
    }

    /// Given a manager with a club
    /// When the game moves on and the board sacks him
    /// Then he lost his job
    #[test]
    fn a_manager_sacked_on_the_way_lost_his_job() {
        let mut game = game_with_a_manager_at(Some("ours"));
        let job = JobAtStart::of(&game);

        game.manager.fire("2036-05-01");

        assert!(job.was_lost(&game));
    }

    /// Given a manager with a club
    /// When he leaves it for another
    /// Then he did not lose his job
    #[test]
    fn a_manager_who_moved_to_another_club_did_not_lose_his_job() {
        let mut game = game_with_a_manager_at(Some("ours"));
        let job = JobAtStart::of(&game);

        game.manager.fire("2036-05-01");
        game.manager.hire("theirs".to_string());

        assert!(!job.was_lost(&game));
    }

    /// Given a manager who has left his club already, or never had one
    /// When the game moves on
    /// Then he did not lose a job
    #[test]
    fn a_manager_out_of_work_has_no_job_to_lose() {
        let game = game_with_a_manager_at(None);

        assert!(!JobAtStart::of(&game).was_lost(&game));
    }
}
