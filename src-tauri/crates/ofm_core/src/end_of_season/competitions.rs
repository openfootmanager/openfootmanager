use super::{
    berths, continental_qualified_entrants, division_phase, division_tier, domestic_division,
    refresh_user_competition_scope, resolve_continental_fields, rollover_division, season_calendar,
    user_division,
};
use crate::game::Game;
use crate::promotion::Direction;
use domain::date::{Day, Moment};
use domain::league::{CompetitionFormat, CompetitionScope, CompetitionType};
use domain::message::{InboxMessage, MessageCategory, MessagePriority};
use std::collections::HashSet;

/// A new career stages a World Cup up to this month.
pub(crate) const LAST_SUMMER_MONTH: u32 = 8;

// Each competition keeps its own opener. The four-week break sets the earliest start.
pub(super) fn renew(
    game: &mut Game,
    season: u32,
    last_fixture_date: &str,
    closing: &HashSet<String>,
) -> u32 {
    let next_season = season + 1;
    let rollover_anchor = game.clock.now().add_days(season_calendar::BREAK_DAYS);
    renew_and_notify(game, closing, rollover_anchor, last_fixture_date);
    next_season
}

pub(super) fn renew_and_notify(
    game: &mut Game,
    closing: &HashSet<String>,
    rollover_anchor: Moment,
    last_fixture_date: &str,
) {
    let user_division_before =
        rollover_division(game).map(|division| (division.id.clone(), division.priority));
    renew_competitions(game, closing, rollover_anchor);
    notify_user_division_change(game, user_division_before, last_fixture_date);
}

/// Roll the `closing` competitions over to the next season: apply promotion/relegation
/// to domestic pyramids, regenerate fixtures and standings in place (preserving
/// each competition's identity), and keep the legacy `league` slot in sync.
///
/// `rollover_anchor` is the global trigger point (current date + 28 days). Each
/// competition advances its own edition and keeps its configured opener when
/// it is still ahead. An overdue opener is postponed to this anchor rather than
/// skipping the edition or generating unplayable past fixtures.
///
/// `closing` is the set the season end settled. Recording the season end can change the answer, so
/// it must not be asked for again here.
fn renew_competitions(game: &mut Game, closing: &HashSet<String>, rollover_anchor: Moment) {
    // Fall back to the legacy single league when no competition list exists yet.
    if game.competitions.is_empty()
        && let Some(league) = game.league.clone()
    {
        game.competitions.push(league);
    }
    if game.competitions.is_empty() {
        return;
    }
    super::closing::archive(game, closing);

    // A November finish can leave the four-week break and the opener in different years.
    let opening_day = super::season_tables(game)
        .into_iter()
        .filter(|table| closing.contains(&table.id))
        .map(|table| {
            season_calendar::next_edition(table, &game.clock, rollover_anchor)
                .start
                .day()
        })
        .min()
        .unwrap_or(rollover_anchor.day());
    let year = finals_year(game, opening_day.year());
    let WorldCupCycle {
        kickoff,
        finals_due,
        qualified_field,
    } = finish_world_cup_cycle(game, year);

    apply_promotion_relegation_and_qualification(game, closing);

    // The competitions the player has already seen the dates of: a league kept through the
    // rollover because its season has not ended. The calendar step records a move of theirs.
    let retained = left_running(game, closing);
    start_next_editions(game, closing, rollover_anchor);

    manage_international_calendar(
        game,
        opening_day,
        kickoff,
        finals_due,
        qualified_field,
        &retained,
    );
    refresh_user_competition_scope(game);
    game.sync_legacy_league();
}

/// The competitions a season's end leaves as they are.
pub(super) fn left_running(game: &Game, closing: &HashSet<String>) -> HashSet<String> {
    game.competitions_in_play()
        .iter()
        .filter(|competition| !closing.contains(&competition.id))
        .map(|competition| competition.id.clone())
        .collect()
}

/// Draws the next edition of each `closing` competition, to start on its own opening day and not
/// before `earliest_start`.
pub(super) fn start_next_editions(
    game: &mut Game,
    closing: &HashSet<String>,
    earliest_start: Moment,
) {
    for competition in game.competitions.iter_mut() {
        // A World Cup's competitions are staged once, by the international calendar.
        if crate::world_cup::is_world_cup_competition(competition)
            || !closing.contains(&competition.id)
        {
            continue;
        }
        let season_calendar::NextEdition { season, start } =
            season_calendar::next_edition(competition, &game.clock, earliest_start);
        match competition.rules.format {
            CompetitionFormat::LeagueTable => {
                crate::schedule::regenerate_league_for_season(competition, season, start.day());
            }
            CompetitionFormat::GroupAndKnockout => {
                crate::group_stage::regenerate_for_season(competition, season, start.day());
            }
            CompetitionFormat::Knockout => {
                crate::schedule::regenerate_knockout_for_season(competition, season, start);
            }
        }
    }
}

struct WorldCupCycle {
    kickoff: Moment,
    /// The year of the finals to draw. Those drawn in the last days of December kick off after it.
    finals_due: Option<i32>,
    qualified_field: Option<Vec<String>>,
}

fn needs_world_cup_draw(game: &Game, year: i32) -> bool {
    // A move can give the manager another season end before the final, or after
    // the tournament has been retired and only the champion remains.
    crate::world_cup::is_world_cup_summer(year)
        && !game
            .world_history
            .world_cup_champions
            .iter()
            .any(|record| record.year == year as u32)
        && !game
            .competitions
            .iter()
            .any(|cup| crate::world_cup::is_world_cup_finals(cup) && cup.season == year as u32)
}

/// The year, this one or one before it, whose qualifying is on file and whose finals were never
/// drawn. An older version drew them only for the year a season ended in, so a December season end
/// left the next summer's out. A season that ends on 31 December is renewed a year after them.
fn owed_finals_year(game: &Game) -> Option<i32> {
    let this_year = game.clock.today().year();
    game.competitions
        .iter()
        .filter(|campaign| crate::world_cup::is_world_cup_qualifying(campaign))
        .filter_map(|campaign| i32::try_from(campaign.season).ok())
        .filter(|year| *year <= this_year && needs_world_cup_draw(game, *year))
        .max()
}

/// The year whose finals a draw today is for: the one whose finals are owed, else `next`.
fn finals_year(game: &Game, next: i32) -> i32 {
    owed_finals_year(game).unwrap_or(next)
}

/// A move can skip both the December and spring screens. The old country's
/// season end or the yearly run then covers the coming summer, whichever comes first. The `closing`
/// leagues have just been given a new season, whose dates nobody has seen.
pub(super) fn draw_after_move(game: &mut Game, closing: &HashSet<String>) {
    let today = game.clock.today();
    let next_summer = today.year() + i32::from(today.month() > 6);
    let year = finals_year(game, next_summer);
    draw_finals(game, year, closing);
}

/// Draws finals still owed when no season end will by the summer. Called at the end of each day.
///
/// The manager's own season end draws them when it comes by August, the last month in which a new
/// career stages finals, and so does that of a country he has left. From September they wait for
/// the next season end, and are played after it, in the new year too.
pub(crate) fn draw_overdue_finals(game: &mut Game) {
    let today = game.clock.today();
    if today.month() > LAST_SUMMER_MONTH || owed_finals_year(game) != Some(today.year()) {
        return;
    }
    let left = game.world_year.decided_by.clone();
    let next_season_end = super::world_year::deciding_country(game)
        .into_iter()
        .chain(left)
        .filter_map(|country| super::world_year::last_league_day_in(game, &country, |_| true))
        .min();
    if next_season_end
        .is_some_and(|last| (last.year(), last.month()) > (today.year(), LAST_SUMMER_MONTH))
    {
        draw_finals(game, today.year(), &HashSet::new());
    }
}

fn draw_finals(game: &mut Game, year: i32, closing: &HashSet<String>) {
    if !needs_world_cup_draw(game, year) {
        return;
    }
    let today = game.clock.today();
    let cycle = finish_world_cup_cycle(game, year);
    let retained = left_running(game, closing);
    manage_international_calendar(
        game,
        today,
        cycle.kickoff,
        cycle.finals_due,
        cycle.qualified_field,
        &retained,
    );
    game.sync_legacy_league();
}

fn finish_world_cup_cycle(game: &mut Game, year: i32) -> WorldCupCycle {
    let earliest_kickoff = game.clock.now().add_days(2);
    let today = game.clock.today().to_iso();
    let finals_due = needs_world_cup_draw(game, year).then_some(year);
    let kickoff = if finals_due.is_some() {
        crate::world::start_date_for_year(year)
            .map_or(earliest_kickoff, |summer| earliest_kickoff.max(summer))
    } else {
        earliest_kickoff
    };
    let qualified_field = if finals_due.is_some() {
        // The club season can finish before the campaign's June dates play
        // out; settle whatever remains (the last matchday, the playoff) so the
        // field is derived from a finished campaign, not a truncated one.
        // Seeded per year so a reloaded save settles to the same field.
        let host = crate::world_cup::host_for_year(game, year);
        crate::world_cup::field_of_outstanding_qualifying(
            game,
            crate::world_cup::FORMAT_48.field,
            host.as_deref(),
        )
    } else {
        None
    };

    // World Cups and their qualifying are one-shot competitions: retire last
    // cycle's editions instead of regenerating them, and stage new ones when the
    // calendar says so. A full qualifying campaign spans two seasons, so an
    // in-progress campaign (its cup still ahead) survives the intermediate
    // rollover and is re-anchored below. So do finals another country's season end staged this
    // year that are still to be played: they are not drawn again.
    let cup_year = finals_due.unwrap_or(kickoff.day().year()).max(0) as u32;
    game.competitions.retain(|competition| {
        if !crate::world_cup::is_world_cup_competition(competition)
            || crate::world_cup::finals_are_still_to_play(competition, &today)
        {
            return true;
        }
        (crate::world_cup::is_world_cup_qualifying(competition)
            || crate::world_cup::is_world_cup_playoff(competition))
            && competition.season > cup_year
    });
    let remaining_ids: std::collections::HashSet<String> = game
        .competitions
        .iter()
        .map(|competition| competition.id.clone())
        .collect();
    game.followed_competition_ids
        .retain(|competition_id| remaining_ids.contains(competition_id));

    WorldCupCycle {
        kickoff,
        finals_due,
        qualified_field,
    }
}

fn apply_promotion_relegation_and_qualification(game: &mut Game, closing: &HashSet<String>) {
    // Continental qualification reflects the season just completed: capture each
    // continental field from final domestic standings and cup winners before
    // regeneration resets those standings.
    let berth_fields = resolve_continental_fields(game);
    let continental_entrants: std::collections::HashMap<String, Vec<String>> = game
        .competitions
        .iter()
        .filter(|competition| {
            competition.scope == CompetitionScope::Continental
                && competition.kind == CompetitionType::ContinentalClub
        })
        .map(|competition| {
            // Data-defined berths win when present (resolved together so the
            // cascade and cross-target exclusivity hold); otherwise fall back to
            // the inferred top-of-each-first-division + cup-winners field.
            let entrants = berth_fields
                .get(&competition.id)
                .cloned()
                .unwrap_or_else(|| continental_qualified_entrants(game, competition));
            (competition.id.clone(), entrants)
        })
        .collect();

    berths::move_clubs(&mut game.competitions, closing);

    // Re-seed continental competitions with this season's qualified entrants
    // before regeneration resets their brackets. Done as a separate pass so
    // cups that haven't started yet (no fixtures) still get new participants
    // even when the completeness guard below would otherwise skip them.
    //
    // A competition that is mid-season is the one case that must be left
    // alone: it keeps its own fixtures and standings, so handing it next
    // season's field leaves a table scoring clubs that are no longer in it and
    // fixtures between clubs it no longer lists.
    for competition in game.competitions.iter_mut() {
        if let Some(entrants) = continental_entrants.get(&competition.id)
            && entrants.len() >= 2
            && (competition.fixtures.is_empty() || closing.contains(&competition.id))
        {
            competition.participant_ids = entrants.clone();
        }
    }
}

/// Decide what the upcoming season's international calendar looks like:
/// - a World Cup summer stages the tournament in the break (no club friendlies);
/// - the season before a World Cup hosts qualifying in the windows;
/// - any other season hosts national-team friendlies in the windows.
fn manage_international_calendar(
    game: &mut Game,
    opening_day: Day,
    kickoff: Moment,
    finals_due: Option<i32>,
    qualified_field: Option<Vec<String>>,
    retained: &std::collections::HashSet<String>,
) {
    let mut published = crate::national_team::published_tournament_fixtures(game);
    published.retain(|(competition_id, _)| retained.contains(competition_id));
    let finals_on_calendar = game
        .competitions
        .iter()
        .any(crate::world_cup::is_world_cup_finals);
    if finals_due.is_some() || finals_on_calendar {
        if let Some(year) = finals_due.filter(|_| !finals_on_calendar) {
            crate::world_cup::schedule_world_cup_with_history(
                game,
                year,
                kickoff,
                &crate::world_cup::FORMAT_48,
                qualified_field,
                &published,
            );
        }
        let blackout = crate::national_team::settle_retained_calendar(game, &published);
        crate::world::foundations::settle_club_calendar(game, &blackout, retained);
        return;
    }

    let window_dates = crate::national_team::international_window_dates(opening_day);
    if window_dates.is_empty() {
        return;
    }
    let leads_into_world_cup = crate::world_cup::season_leads_into_world_cup(opening_day);
    let starts_qualifying = crate::world_cup::season_starts_world_cup_qualifying(opening_day);
    let qualifying_in_progress = game
        .competitions
        .iter()
        .any(crate::world_cup::is_world_cup_qualifying);
    if leads_into_world_cup {
        // The windows host the qualifying campaign instead of friendlies: the
        // second half of a two-season campaign continues on this season's
        // windows; a world without one (a save that started late) squeezes a
        // compressed campaign into the single remaining season.
        if qualifying_in_progress {
            crate::world_cup::continue_world_cup_qualifying_with_history(
                game,
                &window_dates,
                &published,
            );
        } else {
            crate::world_cup::schedule_world_cup_qualifying_with_history(
                game,
                opening_day.year() + 1,
                &window_dates,
                &published,
            );
        }
    } else if starts_qualifying {
        // Two summers out: the full home-and-away campaign gets under way.
        // The in-progress guard mirrors the branch above. Under the four-year
        // cadence a campaign can't still be running here, but scheduling must
        // never double up if that invariant ever bends.
        if !qualifying_in_progress {
            crate::world_cup::schedule_world_cup_qualifying_with_history(
                game,
                opening_day.year() + 2,
                &window_dates,
                &published,
            );
        }
    } else if qualifying_in_progress {
        // Unreachable under the four-year cadence, but if a campaign ever
        // survives into a neutral season, keep it anchored to this season's
        // windows rather than stacking friendlies on top of stale fixtures.
        crate::world_cup::continue_world_cup_qualifying_with_history(
            game,
            &window_dates,
            &published,
        );
    } else {
        // Keyed by the year the windows belong to, so a replay draws the same fixtures.
        let mut friendlies_rng =
            game.rng_for("national-team-friendlies", &opening_day.year().to_string());
        let today = game.clock.today().to_iso();
        let future_windows: Vec<_> = window_dates
            .into_iter()
            .filter(|date| date >= &today)
            .collect();
        crate::national_team::schedule_national_team_friendlies(
            &mut game.national_teams,
            &future_windows,
            &mut friendlies_rng,
        );
    }
    let blackout = crate::national_team::settle_retained_calendar(game, &published);
    crate::world::foundations::place_club_calendar(game, &blackout, retained);
}

/// Send a board message when the user's club starts the new season in a
/// different division of its pyramid (promoted when the new division ranks
/// higher, relegated when it ranks lower).
pub(super) fn notify_user_division_change(
    game: &mut Game,
    division_before: Option<(String, u32)>,
    date: &str,
) {
    // A manager out of work follows his last club's league, but its promotion is not his to hear
    // about from the board.
    if game.manager.team_id.is_none() {
        return;
    }
    let Some((old_division_id, old_priority)) = division_before else {
        return;
    };
    let Some(new_division) = user_division(game) else {
        return;
    };
    if new_division.id == old_division_id {
        return;
    }

    let direction = match game.competition_by_id(&old_division_id) {
        // Compare the two tables in the renewed season. Other clubs moving
        // would make last year's field differ even for a club that stayed up.
        Some(old) => {
            if let Some(division) = domestic_division(old)
                && Some(division) == domestic_division(new_division)
            {
                return;
            }
            Direction::between(
                old,
                new_division,
                &crate::world::ladder::division_order(&game.competitions),
            )
        }
        None if new_division.priority < old_priority => Direction::Up,
        None => Direction::Down,
    };
    let kind = match direction {
        Direction::Up => "promotion",
        Direction::Down => "relegation",
    };
    let division_name = new_division.name.clone();
    // A generated division's stored name is an English template; its key, country and edition let
    // the frontend name it in the player's language (a hand-made division has no key).
    let division_key = new_division.name_key.clone();
    let division_country = new_division.country_id.clone();
    let division_tier = division_tier(new_division);
    let division_phase = division_phase(new_division);
    // The renewed edition's own label: a delayed edition renews to the calendar year, which is not
    // always last season plus one.
    let renewed_season = new_division.season;
    let msg_id = super::season_letter::letter_id(game, kind, renewed_season, &new_division.id);
    if crate::inbox::already_emitted(game, &msg_id) {
        return;
    }

    let mut params = std::collections::HashMap::new();
    params.insert("division".to_string(), division_name);
    params.insert("season".to_string(), renewed_season.to_string());
    if let Some(key) = division_key {
        params.insert("divisionKey".to_string(), key);
        params.insert("divisionSeason".to_string(), renewed_season.to_string());
        if let Some(tier) = division_tier {
            params.insert("divisionTier".to_string(), tier.to_string());
        }
        if let Some(country) = division_country {
            params.insert("divisionCountry".to_string(), country);
        }
        if let Some(phase) = division_phase {
            params.insert("divisionPhase".to_string(), phase.to_string());
        }
    }

    let message = InboxMessage::new(
        msg_id,
        String::new(),
        String::new(),
        String::new(),
        date.to_string(),
    )
    .with_category(MessageCategory::BoardDirective)
    .with_priority(MessagePriority::High)
    .with_sender_role("")
    .with_i18n(
        &format!("be.msg.{kind}.subject"),
        &format!("be.msg.{kind}.body"),
        params,
    )
    .with_sender_i18n("be.sender.boardOfDirectors", "be.role.chairman");
    crate::inbox::emit(game, message);
}

/// [`renew_competitions`] for the competitions finished by now.
#[cfg(test)]
pub(super) fn regenerate_competitions_for_new_season(
    game: &mut Game,
    _next_season: u32,
    rollover_anchor: Moment,
) {
    let closing = super::closing_at_rollover(game);
    renew_competitions(game, &closing, rollover_anchor);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::end_of_season::tests::{at, calendar_game};
    use crate::end_of_season::{
        is_regenerated_at_rollover, is_season_complete, season_has_started,
    };
    use domain::league::{FixtureCompetition, FixtureStatus, League};

    fn renew(game: &mut Game, season: u32, last_fixture_date: &str) -> u32 {
        let closing = crate::end_of_season::closing_at_rollover(game);
        super::renew(game, season, last_fixture_date, &closing)
    }

    /// Given generated Argentine and Colombian divisions,
    /// When two successive rollovers replace their finished tables,
    /// Then each new edition still has only one meeting per pair.
    #[test]
    fn renewed_halves_keep_one_meeting_per_pair() {
        let mut game = calendar_game(at(2035, 1, 1));
        for country in ["AR", "CO"] {
            for index in 0..5 {
                game.teams.push(crate::world::test_fixtures::nation_team(
                    &format!("{country}-{index}"),
                    country,
                    900 - index,
                ));
            }
        }
        crate::world::ensure_multi_competition_foundations(&mut game);
        for year in [2035, 2036] {
            let now = at(year, 12, 31);
            for table in &mut game.competitions {
                for fixture in &mut table.fixtures {
                    fixture.status = FixtureStatus::Completed;
                    fixture.result = Some(domain::league::MatchResult {
                        home_goals: 1,
                        ..Default::default()
                    });
                }
            }
            game.clock.current_date = now;
            regenerate_competitions_for_new_season(&mut game, year as u32 + 1, now.add_days(28));
            for country in ["ar", "co"] {
                for phase in ["apertura", "clausura"] {
                    let id = format!("{country}-d1-{phase}");
                    let table = game.competition_by_id(&id).unwrap();
                    assert_eq!(table.season, year as u32 + 1);
                    assert_eq!(crate::schedule::league_table_legs(table), 1);
                    let mut pairs = std::collections::BTreeSet::new();
                    for fixture in table
                        .fixtures
                        .iter()
                        .filter(|f| f.counts_for_league_standings())
                    {
                        let mut pair = [&fixture.home_team_id, &fixture.away_team_id];
                        pair.sort();
                        assert!(pairs.insert(pair), "{id} repeats {pair:?}");
                    }
                    assert_eq!(pairs.len(), 10);
                }
            }
        }
    }

    fn add_division(game: &mut Game, id: &str, region: &str, start: Moment) {
        let teams: Vec<String> = (0..8).map(|i| format!("{id}-{i}")).collect();
        let mut division =
            crate::schedule::generate_league(id, start.day().year() as u32, &teams, start);
        division.id = id.into();
        division.region_id = Some(region.into());
        division.scope = CompetitionScope::Domestic;
        division.season_start_month = start.day().month() as u8;
        division.season_start_day = start.day().day() as u8;
        let today = game.clock.today().to_iso();
        for fixture in &mut division.fixtures {
            fixture.competition_id = id.into();
            if fixture.date < today {
                fixture.status = FixtureStatus::Completed;
                fixture.result = Some(domain::league::MatchResult {
                    home_goals: 1,
                    away_goals: 0,
                    ..Default::default()
                });
            }
        }
        game.competitions.push(division);
    }

    fn brazil_in_december() -> Game {
        let mut game = calendar_game(at(2029, 12, 6));
        add_division(&mut game, "br", "south-america", at(2029, 1, 28));
        game.competitions[0].country_id = Some("BR".into());
        game.competitions[0].fixtures.last_mut().unwrap().date = "2029-12-05".into();
        game.manager.hire("br-0".into());
        game
    }

    fn add_unfinished_qualifying(game: &mut Game) {
        let teams = ["nt-es", "nt-fr", "nt-de", "nt-eng"].map(str::to_string);
        let mut campaign = League::new(
            "world-cup-qualifying-2030".into(),
            "Qualifying".into(),
            2030,
            &teams,
        );
        campaign.kind = CompetitionType::InternationalNation;
        campaign.scope = CompetitionScope::International;
        campaign.groups.push(domain::league::GroupState {
            id: "group-a".into(),
            name: "A".into(),
            team_ids: teams.to_vec(),
            standings: std::mem::take(&mut campaign.standings),
        });
        campaign.fixtures = crate::schedule::build_round_robin_fixtures_with(
            &campaign.id,
            &teams,
            Day::from_ymd(2030, 3, 24).unwrap(),
            FixtureCompetition::InternationalNation,
            1,
            3,
        );
        game.competitions.push(campaign);
    }

    /// Eleven players for each of the four entrants of [`add_unfinished_qualifying`].
    fn add_entrants_squads(game: &mut Game) {
        for code in ["ES", "FR", "DE", "ENG"] {
            let id = format!("nt-{}", code.to_lowercase());
            let eleven =
                crate::test_support::natural_eleven(&format!("entrant-{code}-"), "abroad", 70);
            let mut team =
                domain::national_team::NationalTeam::new(id.clone(), id, code.to_string(), None);
            team.squad_player_ids = eleven.iter().map(|player| player.id.clone()).collect();
            game.national_teams.push(team);
            game.players.extend(eleven);
        }
    }

    /// Condition, fitness, morale and days out of each of the entrants' players.
    fn entrants_state(game: &Game) -> Vec<(u8, u8, u8, Option<u32>)> {
        let entrants = game.players.iter().filter(|p| p.id.starts_with("entrant-"));
        entrants
            .map(|p| {
                let days_out = p.injury.as_ref().map(|injury| injury.days_remaining);
                (p.condition, p.fitness, p.morale, days_out)
            })
            .collect()
    }

    /// Given a season that ends in December with three days of qualifiers left for March
    /// When the season end plays them to draw the finals
    /// Then the players are as they were, and the rankings are those of matches played in March.
    #[test]
    fn qualifiers_settled_before_their_day_do_not_reach_the_players() {
        let mut game = brazil_in_december();
        add_unfinished_qualifying(&mut game);
        add_entrants_squads(&mut game);
        let before = entrants_state(&game);
        assert_eq!(before.len(), 44);
        let mut in_march = game.clone();
        for date in ["2030-03-24", "2030-03-27", "2030-03-30"] {
            crate::world_cup::process_world_cup_fixtures_due(&mut in_march, date);
        }
        assert_ne!(entrants_state(&in_march), before, "the matches are played");

        renew(&mut game, 2029, "2029-12-05");

        assert_eq!(entrants_state(&game), before);
        let rankings = |game: &Game| {
            ["ES", "FR", "DE", "ENG"].map(|code| game.world_history.ranking_points(code))
        };
        assert_eq!(rankings(&game), rankings(&in_march));
    }

    /// Given qualifiers on 24 March, today, and on the two matchdays after it
    /// When the finals are drawn today
    /// Then the players carry today's match and neither of the other two.
    #[test]
    fn a_qualifier_on_the_day_of_the_draw_still_tires_its_players() {
        let mut game = calendar_game(at(2030, 3, 24));
        add_unfinished_qualifying(&mut game);
        add_entrants_squads(&mut game);
        let mut only_today = game.clone();
        crate::world_cup::process_world_cup_fixtures_due(&mut only_today, "2030-03-24");

        draw_finals(&mut game, 2030, &HashSet::new());

        assert_eq!(entrants_state(&game), entrants_state(&only_today));
    }

    /// Given the first season of a two-season campaign, which ends in May with three days of
    ///       qualifiers left for June
    /// When the season end plays them and carries the campaign into the next season
    /// Then the players are as they were, and the rankings are those of matches played in June.
    #[test]
    fn qualifiers_settled_in_the_middle_of_a_campaign_do_not_reach_the_players() {
        let mut game = calendar_game(at(2029, 5, 20));
        add_division(&mut game, "eng", "europe", at(2028, 8, 1));
        add_unfinished_qualifying(&mut game);
        let campaign = game.competitions.last_mut().unwrap();
        for fixture in &mut campaign.fixtures {
            fixture.date = fixture.date.replace("2030-03-", "2029-06-");
        }
        add_entrants_squads(&mut game);
        let before = entrants_state(&game);
        let mut in_june = game.clone();
        for date in ["2029-06-24", "2029-06-27", "2029-06-30"] {
            crate::world_cup::process_world_cup_fixtures_due(&mut in_june, date);
        }
        assert_ne!(entrants_state(&in_june), before, "the matches are played");

        renew(&mut game, 2028, "2029-05-19");

        let campaign = game
            .competitions
            .iter()
            .find(|c| crate::world_cup::is_world_cup_qualifying(c))
            .expect("the campaign goes on");
        assert!(
            campaign
                .fixtures
                .iter()
                .all(|f| f.status == FixtureStatus::Completed)
        );
        assert_eq!(entrants_state(&game), before);
        let rankings = |game: &Game| {
            ["ES", "FR", "DE", "ENG"].map(|code| game.world_history.ranking_points(code))
        };
        assert_eq!(rankings(&game), rankings(&in_june));
    }

    /// Given a manager whose league ends on 5 December and opens again on 3 January
    /// When the season is renewed on 6 December
    /// Then the friendlies of that day are given up, and the clubs play again from 13 December.
    #[test]
    fn a_rollover_the_day_after_the_last_match_leaves_no_friendly_on_that_day() {
        let mut game = calendar_game(at(2030, 9, 1));
        add_division(&mut game, "no", "europe", at(2030, 9, 5));
        let league = &mut game.competitions[0];
        league.country_id = Some("NO".into());
        league.season_start_month = 1;
        league.season_start_day = 3;
        crate::competition_test_support::finish(league);
        assert_eq!(
            league.fixtures.iter().map(|f| f.date.as_str()).max(),
            Some("2030-12-05")
        );
        game.manager.hire("no-0".into());
        game.clock.current_date = at(2030, 12, 6);

        renew(&mut game, 2030, "2030-12-05");

        let friendlies: std::collections::BTreeSet<&str> = game.competitions[0]
            .fixtures
            .iter()
            .filter(|f| f.competition == FixtureCompetition::Friendly)
            .map(|f| f.date.as_str())
            .collect();
        assert_eq!(
            friendlies,
            std::collections::BTreeSet::from(["2030-12-13", "2030-12-20", "2030-12-27"])
        );
    }

    fn only_finals(game: &Game) -> &League {
        let mut finals = game
            .competitions
            .iter()
            .filter(|c| crate::world_cup::is_world_cup_finals(c));
        let cup = finals.next().expect("a draw for the coming summer");
        assert!(finals.next().is_none());
        cup
    }

    fn first_day_of_finals(game: &Game) -> String {
        crate::world_cup::finals_period(only_finals(game))
            .unwrap()
            .0
            .to_iso()
    }

    /// Given a Brazilian manager whose season ends in December,
    /// When the next season opens in January of a World Cup year,
    /// Then the finals run from June to July and December brings no second draw.
    #[test]
    fn brazil_plays_one_world_cup_in_june_and_july() {
        let mut game = brazil_in_december();
        renew(&mut game, 2029, "2029-12-05");
        assert_eq!(first_day_of_finals(&game), "2030-06-01");
        for _ in 0..45 {
            let Some(date) = only_finals(&game)
                .fixtures
                .iter()
                .filter(|f| f.status == FixtureStatus::Scheduled)
                .map(|f| &f.date)
                .min()
                .cloned()
            else {
                break;
            };
            crate::world_cup::process_world_cup_fixtures_due(&mut game, &date);
        }
        let last = only_finals(&game)
            .fixtures
            .iter()
            .map(|f| &f.date)
            .max()
            .unwrap();
        assert!(last.starts_with("2030-07-"), "{last}");
        assert_eq!(game.world_history.world_cup_champions.len(), 1);

        game.clock.current_date = at(2030, 12, 6);
        crate::competition_test_support::finish(&mut game.competitions[0]);
        renew(&mut game, 2030, "2030-12-05");
        assert!(!has_world_cup_finals(&game));
        assert_eq!(game.world_history.world_cup_champions.len(), 1);
    }

    /// Given four entrants with qualifiers due in March,
    /// When Brazil draws the finals in December,
    /// Then the results change the rankings and the four entrants make up the field.
    #[test]
    fn the_december_draw_plays_the_remaining_qualifiers_first() {
        let mut game = brazil_in_december();
        add_unfinished_qualifying(&mut game);
        game.world_history.set_ranking_points("ES", 1900.0);
        renew(&mut game, 2029, "2029-12-05");

        assert_ne!(game.world_history.ranking_points("ES"), Some(1900.0));
        assert!(
            !game
                .competitions
                .iter()
                .any(crate::world_cup::is_world_cup_qualifying)
        );
        let mut field = only_finals(&game).participant_ids.clone();
        field.sort();
        assert_eq!(field, ["nt-de", "nt-eng", "nt-es", "nt-fr"]);
    }

    /// Given a league already booked for the opening day of the finals,
    /// When Brazil draws the tournament,
    /// Then the league moves its games clear of the whole tournament.
    #[test]
    fn the_december_draw_moves_league_games_off_the_finals_dates() {
        let mut game = brazil_in_december();
        add_unfinished_qualifying(&mut game);
        add_division(&mut game, "other", "europe", at(2030, 6, 1));
        let first = game.competition_by_id("other").unwrap().fixtures[0].clone();
        assert_eq!(first.date, "2030-06-01");
        renew(&mut game, 2029, "2029-12-05");

        let (start, end) = crate::world_cup::finals_period(only_finals(&game)).unwrap();
        let league = game.competition_by_id("other").unwrap();
        assert!(
            league
                .fixtures
                .iter()
                .any(|f| f.id == first.id && f.date != first.date)
        );
        assert!(league.fixtures.iter().all(|f| {
            let date = Day::parse_lenient(&f.date).unwrap();
            date < start || date > end
        }));
    }

    /// Given a manager out of work following a league that ends in November,
    /// When the four weeks off end in December but the league opens in January,
    /// Then the opening year decides the draw.
    #[test]
    fn an_unemployed_manager_gets_the_finals_for_the_next_league_opener() {
        let mut game = brazil_in_december();
        game.clock.current_date = at(2029, 11, 5);
        game.competitions[0].fixtures.last_mut().unwrap().date = "2029-11-04".into();
        game.manager
            .ensure_open_career_entry("br-0", "Club", "2029-01-01");
        game.manager.fire("2029-11-01");
        add_unfinished_qualifying(&mut game);
        renew(&mut game, 2029, "2029-11-04");
        assert_eq!(first_day_of_finals(&game), "2030-06-01");
    }

    /// Given a manager who leaves Brazil after its December draw,
    /// When England rolls over in April,
    /// Then the original summer draw survives exactly once.
    #[test]
    fn moving_from_brazil_to_england_keeps_the_december_draw() {
        let mut game = brazil_in_december();
        add_unfinished_qualifying(&mut game);
        renew(&mut game, 2029, "2029-12-05");
        let id = only_finals(&game).id.clone();
        game.competition_by_id_mut(&id).unwrap().name = "December draw".into();
        game.clock.current_date = at(2030, 4, 18);
        add_division(&mut game, "eng", "europe", at(2029, 8, 1));
        game.manager.hire("eng-0".into());
        renew(&mut game, 2029, "2030-04-17");
        assert_eq!(only_finals(&game).name, "December draw");
        assert_eq!(first_day_of_finals(&game), "2030-06-01");
    }

    /// Given a move to Brazil after its season has opened and before England finishes,
    /// When the previous English rollover reaches its anniversary in April,
    /// Then the summer draw takes place without waiting for December.
    #[test]
    fn moving_from_england_to_brazil_draws_the_finals_on_the_anniversary() {
        let mut game = calendar_game(at(2029, 4, 18));
        game.clock.current_date = at(2030, 4, 18);
        add_division(&mut game, "br", "south-america", at(2030, 1, 28));
        game.competitions[0].country_id = Some("BR".into());
        game.competitions[0].fixtures.last_mut().unwrap().date = "2030-12-05".into();
        game.manager.hire("br-0".into());
        game.world_year.known = true;
        game.world_year.decided_by = Some("ENG".into());
        game.last_season_rollover_on = Some("2029-04-18".into());
        add_unfinished_qualifying(&mut game);
        super::super::world_year::turn_on_the_anniversary(&mut game);
        assert_eq!(first_day_of_finals(&game), "2030-06-01");
        assert_eq!(game.competitions[0].season, 2030);
    }

    /// Given a July start in England and a move after Brazil has opened,
    /// When England ends before the first anniversary,
    /// Then the finals open in June without bringing the yearly work forward.
    #[test]
    fn a_first_season_move_with_a_july_anniversary_keeps_the_june_finals() {
        let mut game = calendar_game(at(2029, 7, 1));
        game.clock.current_date = at(2030, 4, 18);
        add_division(&mut game, "eng", "europe", at(2029, 8, 1));
        game.competitions[0].country_id = Some("ENG".into());
        game.manager.hire("eng-0".into());
        super::super::world_year::open_world_year(&mut game);
        add_division(&mut game, "br", "south-america", at(2030, 1, 28));
        game.competitions[1].country_id = Some("BR".into());
        game.manager.hire("br-0".into());
        add_unfinished_qualifying(&mut game);
        super::super::closing::close_finished_countries(&mut game);
        assert_eq!(first_day_of_finals(&game), "2030-06-01");
        assert!(game.last_season_rollover_on.is_none());
        assert_eq!(game.competitions[0].season, 2030);
    }

    /// Given a career begun in July in England, whose first season runs into July 2030, and a move
    /// after Brazil has opened,
    /// When the first anniversary comes before England has finished,
    /// Then the finals open two days later instead of being left out.
    #[test]
    fn a_first_season_that_runs_past_june_still_has_its_world_cup() {
        let mut game = calendar_game(at(2029, 7, 1));
        game.clock.current_date = at(2030, 7, 1);
        add_division(&mut game, "eng", "europe", at(2029, 8, 1));
        add_division(&mut game, "br", "south-america", at(2030, 1, 28));
        for (league, (country, last_day)) in game
            .competitions
            .iter_mut()
            .zip([("ENG", "2030-07-08"), ("BR", "2030-12-05")])
        {
            league.country_id = Some(country.into());
            let last = league.fixtures.last_mut().unwrap();
            last.date = last_day.into();
            last.status = FixtureStatus::Scheduled;
            last.result = None;
        }
        game.manager.hire("br-0".into());
        game.world_year.known = true;
        game.world_year.decided_by = Some("ENG".into());
        add_unfinished_qualifying(&mut game);
        super::super::world_year::turn_on_the_anniversary(&mut game);
        assert_eq!(first_day_of_finals(&game), "2030-07-03");
    }

    /// A save of a Brazilian career from February 2030, whose December season end drew no finals.
    /// The season it is in ends on `last_day`.
    fn finals_never_drawn(last_day: &str) -> Game {
        let mut game = calendar_game(at(2029, 7, 1));
        game.clock.current_date = at(2030, 2, 13);
        add_division(&mut game, "br", "south-america", at(2030, 1, 28));
        game.competitions[0].country_id = Some("BR".into());
        game.competitions[0].fixtures.last_mut().unwrap().date = last_day.into();
        game.manager.hire("br-0".into());
        game.world_year.known = true;
        game.world_year.decided_by = Some("BR".into());
        add_unfinished_qualifying(&mut game);
        game
    }

    /// Given a Brazilian save whose December season end left the coming finals out,
    /// When its first day ends,
    /// Then they are drawn for June.
    #[test]
    fn a_save_that_owes_this_summers_finals_draws_them_the_first_day() {
        let mut game = finals_never_drawn("2030-12-05");
        crate::turn::process_day(&mut game);
        assert_eq!(first_day_of_finals(&game), "2030-06-01");
    }

    /// Given a manager whose season ends in May, and one who has left a country still in play,
    /// When a day ends in February with the finals yet to be drawn,
    /// Then the draw is left to that season end.
    #[test]
    fn finals_a_season_end_will_draw_are_not_drawn_early() {
        let ends_in_may = finals_never_drawn("2030-05-10");
        let mut has_moved = finals_never_drawn("2030-12-05");
        has_moved.world_year.decided_by = Some("ENG".into());
        add_division(&mut has_moved, "eng", "europe", at(2029, 8, 1));
        let england = has_moved.competitions.last_mut().unwrap();
        england.country_id = Some("ENG".into());
        england.fixtures.last_mut().unwrap().date = "2030-04-20".into();
        for mut game in [ends_in_may, has_moved] {
            draw_overdue_finals(&mut game);
            assert!(!has_world_cup_finals(&game));
        }
    }

    /// Given the same save loaded too late for the summer,
    /// When Brazil's season ends in December 2030,
    /// Then the finals are played then rather than left out.
    #[test]
    fn finals_still_owed_in_december_follow_the_season_end() {
        let mut game = finals_never_drawn("2030-12-05");
        for fixture in &mut game.competitions[0].fixtures {
            fixture.status = FixtureStatus::Completed;
            fixture.result = Some(Default::default());
        }
        game.clock.current_date = at(2030, 12, 6);
        renew(&mut game, 2030, "2030-12-05");
        assert_eq!(first_day_of_finals(&game), "2030-12-08");
        assert_eq!(only_finals(&game).season, 2030);
    }

    /// Given finals still owed on 30 December,
    /// When the season ends and they kick off on New Year's Day,
    /// Then they are still the finals of the year before.
    #[test]
    fn finals_drawn_in_the_last_days_of_december_keep_their_year() {
        let mut game = finals_never_drawn("2030-12-05");
        crate::competition_test_support::finish(&mut game.competitions[0]);
        game.clock.current_date = at(2030, 12, 30);
        renew(&mut game, 2030, "2030-12-05");
        assert_eq!(first_day_of_finals(&game), "2031-01-01");
        assert_eq!(only_finals(&game).season, 2030);
        assert_eq!(only_finals(&game).name, "World Cup 2030");
    }

    /// Given finals still owed by a career whose league ends on 31 December,
    /// When the season is renewed on New Year's Day,
    /// Then they are drawn then, as the finals of the year before.
    #[test]
    fn finals_owed_across_new_year_follow_the_season_end() {
        let mut game = finals_never_drawn("2030-12-31");
        crate::competition_test_support::finish(&mut game.competitions[0]);
        game.clock.current_date = at(2031, 1, 1);
        renew(&mut game, 2030, "2030-12-31");
        assert_eq!(first_day_of_finals(&game), "2031-01-03");
        assert_eq!(only_finals(&game).season, 2030);
    }

    /// Given a country the manager has left, whose next season opens on the day the finals do,
    /// When it closes and the finals are drawn on the same day,
    /// Then the matches that make way for them are not shown as postponed: nobody has seen their dates.
    #[test]
    fn a_new_season_that_makes_way_for_the_finals_is_not_postponed() {
        let mut game = calendar_game(at(2029, 7, 1));
        game.clock.current_date = at(2030, 4, 18);
        add_division(&mut game, "eng", "europe", at(2029, 8, 1));
        game.competitions[0].country_id = Some("ENG".into());
        game.competitions[0].season_start_month = 6;
        game.competitions[0].season_start_day = 1;
        game.manager.hire("eng-0".into());
        super::super::world_year::open_world_year(&mut game);
        add_division(&mut game, "br", "south-america", at(2030, 1, 28));
        game.competitions[1].country_id = Some("BR".into());
        game.manager.hire("br-0".into());
        add_unfinished_qualifying(&mut game);

        super::super::closing::close_finished_countries(&mut game);

        let (start, end) = crate::world_cup::finals_period(only_finals(&game)).unwrap();
        let england = &game.competitions[0];
        assert_eq!(england.season, 2030);
        let mut league_matches = england
            .fixtures
            .iter()
            .filter(|f| f.counts_for_league_standings());
        assert!(league_matches.all(|f| f.date < start.to_iso() || f.date > end.to_iso()));
        assert!(england.fixtures.iter().all(|f| f.postponement.is_none()));
    }

    /// Given an English season ending after the usual summer kickoff,
    /// When the new season is drawn,
    /// Then the first match still has two days of notice.
    #[test]
    fn a_late_rollover_leaves_two_days_before_the_finals() {
        let mut game = calendar_game(at(2030, 6, 10));
        add_division(&mut game, "eng", "europe", at(2029, 8, 1));
        add_unfinished_qualifying(&mut game);
        renew(&mut game, 2029, "2030-06-09");
        assert_eq!(first_day_of_finals(&game), "2030-06-12");
    }

    fn initialize_rollover_calendar(game: &mut Game) {
        let now = game.clock.now();
        let retained = game
            .competitions
            .iter()
            .filter(|competition| !is_regenerated_at_rollover(competition))
            .map(|competition| competition.id.clone())
            .collect();
        manage_international_calendar(
            game,
            now.add_days(28).day(),
            now.add_days(2),
            None,
            None,
            &retained,
        );
    }

    fn assert_no_past_scheduled_fixtures(game: &Game) {
        let today = game.clock.today().to_iso();
        assert!(
            game.competitions
                .iter()
                .flat_map(|c| &c.fixtures)
                .all(|f| { f.status != FixtureStatus::Scheduled || f.date >= today }),
            "no Scheduled fixture may predate the clock"
        );
    }

    fn retained_division_receives_no_friendlies(id: &str, now: Moment, start: Moment) {
        let mut game = calendar_game(now);
        add_division(&mut game, id, "south-america", start);
        assert!(season_has_started(&game.competitions[0]));
        assert!(
            game.competitions[0]
                .fixtures
                .iter()
                .any(|f| f.status == FixtureStatus::Scheduled)
        );
        let count = game.competitions[0].fixtures.len();

        initialize_rollover_calendar(&mut game);

        assert_no_past_scheduled_fixtures(&game);
        assert_eq!(
            game.competitions[0].fixtures.len(),
            count,
            "{id} retains its schedule"
        );
        assert!(
            game.competitions[0]
                .fixtures
                .iter()
                .all(|f| { f.competition != FixtureCompetition::Friendly }),
            "a retained {id} receives no preseason friendlies"
        );
    }

    fn regenerated_division_receives_future_friendlies(
        id: &str,
        region: &str,
        now: Moment,
        next_start: Moment,
        expected: usize,
    ) {
        let mut game = calendar_game(now);
        add_division(
            &mut game,
            id,
            region,
            next_start.with_year(next_start.day().year() - 1).unwrap(),
        );
        assert!(
            game.competitions[0]
                .fixtures
                .iter()
                .all(|f| f.status == FixtureStatus::Completed)
        );
        crate::schedule::regenerate_league_for_season(
            &mut game.competitions[0],
            next_start.day().year() as u32,
            next_start.day(),
        );
        assert_eq!(game.competitions[0].season, next_start.day().year() as u32);
        assert!(
            game.competitions[0]
                .standings
                .iter()
                .all(|row| row.played == 0)
        );

        initialize_rollover_calendar(&mut game);

        assert_no_past_scheduled_fixtures(&game);
        assert_eq!(
            game.competitions[0]
                .fixtures
                .iter()
                .filter(|f| { f.competition == FixtureCompetition::Friendly })
                .count(),
            expected,
            "{id} keeps all remaining preseason slots"
        );
    }

    /// Given a division kept through the rollover because its season has not ended, with a match
    /// the player has already seen dated on the coming season's first international window,
    /// When the rollover settles the calendar,
    /// Then the match moves off the window, is recorded as postponed from the date the player saw,
    ///      and the user, whose club plays in it, is told.
    #[test]
    fn a_retained_divisions_match_moved_at_rollover_is_marked_postponed_and_announced() {
        let mut game = calendar_game(at(2035, 6, 20));
        add_division(&mut game, "ar-d1-apertura", "south-america", at(2035, 4, 1));
        let last = game.competitions[0]
            .fixtures
            .iter()
            .rposition(|f| f.status == FixtureStatus::Scheduled)
            .expect("the division still has matches to play");
        game.competitions[0].fixtures[last].date = "2035-09-09".to_string();
        let seen_id = game.competitions[0].fixtures[last].id.clone();
        let user_club = game.competitions[0].fixtures[last].home_team_id.clone();
        game.manager.hire(user_club);

        // Through the production path, so the derivation of the retained set is the one the
        // game runs: the division is kept (its season has not ended), not regenerated.
        regenerate_competitions_for_new_season(&mut game, 2036, at(2035, 7, 18));

        let moved = game.competitions[0]
            .fixtures
            .iter()
            .find(|f| f.id == seen_id)
            .expect("the match is kept");
        assert_ne!(moved.date, "2035-09-09");
        let postponement = moved
            .postponement
            .as_ref()
            .expect("a moved match is marked");
        assert_eq!(postponement.original_date, "2035-09-09");
        assert_eq!(
            postponement.reason,
            domain::league::RescheduleReason::InternationalWindow
        );
        assert_eq!(
            game.messages
                .iter()
                .filter(|m| m.subject_key.as_deref() == Some("be.msg.matchesMoved.subject"))
                .count(),
            1
        );
    }

    /// Given a published friendly on a tournament date and a club fixture nearby,
    /// when the World Cup rollover branch settles the calendar,
    /// then the friendly is retained and moved, and the club calendar clears the call-up.
    #[test]
    fn a_kept_friendly_moves_around_a_tournament_without_double_booking_players() {
        use domain::league::{Fixture, Postponement, RescheduleReason};
        use domain::national_team::NationalTeam;
        let mut game = calendar_game(at(2030, 5, 1));
        for id in ["nt-eng", "nt-fr"] {
            let mut team = NationalTeam::new(id.into(), id.into(), id.into(), None);
            team.squad_player_ids.push(format!("player-{id}"));
            game.national_teams.push(team);
        }
        game.national_teams[0].fixtures.push(Fixture {
            id: "published".into(),
            competition_id: "international-friendlies".into(),
            date: "2030-06-09".into(),
            home_team_id: "nt-eng".into(),
            away_team_id: "nt-fr".into(),
            competition: FixtureCompetition::InternationalNation,
            ..Default::default()
        });
        let mut tournament = League::new(
            "nation-cup".into(),
            "Nations".into(),
            2030,
            &["nt-eng".into(), "nt-fr".into()],
        );
        tournament.kind = CompetitionType::InternationalNation;
        tournament.scope = CompetitionScope::International;
        tournament.fixtures.push(Fixture {
            id: "cup-match".into(),
            competition_id: tournament.id.clone(),
            date: "2030-06-09".into(),
            home_team_id: "nt-eng".into(),
            away_team_id: "nt-fr".into(),
            competition: FixtureCompetition::InternationalNation,
            ..Default::default()
        });
        game.competitions.push(tournament);
        add_division(&mut game, "league", "europe", at(2030, 6, 12));
        game.competitions[1].fixtures.truncate(1);
        manage_international_calendar(
            &mut game,
            Day::from_ymd(2030, 7, 1).unwrap(),
            at(2030, 6, 1),
            Some(2030),
            None,
            &Default::default(),
        );
        let fixtures: Vec<_> = game
            .national_teams
            .iter()
            .flat_map(|team| &team.fixtures)
            .collect();
        assert_eq!(
            fixtures.len(),
            1,
            "a tournament must not erase the published friendly"
        );
        assert_eq!(fixtures[0].id, "published");
        assert_eq!(fixtures[0].date, "2030-06-12");
        assert_eq!(
            fixtures[0].postponement,
            Some(Postponement {
                original_date: "2030-06-09".into(),
                reason: RescheduleReason::InternationalWindow,
            })
        );
        let club_match = &game.competitions[1].fixtures[0];
        let national_day = Day::parse_lenient(&fixtures[0].date).unwrap();
        let club_day = Day::parse_lenient(&club_match.date).unwrap();
        assert!(!crate::calendar_booking::too_close(national_day, club_day));
        assert_eq!(crate::calendar_repair::repair_loaded_calendar(&mut game), 0);
    }

    /// Given a rollover during an active qualifying campaign and a club match on a qualifying
    /// window, when the campaign continues, then placement moves the match and load repair is idle.
    #[test]
    fn continuing_qualifying_settles_club_matches_before_reload() {
        let mut game = calendar_game(at(2033, 6, 20));
        let first_windows =
            crate::national_team::international_window_dates(Day::from_ymd(2032, 7, 1).unwrap());
        crate::world_cup::schedule_world_cup_qualifying(&mut game, 2034, &first_windows);
        let qualifier = game
            .competitions
            .iter()
            .find(|c| crate::world_cup::is_world_cup_qualifying(c))
            .expect("a qualifying campaign exists");
        assert!(
            qualifier
                .fixtures
                .iter()
                .any(|f| f.status == FixtureStatus::Scheduled)
        );
        add_division(&mut game, "league", "europe", at(2033, 9, 11));
        let club_match = game.competitions.last().unwrap().fixtures[0].id.clone();
        assert_eq!(
            game.competitions.last().unwrap().fixtures[0].date,
            "2033-09-11"
        );
        game.competitions.last_mut().unwrap().fixtures.truncate(1);
        manage_international_calendar(
            &mut game,
            Day::from_ymd(2033, 7, 18).unwrap(),
            at(2033, 6, 22),
            None,
            None,
            &Default::default(),
        );
        let fixture = game
            .competitions
            .iter()
            .flat_map(|c| &c.fixtures)
            .find(|f| f.id == club_match)
            .unwrap();
        assert_ne!(
            fixture.date, "2033-09-11",
            "the qualifying window must be cleared"
        );
        let before = serde_json::to_value(&game.competitions).unwrap();
        let notices = game.messages.len();
        assert_eq!(crate::calendar_repair::repair_loaded_calendar(&mut game), 0);
        assert_eq!(serde_json::to_value(&game.competitions).unwrap(), before);
        assert_eq!(game.messages.len(), notices);
    }

    /// Given a competition with a match on an international window, when rollover settles the
    /// calendar, then every competitive fixture survives even if its date moves.
    #[test]
    fn rollover_settlement_keeps_every_competitive_fixture() {
        let mut game = calendar_game(at(2033, 6, 20));
        add_division(&mut game, "league", "europe", at(2033, 9, 9));
        let ids = |game: &Game| -> std::collections::BTreeSet<String> {
            game.competitions
                .iter()
                .filter(|c| c.id == "league")
                .flat_map(|c| &c.fixtures)
                .filter(|f| f.competition != FixtureCompetition::Friendly)
                .map(|f| f.id.clone())
                .collect()
        };
        let before = ids(&game);
        assert!(!before.is_empty());
        initialize_rollover_calendar(&mut game);
        assert_eq!(
            ids(&game),
            before,
            "rollover settlement must not lose competitive fixtures"
        );
    }

    /// Given a World Cup year, where the rollover returns before the windows and friendlies, and
    /// two regenerated competitions whose dates clash for one club,
    /// When the rollover builds the international calendar,
    /// Then the clash is still settled and no friendly is added.
    #[test]
    fn the_world_cup_year_branch_still_settles_club_clashes() {
        let mut game = calendar_game(at(2035, 6, 20));
        let first_division_club = "ar-d1-apertura-0".to_string();
        add_division(&mut game, "ar-d1-apertura", "south-america", at(2035, 9, 1));
        let league_day = game.competitions[0].fixtures[0].date.clone();
        let mut cup = League::new("cup".into(), "Cup".into(), 2035, &[]);
        cup.id = "cup".into();
        cup.rules.format = CompetitionFormat::Knockout;
        cup.fixtures.push(domain::league::Fixture {
            id: "tie".into(),
            competition_id: "cup".into(),
            date: league_day.clone(),
            home_team_id: first_division_club,
            away_team_id: "outsider".into(),
            competition: FixtureCompetition::Cup,
            ..Default::default()
        });
        game.competitions.push(cup);
        // An existing tournament, so the branch has nothing to schedule.
        let mut world_cup = League::new("world-cup".into(), "World Cup".into(), 2035, &[]);
        world_cup.id = "world-cup".into();
        world_cup.kind = CompetitionType::InternationalNation;
        world_cup.scope = CompetitionScope::International;
        game.competitions.push(world_cup);

        manage_international_calendar(
            &mut game,
            Day::from_ymd(2035, 7, 18).unwrap(),
            at(2035, 6, 22),
            Some(2035),
            None,
            &Default::default(),
        );

        let tie = game.competitions[1].fixtures[0].date.clone();
        assert!(
            game.competitions[0]
                .fixtures
                .iter()
                .filter(|f| {
                    f.home_team_id == "ar-d1-apertura-0" || f.away_team_id == "ar-d1-apertura-0"
                })
                .all(|f| {
                    let apart = Day::parse_lenient(&f.date)
                        .unwrap()
                        .days_since(Day::parse_lenient(&tie).unwrap())
                        .abs();
                    apart >= crate::calendar_booking::MIN_GAP_DAYS
                }),
            "the league and the cup tie of one club are inside the rest window"
        );
        assert!(
            game.competitions
                .iter()
                .flat_map(|c| &c.fixtures)
                .all(|f| f.competition != FixtureCompetition::Friendly)
        );
    }

    /// Given a retained club fixture on an international window when a career rolls into a
    /// World Cup year, when the rollover settles its calendar, then the fixture avoids the window
    /// and a subsequent load repair changes nothing or announces another postponement.
    #[test]
    fn world_cup_rollover_settles_international_windows_before_reload() {
        let start = crate::world::start_date_for_year(2030).unwrap();
        assert_eq!(start.day(), Day::from_ymd(2030, 6, 1).unwrap());
        let mut game = calendar_game(start);
        game.clock.current_date = at(2034, 6, 1);
        add_division(&mut game, "retained", "south-america", at(2034, 9, 9));
        game.competitions[0].fixtures.truncate(1);
        let fixture = &game.competitions[0].fixtures[0];
        assert_eq!(fixture.date, "2034-09-09", "the premise: a window fixture");
        assert_eq!(fixture.status, FixtureStatus::Scheduled);
        let fixture_id = fixture.id.clone();
        game.manager.hire(fixture.home_team_id.clone());
        assert!(!is_regenerated_at_rollover(&game.competitions[0]));
        assert!(crate::world_cup::is_world_cup_summer(
            game.clock.today().add_days(2).year()
        ));
        let blackout =
            crate::national_team::international_blackout_around(&game, game.clock.today());
        assert!(blackout.contains(&Day::from_ymd(2034, 9, 9).unwrap()));

        regenerate_competitions_for_new_season(&mut game, 2035, at(2034, 6, 29));

        let fixture = game
            .competitions
            .iter()
            .flat_map(|c| &c.fixtures)
            .find(|f| f.id == fixture_id)
            .expect("the retained fixture survives");
        assert_ne!(
            fixture.date, "2034-09-09",
            "the rollover must move the window fixture"
        );
        let blackout =
            crate::national_team::international_blackout_around(&game, game.clock.today());
        for fixture in game
            .competitions
            .iter()
            .flat_map(|c| &c.fixtures)
            .filter(|f| {
                f.competition != FixtureCompetition::InternationalNation
                    && f.status == FixtureStatus::Scheduled
            })
        {
            let date = Day::parse_lenient(&fixture.date).unwrap();
            assert!(
                !blackout.contains(&date),
                "{} remains on a window",
                fixture.id
            );
        }
        let before = serde_json::to_value(&game.competitions).unwrap();
        let messages = game.messages.len();
        assert_eq!(crate::calendar_repair::repair_loaded_calendar(&mut game), 0);
        assert_eq!(serde_json::to_value(&game.competitions).unwrap(), before);
        assert_eq!(game.messages.len(), messages);
    }

    /// Given a cup whose final was postponed past the rollover, so its edition is not finished,
    /// When the rollover regenerates the competitions,
    /// Then the edition is kept with its unplayed final: it is played or moved by the sweep, never
    ///      dropped.
    #[test]
    fn an_unplayed_cup_edition_is_not_dropped_at_rollover() {
        let mut game = calendar_game(at(2033, 7, 1));
        let mut cup = crate::competition_test_support::cup(8);
        let final_round = cup.knockout_rounds.last_mut().expect("a cup has a final");
        final_round.completed = false;
        let final_id = final_round.fixture_ids[0].clone();
        let unplayed = cup
            .fixtures
            .iter_mut()
            .find(|fixture| fixture.id == final_id)
            .expect("the final is a fixture");
        unplayed.status = FixtureStatus::Scheduled;
        unplayed.result = None;
        let season = cup.season;
        game.competitions.push(cup);

        regenerate_competitions_for_new_season(&mut game, season + 1, at(2033, 7, 1));

        let kept = &game.competitions[0];
        assert_eq!(kept.season, season, "the edition was not replaced");
        assert!(
            kept.fixtures
                .iter()
                .any(|fixture| fixture.id == final_id && fixture.status == FixtureStatus::Scheduled),
            "the postponed final is still to be played"
        );
    }

    /// Given a cup whose edition is finished, When the rollover regenerates, Then it starts the next
    /// edition: the guard above must not keep a finished cup.
    #[test]
    fn a_finished_cup_is_regenerated_at_rollover() {
        let mut game = calendar_game(at(2033, 7, 1));
        let cup = crate::competition_test_support::cup(8);
        let season = cup.season;
        game.competitions.push(cup);

        regenerate_competitions_for_new_season(&mut game, season + 1, at(2033, 7, 1));

        let renewed = &game.competitions[0];
        assert!(renewed.season > season, "a new edition");
        assert!(!renewed.fixtures.is_empty(), "with its ties scheduled");
        assert!(
            renewed
                .fixtures
                .iter()
                .all(|fixture| fixture.status == FixtureStatus::Scheduled)
        );
    }

    /// Given a club that moves division at a rollover whose renewed edition carries a different
    /// season label than "last season plus one" (a delayed edition renews to the calendar year),
    /// When the board writes to the user,
    /// Then the message names the renewed edition, in its id and in its text.
    #[test]
    fn the_division_change_message_uses_the_renewed_edition() {
        let mut game = calendar_game(at(2035, 7, 1));
        add_division(&mut game, "eng-d2", "europe", at(2035, 8, 1));
        game.competitions[0].priority = 1;
        game.competitions[0].season = 2036;
        game.manager.hire("eng-d2-0".to_string());

        notify_user_division_change(&mut game, Some(("eng-d3".to_string(), 2)), "2035-07-01");

        let message = game
            .messages
            .iter()
            .find(|message| message.id.starts_with("promotion_"))
            .expect("a promotion to a higher-ranked division is announced");
        assert_eq!(message.id, "promotion_2036");
        assert_eq!(message.i18n_params["season"], "2036");
    }

    /// Given the user's league whose last round is played but one match, postponed past it, is not,
    /// When the season-over check is made, Then the season is not over; once that match is played,
    /// it is. "Season over" means every fixture is played, wherever the calendar put the last one.
    #[test]
    fn season_over_means_all_fixtures_played() {
        let mut game = calendar_game(at(2035, 7, 1));
        add_division(&mut game, "eng-d1", "europe", at(2034, 8, 1));
        game.manager.hire("eng-d1-0".to_string());
        for fixture in &mut game.competitions[0].fixtures {
            fixture.status = FixtureStatus::Completed;
            fixture.result = Some(domain::league::MatchResult::default());
        }
        let postponed = game.competitions[0].fixtures.len() - 1;
        game.competitions[0].fixtures[postponed].status = FixtureStatus::Scheduled;
        game.competitions[0].fixtures[postponed].result = None;
        game.competitions[0].fixtures[postponed].date = "2035-09-20".to_string();
        game.sync_legacy_league();
        assert!(
            !is_season_complete(&game),
            "one match is still to be played"
        );

        game.competitions[0].fixtures[postponed].status = FixtureStatus::Completed;
        game.competitions[0].fixtures[postponed].result =
            Some(domain::league::MatchResult::default());
        game.sync_legacy_league();
        assert!(is_season_complete(&game), "every fixture is played");
    }

    /// Given a cup the completion hook has already renewed, When the rollover regenerates the
    /// competitions, Then the cup is not renewed a second time and its finished edition is archived
    /// once: renewal changes the state both the hook and the rollover test.
    #[test]
    fn a_cup_renewed_by_the_hook_is_not_renewed_again_at_the_rollover() {
        let mut game = calendar_game(at(2034, 7, 1));
        let mut finished = crate::competition_test_support::cup(8);
        finished.season = 2033;
        finished.season_start_month = 7;
        finished.season_start_day = 20;
        let season = finished.season;
        game.competitions.push(finished);

        assert_eq!(
            crate::turn::cup_renewal::renew_finished_cups(&mut game, "2034-07-01"),
            1
        );
        let renewed = game.competitions[0].clone();
        assert_eq!(
            renewed.fixtures.len(),
            4,
            "the hook drew four quarterfinals"
        );

        regenerate_competitions_for_new_season(&mut game, season + 1, at(2034, 7, 1));

        let blackout =
            crate::national_team::international_blackout_around(&game, game.clock.today());
        let mut after = game.competitions[0].clone();
        assert_eq!(after.fixtures.len(), renewed.fixtures.len());
        for (fixture, original) in after.fixtures.iter_mut().zip(&renewed.fixtures) {
            assert_eq!(fixture.id, original.id, "the hook's fixture survives");
            let old_date = Day::parse_lenient(&original.date).unwrap();
            let new_date = Day::parse_lenient(&fixture.date).unwrap();
            assert!(
                blackout.contains(&old_date),
                "the published date clashes with the finals"
            );
            assert!(
                !blackout.contains(&new_date),
                "the moved date avoids the finals"
            );
            let postponement = fixture
                .postponement
                .as_ref()
                .expect("the published date was moved");
            assert_eq!(postponement.original_date, original.date);
            assert_eq!(
                postponement.reason,
                domain::league::RescheduleReason::InternationalWindow
            );
            fixture.date = original.date.clone();
            fixture.postponement = original.postponement.clone();
        }
        assert_eq!(
            serde_json::to_value(&after).unwrap(),
            serde_json::to_value(&renewed).unwrap(),
            "apart from justified postponements the hook's edition is unchanged"
        );
        assert_eq!(game.edition_archive.len(), 1);
    }

    /// Given a cup kept at the rollover because its final was postponed past it, When the final is
    /// played, Then the day's hook renews the cup without waiting for the next rollover.
    #[test]
    fn a_cup_that_finishes_after_the_rollover_is_renewed_without_waiting() {
        let mut game = calendar_game(at(2034, 7, 1));
        let mut cup = crate::competition_test_support::cup(8);
        cup.season = 2033;
        cup.season_start_month = 7;
        cup.season_start_day = 20;
        let season = cup.season;
        let final_round = cup.knockout_rounds.last_mut().expect("a final");
        final_round.completed = false;
        let final_id = final_round.fixture_ids[0].clone();
        let final_tie = cup
            .fixtures
            .iter_mut()
            .find(|fixture| fixture.id == final_id)
            .unwrap();
        let played = final_tie.result.take();
        final_tie.status = FixtureStatus::Scheduled;
        game.competitions.push(cup);
        regenerate_competitions_for_new_season(&mut game, season + 1, at(2034, 7, 1));
        assert_eq!(game.competitions[0].season, season, "kept at the rollover");

        // The postponed final is played.
        let cup = &mut game.competitions[0];
        if let Some(fixture) = cup
            .fixtures
            .iter_mut()
            .find(|fixture| fixture.id == final_id)
        {
            fixture.status = FixtureStatus::Completed;
            fixture.result = played;
        }
        crate::schedule::advance_knockout_competition_round(cup);
        assert_eq!(
            crate::turn::cup_renewal::renew_finished_cups(&mut game, "2034-07-02"),
            1
        );

        assert!(game.competitions[0].season > season, "renewed at once");
        assert_eq!(game.edition_archive.len(), 1);
    }

    /// Given a domestic cup the hook has renewed before the rollover, in a country whose league is
    /// still on the finished season,
    /// When the continental field is worked out at the rollover,
    /// Then the cup's winner qualifies: the archived edition holds it.
    #[test]
    fn a_cup_renewed_by_the_hook_still_qualifies_its_winner_at_the_rollover() {
        let mut game = calendar_game(at(2034, 7, 1));
        let mut cup = crate::competition_test_support::cup(8);
        cup.season = 2033;
        cup.season_start_month = 7;
        cup.season_start_day = 20;
        cup.kind = CompetitionType::Cup;
        cup.scope = CompetitionScope::Domestic;
        cup.country_id = Some("ES".to_string());
        cup.region_id = Some("europe".to_string());
        let winner = crate::world_cup::world_cup_champion(&cup).expect("a finished cup");
        let mut league = crate::competition_test_support::table(4, 2);
        league.season = 2033;
        league.kind = CompetitionType::League;
        league.scope = CompetitionScope::Domestic;
        league.country_id = Some("ES".to_string());
        league.region_id = Some("europe".to_string());
        let mut continental = League::new("europe-cup".into(), "Europe".into(), 2033, &[]);
        continental.kind = CompetitionType::ContinentalClub;
        continental.scope = CompetitionScope::Continental;
        continental.required_region_ids = vec!["europe".to_string()];
        game.competitions = vec![league, cup, continental];

        assert_eq!(
            crate::turn::cup_renewal::renew_finished_cups(&mut game, "2034-07-01"),
            1
        );
        let europe = game
            .competitions
            .iter()
            .find(|c| c.id == "europe-cup")
            .unwrap();
        let field = continental_qualified_entrants(&game, europe);

        assert!(
            field.contains(&winner),
            "{winner} is missing from {field:?}"
        );
    }

    /// Given a cup with no fixtures yet, entrants listed (a cup seeded for the coming season),
    /// When the rollover regenerates the competitions,
    /// Then it is drawn: an empty cup counts as finished, so it receives its edition.
    #[test]
    fn an_empty_cup_is_drawn_at_the_rollover() {
        let mut game = calendar_game(at(2033, 7, 1));
        let mut cup = crate::competition_test_support::cup(8);
        cup.fixtures.clear();
        cup.knockout_rounds.clear();
        cup.standings.clear();
        let season = cup.season;
        game.competitions.push(cup);

        regenerate_competitions_for_new_season(&mut game, season + 1, at(2033, 7, 1));

        let drawn = &game.competitions[0];
        assert!(!drawn.fixtures.is_empty(), "the empty cup was drawn");
        assert!(drawn.season > season);
    }

    #[test]
    fn preseason_rollover_retains_midseason_apertura() {
        retained_division_receives_no_friendlies("ar-d1-apertura", at(2035, 4, 18), at(2035, 2, 1));
    }

    #[test]
    fn preseason_rollover_regenerates_future_european_division() {
        regenerated_division_receives_future_friendlies(
            "eng-d1",
            "europe",
            at(2035, 4, 18),
            at(2035, 8, 1),
            16,
        );
    }

    #[test]
    fn preseason_rollover_retains_midseason_clausura() {
        retained_division_receives_no_friendlies("ar-d1-clausura", at(2035, 9, 18), at(2035, 7, 1));
    }

    /// Given a finished edition and the user's rollover, when competitions regenerate, then the
    /// finished edition is frozen with its pre-reset table before the live competition restarts.
    #[test]
    fn rollover_freezes_the_finished_edition_before_regenerating_it() {
        let mut game = calendar_game(at(2033, 7, 1));
        let mut finished = crate::competition_test_support::table(4, 2);
        finished.calendar = Some(domain::competition_calendar::CalendarMetadata {
            league_legs: Some(2),
            ..Default::default()
        });
        let final_table = serde_json::to_value(finished.sorted_standings()).unwrap();
        let (id, season) = (finished.id.clone(), finished.season);
        game.competitions.push(finished);

        regenerate_competitions_for_new_season(&mut game, season + 1, at(2033, 7, 1));

        let [record] = game.edition_archive.as_slice() else {
            panic!("expected one archived edition");
        };
        assert!(record.is_edition_of(&id, season));
        assert_eq!(
            serde_json::to_value(&record.standings).unwrap(),
            final_table
        );
    }

    /// Given a career that opened in a World Cup summer and played the finals,
    /// When its first season ends in November of the same year,
    /// Then those finals are retired and no second World Cup is staged.
    #[test]
    fn a_season_that_ends_after_the_world_cup_stages_no_second_one() {
        let game = after_the_world_cup_and_a_november_season_end();

        assert!(
            !has_world_cup_finals(&game),
            "the 2034 World Cup was staged twice"
        );
    }

    /// Given a manager whose season ended in November, after that summer's World Cup,
    /// When the club they join next ends its season in December,
    /// Then the World Cup is not staged again.
    #[test]
    fn a_second_season_end_after_the_world_cup_stages_no_second_one() {
        let mut game = after_the_world_cup_and_a_november_season_end();
        game.clock.current_date = at(2034, 12, 10);
        add_division(&mut game, "br-d2", "south-america", at(2034, 3, 21));

        regenerate_competitions_for_new_season(&mut game, 2035, at(2035, 1, 7));

        assert!(
            !has_world_cup_finals(&game),
            "the 2034 World Cup was staged twice"
        );
    }

    fn has_world_cup_finals(game: &Game) -> bool {
        game.competitions
            .iter()
            .any(crate::world_cup::is_world_cup_finals)
    }

    /// The finals of 2034, played from 3 June to a champion on record.
    fn after_the_world_cup() -> Game {
        let mut game = calendar_game(at(2034, 6, 1));
        assert!(crate::world_cup::schedule_world_cup_if_due(
            &mut game,
            at(2034, 6, 3)
        ));
        let opening = domain::date::Day::from_ymd(2034, 6, 3).unwrap();
        for day in 0..60 {
            let today = opening.add_days(day).to_iso();
            crate::world_cup::process_world_cup_fixtures_due(&mut game, &today);
        }
        assert_eq!(game.world_history.world_cup_champions.len(), 1);
        game
    }

    fn after_the_world_cup_and_a_november_season_end() -> Game {
        let mut game = after_the_world_cup();
        game.clock.current_date = at(2034, 11, 5);
        add_division(&mut game, "ar-d1-clausura", "south-america", at(2034, 7, 1));
        regenerate_competitions_for_new_season(&mut game, 2035, at(2034, 12, 3));
        game
    }

    /// Given two leagues that run from autumn to autumn, the 2034 World Cup played in between, and a
    ///       season end in August that took its finals off the calendar
    /// When the manager moves to the second league and its season ends in September, to open again
    ///      in October 2034
    /// Then no second World Cup is staged: only the champion on record tells that it was played.
    #[test]
    fn a_second_autumn_opening_in_a_world_cup_year_stages_no_second_one() {
        let mut game = after_the_world_cup();
        for (id, opened, ended, today) in [
            ("pt", at(2033, 9, 5), "2034-08-05", at(2034, 8, 6)),
            ("es", at(2033, 10, 3), "2034-09-30", at(2034, 10, 1)),
        ] {
            game.clock.current_date = today;
            add_division(&mut game, id, "europe", opened);
            let league = game.competitions.last_mut().unwrap();
            league.fixtures.last_mut().unwrap().date = ended.into();
            game.manager.hire(format!("{id}-0"));

            renew(&mut game, 2033, ended);

            let renewed = game.competition_by_id(id).unwrap();
            assert_eq!(renewed.season, 2034);
            assert!(!has_world_cup_finals(&game), "staged again after {id}");
        }
    }

    /// Given World Cup finals drawn at a season end in February, for the summer
    /// When a season ends in another country in April
    /// Then the same finals stand: they are not drawn again.
    #[test]
    fn a_world_cup_still_to_be_played_survives_a_second_rollover() {
        let mut game = calendar_game(at(2034, 2, 23));
        regenerate_with_a_league(&mut game, at(2034, 2, 23));
        let finals = |game: &mut Game| {
            let is_cup = |c: &&mut League| crate::world_cup::is_world_cup_competition(c);
            let mut cups: Vec<_> = game.competitions.iter_mut().filter(is_cup).collect();
            assert_eq!(cups.len(), 1);
            std::mem::take(&mut cups[0].name)
        };
        assert!(!finals(&mut game).is_empty());

        game.clock.current_date = at(2034, 4, 18);
        regenerate_competitions_for_new_season(&mut game, 2035, at(2034, 5, 16));

        assert_eq!(finals(&mut game), "", "the finals were drawn again");
    }

    fn regenerate_with_a_league(game: &mut Game, now: Moment) {
        add_division(game, "retained", "south-america", at(2034, 9, 1));
        regenerate_competitions_for_new_season(game, 2035, now.add_days(28));
    }

    /// Given a finished division regenerated at the rollover whose new first round falls on the
    /// coming season's first international window,
    /// When the rollover settles the calendar,
    /// Then the round moves off the window and nothing is recorded as postponed: its dates were
    ///      never shown to the player, and the user is told nothing.
    #[test]
    fn a_regenerated_divisions_moves_at_rollover_record_no_postponement() {
        let mut game = calendar_game(at(2035, 6, 20));
        add_division(&mut game, "eng-d1", "europe", at(2034, 9, 9));
        for fixture in &mut game.competitions[0].fixtures {
            fixture.status = FixtureStatus::Completed;
            fixture.result = Some(domain::league::MatchResult::default());
        }
        let season = game.competitions[0].season;
        let user_club = game.competitions[0].participant_ids[0].clone();
        game.manager.hire(user_club);

        regenerate_competitions_for_new_season(&mut game, season + 1, at(2035, 7, 18));

        let division = &game.competitions[0];
        assert!(
            division
                .fixtures
                .iter()
                .any(|f| f.status == FixtureStatus::Scheduled)
        );
        assert!(division.fixtures.iter().all(|f| f.date != "2035-09-09"));
        assert!(division.fixtures.iter().all(|f| f.postponement.is_none()));
        assert!(
            game.messages
                .iter()
                .all(|m| m.subject_key.as_deref() != Some("be.msg.matchesMoved.subject"))
        );
    }

    #[test]
    fn preseason_rollover_regenerates_next_season_clausura() {
        regenerated_division_receives_future_friendlies(
            "ar-d1-clausura",
            "south-america",
            at(2035, 6, 18),
            at(2035, 7, 1),
            4,
        );
    }

    fn national_rollover_publication_game(
        year: i32,
        month: u32,
        day: u32,
    ) -> (Game, Vec<String>, String) {
        let mut game = calendar_game(at(year, 5, 1));
        for code in ["ENG", "FR", "DE", "ES"] {
            game.national_teams
                .push(domain::national_team::NationalTeam::new(
                    format!("nt-{code}"),
                    code.into(),
                    code.into(),
                    None,
                ));
        }
        let mut regenerated = Vec::new();
        for (priority, opponent) in [(20_000, "nt-FR"), (21_000, "nt-DE")] {
            let mut cup = crate::schedule::generate_knockout_cup(
                &format!("Nations {priority}"),
                (year - 1) as u32,
                &["nt-ENG".into(), opponent.into()],
                at(year - 1, month, day),
                CompetitionType::InternationalNation,
                CompetitionScope::Continental,
            );
            cup.priority = priority;
            cup.season_start_month = month as u8;
            cup.season_start_day = day as u8;
            cup.fixtures[0].status = FixtureStatus::Completed;
            cup.fixtures[0].result = Some(domain::league::MatchResult {
                home_goals: 1,
                ..Default::default()
            });
            cup.knockout_rounds[0].completed = true;
            regenerated.push(cup.id.clone());
            game.competitions.push(cup);
        }
        let mut published = crate::schedule::generate_knockout_cup(
            "Published nations",
            year as u32,
            &["nt-ENG".into(), "nt-ES".into()],
            at(year, month, day),
            CompetitionType::InternationalNation,
            CompetitionScope::Continental,
        );
        published.priority = 30_000;
        published.fixtures[0].postponement = Some(domain::league::Postponement {
            original_date: format!("{year}-04-25"),
            reason: domain::league::RescheduleReason::LeagueClash,
        });
        let retained_id = published.id.clone();
        game.competitions.push(published);
        (game, regenerated, retained_id)
    }

    fn assert_national_rollover_publication(
        game: &Game,
        regenerated: &[String],
        retained_id: &str,
        opener: &str,
        appearances: usize,
    ) {
        let retained = game
            .competitions
            .iter()
            .find(|c| c.id == retained_id)
            .unwrap();
        assert_eq!(retained.fixtures.len(), 1);
        assert!(
            retained.fixtures[0].date.as_str() > opener,
            "a published rival must actually move too"
        );
        let record = retained.fixtures[0].postponement.as_ref().unwrap();
        assert_eq!(
            record.original_date,
            format!("{}-04-25", game.clock.today().year())
        );
        assert_eq!(record.reason, domain::league::RescheduleReason::LeagueClash);
        for id in regenerated {
            let cup = game.competitions.iter().find(|c| &c.id == id).unwrap();
            assert_eq!(cup.season, game.clock.today().year() as u32);
            assert_eq!(cup.fixtures.len(), 1);
            assert_eq!(cup.fixtures[0].status, FixtureStatus::Scheduled);
            assert!(cup.fixtures[0].result.is_none());
            assert!(
                cup.fixtures[0].postponement.is_none(),
                "regenerated {} was never published",
                cup.name
            );
        }
        let date = |s: &str| Day::parse_lenient(s).unwrap();
        let mut dates: Vec<_> = game
            .competitions
            .iter()
            .flat_map(|c| &c.fixtures)
            .filter(|f| f.home_team_id == "nt-ENG" || f.away_team_id == "nt-ENG")
            .map(|f| date(&f.date))
            .collect();
        dates.sort();
        assert_eq!(dates.len(), appearances);
        assert!(
            dates
                .windows(2)
                .all(|pair| pair[1].days_since(pair[0]) >= 3)
        );
    }

    /// Given two completed national cups and one genuinely published rival, When rollover
    /// regenerates them, Then new legal dates are unmarked and the rival keeps its first record.
    #[test]
    fn national_rollover_marks_only_retained_fixture_dates() {
        let (mut game, regenerated, retained) = national_rollover_publication_game(2035, 8, 1);
        regenerate_competitions_for_new_season(&mut game, 2035, at(2035, 5, 29));
        assert_eq!(
            game.edition_archive.len(),
            2,
            "completed matches remain archived"
        );
        assert_national_rollover_publication(&game, &regenerated, &retained, "2035-08-01", 3);
    }

    /// Given freshly regenerated national cups, When rollover stages a higher-priority World Cup,
    /// Then nested publication also knows the new editions were never shown to the player.
    #[test]
    fn national_rollover_keeps_publication_history_through_world_cup_staging() {
        let (mut game, regenerated, retained) = national_rollover_publication_game(2034, 6, 1);
        game.world_history
            .record_world_cup_host(domain::world_history::WorldCupHostRecord {
                year: 2034,
                nation_code: "ENG".into(),
                nation_name: "England".into(),
            });
        for cup in &mut game.competitions[..2] {
            crate::schedule::regenerate_knockout_for_season(cup, 2034, at(2034, 6, 1));
        }
        manage_international_calendar(
            &mut game,
            Day::from_ymd(2034, 5, 29).unwrap(),
            at(2034, 6, 1),
            Some(2034),
            Some(vec!["ENG".into(), "FR".into(), "DE".into(), "ES".into()]),
            &std::collections::HashSet::from([retained.clone()]),
        );
        assert!(
            game.competitions
                .iter()
                .any(crate::world_cup::is_world_cup_competition),
            "the nested publication path must run"
        );
        assert_national_rollover_publication(&game, &regenerated, &retained, "2034-06-01", 6);
    }
}
