//! Who manages each club on the day a new season's world is built.

use crate::game::Game;
use std::collections::{HashMap, HashSet};

/// Puts a manager at every club: the one a world file says is there, or a new one.
///
/// A file can write that link on the club, on the manager or on both. By the end both say the same,
/// so nobody is at two clubs and no club names someone who isn't in the world.
pub(crate) fn seat_managers(game: &mut Game) {
    settle_who_is_in_post(game);
    crate::ai_hiring::fill_vacant_clubs(game);
}

fn settle_who_is_in_post(game: &mut Game) {
    let today = game.clock.today().to_iso();
    let users_id = game.manager.id.clone();
    let seats = manager_of_each_club(game);
    let club_of: HashMap<&str, &str> = seats
        .iter()
        .map(|(club, manager)| (manager.as_str(), club.as_str()))
        .collect();

    for team in &mut game.teams {
        team.manager_id = seats.get(&team.id).cloned();
    }
    for manager in game
        .managers
        .iter_mut()
        .filter(|manager| manager.id != users_id)
    {
        let club = club_of.get(manager.id.as_str()).copied();
        if manager.team_id.as_deref() == club {
            continue;
        }
        match club {
            Some(club) => {
                if manager.current_stint(club).is_none() {
                    // Ends the spell his record still has open at the club that went to someone else.
                    manager.fire(&today);
                }
                manager.hire(club.to_string());
            }
            None => manager.fire(&today),
        }
    }
}

/// The manager of each club, by club, as far as the world says.
///
/// The user is at the club their own record names, and no other. Next, a club has the manager it
/// names, unless he says he is at another one. Then a manager has the club he names. Last, a club has
/// the one it names after all, when his own club went to someone else.
fn manager_of_each_club(game: &Game) -> HashMap<String, String> {
    let clubs: HashSet<&str> = game.teams.iter().map(|team| team.id.as_str()).collect();
    let users_id = game.manager.id.as_str();
    let users_club = game
        .manager
        .team_id
        .as_deref()
        .filter(|club| clubs.contains(club));
    let others: Vec<(&str, Option<&str>)> = game
        .managers
        .iter()
        .filter(|manager| manager.id != users_id)
        .map(|manager| {
            let club = manager.team_id.as_deref();
            (
                manager.id.as_str(),
                club.filter(|club| clubs.contains(club)),
            )
        })
        .collect();
    let own_club: HashMap<&str, Option<&str>> = others.iter().copied().collect();
    let named_by_clubs: Vec<(&str, &str)> = game
        .teams
        .iter()
        .filter_map(|team| Some((team.id.as_str(), team.manager_id.as_deref()?)))
        .filter(|(_, manager)| own_club.contains_key(manager))
        .collect();

    let users = users_club.map(|club| (club, users_id));
    let unopposed = named_by_clubs
        .iter()
        .copied()
        .filter(|(club, manager)| own_club[manager].is_none_or(|own| own == *club));
    let named_by_managers = others
        .iter()
        .filter_map(|(manager, club)| Some(((*club)?, *manager)));

    let mut seats: HashMap<String, String> = HashMap::new();
    let mut seated: HashSet<&str> = HashSet::new();
    for (club, manager) in users
        .into_iter()
        .chain(unopposed)
        .chain(named_by_managers)
        .chain(named_by_clubs.iter().copied())
    {
        if !seats.contains_key(club) && seated.insert(manager) {
            seats.insert(club.to_string(), manager.to_string());
        }
    }
    seats
}

#[cfg(test)]
mod tests {
    use super::seat_managers;
    use crate::clock::GameClock;
    use crate::game::Game;
    use crate::world::start_date_for_year;
    use crate::world::test_fixtures::{nation_team, unemployed_manager};
    use domain::manager::{Manager, ManagerCareerEntry};

    /// Two clubs, `alpha` and `beta`, neither naming a manager, and these managers in the world.
    fn two_clubs_and(managers: Vec<Manager>) -> Game {
        let clock = GameClock::new(start_date_for_year(2032).expect("a valid year").into());
        let teams = vec![
            nation_team("alpha", "ENG", 500),
            nation_team("beta", "ENG", 400),
        ];
        let mut game = Game::new(clock, unemployed_manager(), teams, vec![], vec![], vec![]);
        game.managers.extend(managers);
        game
    }

    fn manager_at(id: &str, club: Option<&str>) -> Manager {
        let mut manager = unemployed_manager();
        manager.id = id.to_string();
        manager.team_id = club.map(str::to_string);
        manager
    }

    /// The manager of `alpha` and of `beta`, once every club and its manager are seen to name each
    /// other.
    fn in_post(game: &Game) -> [&str; 2] {
        for manager in &game.managers {
            if let Some(club) = manager.team_id.as_deref() {
                let team = game.teams.iter().find(|team| team.id == club);
                assert_eq!(
                    team.and_then(|team| team.manager_id.as_deref()),
                    Some(manager.id.as_str()),
                    "{} says he is at {club}",
                    manager.id
                );
            }
        }
        [0, 1].map(|index| {
            let team = &game.teams[index];
            let id = team.manager_id.as_deref().expect("a manager");
            let manager = game.managers.iter().find(|manager| manager.id == id);
            assert_eq!(
                manager.and_then(|manager| manager.team_id.as_deref()),
                Some(team.id.as_str()),
                "{} names {id}",
                team.id
            );
            id
        })
    }

    /// Given a world file whose only trace of a club's management is a manager who left it in 2030
    /// When managers are seated
    /// Then the club has a new manager, and the old one stays out of work
    #[test]
    fn a_club_a_manager_has_left_gets_a_new_one() {
        let mut former = manager_at("former", None);
        let mut spell =
            ManagerCareerEntry::open("alpha".into(), "alpha".into(), "2027-07-01".into());
        spell.end_date = Some("2030-06-30".into());
        former.career_history.push(spell);
        let mut game = two_clubs_and(vec![former]);

        seat_managers(&mut game);

        assert_eq!(in_post(&game), ["mgr_alpha", "mgr_beta"]);
    }

    /// Given two clubs that both name one manager, whose own record names no club
    /// When managers are seated
    /// Then he has the first, and the second has a new manager
    #[test]
    fn a_manager_two_clubs_name_is_at_one_of_them() {
        let mut game = two_clubs_and(vec![manager_at("shared", None)]);
        for team in &mut game.teams {
            team.manager_id = Some("shared".to_string());
        }

        seat_managers(&mut game);

        assert_eq!(in_post(&game), ["shared", "mgr_beta"]);
    }

    /// Given a club that names someone who isn't in the world, and a manager who says he is there
    /// When managers are seated
    /// Then the club has that manager
    #[test]
    fn a_club_that_names_nobody_real_has_the_manager_who_names_it() {
        let mut game = two_clubs_and(vec![manager_at("authored", Some("alpha"))]);
        game.teams[0].manager_id = Some("nobody".to_string());

        seat_managers(&mut game);

        assert_eq!(in_post(&game), ["authored", "mgr_beta"]);
    }

    /// Given a club that names someone who isn't in the world, and no manager who says he is there
    /// When managers are seated
    /// Then the club has a new manager
    #[test]
    fn a_club_that_names_nobody_real_gets_a_new_manager() {
        let mut game = two_clubs_and(vec![]);
        game.teams[0].manager_id = Some("nobody".to_string());

        seat_managers(&mut game);

        assert_eq!(in_post(&game), ["mgr_alpha", "mgr_beta"]);
    }

    /// Given two managers who both say they are at one club, which names the second
    /// When managers are seated
    /// Then the second has it, and the first is out of work
    #[test]
    fn two_managers_who_name_one_club_do_not_share_it() {
        let mut game = two_clubs_and(vec![
            manager_at("first", Some("alpha")),
            manager_at("second", Some("alpha")),
        ]);
        game.teams[0].manager_id = Some("second".to_string());

        seat_managers(&mut game);

        assert_eq!(in_post(&game), ["second", "mgr_beta"]);
    }

    /// Given a club that names a manager whose own club, where his record has him now, names another
    /// When managers are seated
    /// Then he is at the club that names him, and his spell at the other one has ended
    #[test]
    fn a_manager_who_loses_his_club_to_another_has_no_open_spell_there() {
        let mut displaced = manager_at("displaced", Some("alpha"));
        displaced.career_history.push(ManagerCareerEntry::open(
            "alpha".to_string(),
            "alpha".to_string(),
            "2030-07-01".to_string(),
        ));
        let mut game = two_clubs_and(vec![manager_at("first", Some("alpha")), displaced]);
        game.teams[0].manager_id = Some("first".to_string());
        game.teams[1].manager_id = Some("displaced".to_string());

        seat_managers(&mut game);

        assert_eq!(in_post(&game), ["first", "displaced"]);
        let displaced = game.managers.iter().find(|m| m.id == "displaced").unwrap();
        let today = game.clock.today().to_iso();
        assert_eq!(
            displaced.career_history[0].end_date.as_deref(),
            Some(today.as_str())
        );
        assert!(displaced.current_stint("alpha").is_none());
    }

    /// Given a club that names a manager who says he is at the other club
    /// When managers are seated
    /// Then he is where he says, and the club that named him has a new manager
    #[test]
    fn a_manager_is_at_the_club_he_names_himself() {
        let mut game = two_clubs_and(vec![manager_at("authored", Some("beta"))]);
        game.teams[0].manager_id = Some("authored".to_string());

        seat_managers(&mut game);

        assert_eq!(in_post(&game), ["mgr_alpha", "authored"]);
    }
}
