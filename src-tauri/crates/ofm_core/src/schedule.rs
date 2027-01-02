use domain::competition_calendar::{CalendarDate, SeasonCalendar, SeasonPhase};
use domain::date::{Day, Moment};
use domain::league::{
    CompetitionFormat, CompetitionRules, CompetitionScope, CompetitionType, Fixture,
    FixtureCompetition, FixtureStatus, KnockoutRoundState, League, StandingEntry,
};
#[cfg(test)]
use uuid::Uuid;

use crate::knockout_stage::KnockoutStage;

/// The ordinary-table cadence shared by default and authored construction.
pub(crate) const LEAGUE_MATCHDAY_GAP_DAYS: u32 = 7;

/// Generate a full double round-robin schedule (home & away) for the given teams.
/// Matchdays are spaced 7 days apart starting from `start_date`.
/// Uses a rotation-based algorithm for balanced scheduling.
pub fn generate_league(name: &str, season: u32, team_ids: &[String], start_date: Moment) -> League {
    let n = team_ids.len();
    assert!(n >= 2);

    let season_key = season.to_string();
    let mut id_parts = vec!["league", name, &season_key];
    id_parts.extend(team_ids.iter().map(String::as_str));
    let league_id = crate::seed::derived_id(&id_parts);
    let mut league = League::new(league_id, name.to_string(), season, team_ids);
    append_round_robin_fixtures(&mut league, team_ids, start_date.day());
    league
}

/// The legs a league table is played over: what its definition authored (`legs: 1` is a single
/// round robin), stored in its calendar, or two, the double round robin every league was before
/// legs could be authored. A save from before the legs were stored has them proven from its
/// fixtures on load (`calendar_identity::ensure_competition_calendar`).
pub fn league_table_legs(league: &League) -> u8 {
    league
        .calendar
        .as_ref()
        .and_then(|calendar| calendar.league_legs)
        .filter(|legs| *legs > 0)
        .unwrap_or(2)
}

/// Append a full double round-robin (home & away) for `team_ids` to `league`,
/// spacing matchdays 7 days apart from `start_date`.
fn append_round_robin_fixtures(league: &mut League, team_ids: &[String], start_date: Day) {
    let fixtures =
        build_round_robin_fixtures(&league.id, team_ids, start_date, FixtureCompetition::League);
    league.fixtures.extend(fixtures);
}

/// Build a full double round-robin (home & away) fixture list spacing matchdays
/// 7 days apart from `start_date`.
pub fn build_round_robin_fixtures(
    competition_id: &str,
    team_ids: &[String],
    start_date: Day,
    fixture_competition: FixtureCompetition,
) -> Vec<Fixture> {
    build_round_robin_fixtures_with(
        competition_id,
        team_ids,
        start_date,
        fixture_competition,
        2,
        LEAGUE_MATCHDAY_GAP_DAYS.into(),
    )
}

/// Matchdays a round robin of `n` teams takes over `legs` legs — the round
/// count [`build_round_robin_fixtures_with`] emits (the circle method gives an
/// odd field a phantom slot, so its rounds match the next even size).
pub fn round_robin_matchdays(n: usize, legs: usize) -> usize {
    if n < 2 {
        return 0;
    }
    let slots = if n.is_multiple_of(2) { n } else { n + 1 };
    (slots - 1) * legs
}

/// Build a round-robin fixture list with a configurable number of legs (even
/// legs reverse home and away) and days between matchdays. Uses the circle
/// method; an odd club count plays against a phantom slot, giving each club
/// one bye per leg.
pub fn build_round_robin_fixtures_with(
    competition_id: &str,
    team_ids: &[String],
    start_date: Day,
    fixture_competition: FixtureCompetition,
    legs: u8,
    matchday_gap_days: i64,
) -> Vec<Fixture> {
    round_robin(
        competition_id,
        team_ids,
        start_date,
        fixture_competition,
        legs,
        matchday_gap_days,
        SeasonPhase::Annual,
    )
}

/// The calendar is attached before the first draw so a renewal uses the same rules.
pub(crate) fn schedule_table(league: &mut League, start: Day, competition: FixtureCompetition) {
    let legs = league_table_legs(league);
    let clubs = league.participant_ids.len();
    let country = league.country_id.as_deref();
    let mut phase = SeasonPhase::Annual;
    let mut gap = LEAGUE_MATCHDAY_GAP_DAYS;
    if let Some(calendar) = &mut league.calendar {
        phase = played_phase(country, legs, &calendar.season);
        gap = matchday_gap(country, legs, &calendar.season, clubs, start);
        if phase == SeasonPhase::Opening {
            calendar.matchday_gap_days = Some(gap);
        }
    }
    league.fixtures = round_robin(
        &league.id,
        &league.participant_ids,
        start,
        competition,
        legs,
        gap.into(),
        phase,
    );
}

/// The half of a split season a table is played as. Only a single leg in a country that splits its
/// year makes one.
fn played_phase(country: Option<&str>, legs: u8, season: &SeasonCalendar) -> SeasonPhase {
    if legs != 1 || !country.is_some_and(crate::nations::is_split_season_country) {
        return SeasonPhase::Annual;
    }
    season
        .division
        .as_ref()
        .map_or(SeasonPhase::Annual, |division| division.phase)
}

/// The days between the rounds of a league table of `clubs` clubs that opens on `start`.
pub(crate) fn matchday_gap(
    country: Option<&str>,
    legs: u8,
    season: &SeasonCalendar,
    clubs: usize,
    start: Day,
) -> u32 {
    match season.window_end {
        Some(end)
            if (start.month(), start.day()) == (2, 1)
                && played_phase(country, legs, season) == SeasonPhase::Opening =>
        {
            opening_gap(start, end, clubs)
        }
        _ => LEAGUE_MATCHDAY_GAP_DAYS,
    }
}

// The finals can close June before the last weekly round. Plan around them before
// catch-up, since the calendar sweep can only move matches forward.
fn opening_gap(start: Day, end: CalendarDate, clubs: usize) -> u32 {
    let intervals = round_robin_matchdays(clubs, 1).saturating_sub(1);
    if intervals == 0 {
        return LEAGUE_MATCHDAY_GAP_DAYS;
    }
    let Some(mut last) = Day::from_ymd(start.year(), end.month.into(), end.day.into()) else {
        return LEAGUE_MATCHDAY_GAP_DAYS;
    };
    if last <= start {
        return LEAGUE_MATCHDAY_GAP_DAYS;
    }
    if crate::world_cup::is_world_cup_summer(start.year())
        && let Ok(kickoff) = crate::world::start_date_for_year(start.year())
    {
        last = last.min(
            kickoff
                .day()
                .add_days(-crate::calendar_booking::MIN_GAP_DAYS),
        );
    }
    let available = last.days_since(start) / intervals as i64;
    available.clamp(
        crate::calendar_booking::MIN_GAP_DAYS,
        LEAGUE_MATCHDAY_GAP_DAYS.into(),
    ) as u32
}

fn round_robin(
    competition_id: &str,
    team_ids: &[String],
    start_date: Day,
    fixture_competition: FixtureCompetition,
    legs: u8,
    matchday_gap_days: i64,
    phase: SeasonPhase,
) -> Vec<Fixture> {
    let n = team_ids.len();
    if n < 2 || legs == 0 {
        return Vec::new();
    }
    let slots = if n.is_multiple_of(2) { n } else { n + 1 };
    let rounds = round_robin_matchdays(n, 1);
    let half = slots / 2;
    let mut fixtures = Vec::new();
    let mut matchday: u32 = 1;

    for leg in 0..legs {
        let mut indices: Vec<usize> = (0..slots).collect();
        for _round in 0..rounds {
            let date_str = start_date
                .add_days((matchday as i64 - 1) * matchday_gap_days)
                .to_iso();
            for i in 0..half {
                let (mut home, mut away) = (indices[i], indices[slots - 1 - i]);
                if reverse_venue(phase, home, away, leg) {
                    std::mem::swap(&mut home, &mut away);
                }
                if home >= n || away >= n {
                    continue; // Paired with the phantom slot: a bye.
                }
                fixtures.push(Fixture {
                    postponement: None,
                    id: crate::seed::derived_id(&[
                        "fixture",
                        competition_id,
                        &matchday.to_string(),
                        &date_str,
                        &team_ids[home],
                        &team_ids[away],
                    ]),
                    competition_id: competition_id.to_string(),
                    matchday,
                    date: date_str.clone(),
                    home_team_id: team_ids[home].clone(),
                    away_team_id: team_ids[away].clone(),
                    competition: fixture_competition.clone(),
                    status: FixtureStatus::Scheduled,
                    result: None,
                });
            }
            matchday += 1;
            let last = indices.pop().unwrap();
            indices.insert(1, last);
        }
    }
    fixtures
}

fn reverse_venue(phase: SeasonPhase, home: usize, away: usize, leg: u8) -> bool {
    // The fixed club in the circle would otherwise host every match in both halves.
    // Alternating by distance balances even and odd fields, including the club with a bye.
    match phase {
        SeasonPhase::Annual => leg % 2 == 1,
        SeasonPhase::Opening | SeasonPhase::Closing => {
            let lower_hosts = home.abs_diff(away) % 2 == 1;
            let swap = (home < away) != lower_hosts;
            swap != (phase == SeasonPhase::Closing)
        }
    }
}

/// Redistribute fixture dates so that at most `max_per_day` fixtures fall on any
/// single calendar day, spreading each matchday's fixtures across consecutive
/// days. Matchdays are kept in order and separated by a one-day buffer so that
/// the last fixture of matchday N and the first fixture of matchday N+1 are
/// never on the same day.
///
/// Fixtures are sorted by `(matchday, id)` before reassignment so the result is
/// deterministic regardless of insertion order.
pub fn spread_fixture_dates(fixtures: &mut [Fixture], start_date: Day, max_per_day: usize) {
    if fixtures.is_empty() || max_per_day == 0 {
        return;
    }

    fixtures.sort_by(|a, b| a.matchday.cmp(&b.matchday).then(a.id.cmp(&b.id)));

    let mut cursor_day: i64 = 0;
    let mut i = 0;
    while i < fixtures.len() {
        let current_matchday = fixtures[i].matchday;
        let mut j = i;
        while j < fixtures.len() && fixtures[j].matchday == current_matchday {
            j += 1;
        }
        let count = j - i;
        for (slot, fixture) in fixtures[i..j].iter_mut().enumerate() {
            fixture.date = start_date
                .add_days(cursor_day + (slot / max_per_day) as i64)
                .to_iso();
        }
        let days_used = count.div_ceil(max_per_day) as i64;
        cursor_day += days_used + 1;
        i = j;
    }
}

/// Lists the clubs of a league from before a competition kept its own list: those of its table.
pub fn recover_participants(league: &mut League) {
    if league.participant_ids.is_empty() {
        league.participant_ids = league.standings.iter().map(|s| s.team_id.clone()).collect();
    }
}

/// Reset a league for a new season in place, preserving its identity, name, and
/// participants but clearing results and regenerating standings and fixtures.
/// Participants are taken from `participant_ids`, falling back to the previous
/// standings for legacy leagues that never recorded a participant list.
pub fn regenerate_league_for_season(league: &mut League, season: u32, start_date: Day) {
    recover_participants(league);
    league.season = season;
    crate::calendar_identity::record_regenerated_calendar(league, start_date);
    league.standings = league
        .participant_ids
        .iter()
        .map(|id| StandingEntry::new(id.clone()))
        .collect();

    schedule_table(league, start_date, FixtureCompetition::League);
}

/// Reset a knockout competition for a new season in place, preserving identity
/// and participants but clearing previous fixtures, standings, and rounds.
pub fn regenerate_knockout_for_season(cup: &mut League, season: u32, start_date: Moment) {
    cup.season = season;
    crate::calendar_identity::record_regenerated_calendar(cup, start_date.day());
    cup.fixtures.clear();
    cup.standings.clear();
    cup.knockout_rounds.clear();

    let team_ids = cup.participant_ids.clone();
    if team_ids.len() < 2 {
        return;
    }
    let fixture_competition = match cup.kind {
        CompetitionType::ContinentalClub => FixtureCompetition::ContinentalClub,
        CompetitionType::InternationalClub => FixtureCompetition::InternationalClub,
        CompetitionType::InternationalNation => FixtureCompetition::InternationalNation,
        CompetitionType::FriendlyCup => FixtureCompetition::FriendlyCup,
        _ => FixtureCompetition::Cup,
    };
    seed_knockout_round(cup, &team_ids, start_date, fixture_competition);
}

pub fn generate_knockout_cup(
    name: &str,
    season: u32,
    team_ids: &[String],
    start_date: Moment,
    kind: CompetitionType,
    scope: CompetitionScope,
) -> League {
    let season_key = season.to_string();
    let start_key = start_date.to_rfc3339_offset();
    let mut id_parts = vec!["knockout", name, &season_key, &start_key];
    id_parts.extend(team_ids.iter().map(String::as_str));
    let competition_id = crate::seed::derived_id(&id_parts);
    let mut cup = League::new(competition_id.clone(), name.to_string(), season, team_ids);
    cup.kind = kind.clone();
    cup.scope = scope;
    cup.rules = CompetitionRules {
        format: CompetitionFormat::Knockout,
        counts_in_season_flow: true,
        ..Default::default()
    };
    cup.standings.clear();
    seed_knockout_round(
        &mut cup,
        team_ids,
        start_date,
        match kind {
            CompetitionType::ContinentalClub => FixtureCompetition::ContinentalClub,
            CompetitionType::InternationalClub => FixtureCompetition::InternationalClub,
            CompetitionType::InternationalNation => FixtureCompetition::InternationalNation,
            CompetitionType::FriendlyCup => FixtureCompetition::FriendlyCup,
            _ => FixtureCompetition::Cup,
        },
    );
    cup
}

/// Byes that reduce an uneven knockout field to a power of two.
/// Shared by bracket construction and completed-edition verification.
pub(crate) fn knockout_bye_count(entrants: usize) -> Option<usize> {
    entrants
        .checked_next_power_of_two()
        .map(|size| size - entrants)
}

/// The number of byes, ties and occupied days in one knockout round.
pub(crate) fn knockout_round_shape(
    entrants: usize,
    matches_per_day: u32,
) -> Option<(usize, usize, usize)> {
    let byes = knockout_bye_count(entrants)?;
    let ties = entrants.checked_sub(byes)? / 2;
    let days = ties.div_ceil(matches_per_day.max(1) as usize);
    Some((byes, ties, days))
}

/// Seed the next knockout round of `cup` from `team_ids` (strongest first —
/// any byes for a non-power-of-two field go to the leading seeds).
pub fn seed_knockout_round(
    cup: &mut League,
    team_ids: &[String],
    start_date: Moment,
    fixture_competition: FixtureCompetition,
) {
    let round_index = cup.knockout_rounds.len() as u32 + 1;

    // When the entrant count is not a power of two, the strongest seeds (which
    // the caller passes first) receive a bye into the next round so the bracket
    // converges to a power of two.
    let Some((byes, _, _)) =
        knockout_round_shape(team_ids.len(), cup.rules.knockout_matches_per_day)
    else {
        log::warn!(
            "[schedule] a knockout field of {} entrants cannot form a bracket",
            team_ids.len()
        );
        return;
    };
    let (bye_teams, playing_teams) = team_ids.split_at(byes);

    let mpd = cup.rules.knockout_matches_per_day.max(1) as usize;
    let mut round_fixture_ids = Vec::new();
    for (pair_index, pair) in playing_teams.chunks(2).enumerate() {
        if pair.len() < 2 {
            continue;
        }
        let fixture_id = crate::seed::derived_id(&[
            "tie",
            &cup.id,
            // The season too: a renewed cup keeps its id and often its pairings.
            &cup.season.to_string(),
            &start_date.to_rfc3339_offset(),
            &round_index.to_string(),
            &pair[0],
            &pair[1],
        ]);
        round_fixture_ids.push(fixture_id.clone());
        cup.fixtures.push(Fixture {
            postponement: None,
            id: fixture_id,
            competition_id: cup.id.clone(),
            matchday: round_index,
            date: start_date
                .day()
                .add_days((pair_index / mpd) as i64)
                .to_iso(),
            home_team_id: pair[0].clone(),
            away_team_id: pair[1].clone(),
            competition: fixture_competition.clone(),
            status: FixtureStatus::Scheduled,
            result: None,
        });
    }
    cup.knockout_rounds.push(KnockoutRoundState {
        id: format!("{}-round-{}", cup.id, round_index),
        name: KnockoutStage::of_entrants(team_ids.len()).to_string(),
        fixture_ids: round_fixture_ids,
        bye_team_ids: bye_teams.to_vec(),
        completed: false,
    });
}

pub fn advance_knockout_competition_round(cup: &mut League) {
    // Winners and byes advance together, in that order, until a champion.
    advance_knockout_round_with(cup, |winners, byes| {
        let mut advancing = winners.to_vec();
        advancing.extend(byes.iter().cloned());
        (advancing.len() >= 2).then_some(advancing)
    });
}

/// Whether `cup` has drawn its last round: one tie with no bye beside it, whose winner is the
/// champion ([`advance_knockout_competition_round`] draws another round for two or more).
pub(crate) fn has_drawn_its_final(cup: &League) -> bool {
    cup.knockout_rounds
        .last()
        .is_some_and(|round| round.fixture_ids.len() == 1 && round.bye_team_ids.is_empty())
}

/// Shared knockout-round completion core: once the first incomplete round is
/// fully played, mark it complete and seed the next round with the seeding
/// order `next_round_order` chooses from the round's winners and byes —
/// or end the bracket when it returns `None`.
pub fn advance_knockout_round_with(
    cup: &mut League,
    next_round_order: impl FnOnce(&[String], &[String]) -> Option<Vec<String>>,
) {
    if !matches!(
        cup.rules.format,
        CompetitionFormat::Knockout | CompetitionFormat::GroupAndKnockout
    ) {
        return;
    }

    let Some(next_round) = cup
        .knockout_rounds
        .iter_mut()
        .find(|round| !round.completed)
    else {
        return;
    };
    let round_fixtures: Vec<_> = next_round
        .fixture_ids
        .iter()
        .filter_map(|fixture_id| {
            cup.fixtures
                .iter()
                .find(|fixture| &fixture.id == fixture_id)
        })
        .collect();
    if round_fixtures.is_empty()
        || round_fixtures
            .iter()
            .any(|fixture| fixture.result.is_none())
    {
        return;
    }

    next_round.completed = true;
    let round_fixture_ids = next_round.fixture_ids.clone();
    let winners: Vec<String> = round_fixtures
        .iter()
        .filter_map(|fixture| fixture.advancing_team_id().map(str::to_string))
        .collect();
    let byes = next_round.bye_team_ids.clone();

    if let Some(advancing) = next_round_order(&winners, &byes) {
        let played_on = round_fixtures.iter().map(|fixture| fixture.date.as_str());
        let round_start = next_round_start(played_on, cup.rules.knockout_round_gap_days);
        let fixture_competition = cup
            .fixtures
            .iter()
            .find(|fixture| round_fixture_ids.contains(&fixture.id))
            .map(|fixture| fixture.competition.clone())
            .unwrap_or(FixtureCompetition::Cup);
        seed_knockout_round(cup, &advancing, round_start, fixture_competition);
    }
}

/// The start of the round after the one played on `dates`: `gap_days` after the last of them. They
/// are compared as days and not as text, because an old save may hold `2030-12-2`.
pub(crate) fn next_round_start<'a>(
    dates: impl IntoIterator<Item = &'a str>,
    gap_days: u32,
) -> Moment {
    let last_date = dates
        .into_iter()
        .max_by_key(|date| Day::parse_lenient(date))
        .unwrap_or("2026-01-01");
    fixture_start_or_now(last_date).add_days(i64::from(gap_days))
}

// Old draws with an unreadable date used the computer's time, including it in the tie id.
pub(crate) fn fixture_start_or_now(date: &str) -> Moment {
    Day::parse_lenient(date)
        .map(Day::midnight)
        .unwrap_or_else(|| std::time::SystemTime::now().into())
}

pub fn generate_preseason_friendlies(
    team_ids: &[String],
    season_start: Day,
    max_friendlies: usize,
) -> Vec<Fixture> {
    if team_ids.len() < 2 || max_friendlies == 0 {
        return Vec::new();
    }

    let mut rotation: Vec<Option<usize>> = (0..team_ids.len()).map(Some).collect();
    if !rotation.len().is_multiple_of(2) {
        rotation.push(None);
    }

    let rounds_available = rotation.len().saturating_sub(1);
    let rounds_to_schedule = max_friendlies.min(rounds_available);
    if rounds_to_schedule == 0 {
        return Vec::new();
    }

    let half = rotation.len() / 2;
    let mut fixtures = Vec::with_capacity(rounds_to_schedule * half);

    for round in 0..rounds_to_schedule {
        let weeks_before_start = (rounds_to_schedule.saturating_sub(round)) as i64;
        let date = season_start.add_days(-7 * weeks_before_start).to_iso();

        for i in 0..half {
            let Some(left_idx) = rotation[i] else {
                continue;
            };
            let Some(right_idx) = rotation[rotation.len() - 1 - i] else {
                continue;
            };

            let (home_idx, away_idx) = if (round + i) % 2 == 0 {
                (left_idx, right_idx)
            } else {
                (right_idx, left_idx)
            };

            fixtures.push(Fixture {
                postponement: None,
                id: crate::seed::derived_id(&[
                    "friendly",
                    &date,
                    &team_ids[home_idx],
                    &team_ids[away_idx],
                ]),
                competition_id: String::new(),
                matchday: 0,
                date: date.clone(),
                home_team_id: team_ids[home_idx].clone(),
                away_team_id: team_ids[away_idx].clone(),
                competition: FixtureCompetition::Friendly,
                status: FixtureStatus::Scheduled,
                result: None,
            });
        }

        let last = rotation.pop().unwrap();
        rotation.insert(1, last);
    }

    fixtures
}

/// Add preseason friendlies to upcoming domestic divisions: three weekly
/// rounds in South America and four elsewhere. Past dates are never created.
/// A friendly that clashes with anything else is not handled here: the calendar
/// sweep drops it, because a friendly always yields.
///
/// Only competitions still to begin say when the season opens: a cup already played, or a
/// continental one under way, belongs to the season before. The break between the halves of a split
/// season is no preseason, so clubs whose league has begun get none.
///
/// On the day a career opens, no match from before it has been played yet, so a match dated before
/// `today` shows that a competition has begun.
pub fn append_preseason_friendlies(competitions: &mut [League], today: Day) {
    let clubs_in_season: std::collections::HashSet<String> = competitions
        .iter()
        .filter(|competition| is_domestic_league(competition) && has_begun(competition, today))
        .flat_map(|league| league.participant_ids.iter().cloned())
        .collect();
    let competitive_dates: Vec<(String, Day)> = competitions
        .iter()
        .filter(|competition| !has_begun(competition, today))
        .flat_map(|competition| competition.fixtures.iter())
        .filter(|fixture| fixture.competition != FixtureCompetition::Friendly)
        .filter_map(|fixture| {
            Day::parse_lenient(&fixture.date).map(|date| {
                [
                    (fixture.home_team_id.clone(), date),
                    (fixture.away_team_id.clone(), date),
                ]
            })
        })
        .flatten()
        .collect();

    for competition in competitions
        .iter_mut()
        .filter(|competition| is_domestic_league(competition))
    {
        let has_friendlies = competition
            .fixtures
            .iter()
            .any(|fixture| fixture.competition == FixtureCompetition::Friendly);
        let is_in_season = competition
            .participant_ids
            .iter()
            .any(|club| clubs_in_season.contains(club));
        if has_friendlies || is_in_season {
            continue;
        }
        let Some(first_date) = competitive_dates
            .iter()
            .filter(|(team_id, _)| competition.participant_ids.contains(team_id))
            .map(|(_, date)| *date)
            .min()
        else {
            continue;
        };
        // Rollover retains foreign-hemisphere divisions that are mid-season.
        // Their old opener is not a new preseason to schedule against.
        if first_date <= today {
            continue;
        }
        let friendly_count = if competition.region_id.as_deref() == Some("south-america") {
            3
        } else {
            4
        };
        let friendlies =
            generate_preseason_friendlies(&competition.participant_ids, first_date, friendly_count)
                .into_iter()
                .filter(|fixture| {
                    // A career may open partway through preseason. Keep today's
                    // games (fixtures run by calendar day), but never create past ones.
                    Day::parse_lenient(&fixture.date).is_some_and(|date| date >= today)
                })
                .collect::<Vec<_>>();
        append_fixtures(competition, friendlies);
    }
}

fn is_domestic_league(competition: &League) -> bool {
    competition.kind == CompetitionType::League && competition.scope == CompetitionScope::Domestic
}

fn has_begun(competition: &League, today: Day) -> bool {
    competition.fixtures.iter().any(|fixture| {
        fixture.competition != FixtureCompetition::Friendly
            && (fixture.status == FixtureStatus::Completed
                || Day::parse_lenient(&fixture.date).is_some_and(|date| date < today))
    })
}

pub fn append_fixtures(league: &mut League, mut additional_fixtures: Vec<Fixture>) {
    league.fixtures.append(&mut additional_fixtures);
    league.fixtures.sort_by(|left, right| {
        left.date
            .cmp(&right.date)
            .then(left.matchday.cmp(&right.matchday))
            .then(left.id.cmp(&right.id))
    });
}

#[cfg(test)]
mod tests {
    /// Given an unpadded feeder date, when the next round crosses leap day, then it starts at UTC midnight.
    #[test]
    fn the_next_round_counts_leap_day_from_an_unpadded_date() {
        assert_eq!(
            next_round_start(["2024-2-28"], 2).to_rfc3339_offset(),
            "2024-03-01T00:00:00+00:00"
        );
    }

    /// Given a round played on `2030-12-10` and on `2030-12-2`, which sorts after it as text, and one
    ///       whose other date can't be read
    /// When the next round is dated a week later
    /// Then it is the 17th both times
    #[test]
    fn the_next_round_counts_from_the_latest_day_however_it_is_written() {
        for other in ["2030-12-2", "someday"] {
            assert_eq!(
                next_round_start([other, "2030-12-10"], 7).to_rfc3339_offset(),
                "2030-12-17T00:00:00+00:00",
                "{other}"
            );
        }
    }

    /// Given an afternoon draw, when a tie is seeded, then its id keeps the time and its date does not.
    #[test]
    fn a_tie_keeps_the_draw_time_in_its_id() {
        let start = "2026-07-01T15:30:00.123Z".parse().unwrap();
        let cup = generate_knockout_cup(
            "Cup",
            2026,
            &["a".into(), "b".into()],
            start,
            CompetitionType::Cup,
            CompetitionScope::Domestic,
        );
        let key = "2026-07-01T15:30:00.123+00:00";
        let id = crate::seed::derived_id(&["knockout", "Cup", "2026", key, "a", "b"]);
        assert_eq!(cup.id, id);
        assert_eq!(
            cup.fixtures[0].id,
            crate::seed::derived_id(&["tie", &id, "2026", key, "1", "a", "b"])
        );
        assert_eq!(cup.fixtures[0].date, "2026-07-01");
    }

    /// Given distinct entrant lists whose comma-joined text is identical,
    /// When leagues are generated for the same name, season and date,
    /// Then their competition ids and fixture ids remain distinct.
    #[test]
    fn leagues_preserve_entrant_boundaries_inside_ids() {
        let first = ["a,b", "c", "d", "e"].map(String::from);
        let second = ["a", "b,c", "d", "e"].map(String::from);
        let start = Day::from_ymd(2026, 8, 1).unwrap().midnight();
        let first = generate_league("Test League", 2026, &first, start);
        let second = generate_league("Test League", 2026, &second, start);

        assert_ne!(first.id, second.id);
        assert!(
            first
                .fixtures
                .iter()
                .all(|fixture| second.fixtures.iter().all(|other| fixture.id != other.id))
        );
    }

    /// Given distinct entrant lists whose comma-joined text is identical,
    /// When knockout cups are generated with a common d/e tie,
    /// Then neither the competition nor that tie shares an id.
    #[test]
    fn knockout_cups_preserve_entrant_boundaries_inside_ids() {
        let first = ["a,b", "c", "d", "e"].map(String::from);
        let second = ["a", "b,c", "d", "e"].map(String::from);
        let start = Day::from_ymd(2026, 8, 1).unwrap().midnight();
        let cup = |teams: &[String]| {
            generate_knockout_cup(
                "Test Cup",
                2026,
                teams,
                start,
                CompetitionType::Cup,
                CompetitionScope::Domestic,
            )
        };
        let first = cup(&first);
        let second = cup(&second);
        let tie = |cup: &League| {
            cup.fixtures
                .iter()
                .find(|f| f.home_team_id == "d" && f.away_team_id == "e")
                .unwrap()
                .id
                .clone()
        };

        assert_ne!(tie(&first), tie(&second));
        assert_ne!(first.id, second.id);
    }

    /// Given a knockout cup that is renewed for the next season,
    /// When its ties are drawn again between the same clubs,
    /// Then no tie shares an id with last season's — match statistics and inbox items are keyed
    ///      by fixture id, so a repeated id is a primary-key clash on the second season's save.
    #[test]
    fn a_renewed_cups_ties_do_not_reuse_last_seasons_ids() {
        let teams: Vec<String> = (1..=8).map(|n| format!("team_{n}")).collect();
        let start = Day::from_ymd(2026, 8, 1).unwrap().midnight();
        let mut cup = generate_knockout_cup(
            "Test Cup",
            2026,
            &teams,
            start,
            CompetitionType::Cup,
            CompetitionScope::Domestic,
        );
        let last_season: std::collections::BTreeSet<String> =
            cup.fixtures.iter().map(|f| f.id.clone()).collect();
        assert!(!last_season.is_empty());

        regenerate_knockout_for_season(
            &mut cup,
            2027,
            Day::from_ymd(2027, 8, 1).unwrap().midnight(),
        );

        assert!(cup.fixtures.iter().all(|f| !last_season.contains(&f.id)));
    }

    /// Given the same teams, dates and names,
    /// When a schedule is generated twice,
    /// Then every competition and fixture has the same id both times — so what orders a day's
    ///      fixtures by id, and what keys off them, replays.
    #[test]
    fn the_same_schedule_has_the_same_ids() {
        let teams: Vec<String> = (1..=6).map(|n| format!("team_{n}")).collect();
        let start = Day::from_ymd(2026, 8, 1).unwrap().midnight();
        let ids = |league: &League| -> Vec<String> {
            std::iter::once(league.id.clone())
                .chain(league.fixtures.iter().map(|fixture| fixture.id.clone()))
                .collect()
        };

        let first = generate_league("Test League", 2026, &teams, start);
        let second = generate_league("Test League", 2026, &teams, start);
        let cup = generate_knockout_cup(
            "Test Cup",
            2026,
            &teams,
            start,
            CompetitionType::Cup,
            CompetitionScope::Domestic,
        );
        let cup_again = generate_knockout_cup(
            "Test Cup",
            2026,
            &teams,
            start,
            CompetitionType::Cup,
            CompetitionScope::Domestic,
        );

        assert_eq!(ids(&first), ids(&second));
        assert_eq!(ids(&cup), ids(&cup_again));
        let distinct: std::collections::BTreeSet<_> = ids(&first).into_iter().collect();
        assert_eq!(
            distinct.len(),
            ids(&first).len(),
            "no two fixtures share an id"
        );
    }

    use super::*;

    #[test]
    fn preseason_opening_partway_keeps_today_and_future_dates() {
        let start = Day::from_ymd(2035, 2, 1).unwrap().midnight();
        let teams: Vec<String> = (0..4).map(|i| format!("team-{i}")).collect();
        for region in ["south-america", "europe"] {
            for (day, expected) in [(11, 6), (12, 4)] {
                let now = Day::from_ymd(2035, 1, day).unwrap().noon();
                let mut division = generate_league(region, 2035, &teams, start);
                division.region_id = Some(region.into());
                division.scope = CompetitionScope::Domestic;
                let mut competitions = vec![division];

                append_preseason_friendlies(&mut competitions, now.day());

                let friendlies: Vec<_> = competitions[0]
                    .fixtures
                    .iter()
                    .filter(|f| f.competition == FixtureCompetition::Friendly)
                    .collect();
                assert!(
                    friendlies
                        .iter()
                        .all(|f| { Day::parse_lenient(&f.date).unwrap() >= now.day() }),
                    "{region} must not create friendlies before {now:?}"
                );
                assert_eq!(
                    friendlies.len(),
                    expected,
                    "{region} keeps every available preseason date, including today"
                );
            }
        }
    }

    /// Given a split season whose opening half has been played and whose closing half has not begun,
    /// when friendlies are added in the break, then the closing half gets none.
    #[test]
    fn the_break_between_two_halves_brings_no_friendlies() {
        let teams: Vec<String> = (0..4).map(|i| format!("team-{i}")).collect();
        let mut halves = [("Opening", 2), ("Closing", 7)].map(|(name, month)| {
            let start = Day::from_ymd(2035, month, 1).unwrap().midnight();
            let mut half = generate_league(name, 2035, &teams, start);
            half.scope = CompetitionScope::Domestic;
            half
        });
        for fixture in &mut halves[0].fixtures {
            fixture.status = FixtureStatus::Completed;
        }

        append_preseason_friendlies(&mut halves, Day::from_ymd(2035, 6, 1).unwrap());

        assert!(
            halves
                .iter()
                .flat_map(|half| &half.fixtures)
                .all(|fixture| fixture.competition != FixtureCompetition::Friendly)
        );
    }

    /// Given clubs whose league begins on 1 February, and whose continental cup began in October with
    ///       none of its matches played yet, as on the day a career opens
    /// When friendlies are added on 2 January
    /// Then the league gets its three weekly rounds, because the cup is of the season before
    #[test]
    fn a_continental_cup_under_way_takes_no_preseason_away() {
        let friendly_days = friendly_days_with_a_cup_under_way(
            Day::from_ymd(2033, 2, 1).unwrap(),
            Day::from_ymd(2033, 1, 2).unwrap(),
        );

        let weekly_rounds = ["2033-01-11", "2033-01-18", "2033-01-25"];
        assert_eq!(friendly_days, weekly_rounds.map(str::to_string).into());
    }

    /// Given the same clubs in a league that begins on 28 January, as Brazil's does
    /// When friendlies are added on 15 December, the day a Brazilian career opens
    /// Then the league gets its three weekly rounds too
    #[test]
    fn a_brazilian_career_has_a_preseason_with_a_cup_under_way() {
        let friendly_days = friendly_days_with_a_cup_under_way(
            Day::from_ymd(2033, 1, 28).unwrap(),
            Day::from_ymd(2032, 12, 15).unwrap(),
        );

        let weekly_rounds = ["2033-01-07", "2033-01-14", "2033-01-21"];
        assert_eq!(friendly_days, weekly_rounds.map(str::to_string).into());
    }

    fn friendly_days_with_a_cup_under_way(
        league_opens: Day,
        today: Day,
    ) -> std::collections::BTreeSet<String> {
        let teams: Vec<String> = (0..4).map(|i| format!("team-{i}")).collect();
        let mut league = generate_league("League", 2033, &teams, league_opens.midnight());
        league.region_id = Some("south-america".into());
        let cup = generate_knockout_cup(
            "Continental Cup",
            2032,
            &teams,
            Day::from_ymd(2032, 10, 1).unwrap().midnight(),
            CompetitionType::ContinentalClub,
            CompetitionScope::Continental,
        );
        let mut competitions = [league, cup];

        append_preseason_friendlies(&mut competitions, today);

        competitions[0]
            .fixtures
            .iter()
            .filter(|fixture| fixture.competition == FixtureCompetition::Friendly)
            .map(|fixture| fixture.date.clone())
            .collect()
    }

    #[test]
    fn preseason_reserved_dates_are_never_booked() {
        let now = Day::from_ymd(2035, 7, 1).unwrap().noon();
        let start = Day::from_ymd(2035, 8, 1).unwrap().midnight();
        let mut competitions: Vec<_> = ["south-america", "europe"]
            .into_iter()
            .map(|region| {
                let teams: Vec<String> = (0..8).map(|i| format!("{region}-{i}")).collect();
                let mut division = generate_league(region, 2035, &teams, start);
                division.region_id = Some(region.into());
                division.scope = CompetitionScope::Domestic;
                division
            })
            .collect();
        let reserved = ["2035-07-18".to_string()];

        append_preseason_friendlies(&mut competitions, now.day());
        crate::calendar_reconcile::settle_generated_calendar(
            &mut competitions,
            &std::collections::BTreeSet::from([Day::from_ymd(2035, 7, 18).unwrap()]),
            now.day(),
        );

        let mut occupied = std::collections::HashSet::new();
        for (division, expected) in competitions.iter().zip([8, 12]) {
            let friendlies: Vec<_> = division
                .fixtures
                .iter()
                .filter(|f| f.competition == FixtureCompetition::Friendly)
                .collect();
            assert_eq!(friendlies.len(), expected);
            for fixture in friendlies {
                assert!(!reserved.contains(&fixture.date));
                for club in [&fixture.home_team_id, &fixture.away_team_id] {
                    assert!(
                        occupied.insert((club, &fixture.date)),
                        "a club is booked twice"
                    );
                }
            }
        }
    }

    /// Given a league match forced onto an international window, when the generated calendar is
    /// settled, then it moves to the next free day and nothing is recorded as postponed.
    #[test]
    fn a_league_round_on_a_window_is_placed_off_it_at_generation() {
        let teams: Vec<String> = (0..2).map(|i| format!("team_{i}")).collect();
        let start = Day::from_ymd(2026, 8, 1).unwrap().midnight();
        let mut league = generate_league("Test League", 2026, &teams, start);
        league.fixtures[0].date = "2026-09-09".to_string();
        let blackout = std::collections::BTreeSet::from([Day::from_ymd(2026, 9, 9).unwrap()]);
        let mut world = vec![league];

        crate::calendar_reconcile::settle_generated_calendar(&mut world, &blackout, start.day());

        assert_eq!(world[0].fixtures[0].date, "2026-09-10");
        assert!(world[0].fixtures.iter().all(|f| f.postponement.is_none()));
    }

    /// Given a calendar without clashes, when it is settled, then not one date changes.
    #[test]
    fn a_world_without_clashes_is_unchanged_byte_for_byte() {
        let teams: Vec<String> = (0..6).map(|i| format!("team_{i}")).collect();
        let start = Day::from_ymd(2026, 8, 1).unwrap().midnight();
        let mut world = vec![generate_league("Test League", 2026, &teams, start)];
        let before = serde_json::to_string(&world).unwrap();

        crate::calendar_reconcile::settle_generated_calendar(
            &mut world,
            &Default::default(),
            start.day(),
        );

        assert_eq!(serde_json::to_string(&world).unwrap(), before);
    }

    /// Given two rounds of one league dated on consecutive days that both fall inside an
    /// international window, when the generated calendar is settled, then the rounds land on
    /// different days, at least the minimum rest apart (shifting each past the window one day at a
    /// time put both on the first free day).
    #[test]
    fn two_rounds_in_one_blackout_land_on_different_days() {
        let teams: Vec<String> = (0..2).map(|i| format!("team_{i}")).collect();
        let start = Day::from_ymd(2026, 8, 1).unwrap().midnight();
        let mut league = generate_league("Test League", 2026, &teams, start);
        league.fixtures[0].date = "2026-09-09".to_string();
        league.fixtures[1].date = "2026-09-10".to_string();
        let blackout = std::collections::BTreeSet::from([
            Day::from_ymd(2026, 9, 9).unwrap(),
            Day::from_ymd(2026, 9, 10).unwrap(),
        ]);
        let mut world = vec![league];

        crate::calendar_reconcile::settle_generated_calendar(&mut world, &blackout, start.day());

        let first = Day::parse_lenient(&world[0].fixtures[0].date).unwrap();
        let second = Day::parse_lenient(&world[0].fixtures[1].date).unwrap();
        assert!(!blackout.contains(&first) && !blackout.contains(&second));
        assert!(
            second.days_since(first).abs() >= crate::calendar_booking::MIN_GAP_DAYS,
            "{first:?} and {second:?} are closer than the minimum rest"
        );
    }

    fn resolve_scheduled_fixtures(cup: &mut League) {
        for fixture in cup.fixtures.iter_mut() {
            if fixture.status == FixtureStatus::Scheduled {
                fixture.status = FixtureStatus::Completed;
                fixture.result = Some(domain::league::MatchResult {
                    home_goals: 1,
                    away_goals: 0,
                    home_scorers: vec![],
                    away_scorers: vec![],
                    report: None,
                    home_penalties: None,
                    away_penalties: None,
                    expected_points: None,
                    unplayed: None,
                });
            }
        }
    }

    #[test]
    fn knockout_cup_seeds_byes_for_non_power_of_two_entrants() {
        let teams: Vec<String> = (0..6).map(|i| format!("team_{i}")).collect();
        let start = Day::from_ymd(2026, 9, 1).unwrap().midnight();
        let cup = generate_knockout_cup(
            "Cup",
            2026,
            &teams,
            start,
            CompetitionType::Cup,
            CompetitionScope::Domestic,
        );

        // 6 entrants -> next power of two is 8 -> 2 byes and 2 first-round ties.
        let round_one = &cup.knockout_rounds[0];
        assert_eq!(round_one.name, "Round of 6");
        assert_eq!(round_one.fixture_ids.len(), 2);
        assert_eq!(
            round_one.bye_team_ids,
            vec!["team_0".to_string(), "team_1".to_string()],
            "the first seeds receive the byes"
        );
    }

    /// Given brackets of every size a cup draws, those with byes included
    /// When a round is drawn
    /// Then it is stored under the English name saves have always held
    #[test]
    fn a_drawn_round_is_stored_under_the_name_of_its_field() {
        let start = Day::from_ymd(2026, 9, 1).unwrap().midnight();
        for (entrants, name) in [
            (2, "Final"),
            (3, "Round of 3"),
            (4, "Semifinal"),
            (6, "Round of 6"),
            (8, "Quarterfinal"),
            (16, "Round of 16"),
            (20, "Round of 20"),
            (32, "Round of 32"),
        ] {
            let teams: Vec<String> = (0..entrants).map(|i| format!("team_{i}")).collect();
            let mut cup = League::new("cup".into(), "Cup".into(), 2026, &teams);

            seed_knockout_round(&mut cup, &teams, start, FixtureCompetition::Cup);

            assert_eq!(cup.knockout_rounds[0].name, name);
        }
    }

    #[test]
    fn knockout_cup_with_byes_progresses_to_a_single_champion() {
        let teams: Vec<String> = (0..6).map(|i| format!("team_{i}")).collect();
        let start = Day::from_ymd(2026, 9, 1).unwrap().midnight();
        let mut cup = generate_knockout_cup(
            "Cup",
            2026,
            &teams,
            start,
            CompetitionType::Cup,
            CompetitionScope::Domestic,
        );

        // Resolve each round and advance until the bracket is exhausted.
        for _ in 0..5 {
            resolve_scheduled_fixtures(&mut cup);
            advance_knockout_competition_round(&mut cup);
        }

        let names: Vec<&str> = cup
            .knockout_rounds
            .iter()
            .map(|round| round.name.as_str())
            .collect();
        assert_eq!(names, vec!["Round of 6", "Semifinal", "Final"]);
        assert!(
            cup.knockout_rounds.iter().all(|round| round.completed),
            "every round should be completed"
        );

        let final_round = cup.knockout_rounds.last().unwrap();
        assert_eq!(final_round.fixture_ids.len(), 1);
    }

    #[test]
    fn regenerate_league_for_season_rebuilds_fresh_fixtures_and_standings() {
        let teams: Vec<String> = (0..4).map(|i| format!("team_{i}")).collect();
        let start = Day::from_ymd(2026, 8, 1).unwrap().midnight();
        let mut league = generate_league("Top Flight", 2026, &teams, start);
        league.fixtures[0].status = FixtureStatus::Completed;
        league.standings[0].points = 9;

        let next_start = Day::from_ymd(2027, 8, 1).unwrap().midnight();
        regenerate_league_for_season(&mut league, 2027, next_start.day());

        assert_eq!(league.season, 2027);
        assert_eq!(league.fixtures.len(), 12); // 4 teams, double round robin
        assert!(
            league
                .fixtures
                .iter()
                .all(|f| f.status == FixtureStatus::Scheduled && f.result.is_none())
        );
        assert_eq!(league.standings.len(), 4);
        assert!(
            league
                .standings
                .iter()
                .all(|s| s.points == 0 && s.played == 0)
        );
        assert_eq!(league.participant_ids.len(), 4);
    }

    #[test]
    fn regenerate_league_for_season_falls_back_to_standings_without_participants() {
        let start = Day::from_ymd(2026, 8, 1).unwrap().midnight();
        let mut league = League::new("l1".to_string(), "Legacy".to_string(), 2026, &[]);
        league.participant_ids.clear();
        league.standings = vec![
            StandingEntry::new("a".to_string()),
            StandingEntry::new("b".to_string()),
        ];

        regenerate_league_for_season(&mut league, 2027, start.day());

        assert_eq!(
            league.participant_ids,
            vec!["a".to_string(), "b".to_string()]
        );
        assert_eq!(league.fixtures.len(), 2);
    }

    #[test]
    fn regenerate_knockout_for_season_reseeds_first_round() {
        let teams: Vec<String> = (0..4).map(|i| format!("team_{i}")).collect();
        let start = Day::from_ymd(2026, 9, 1).unwrap().midnight();
        let mut cup = generate_knockout_cup(
            "Cup",
            2026,
            &teams,
            start,
            CompetitionType::Cup,
            CompetitionScope::Domestic,
        );
        cup.fixtures[0].status = FixtureStatus::Completed;

        let next_start = Day::from_ymd(2027, 9, 1).unwrap().midnight();
        regenerate_knockout_for_season(&mut cup, 2027, next_start);

        assert_eq!(cup.season, 2027);
        assert_eq!(cup.knockout_rounds.len(), 1);
        assert_eq!(cup.fixtures.len(), 2);
        assert!(
            cup.fixtures
                .iter()
                .all(|f| f.status == FixtureStatus::Scheduled)
        );
    }

    #[test]
    fn generate_league_with_odd_team_count_gives_everyone_a_full_schedule() {
        let teams: Vec<String> = (0..5).map(|i| format!("team_{i}")).collect();
        let start = Day::from_ymd(2026, 8, 1).unwrap().midnight();
        let league = generate_league("Odd League", 2026, &teams, start);

        // 5 teams, double round robin: 5 * 4 = 20 fixtures over 10 rounds
        // (each round one club has a bye).
        assert_eq!(league.fixtures.len(), 20);
        let max_matchday = league.fixtures.iter().map(|f| f.matchday).max().unwrap();
        assert_eq!(max_matchday, 10);

        for team in &teams {
            let appearances = league
                .fixtures
                .iter()
                .filter(|f| &f.home_team_id == team || &f.away_team_id == team)
                .count();
            assert_eq!(appearances, 8, "{team} must play every rival twice");
        }

        // No club plays twice on the same matchday.
        for matchday in 1..=max_matchday {
            let mut seen = std::collections::HashSet::new();
            for fixture in league.fixtures.iter().filter(|f| f.matchday == matchday) {
                assert!(seen.insert(fixture.home_team_id.clone()));
                assert!(seen.insert(fixture.away_team_id.clone()));
            }
        }

        // Every pairing occurs exactly once per leg (home and away).
        for left in &teams {
            for right in &teams {
                if left == right {
                    continue;
                }
                let count = league
                    .fixtures
                    .iter()
                    .filter(|f| &f.home_team_id == left && &f.away_team_id == right)
                    .count();
                assert_eq!(count, 1, "{left} must host {right} exactly once");
            }
        }
    }

    #[test]
    fn test_generate_league_8_teams() {
        let teams: Vec<String> = (0..8).map(|i| format!("team_{}", i)).collect();
        let start = Day::from_ymd(2026, 8, 1).unwrap().midnight();
        let league = generate_league("Test League", 2026, &teams, start);

        // 8 teams: 7 rounds * 4 matches * 2 legs = 56 fixtures
        assert_eq!(league.fixtures.len(), 56);

        // 14 matchdays (7 per leg)
        let max_md = league.fixtures.iter().map(|f| f.matchday).max().unwrap();
        assert_eq!(max_md, 14);

        // Each team plays 14 matches total
        for team in &teams {
            let count = league
                .fixtures
                .iter()
                .filter(|f| f.home_team_id == *team || f.away_team_id == *team)
                .count();
            assert_eq!(count, 14, "Team {} plays {} matches", team, count);
        }

        // 8 standings entries
        assert_eq!(league.standings.len(), 8);
    }

    #[test]
    fn test_generate_league_16_teams() {
        let teams: Vec<String> = (0..16).map(|i| format!("team_{}", i)).collect();
        let start = Day::from_ymd(2026, 8, 1).unwrap().midnight();
        let league = generate_league("Premier Division", 2026, &teams, start);

        // 16 teams: 15 rounds * 8 matches * 2 legs = 240 fixtures
        assert_eq!(league.fixtures.len(), 240);

        // 30 matchdays (15 per leg)
        let max_md = league.fixtures.iter().map(|f| f.matchday).max().unwrap();
        assert_eq!(max_md, 30);

        // Each team plays 30 matches total (15 home + 15 away)
        for team in &teams {
            let count = league
                .fixtures
                .iter()
                .filter(|f| f.home_team_id == *team || f.away_team_id == *team)
                .count();
            assert_eq!(count, 30, "Team {} plays {} matches", team, count);
        }

        // 16 standings entries
        assert_eq!(league.standings.len(), 16);

        // No team plays itself
        for f in &league.fixtures {
            assert_ne!(f.home_team_id, f.away_team_id);
        }
    }

    #[test]
    fn generate_preseason_friendlies_marks_fixtures_as_friendlies() {
        let start = Day::from_ymd(2026, 8, 1).unwrap().midnight();
        let friendlies = generate_preseason_friendlies(
            &[
                "team_1".to_string(),
                "team_2".to_string(),
                "team_3".to_string(),
                "team_4".to_string(),
            ],
            start.day(),
            3,
        );

        assert_eq!(friendlies.len(), 6);
        assert!(
            friendlies
                .iter()
                .all(|fixture| fixture.competition == FixtureCompetition::Friendly)
        );
        assert!(friendlies.iter().all(|fixture| fixture.matchday == 0));
        assert_eq!(friendlies[0].date, "2026-07-11");
        assert_eq!(friendlies[5].date, "2026-07-25");
    }

    #[test]
    fn generate_preseason_friendlies_gives_each_team_a_fixture_each_week() {
        let start = Day::from_ymd(2026, 8, 1).unwrap().midnight();
        let teams: Vec<String> = (1..=8).map(|n| format!("team_{}", n)).collect();
        let friendlies = generate_preseason_friendlies(&teams, start.day(), 4);

        assert_eq!(friendlies.len(), 16);

        for team in &teams {
            let appearances = friendlies
                .iter()
                .filter(|fixture| fixture.home_team_id == *team || fixture.away_team_id == *team)
                .count();
            assert_eq!(
                appearances, 4,
                "{team} should get one fixture per preseason week"
            );
        }
    }

    #[test]
    fn generate_preseason_friendlies_does_not_double_book_teams_on_same_day() {
        let start = Day::from_ymd(2026, 8, 1).unwrap().midnight();
        let teams: Vec<String> = (1..=16).map(|n| format!("team_{}", n)).collect();
        let friendlies = generate_preseason_friendlies(&teams, start.day(), 4);

        let unique_dates: std::collections::HashSet<_> = friendlies
            .iter()
            .map(|fixture| fixture.date.clone())
            .collect();
        assert_eq!(unique_dates.len(), 4);

        for date in unique_dates {
            for team in &teams {
                let appearances = friendlies
                    .iter()
                    .filter(|fixture| {
                        fixture.date == date
                            && (fixture.home_team_id == *team || fixture.away_team_id == *team)
                    })
                    .count();
                assert!(appearances <= 1, "{team} is double-booked on {date}");
            }
        }
    }

    #[test]
    fn regional_preseason_uses_away_team_competitive_opener() {
        let league_start = Day::from_ymd(2026, 1, 28).unwrap().midnight();
        let teams: Vec<String> = (1..=4).map(|n| format!("team_{n}")).collect();
        let mut league = generate_league("Brazil League", 2026, &teams, league_start);
        league.region_id = Some("south-america".to_string());
        league.scope = CompetitionScope::Domestic;

        let mut cup = League {
            kind: CompetitionType::Cup,
            scope: CompetitionScope::Regional,
            ..Default::default()
        };
        cup.fixtures.push(Fixture {
            postponement: None,
            id: Uuid::new_v4().to_string(),
            competition_id: "regional-cup".to_string(),
            matchday: 1,
            date: "2026-01-11".to_string(),
            home_team_id: "outsider".to_string(),
            away_team_id: "team_1".to_string(),
            competition: FixtureCompetition::Cup,
            status: FixtureStatus::Scheduled,
            result: None,
        });

        let mut competitions = vec![league, cup];
        let now = Day::from_ymd(2025, 12, 15).unwrap().midnight();
        append_preseason_friendlies(&mut competitions, now.day());
        crate::calendar_reconcile::settle_generated_calendar(
            &mut competitions,
            &Default::default(),
            now.day(),
        );

        let friendly_dates: std::collections::HashSet<&str> = competitions[0]
            .fixtures
            .iter()
            .filter(|fixture| fixture.competition == FixtureCompetition::Friendly)
            .map(|fixture| fixture.date.as_str())
            .collect();
        assert_eq!(
            friendly_dates,
            ["2025-12-21", "2025-12-28", "2026-01-04"]
                .into_iter()
                .collect()
        );
    }

    #[test]
    fn spread_fixture_dates_caps_matches_per_day() {
        // 12 groups × 4 teams → 24 fixtures per matchday when using 1 leg.
        // With max_per_day=4 each matchday must spread across 6 days.
        let competition_id = "wc";
        let start = Day::from_ymd(2026, 6, 1).unwrap().midnight();
        let max_per_day = 4;

        let mut fixtures: Vec<Fixture> = Vec::new();
        for group in 0..12_usize {
            let team_ids: Vec<String> = (0..4).map(|t| format!("g{group}t{t}")).collect();
            fixtures.extend(build_round_robin_fixtures_with(
                competition_id,
                &team_ids,
                start.day(),
                FixtureCompetition::InternationalNation,
                1,
                2,
            ));
        }

        spread_fixture_dates(&mut fixtures, start.day(), max_per_day);

        // No date should exceed max_per_day fixtures.
        let mut per_day: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
        for f in &fixtures {
            *per_day.entry(f.date.as_str()).or_default() += 1;
        }
        for (date, count) in &per_day {
            assert!(
                *count <= max_per_day,
                "date {date} has {count} fixtures, expected ≤ {max_per_day}"
            );
        }
    }

    #[test]
    fn spread_fixture_dates_keeps_matchday_order_without_overlap() {
        let start = Day::from_ymd(2026, 6, 1).unwrap().midnight();
        let teams: Vec<String> = (0..4).map(|i| format!("t{i}")).collect();
        let mut fixtures = build_round_robin_fixtures_with(
            "c",
            &teams,
            start.day(),
            FixtureCompetition::Cup,
            1,
            2,
        );

        spread_fixture_dates(&mut fixtures, start.day(), 1);

        // All matchday-1 dates must be strictly earlier than all matchday-2 dates.
        let max_md1 = fixtures
            .iter()
            .filter(|f| f.matchday == 1)
            .map(|f| f.date.as_str())
            .max()
            .unwrap();
        let min_md2 = fixtures
            .iter()
            .filter(|f| f.matchday == 2)
            .map(|f| f.date.as_str())
            .min()
            .unwrap();
        assert!(
            max_md1 < min_md2,
            "matchday 1 should end before matchday 2 starts"
        );
    }

    /// Given a four-team group playing each other once, two matches a matchday, one match a day
    /// When its fixtures are spread from 1 June
    /// Then each matchday takes two days and the next starts after a free day: 1–2, 4–5 and
    ///      7–8 June, so no side plays on consecutive days
    #[test]
    fn spread_fixture_dates_leaves_a_rest_day_between_matchdays() {
        let start = Day::from_ymd(2026, 6, 1).unwrap().midnight();
        let teams: Vec<String> = (0..4).map(|i| format!("t{i}")).collect();
        let mut fixtures = build_round_robin_fixtures_with(
            "c",
            &teams,
            start.day(),
            FixtureCompetition::Cup,
            1,
            2,
        );

        spread_fixture_dates(&mut fixtures, start.day(), 1);

        let dates_of = |matchday: u32| -> Vec<String> {
            let mut dates: Vec<String> = fixtures
                .iter()
                .filter(|fixture| fixture.matchday == matchday)
                .map(|fixture| fixture.date.clone())
                .collect();
            dates.sort();
            dates
        };
        assert_eq!(
            [dates_of(1), dates_of(2), dates_of(3)],
            [
                ["2026-06-01", "2026-06-02"].map(String::from).to_vec(),
                ["2026-06-04", "2026-06-05"].map(String::from).to_vec(),
                ["2026-06-07", "2026-06-08"].map(String::from).to_vec(),
            ]
        );
    }

    /// Given an empty field, when a knockout round is seeded, then it is skipped without a panic
    /// or an empty bracket round.
    #[test]
    fn an_empty_knockout_field_is_skipped() {
        let mut cup = League::new("empty".into(), "Empty".into(), 2034, &[]);
        let start = Day::from_ymd(2034, 7, 1).unwrap().midnight();
        seed_knockout_round(&mut cup, &[], start, FixtureCompetition::Cup);
        assert!(cup.fixtures.is_empty());
        assert!(cup.knockout_rounds.is_empty());
    }

    #[test]
    fn seed_knockout_round_groups_matches_per_day() {
        // Round of 32 (16 matches) with mpd=4 should span exactly 4 days.
        let teams: Vec<String> = (0..32).map(|i| format!("t{i}")).collect();
        let start = Day::from_ymd(2026, 7, 1).unwrap().midnight();
        let mut cup = generate_knockout_cup(
            "Cup",
            2026,
            &teams,
            start,
            CompetitionType::InternationalNation,
            domain::league::CompetitionScope::International,
        );
        cup.rules.knockout_matches_per_day = 4;
        // seed_knockout_round was already called in generate_knockout_cup with the
        // old default (mpd=1); regenerate with our updated rule.
        cup.fixtures.clear();
        cup.knockout_rounds.clear();
        seed_knockout_round(
            &mut cup,
            &teams,
            start,
            FixtureCompetition::InternationalNation,
        );

        let unique_dates: std::collections::HashSet<&str> =
            cup.fixtures.iter().map(|f| f.date.as_str()).collect();
        assert_eq!(
            unique_dates.len(),
            4,
            "16 matches at 4/day should use exactly 4 dates"
        );
    }
}
