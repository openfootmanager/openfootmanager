//! Who is on each club's books, found once for a pass over many clubs.
//!
//! A club's decisions ask about its own players again and again: who is registered to it, whose
//! contracts it holds, who stays next season, what it pays. Asked of the world's list, each question
//! reads every player there is.

use std::collections::HashMap;

use domain::player::Player;

use crate::game::Game;

/// Where the players each club has a stake in stand in `game.players`, where those without a club
/// stand, and what each club pays its staff.
///
/// A club's list only says where to look. Whoever reads it asks the rule it needs of each player as
/// he is now, so a changed wage, contract or squad role cannot make it wrong. It is made for one
/// pass and dropped with it. Whoever moves a player in that pass finds him again
/// ([`Self::find_again`]).
pub(crate) struct ClubBooks {
    clubs: HashMap<String, Vec<usize>>,
    without_a_club: Vec<usize>,
    staff_wages: HashMap<String, i64>,
}

impl ClubBooks {
    pub(crate) fn of(game: &Game) -> Self {
        let mut clubs: HashMap<String, Vec<usize>> = HashMap::new();
        let mut without_a_club = Vec::new();
        for (position, player) in game.players.iter().enumerate() {
            if player.team_id.is_none() {
                without_a_club.push(position);
            }
            for club in clubs_with_a_stake_in(player) {
                match clubs.get_mut(club) {
                    Some(list) => list.push(position),
                    None => {
                        clubs.insert(club.to_string(), vec![position]);
                    }
                }
            }
        }
        Self {
            clubs,
            without_a_club,
            staff_wages: crate::finances::staff_wages_by_club(game),
        }
    }

    /// Where the players `team_id` has a stake in stand, in the order of `game.players`.
    pub(crate) fn club(&self, team_id: &str) -> &[usize] {
        self.clubs.get(team_id).map_or(&[][..], Vec::as_slice)
    }

    /// The players registered to `team_id`, each with where he stands, in the order of `players`. The
    /// club's list also holds those it has lent out, who are registered elsewhere.
    pub(crate) fn registered<'a>(
        &'a self,
        players: &'a [Player],
        team_id: &'a str,
    ) -> impl Iterator<Item = (usize, &'a Player)> {
        self.club(team_id)
            .iter()
            .map(|&position| (position, &players[position]))
            .filter(move |(_, player)| player.team_id.as_deref() == Some(team_id))
    }

    /// Where the players registered to no club stand, in the order of `game.players`.
    pub(crate) fn without_a_club(&self) -> &[usize] {
        &self.without_a_club
    }

    /// Takes the player at `position` off every list and puts him on those of the clubs that have a
    /// stake in him now, for whoever has just moved him.
    pub(crate) fn find_again(&mut self, players: &[Player], position: usize) {
        for list in self
            .clubs
            .values_mut()
            .chain(std::iter::once(&mut self.without_a_club))
        {
            if let Ok(place) = list.binary_search(&position) {
                list.remove(place);
            }
        }
        let player = &players[position];
        if player.team_id.is_none() {
            insert_in_order(&mut self.without_a_club, position);
        }
        for club in clubs_with_a_stake_in(player) {
            insert_in_order(self.clubs.entry(club.to_string()).or_default(), position);
        }
    }

    pub(crate) fn staff_wages(&self, team_id: &str) -> i64 {
        self.staff_wages.get(team_id).copied().unwrap_or(0)
    }

    /// In a debug build, panics unless `team_id`'s list, and that of the players without a club, are
    /// the ones the world gives now. A pass over many clubs asks it of each before the club decides,
    /// so a move nobody followed fails the tests that exercise it. A release build checks nothing.
    pub(crate) fn debug_assert_current(&self, players: &[Player], team_id: &str) {
        debug_assert_eq!(
            self.club(team_id),
            positions_where(players, |player| {
                clubs_with_a_stake_in(player).any(|club| club == team_id)
            }),
            "the books kept for {team_id} are stale: a player changed club and was not found again"
        );
        debug_assert_eq!(
            self.without_a_club,
            positions_where(players, |player| player.team_id.is_none()),
            "the list of players without a club is stale: one signed or was released"
        );
    }
}

fn positions_where(players: &[Player], is_listed: impl Fn(&Player) -> bool) -> Vec<usize> {
    (0..players.len())
        .filter(|&position| is_listed(&players[position]))
        .collect()
}

fn insert_in_order(list: &mut Vec<usize>, position: usize) {
    if let Err(place) = list.binary_search(&position) {
        list.insert(place, position);
    }
}

/// The clubs that have `player` registered, hold his contract or pay a share of his wage, each once:
/// the club he is registered to, and the lender and the borrower of his loan.
fn clubs_with_a_stake_in(player: &Player) -> impl Iterator<Item = &str> {
    let registered = player.team_id.as_deref();
    let loan = player.active_loan.as_ref();
    let lender = loan
        .map(|loan| loan.parent_team_id.as_str())
        .filter(|&club| Some(club) != registered);
    let borrower = loan
        .map(|loan| loan.loan_team_id.as_str())
        .filter(|&club| Some(club) != registered && Some(club) != lender);
    [registered, lender, borrower].into_iter().flatten()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::squad_planning::test_fixtures::{free_agent, lend, player, world};
    use domain::date::Day;
    use domain::player::Position;

    /// "ai" and the user's club, and at the head of the list a player lent each way with a free agent
    /// between them.
    fn world_with_loans() -> Game {
        let mut game = world();
        let ends_on = Day::from_ymd(2027, 6, 30).unwrap();
        for (id, lender, borrower) in [("lent", "ai", "user"), ("borrowed", "user", "ai")] {
            let mut away = player(id, lender, Position::Midfielder, 60, 26, 1_000);
            lend(&mut away, borrower, ends_on);
            game.players.insert(0, away);
        }
        game.players
            .insert(1, free_agent("free", Position::Forward, 60));
        game
    }

    fn ids<'a>(game: &'a Game, positions: &[usize]) -> Vec<&'a str> {
        positions
            .iter()
            .map(|&position| game.players[position].id.as_str())
            .collect()
    }

    /// Given a club with its own squad, a player lent out and one borrowed
    /// When the books are opened
    /// Then its list holds them all, each once, in the order the world lists them, and nobody else
    #[test]
    fn a_clubs_books_hold_everyone_it_has_a_stake_in() {
        let game = world_with_loans();

        let books = ClubBooks::of(&game);

        let on_the_books = ids(&game, books.club("ai"));
        let expected: Vec<&str> = game
            .players
            .iter()
            .map(|player| player.id.as_str())
            .filter(|id| id.starts_with("ai_") || ["lent", "borrowed"].contains(id))
            .collect();
        assert_eq!(on_the_books, expected);
        assert_eq!(on_the_books[..2], ["borrowed", "lent"]);
        assert!(books.club("nobody").is_empty());
    }

    /// Given the books of a world, and a player of "ai" from the middle of the list
    /// When he is released, signs for the user's club and is lent back to "ai", found again each time
    /// Then every list is the one that opening the books afresh gives
    #[test]
    fn a_player_found_again_stands_where_fresh_books_put_him() {
        let mut game = world_with_loans();
        let mut books = ClubBooks::of(&game);
        let moved = books.club("ai")[9];
        let steps: [fn(&mut Player); 3] = [
            |player| player.team_id = None,
            |player| player.team_id = Some("user".to_string()),
            |player| lend(player, "ai", Day::from_ymd(2027, 6, 30).unwrap()),
        ];
        for (step, change) in steps.into_iter().enumerate() {
            change(&mut game.players[moved]);

            books.find_again(&game.players, moved);

            let fresh = ClubBooks::of(&game);
            for club in ["ai", "user"] {
                assert_eq!(
                    books.club(club),
                    fresh.club(club),
                    "{club} after step {step}"
                );
            }
            assert_eq!(
                books.without_a_club(),
                fresh.without_a_club(),
                "step {step}"
            );
        }
    }

    /// Given a player on loan who is registered to neither side of it
    /// When the clubs with a stake in him are read
    /// Then they are the club he is registered to, the lender and the borrower
    #[test]
    fn both_sides_of_a_loan_have_a_stake_in_a_player_registered_elsewhere() {
        let mut away = player("away", "lender", Position::Midfielder, 60, 26, 1_000);
        lend(&mut away, "borrower", Day::from_ymd(2027, 6, 30).unwrap());
        away.team_id = Some("elsewhere".to_string());

        let clubs: Vec<&str> = clubs_with_a_stake_in(&away).collect();

        assert_eq!(clubs, ["elsewhere", "lender", "borrower"]);
    }

    /// Given the books of a world, when a player changes club and nobody finds him again, then a
    /// debug build refuses the list of the club he left.
    #[cfg(debug_assertions)]
    #[test]
    #[should_panic(expected = "the books kept for ai are stale")]
    fn stale_books_are_refused() {
        let mut game = world();
        let books = ClubBooks::of(&game);
        let moved = books.club("ai")[0];
        game.players[moved].team_id = Some("user".to_string());

        books.debug_assert_current(&game.players, "ai");
    }
}
