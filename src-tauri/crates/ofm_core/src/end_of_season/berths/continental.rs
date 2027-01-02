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
use std::cmp::Reverse;

/// Domestic league finishes that earn a continental berth — the top N of each
/// first division. Cup winners qualify on top of these.
const CONTINENTAL_LEAGUE_SLOTS: usize = 4;

/// The finish a cup winner counts with: level with a runner-up, behind every champion.
const CUP_WINNER_FINISH: u32 = 2;

/// A club with a place in a continental cup by its results.
#[derive(Debug)]
struct Qualifier<'a> {
    club: String,
    /// The competition whose results earned the place.
    source: &'a League,
    /// Its position in the final table, the champion's being 1, or [`CUP_WINNER_FINISH`].
    finish: u32,
}

/// Adds `qualifier` to `qualified`. A club that qualifies twice keeps its better finish, and of two
/// equal ones that of the competition with the lower id: a reload can list the competitions in
/// another order, and the one that counts can decide which continent's places the club takes.
fn add_with_best_finish<'a>(qualified: &mut Vec<Qualifier<'a>>, qualifier: Qualifier<'a>) {
    match qualified
        .iter_mut()
        .find(|known| known.club == qualifier.club)
    {
        Some(known)
            if (qualifier.finish, &qualifier.source.id) < (known.finish, &known.source.id) =>
        {
            *known = qualifier;
        }
        Some(_) => {}
        None => qualified.push(qualifier),
    }
}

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
/// to have taken, so that no club moves up into it. Of clubs written down for the same place the
/// better-known comes first.
fn last_order_on_record(teams: &[Team], league: &League) -> Vec<String> {
    let records: Vec<(&Team, &TeamSeasonRecord)> = teams
        .iter()
        .flat_map(|team| team.history.iter().map(move |record| (team, record)))
        .filter(|(_, record)| record.competition_id == league.id)
        .filter(|(_, record)| record.season < league.season && record.league_position > 0)
        .collect();
    let last_season = records.iter().map(|(_, record)| record.season).max();
    let mut places: Vec<(u32, Reverse<u32>, &str)> = records
        .iter()
        .filter(|(_, record)| Some(record.season) == last_season)
        .map(|(team, record)| {
            let better_known = Reverse(team.reputation);
            (record.league_position, better_known, team.id.as_str())
        })
        .collect();
    places.sort_unstable();
    (1..)
        .zip(places)
        .take_while(|(rank, (position, ..))| position <= rank)
        .map(|(_, (.., club))| club.to_string())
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
            source.berths.iter().any(|berth| leads_into(berth, cup))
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
/// in the competition's feeder regions, plus domestic cup winners. When more
/// qualify than the competition has places, the best finishes get them; a thin
/// field is topped up by reputation so the bracket keeps its shape.
///
/// This is what makes domestic results feed continental qualification — a club
/// that finishes top of its league then plays continental football, instead of
/// the field being frozen at world creation. Read from final standings, so call
/// it before regeneration resets them.
pub fn continental_qualified_entrants(game: &Game, competition: &League) -> Vec<String> {
    inferred_field(game, competition, Results::SeasonEnding)
}

fn inferred_field(game: &Game, competition: &League, results: Results) -> Vec<String> {
    use std::collections::BTreeMap;

    let feeder_regions = feeder_regions(game, competition);
    let in_feeder = |c: &League| {
        c.region_id
            .as_deref()
            .is_some_and(|region| feeder_regions.contains(region))
    };

    let mut qualified: Vec<Qualifier<'_>> = Vec::new();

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
    for &source in first_division.values() {
        for (finish, club) in (1..)
            .zip(results.final_order(game, source))
            .take(CONTINENTAL_LEAGUE_SLOTS)
        {
            let qualifier = Qualifier {
                club,
                source,
                finish,
            };
            add_with_best_finish(&mut qualified, qualifier);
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
        if let Some(club) = results.cup_winner(game, competition) {
            let qualifier = Qualifier {
                club,
                source: competition,
                finish: CUP_WINNER_FINISH,
            };
            add_with_best_finish(&mut qualified, qualifier);
        }
    }

    let taken = clubs_of(&qualified);
    fill_places(game, competition, qualified, &taken, results)
}

fn clubs_of(qualified: &[Qualifier<'_>]) -> std::collections::HashSet<String> {
    qualified
        .iter()
        .map(|qualifier| qualifier.club.clone())
        .collect()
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

/// How many clubs `rule` can select from `source`. It agrees with [`evaluate_berth_rule`], where a
/// playoff berth selects nobody.
fn places_awarded(source: &League, rule: &BerthRule) -> usize {
    match rule {
        BerthRule::PositionRange { from, to } => {
            position_range(source.participant_ids.iter(), *from, *to).count()
        }
        BerthRule::CupWinner => 1,
        BerthRule::PlayoffWinner { .. } => 0,
    }
}

/// Whether every club with a berth into the continental `cup` is sure to play in it. When the
/// berths award more places than the cup has, [`fill_places`] leaves some of those clubs out.
///
/// A berth whose `fallbackTo` is the cup counts too. A club with two berths counts twice, as
/// nobody knows before the season ends which clubs those will be.
pub(crate) fn has_room_for_every_berth(competitions: &[League], cup: &League) -> bool {
    let awarded: usize = competitions
        .iter()
        .flat_map(|source| source.berths.iter().map(move |berth| (source, berth)))
        .filter(|(_, berth)| leads_into(berth, cup))
        .map(|(source, berth)| places_awarded(source, &berth.rule))
        .sum();
    awarded <= field_size(cup)
}

/// Whether `berth` can send a club to `cup`, as its target or as its fallback.
fn leads_into(berth: &Berth, cup: &League) -> bool {
    berth.target == cup.id || berth.fallback_to.as_deref() == Some(cup.id.as_str())
}

/// How many clubs the next edition of the continental `cup` has: as many as this one, and never
/// fewer than four.
fn field_size(cup: &League) -> usize {
    cup.participant_ids.len().max(4)
}

/// The finish of the club that is `index` places down the list `rule` selects.
fn finish_by_rule(rule: &BerthRule, index: usize) -> u32 {
    match rule {
        BerthRule::PositionRange { from, .. } => (*from).max(1).saturating_add(index as u32),
        BerthRule::CupWinner | BerthRule::PlayoffWinner { .. } => CUP_WINNER_FINISH,
    }
}

/// The clubs a single competition's results award to `target` via its berths.
fn berth_winners<'a>(game: &Game, source: &'a League, target_id: &str) -> Vec<Qualifier<'a>> {
    let mut winners = Vec::new();
    for berth in source
        .berths
        .iter()
        .filter(|berth| berth.target == target_id)
    {
        let clubs = evaluate_berth_rule(game, source, &berth.rule, Results::SeasonEnding);
        for (index, club) in clubs.into_iter().enumerate() {
            winners.push(Qualifier {
                club,
                source,
                finish: finish_by_rule(&berth.rule, index),
            });
        }
    }
    winners
}

/// Continental field from data-defined berths: collect every competition's berth
/// winners for this target, then give out the places as the inferred path does,
/// so a thin field still fills its bracket.
pub fn berth_qualified_entrants(game: &Game, target: &League) -> Vec<String> {
    let mut qualified: Vec<Qualifier<'_>> = Vec::new();
    for source in &game.competitions {
        for winner in berth_winners(game, source, &target.id) {
            add_with_best_finish(&mut qualified, winner);
        }
    }
    let taken = clubs_of(&qualified);
    fill_places(game, target, qualified, &taken, Results::SeasonEnding)
}

/// A place a club has earned by its results. The lowest is the one it takes: the most prestigious
/// target, and in that the best finish. Of two equal ones the source with the lower id counts, as in
/// [`add_with_best_finish`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct EarnedPlace<'a> {
    /// Index among the targets, the most prestigious first.
    target: usize,
    finish: u32,
    source_id: &'a str,
    /// Index of the competition whose results earned it.
    source: usize,
}

pub(super) struct BerthFieldOptions<'a, S, E> {
    /// Which competitions may receive a field.
    pub(super) scope_match: S,
    /// Which of a source's berths award places on this path.
    pub(super) berth_eligible: E,
    /// Cut the field to its size by finish, and top up a thin one by reputation.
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

    let mut best: HashMap<String, EarnedPlace<'_>> = HashMap::new();
    let mut consider = |club: &str, target: &str, finish: u32, source: usize| {
        if let Some(&target) = rank.get(target) {
            let place = EarnedPlace {
                target,
                finish,
                source_id: &competitions[source].id,
                source,
            };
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
            let clubs = winners(index, source, &berth.rule);
            for (rank_in_rule, winner) in clubs.into_iter().enumerate() {
                let finish = finish_by_rule(&berth.rule, rank_in_rule);
                consider(&winner, &berth.target, finish, index);
                if options.follow_fallback
                    && let Some(fallback) = &berth.fallback_to
                {
                    consider(&winner, fallback, finish, index);
                }
                if emitted.insert(winner.clone()) {
                    order.push(winner);
                }
            }
        }
    }

    let mut raw: HashMap<String, Vec<Qualifier<'_>>> = HashMap::new();
    for club in order {
        if let Some(&place) = best.get(&club) {
            raw.entry(targets[place.target].id.clone())
                .or_default()
                .push(Qualifier {
                    club,
                    source: &competitions[place.source],
                    finish: place.finish,
                });
        }
    }

    let mut fields = HashMap::new();
    // No free place goes to a club that qualified for another target, or to one that a more
    // prestigious target has already taken to fill its own.
    let mut taken: HashSet<String> = best.keys().cloned().collect();
    for target in &targets {
        let qualified = raw.remove(&target.id).unwrap_or_default();
        let field = if let Some((game, results)) = options.fill_from {
            let field = fill_places(game, target, qualified, &taken, results);
            taken.extend(field.iter().cloned());
            field
        } else {
            qualified
                .into_iter()
                .map(|qualifier| qualifier.club)
                .collect()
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

/// Shared tail for every qualification path: the field of `competition` from the clubs that
/// `qualified` for it. When they are more than its places, [`best_by_finish`] chooses among them;
/// when they are fewer, the clubs of highest reputation in its feeder regions join them, but for
/// those already `taken`.
///
/// The order of the field seeds the draw: it gives out the byes, the ties of the first round and
/// the groups. The qualified clubs go by reputation, and those that fill a thin field come last.
fn fill_places(
    game: &Game,
    competition: &League,
    mut qualified: Vec<Qualifier<'_>>,
    taken: &std::collections::HashSet<String>,
    results: Results,
) -> Vec<String> {
    let field_size = field_size(competition);
    let feeder_regions = feeder_regions(game, competition);
    let drawn_elsewhere = clubs_drawn_ahead_of(game, competition, results);
    qualified.retain(|qualifier| !drawn_elsewhere.contains(qualifier.club.as_str()));

    let reputations: std::collections::HashMap<&str, u32> = game
        .teams
        .iter()
        .map(|team| (team.id.as_str(), team.reputation))
        .collect();
    if qualified.len() > field_size {
        let regions: std::collections::HashSet<String> = feeders(game, competition)
            .into_iter()
            .filter_map(|source| region_of(game, source))
            .collect();
        qualified = best_by_finish(game, qualified, field_size, &regions, &reputations);
    }
    let mut field: Vec<String> = qualified
        .into_iter()
        .map(|qualifier| qualifier.club)
        .collect();
    field.sort_by(|a, b| by_reputation(&reputations, a, b));

    if field.len() < field_size {
        let mut fillers: Vec<_> = game
            .teams
            .iter()
            .filter(|team| !taken.contains(&team.id) && !drawn_elsewhere.contains(team.id.as_str()))
            .filter(|team| {
                feeder_regions.contains(game.region_for_country(&team.football_nation).as_str())
            })
            .collect();
        fillers.sort_by(|a, b| {
            b.reputation
                .cmp(&a.reputation)
                .then_with(|| a.id.cmp(&b.id))
        });
        let vacant = field_size - field.len();
        field.extend(fillers.into_iter().take(vacant).map(|team| team.id.clone()));
    }

    field
}

/// The better-known club comes first, and of two equals the one with the lower id.
fn by_reputation(
    reputations: &std::collections::HashMap<&str, u32>,
    a: &str,
    b: &str,
) -> std::cmp::Ordering {
    let reputation = |club: &str| reputations.get(club).copied().unwrap_or(0);
    reputation(b).cmp(&reputation(a)).then_with(|| a.cmp(b))
}

/// The region `source` sends clubs from: its own or, when its author gave it none, its country's.
/// A competition with neither, such as another continental cup, sends them from no one region.
fn region_of(game: &Game, source: &League) -> Option<String> {
    source.region_id.clone().or_else(|| {
        let country = source.country_id.as_deref()?;
        Some(game.region_for_country(country))
    })
}

/// The region whose share `qualifier` counts in: that of the competition that sent it or, when
/// that has none, the club's own.
fn region_represented(game: &Game, qualifier: &Qualifier<'_>) -> Option<String> {
    region_of(game, qualifier.source).or_else(|| {
        let club = game.teams.iter().find(|team| team.id == qualifier.club)?;
        Some(game.region_for_country(&club.football_nation))
    })
}

/// The clubs that get the `places` of a cup more have qualified for.
///
/// Each of the `regions` whose results lead into the cup has an even share of the places, so no
/// continent takes them all. The shares come from the results that feed the cup and not from the
/// clubs in its last edition, which can have left a continent out. In each region the champions
/// come first, then the runners-up, and so on; reputation only decides between clubs with the same
/// finish. The places left over, because they do not divide evenly or a region has too few clubs,
/// go to the best of the rest in the same order. So do all the places when there is one region,
/// and a club from a region with no share can only get one of those.
fn best_by_finish<'a>(
    game: &Game,
    mut qualified: Vec<Qualifier<'a>>,
    places: usize,
    regions: &std::collections::HashSet<String>,
    reputations: &std::collections::HashMap<&str, u32>,
) -> Vec<Qualifier<'a>> {
    qualified.sort_by(|a, b| {
        a.finish
            .cmp(&b.finish)
            .then_with(|| by_reputation(reputations, &a.club, &b.club))
    });

    let share = if regions.len() > 1 {
        places / regions.len()
    } else {
        0
    };
    let mut considered: std::collections::HashMap<String, usize> = Default::default();
    let (mut chosen, rest): (Vec<_>, Vec<_>) = qualified.into_iter().partition(|qualifier| {
        let Some(region) =
            region_represented(game, qualifier).filter(|region| regions.contains(region))
        else {
            return false;
        };
        let of_the_region = considered.entry(region).or_default();
        *of_the_region += 1;
        *of_the_region <= share
    });
    let left_over = places.saturating_sub(chosen.len());
    chosen.extend(rest.into_iter().take(left_over));
    chosen
}

#[cfg(test)]
mod tests {
    use super::super::test_support::{division, empty_game, filler_club, position_berth};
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

    /// Given an author who wrote that two clubs were first in 2032, the second by id better known
    /// When a cup is drawn from the last finished seasons
    /// Then the better-known one comes first
    #[test]
    fn reputation_decides_between_clubs_an_author_put_in_one_place() {
        let mut game =
            first_season_of_a_career(&[Place("a", "first", 2032, 1), Place("b", "first", 2032, 1)]);
        let b = game.teams.iter_mut().find(|team| team.id == "b").unwrap();
        b.reputation = 700;

        assert_eq!(first_three(&game, Results::LastFinished), ["b", "a"]);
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

    const CUP: &str = "cup";

    /// A country and the final table of its first division: its clubs, the champion first, each with
    /// its reputation.
    type FinalTable<'a> = (&'a str, &'a [(&'a str, u32)]);

    /// A continental cup of `places` clubs, and the first divisions that send it their top four by
    /// berths, as in the world the game generates. Their seasons are over.
    fn cup_fed_by(places: usize, tables: &[FinalTable<'_>]) -> Game {
        let mut game = empty_game();
        let holders: Vec<String> = (0..places).map(|n| format!("holder-{n}")).collect();
        let mut cup = League::new(CUP.into(), "Cup".into(), 2026, &holders);
        cup.scope = CompetitionScope::Continental;
        cup.kind = CompetitionType::ContinentalClub;
        game.competitions.push(cup);
        for &(country, clubs) in tables {
            let standings: Vec<(&str, u32)> = clubs
                .iter()
                .zip((0..30).rev())
                .map(|(&(club, _), points)| (club, points))
                .collect();
            let mut league = division(country, 0, country, &standings);
            league.region_id = Some(crate::nations::region_for_code(country).into());
            league.berths.push(position_berth(CUP, 1, 4));
            game.competitions.push(league);
            for &(club, reputation) in clubs {
                game.teams.push(filler_club(club, country, reputation));
            }
        }
        game
    }

    fn edition(competition_id: &str, champion: &str) -> domain::edition_archive::CompletedEdition {
        domain::edition_archive::CompletedEdition {
            competition_id: competition_id.into(),
            season: 2026,
            completed_on: "2026-05-15".into(),
            champion_id: champion.into(),
            participant_ids: vec![],
            standings: vec![],
            groups: vec![],
            knockout_rounds: vec![],
            fixtures: vec![],
        }
    }

    /// Adds the national cup of `country`, won by `winner`, whose place in the continental cup goes
    /// to its winner.
    fn with_a_national_cup(mut game: Game, country: &str, winner: &str) -> Game {
        let id = format!("{country}-cup");
        // Already drawn for its next season, so the winner is in the archive.
        let mut national = League::new(id.clone(), id.clone(), 2027, &[]);
        national.scope = CompetitionScope::Domestic;
        national.kind = CompetitionType::Cup;
        national.country_id = Some(country.into());
        national.region_id = Some(crate::nations::region_for_code(country).into());
        national.berths.push(Berth {
            target: CUP.into(),
            rule: BerthRule::CupWinner,
            fallback_to: None,
        });
        game.competitions.push(national);
        game.edition_archive.push(edition(&id, winner));
        game
    }

    /// The same world after every league has been drawn for its next season: the final tables are in
    /// the archive, and no club has played a match.
    fn with_the_next_season_drawn(mut game: Game) -> Game {
        for league in &mut game.competitions {
            if league.kind != CompetitionType::League {
                continue;
            }
            let standings = league.sorted_standings();
            let mut finished = edition(&league.id, &standings[0].team_id);
            finished.standings = standings;
            game.edition_archive.push(finished);
            league.season += 1;
            for row in &mut league.standings {
                *row = StandingEntry::new(row.team_id.clone());
            }
        }
        game
    }

    fn without_berths(mut game: Game) -> Game {
        for source in &mut game.competitions {
            source.berths.clear();
        }
        game
    }

    fn field_at_a_seasons_end(game: &Game) -> Vec<String> {
        resolve_continental_fields(game)
            .remove(CUP)
            .expect("berths lead into the cup")
    }

    fn field_on_a_day(game: &Game) -> Vec<String> {
        field_from_last_finished(game, &game.competitions[0])
    }

    /// Four countries whose champions are less known than the clubs they finished above.
    const LITTLE_KNOWN_CHAMPIONS: [FinalTable<'static>; 4] = [
        ("ENG", &[("eng-1", 510), ("eng-2", 910)]),
        ("ES", &[("es-1", 520), ("es-2", 920)]),
        ("FR", &[("fr-1", 530), ("fr-2", 930)]),
        ("IT", &[("it-1", 540), ("it-2", 940)]),
    ];

    /// Given four champions and four better-known runners-up, for a cup of four
    /// When a season's end draws the cup
    /// Then the champions play in it, in the order of their reputation
    #[test]
    fn a_champion_comes_before_a_better_known_runner_up() {
        let game = cup_fed_by(4, &LITTLE_KNOWN_CHAMPIONS);

        assert_eq!(
            field_at_a_seasons_end(&game),
            ["it-1", "fr-1", "es-1", "eng-1"]
        );
    }

    /// Given two European cups with free places: four of one's six clubs have qualified, and one of
    ///       the four of the other, which is less prestigious and listed first
    /// When a season's end draws both
    /// Then the more prestigious one takes the two best-known clubs that did not qualify for either,
    ///      and the other the next three.
    #[test]
    fn two_cups_with_free_places_do_not_take_the_same_clubs() {
        let table = [
            ("eng-1", 540),
            ("eng-2", 530),
            ("eng-3", 520),
            ("eng-4", 510),
            ("eng-5", 990),
        ];
        let mut game = cup_fed_by(6, &[("ENG", &table)]);
        let holders = ["w", "x", "y", "z"].map(str::to_string);
        let mut second = League::new("second-cup".into(), "Second".into(), 2026, &holders);
        second.scope = CompetitionScope::Continental;
        second.kind = CompetitionType::ContinentalClub;
        second.priority = game.competitions[0].priority + 1;
        game.competitions[1]
            .berths
            .push(position_berth("second-cup", 5, 5));
        game.competitions.insert(0, second);
        for (club, reputation) in [
            ("free-1", 950),
            ("free-2", 940),
            ("free-3", 930),
            ("free-4", 920),
            ("free-5", 910),
        ] {
            game.teams.push(filler_club(club, "ENG", reputation));
        }

        let fields = resolve_continental_fields(&game);

        assert_eq!(
            fields[CUP],
            ["eng-1", "eng-2", "eng-3", "eng-4", "free-1", "free-2"]
        );
        assert_eq!(
            fields["second-cup"],
            ["eng-5", "free-3", "free-4", "free-5"]
        );
    }

    /// Given the same four countries, each drawn for its next season already
    /// When the cup is drawn on a day between season ends
    /// Then the champions of the finished seasons play in it
    #[test]
    fn a_cup_drawn_on_a_day_takes_the_champions_too() {
        let game = with_the_next_season_drawn(cup_fed_by(4, &LITTLE_KNOWN_CHAMPIONS));

        assert_eq!(field_on_a_day(&game), ["it-1", "fr-1", "es-1", "eng-1"]);
    }

    /// Given the same four countries in a package whose leagues have no berths
    /// When a season's end draws the cup
    /// Then the champions play in it
    #[test]
    fn a_cup_without_berths_takes_the_champions_too() {
        let game = without_berths(cup_fed_by(4, &LITTLE_KNOWN_CHAMPIONS));

        assert_eq!(
            continental_qualified_entrants(&game, &game.competitions[0]),
            ["it-1", "fr-1", "es-1", "eng-1"]
        );
    }

    /// Given the same package, each league drawn for its next season already
    /// When the cup is drawn on a day between season ends
    /// Then the champions of the finished seasons play in it
    #[test]
    fn a_cup_without_berths_drawn_on_a_day_takes_the_champions_too() {
        let game = without_berths(with_the_next_season_drawn(cup_fed_by(
            4,
            &LITTLE_KNOWN_CHAMPIONS,
        )));

        assert_eq!(field_on_a_day(&game), ["it-1", "fr-1", "es-1", "eng-1"]);
    }

    /// Given the same four countries
    /// When the field is read from the berths into this cup alone
    /// Then the champions are in it
    #[test]
    fn a_cup_read_on_its_own_takes_the_champions_too() {
        let game = cup_fed_by(4, &LITTLE_KNOWN_CHAMPIONS);

        assert_eq!(
            berth_qualified_entrants(&game, &game.competitions[0]),
            ["it-1", "fr-1", "es-1", "eng-1"]
        );
    }

    /// Given five champions for four places, the least known listed first
    /// When the cup is drawn
    /// Then the four of highest reputation play in it
    #[test]
    fn reputation_decides_between_champions() {
        let game = cup_fed_by(
            4,
            &[
                ("ENG", &[("eng-1", 500)]),
                ("ES", &[("es-1", 600)]),
                ("FR", &[("fr-1", 900)]),
                ("IT", &[("it-1", 700)]),
                ("DE", &[("de-1", 800)]),
            ],
        );

        assert_eq!(
            field_at_a_seasons_end(&game),
            ["fr-1", "de-1", "it-1", "es-1"]
        );
    }

    /// Given five champions of one reputation for four places
    /// When the cup is drawn
    /// Then the four lowest ids play in it
    #[test]
    fn the_id_decides_between_champions_of_one_reputation() {
        let game = cup_fed_by(
            4,
            &[
                ("IT", &[("it-1", 700)]),
                ("FR", &[("fr-1", 700)]),
                ("ES", &[("es-1", 700)]),
                ("ENG", &[("eng-1", 700)]),
                ("DE", &[("de-1", 700)]),
            ],
        );

        assert_eq!(
            field_at_a_seasons_end(&game),
            ["de-1", "eng-1", "es-1", "fr-1"]
        );
    }

    /// Three champions, which leaves a cup of four one place for the clubs behind them.
    const ONE_PLACE_BEHIND_THE_CHAMPIONS: [FinalTable<'static>; 3] = [
        (
            "ENG",
            &[
                ("eng-1", 950),
                ("eng-2", 600),
                ("eng-3", 300),
                ("eng-4", 650),
                ("eng-5", 700),
                ("eng-6", 400),
            ],
        ),
        ("ES", &[("es-1", 940), ("es-2", 610)]),
        ("FR", &[("fr-1", 930), ("fr-2", 620)]),
    ];

    /// Given one place behind the champions, and a cup winner who finished fifth and is better known
    ///       than every runner-up
    /// When the cup is drawn
    /// Then the cup winner gets the place
    #[test]
    fn a_cup_winner_gets_a_place_before_a_less_known_runner_up() {
        let game = cup_fed_by(4, &ONE_PLACE_BEHIND_THE_CHAMPIONS);
        let game = with_a_national_cup(game, "ENG", "eng-5");

        assert_eq!(
            field_at_a_seasons_end(&game),
            ["eng-1", "es-1", "fr-1", "eng-5"]
        );
    }

    /// Given one place behind the champions, and a cup winner who finished sixth and is less known
    ///       than every runner-up
    /// When the cup is drawn
    /// Then the best-known runner-up gets the place
    #[test]
    fn a_cup_winner_gets_no_place_before_a_better_known_runner_up() {
        let game = cup_fed_by(4, &ONE_PLACE_BEHIND_THE_CHAMPIONS);
        let game = with_a_national_cup(game, "ENG", "eng-6");

        assert_eq!(
            field_at_a_seasons_end(&game),
            ["eng-1", "es-1", "fr-1", "fr-2"]
        );
    }

    /// Given one place behind the champions, a cup winner who finished fourth in the league and is
    ///       better known than every runner-up, and a champion less known than them all
    /// When the cup is drawn
    /// Then the cup winner gets the place for the cup it won, and the champion keeps its own
    #[test]
    fn a_fourth_placed_club_that_wins_its_cup_counts_as_a_runner_up() {
        assert_eq!(
            field_at_a_seasons_end(&fourth_placed_cup_winner()),
            ["eng-1", "es-1", "eng-4", "fr-1"]
        );
    }

    /// Given the same clubs in a package whose competitions have no berths
    /// When the cup is drawn
    /// Then the cup winner still gets the place for the cup it won
    #[test]
    fn a_fourth_placed_cup_winner_counts_as_a_runner_up_without_berths() {
        let game = without_berths(fourth_placed_cup_winner());

        assert_eq!(
            continental_qualified_entrants(&game, &game.competitions[0]),
            ["eng-1", "es-1", "eng-4", "fr-1"]
        );
    }

    /// England's fourth has won the national cup, and France's champion is the least known club.
    fn fourth_placed_cup_winner() -> Game {
        let mut game = cup_fed_by(4, &ONE_PLACE_BEHIND_THE_CHAMPIONS);
        let champion = game.teams.iter_mut().find(|team| team.id == "fr-1");
        champion.expect("France has a champion").reputation = 500;
        with_a_national_cup(game, "ENG", "eng-4")
    }

    /// Given four little-known champions, one of whom won his cup too, and better-known runners-up
    /// When the cup is drawn
    /// Then he still counts as a champion
    #[test]
    fn a_champion_that_wins_its_cup_too_still_counts_as_a_champion() {
        let game = cup_fed_by(4, &LITTLE_KNOWN_CHAMPIONS);
        let game = with_a_national_cup(game, "ENG", "eng-1");

        assert_eq!(
            field_at_a_seasons_end(&game),
            ["it-1", "fr-1", "es-1", "eng-1"]
        );
    }

    /// Given the same clubs in a package whose competitions have no berths
    /// When the cup is drawn
    /// Then he still counts as a champion
    #[test]
    fn a_champion_that_wins_its_cup_too_counts_as_one_without_berths() {
        let game = cup_fed_by(4, &LITTLE_KNOWN_CHAMPIONS);
        let game = without_berths(with_a_national_cup(game, "ENG", "eng-1"));

        assert_eq!(
            continental_qualified_entrants(&game, &game.competitions[0]),
            ["it-1", "fr-1", "es-1", "eng-1"]
        );
    }

    /// Given a cup that takes England's third to fifth and Spain's fifth to seventh, all of Spain's
    ///       better known
    /// When its four places are given out
    /// Then England's three and Spain's fifth get them: a finish is a place in the whole table
    #[test]
    fn a_place_further_down_a_table_counts_by_its_position_in_it() {
        let mut game = cup_fed_by(
            4,
            &[
                (
                    "ENG",
                    &[
                        ("eng-1", 510),
                        ("eng-2", 520),
                        ("eng-3", 530),
                        ("eng-4", 540),
                        ("eng-5", 550),
                    ],
                ),
                (
                    "ES",
                    &[
                        ("es-1", 910),
                        ("es-2", 920),
                        ("es-3", 930),
                        ("es-4", 940),
                        ("es-5", 950),
                        ("es-6", 960),
                        ("es-7", 970),
                    ],
                ),
            ],
        );
        game.competitions[1].berths = vec![position_berth(CUP, 3, 5)];
        game.competitions[2].berths = vec![position_berth(CUP, 5, 7)];

        assert_eq!(
            field_at_a_seasons_end(&game),
            ["es-5", "eng-5", "eng-4", "eng-3"]
        );
    }

    /// Given a cup of six, and five clubs that qualified for it
    /// When it is drawn
    /// Then all five play in it by reputation, whatever their finish, and the best-known club left
    ///      fills the last place
    #[test]
    fn a_cup_with_room_for_everyone_takes_everyone() {
        let mut game = cup_fed_by(
            6,
            &[
                ("ENG", &[("eng-1", 300), ("eng-2", 500), ("eng-3", 400)]),
                ("BR", &[("br-1", 100), ("br-2", 600)]),
            ],
        );
        game.teams.push(filler_club("best-known", "ENG", 999));
        game.teams.push(filler_club("next-best-known", "BR", 998));

        assert_eq!(
            field_at_a_seasons_end(&game),
            ["br-2", "eng-2", "eng-3", "eng-1", "br-1", "best-known"]
        );
    }

    /// Two European countries with all the best-known clubs, and Brazil.
    const EUROPE_BETTER_KNOWN: [FinalTable<'static>; 3] = [
        ("ENG", &[("eng-1", 950), ("eng-2", 940), ("eng-3", 930)]),
        ("ES", &[("es-1", 920), ("es-2", 910), ("es-3", 900)]),
        ("BR", &[("br-1", 300), ("br-2", 200), ("br-3", 100)]),
    ];

    /// Given a cup of four fed by two continents, one of which has all the best-known clubs
    /// When a season's end draws it
    /// Then each continent has two clubs in it, its best finishers
    #[test]
    fn each_continent_keeps_its_places() {
        let game = cup_fed_by(4, &EUROPE_BETTER_KNOWN);

        assert_eq!(
            field_at_a_seasons_end(&game),
            ["eng-1", "es-1", "br-1", "br-2"]
        );
    }

    /// Given the same countries, each drawn for its next season already
    /// When the cup is drawn on a day between season ends
    /// Then each continent has two clubs in it
    #[test]
    fn each_continent_keeps_its_places_in_a_cup_drawn_on_a_day() {
        let game = with_the_next_season_drawn(cup_fed_by(4, &EUROPE_BETTER_KNOWN));

        assert_eq!(field_on_a_day(&game), ["eng-1", "es-1", "br-1", "br-2"]);
    }

    /// Given the same countries in a package whose leagues have no berths
    /// When a season's end draws the cup
    /// Then each continent has two clubs in it
    #[test]
    fn each_continent_keeps_its_places_in_a_cup_without_berths() {
        let game = without_berths(cup_fed_by(4, &EUROPE_BETTER_KNOWN));

        assert_eq!(
            continental_qualified_entrants(&game, &game.competitions[0]),
            ["eng-1", "es-1", "br-1", "br-2"]
        );
    }

    /// Given a career whose cup was all European last season
    /// When the next edition is drawn at a season's end
    /// Then South America has its two places again
    #[test]
    fn a_continent_gets_back_the_places_it_lost_in_a_running_career() {
        assert_eq!(
            field_at_a_seasons_end(&all_european_last_season()),
            ["eng-1", "es-1", "br-1", "br-2"]
        );
    }

    /// Given the same career with its next league season drawn
    /// When the next edition is drawn on a day between two seasons' ends
    /// Then South America has its two places again
    #[test]
    fn a_continent_gets_back_its_places_on_a_day_between_seasons_ends() {
        let game = with_the_next_season_drawn(all_european_last_season());

        assert_eq!(field_on_a_day(&game), ["eng-1", "es-1", "br-1", "br-2"]);
    }

    fn all_european_last_season() -> Game {
        let mut game = cup_fed_by(4, &EUROPE_BETTER_KNOWN);
        game.competitions[0].participant_ids = ["eng-1", "eng-2", "eng-3", "es-1"]
            .map(String::from)
            .to_vec();
        game
    }

    /// Given two continents, one of which has a single qualified club for its two places
    /// When the cup is drawn
    /// Then the best club left of the other continent gets the free place
    #[test]
    fn a_continent_with_too_few_clubs_leaves_its_place_to_the_other() {
        let game = cup_fed_by(
            4,
            &[
                ("ENG", &[("eng-1", 900), ("eng-2", 700)]),
                ("ES", &[("es-1", 850), ("es-2", 800), ("es-3", 999)]),
                ("BR", &[("br-1", 100)]),
            ],
        );

        assert_eq!(
            field_at_a_seasons_end(&game),
            ["eng-1", "es-1", "es-2", "br-1"]
        );
    }

    /// Given five places for two continents, which do not divide evenly
    /// When the cup is drawn
    /// Then each has two, and the fifth goes to the best finisher left: Europe's third champion,
    ///      before its better-known runners-up
    #[test]
    fn an_odd_place_goes_to_the_best_finisher_left() {
        let game = cup_fed_by(
            5,
            &[
                ("ENG", &[("eng-1", 950), ("eng-2", 940)]),
                ("ES", &[("es-1", 920), ("es-2", 910)]),
                ("FR", &[("fr-1", 500), ("fr-2", 490)]),
                ("BR", &[("br-1", 300), ("br-2", 200), ("br-3", 100)]),
            ],
        );

        assert_eq!(
            field_at_a_seasons_end(&game),
            ["eng-1", "es-1", "fr-1", "br-1", "br-2"]
        );
    }

    /// Given a cup of six fed by Europe and South America, in a world where Asia has a league that
    ///       sends it nobody
    /// When the cup is drawn
    /// Then the two continents have three places each
    #[test]
    fn a_continent_that_does_not_feed_the_cup_has_no_share_of_it() {
        let mut game = cup_fed_by(
            6,
            &[
                ("ENG", &[("eng-1", 950), ("eng-2", 940), ("eng-3", 930)]),
                ("ES", &[("es-1", 920), ("es-2", 910), ("es-3", 900)]),
                ("BR", &[("br-1", 300), ("br-2", 200), ("br-3", 100)]),
                ("JP", &[("jp-1", 999), ("jp-2", 998)]),
            ],
        );
        game.competitions[4].berths.clear();

        assert_eq!(
            field_at_a_seasons_end(&game),
            ["eng-1", "eng-2", "es-1", "br-1", "br-2", "br-3"]
        );
    }

    /// Given a package whose leagues name their countries and no region
    /// When the cup is drawn
    /// Then each continent has its two places all the same
    #[test]
    fn a_league_without_a_region_counts_for_its_countrys_continent() {
        let mut game = cup_fed_by(4, &EUROPE_BETTER_KNOWN);
        for league in &mut game.competitions {
            league.region_id = None;
        }

        assert_eq!(
            field_at_a_seasons_end(&game),
            ["eng-1", "es-1", "br-1", "br-2"]
        );
    }

    /// Adds a continental cup that names no region and no country, and sends its winner to the cup:
    /// `winner`, a club of `country` that has no berth by its league.
    fn with_a_cup_of_no_region(game: Game, country: &str, winner: &str, reputation: u32) -> Game {
        let mut game = with_a_national_cup(game, country, winner);
        let other = game.competitions.last_mut().expect("a cup was just added");
        other.scope = CompetitionScope::Continental;
        other.kind = CompetitionType::ContinentalClub;
        other.country_id = None;
        other.region_id = None;
        game.teams.push(filler_club(winner, country, reputation));
        game
    }

    /// Given a cup of four fed by two South American leagues, an African one whose clubs are less
    ///       known, and a continental cup that names no region, which a Brazilian club won
    /// When the cup is drawn
    /// Then the places are shared between two continents, and not with Europe as a third
    #[test]
    fn a_feeding_cup_without_a_region_gives_europe_no_share() {
        let game = cup_fed_by(
            4,
            &[
                ("BR", &[("br-1", 400), ("br-2", 390)]),
                ("AR", &[("ar-1", 300)]),
                ("EG", &[("eg-1", 100), ("eg-2", 50)]),
            ],
        );
        let game = with_a_cup_of_no_region(game, "BR", "title-holder", 10);

        assert_eq!(field_on_a_day(&game), ["br-1", "ar-1", "eg-1", "eg-2"]);
    }

    /// Given a cup of four fed by two continents and by a cup that names no region, which a
    ///       Brazilian club better known than Brazil's runner-up won
    /// When the cup is drawn
    /// Then the winner has one of South America's two places, and Europe keeps its own
    #[test]
    fn the_winner_of_a_cup_without_a_region_counts_for_its_own_continent() {
        let game = cup_fed_by(4, &EUROPE_BETTER_KNOWN);
        let game = with_a_cup_of_no_region(game, "BR", "title-holder", 250);

        assert_eq!(
            field_on_a_day(&game),
            ["eng-1", "es-1", "br-1", "title-holder"]
        );
    }

    /// Given the same cup, and an Egyptian winner when no African league feeds it
    /// When the cup is drawn
    /// Then the two continents keep their places, and the cup stays at four clubs
    #[test]
    fn a_winner_from_a_continent_with_no_share_does_not_make_the_cup_larger() {
        let game = cup_fed_by(4, &EUROPE_BETTER_KNOWN);
        let game = with_a_cup_of_no_region(game, "EG", "title-holder", 999);

        assert_eq!(field_on_a_day(&game), ["eng-1", "es-1", "br-1", "br-2"]);
    }

    /// Given a cup of four fed by one league, and a winner from another continent
    /// When the cup is drawn
    /// Then the winner counts as a runner-up and takes the place of the club in fourth
    #[test]
    fn a_winner_from_outside_a_cup_of_one_continent_gets_a_place_by_finish() {
        let brazil = [("br-1", 400), ("br-2", 300), ("br-3", 200), ("br-4", 800)];
        let game = cup_fed_by(4, &[("BR", &brazil)]);
        let game = with_a_cup_of_no_region(game, "EG", "title-holder", 100);

        assert_eq!(
            field_on_a_day(&game),
            ["br-1", "br-2", "br-3", "title-holder"]
        );
    }

    /// Second in England's league and winner of Brazil's cup: a runner-up twice over, for a cup of
    /// four in which each of the two continents has two places.
    fn runner_up_on_two_continents() -> Game {
        let game = cup_fed_by(
            4,
            &[
                ("ENG", &[("eng-1", 900), ("twice", 500), ("eng-3", 800)]),
                ("BR", &[("br-1", 400), ("br-2", 300)]),
            ],
        );
        with_a_national_cup(game, "BR", "twice")
    }

    /// As a save can hand the competitions back.
    fn with_the_sources_in_another_order(mut game: Game) -> Game {
        game.competitions[1..].reverse();
        game
    }

    /// Given a club that is a runner-up on two continents
    /// When the cup is drawn, before a save and after a reload lists the competitions differently
    /// Then the same clubs play in it
    #[test]
    fn a_reload_does_not_change_which_continents_place_a_club_takes() {
        let game = runner_up_on_two_continents();
        let reloaded = with_the_sources_in_another_order(runner_up_on_two_continents());

        let field = field_at_a_seasons_end(&game);
        assert_eq!(field, ["eng-1", "eng-3", "twice", "br-1"]);
        assert_eq!(field_at_a_seasons_end(&reloaded), field);
    }

    /// Given the same club
    /// When the cup is read on its own, before and after the reload
    /// Then the same clubs play in it
    #[test]
    fn a_reload_does_not_change_a_cup_read_on_its_own() {
        let game = runner_up_on_two_continents();
        let reloaded = with_the_sources_in_another_order(runner_up_on_two_continents());

        let field = berth_qualified_entrants(&game, &game.competitions[0]);
        assert_eq!(field, ["eng-1", "eng-3", "twice", "br-1"]);
        assert_eq!(
            berth_qualified_entrants(&reloaded, &reloaded.competitions[0]),
            field
        );
    }

    /// Given four countries with two clubs each and a berth for each club, for a cup of eight
    /// When the places are counted
    /// Then there is room for everyone, though each berth reads down to fourth place
    #[test]
    fn a_cup_with_as_many_places_as_clubs_with_berths_has_room_for_them() {
        let game = cup_fed_by(8, &LITTLE_KNOWN_CHAMPIONS);

        assert!(has_room_for_every_berth(
            &game.competitions,
            &game.competitions[0]
        ));
    }

    /// Given the same countries and a cup of seven
    /// When the places are counted
    /// Then there is no room for everyone
    #[test]
    fn a_cup_one_place_short_has_no_room_for_every_berth() {
        let game = cup_fed_by(7, &LITTLE_KNOWN_CHAMPIONS);

        assert!(!has_room_for_every_berth(
            &game.competitions,
            &game.competitions[0]
        ));
    }

    /// Given a cup of eight that the eight clubs fill, and a national cup that sends its winner too
    /// When the places are counted
    /// Then there is no room for everyone
    #[test]
    fn a_cup_winners_berth_takes_a_place_as_well() {
        let game = with_a_national_cup(cup_fed_by(8, &LITTLE_KNOWN_CHAMPIONS), "ENG", "eng-2");

        assert!(!has_room_for_every_berth(
            &game.competitions,
            &game.competitions[0]
        ));
    }

    /// Given a cup of seven, and two of the eight clubs with a berth that only falls back to it
    /// When the places are counted
    /// Then those two count, and there is no room for everyone
    #[test]
    fn a_berth_that_falls_back_to_the_cup_counts_like_any_other() {
        let mut game = cup_fed_by(7, &LITTLE_KNOWN_CHAMPIONS);
        let berth = &mut game.competitions[4].berths[0];
        berth.target = "greater-cup".into();
        berth.fallback_to = Some(CUP.into());

        assert!(!has_room_for_every_berth(
            &game.competitions,
            &game.competitions[0]
        ));
    }
}
