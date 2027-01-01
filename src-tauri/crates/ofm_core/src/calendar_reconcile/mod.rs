//! The calendar sweep: given every competition, say which unplayed fixtures must move so that no
//! club plays twice inside the rest window, and where they go.
//!
//! Fixtures are settled by layer, highest first (continental, then cups, then league, then
//! friendlies). A fixture keeps its date when that date is legal and otherwise moves forward, alone,
//! to the earliest legal date. Nothing already settled is ever evicted, so one move never causes
//! another, and the result is the same whatever order the competitions arrive in.

mod shadows;
#[cfg(test)]
mod tests;

use crate::calendar_booking::{Booking, Layer, Occupancy, rest_horizon};
use crate::knockout_dates::candidate_days;
use domain::date::Day;
use domain::edition_archive::CompletedEdition;
use domain::league::{Fixture, FixtureStatus, League, Postponement, RescheduleReason};
use std::collections::{BTreeSet, HashMap};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Move {
    pub competition_id: String,
    pub fixture_id: String,
    pub home_team_id: String,
    pub away_team_id: String,
    pub from: Day,
    pub to: Day,
    pub reason: RescheduleReason,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Plan {
    pub moves: Vec<Move>,
    /// Friendlies that clash are dropped rather than moved: they are filler.
    pub dropped_friendlies: Vec<(String, String)>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ReconcileError {
    UnreadableDate {
        competition_id: String,
        fixture_id: String,
    },
    /// No legal date inside the search cap. By the rulings this cannot happen: it is a bug.
    SearchCapExceeded {
        competition_id: String,
        fixture_id: String,
    },
}

struct Item<'a> {
    competition: &'a League,
    fixture: &'a Fixture,
    date: Day,
    layer: Layer,
    movable: bool,
    /// Index of the fixture's knockout round in its competition, 0 outside a bracket.
    round: usize,
    /// Where the fixture sorts among its competition's: a knockout match is never earlier than the
    /// latest match of any round before it, so a feeding round authored after its successor
    /// still settles first.
    settle_on: Day,
}

impl<'a> Item<'a> {
    fn key(&self) -> (&'a str, &'a str) {
        (&self.competition.id, &self.fixture.id)
    }
}

fn collect_items<'a>(
    competitions: &'a [League],
    rounds: &HashMap<(&str, &str), usize>,
    today: Day,
) -> Result<Vec<Item<'a>>, ReconcileError> {
    let mut items = Vec::new();
    // History further back than the rest window cannot touch anything that may still move, which
    // is all dated after `today`; only a bracket's fixtures are kept, because a later round waits
    // for the last match of the round that feeds it.
    let horizon = rest_horizon(today);
    for competition in competitions {
        for fixture in &competition.fixtures {
            let layer = Layer::of(&fixture.competition);
            if layer == Layer::International {
                continue;
            }
            let date = Day::parse_lenient(&fixture.date).ok_or_else(|| {
                ReconcileError::UnreadableDate {
                    competition_id: competition.id.clone(),
                    fixture_id: fixture.id.clone(),
                }
            })?;
            let movable = fixture.status == FixtureStatus::Scheduled && date > today;
            if !movable
                && date < horizon
                && !rounds.contains_key(&(competition.id.as_str(), fixture.id.as_str()))
            {
                continue;
            }
            items.push(Item {
                competition,
                fixture,
                date,
                layer,
                movable,
                round: rounds
                    .get(&(competition.id.as_str(), fixture.id.as_str()))
                    .copied()
                    .unwrap_or(0),
                settle_on: date,
            });
        }
    }
    let latest_per_round = latest_date_per_round(&items, rounds);
    for item in &mut items {
        if let Some(&round) = rounds.get(&item.key()) {
            let earlier_rounds = latest_per_round
                .get(item.competition.id.as_str())
                .map_or(&[][..], |dates| &dates[..round.min(dates.len())]);
            item.settle_on = earlier_rounds
                .iter()
                .flatten()
                .copied()
                .fold(item.date, Day::max);
        }
    }
    items.sort_by(|a, b| {
        (
            a.movable,
            std::cmp::Reverse(a.layer),
            a.competition.priority,
            a.settle_on,
            a.round,
            a.date,
            a.key(),
        )
            .cmp(&(
                b.movable,
                std::cmp::Reverse(b.layer),
                b.competition.priority,
                b.settle_on,
                b.round,
                b.date,
                b.key(),
            ))
    });
    Ok(items)
}

/// The latest authored date of each knockout round of each competition, by round index.
fn latest_date_per_round<'a>(
    items: &[Item<'a>],
    rounds: &HashMap<(&str, &str), usize>,
) -> HashMap<&'a str, Vec<Option<Day>>> {
    let mut latest: HashMap<&str, Vec<Option<Day>>> = HashMap::new();
    for item in items {
        let Some(&round) = rounds.get(&item.key()) else {
            continue;
        };
        let per_round = latest.entry(item.competition.id.as_str()).or_default();
        if per_round.len() <= round {
            per_round.resize(round + 1, None);
        }
        per_round[round] = per_round[round].max(Some(item.date));
    }
    latest
}

/// Index of each knockout fixture's round within its competition.
pub(crate) fn round_index(competitions: &[League]) -> HashMap<(&str, &str), usize> {
    let mut rounds = HashMap::new();
    for competition in competitions {
        for (index, round) in competition.knockout_rounds.iter().enumerate() {
            for fixture_id in &round.fixture_ids {
                rounds.insert((competition.id.as_str(), fixture_id.as_str()), index);
            }
        }
    }
    rounds
}

struct Settling<'a> {
    occupancy: Occupancy<'a>,
    settled: HashMap<(&'a str, &'a str), Day>,
    rounds: HashMap<(&'a str, &'a str), usize>,
    blackout: &'a BTreeSet<Day>,
    today: Day,
}

impl<'a> Settling<'a> {
    fn book(&mut self, item: &Item<'a>, date: Day) {
        let booking = Booking {
            competition_id: &item.competition.id,
            fixture_id: &item.fixture.id,
            layer: item.layer,
        };
        self.occupancy
            .book_firm(&item.fixture.home_team_id, booking, date);
        self.occupancy
            .book_firm(&item.fixture.away_team_id, booking, date);
        self.settled.insert(item.key(), date);
    }

    /// Books the last matches of the `finished` editions. A renewed competition no longer holds
    /// them, and its clubs still need their rest after them.
    ///
    /// Only the newest edition of each competition can have one. An edition is archived with all its
    /// played matches, and the next one opens after a break far longer than the rest window, so by
    /// the time that one is archived too, nothing in the one before it is recent. The day it was
    /// completed can't tell: for a league it is that of the last match that counts for the table,
    /// and a playoff can follow it.
    fn book_finished_editions(&mut self, finished: &'a [CompletedEdition]) {
        let horizon = rest_horizon(self.today);
        let mut newest: HashMap<&str, &CompletedEdition> = HashMap::new();
        for edition in finished {
            let kept = newest.entry(&edition.competition_id).or_insert(edition);
            if edition.season > kept.season {
                *kept = edition;
            }
        }
        for edition in newest.into_values() {
            for fixture in &edition.fixtures {
                let layer = Layer::of(&fixture.competition);
                if layer == Layer::International || fixture.status != FixtureStatus::Completed {
                    continue;
                }
                let Some(date) = Day::parse_lenient(&fixture.date).filter(|day| *day >= horizon)
                else {
                    continue;
                };
                let booking = Booking {
                    competition_id: &edition.competition_id,
                    fixture_id: &fixture.id,
                    layer,
                };
                self.occupancy
                    .book_firm(&fixture.home_team_id, booking, date);
                self.occupancy
                    .book_firm(&fixture.away_team_id, booking, date);
            }
        }
    }

    /// A knockout match cannot be played before the last match of the round that feeds it, plus
    /// the cup's round gap.
    fn not_before(&self, item: &Item<'a>) -> Day {
        let tomorrow = self.today.next_day().unwrap_or(self.today);
        crate::knockout_dates::fixture_not_before(
            item.competition,
            &item.fixture.id,
            item.date,
            tomorrow,
            |id| {
                self.settled
                    .get(&(item.competition.id.as_str(), id))
                    .copied()
            },
        )
    }

    /// Whether the fixture may stay on `date`: no blackout and no firm booking within the rest window.
    fn may_stay(&self, item: &Item<'a>, date: Day) -> bool {
        !self.blackout.contains(&date)
            && self.occupancy.is_free(&item.fixture.home_team_id, date)
            && self.occupancy.is_free(&item.fixture.away_team_id, date)
    }

    /// Whether the fixture may be moved onto `date`: as [`Self::may_stay`], and for league and
    /// friendly fixtures also clear of the dates a cup draw could still claim.
    fn may_move_to(&self, item: &Item<'a>, date: Day) -> bool {
        if item.layer > Layer::League {
            return self.may_stay(item, date);
        }
        !self.blackout.contains(&date)
            && self
                .occupancy
                .is_free_of_shadows(&item.fixture.home_team_id, date)
            && self
                .occupancy
                .is_free_of_shadows(&item.fixture.away_team_id, date)
    }

    fn reason_for_move(&self, item: &Item<'a>) -> RescheduleReason {
        if self.blackout.contains(&item.date) {
            return RescheduleReason::InternationalWindow;
        }
        let blocker = [&item.fixture.home_team_id, &item.fixture.away_team_id]
            .into_iter()
            .flat_map(|club| self.occupancy.firm_clashes(club, item.date))
            .map(|(_, booking)| booking.layer)
            .max()
            .unwrap_or(item.layer);
        match blocker {
            Layer::Continental => RescheduleReason::ContinentalTie,
            Layer::DomesticCup => RescheduleReason::CupTie,
            _ => RescheduleReason::LeagueClash,
        }
    }
}

/// The dates of other cups' matches that involve one of `clubs`: the rest window is a per-club
/// rule, so a cup none of these clubs plays in cannot block them.
fn cup_dates_outside(
    settled: &HashMap<(&str, &str), Day>,
    items: &[Item<'_>],
    competition_id: &str,
    clubs: &[&str],
) -> BTreeSet<Day> {
    items
        .iter()
        .filter(|item| item.layer >= Layer::DomesticCup && item.competition.id != competition_id)
        .filter(|item| {
            clubs.contains(&item.fixture.home_team_id.as_str())
                || clubs.contains(&item.fixture.away_team_id.as_str())
        })
        .filter_map(|item| settled.get(&item.key()).copied())
        .collect()
}

/// Plans every move. Pure: nothing is changed until [`apply`].
pub fn plan(
    competitions: &[League],
    blackout: &BTreeSet<Day>,
    today: Day,
) -> Result<Plan, ReconcileError> {
    plan_after(competitions, &[], blackout, today)
}

/// As [`plan`], for clubs that may have played their last matches in one of the `finished` editions.
fn plan_after(
    competitions: &[League],
    finished: &[CompletedEdition],
    blackout: &BTreeSet<Day>,
    today: Day,
) -> Result<Plan, ReconcileError> {
    let rounds = round_index(competitions);
    let items = collect_items(competitions, &rounds, today)?;
    let mut settling = Settling {
        occupancy: Occupancy::default(),
        settled: HashMap::new(),
        rounds,
        blackout,
        today,
    };
    settling.book_finished_editions(finished);
    let mut plan = Plan::default();
    let mut shadows_booked = false;
    for item in &items {
        if !shadows_booked && item.movable && item.layer <= Layer::League {
            shadows_booked = true;
            book_all_shadows(&mut settling, competitions, &items, blackout);
        }
        if !item.movable {
            settling.book(item, item.date);
            continue;
        }
        let lower_bound = settling.not_before(item);
        if lower_bound == item.date && settling.may_stay(item, item.date) {
            settling.book(item, item.date);
            continue;
        }
        // A friendly outside a knockout bracket yields by being dropped. A tie of a friendly cup or a preseason
        // tournament is part of a bracket whose next round names its winner, so it moves like
        // any cup tie.
        if item.layer == Layer::Friendly && !settling.rounds.contains_key(&item.key()) {
            plan.dropped_friendlies
                .push((item.competition.id.clone(), item.fixture.id.clone()));
            continue;
        }
        let reason = settling.reason_for_move(item);
        let target = candidate_days(lower_bound)
            .find(|date| settling.may_move_to(item, *date))
            .ok_or_else(|| ReconcileError::SearchCapExceeded {
                competition_id: item.competition.id.clone(),
                fixture_id: item.fixture.id.clone(),
            })?;
        settling.book(item, target);
        plan.moves.push(Move {
            competition_id: item.competition.id.clone(),
            fixture_id: item.fixture.id.clone(),
            home_team_id: item.fixture.home_team_id.clone(),
            away_team_id: item.fixture.away_team_id.clone(),
            from: item.date,
            to: target,
            reason,
        });
    }
    Ok(plan)
}

/// Only a knockout, or a cup whose bracket already exists, can have shadows.
fn has_knockout_bracket(competition: &League) -> bool {
    !competition.knockout_rounds.is_empty()
        || competition.rules.format == domain::league::CompetitionFormat::Knockout
}

fn book_all_shadows<'a>(
    settling: &mut Settling<'a>,
    competitions: &'a [League],
    items: &[Item<'a>],
    blackout: &BTreeSet<Day>,
) {
    for cup in competitions.iter().filter(|c| has_knockout_bracket(c)) {
        let layer = items
            .iter()
            .find(|item| item.competition.id == cup.id)
            .map_or(Layer::DomesticCup, |item| {
                item.layer.max(Layer::DomesticCup)
            });
        let others = cup_dates_outside(
            &settling.settled,
            items,
            &cup.id,
            &shadows::alive_clubs(cup),
        );
        shadows::book_cup_shadows(
            &mut settling.occupancy,
            cup,
            &settling.settled,
            blackout,
            &others,
            layer,
        );
    }
}

/// Writes a plan into the competitions. `mark_postponed` records the original date and reason on
/// each moved fixture (kept from the first move); generation passes false because those dates
/// were never shown to the player.
pub fn apply(plan: &Plan, competitions: &mut [League], mark_postponed: bool) {
    apply_marking(plan, competitions, |_| mark_postponed)
}

/// As [`apply`], deciding per move whether the date it leaves had been shown to the player.
pub fn apply_marking(
    plan: &Plan,
    competitions: &mut [League],
    mut mark_postponed: impl FnMut(&Move) -> bool,
) {
    for planned in &plan.moves {
        let marks = mark_postponed(planned);
        let Some(fixture) =
            find_fixture(competitions, &planned.competition_id, &planned.fixture_id)
        else {
            continue;
        };
        if marks && fixture.postponement.is_none() {
            fixture.postponement = Some(Postponement {
                original_date: planned.from.to_iso(),
                reason: planned.reason,
            });
        }
        fixture.date = planned.to.to_iso();
    }
    for (competition_id, fixture_id) in &plan.dropped_friendlies {
        if let Some(competition) = competitions.iter_mut().find(|c| &c.id == competition_id) {
            competition.fixtures.retain(|f| &f.id != fixture_id);
        }
    }
}

fn find_fixture<'a>(
    competitions: &'a mut [League],
    competition_id: &str,
    fixture_id: &str,
) -> Option<&'a mut Fixture> {
    competitions
        .iter_mut()
        .find(|competition| competition.id == competition_id)?
        .fixtures
        .iter_mut()
        .find(|fixture| fixture.id == fixture_id)
}

/// Plan and apply in one step; the common call. Returns the plan that was applied.
pub fn reconcile(
    competitions: &mut [League],
    blackout: &BTreeSet<Day>,
    today: Day,
    mark_postponed: bool,
) -> Result<Plan, ReconcileError> {
    let plan = plan(competitions, blackout, today)?;
    apply(&plan, competitions, mark_postponed);
    Ok(plan)
}

/// Settles the calendar of a world that was just generated: every clash is resolved by the same
/// rules as the daily sweep, but nothing is recorded as postponed because none of these dates was
/// ever published to the player. `current_date` is the first day still to be played, so a match
/// dated that day may move.
///
/// A calendar that cannot be settled is a defect, never a rejection: it is logged loudly and the
/// competitions are left as generated.
pub fn settle_generated_calendar(
    competitions: &mut [League],
    blackout: &BTreeSet<Day>,
    current_date: Day,
) {
    settle_calendar(competitions, &[], blackout, current_date, |_| false);
}

/// As [`settle_generated_calendar`], for a calendar part of which the player has already seen:
/// `was_shown` says which moves leave a date they were shown, and those are recorded as
/// postponed. Returns exactly those moves, for the caller to announce. The `finished` editions have
/// left the calendar, and their last matches still count for the rest of the clubs that played them.
pub fn settle_calendar(
    competitions: &mut [League],
    finished: &[CompletedEdition],
    blackout: &BTreeSet<Day>,
    current_date: Day,
    mut was_shown: impl FnMut(&Move) -> bool,
) -> Vec<Move> {
    let yesterday = current_date.previous_day().unwrap_or(current_date);
    let plan = match plan_after(competitions, finished, blackout, yesterday) {
        Ok(plan) => plan,
        Err(failure) => {
            log::error!("generated calendar could not be settled: {failure:?}");
            return Vec::new();
        }
    };
    let shown: Vec<Move> = plan
        .moves
        .iter()
        .filter(|planned| was_shown(planned))
        .cloned()
        .collect();
    apply_marking(&plan, competitions, |planned| shown.contains(planned));
    shown
}
