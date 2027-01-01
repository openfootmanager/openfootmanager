//! Who qualifies for a competition fed by berths, and the fields those berths produce.
//!
//! Berth rules name a source competition and a rule for reading clubs out of it; this module
//! evaluates them. It covers continental qualification and the shared field resolution that
//! [`super::domestic`] also uses.
//!
//! Further tests for this module live in `crates/ofm_core/tests/end_of_season_tests.rs`, because they
//! exercise it through the public re-exports rather than against its internals.

use super::division_order;
use crate::end_of_season::is_league_season_ended;
use crate::game::Game;
use domain::league::{
    Berth, BerthRule, CompetitionScope, CompetitionType, FixtureStatus, League, StandingEntry,
};
use domain::team::{Team, TeamSeasonRecord};

/// Domestic league finishes that earn a continental berth — the top N of each
/// first division. Cup winners qualify on top of these.
const CONTINENTAL_LEAGUE_SLOTS: usize = 4;

/// Which tables and brackets award the places.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Results {
    /// At rollover, a first edition with no archive can still supply its seeded table.
    SeasonEnding,
    /// Each competition's last finished ones, on a day when some are in the middle of a season.
    LastFinished,
}

impl Results {
    /// The clubs of `league` in the order of its final table, the champion first.
    fn final_order(self, game: &Game, league: &League) -> Vec<String> {
        if is_league_season_ended(league) {
            return clubs_in_order(league.sorted_standings());
        }
        if let Some(last) =
            crate::edition_archive::latest_edition(&game.edition_archive, &league.id)
        {
            return clubs_in_order(last.standings.clone());
        }
        match self {
            Self::SeasonEnding => clubs_in_order(league.sorted_standings()),
            Self::LastFinished => last_order_on_record(&game.teams, league),
        }
    }

    fn cup_winner(self, game: &Game, cup: &League) -> Option<String> {
        match self {
            Self::SeasonEnding => cup_champion(game, cup),
            Self::LastFinished => crate::world_cup::world_cup_champion(cup)
                .or_else(|| last_archived_champion(game, cup)),
        }
    }
}

fn clubs_in_order(table: Vec<StandingEntry>) -> Vec<String> {
    table.into_iter().map(|entry| entry.team_id).collect()
}

/// The order `league` finished its last season in, from the records its clubs keep of it. A season
/// from before the career is in no archive, and those records are all that is left of it.
///
/// An author can have written of one club alone. The order ends at the first place nobody is known
/// to have taken, so that no club moves up into it.
fn last_order_on_record(teams: &[Team], league: &League) -> Vec<String> {
    let records: Vec<(&Team, &TeamSeasonRecord)> = teams
        .iter()
        .flat_map(|team| team.history.iter().map(move |record| (team, record)))
        .filter(|(_, record)| record.competition_id == league.id)
        .filter(|(_, record)| record.season < league.season && record.league_position > 0)
        .collect();
    let last_season = records.iter().map(|(_, record)| record.season).max();
    let mut places: Vec<(u32, &str)> = records
        .iter()
        .filter(|(_, record)| Some(record.season) == last_season)
        .map(|(team, record)| (record.league_position, team.id.as_str()))
        .collect();
    places.sort_unstable();
    (1..)
        .zip(places)
        .take_while(|(rank, (position, _))| position <= rank)
        .map(|(_, (_, club))| club.to_string())
        .collect()
}

fn last_archived_champion(game: &Game, cup: &League) -> Option<String> {
    crate::edition_archive::champion_of_latest_edition_before(
        &game.edition_archive,
        &cup.id,
        cup.season,
    )
    .map(str::to_string)
}

/// The next field of the continental `cup` on a day between season ends, from the last season each
/// of its feeders finished. In a career's first year that can be one from before it. A country with
/// no season on record sends nobody by its results.
pub(crate) fn field_from_last_finished(game: &Game, cup: &League) -> Vec<String> {
    berth_field(game, cup, Results::LastFinished)
        .unwrap_or_else(|| inferred_field(game, cup, Results::LastFinished))
}

/// The competitions whose results decide who plays in the continental `cup`.
pub(crate) fn feeders<'a>(game: &'a Game, cup: &League) -> Vec<&'a League> {
    let by_berth = competition_has_incoming_berths(game, &cup.id);
    let regions = feeder_regions(game, cup);
    let feeds = |source: &League| {
        if by_berth {
            source.berths.iter().any(|berth| {
                berth.target == cup.id || berth.fallback_to.as_deref() == Some(cup.id.as_str())
            })
        } else {
            source.scope == CompetitionScope::Domestic
                && source
                    .region_id
                    .as_deref()
                    .is_some_and(|region| regions.contains(region))
        }
    };
    game.competitions
        .iter()
        .filter(|source| feeds(source))
        .collect()
}

/// The competition's declared regions, or — if it declares none — every region
/// present in the domestic competition set.
fn feeder_regions(game: &Game, competition: &League) -> std::collections::HashSet<String> {
    if competition.required_region_ids.is_empty() {
        game.competitions
            .iter()
            .filter_map(|source| source.region_id.clone())
            .collect()
    } else {
        competition.required_region_ids.iter().cloned().collect()
    }
}

/// The clubs that qualify for a continental competition next season, decided by
/// the domestic season just completed: the top finishers of each first division
/// in the competition's feeder regions, plus domestic cup winners. The field is
/// seeded by reputation and capped to the competition's size; a thin field is
/// topped up by reputation so the bracket keeps its shape.
///
/// This is what makes domestic results feed continental qualification — a club
/// that finishes top of its league then plays continental football, instead of
/// the field being frozen at world creation. Read from final standings, so call
/// it before regeneration resets them.
pub fn continental_qualified_entrants(game: &Game, competition: &League) -> Vec<String> {
    inferred_field(game, competition, Results::SeasonEnding)
}

fn inferred_field(game: &Game, competition: &League, results: Results) -> Vec<String> {
    use std::collections::{BTreeMap, HashSet};

    let feeder_regions = feeder_regions(game, competition);
    let in_feeder = |c: &League| {
        c.region_id
            .as_deref()
            .is_some_and(|region| feeder_regions.contains(region))
    };

    let mut qualified: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    // The first division of each feeder country is its lowest-priority league.
    let mut first_division: BTreeMap<&str, &League> = BTreeMap::new();
    for (_, competition) in division_order(&game.competitions) {
        if competition.scope != CompetitionScope::Domestic
            || competition.kind != CompetitionType::League
            || !in_feeder(competition)
        {
            continue;
        }
        let Some(country) = competition.country_id.as_deref() else {
            continue;
        };
        first_division.entry(country).or_insert(competition);
    }
    for league in first_division.values() {
        for club in results
            .final_order(game, league)
            .into_iter()
            .take(CONTINENTAL_LEAGUE_SLOTS)
        {
            if seen.insert(club.clone()) {
                qualified.push(club);
            }
        }
    }

    // Domestic cup winners earn a berth too.
    for competition in &game.competitions {
        if competition.scope != CompetitionScope::Domestic
            || competition.kind != CompetitionType::Cup
            || !in_feeder(competition)
        {
            continue;
        }
        if let Some(winner) = results.cup_winner(game, competition)
            && seen.insert(winner.clone())
        {
            qualified.push(winner);
        }
    }

    seed_cap_and_fill(game, competition, qualified, seen, results)
}

/// Whether any competition awards a berth into `target_id` — i.e. continental
/// qualification for that competition is data-defined rather than inferred.
pub fn competition_has_incoming_berths(game: &Game, target_id: &str) -> bool {
    incoming_targets(&game.competitions).any(|target| target == target_id)
}

fn incoming_targets(competitions: &[League]) -> impl Iterator<Item = &str> {
    competitions
        .iter()
        .flat_map(|source| &source.berths)
        .flat_map(|berth| {
            std::iter::once(berth.target.as_str()).chain(berth.fallback_to.as_deref())
        })
}

/// Who won `cup`: its own bracket if it has been decided, otherwise, only if the cup has been
/// renewed for its next edition, the champion of the edition it last finished.
///
/// A cup is renewed before the rollover reads its winner, so by then its live bracket is the next,
/// unplayed one and the finished edition is only in the archive. An undecided bracket is not by
/// itself a renewed cup: a cup kept at the rollover because its final was postponed also has no
/// winner yet, and its archived edition is last season's, already credited. So the archive is read
/// only when the cup's season is past the season of its country's top division, which is the
/// edition the rollover is settling.
pub(crate) fn cup_champion(game: &Game, cup: &League) -> Option<String> {
    crate::world_cup::world_cup_champion(cup).or_else(|| {
        let settling = top_division_season(game, cup)?;
        if cup.season <= settling {
            return None;
        }
        last_archived_champion(game, cup)
    })
}

/// The season of the first division of the cup's country: the edition being settled. Once that
/// division has been renewed, the last finished season counts until the new one ends.
fn top_division_season(game: &Game, cup: &League) -> Option<u32> {
    let country = cup.country_id.as_deref()?;
    division_order(&game.competitions)
        .into_iter()
        .map(|(_, league)| league)
        .find(|competition| {
            competition.kind == CompetitionType::League
                && competition.scope == CompetitionScope::Domestic
                && competition.country_id.as_deref() == Some(country)
        })
        .map(|division| {
            if is_league_season_ended(division) {
                return division.season;
            }
            crate::edition_archive::latest_edition(&game.edition_archive, &division.id)
                .map_or(division.season, |edition| edition.season)
        })
}

/// The authored range is one-based and inclusive on both qualification routes.
pub(super) fn position_range<T>(
    rows: impl Iterator<Item = T>,
    from: u32,
    to: u32,
) -> impl Iterator<Item = T> {
    let start = (from as usize).saturating_sub(1);
    let count = to.saturating_sub(from).saturating_add(1) as usize;
    rows.skip(start).take(count)
}

/// Teams a single berth rule selects from a competition's finished results.
/// `PlayoffWinner` is scheduled and resolved separately (Phase C.3b).
fn evaluate_berth_rule(
    game: &Game,
    source: &League,
    rule: &BerthRule,
    results: Results,
) -> Vec<String> {
    match rule {
        BerthRule::PositionRange { from, to } => {
            position_range(results.final_order(game, source).into_iter(), *from, *to).collect()
        }
        BerthRule::CupWinner => results.cup_winner(game, source).into_iter().collect(),
        BerthRule::PlayoffWinner { .. } => Vec::new(),
    }
}

/// Teams a single competition's results award to `target` via its berths.
fn berth_winners(game: &Game, source: &League, target_id: &str) -> Vec<String> {
    source
        .berths
        .iter()
        .filter(|berth| berth.target == target_id)
        .flat_map(|berth| evaluate_berth_rule(game, source, &berth.rule, Results::SeasonEnding))
        .collect()
}

/// Continental field from data-defined berths: collect every competition's berth
/// winners for this target, then apply the same reputation seeding, field cap,
/// and top-up as the inferred path so a thin field still fills its bracket.
pub fn berth_qualified_entrants(game: &Game, target: &League) -> Vec<String> {
    use std::collections::HashSet;

    let mut qualified: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for source in &game.competitions {
        for team_id in berth_winners(game, source, &target.id) {
            if seen.insert(team_id.clone()) {
                qualified.push(team_id);
            }
        }
    }
    seed_cap_and_fill(game, target, qualified, seen, Results::SeasonEnding)
}

pub(super) struct BerthFieldOptions<'a, S, E> {
    /// Which competitions may receive a field.
    pub(super) scope_match: S,
    /// Which of a source's berths award places on this path.
    pub(super) berth_eligible: E,
    /// Seed by reputation, cap to the field size, and top up a thin field.
    pub(super) fill_from: Option<(&'a Game, Results)>,
    /// Whether a berth's `fallbackTo` also offers the club a place. Continental
    /// qualification cascades this way; domestic promotion does not, because a
    /// club that misses its target simply stays in its own league.
    pub(super) follow_fallback: bool,
}

/// Resolve every berth-fed field whose target matches `options.scope_match`,
/// honouring cross-target exclusivity: a club ends in the single most
/// prestigious matching target (lowest priority) it earns. When
/// `options.follow_fallback` is set, a berth's `fallbackTo` offers the club a
/// further target on the same terms. Raw fields retain first appearance in
/// evaluation order. Domestic exchanges use only their membership because a
/// reload can change that order. Targets without incoming berths are absent.
pub(super) fn resolve_berth_fields<S, E>(
    competitions: &[League],
    ranked: &[(usize, &League)],
    options: BerthFieldOptions<'_, S, E>,
    winners: impl Fn(usize, &League, &BerthRule) -> Vec<String>,
) -> std::collections::HashMap<String, Vec<String>>
where
    S: Fn(&League) -> bool,
    E: Fn(&League, &Berth) -> bool,
{
    use std::collections::{HashMap, HashSet};

    // Matching berth-fed targets, most prestigious (lowest priority) first.
    let incoming: HashSet<_> = incoming_targets(competitions).collect();
    let targets: Vec<&League> = ranked
        .iter()
        .map(|&(_, league)| league)
        .filter(|competition| {
            (options.scope_match)(competition) && incoming.contains(competition.id.as_str())
        })
        .collect();
    let rank: HashMap<&str, usize> = targets
        .iter()
        .enumerate()
        .map(|(index, league)| (league.id.as_str(), index))
        .collect();

    let mut best: HashMap<String, usize> = HashMap::new();
    let mut consider = |club: &str, target: &str| {
        if let Some(&place) = rank.get(target) {
            let slot = best.entry(club.to_string()).or_insert(place);
            *slot = (*slot).min(place);
        }
    };
    // Keep the first appearance even if a later berth wins. Re-evaluating each
    // table to replay this order would double the cost on every game payload.
    let mut order = Vec::new();
    let mut emitted = HashSet::new();
    for (index, source) in competitions.iter().enumerate() {
        for berth in &source.berths {
            if !(options.berth_eligible)(source, berth) {
                continue;
            }
            for winner in winners(index, source, &berth.rule) {
                consider(&winner, &berth.target);
                if options.follow_fallback
                    && let Some(fallback) = &berth.fallback_to
                {
                    consider(&winner, fallback);
                }
                if emitted.insert(winner.clone()) {
                    order.push(winner);
                }
            }
        }
    }

    let mut raw: HashMap<String, Vec<String>> = HashMap::new();
    for winner in order {
        if let Some(&index) = best.get(&winner) {
            raw.entry(targets[index].id.clone())
                .or_default()
                .push(winner);
        }
    }

    let mut fields = HashMap::new();
    for target in &targets {
        let qualified = raw.remove(&target.id).unwrap_or_default();
        let field = if let Some((game, results)) = options.fill_from {
            let seen = best.keys().cloned().collect();
            seed_cap_and_fill(game, target, qualified, seen, results)
        } else {
            qualified
        };
        fields.insert(target.id.clone(), field);
    }
    fields
}

/// Resolve every berth-fed continental field at once, honouring cross-target
/// exclusivity and the `fallbackTo` cascade: a club ends in the single most
/// prestigious target (lowest priority) it earns, and a berth's `fallbackTo`
/// is a lower-preference target used when the club doesn't earn the primary.
/// Returns `target_id -> field`; targets without incoming berths are absent
/// (the caller keeps the inferred path for those).
pub fn resolve_continental_fields(game: &Game) -> std::collections::HashMap<String, Vec<String>> {
    use std::collections::{HashMap, HashSet};

    let results = Results::SeasonEnding;
    let targets: HashSet<&str> = incoming_targets(&game.competitions).collect();
    // Cups that leave out the same ones already drawn share one reading of every table.
    let mut read: HashMap<Vec<&str>, HashMap<String, Vec<String>>> = HashMap::new();
    let mut fields = HashMap::new();
    for cup in game.competitions.iter().filter(|cup| {
        cup.scope == CompetitionScope::Continental && targets.contains(cup.id.as_str())
    }) {
        let shared = read
            .entry(cups_drawn_ahead_of(game, cup, results))
            .or_insert_with_key(|drawn| berth_fields_without(game, drawn, results));
        if let Some(field) = shared.remove(&cup.id) {
            fields.insert(cup.id.clone(), field);
        }
    }
    fields
}

/// The next field of `cup` from the berths into it, or `None` when it has none.
fn berth_field(game: &Game, cup: &League, results: Results) -> Option<Vec<String>> {
    let drawn = cups_drawn_ahead_of(game, cup, results);
    berth_fields_without(game, &drawn, results).remove(&cup.id)
}

/// The next field of every continental cup with berths into it but those already `drawn`.
fn berth_fields_without(
    game: &Game,
    drawn: &[&str],
    results: Results,
) -> std::collections::HashMap<String, Vec<String>> {
    let takes_clubs = |target: &League| {
        target.scope == CompetitionScope::Continental && !drawn.contains(&target.id.as_str())
    };
    resolve_berth_fields(
        &game.competitions,
        &division_order(&game.competitions),
        BerthFieldOptions {
            scope_match: takes_clubs,
            berth_eligible: |_: &League, _: &Berth| true,
            fill_from: Some((game, results)),
            follow_fallback: true,
        },
        |_, source, rule| evaluate_berth_rule(game, source, rule, results),
    )
}

/// Whether `other` has already been drawn for the season `cup` is about to be drawn for. The day
/// loop draws each cup four weeks before it opens, so two that share berths can be drawn apart, and
/// the first can be over by then. A season end draws every finished cup again, and one that opens in
/// January carries a later season than one that opened in August: there only a cup still being
/// played is ahead.
fn is_drawn_ahead_of(other: &League, cup: &League, results: Results) -> bool {
    let is_over = || {
        other
            .fixtures
            .iter()
            .all(|fixture| fixture.status != FixtureStatus::Scheduled)
    };
    other.season > cup.season && (results == Results::LastFinished || !is_over())
}

/// The other continental cups [`is_drawn_ahead_of`] this one, in the order of the list.
fn cups_drawn_ahead_of<'a>(game: &'a Game, cup: &League, results: Results) -> Vec<&'a str> {
    game.competitions
        .iter()
        .filter(|other| other.scope == CompetitionScope::Continental)
        .filter(|other| is_drawn_ahead_of(other, cup, results))
        .map(|other| other.id.as_str())
        .collect()
}

/// The clubs that already have a place in another continental cup drawn from the same berths. They
/// keep it: a result since then does not move them, or they would be in two.
fn clubs_drawn_ahead_of<'a>(
    game: &'a Game,
    cup: &League,
    results: Results,
) -> std::collections::HashSet<&'a str> {
    if !competition_has_incoming_berths(game, &cup.id) {
        return std::collections::HashSet::new();
    }
    game.competitions
        .iter()
        .filter(|other| other.scope == CompetitionScope::Continental)
        .filter(|other| is_drawn_ahead_of(other, cup, results))
        .filter(|other| competition_has_incoming_berths(game, &other.id))
        .flat_map(|other| &other.participant_ids)
        .map(String::as_str)
        .collect()
}

/// Shared tail for both qualification paths: seed by reputation, cap to the
/// target's field size, and top up a thin field from the feeder regions.
fn seed_cap_and_fill(
    game: &Game,
    competition: &League,
    mut qualified: Vec<String>,
    seen: std::collections::HashSet<String>,
    results: Results,
) -> Vec<String> {
    let field_size = competition.participant_ids.len().max(4);
    let feeder_regions = feeder_regions(game, competition);
    let drawn_elsewhere = clubs_drawn_ahead_of(game, competition, results);
    qualified.retain(|club| !drawn_elsewhere.contains(club.as_str()));

    let reputation = |id: &str| {
        game.teams
            .iter()
            .find(|team| team.id == id)
            .map(|team| team.reputation)
            .unwrap_or(0)
    };
    qualified.sort_by(|a, b| reputation(b).cmp(&reputation(a)).then_with(|| a.cmp(b)));
    qualified.truncate(field_size);

    if qualified.len() < field_size {
        let mut fillers: Vec<_> = game
            .teams
            .iter()
            .filter(|team| !seen.contains(&team.id) && !drawn_elsewhere.contains(team.id.as_str()))
            .filter(|team| {
                feeder_regions.contains(game.region_for_country(&team.football_nation).as_str())
            })
            .collect();
        fillers.sort_by(|a, b| {
            b.reputation
                .cmp(&a.reputation)
                .then_with(|| a.id.cmp(&b.id))
        });
        for team in fillers {
            if qualified.len() >= field_size {
                break;
            }
            qualified.push(team.id.clone());
        }
    }

    qualified
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::competition_test_support::{cup, table};
    use crate::test_support::game_with_user_at_user;
    use crate::world::test_fixtures::nation_team;
    use domain::date::Day;

    fn restarted_country() -> Game {
        let mut game = game_with_user_at_user(vec![], vec![]);
        let mut league = table(6, 2);
        let mut domestic = cup(4);
        for competition in [&mut league, &mut domestic] {
            competition.country_id = Some("AR".into());
            competition.region_id = Some("south".into());
            crate::edition_archive::archive_completed_edition(
                &mut game.edition_archive,
                competition,
            )
            .unwrap();
        }
        let start = Day::from_ymd(2034, 2, 1).unwrap();
        crate::schedule::regenerate_league_for_season(&mut league, 2034, start);
        crate::schedule::regenerate_knockout_for_season(&mut domestic, 2034, start.midnight());
        let last = &game.edition_archive[0].standings.last().unwrap().team_id;
        let leader = league
            .standings
            .iter_mut()
            .find(|row| &row.team_id == last)
            .unwrap();
        leader.record_result(4, 0);
        let mut target = League::new("south-cup".into(), "South".into(), 2033, &[]);
        target.scope = CompetitionScope::Continental;
        target.kind = CompetitionType::ContinentalClub;
        target.required_region_ids = vec!["south".into()];
        league.berths.push(Berth {
            target: target.id.clone(),
            rule: BerthRule::PositionRange { from: 1, to: 1 },
            fallback_to: None,
        });
        game.competitions = vec![league, domestic, target];
        game
    }

    /// Given a feeder whose bottom club now leads, when the rollover draws continental places,
    /// then the last champion qualifies and the new leader does not.
    #[test]
    fn a_restarted_league_sends_its_last_champion_to_the_continental_cup() {
        let game = restarted_country();
        let field = resolve_continental_fields(&game);
        assert_eq!(
            field["south-cup"],
            [game.edition_archive[0].champion_id.clone()]
        );
    }

    /// Given a new league and cup already under way, when the rollover reads the cup berth,
    /// then it belongs to the winner of the last finished cup.
    #[test]
    fn the_cup_winner_keeps_his_place_after_the_league_restarts() {
        let game = restarted_country();
        assert_eq!(
            cup_champion(&game, &game.competitions[1]),
            Some(game.edition_archive[1].champion_id.clone())
        );
    }

    /// `club`'s place in `league` at the end of `season`.
    struct Place(&'static str, &'static str, u32, u32);

    /// The clubs "a" to "f" in the league "first", whose season of 2033 has yet to begin, and "up",
    /// which is in it too. No season of it is in the archive, and the clubs' records are `places`.
    fn first_season_of_a_career(places: &[Place]) -> Game {
        let ids = ["a", "b", "c", "d", "e", "f", "up"];
        let teams = ids
            .iter()
            .map(|id| {
                let mut team = nation_team(id, "AR", 500);
                team.history = places
                    .iter()
                    .filter(|Place(club, ..)| club == id)
                    .map(|&Place(_, league, season, position)| TeamSeasonRecord {
                        season,
                        league_position: position,
                        played: 10,
                        won: 0,
                        drawn: 10,
                        lost: 0,
                        goals_for: 0,
                        goals_against: 0,
                        competition_id: league.to_string(),
                    })
                    .collect();
                team
            })
            .collect();
        let mut game = game_with_user_at_user(teams, vec![]);
        let start = Day::from_ymd(2033, 2, 1).unwrap().midnight();
        let mut league =
            crate::schedule::generate_league("first", 2033, &ids.map(String::from), start);
        league.id = "first".into();
        game.competitions = vec![league];
        game
    }

    fn first_three(game: &Game, results: Results) -> Vec<String> {
        let places = BerthRule::PositionRange { from: 1, to: 3 };
        evaluate_berth_rule(game, &game.competitions[0], &places, results)
    }

    /// Given a league in a career's first season, whose clubs have records of the two before it
    /// When a cup is drawn from the last finished seasons
    /// Then the places go in the order of 2032, and no club gets one for 2031
    #[test]
    fn a_first_season_sends_clubs_in_the_order_of_the_one_before_it() {
        let game = first_season_of_a_career(&[
            Place("e", "first", 2031, 1),
            Place("f", "first", 2031, 2),
            Place("a", "first", 2031, 3),
            Place("a", "first", 2032, 2),
            Place("b", "first", 2032, 3),
            Place("c", "first", 2032, 1),
            Place("d", "first", 2032, 4),
        ]);

        assert_eq!(first_three(&game, Results::LastFinished), ["c", "a", "b"]);
    }

    /// Given the same league with a finished season in the archive, in another order than the records
    /// When a cup is drawn from the last finished seasons
    /// Then the places go in the order of the archive
    #[test]
    fn a_season_in_the_archive_comes_before_the_clubs_records() {
        let mut game = first_season_of_a_career(&[
            Place("a", "first", 2032, 1),
            Place("b", "first", 2032, 2),
            Place("c", "first", 2032, 3),
        ]);
        let order = ["f", "e", "d", "c", "b", "a"];
        game.edition_archive
            .push(domain::edition_archive::CompletedEdition {
                competition_id: "first".into(),
                season: 2032,
                completed_on: "2032-12-05".into(),
                champion_id: "f".into(),
                participant_ids: order.map(String::from).to_vec(),
                standings: order.map(|id| StandingEntry::new(id.into())).to_vec(),
                groups: vec![],
                knockout_rounds: vec![],
                fixtures: vec![],
            });

        assert_eq!(first_three(&game, Results::LastFinished), ["f", "e", "d"]);
    }

    /// Given a league in the first season of a world with no past
    /// When a cup is drawn from the last finished seasons
    /// Then the league sends nobody
    #[test]
    fn a_first_season_in_a_world_with_no_past_sends_nobody() {
        let game = first_season_of_a_career(&[]);

        assert!(first_three(&game, Results::LastFinished).is_empty());
    }

    /// Given a club that won the second division in 2032 and is now in the first
    /// When a cup is drawn from the last finished seasons
    /// Then the first division's places go to the clubs that earned them there
    #[test]
    fn a_promoted_club_gets_no_place_for_its_old_league() {
        let game = first_season_of_a_career(&[
            Place("up", "second", 2032, 1),
            Place("a", "first", 2032, 1),
            Place("b", "first", 2032, 2),
            Place("c", "first", 2032, 3),
        ]);

        assert_eq!(first_three(&game, Results::LastFinished), ["a", "b", "c"]);
    }

    /// Given an author who wrote that two clubs were first in 2032 and one was fourth, one with no
    ///       place, and one first in 2033, which is still to be played
    /// When a cup is drawn from the last finished seasons
    /// Then the two go in the order of their ids, and nobody takes the third place
    #[test]
    fn an_authors_records_give_only_the_places_they_name() {
        let game = first_season_of_a_career(&[
            Place("b", "first", 2032, 1),
            Place("a", "first", 2032, 1),
            Place("c", "first", 2032, 4),
            Place("d", "first", 2032, 0),
            Place("e", "first", 2033, 1),
        ]);

        assert_eq!(first_three(&game, Results::LastFinished), ["a", "b"]);
    }

    /// Given a league in a career's first season, whose clubs have records of the one before
    /// When a season's end draws a cup
    /// Then the places still go in the order of the league's own table
    #[test]
    fn a_seasons_end_does_not_read_the_clubs_records() {
        let game = first_season_of_a_career(&[
            Place("f", "first", 2032, 1),
            Place("e", "first", 2032, 2),
            Place("d", "first", 2032, 3),
        ]);
        let table = game.competitions[0].sorted_standings();
        let order: Vec<String> = clubs_in_order(table).into_iter().take(3).collect();
        assert_ne!(order, ["f", "e", "d"]);

        assert_eq!(first_three(&game, Results::SeasonEnding), order);
    }
}
