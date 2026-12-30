use std::collections::HashMap;

use crate::contracts::iso;
use crate::end_of_season::{is_league_season_ended, season_has_started};
use crate::game::Game;
use crate::season_awards::division_team_ids;
use crate::season_context::{Boundary, fixture_boundary_date};
use crate::world::ladder::is_ladder_table;
use domain::league::{FixtureStatus, League};

pub(super) enum Closing<'a> {
    MatchDay(&'a str),
    Rollover,
}

struct Table<'a> {
    league: &'a League,
    started: bool,
    finished: bool,
    began: Option<String>,
    ended: Option<String>,
}

impl<'a> Table<'a> {
    fn scheduled(league: &'a League) -> Option<Self> {
        let started = season_has_started(league);
        let began = fixture_boundary_date(&league.fixtures, Boundary::Start).map(iso);
        if !started && began.is_none() {
            return None;
        }
        Some(Self {
            league,
            started,
            finished: is_league_season_ended(league),
            began,
            ended: fixture_boundary_date(&league.fixtures, Boundary::End).map(iso),
        })
    }
}

pub(super) struct Season {
    pub number: u32,
    began: Option<String>,
    ended: Option<String>,
    pub retained_division: Option<String>,
}

impl Season {
    fn finished(game: &Game, tables: &[&Table<'_>], closing: &Closing<'_>) -> Option<Self> {
        // The next opening table may already be scheduled when this year's closing
        // half finishes. Only an unfinished half of this edition or live play blocks it.
        let last = tables
            .iter()
            .filter(|t| t.finished)
            .max_by(|left, right| left.ended.cmp(&right.ended))?;
        let number = last.league.season;
        if tables
            .iter()
            .any(|t| !t.finished && (t.started || t.league.season == number))
        {
            return None;
        }
        if let Closing::MatchDay(day) = closing
            && last.ended.as_deref() != Some(*day)
        {
            return None;
        }
        let began = tables
            .iter()
            .filter_map(|table| {
                if table.league.season == number {
                    return table.began.clone();
                }
                // The rollover may already have renewed the opening half. A move
                // between halves still overlaps the edition that opened in February.
                let opening = game
                    .edition_archive
                    .iter()
                    .rev()
                    .find(|edition| edition.is_edition_of(&table.league.id, number))?;
                fixture_boundary_date(&opening.fixtures, Boundary::Start).map(iso)
            })
            .min();
        // The statistics season reset during this league. Its own appearances
        // and ratings survived that reset and still cover the full edition.
        let retained_division = began
            .as_ref()
            .zip(game.last_season_rollover_on.as_ref())
            .filter(|(start, rollover)| start <= rollover)
            .map(|_| last.league.id.clone());
        Some(Self {
            number,
            began,
            ended: last.ended.clone(),
            retained_division,
        })
    }
}

pub(super) struct Calendar {
    // A club still playing has an entry but no finished season. A club with no
    // league at all follows the global rollover, as does a free agent.
    clubs: HashMap<String, Option<Season>>,
    fallback: Option<Season>,
}

impl Calendar {
    pub(super) fn new(game: &Game, closing: &Closing<'_>, season: u32) -> Self {
        let tables: Vec<_> = game
            .competitions
            .iter()
            .filter(|l| is_ladder_table(l))
            .filter_map(Table::scheduled)
            .collect();
        let mut entered: HashMap<String, Vec<_>> = HashMap::new();
        for table in &tables {
            for club in division_team_ids(table.league) {
                entered.entry(club).or_default().push(table);
            }
        }
        let clubs = entered
            .into_iter()
            .map(|(club, tables)| (club, Season::finished(game, &tables, closing)))
            .collect();
        let fallback = matches!(closing, Closing::Rollover).then(|| Season {
            number: season,
            ended: None,
            // The day of the previous rollover belongs to the previous season.
            began: game
                .last_season_rollover_on
                .as_deref()
                .and_then(crate::contracts::parse_contract_date)
                .and_then(|date| date.succ_opt())
                .map(iso)
                .or_else(|| {
                    // Only an earlier individual pass can overlap the first rollover.
                    (game.player_development.is_some() && !tables.is_empty())
                        .then(|| iso(game.clock.start_date.date_naive()))
                }),
            retained_division: None,
        });
        Self { clubs, fallback }
    }

    pub(super) fn due(
        &self,
        club: Option<&str>,
        arrived: Option<&str>,
        last: Option<&str>,
        today: &str,
    ) -> Option<&Season> {
        let season = club
            .and_then(|id| self.clubs.get(id))
            .unwrap_or(&self.fallback)
            .as_ref()?;
        // A finished league stays on the calendar until the next world rollover.
        // A player signed in that gap belongs to its next edition.
        if arrived
            .zip(season.ended.as_deref())
            .is_some_and(|(arrival, end)| arrival > end)
        {
            return None;
        }
        // A move into an overlapping season must not give the player a second pass.
        // Calendar years and legacy edition counters cannot be compared across leagues.
        if let Some(day) = last
            && (day >= today || season.began.as_deref().is_some_and(|start| day >= start))
        {
            return None;
        }
        Some(season)
    }
}

pub(super) fn a_league_finished(game: &Game, today: &str) -> bool {
    game.competitions.iter().any(|league| {
        is_ladder_table(league)
            && league.fixtures.iter().any(|f| {
                f.date == today
                    && f.status == FixtureStatus::Completed
                    && f.counts_for_league_standings()
            })
            && is_league_season_ended(league)
    })
}
