//! A club never runs out of players.
//!
//! The floor is what a club needs to keep itself sound: at least
//! [`MIN_SENIOR_PLAYERS`] senior players registered, injured or not, and
//! within them [`MIN_PLAYERS_PER_GROUP`] of each position group — an eleven and
//! a keeper to spare. It is one rule with one home: the generator builds clubs
//! above it, every path that can take a player away from a club answers to it,
//! and an AI club's ordinary squad planning keeps it clear of it.
//!
//! When a club is short anyway, it is filled only from players who exist: its
//! own academy and the free-agent market, and for a lower club the youngsters
//! others are about to let go. The game never creates a player, or money, for a
//! club. When no source has anyone, the gap is reported, not papered over.

use crate::game::Game;
use crate::squad_planning::{BroughtIn, PlanningBooks, bring_in_one, has_someone_to_bring_in};
use domain::date::Day;
use domain::message::{InboxMessage, MessageCategory, MessagePriority};
use domain::player::{Player, Position, SquadRole};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Players a club must keep registered in each position group, in
/// `[GK, DEF, MID, FWD]` order: an eleven and a second keeper, because a club
/// whose only keeper is injured still has to put one in goal.
pub const MIN_PLAYERS_PER_GROUP: [(Position, usize); 4] = [
    (Position::Goalkeeper, 2),
    (Position::Defender, 4),
    (Position::Midfielder, 4),
    (Position::Forward, 2),
];

/// Senior players a club must keep registered in all. The maintainer's rule: a
/// club cannot keep itself sound with fewer than fifteen — an eleven, a keeper
/// to spare and enough cover for a normal run of injuries and suspensions.
pub const MIN_SENIOR_PLAYERS: usize = 15;

/// The floor for one position group, or 0 for a group with none.
pub(crate) fn group_floor(group: &Position) -> usize {
    MIN_PLAYERS_PER_GROUP
        .iter()
        .find(|(position, _)| position == group)
        .map(|(_, floor)| *floor)
        .unwrap_or(0)
}

/// Where a position's group sits in [`MIN_PLAYERS_PER_GROUP`]: 0 GK, 1 DEF,
/// 2 MID, 3 FWD. The one place that order is written down.
pub(crate) fn group_index(position: &Position) -> usize {
    let group = position.to_group_position();
    MIN_PLAYERS_PER_GROUP
        .iter()
        .position(|(floor_group, _)| *floor_group == group)
        .expect("every position belongs to one of the four groups")
}

/// One way a club can fall short of the floor.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Shortage {
    /// Fewer than the minimum in this position group.
    Group(Position),
    /// Fewer than [`MIN_SENIOR_PLAYERS`] in all, beyond what the groups need.
    Seniors,
}

/// Whether this player counts toward `team_id`'s floor: a senior player
/// registered to it. Injured players count, since they are still the club's to
/// field in a crisis. Players out on loan count for their borrower, where they
/// are registered. Academy players do not: they are what a short club promotes.
fn holds_up_the_floor(player: &Player, team_id: &str) -> bool {
    player.team_id.as_deref() == Some(team_id) && player.squad_role == SquadRole::Senior
}

/// Senior players registered to `team_id`, per group, in
/// [`MIN_PLAYERS_PER_GROUP`] order.
pub(crate) fn senior_counts(game: &Game, team_id: &str) -> [usize; 4] {
    let mut seniors = [0; 4];
    for player in &game.players {
        if holds_up_the_floor(player, team_id) {
            seniors[group_index(&player.position)] += 1;
        }
    }
    seniors
}

/// The coming 30 June: the day contracts end, and the last day of the season a decision is taken
/// in. This year's until it has passed (30 June itself is still this year's), then next year's.
fn coming_season_end(today: Day) -> Day {
    let this_year = Day::from_ymd(today.year(), 6, 30);
    let year = match this_year {
        Some(end) if today <= end => today.year(),
        _ => today.year() + 1,
    };
    // A year no calendar has leaves every contract past it: nobody is counted as leaving.
    Day::from_ymd(year, 6, 30).unwrap_or(Day::MIN)
}

/// Whether `player` is still at his club once `season_end` has passed: a loan ends with its
/// date, a contract with its end, both read as dates (saves keep them unpadded as well as padded,
/// which compare differently as text). A contract with no end on record, or one that cannot be
/// read, is an unknown, never an expiry (the ledger's rule), so he stays.
pub(crate) fn stays_past(player: &Player, season_end: Day) -> bool {
    let end = match &player.active_loan {
        Some(loan) => Some(loan.end_date.as_str()),
        None => player.contract_end(),
    };
    end.and_then(crate::contracts::parse_contract_date)
        .is_none_or(|end| end > season_end)
}

/// [`senior_counts`] of the seniors who will still be there after the coming 30 June: the club's
/// squad next season as it stands, which is what a decision about a contract is about. Counting
/// the squad registered today lets a club that is refused each of four expiring keepers see the
/// other three still on its books, and lose all four on the same day.
///
/// `left_out` is a player the caller counts itself, whoever he is and wherever he stands: the one a
/// decision is about.
pub(crate) fn senior_counts_staying(
    game: &Game,
    team_id: &str,
    left_out: Option<&str>,
) -> [usize; 4] {
    let season_end = coming_season_end(game.clock.today());
    let mut seniors = [0; 4];
    for player in &game.players {
        if Some(player.id.as_str()) == left_out {
            continue;
        }
        if counts_as_staying(player, team_id, season_end) {
            seniors[group_index(&player.position)] += 1;
        }
    }
    seniors
}

/// Whether `player` is one of `team_id`'s seniors who will still be there after `season_end`:
/// the one rule [`senior_counts_staying`] and [`StayingSeniors`] both count by.
fn counts_as_staying(player: &Player, team_id: &str, season_end: Day) -> bool {
    (holds_up_the_floor(player, team_id) && stays_past(player, season_end))
        || returns_before(player, team_id, season_end)
}

/// A club's seniors who will still be there after the coming 30 June, found once for a sweep of
/// questions about one club ([`club_needs_him_for_the_floor`] scans every player in the world for
/// each one, and a club past its wage cap asks it of every player a sweep considers).
///
/// Valid only while nothing the count reads changes: a caller that signs, releases or renews
/// someone drops it and builds another.
pub(crate) struct StayingSeniors {
    season_end: Day,
    counts: [usize; 4],
}

impl StayingSeniors {
    /// `club` is where the players `team_id` has a stake in stand ([`crate::club_books`]): one it
    /// has lent out may be back before the season ends.
    pub(crate) fn of(game: &Game, team_id: &str, club: &[usize]) -> Self {
        let season_end = coming_season_end(game.clock.today());
        let mut counts = [0; 4];
        for &position in club {
            let player = &game.players[position];
            if counts_as_staying(player, team_id, season_end) {
                counts[group_index(&player.position)] += 1;
            }
        }
        Self { season_end, counts }
    }

    /// The answer [`club_needs_him_for_the_floor`] gives, without scanning the world again.
    pub(crate) fn club_needs_him(&self, team_id: &str, player: &Player) -> bool {
        if player.team_id.as_deref() == Some(team_id) && player.squad_role != SquadRole::Senior {
            return false;
        }
        // Everyone but him who will be there, and him once.
        let mut seniors = self.counts;
        let group = group_index(&player.position);
        if counts_as_staying(player, team_id, self.season_end) {
            seniors[group] -= 1;
        }
        seniors[group] += 1;
        !can_spare_one(seniors, &player.position)
    }

    /// Counts `player` among those who stay, as if he had his new contract already, so that the next
    /// one is asked about with him there.
    pub(crate) fn count_on(&mut self, team_id: &str, player: &Player) {
        if !counts_as_staying(player, team_id, self.season_end) {
            self.counts[group_index(&player.position)] += 1;
        }
    }
}

/// Whether `player` is `team_id`'s own senior, out on loan to another club, whose loan ends on or
/// before `season_end` and whose own contract runs past it: he is back with the club by then, though
/// he is registered to his borrower today.
fn returns_before(player: &Player, team_id: &str, season_end: Day) -> bool {
    let Some(loan) = &player.active_loan else {
        return false;
    };
    loan.parent_team_id == team_id
        && player.team_id.as_deref() != Some(team_id)
        && player.squad_role == SquadRole::Senior
        && crate::contracts::parse_contract_date(&loan.end_date)
            .is_some_and(|ends| ends <= season_end)
        && player
            .contract_end()
            .and_then(crate::contracts::parse_contract_date)
            .is_none_or(|end| end > season_end)
}

/// [`senior_counts`] for the two clubs of a fixture, in one pass over the world's players.
pub(crate) fn senior_counts_of_two(
    game: &Game,
    first_team_id: &str,
    second_team_id: &str,
) -> ([usize; 4], [usize; 4]) {
    let mut first = [0; 4];
    let mut second = [0; 4];
    for player in &game.players {
        if holds_up_the_floor(player, first_team_id) {
            first[group_index(&player.position)] += 1;
        }
        if holds_up_the_floor(player, second_team_id) {
            second[group_index(&player.position)] += 1;
        }
    }
    (first, second)
}

/// [`senior_counts`] for a club whose players are already found: `club` is where they stand in
/// `game.players`.
pub(crate) fn senior_counts_among(game: &Game, team_id: &str, club: &[usize]) -> [usize; 4] {
    let mut seniors = [0; 4];
    for &position in club {
        let player = &game.players[position];
        if holds_up_the_floor(player, team_id) {
            seniors[group_index(&player.position)] += 1;
        }
    }
    seniors
}

/// Every way this club is short of the floor, and by how many players. Group
/// shortages come first; [`Shortage::Seniors`] counts only the players still
/// needed once every group is at its minimum. Empty when the club is sound.
pub fn squad_shortfall(game: &Game, team_id: &str) -> Vec<(Shortage, usize)> {
    shortfall_of(senior_counts(game, team_id))
}

/// [`squad_shortfall`] for a club whose players are already found: `club` is where they stand in
/// `game.players`.
pub(crate) fn squad_shortfall_among(
    game: &Game,
    team_id: &str,
    club: &[usize],
) -> Vec<(Shortage, usize)> {
    shortfall_of(senior_counts_among(game, team_id, club))
}

/// The shortfall for a club with `seniors` per group.
fn shortfall_of(seniors: [usize; 4]) -> Vec<(Shortage, usize)> {
    let mut shortfall: Vec<(Shortage, usize)> = MIN_PLAYERS_PER_GROUP
        .iter()
        .zip(seniors)
        .filter(|((_, floor), have)| have < floor)
        .map(|((group, floor), have)| (Shortage::Group(group.clone()), floor - have))
        .collect();
    let after_groups: usize =
        seniors.iter().sum::<usize>() + shortfall.iter().map(|(_, missing)| missing).sum::<usize>();
    if after_groups < MIN_SENIOR_PLAYERS {
        shortfall.push((Shortage::Seniors, MIN_SENIOR_PLAYERS - after_groups));
    }
    shortfall
}

/// Senior players per club and group, for every club, in one pass over the
/// world's players — the floor's count. A club with nobody is absent.
pub(crate) fn registered_by_club(game: &Game) -> HashMap<&str, [usize; 4]> {
    let mut by_club: HashMap<&str, [usize; 4]> = HashMap::new();
    for player in &game.players {
        if let Some(team_id) = player.team_id.as_deref()
            && holds_up_the_floor(player, team_id)
        {
            by_club.entry(team_id).or_default()[group_index(&player.position)] += 1;
        }
    }
    by_club
}

/// Whether a club with `seniors` per group could do without one senior of
/// `position`'s group and stay at the floor — in the group and in all. The one
/// statement of that rule: the refusals, the wage waiver and the AI market all
/// ask it.
pub(crate) fn can_spare_one(seniors: [usize; 4], position: &Position) -> bool {
    shortage_without_one(seniors, position).is_none()
}

/// What losing one senior of `position`'s group would leave the club short of,
/// the group first.
fn shortage_without_one(seniors: [usize; 4], position: &Position) -> Option<Shortage> {
    let group = group_index(position);
    if seniors[group] <= MIN_PLAYERS_PER_GROUP[group].1 {
        Some(Shortage::Group(position.to_group_position()))
    } else if seniors.iter().sum::<usize>() <= MIN_SENIOR_PLAYERS {
        Some(Shortage::Seniors)
    } else {
        None
    }
}

/// What this player's departure would leave his club short of, if anything.
///
/// Answers for the club he is registered to, which is the club that loses him:
/// the buyer or borrower only gains. A club already short cannot let him go
/// either — the floor is not a line a club may cross further. An academy
/// player holds up no floor, so his departure never does.
pub(crate) fn departure_would_leave_short(game: &Game, player_id: &str) -> Option<Shortage> {
    let player = game.players.iter().find(|player| player.id == player_id)?;
    let team_id = player.team_id.as_deref()?;
    if !holds_up_the_floor(player, team_id) {
        return None;
    }
    shortage_without_one(senior_counts(game, team_id), &player.position)
}

/// Whether `team_id` would be below the floor without this player, counting the seniors who
/// will still be there after the coming 30 June ([`senior_counts_staying`]): he is one
/// of its seniors now and might leave (a renewal), or he is not at the club yet
/// and it is short where he would play (a signing). An academy player of the
/// club holds up no floor, so the answer for him is no.
///
/// This is also the one case in which the board's wage policy yields for a senior — see
/// [`crate::contract_wage_policy::wage_policy_verdict`].
pub(crate) fn club_needs_him_for_the_floor(game: &Game, team_id: &str, player: &Player) -> bool {
    if player.team_id.as_deref() == Some(team_id) && player.squad_role != SquadRole::Senior {
        // An academy player of the club holds up no floor.
        return false;
    }
    // Everyone but him who will be there, and him once: whether he is on the club's books today,
    // about to leave it, back from a loan or not yet there, the question is whether the club could
    // do without one more senior in his group.
    let mut seniors = senior_counts_staying(game, team_id, Some(&player.id));
    seniors[group_index(&player.position)] += 1;
    !can_spare_one(seniors, &player.position)
}

/// [`club_needs_him_for_the_floor`] for a caller that already has the club's senior
/// counts (a sweep over many players for one club), so it need not scan the world again.
pub(crate) fn club_needs_him_given(
    mut seniors: [usize; 4],
    team_id: &str,
    player: &Player,
) -> bool {
    if player.team_id.as_deref() == Some(team_id) {
        if player.squad_role != SquadRole::Senior {
            return false;
        }
    } else {
        // Count him in, then ask whether the club could spare him.
        seniors[group_index(&player.position)] += 1;
    }
    !can_spare_one(seniors, &player.position)
}

/// The club's `seniors` per group, `player` excluded.
pub(crate) fn seniors_besides(
    player: &Player,
    team_id: &str,
    mut seniors: [usize; 4],
) -> [usize; 4] {
    if holds_up_the_floor(player, team_id) {
        seniors[group_index(&player.position)] -= 1;
    }
    seniors
}

/// [`departure_would_leave_short`] as the refusal a sale, loan or release
/// returns, naming what it would leave the club short of.
pub(crate) fn ensure_departure_keeps_floor(game: &Game, player_id: &str) -> Result<(), String> {
    match departure_would_leave_short(game, player_id) {
        Some(Shortage::Group(group)) => Err(crate::contracts::backend_text_with_param(
            WOULD_LEAVE_GROUP_SHORT_ERROR,
            "group",
            &position_group_key(&group),
        )),
        Some(Shortage::Seniors) => Err(crate::contracts::backend_text_with_param(
            WOULD_LEAVE_SENIORS_SHORT_ERROR,
            "floor",
            &MIN_SENIOR_PLAYERS.to_string(),
        )),
        None => Ok(()),
    }
}

/// The frontend key naming a position group, resolved there as a param value.
fn position_group_key(group: &Position) -> String {
    format!("common.positionGroups.{group:?}")
}

const WOULD_LEAVE_GROUP_SHORT_ERROR: &str = "be.error.squadFloor.wouldLeaveShort";
const WOULD_LEAVE_SENIORS_SHORT_ERROR: &str = "be.error.squadFloor.wouldLeaveSeniorsShort";

/// The daily check, run once every way a club can lose players has had its
/// turn: an AI club short of the floor is filled back toward it; the player's
/// own club is told what it is short of and left to act, because bringing in
/// players on a manager's behalf is his decision until a match cannot go ahead
/// without them ([`ready_for_kick_off`]).
pub(crate) fn keep_squads_at_the_floor(game: &mut Game) {
    let users_club = game.manager.team_id.clone();
    let mut users_shortfall = Vec::new();
    for (team_id, shortfall) in clubs_below_the_floor(game) {
        if Some(&team_id) == users_club.as_ref() {
            users_shortfall = shortfall;
        } else {
            let top_up = restore_minimum_squad(game, &team_id);
            report_unfilled_ai_club(&team_id, &top_up);
        }
    }
    // Every day, short or not: a club that has recovered has to clear what it was warned about.
    if let Some(team_id) = users_club {
        warn_user_club_is_short(game, &team_id, &users_shortfall);
    }
}

/// Warns the player's club of a shortage the season rollover left it with, on the day: aging
/// retires players after that day's check has run, and otherwise the first load of a save from
/// that day would be the first to notice, changing the game it loaded (#1555). Called once the
/// competitions are in the new season, which keys the warning. AI clubs are planned back to the
/// floor by the rollover itself.
pub(crate) fn warn_users_club_after_the_rollover(game: &mut Game) {
    let Some(team_id) = game.manager.team_id.clone() else {
        return;
    };
    let shortfall = squad_shortfall(game, &team_id);
    warn_user_club_is_short(game, &team_id, &shortfall);
}

/// Bring a loaded or freshly built world up to the floor.
///
/// A save written before the floor was enforced, or a package whose author
/// left a club thin, can open with clubs already short. The same rule as the
/// daily check, except that recruits who joined after the last check stay
/// in the academy. When the player's club has a match today the warning
/// would arrive with no time to act on it, so it is left to the kick-off
/// gate and its own message instead. Returns whether anything
/// changed, so a loaded save knows it needs writing back.
pub fn repair_squads_on_load(game: &mut Game) -> bool {
    let today = game.clock.today().to_iso();
    let user_club_plays_today =
        game.manager.team_id.as_ref().is_some_and(|team_id| {
            crate::training::teams_playing_on(game, &today).contains(team_id)
        });
    // Only what changed the game counts: a save whose one short club is the
    // player's, already warned, must not be rewritten on every load.
    let users_club = game.manager.team_id.clone();
    let mut users_shortfall = Vec::new();
    let mut changed = false;
    for (team_id, shortfall) in clubs_below_the_floor(game) {
        if Some(&team_id) == users_club.as_ref() {
            users_shortfall = shortfall;
        } else {
            let books = PlanningBooks::for_load(game);
            let top_up = fill_shortfall(game, &team_id, shortfall, books);
            changed |= !top_up.brought_in().is_empty();
            report_unfilled_ai_club(&team_id, &top_up);
        }
    }
    if let Some(team_id) = users_club
        && !user_club_plays_today
    {
        changed |= warn_user_club_is_short(game, &team_id, &users_shortfall);
    }
    changed
}

/// The last line, which normal play should never reach: a club about to kick
/// off without enough players is filled first, so every match is played by the
/// most complete sides the world allows, and the day always finishes.
///
/// The player's club is only topped up when it could not put a side out at all
/// — fewer than eleven seniors, or no senior goalkeeper — because until then
/// who to bring in is the manager's call, and the daily warnings have told
/// them. When it is, it is filled toward the floor, told who was brought in,
/// and told what nobody could fill. An AI club is topped up whenever it is
/// short, and the top-up is logged as the bug it is: ordinary squad planning
/// should have got there first.
///
/// The caller counts the club's `seniors` ([`senior_counts_of_two`] for a fixture's two clubs):
/// a sound club, nearly every club on every matchday, is then left alone without another pass
/// over the players. Returns whether anyone was brought in, so a caller that keeps track of where
/// the clubs' players are knows to look again.
pub(crate) fn ready_for_kick_off(game: &mut Game, team_id: &str, seniors: [usize; 4]) -> bool {
    let is_users_club = Some(team_id) == game.manager.team_id.as_deref();
    if is_users_club && can_field_a_side(seniors) {
        return false;
    }
    if shortfall_of(seniors).is_empty() {
        return false;
    }
    let top_up = restore_minimum_squad(game, team_id);
    if is_users_club {
        if !top_up.brought_in().is_empty() {
            let message = squad_topped_up_message(game, team_id, &top_up.brought_in());
            crate::inbox::emit(game, message);
        }
        tell_user_club_it_cannot_be_filled(game, team_id, &top_up.unfilled);
    } else {
        if !top_up.brought_in().is_empty() {
            log::warn!(
                "[squad_floor] {team_id} reached kick-off short of the floor; brought in {}",
                top_up.brought_in().len()
            );
        }
        report_unfilled_ai_club(team_id, &top_up);
    }
    !top_up.brought_in().is_empty()
}

/// An AI club nobody could fill is a world running out of players, and worth
/// an error in the log: the match still goes ahead with who is left.
fn report_unfilled_ai_club(team_id: &str, top_up: &TopUp) {
    if !top_up.unfilled.is_empty() {
        log::error!(
            "[squad_floor] {team_id} is short {:?} with no academy player or free agent to fill it",
            top_up.unfilled
        );
    }
}

/// Players a side puts on the pitch.
const PLAYERS_ON_THE_PITCH: usize = 11;

/// Whether the club has eleven seniors, a goalkeeper among them — counted as
/// the floor counts. Injured players count: the match builder fields them when
/// it must.
pub fn can_put_a_side_out(game: &Game, team_id: &str) -> bool {
    can_field_a_side(senior_counts(game, team_id))
}

fn can_field_a_side(seniors: [usize; 4]) -> bool {
    seniors.iter().sum::<usize>() >= PLAYERS_ON_THE_PITCH
        && seniors[group_index(&Position::Goalkeeper)] > 0
}

/// Every club short of the floor, with its shortfall, in the order they are
/// repaired today.
fn clubs_below_the_floor(game: &Game) -> Vec<(String, Vec<(Shortage, usize)>)> {
    let registered = registered_by_club(game);
    let mut shortfalls: HashMap<&str, Vec<(Shortage, usize)>> = game
        .teams
        .iter()
        .map(|team| {
            let seniors = registered.get(team.id.as_str()).copied();
            (team.id.as_str(), shortfall_of(seniors.unwrap_or_default()))
        })
        .filter(|(_, shortfall)| !shortfall.is_empty())
        .collect();
    let short = shortfalls.keys().copied().collect();
    crate::ai_tactics::in_turn(game, short, "squads/floor-order")
        .into_iter()
        .filter_map(|team_id| Some((team_id.to_string(), shortfalls.remove(team_id)?)))
        .collect()
}

/// The message keys and params that describe one shortage to the manager.
/// `key` is the message family (`be.msg.squadBelowFloor`, ...); a group
/// shortage uses its `subject`/`body`, the overall one `totalSubject`/`totalBody`.
fn shortage_message_parts(
    key: &str,
    team_name: &str,
    shortage: &Shortage,
    have: usize,
) -> (String, String, HashMap<String, String>) {
    let mut params = HashMap::new();
    params.insert("team".to_string(), team_name.to_string());
    params.insert("have".to_string(), have.to_string());
    match shortage {
        Shortage::Group(group) => {
            params.insert("group".to_string(), position_group_key(group));
            params.insert("floor".to_string(), group_floor(group).to_string());
            (format!("{key}.subject"), format!("{key}.body"), params)
        }
        Shortage::Seniors => {
            params.insert("floor".to_string(), MIN_SENIOR_PLAYERS.to_string());
            (
                format!("{key}.totalSubject"),
                format!("{key}.totalBody"),
                params,
            )
        }
    }
}

fn shortage_message(
    id: String,
    date: &str,
    subject_key: &str,
    body_key: &str,
    params: HashMap<String, String>,
) -> InboxMessage {
    InboxMessage::new(
        id,
        String::new(),
        String::new(),
        String::new(),
        date.to_string(),
    )
    .with_category(MessageCategory::Contract)
    .with_priority(MessagePriority::Urgent)
    .with_sender_role("")
    .with_i18n(subject_key, body_key, params)
    .with_sender_i18n("be.sender.assistantManager", "be.role.assistantManager")
}

/// How many seniors the club has where it is short: in the group, or in all.
fn have_for(game: &Game, team_id: &str, shortage: &Shortage) -> usize {
    let seniors = senior_counts(game, team_id);
    match shortage {
        Shortage::Group(group) => seniors[group_index(group)],
        Shortage::Seniors => seniors.iter().sum(),
    }
}

/// Tells the player about each shortage the club has just entered, and keeps note of which
/// are being warned about now.
///
/// The rule (the maintainer's, 12 Oct 2026): warn when the club enters a shortfall, warn again
/// when it changes, never repeat one that has not. So the ledger holds one marker per shortage
/// currently being warned about, `(season, shortage, how many seniors)`: a shortage without a
/// marker is news, a marker whose shortage has gone is cleared. That is what lets a shape
/// warned about before warn again once the club has recovered and fallen back into it, which
/// a permanent per-shape message id could not. A deleted message leaves its marker, so it is
/// not resent. Returns whether the ledger or the inbox changed.
fn warn_user_club_is_short(
    game: &mut Game,
    team_id: &str,
    shortfall: &[(Shortage, usize)],
) -> bool {
    let season = crate::inbox::recurrence_season(game);
    let date = game.clock.today().to_iso();
    let team_name = game.team_name_or_id(team_id);
    let prefix = format!("squad_floor_state:{team_id}:");

    let now: Vec<(String, &Shortage, usize)> = shortfall
        .iter()
        .map(|(shortage, _)| {
            let have = have_for(game, team_id, shortage);
            (
                format!("{prefix}{season}:{shortage:?}:{have}"),
                shortage,
                have,
            )
        })
        .collect();
    let previous: Vec<String> = game
        .emitted_events
        .range(prefix.clone()..)
        .take_while(|marker| marker.starts_with(&prefix))
        .cloned()
        .collect();

    let mut changed = false;
    for marker in &previous {
        if !now.iter().any(|(current, _, _)| current == marker) {
            game.emitted_events.remove(marker);
            changed = true;
        }
    }
    for (marker, shortage, have) in now {
        if previous.contains(&marker) {
            continue;
        }
        game.emitted_events.insert(marker);
        changed = true;
        let (subject, body, params) =
            shortage_message_parts("be.msg.squadBelowFloor", &team_name, shortage, have);
        let id = format!("squad_below_floor_{team_id}_{date}_{shortage:?}_{have}");
        crate::inbox::emit(game, shortage_message(id, &date, &subject, &body, params));
    }
    changed
}

/// One message per shortage nobody could fill, for the player's club. Keyed on
/// the day and the shortage: it is news every match day it stays true.
fn tell_user_club_it_cannot_be_filled(
    game: &mut Game,
    team_id: &str,
    unfilled: &[(Shortage, usize)],
) {
    let date = game.clock.today().to_iso();
    let team_name = game.team_name_or_id(team_id);
    for (shortage, _) in unfilled {
        let have = have_for(game, team_id, shortage);
        let (subject, body, params) =
            shortage_message_parts("be.msg.squadCannotBeFilled", &team_name, shortage, have);
        let id = format!("squad_cannot_be_filled_{team_id}_{date}_{shortage:?}");
        let message = shortage_message(id, &date, &subject, &body, params);
        crate::inbox::emit(game, message);
    }
}

fn squad_topped_up_message(game: &Game, team_id: &str, brought_in: &[String]) -> InboxMessage {
    let date = game.clock.today().to_iso();
    let names = brought_in
        .iter()
        .filter_map(|id| game.players.iter().find(|player| &player.id == id))
        .map(|player| player.full_name.clone())
        .collect::<Vec<_>>()
        .join(", ");
    let mut params = HashMap::new();
    params.insert("team".to_string(), game.team_name_or_id(team_id));
    params.insert("players".to_string(), names);
    shortage_message(
        format!("squad_topped_up_{team_id}_{date}"),
        &date,
        "be.msg.squadToppedUp.subject",
        "be.msg.squadToppedUp.body",
        params,
    )
}

/// What a top-up did: who it promoted from the club's academy, who it signed
/// from the free-agent market, and what it could not fill.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct TopUp {
    pub(crate) promoted: Vec<String>,
    pub(crate) signed: Vec<String>,
    pub(crate) unfilled: Vec<(Shortage, usize)>,
}

impl TopUp {
    /// Everyone brought into the senior squad, promotions first.
    pub(crate) fn brought_in(&self) -> Vec<String> {
        self.promoted.iter().chain(&self.signed).cloned().collect()
    }
}

/// One emergency top-up, for the game's runtime record. Not saved: it is a
/// diagnostic of the session being played — a club reaching the emergency
/// means ordinary squad planning did not get there first — for tests and the
/// season harness to read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SquadFloorTopUp {
    pub date: String,
    pub team_id: String,
    pub short: Vec<(Shortage, usize)>,
    pub unfilled: Vec<(Shortage, usize)>,
}

/// Bring a club back to the floor from the players who exist, and say what was
/// done. A club at the floor is left alone.
///
/// Each missing player is looked for in the club's own academy and on the
/// free-agent market ([`bring_in_one`]). Nobody is created: when no
/// source has anyone, the gap is returned in [`TopUp::unfilled`] for the
/// caller to report. Every top-up that found the club short is added to
/// [`Game::squad_floor_top_ups`].
pub(crate) fn restore_minimum_squad(game: &mut Game, team_id: &str) -> TopUp {
    let shortfall = squad_shortfall(game, team_id);
    if shortfall.is_empty() {
        return TopUp::default();
    }
    let books = PlanningBooks::for_emergency(game);
    fill_shortfall(game, team_id, shortfall, books)
}

fn fill_shortfall(
    game: &mut Game,
    team_id: &str,
    shortfall: Vec<(Shortage, usize)>,
    mut books: PlanningBooks,
) -> TopUp {
    let Some(team) = game.teams.iter().find(|team| team.id == team_id).cloned() else {
        log::error!("[squad_floor] cannot restore the squad of unknown club {team_id}");
        return TopUp::default();
    };

    let mut top_up = TopUp::default();
    for (shortage, missing) in &shortfall {
        for filled in 0..*missing {
            let groups = match shortage {
                Shortage::Group(group) => vec![group.clone()],
                Shortage::Seniors => {
                    groups_thinnest_first(game, team_id, books.clubs().club(team_id))
                }
            };
            let brought = groups
                .iter()
                .find_map(|group| bring_in_one(game, &team, group, &mut books));
            match brought {
                Some(BroughtIn::Promoted(id)) => top_up.promoted.push(id),
                Some(BroughtIn::Signed(id)) => top_up.signed.push(id),
                None => {
                    top_up.unfilled.push((shortage.clone(), missing - filled));
                    break;
                }
            }
        }
    }
    game.squad_floor_top_ups.push(SquadFloorTopUp {
        date: game.clock.today().to_iso(),
        team_id: team_id.to_string(),
        short: shortfall,
        unfilled: top_up.unfilled.clone(),
    });
    top_up
}

/// The club's position groups by [`thinnest_first`] against the floor: any
/// still below its minimum first, deepest first, then the one with least to
/// spare — where an extra senior helps most. `club` is where its players stand in `game.players`.
pub(crate) fn groups_thinnest_first(game: &Game, team_id: &str, club: &[usize]) -> Vec<Position> {
    thinnest_first(
        senior_counts_among(game, team_id, club),
        MIN_PLAYERS_PER_GROUP.map(|(_, floor)| floor),
    )
}

/// The four position groups ordered by how far `have` stands above `target`,
/// per group in [`MIN_PLAYERS_PER_GROUP`] order: the furthest below first,
/// then the least to spare. Ties keep that order. The one statement of
/// "thinnest first" — the floor asks it against its minimum, the youth intake
/// against the academy it aims for.
pub(crate) fn thinnest_first(have: [usize; 4], target: [usize; 4]) -> Vec<Position> {
    let mut groups: Vec<(i64, Position)> = MIN_PLAYERS_PER_GROUP
        .iter()
        .enumerate()
        .map(|(index, (group, _))| (have[index] as i64 - target[index] as i64, group.clone()))
        .collect();
    groups.sort_by_key(|(margin, _)| *margin);
    groups.into_iter().map(|(_, group)| group).collect()
}

/// Whether a kick-off could still bring someone in for `team_id`: the club is short, and there is a
/// player where it is in its academy or among those it can sign. The board may refuse his wage on
/// one day and allow it on another ([`club_needs_him_for_the_floor`] counts who stays past the coming
/// 30 June), so this does not say he would be signed.
pub(crate) fn a_kick_off_may_bring_someone_in(game: &Game, team_id: &str) -> bool {
    let is_short_in = |shortage: &Shortage, group: &Position| match shortage {
        Shortage::Group(short) => short == group,
        Shortage::Seniors => true,
    };
    let Some(team) = game.teams.iter().find(|team| team.id == team_id) else {
        return false;
    };
    let shortfall = squad_shortfall(game, team_id);
    if shortfall.is_empty() {
        return false;
    }
    let books = PlanningBooks::for_emergency(game);
    shortfall.iter().any(|(shortage, _)| {
        MIN_PLAYERS_PER_GROUP.iter().any(|(group, _)| {
            is_short_in(shortage, group) && has_someone_to_bring_in(game, team, group, &books)
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::GameClock;
    use crate::squad_planning::test_fixtures::{
        DAILY, assert_each_club_signs_him_some_day, assert_list_order_changes_no_signing,
        assert_replaying_repeats_the_signings, two_clubs_with_keepers,
    };
    use domain::manager::Manager;
    use domain::player::{Player, PlayerAttributes};
    use domain::team::Team;

    const GK: Shortage = Shortage::Group(Position::Goalkeeper);
    const DEF: Shortage = Shortage::Group(Position::Defender);
    const FWD: Shortage = Shortage::Group(Position::Forward);

    fn attrs() -> PlayerAttributes {
        PlayerAttributes {
            pace: 60,
            stamina: 60,
            strength: 60,
            agility: 60,
            passing: 60,
            shooting: 60,
            tackling: 60,
            dribbling: 60,
            defending: 60,
            positioning: 60,
            vision: 60,
            decisions: 60,
            composure: 60,
            aggression: 60,
            teamwork: 60,
            leadership: 60,
            handling: 60,
            reflexes: 60,
            aerial: 60,
        }
    }

    pub(super) fn player(id: &str, team_id: Option<&str>, position: Position) -> Player {
        let mut player = Player::new(
            id.to_string(),
            id.to_string(),
            id.to_string(),
            "1998-01-01".to_string(),
            "England".to_string(),
            position,
            attrs(),
        );
        player.team_id = team_id.map(str::to_string);
        player
    }

    /// A club with exactly `per_group` seniors in each group, `[GK, DEF, MID, FWD]`.
    pub(super) fn club_with(per_group: [usize; 4]) -> Game {
        let clock = GameClock::new(Day::from_ymd(2026, 8, 1).unwrap().noon());
        let mut manager = Manager::new(
            "mgr".to_string(),
            "Test".to_string(),
            "Manager".to_string(),
            "1980-01-01".to_string(),
            "England".to_string(),
        );
        manager.hire("user".to_string());
        let team = Team::new(
            "club".to_string(),
            "Club".to_string(),
            "CLB".to_string(),
            "England".to_string(),
            "London".to_string(),
            "Ground".to_string(),
            20_000,
        );
        let mut players = Vec::new();
        for ((group, _), count) in MIN_PLAYERS_PER_GROUP.iter().zip(per_group) {
            for i in 0..count {
                players.push(player(
                    &format!("{group:?}{i}"),
                    Some("club"),
                    group.clone(),
                ));
            }
        }
        Game::new(clock, manager, vec![team], players, vec![], vec![])
    }

    /// The same squad, managed by the player.
    fn users_club_with(per_group: [usize; 4]) -> Game {
        let mut game = club_with(per_group);
        game.manager.hire("club".to_string());
        game
    }

    const SOUND: [usize; 4] = [2, 5, 5, 3];

    fn free_agent(id: &str, position: Position, ovr: u8) -> Player {
        let mut agent = player(id, None, position);
        agent.ovr = ovr;
        agent.stage_contract_end(None);
        agent.stage_wage(0);
        agent
    }

    /// Given a club a keeper short, and a keeper among the free agents
    /// When it is asked whether a kick-off may bring someone in
    /// Then it may
    #[test]
    fn a_kick_off_may_bring_a_free_agent_to_a_short_club() {
        let mut game = club_with([1, 6, 5, 3]);
        game.players
            .push(free_agent("keeper", Position::Goalkeeper, 60));

        assert!(a_kick_off_may_bring_someone_in(&game, "club"));
    }

    /// Given a club a keeper short, and free agents of every kind but keepers
    /// When it is asked whether a kick-off may bring someone in
    /// Then it may not: a thin world stays as it is
    #[test]
    fn a_kick_off_brings_nobody_where_no_free_agent_fits() {
        let mut game = club_with([1, 6, 5, 3]);
        game.players
            .push(free_agent("forward", Position::Forward, 60));

        assert!(!a_kick_off_may_bring_someone_in(&game, "club"));
    }

    /// Given a sound club and a full pool of free agents
    /// When it is asked whether a kick-off may bring someone in
    /// Then it may not
    #[test]
    fn a_kick_off_brings_nobody_to_a_sound_club() {
        let mut game = club_with(SOUND);
        free_agent_pool(&mut game);

        assert!(!a_kick_off_may_bring_someone_in(&game, "club"));
    }

    fn academy_player(id: &str, position: Position) -> Player {
        let mut youngster = player(id, Some("club"), position);
        youngster.squad_role = SquadRole::Youth;
        youngster.date_of_birth = "2009-01-01".to_string();
        youngster
    }

    /// Free agents enough to make any club of nobody sound.
    fn free_agent_pool(game: &mut Game) {
        for ((group, _), count) in MIN_PLAYERS_PER_GROUP.iter().zip(SOUND) {
            for i in 0..count {
                game.players
                    .push(free_agent(&format!("fa_{group:?}{i}"), group.clone(), 60));
            }
        }
    }

    fn team_of<'a>(game: &'a Game, id: &str) -> Option<&'a str> {
        game.players
            .iter()
            .find(|p| p.id == id)
            .and_then(|p| p.team_id.as_deref())
    }

    fn role_of(game: &Game, id: &str) -> SquadRole {
        game.players.iter().find(|p| p.id == id).unwrap().squad_role
    }

    fn body_keys(game: &Game) -> Vec<&str> {
        game.messages
            .iter()
            .map(|message| message.body_key.as_deref().unwrap_or(""))
            .collect()
    }

    // --- The floor's count ---------------------------------------------------

    #[test]
    fn a_sound_club_is_short_of_nothing() {
        assert!(squad_shortfall(&club_with(SOUND), "club").is_empty());
    }

    #[test]
    fn a_club_is_short_by_group_and_by_how_many() {
        let game = club_with([0, 3, 7, 5]);
        assert_eq!(squad_shortfall(&game, "club"), vec![(GK, 2), (DEF, 1)]);
    }

    /// Given 2/4/6/2 — every group at its minimum, fourteen in all — the club
    /// is one senior short overall and in no group.
    #[test]
    fn a_club_of_fourteen_seniors_is_short_overall() {
        let game = club_with([2, 4, 6, 2]);
        assert_eq!(squad_shortfall(&game, "club"), vec![(Shortage::Seniors, 1)]);
    }

    #[test]
    fn a_club_with_nobody_is_short_everywhere() {
        let game = club_with([0, 0, 0, 0]);
        assert_eq!(
            squad_shortfall(&game, "club"),
            vec![
                (GK, 2),
                (DEF, 4),
                (Shortage::Group(Position::Midfielder), 4),
                (FWD, 2),
                (Shortage::Seniors, 3),
            ]
        );
    }

    /// A player out on loan is registered to his borrower, and an injured one
    /// is still the club's to field. Granular positions count in their group.
    #[test]
    fn injured_players_count_and_loaned_out_players_do_not() {
        let mut game = club_with([2, 5, 5, 2]);
        let mut injured = player("injured_striker", Some("club"), Position::Striker);
        injured.injury = Some(domain::player::Injury {
            name: "common.injuries.calfStrain".to_string(),
            days_remaining: 30,
        });
        game.players.push(injured);
        game.players
            .push(player("loaned_out", Some("borrower"), Position::Goalkeeper));
        assert!(squad_shortfall(&game, "club").is_empty());
    }

    /// Given a sound club whose second keeper is an academy player, it is one
    /// keeper short: the academy does not hold up the floor.
    #[test]
    fn youth_do_not_count_toward_the_floor() {
        let mut game = club_with([1, 5, 5, 4]);
        game.players
            .push(academy_player("academy_keeper", Position::Goalkeeper));
        assert_eq!(squad_shortfall(&game, "club"), vec![(GK, 1)]);
    }

    // --- Departures ------------------------------------------------------------

    #[test]
    fn a_player_cannot_leave_a_group_that_is_at_its_minimum() {
        let game = club_with([2, 6, 5, 3]);
        assert_eq!(departure_would_leave_short(&game, "Goalkeeper0"), Some(GK));
        assert_eq!(departure_would_leave_short(&game, "Defender0"), None);
        assert!(ensure_departure_keeps_floor(&game, "Defender0").is_ok());
        assert_eq!(
            ensure_departure_keeps_floor(&game, "Goalkeeper1"),
            Err(
                "be.error.squadFloor.wouldLeaveShort?group=common.positionGroups.Goalkeeper"
                    .to_string()
            )
        );
    }

    /// Given a club of exactly fifteen, every group above its minimum, no
    /// senior can leave: the club would be fourteen.
    #[test]
    fn a_player_cannot_leave_a_club_of_fifteen() {
        let game = club_with([3, 5, 4, 3]);
        assert_eq!(
            departure_would_leave_short(&game, "Defender0"),
            Some(Shortage::Seniors)
        );
        assert_eq!(
            ensure_departure_keeps_floor(&game, "Defender0"),
            Err("be.error.squadFloor.wouldLeaveSeniorsShort?floor=15".to_string())
        );
    }

    #[test]
    fn a_youth_player_can_always_be_sold() {
        let mut game = club_with(SOUND);
        game.players
            .push(academy_player("academy_forward", Position::Forward));
        assert_eq!(departure_would_leave_short(&game, "academy_forward"), None);
    }

    /// A player who is not at a club leaves nobody short.
    #[test]
    fn a_free_agent_leaves_nobody_short() {
        let mut game = club_with(SOUND);
        game.players
            .push(free_agent("agent", Position::Goalkeeper, 70));
        assert_eq!(departure_would_leave_short(&game, "agent"), None);
    }

    // --- Who will still be there ------------------------------------------------

    /// Ends this season's contracts: the game of `club_with` is on 1 August 2026, so the coming
    /// 30 June is the one of 2027.
    const ENDS_THIS_SEASON: &str = "2027-06-30";
    const ENDS_LATER: &str = "2029-06-30";

    fn set_contract_end(game: &mut Game, id: &str, end: Option<&str>) {
        let player = game.players.iter_mut().find(|p| p.id == id).unwrap();
        player.stage_contract_end(end.map(str::to_string));
    }

    /// Given a club of four keepers, two of whose contracts end this 30 June, one that ends later
    ///       and one with no end on record
    /// When the seniors who will still be there are counted
    /// Then the two leaving are not, the one on record and the one with no end are
    #[test]
    fn a_player_whose_contract_ends_this_season_is_not_one_who_will_be_there() {
        let mut game = club_with([4, 5, 5, 3]);
        set_contract_end(&mut game, "Goalkeeper0", Some(ENDS_THIS_SEASON));
        set_contract_end(&mut game, "Goalkeeper1", Some(ENDS_THIS_SEASON));
        set_contract_end(&mut game, "Goalkeeper2", Some(ENDS_LATER));
        set_contract_end(&mut game, "Goalkeeper3", None);

        assert_eq!(senior_counts(&game, "club")[0], 4);
        assert_eq!(senior_counts_staying(&game, "club", None)[0], 2);
    }

    /// Given a keeper on loan at the club until the end of the season
    /// When the seniors who will still be there are counted
    /// Then he is not one of them: he goes back with the loan
    #[test]
    fn a_keeper_on_loan_until_the_end_of_the_season_is_not_one_who_will_be_there() {
        let mut game = club_with([2, 5, 5, 3]);
        let keeper = game
            .players
            .iter_mut()
            .find(|p| p.id == "Goalkeeper0")
            .unwrap();
        keeper.active_loan = Some(domain::player::ActiveLoan {
            parent_team_id: "elsewhere".to_string(),
            loan_team_id: "club".to_string(),
            start_date: "2026-07-01".to_string(),
            end_date: ENDS_THIS_SEASON.to_string(),
            wage_contribution_pct: 100,
            buy_option_fee: None,
            loan_start_minutes: 0,
            loan_start_appearances: 0,
            development_reported_minutes: 0,
            development_reported_appearances: 0,
        });

        assert_eq!(senior_counts_staying(&game, "club", None)[0], 1);
    }

    /// Given a decision taken in March, so the coming 30 June is the one of the same year
    /// When a contract ending on that 30 June is counted
    /// Then it is leaving, as it is when the decision is taken in August; and one ending a year
    ///      later stays
    #[test]
    fn the_coming_30_june_is_this_years_until_it_has_passed() {
        let mut game = club_with([2, 5, 5, 3]);
        game.clock.current_date = Day::from_ymd(2027, 3, 1).unwrap().noon();
        set_contract_end(&mut game, "Goalkeeper0", Some("2027-06-30"));
        set_contract_end(&mut game, "Goalkeeper1", Some("2028-06-30"));

        assert_eq!(senior_counts_staying(&game, "club", None)[0], 1);
    }

    /// Given dates a save keeps unpadded ("2027-6-30"), which sort after the padded one as text
    /// When the seniors who will still be there are counted
    /// Then the unpadded date of this 30 June is leaving and the unpadded date of the next 1 July
    ///      stays, as their padded forms would
    #[test]
    fn a_contract_end_a_save_keeps_unpadded_is_read_as_a_date_not_as_text() {
        let mut game = club_with([4, 5, 5, 3]);
        set_contract_end(&mut game, "Goalkeeper0", Some("2027-6-30"));
        set_contract_end(&mut game, "Goalkeeper1", Some("2027-7-1"));
        set_contract_end(&mut game, "Goalkeeper2", Some("2029-6-30"));
        set_contract_end(&mut game, "Goalkeeper3", Some("not a date"));

        assert_eq!(senior_counts_staying(&game, "club", None)[0], 3);
    }

    fn out_on_loan(game: &mut Game, id: &str, loan_ends: &str) {
        let keeper = game.players.iter_mut().find(|p| p.id == id).unwrap();
        keeper.team_id = Some("borrower".to_string());
        keeper.active_loan = Some(domain::player::ActiveLoan {
            parent_team_id: "club".to_string(),
            loan_team_id: "borrower".to_string(),
            start_date: "2026-07-01".to_string(),
            end_date: loan_ends.to_string(),
            wage_contribution_pct: 100,
            buy_option_fee: None,
            loan_start_minutes: 0,
            loan_start_appearances: 0,
            development_reported_minutes: 0,
            development_reported_appearances: 0,
        });
    }

    /// Given a keeper of the club out on loan until the end of this season, his own contract running
    ///       on for years
    /// When the seniors who will still be there are counted
    /// Then he is one of them: he is back with the club when the loan ends
    #[test]
    fn a_keeper_out_on_loan_who_comes_back_this_season_is_one_who_will_be_there() {
        let mut game = club_with([2, 5, 5, 3]);
        out_on_loan(&mut game, "Goalkeeper0", ENDS_THIS_SEASON);
        set_contract_end(&mut game, "Goalkeeper0", Some(ENDS_LATER));

        assert_eq!(senior_counts_staying(&game, "club", None)[0], 2);
    }

    /// Given the same keeper out on loan for another year
    /// When the seniors who will still be there are counted
    /// Then he is not one of them: he is still out when the season ends
    #[test]
    fn a_keeper_out_on_loan_for_another_year_is_not_one_who_will_be_there() {
        let mut game = club_with([2, 5, 5, 3]);
        out_on_loan(&mut game, "Goalkeeper0", "2028-06-30");
        set_contract_end(&mut game, "Goalkeeper0", Some(ENDS_LATER));

        assert_eq!(senior_counts_staying(&game, "club", None)[0], 1);
    }

    /// Given the same keeper back from loan this season but with his own contract ending with it
    /// When the seniors who will still be there are counted
    /// Then he is not one of them: he is gone
    #[test]
    fn a_loaned_out_keeper_whose_own_contract_ends_this_season_is_not_one_who_will_be_there() {
        let mut game = club_with([2, 5, 5, 3]);
        out_on_loan(&mut game, "Goalkeeper0", ENDS_THIS_SEASON);
        set_contract_end(&mut game, "Goalkeeper0", Some(ENDS_THIS_SEASON));

        assert_eq!(senior_counts_staying(&game, "club", None)[0], 1);
    }

    /// Given one keeper out on loan who comes back this season on a long contract, and one keeper
    ///       who stays, the floor being two
    /// When the club is asked whether it needs the loanee, whose renewal is asked about
    /// Then it does: he is counted once, as the second of two, and not again as a newcomer
    #[test]
    fn a_returning_loanee_whose_renewal_is_asked_about_is_counted_once() {
        let mut game = club_with([2, 5, 5, 3]);
        out_on_loan(&mut game, "Goalkeeper0", ENDS_THIS_SEASON);
        set_contract_end(&mut game, "Goalkeeper0", Some(ENDS_LATER));
        set_contract_end(&mut game, "Goalkeeper1", Some(ENDS_LATER));
        let loanee = game
            .players
            .iter()
            .find(|p| p.id == "Goalkeeper0")
            .unwrap()
            .clone();

        assert!(club_needs_him_for_the_floor(&game, "club", &loanee));
    }

    /// On 30 June, contracts of the day: this season is still this year's, so one ending that day
    /// leaves and one ending the next day stays.
    #[test]
    fn on_30_june_the_season_that_ends_that_day_is_the_one_asked_about() {
        let mut game = club_with([2, 5, 5, 3]);
        game.clock.current_date = Day::from_ymd(2027, 6, 30).unwrap().noon();
        set_contract_end(&mut game, "Goalkeeper0", Some("2027-06-30"));
        set_contract_end(&mut game, "Goalkeeper1", Some("2027-07-01"));

        assert_eq!(senior_counts_staying(&game, "club", None)[0], 1);
    }

    /// On 1 July, the next day: the coming 30 June is a year away, so a contract ending on the
    /// 30 June that has just passed or on the coming one leaves, and one ending the day after stays.
    #[test]
    fn on_1_july_the_season_asked_about_is_the_next_one() {
        let mut game = club_with([3, 5, 5, 3]);
        game.clock.current_date = Day::from_ymd(2027, 7, 1).unwrap().noon();
        set_contract_end(&mut game, "Goalkeeper0", Some("2027-06-30"));
        set_contract_end(&mut game, "Goalkeeper1", Some("2028-06-30"));
        set_contract_end(&mut game, "Goalkeeper2", Some("2028-07-01"));

        assert_eq!(senior_counts_staying(&game, "club", None)[0], 1);
    }

    /// Given four keepers whose contracts all end this season
    /// When the club is asked whether it needs each, as each is renewed in turn
    /// Then the first and the second are needed, and the third is not: two are the floor
    #[test]
    fn a_club_needs_as_many_expiring_keepers_as_the_floor_asks_for_and_no_more() {
        let mut game = club_with([4, 5, 5, 3]);
        for id in ["Goalkeeper0", "Goalkeeper1", "Goalkeeper2", "Goalkeeper3"] {
            set_contract_end(&mut game, id, Some(ENDS_THIS_SEASON));
        }
        let needs = |game: &Game, id: &str| {
            let keeper = game.players.iter().find(|p| p.id == id).unwrap();
            club_needs_him_for_the_floor(game, "club", keeper)
        };

        assert!(needs(&game, "Goalkeeper0"), "none stays: he is needed");
        set_contract_end(&mut game, "Goalkeeper0", Some(ENDS_LATER));
        assert!(
            needs(&game, "Goalkeeper1"),
            "one stays: the second is needed"
        );
        set_contract_end(&mut game, "Goalkeeper1", Some(ENDS_LATER));
        assert!(
            !needs(&game, "Goalkeeper2"),
            "two stay: the floor is met, the third is not needed"
        );
    }

    /// Given a club one keeper short of the floor's two, with an academy keeper registered to it
    /// When the club is asked whether it needs the academy keeper
    /// Then it does not: an academy player holds up no floor, however short his group is
    #[test]
    fn an_academy_player_is_never_needed_for_the_floor_however_short_his_group_is() {
        let mut game = club_with([1, 5, 5, 3]);
        game.players
            .push(academy_player("academy_keeper", Position::Goalkeeper));
        let youngster = game.players.last().unwrap().clone();

        assert!(!club_needs_him_for_the_floor(&game, "club", &youngster));
    }

    /// A club every kind of player stands in: keepers whose contracts end this season, one back
    /// from a loan, one out on a loan that runs on, an unpadded date, an unreadable one, an
    /// academy keeper, a free agent in each of two groups and a player of another club.
    fn club_of_every_kind(per_group: [usize; 4]) -> Game {
        let mut game = club_with(per_group);
        set_contract_end(&mut game, "Goalkeeper0", Some(ENDS_THIS_SEASON));
        if per_group[0] > 1 {
            out_on_loan(&mut game, "Goalkeeper1", ENDS_THIS_SEASON);
            set_contract_end(&mut game, "Goalkeeper1", Some(ENDS_LATER));
        }
        if per_group[0] > 2 {
            out_on_loan(&mut game, "Goalkeeper2", "2028-06-30");
        }
        if per_group[1] > 1 {
            set_contract_end(&mut game, "Defender0", Some("2027-6-30"));
            set_contract_end(&mut game, "Defender1", Some("not a date"));
        }
        game.players
            .push(academy_player("academy_keeper", Position::Goalkeeper));
        game.players
            .push(free_agent("free_keeper", Position::Goalkeeper, 60));
        game.players
            .push(free_agent("free_forward", Position::Forward, 60));
        let mut rival = player("rival_keeper", Some("rival"), Position::Goalkeeper);
        rival.stage_contract_end(Some(ENDS_LATER.to_string()));
        game.players.push(rival);
        game
    }

    /// Given clubs of every shape, short, at the floor and sound, each with every kind of player
    ///       around it
    /// When the club's seniors who stay are found once and each player is asked about
    /// Then every answer is the one [`club_needs_him_for_the_floor`] gives, scanning the world
    ///      for him alone, and both answers occur
    #[test]
    fn asking_about_a_whole_sweep_from_one_count_gives_the_answers_of_asking_one_at_a_time() {
        let mut answers = std::collections::HashSet::new();
        for shape in [[1, 5, 5, 3], [2, 5, 5, 3], [3, 5, 5, 3], [4, 6, 6, 4]] {
            let game = club_of_every_kind(shape);
            let books = crate::club_books::ClubBooks::of(&game);
            let staying = StayingSeniors::of(&game, "club", books.club("club"));
            for player in &game.players {
                let one_at_a_time = club_needs_him_for_the_floor(&game, "club", player);
                assert_eq!(
                    staying.club_needs_him("club", player),
                    one_at_a_time,
                    "{} in a club of {shape:?}",
                    player.id
                );
                answers.insert(one_at_a_time);
            }
        }
        assert_eq!(answers.len(), 2, "both answers are given somewhere");
    }

    // --- The wage waiver's question --------------------------------------------

    /// Given a club at the floor in seniors, a senior keeper is needed for it
    /// and an academy player never is — so only the senior can have the board's
    /// wage policy waived for him.
    #[test]
    fn a_youth_renewal_gets_no_floor_waiver() {
        let mut game = club_with(SOUND);
        game.players
            .push(academy_player("academy_keeper", Position::Goalkeeper));
        let keeper = game.players[0].clone();
        let youngster = game.players.last().unwrap().clone();
        assert!(club_needs_him_for_the_floor(&game, "club", &keeper));
        assert!(!club_needs_him_for_the_floor(&game, "club", &youngster));
    }

    /// A free agent is needed when the club is short where he plays, and not
    /// when it is sound.
    #[test]
    fn a_free_agent_is_needed_only_where_the_club_is_short() {
        let game = club_with([1, 5, 5, 4]);
        assert!(club_needs_him_for_the_floor(
            &game,
            "club",
            &free_agent("keeper", Position::Goalkeeper, 60)
        ));
        assert!(!club_needs_him_for_the_floor(
            &game,
            "club",
            &free_agent("forward", Position::Forward, 60)
        ));
    }

    // --- The emergency top-up ----------------------------------------------------

    /// Given the user's club one keeper short with an academy keeper and a better
    /// free-agent keeper, the academy keeper is promoted and the free agent left alone:
    /// which of them is worth more to the club is the manager's call.
    #[test]
    fn the_users_short_club_promotes_its_own_youth_first() {
        let mut game = users_club_with([1, 5, 5, 4]);
        game.players
            .push(academy_player("academy_keeper", Position::Goalkeeper));
        game.players
            .push(free_agent("free_keeper", Position::Goalkeeper, 90));

        let top_up = restore_minimum_squad(&mut game, "club");

        assert_eq!(top_up.promoted, vec!["academy_keeper".to_string()]);
        assert!(top_up.signed.is_empty());
        assert_eq!(role_of(&game, "academy_keeper"), SquadRole::Senior);
        assert_eq!(team_of(&game, "free_keeper"), None);
        assert!(squad_shortfall(&game, "club").is_empty());
    }

    /// Given a club one keeper short, no academy keeper, several free agents
    /// and no money at all
    /// When the club restores its minimum squad
    /// Then the best keeper signs until 30 June 2029 and the balance stays negative.
    #[test]
    fn a_short_club_with_no_youth_signs_a_free_agent_even_in_debt() {
        let mut game = club_with([1, 5, 5, 4]);
        game.teams[0].finance = -1_000_000;
        game.players
            .push(free_agent("weak_keeper", Position::Goalkeeper, 55));
        game.players
            .push(free_agent("good_keeper", Position::Goalkeeper, 70));
        game.players
            .push(free_agent("forward", Position::Forward, 80));

        let top_up = restore_minimum_squad(&mut game, "club");

        assert_eq!(top_up.signed, vec!["good_keeper".to_string()]);
        let keeper = game.players.iter().find(|p| p.id == "good_keeper").unwrap();
        assert_eq!(keeper.team_id.as_deref(), Some("club"));
        assert_eq!(keeper.contract_end(), Some("2029-06-30"));
        assert!(keeper.wage() > 0, "signed on no wage");
        assert_eq!(team_of(&game, "forward"), None);
        assert_eq!(
            game.teams[0].finance, -1_000_000,
            "money appeared from nowhere"
        );
    }

    #[test]
    fn an_archived_retiree_is_never_signed() {
        let mut game = club_with([1, 5, 5, 4]);
        let mut retired = free_agent("retired_keeper", Position::Goalkeeper, 90);
        retired.retired = true;
        game.retired_players
            .push(domain::retired_player::RetiredPlayer::from_player(
                &retired,
                "2040-06-30",
                2040,
            ));

        let top_up = restore_minimum_squad(&mut game, "club");

        assert!(top_up.brought_in().is_empty());
        assert_eq!(top_up.unfilled, vec![(GK, 1)]);
        assert!(game.players.iter().all(|p| p.id != "retired_keeper"));
    }

    /// Given a club a keeper short, and a retired keeper left on the roster with no club (no path
    ///       leaves him there today: retiring archives him at once, and every load and world build
    ///       archives any it finds)
    /// When the club tops up its squad
    /// Then he is not signed: a retiree is never a free agent, wherever he is kept
    #[test]
    fn a_retiree_left_on_the_roster_is_never_signed() {
        let mut game = club_with([1, 5, 5, 4]);
        let mut retired = free_agent("retired_keeper", Position::Goalkeeper, 90);
        retired.retired = true;
        game.players.push(retired);

        let top_up = restore_minimum_squad(&mut game, "club");

        assert!(top_up.brought_in().is_empty());
        assert_eq!(top_up.unfilled, vec![(GK, 1)]);
        assert_eq!(team_of(&game, "retired_keeper"), None);
    }

    /// Given a club of nobody, no academy and no free agents, nobody is
    /// signed, promoted or created, and the whole gap is returned.
    #[test]
    fn a_short_club_never_gets_a_generated_player() {
        let mut game = club_with([0, 0, 0, 0]);
        let players_before = game.players.len();

        let top_up = restore_minimum_squad(&mut game, "club");

        assert_eq!(game.players.len(), players_before, "a player was created");
        assert!(top_up.brought_in().is_empty());
        assert_eq!(top_up.unfilled, squad_shortfall(&game, "club"));
    }

    /// Given groups below their target by different amounts, and two with the
    /// same room to spare, the ordering puts the deepest shortfall first, then
    /// the least to spare, and keeps group order on a tie.
    #[test]
    fn the_thinnest_group_is_the_one_furthest_below_its_target() {
        assert_eq!(
            thinnest_first([1, 1, 5, 3], [2, 4, 4, 2]),
            vec![
                Position::Defender,
                Position::Goalkeeper,
                Position::Midfielder,
                Position::Forward,
            ]
        );
    }

    /// Given fourteen seniors at 2/4/6/2 and academy players in defence,
    /// midfield and attack, one is promoted from the thinnest group with an
    /// academy player — defence, before midfield's two to spare.
    #[test]
    fn a_club_short_overall_is_filled_from_the_thinnest_group() {
        let mut game = club_with([2, 4, 6, 2]);
        game.players
            .push(academy_player("academy_mid", Position::Midfielder));
        game.players
            .push(academy_player("academy_def", Position::Defender));

        let top_up = restore_minimum_squad(&mut game, "club");

        assert_eq!(top_up.promoted, vec!["academy_def".to_string()]);
        assert!(squad_shortfall(&game, "club").is_empty());
    }

    /// Given thirteen seniors at 2/4/4/3, two free keepers and two free defenders
    /// When the club restores its minimum squad
    /// Then it signs one of each: with the first signed, his group is no longer the thinnest
    #[test]
    fn each_place_goes_to_the_group_that_is_thinnest_by_then() {
        let mut game = club_with([2, 4, 4, 3]);
        for (id, group) in [
            ("keeper_a", Position::Goalkeeper),
            ("keeper_b", Position::Goalkeeper),
            ("defender_a", Position::Defender),
            ("defender_b", Position::Defender),
        ] {
            game.players.push(free_agent(id, group, 60));
        }

        let top_up = restore_minimum_squad(&mut game, "club");

        assert_eq!(top_up.signed, ["keeper_a", "defender_a"]);
    }

    #[test]
    fn a_sound_club_brings_in_nobody() {
        let mut game = club_with(SOUND);
        game.players
            .push(free_agent("keeper", Position::Goalkeeper, 90));
        assert_eq!(restore_minimum_squad(&mut game, "club"), TopUp::default());
        assert!(game.squad_floor_top_ups.is_empty());
    }

    #[test]
    fn a_top_up_is_recorded() {
        let mut game = club_with([1, 5, 5, 4]);
        restore_minimum_squad(&mut game, "club");
        assert_eq!(
            game.squad_floor_top_ups,
            vec![SquadFloorTopUp {
                date: "2026-08-01".to_string(),
                team_id: "club".to_string(),
                short: vec![(GK, 1)],
                unfilled: vec![(GK, 1)],
            }]
        );
    }

    /// Given two clubs with different squads and a free agent, When both are counted together,
    /// Then each gets the count it would get alone and the free agent counts for neither.
    #[test]
    fn two_clubs_are_counted_in_one_pass_as_each_is_counted_alone() {
        let mut game = club_with([1, 5, 5, 4]);
        for (index, position) in [Position::Goalkeeper, Position::Forward, Position::Forward]
            .into_iter()
            .enumerate()
        {
            game.players
                .push(player(&format!("rival_{index}"), Some("rival"), position));
        }
        game.players
            .push(free_agent("loose", Position::Goalkeeper, 60));

        let (club, rival) = senior_counts_of_two(&game, "club", "rival");

        assert_eq!(club, senior_counts(&game, "club"));
        assert_eq!(club, [1, 5, 5, 4]);
        assert_eq!(rival, senior_counts(&game, "rival"));
        assert_eq!(rival, [1, 0, 0, 2]);
    }

    // --- The daily check -------------------------------------------------------

    #[test]
    fn the_daily_check_tops_up_an_ai_club_and_only_warns_the_player() {
        let mut game = users_club_with([1, 5, 5, 3]);
        game.teams.push(Team::new(
            "rival".to_string(),
            "Rival".to_string(),
            "RIV".to_string(),
            "England".to_string(),
            "Leeds".to_string(),
            "Park".to_string(),
            10_000,
        ));
        free_agent_pool(&mut game);
        game.players
            .push(free_agent("spare_keeper", Position::Goalkeeper, 50));

        keep_squads_at_the_floor(&mut game);

        assert!(
            squad_shortfall(&game, "rival").is_empty(),
            "the AI club was left short"
        );
        assert_eq!(
            squad_shortfall(&game, "club"),
            vec![(GK, 1)],
            "players were brought in for the player's club without asking"
        );
        assert_eq!(body_keys(&game), vec!["be.msg.squadBelowFloor.body"]);
        let warning = &game.messages[0].i18n_params;
        assert_eq!(
            warning.get("group").map(String::as_str),
            Some("common.positionGroups.Goalkeeper")
        );
        assert_eq!(warning.get("have").map(String::as_str), Some("1"));
        assert_eq!(warning.get("floor").map(String::as_str), Some("2"));
    }

    /// Given the player's club at fourteen seniors, every group at its minimum,
    /// the warning is the overall one, naming fourteen of fifteen.
    #[test]
    fn the_player_is_warned_when_the_squad_is_below_fifteen() {
        let mut game = users_club_with([2, 4, 6, 2]);

        keep_squads_at_the_floor(&mut game);

        assert_eq!(body_keys(&game), vec!["be.msg.squadBelowFloor.totalBody"]);
        let warning = &game.messages[0].i18n_params;
        assert_eq!(warning.get("have").map(String::as_str), Some("14"));
        assert_eq!(warning.get("floor").map(String::as_str), Some("15"));
    }

    /// A shortfall that lasts is one warning, not one a day; the same shortage
    /// getting worse is news again.
    #[test]
    fn the_player_is_warned_once_until_the_shortfall_gets_worse() {
        let mut game = users_club_with([1, 5, 5, 4]);
        keep_squads_at_the_floor(&mut game);
        game.clock.advance_days(1);
        keep_squads_at_the_floor(&mut game);
        assert_eq!(game.messages.len(), 1);

        game.messages.clear();
        game.players.retain(|player| player.id != "Goalkeeper0");
        keep_squads_at_the_floor(&mut game);
        assert!(
            game.messages
                .iter()
                .any(|m| m.i18n_params.get("have").map(String::as_str) == Some("0")),
            "a worse shortfall went unreported"
        );
    }

    // --- Whose turn it is ---------------------------------------------------------

    fn load_the_save(game: &mut Game) {
        repair_squads_on_load(game);
    }

    /// Given two clubs one keeper below the floor and one free keeper, listed one way and the other
    /// When the floor is checked on each of twenty days
    /// Then the same club gets him
    #[test]
    fn moving_a_club_in_the_list_changes_no_signing_in_the_daily_check() {
        assert_list_order_changes_no_signing(
            &two_clubs_with_keepers(1),
            DAILY,
            keep_squads_at_the_floor,
        );
    }

    /// Given two clubs one keeper below the floor and one free keeper, in one save
    /// When the floor is checked twice on each of twenty days
    /// Then the same club gets him both times
    #[test]
    fn replaying_a_day_repeats_the_signings_in_the_daily_check() {
        assert_replaying_repeats_the_signings(
            &two_clubs_with_keepers(1),
            DAILY,
            keep_squads_at_the_floor,
        );
    }

    /// Given two clubs one keeper below the floor and one free keeper
    /// When the floor is checked on each of twenty days
    /// Then each club comes first, and gets him, at least once
    #[test]
    fn each_club_gets_the_first_turn_some_day_in_the_daily_check() {
        assert_each_club_signs_him_some_day(
            &two_clubs_with_keepers(1),
            DAILY,
            keep_squads_at_the_floor,
        );
    }

    /// Given two clubs one keeper below the floor and one free keeper, listed one way and the other
    /// When the save is loaded on each of twenty days
    /// Then the same club gets him
    #[test]
    fn moving_a_club_in_the_list_changes_no_signing_on_load() {
        assert_list_order_changes_no_signing(&two_clubs_with_keepers(1), DAILY, load_the_save);
    }

    /// Given two clubs one keeper below the floor and one free keeper, in one save
    /// When the save is loaded twice on each of twenty days
    /// Then the same club gets him both times
    #[test]
    fn replaying_a_day_repeats_the_signings_on_load() {
        assert_replaying_repeats_the_signings(&two_clubs_with_keepers(1), DAILY, load_the_save);
    }

    /// Given two clubs one keeper below the floor and one free keeper
    /// When the save is loaded on each of twenty days
    /// Then each club comes first, and gets him, at least once
    #[test]
    fn each_club_gets_the_first_turn_some_day_on_load() {
        assert_each_club_signs_him_some_day(&two_clubs_with_keepers(1), DAILY, load_the_save);
    }

    // --- The warning follows the shortfall (#787) ----------------------------------

    fn bodies_of_warnings(game: &Game) -> usize {
        game.messages
            .iter()
            .filter(|m| m.id.starts_with("squad_below_floor_"))
            .count()
    }

    /// Given the player's club meets the floor, then loses its keeper
    /// When the day runs
    /// Then one warning names the shortfall; before the loss there was none.
    #[test]
    fn entering_the_below_floor_state_warns() {
        let mut game = users_club_with(SOUND);
        keep_squads_at_the_floor(&mut game);
        assert_eq!(bodies_of_warnings(&game), 0);

        game.players
            .retain(|p| p.id != "Goalkeeper0" && p.id != "Goalkeeper1");
        keep_squads_at_the_floor(&mut game);

        assert_eq!(bodies_of_warnings(&game), 1);
    }

    /// Given a club short of a keeper and warned
    /// When its defence also falls short
    /// Then only the new shortage is announced, not the keeper again.
    #[test]
    fn a_changed_shortfall_warns_about_what_changed() {
        let mut game = users_club_with([1, 5, 5, 4]);
        keep_squads_at_the_floor(&mut game);
        game.messages.clear();

        game.players
            .retain(|p| p.id != "Defender0" && p.id != "Defender1");
        keep_squads_at_the_floor(&mut game);

        assert_eq!(game.messages.len(), 1, "{:?}", body_keys(&game));
        assert_eq!(
            game.messages[0]
                .i18n_params
                .get("group")
                .map(String::as_str),
            Some("common.positionGroups.Defender")
        );
    }

    /// Given a club short in a shape it was already warned about, which then recovers
    /// When it falls short in that same shape again within the same season
    /// Then it is warned again: the earlier warning belonged to an earlier shortfall.
    #[test]
    fn returning_to_an_earlier_shape_warns_again() {
        let mut game = users_club_with([1, 5, 5, 4]);
        keep_squads_at_the_floor(&mut game);
        assert_eq!(bodies_of_warnings(&game), 1);

        game.players
            .push(player("keeper_back", Some("club"), Position::Goalkeeper));
        game.clock.advance_days(1);
        keep_squads_at_the_floor(&mut game);
        assert_eq!(bodies_of_warnings(&game), 1, "recovering is not a warning");

        game.players.retain(|p| p.id != "keeper_back");
        game.clock.advance_days(1);
        keep_squads_at_the_floor(&mut game);
        assert_eq!(bodies_of_warnings(&game), 2);
    }

    /// Given a club short and warned
    /// When days pass with the same shortfall
    /// Then nothing more is sent.
    #[test]
    fn an_unchanged_shortfall_is_not_repeated() {
        let mut game = users_club_with([1, 5, 5, 4]);
        for _ in 0..5 {
            keep_squads_at_the_floor(&mut game);
            game.clock.advance_days(1);
        }
        assert_eq!(bodies_of_warnings(&game), 1);
    }

    /// Given a warning the player deleted
    /// When the same shortfall persists
    /// Then it is not sent again.
    #[test]
    fn a_deleted_warning_is_not_resent_for_the_same_shortfall() {
        let mut game = users_club_with([1, 5, 5, 4]);
        keep_squads_at_the_floor(&mut game);
        game.messages.clear();

        game.clock.advance_days(1);
        keep_squads_at_the_floor(&mut game);

        assert!(game.messages.is_empty());
    }

    /// Given a club still short in the same shape when a new season begins
    /// When the day runs
    /// Then the player is reminded once for the new season.
    #[test]
    fn a_new_season_reminds_once() {
        let mut game = users_club_with([1, 5, 5, 4]);
        keep_squads_at_the_floor(&mut game);
        game.clock.advance_days(365);
        keep_squads_at_the_floor(&mut game);
        keep_squads_at_the_floor(&mut game);
        assert_eq!(bodies_of_warnings(&game), 2);
    }

    fn kick_off(game: &mut Game, team_id: &str) {
        let seniors = senior_counts(game, team_id);
        let _ = ready_for_kick_off(game, team_id, seniors);
    }

    // --- Kick-off -----------------------------------------------------------------

    /// Given the player's club with no keeper, one academy keeper and one
    /// free-agent keeper, both come in — the academy keeper first — and the
    /// message names both.
    #[test]
    fn the_players_kick_off_top_up_names_who_was_brought_in() {
        let mut game = users_club_with([0, 5, 5, 5]);
        game.players
            .push(academy_player("academy_keeper", Position::Goalkeeper));
        game.players
            .push(free_agent("free_keeper", Position::Goalkeeper, 70));

        kick_off(&mut game, "club");

        assert!(squad_shortfall(&game, "club").is_empty());
        assert_eq!(body_keys(&game), vec!["be.msg.squadToppedUp.body"]);
        assert_eq!(
            game.messages[0]
                .i18n_params
                .get("players")
                .map(String::as_str),
            Some("academy_keeper, free_keeper")
        );
    }

    /// Eleven seniors and a keeper can play. Short of the floor is a reason to
    /// warn, not to bring someone in on the manager's behalf.
    #[test]
    fn at_kick_off_a_players_club_that_can_field_a_side_is_left_to_its_manager() {
        let mut game = users_club_with([1, 5, 5, 3]);
        game.players
            .push(free_agent("keeper", Position::Goalkeeper, 70));

        kick_off(&mut game, "club");

        assert!(game.messages.is_empty());
        assert_eq!(team_of(&game, "keeper"), None);
    }

    /// Ten seniors, one short of a side, with a market to fill from.
    #[test]
    fn at_kick_off_a_players_club_of_ten_is_topped_up() {
        let mut game = users_club_with([1, 4, 4, 1]);
        free_agent_pool(&mut game);

        kick_off(&mut game, "club");

        assert!(squad_shortfall(&game, "club").is_empty());
        assert_eq!(body_keys(&game), vec!["be.msg.squadToppedUp.body"]);
    }

    /// Given the player's club with no keeper, no academy keeper and no free
    /// agent anywhere, kick-off says, translated, that nobody could be found.
    #[test]
    fn the_players_club_is_told_when_it_cannot_be_filled() {
        let mut game = users_club_with([0, 5, 5, 5]);

        kick_off(&mut game, "club");

        assert_eq!(body_keys(&game), vec!["be.msg.squadCannotBeFilled.body"]);
        assert_eq!(
            game.messages[0]
                .i18n_params
                .get("group")
                .map(String::as_str),
            Some("common.positionGroups.Goalkeeper")
        );
    }

    #[test]
    fn at_kick_off_an_ai_club_is_topped_up_without_a_message() {
        let mut game = club_with([0, 0, 0, 0]);
        free_agent_pool(&mut game);
        kick_off(&mut game, "club");
        assert!(squad_shortfall(&game, "club").is_empty());
        assert!(game.messages.is_empty());
    }

    #[test]
    fn at_kick_off_a_sound_club_is_left_alone() {
        let mut game = users_club_with(SOUND);
        game.players
            .push(free_agent("keeper", Position::Goalkeeper, 70));
        kick_off(&mut game, "club");
        assert!(game.messages.is_empty());
        assert_eq!(team_of(&game, "keeper"), None);
    }

    // --- Load repair -------------------------------------------------------------

    fn with_fixture_on(game: &mut Game, date: &str) {
        let teams = vec!["club".to_string(), "rival".to_string()];
        let mut league =
            domain::league::League::new("league".to_string(), "League".to_string(), 2026, &teams);
        league.fixtures.push(domain::league::Fixture {
            postponement: None,
            id: "fixture".to_string(),
            competition_id: "league".to_string(),
            matchday: 1,
            date: date.to_string(),
            home_team_id: "club".to_string(),
            away_team_id: "rival".to_string(),
            competition: domain::league::FixtureCompetition::League,
            status: domain::league::FixtureStatus::Scheduled,
            result: None,
        });
        game.league = Some(league);
    }

    /// On load, the player hears about a short squad — unless the club plays
    /// today, when the warning would come with no time to act and kick-off
    /// sends its own message instead.
    #[test]
    fn load_repair_warns_the_player_unless_the_club_plays_today() {
        let mut quiet_day = users_club_with([1, 5, 5, 4]);
        with_fixture_on(&mut quiet_day, "2026-08-08");
        assert!(repair_squads_on_load(&mut quiet_day));
        assert_eq!(quiet_day.messages.len(), 1);
        assert!(!squad_shortfall(&quiet_day, "club").is_empty());

        let mut matchday = users_club_with([1, 5, 5, 4]);
        with_fixture_on(&mut matchday, "2026-08-01");
        assert!(!repair_squads_on_load(&mut matchday), "nothing was changed");
        assert!(matchday.messages.is_empty());
        assert!(!squad_shortfall(&matchday, "club").is_empty());
    }

    /// Given a save whose only short club is the player's, already warned,
    /// when it is loaded again, the repair reports no change — so the save is
    /// not rewritten on every load.
    #[test]
    fn load_repair_does_not_rewrite_a_save_it_did_not_change() {
        let mut game = users_club_with([1, 5, 5, 4]);
        assert!(repair_squads_on_load(&mut game), "the first load warns");
        assert!(
            !repair_squads_on_load(&mut game),
            "a second load changed nothing"
        );
    }

    /// Given an AI club with no keeper and nobody anywhere to bring in, loading
    /// changes nothing — so the save is not rewritten for a gap it cannot fill.
    #[test]
    fn load_repair_reports_no_change_when_nobody_could_be_brought_in() {
        let mut game = club_with([0, 5, 5, 5]);
        assert!(!repair_squads_on_load(&mut game));
    }

    #[test]
    fn load_repair_tops_up_ai_clubs_and_reports_nothing_to_do_when_all_are_sound() {
        let mut game = club_with([0, 5, 5, 5]);
        free_agent_pool(&mut game);
        assert!(repair_squads_on_load(&mut game));
        assert!(squad_shortfall(&game, "club").is_empty());
        assert!(
            !repair_squads_on_load(&mut game),
            "a sound world was rewritten"
        );
    }
}
