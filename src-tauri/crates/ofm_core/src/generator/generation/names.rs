use std::collections::HashSet;

use crate::game::Game;
use crate::generator::definitions::{NamePool, NamesDefinition, default_names_definition};
use crate::generator::package::PlayerDef;
use crate::nations;
use domain::message::InboxMessage;
use domain::player::Player;
use rand::{Rng, RngExt};

/// Pick a nationality: 60% the club's own country, 40% from the wider draw.
///
/// When the club's country resolves to no known nation the local weight has
/// nothing to apply to, so the whole draw comes from `available_codes`. That is
/// the #453 fix: an unrecognised country used to mean England, specifically and
/// silently, for 60% of the squad.
pub(in crate::generator) fn pick_nationality_from_def(
    team_country: &str,
    available_codes: &[String],
    rng: &mut impl Rng,
) -> String {
    /// Share of a squad drawn from the club's own country.
    const LOCAL_SHARE_PERCENT: u32 = 60;

    // The catalog first, then the world's own list. A package may declare
    // countries the catalog has never heard of — that is the point of authoring
    // one — and for a club in such a country the id *is* the nationality. Only a
    // country neither the catalog nor this world recognises is unresolvable.
    let local = resolve_nationality_code(team_country)
        .or_else(|| declared_code(team_country, available_codes));

    // Nothing to draw from: the club's own country is the only answer available,
    // and when that is unknown too there is genuinely none to give.
    if available_codes.is_empty() {
        return canonicalize_generated_nationality(local.as_deref().unwrap_or_default());
    }

    // An unresolvable country skips the local roll entirely rather than losing
    // it — the whole draw comes from the wider pool.
    let selected = match local {
        Some(code) if rng.random_range(0..100) < LOCAL_SHARE_PERCENT => code,
        _ => available_codes[rng.random_range(0..available_codes.len())].clone(),
    };

    canonicalize_generated_nationality(&selected)
}

/// Match a club's country against the nationalities this world actually draws
/// from, for countries the shipped catalog does not contain.
///
/// `available_codes` is the world's own nationality list, so a package country
/// reaches here only if [`crate::generator::build_world_data_from_package`] put it there —
/// which it does for every country the package declares. Comparing against that
/// list rather than accepting any unknown string keeps an outright typo
/// unresolvable, which is what #453 was about.
fn declared_code(team_country: &str, available_codes: &[String]) -> Option<String> {
    let trimmed = team_country.trim();
    if trimmed.is_empty() {
        return None;
    }
    available_codes
        .iter()
        .find(|code| code.eq_ignore_ascii_case(trimmed))
        .cloned()
}

pub(in crate::generator) fn canonicalize_generated_nationality(value: &str) -> String {
    match value.trim().to_ascii_uppercase().as_str() {
        // Freshly generated football identities should never persist the ambiguous GB code.
        "GB" => "ENG".to_string(),
        other => other.to_string(),
    }
}

/// Pick a name from the NamesDefinition for a given nationality code.
pub(in crate::generator) fn pick_name_from_def(
    nationality: &str,
    names_def: &NamesDefinition,
    rng: &mut impl Rng,
) -> (String, String) {
    let british = matches!(nationality, "ENG" | "SCO" | "WAL" | "NIR").then_some("GB");
    let own = [Some(nationality), british, lender(nationality)]
        .into_iter()
        .flatten()
        .filter_map(|code| names_def.pools.get(code))
        .find(|pool| pool.is_usable());
    match own.or_else(|| fallback_pool(nationality, names_def, rng)) {
        Some(pool) => draw_name(pool, rng),
        None => ("Player".to_string(), "Unknown".to_string()),
    }
}

/// How often a man is given another name because a team-mate has his surname. Not without end: in
/// Korea one in five is called Kim, and a small pool may have nothing else to give.
const RENAMES: usize = 12;

/// A surname as two men are told apart by it: the pitch and the line-ups write it in capitals, where
/// "da Silva" and "Da Silva" are one.
fn as_told_apart(surname: &str) -> String {
    surname.to_lowercase()
}

/// The surnames `authored` players were given by their author, for [`tell_apart`]: theirs stay, and
/// the generated ones step aside. One the author left without a name has none yet.
pub(in crate::generator) fn authored_surnames(authored: &[&PlayerDef]) -> HashSet<String> {
    authored
        .iter()
        .filter_map(|def| {
            let (first, last) = written_name(def)?;
            let full = format!("{first} {last}");
            let called = authored_match_name(&def.name, &first, &last, full.trim());
            Some(as_told_apart(&called))
        })
        .collect()
}

/// Gives a generated player another name while somebody in `surnames` has his, then adds his to them
/// (each [`as_told_apart`]). Never to be called on a player an author has named.
pub(in crate::generator) fn tell_apart(
    player: &mut Player,
    surnames: &mut HashSet<String>,
    names_def: &NamesDefinition,
    rng: &mut impl Rng,
) {
    for _ in 0..RENAMES {
        if !surnames.contains(&as_told_apart(&player.match_name)) {
            break;
        }
        let (first, last) = pick_name_from_def(&player.nationality, names_def, rng);
        player.full_name = format!("{first} {last}");
        player.match_name = last;
    }
    surnames.insert(as_told_apart(&player.match_name));
}

/// [`tell_apart`] for a player his author left without a name, among the players of his `club` so far
/// and the surnames in `authored`. One the author named is left as he is.
pub(in crate::generator) fn tell_unnamed_apart(
    player: &mut Player,
    def: &PlayerDef,
    club: &[Player],
    authored: &[&PlayerDef],
    names_def: &NamesDefinition,
    rng: &mut impl Rng,
) {
    if written_name(def).is_some() {
        return;
    }
    let mut surnames = authored_surnames(authored);
    surnames.extend(club.iter().map(|one| as_told_apart(&one.match_name)));
    tell_apart(player, &mut surnames, names_def, rng);
}

/// [`tell_apart`] for youngsters a career brings to a club: from its players, those out on loan
/// included, from the youngsters its manager has still to decide about, and from each other.
pub(crate) fn tell_apart_from_team_mates<'a>(
    youngsters: impl Iterator<Item = &'a mut Player>,
    team_id: &str,
    game: &Game,
    rng: &mut impl Rng,
) {
    let is_his = |player: &&Player| {
        let parent = player
            .active_loan
            .as_ref()
            .map(|loan| &*loan.parent_team_id);
        player.team_id.as_deref() == Some(team_id) || parent == Some(team_id)
    };
    let managed = game.manager.team_id.as_deref() == Some(team_id);
    let open_reports = game.messages.iter().filter(|_| managed);
    let mut surnames = game
        .players
        .iter()
        .filter(is_his)
        .chain(open_reports.flat_map(undecided_prospects))
        .map(|player| as_told_apart(&player.match_name))
        .collect();
    for youngster in youngsters {
        tell_apart(youngster, &mut surnames, default_names_definition(), rng);
    }
}

/// The youngsters in a youth report whom the manager has neither signed nor turned down.
fn undecided_prospects(message: &InboxMessage) -> impl Iterator<Item = &Player> {
    let undecided = |prospect: &&Player| {
        let his = format!("prospect:{}", prospect.id);
        let mut actions = message.actions.iter();
        actions.any(|action| action.id == his && !action.resolved)
    };
    let prospects = message.context.youth_prospects.iter().flatten();
    prospects.filter(undecided)
}

/// A random first/last pair from `pool`. Callers must have checked it is usable.
fn draw_name(pool: &NamePool, rng: &mut impl Rng) -> (String, String) {
    let first = pool.first_names[rng.random_range(0..pool.first_names.len())].clone();
    let last = pool.last_names[rng.random_range(0..pool.last_names.len())].clone();
    (first, last)
}

/// The nation whose names a nation without a pool of its own uses: the nearest by language, or by
/// the names its players bear. Some are only the least wrong of the pools there are (an Indian with
/// an English name), and a package that ships the pool itself is not affected.
fn lender(nationality: &str) -> Option<&'static str> {
    Some(match nationality {
        "AT" | "CH" | "LI" | "LU" => "DE",
        "BA" | "SI" => "HR",
        "ME" | "MK" => "RS",
        "BY" | "BG" | "GE" | "AM" | "KZ" | "UZ" | "TJ" | "KG" | "TM" => "RU",
        "AL" | "XK" | "AZ" => "TR",
        "SK" => "CZ",
        "FI" | "EE" => "SE",
        "IS" | "FO" => "NO",
        "LT" | "LV" => "PL",
        "MD" => "RO",
        "CY" => "GR",
        "MT" | "SM" => "IT",
        "AD" | "GI" | "PH" => "ES",
        "IL" | "CA" | "GU" => "US",
        "PY" => "AR",
        "BO" => "PE",
        "GT" | "HN" | "SV" | "NI" => "MX",
        "CR" | "PA" => "CO",
        "CU" | "DO" | "PR" => "VE",
        "HT" | "MG" | "MU" | "SC" | "NC" | "PF" => "FR",
        "JM" | "TT" | "BB" | "AG" | "GD" | "KN" | "LC" | "VC" | "DM" | "BS" | "BM" | "KY"
        | "MS" | "VG" | "VI" | "TC" | "AI" | "BZ" | "GY" | "AU" | "NZ" | "PG" | "FJ" | "SB"
        | "CK" | "AS" | "WS" | "TO" | "VU" | "IN" | "NP" | "LK" | "BT" => "ENG",
        "CW" | "AW" | "SR" => "NL",
        "DZ" | "TN" | "LY" => "MA",
        "SD" | "ET" | "ER" | "DJ" | "SO" | "KM" | "IQ" | "JO" | "LB" | "PS" | "SY" | "PK"
        | "BD" | "MV" => "EG",
        "MR" | "GM" | "GN" | "ML" => "SN",
        "BF" | "BJ" | "TG" | "NE" => "CI",
        "GA" | "CG" | "CD" | "CF" | "TD" | "GQ" | "RW" | "BI" => "CM",
        "AO" | "CV" | "GW" | "MZ" | "ST" | "TL" => "PT",
        "SL" | "LR" | "KE" | "UG" | "TZ" | "ZM" | "ZW" | "MW" | "BW" | "LS" | "SZ" | "NA"
        | "ZA" | "SS" => "GH",
        "QA" | "AE" | "BH" | "KW" | "OM" | "YE" | "ID" | "MY" | "BN" => "SA",
        "AF" => "IR",
        "TW" | "HK" | "MO" | "SG" | "VN" | "TH" | "LA" | "KH" | "MM" | "MN" => "CN",
        "KP" => "KR",
        _ => return None,
    })
}

/// The pool to borrow from when neither a nationality nor its [`lender`] has one, as in a package
/// or an override with pools of its own.
///
/// Prefers a pool from the same confederation, then any usable pool. This used to
/// take `pools.keys().min()`, the lexicographically smallest key, which for the
/// shipped set is always `AR`: a Pole, a Nigerian and a Japanese player were
/// all named Ezequiel, deterministically.
///
/// Both sides of the region comparison must resolve to a *declared* region.
/// `region_for_code` answers `europe` for anything it does not recognise, so
/// matching on it would file every unknown key — a package keying its pools
/// `BRA`/`ESP`/`JPN`, say — as European, then hand a Pole a Japanese name
/// while a Brazilian matched none of them. An unknown code on either side falls
/// straight through to "any usable pool" instead, which is merely arbitrary
/// rather than confidently wrong.
///
/// Candidates are sorted before the draw because `pools` is a `HashMap` whose
/// iteration order is randomized per process.
fn fallback_pool<'a>(
    nationality: &str,
    names_def: &'a NamesDefinition,
    rng: &mut impl Rng,
) -> Option<&'a NamePool> {
    let usable = NamePool::is_usable;
    let region_of = |code: &str| nations::nation_by_code(code).map(|nation| nation.region_id);

    let mut candidates: Vec<(&String, &NamePool)> = Vec::new();
    if let Some(region) = region_of(nationality) {
        candidates = names_def
            .pools
            .iter()
            .filter(|(code, pool)| usable(pool) && region_of(code) == Some(region))
            .collect();
    }
    if candidates.is_empty() {
        candidates = names_def
            .pools
            .iter()
            .filter(|(_, pool)| usable(pool))
            .collect();
    }
    if candidates.is_empty() {
        return None;
    }
    candidates.sort_by(|left, right| left.0.cmp(right.0));

    Some(candidates[rng.random_range(0..candidates.len())].1)
}

/// Resolve a club's declared country to a nationality code, or `None` when it
/// names no nation the game knows.
///
/// Replaces `country_to_iso`, which matched 17 country names by hand and
/// answered `"ENG"` for everything else — so `"country": "Japan"` filled 60% of
/// every Japanese club with English players, with nothing in the log or the UI
/// to say so. Its length heuristic was a second wrong answer: any 2–3 character
/// string was passed through as though it were a code.
///
/// `None` is the important part. An unresolvable country must stay explicitly
/// unknown so the caller can draw from the whole distribution, rather than
/// being handed a real, specific, wrong nationality.
fn resolve_nationality_code(country: &str) -> Option<String> {
    let trimmed = country.trim();
    if trimmed.is_empty() {
        return None;
    }

    // Football identities first: this is what maps "England"/"english"/"eng" —
    // and the UK home nations generally — onto the codes the game uses.
    let normalized = domain::identity::normalize_football_nation_code(trimmed);
    if nations::nation_by_code(&normalized).is_some() {
        return Some(normalized);
    }
    // `GB` is a real football identity but never a generated nationality; the
    // caller canonicalises it to ENG.
    if normalized == "GB" {
        return Some(normalized);
    }

    // Then the catalog's own display names, which is what makes "Japan",
    // "Nigeria" and the other 190-odd nations resolve at all.
    nations::nation_by_name(trimmed).map(|nation| nation.code.to_string())
}

/// Every nationality a generated player can have, repeated in proportion to how
/// often it should come up.
///
/// #452: this used to be `names_def.pools.keys()` — the 17 name-pool keys. A
/// lookup table was doing the job of a population model, so a world contained
/// at most ~16 nationalities (14 of them European) no matter how many countries
/// it had, and no amount of catalog work could change that.
///
/// Weight has two factors, because a nation's standing has two parts and the
/// catalog only records one of them.
///
/// *Rank within region* comes from [`nations::NATION_CATALOG`], already
/// documented as "strongest footballing traditions first within each region" —
/// a signal the codebase maintains anyway.
///
/// *Region depth* has to be declared, and [`REGION_WEIGHT`] declares it. Rank
/// alone is a **rank among unequal fields**: it makes the top of every region
/// equal, so Costa Rica draws as often as Brazil and France, New Zealand
/// outranks Spain, and a world ends up with more Central American players than
/// South American ones. Multiplying restores the comparison the catalog cannot
/// express, and keeps the ordering rank already gets right inside a region.
///
/// [`nations::ADDITIONAL_NATIONS`] form a flat low-weight tail: reachable, but
/// rare, and deliberately not region-scaled — they are outside the World Cup
/// pool, which is the only claim being made about them.
///
/// Deliberately *not* `NationGen.strength`: that exists for only the 16
/// generation nations and is already spoken for by club reputation, so using it
/// here would privilege exactly the nations this issue is about and couple two
/// unrelated models.
///
/// Expanded into a plain `Vec` so callers keep drawing with a uniform index —
/// the weighting lives here, once, instead of at every draw site. Built once:
/// it derives purely from `&'static` catalogs, and the order must be stable or
/// seeded generation stops reproducing.
pub(in crate::generator) fn nationality_distribution() -> &'static Vec<String> {
    static DISTRIBUTION: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    DISTRIBUTION.get_or_init(|| {
        /// Weight of the strongest nation in a region. Ranks below it step down
        /// by one, so a region's top handful dominate its share without
        /// shutting the rest out.
        const TOP_WEIGHT: usize = 12;
        /// Floor for a World Cup nation, and the flat weight of the tail. Two
        /// tiers rather than one: Europe alone has 26 catalog nations, so a
        /// single floor of 1 made everything past rank 11 exactly as likely as
        /// a merely-selectable nation — Poland would have drawn as often as
        /// Andorra. A qualifying nation should always outrank a non-entrant.
        const CATALOG_FLOOR: usize = 2;
        const TAIL_WEIGHT: usize = 1;

        let mut pool = Vec::new();
        let mut seen_in_region: std::collections::HashMap<&str, usize> =
            std::collections::HashMap::new();

        for nation in nations::NATION_CATALOG {
            let rank = seen_in_region.entry(nation.region_id).or_insert(0);
            let within_region = TOP_WEIGHT.saturating_sub(*rank).max(CATALOG_FLOOR);
            let weight = within_region * region_weight(nation.region_id);
            *rank += 1;
            for _ in 0..weight {
                pool.push(nation.code.to_string());
            }
        }
        for nation in nations::ADDITIONAL_NATIONS {
            for _ in 0..TAIL_WEIGHT {
                pool.push(nation.code.to_string());
            }
        }
        pool
    })
}

/// The catalog distribution, plus the countries a world declares for itself.
///
/// A package country is absent from both catalogs by definition, so the static
/// pool cannot contain it and a club in one used to draw its whole squad from
/// elsewhere. Declared countries are appended at [`DECLARED_WEIGHT`] — heavy
/// enough that they actually appear in neighbouring squads, light enough that
/// declaring a handful does not drown out the rest of the world.
///
/// A declared id that *is* already a catalog code (a package covering real
/// nations, the common case) is skipped rather than added twice: it is already
/// in the pool at its proper weight, and appending would quietly promote it.
pub(in crate::generator) fn nationality_distribution_including<'a>(
    declared: impl Iterator<Item = &'a str>,
) -> Vec<String> {
    /// Pool entries per declared country. Matches a mid-table catalog nation:
    /// present and drawable, not dominant.
    const DECLARED_WEIGHT: usize = 12;

    let mut pool = nationality_distribution().clone();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    for id in declared {
        let code = canonicalize_generated_nationality(id);
        if code.is_empty() || nations::nation_by_code(&code).is_some() || !seen.insert(code.clone())
        {
            continue;
        }
        for _ in 0..DECLARED_WEIGHT {
            pool.push(code.clone());
        }
    }
    pool
}

/// How much of the world's football a region accounts for, as a multiplier on
/// rank within it.
///
/// Hand-authored on purpose: no existing field carries it. `NationDef` records
/// a code, a name and a region, and the catalog's ordering is explicitly
/// *within* each region — so there is nothing to derive a cross-region
/// comparison from, and inventing one from list length would say only that
/// Africa has many federations, not that it supplies many players.
///
/// The numbers are deliberately coarse. They are a first approximation of where
/// professional players come from, not a ranking of national teams, and they
/// should be tuned against generated worlds rather than argued about in the
/// abstract.
fn region_weight(region_id: &str) -> usize {
    match region_id {
        "europe" => 6,
        "south-america" => 5,
        "africa" => 3,
        "asia" => 2,
        "north-america" | "central-america" => 2,
        "oceania" => 1,
        // `region_for_code` defaults unknown codes to europe, so an unrecognised
        // region here means the catalog gained one this table has not been told
        // about. Weight it as a modest region rather than silently as Europe.
        _ => 2,
    }
}

pub(super) fn resolve_def_name(
    def: &PlayerDef,
    nationality: &str,
    names_def: &NamesDefinition,
    rng: &mut impl Rng,
) -> (String, String) {
    written_name(def).unwrap_or_else(|| pick_name_from_def(nationality, names_def, rng))
}

/// The first and last name the author wrote, if he wrote any.
fn written_name(def: &PlayerDef) -> Option<(String, String)> {
    if !def.first_name.is_empty() || !def.last_name.is_empty() {
        Some((def.first_name.clone(), def.last_name.clone()))
    } else if !def.name.is_empty() {
        let mut parts = def.name.splitn(2, ' ');
        let first = parts.next().unwrap_or("").to_string();
        let last = parts.next().unwrap_or("").to_string();
        Some((first, last))
    } else {
        None
    }
}

/// What the player is called on the pitch.
///
/// The authored `name` without the leading words it shares with the first name, so "Alfredo Di
/// Stefano" is "Di Stefano" and "Nicolás de la Cruz" keeps its particles; a `name` that shares
/// none ("Pelé", "Kaká") is the whole `name`. With no `name`, the last name (or the full name
/// when there is none), as before. `firstName`/`lastName` stay the real name.
pub(super) fn authored_match_name(
    name: &str,
    first_name: &str,
    last_name: &str,
    full_name: &str,
) -> String {
    let name_words: Vec<&str> = name.split_whitespace().collect();
    if name_words.is_empty() {
        return if last_name.is_empty() {
            full_name.to_string()
        } else {
            last_name.to_string()
        };
    }
    let shared = name_words
        .iter()
        .zip(first_name.split_whitespace())
        .take_while(|(called, real)| called.to_lowercase() == real.to_lowercase())
        .count();
    // A name that is only the first name stays whole rather than becoming empty.
    if shared == 0 || shared == name_words.len() {
        name_words.join(" ")
    } else {
        name_words[shared..].join(" ")
    }
}

#[cfg(test)]
mod tests {
    use super::super::fixtures::generate_from_json;
    use super::*;
    use crate::seed::rng_from_u64;

    fn authored_names(value: serde_json::Value) -> (String, String) {
        let mut def = serde_json::json!({
            "id": "p1", "club": "club-id", "nationality": "BRA", "position": "Striker",
            "dateOfBirth": "1990-01-01", "overall": 70,
        });
        def.as_object_mut()
            .unwrap()
            .extend(value.as_object().unwrap().clone());
        let player = generate_from_json(def, 2026);
        (player.full_name, player.match_name)
    }

    /// Given players authored with a `name` beside their real first and last names (#556)
    /// When they are generated
    /// Then `full_name` is the real name and `match_name` is what they are called: the `name`
    ///      without the words it shares with the first name, or the whole `name` when it
    ///      shares none (a nickname).
    #[test]
    fn an_authored_name_is_what_the_player_is_called() {
        let cases = [
            // nickname: shares nothing with the first name
            (
                serde_json::json!({"name": "Kaká", "firstName": "Ricardo Izecson", "lastName": "dos Santos Leite"}),
                "Ricardo Izecson dos Santos Leite",
                "Kaká",
            ),
            // plain "First Last" that repeats the first name
            (
                serde_json::json!({"name": "Iker Casillas", "firstName": "Iker", "lastName": "Casillas Fernández"}),
                "Iker Casillas Fernández",
                "Casillas",
            ),
            // the first name is longer than the part of it the name repeats
            (
                serde_json::json!({"name": "Lionel Messi", "firstName": "Lionel Andrés", "lastName": "Messi Cuccittini"}),
                "Lionel Andrés Messi Cuccittini",
                "Messi",
            ),
            // compound surname with particles: nothing past the first name is dropped
            (
                serde_json::json!({"name": "Nicolás de la Cruz", "firstName": "Nicolás", "lastName": "de la Cruz Bascuñán"}),
                "Nicolás de la Cruz Bascuñán",
                "de la Cruz",
            ),
            (
                serde_json::json!({"name": "Alfredo Di Stefano", "firstName": "Alfredo", "lastName": "Di Stéfano Laulhé"}),
                "Alfredo Di Stéfano Laulhé",
                "Di Stefano",
            ),
            // the comparison ignores case
            (
                serde_json::json!({"name": "Nicolás de la Cruz", "firstName": "nicolás", "lastName": "de la Cruz Bascuñán"}),
                "nicolás de la Cruz Bascuñán",
                "de la Cruz",
            ),
            // a name that is only the first name stays whole, never empty
            (
                serde_json::json!({"name": "Ronaldo", "firstName": "Ronaldo", "lastName": "Nazário de Lima"}),
                "Ronaldo Nazário de Lima",
                "Ronaldo",
            ),
            // no `name`: today's fallback, the last name
            (
                serde_json::json!({"firstName": "John", "lastName": "Smith"}),
                "John Smith",
                "Smith",
            ),
            // only a `name`, no first or last: it is split, and the first word is the first name
            (
                serde_json::json!({"name": "Lionel Messi"}),
                "Lionel Messi",
                "Messi",
            ),
        ];
        for (authored, full_name, match_name) in cases {
            assert_eq!(
                authored_names(authored.clone()),
                (full_name.to_string(), match_name.to_string()),
                "{authored}"
            );
        }
    }

    /// #453: `country_to_iso` recognised 17 country names and answered `"ENG"`
    /// for everything else, so a package with `"country": "Japan"` filled 60% of
    /// every Japanese club with English players — silently.
    #[test]
    fn a_country_name_outside_the_old_hardcoded_list_resolves_to_its_own_code() {
        for (name, expected) in [
            ("Japan", "JP"),
            ("Nigeria", "NG"),
            ("Poland", "PL"),
            ("Mexico", "MX"),
            ("Serbia", "RS"),
        ] {
            assert_eq!(
                resolve_nationality_code(name).as_deref(),
                Some(expected),
                "{name} should resolve to {expected}"
            );
        }
    }

    #[test]
    fn the_country_names_the_old_list_did_know_still_resolve() {
        for (name, expected) in [
            ("England", "ENG"),
            ("Scotland", "SCO"),
            ("Republic of Ireland", "IE"),
            ("Brazil", "BR"),
            ("Sweden", "SE"),
        ] {
            assert_eq!(resolve_nationality_code(name).as_deref(), Some(expected));
        }
    }

    #[test]
    fn a_code_resolves_to_itself() {
        for code in ["JP", "BR", "ENG", "NIR", "GW"] {
            assert_eq!(resolve_nationality_code(code).as_deref(), Some(code));
        }
    }

    /// A package may declare its own country with a slug id (`scaffold` emits
    /// one for any country outside the catalog). That is unresolvable — and the
    /// answer must be "unknown", not a real, specific, wrong nationality.
    #[test]
    fn an_unresolvable_country_is_unknown_rather_than_england() {
        for unknown in ["atlantis", "Fictland", "", "   "] {
            assert_eq!(
                resolve_nationality_code(unknown),
                None,
                "{unknown:?} must not resolve to a real nation"
            );
        }
    }

    /// The length heuristic passed any 2–3 character string straight through as
    /// though it were a code — a different wrong answer for a different input.
    ///
    /// This is about the *catalog* resolver alone: `zz` names no real nation, so
    /// on its own it is unresolvable. It is emphatically not a statement that a
    /// two-letter id can never be a nationality — a package declaring `ZZ` makes
    /// it one, which `a_package_declared_country_supplies_its_own_clubs` covers.
    #[test]
    fn a_short_string_that_is_not_a_nation_code_is_not_treated_as_one() {
        assert_eq!(resolve_nationality_code("zz"), None);
        assert_eq!(resolve_nationality_code("xyz"), None);
    }

    #[test]
    fn an_unresolvable_club_country_never_produces_an_english_squad() {
        let mut rng = crate::seed::rng_from_u64(597);
        let pool = nationality_distribution();

        let drawn: Vec<String> = (0..400)
            .map(|_| pick_nationality_from_def("atlantis", pool, &mut rng))
            .collect();
        let english = drawn.iter().filter(|code| *code == "ENG").count();

        // With the old code every one of these was ENG. Drawn from the whole
        // distribution, England is one nation among 211 — a handful is fine, a
        // majority is the bug.
        assert!(
            english < drawn.len() / 4,
            "{english}/{} drawn as English for an unresolvable country",
            drawn.len()
        );
    }

    /// A package declares its own country, and its clubs must be staffed with
    /// people from it. This is the whole point of authoring a package, and the
    /// catalog cannot help: `ZZ` is in neither list, so drawing from the static
    /// distribution alone leaves a Zedlandian club with no Zedlandians at all.
    #[test]
    fn a_package_declared_country_supplies_its_own_clubs() {
        let mut rng = crate::seed::rng_from_u64(597);
        let pool = nationality_distribution_including(["ZZ"].into_iter());

        assert!(
            pool.iter().any(|code| code == "ZZ"),
            "a declared country must be drawable"
        );

        let drawn: Vec<String> = (0..400)
            .map(|_| pick_nationality_from_def("ZZ", &pool, &mut rng))
            .collect();
        let local = drawn.iter().filter(|code| *code == "ZZ").count();

        // The local share is 60%; allow generous slack for the draw. The bug
        // being guarded is zero, not a few points either way.
        assert!(
            local > drawn.len() / 3,
            "{local}/{} drawn from the club's own declared country",
            drawn.len()
        );
    }

    /// A declared id that is already a catalog code must not be appended a
    /// second time — it is in the pool at its proper weight already, and
    /// stacking would quietly promote whichever real nations a package happens
    /// to name.
    #[test]
    fn declaring_a_country_the_catalog_already_has_does_not_promote_it() {
        let baseline = nationality_distribution()
            .iter()
            .filter(|c| *c == "BR")
            .count();
        let pool = nationality_distribution_including(["BR", "br"].into_iter());
        let after = pool.iter().filter(|c| *c == "BR").count();

        assert_eq!(after, baseline, "Brazil must keep its catalog weight");
    }

    /// #452: the draw used to be over the 17 name-pool keys, so a world could
    /// only ever contain ~16 nationalities however many countries it held.
    #[test]
    fn the_nationality_distribution_spans_the_whole_catalog() {
        let pool = nationality_distribution();
        let distinct: std::collections::HashSet<&String> = pool.iter().collect();

        assert!(
            distinct.len() > 200,
            "the draw should span the catalog, got {} nationalities",
            distinct.len()
        );
        for code in ["JP", "NG", "PL", "MX", "RS"] {
            assert!(
                distinct.contains(&code.to_string()),
                "{code} should be drawable"
            );
        }
    }

    /// Weighted, not uniform — the issue is explicit that "uniform across all
    /// nations would be as wrong as today's behaviour, just differently".
    #[test]
    fn stronger_footballing_nations_are_drawn_more_often() {
        let pool = nationality_distribution();
        let count = |code: &str| pool.iter().filter(|entry| *entry == code).count();

        // Top of its region beats a lower-ranked neighbour, which beats a
        // merely-selectable nation.
        assert!(
            count("FR") > count("PL"),
            "FR {} vs PL {}",
            count("FR"),
            count("PL")
        );
        assert!(
            count("PL") > count("AD"),
            "PL {} vs AD {}",
            count("PL"),
            count("AD")
        );
        assert!(
            count("BR") > count("BO"),
            "BR {} vs BO {}",
            count("BR"),
            count("BO")
        );
    }

    /// Rank is only meaningful inside a region, so the assertions above cannot
    /// see the failure that matters most: with no region factor, the top of
    /// every region weighs the same and Costa Rica draws as often as Brazil.
    #[test]
    fn a_regions_depth_counts_not_just_rank_within_it() {
        let pool = nationality_distribution();
        let count = |code: &str| pool.iter().filter(|entry| *entry == code).count();

        // Each pair is top-of-region against top-of-region, so rank alone ties
        // them and only the region factor can separate them.
        assert!(
            count("BR") > count("CR"),
            "BR {} vs CR {}",
            count("BR"),
            count("CR")
        );
        assert!(
            count("FR") > count("CR"),
            "FR {} vs CR {}",
            count("FR"),
            count("CR")
        );
        assert!(
            count("BR") > count("NZ"),
            "BR {} vs NZ {}",
            count("BR"),
            count("NZ")
        );

        // And a mid-table European outranks the best of a shallow region.
        assert!(
            count("IT") > count("NZ"),
            "IT {} vs NZ {}",
            count("IT"),
            count("NZ")
        );

        // South America must out-supply Central America overall, which was
        // inverted while rank was the only factor.
        let region_share = |region: &str| {
            pool.iter()
                .filter(|code| nations::region_for_code(code) == region)
                .count()
        };
        assert!(
            region_share("south-america") > region_share("central-america"),
            "south-america {} vs central-america {}",
            region_share("south-america"),
            region_share("central-america")
        );
    }

    /// The pool is indexed with the RNG, so its order has to be stable or the
    /// same seed stops producing the same world.
    ///
    /// Built from scratch rather than compared against the memoised copy:
    /// `nationality_distribution()` returns the same `&'static` reference every
    /// time, so asserting it equals itself passes even if the builder iterated
    /// a `HashMap` and produced a different order on every run.
    #[test]
    fn the_distribution_is_stable_across_builds() {
        let build = || {
            let mut pool = Vec::new();
            let mut seen_in_region: std::collections::HashMap<&str, usize> =
                std::collections::HashMap::new();
            for nation in nations::NATION_CATALOG {
                let rank = seen_in_region.entry(nation.region_id).or_insert(0);
                let weight = 12usize.saturating_sub(*rank).max(2) * region_weight(nation.region_id);
                *rank += 1;
                for _ in 0..weight {
                    pool.push(nation.code.to_string());
                }
            }
            for nation in nations::ADDITIONAL_NATIONS {
                pool.push(nation.code.to_string());
            }
            pool
        };

        assert_eq!(build(), build(), "two independent builds must agree");
        assert_eq!(
            &build(),
            nationality_distribution(),
            "and must agree with the memoised pool"
        );
    }

    /// Given every nation a player can come from
    /// When his name pool is looked for among the ones the game ships
    /// Then it is his nation's own or that of the nation it borrows from, never a random one.
    #[test]
    fn every_nation_has_names_of_its_own_or_a_nation_to_borrow_them_from() {
        let pools = &default_names_definition().pools;
        for nation in nations::all_nations() {
            let lender = lender(nation.code).unwrap_or(nation.code);
            assert!(pools.contains_key(lender), "{}: {lender}", nation.name);
        }
    }

    /// Given the names the game ships
    /// When three hundred Italians are named
    /// Then they are hardly ever called the same, and Rossi comes up more than a rare surname.
    #[test]
    fn common_names_come_up_more_often_and_few_are_repeated_in_full() {
        let names = default_names_definition();
        let mut rng = rng_from_u64(7);
        let drawn: Vec<_> = (0..300)
            .map(|_| pick_name_from_def("IT", names, &mut rng))
            .collect();
        let different: HashSet<_> = drawn.iter().collect();
        assert!(different.len() > 280, "{} different", different.len());

        let surnames = &names.pools["IT"].last_names;
        let times = |name: &str| surnames.iter().filter(|one| *one == name).count();
        assert!(times("Rossi") > 3 * times("Maldini"));
        assert!(times("Maldini") > 0);
    }

    /// A man of `team` called `surname`.
    fn man(team: &str, surname: &str) -> Player {
        let mut rng = rng_from_u64(11);
        let mut player = crate::generator::generate_national_team_player("IT", 5, 2026, &mut rng);
        player.id = format!("{team}-{surname}");
        player.team_id = Some(team.into());
        player.match_name = surname.into();
        player
    }

    /// The surnames three youngsters called `surname` end up with when they join Bari, the user's
    /// club in `game`.
    fn three_join_bari(game: &mut Game, surname: &str) -> HashSet<String> {
        game.manager.team_id = Some("bari".into());
        let mut youngsters = [(); 3].map(|_| man("bari", surname));
        tell_apart_from_team_mates(youngsters.iter_mut(), "bari", game, &mut rng_from_u64(1));
        youngsters.into_iter().map(|one| one.match_name).collect()
    }

    /// Given a club with a Ricci among its players, and another club with a Rossi
    /// When three youngsters called Ricci join the first
    /// Then every one of them is given a surname nobody in the club has.
    #[test]
    fn youngsters_do_not_share_a_surname_with_their_team_mates() {
        let mut game = crate::test_support::game_with_user_at_user(
            Vec::new(),
            vec![man("bari", "Ricci"), man("parma", "Rossi")],
        );

        let surnames = three_join_bari(&mut game, "Ricci");

        assert_eq!(surnames.len(), 3);
        assert!(!surnames.contains("Ricci"));
    }

    /// Given a club whose only Ricci is out on loan
    /// When three youngsters called Ricci join it
    /// Then none of them keeps the surname of the man who will come back.
    #[test]
    fn youngsters_do_not_share_a_surname_with_a_man_out_on_loan() {
        let mut lent = man("parma", "Ricci");
        lent.active_loan = Some(domain::player::ActiveLoan {
            parent_team_id: "bari".into(),
            loan_team_id: "parma".into(),
            start_date: "2026-07-01".into(),
            end_date: "2027-06-30".into(),
            wage_contribution_pct: 100,
            buy_option_fee: None,
            previous_seasons_minutes: 0,
            previous_seasons_appearances: 0,
            loan_start_minutes: 0,
            loan_start_appearances: 0,
            development_reported_minutes: 0,
            development_reported_appearances: 0,
        });
        let mut game = crate::test_support::game_with_user_at_user(Vec::new(), vec![lent]);

        assert!(!three_join_bari(&mut game, "Ricci").contains("Ricci"));
    }

    /// Given a scout's report whose Ricci the manager has still to answer for, and whose Rossi he
    ///       has turned down
    /// When three youngsters join his club
    /// Then none of them is called Ricci, who may yet sign, and one may be called Rossi.
    #[test]
    fn youngsters_do_not_share_a_surname_with_one_still_to_be_decided_about() {
        use domain::message::{ActionType, MessageAction, MessageContext};
        let prospects = vec![man("none", "Ricci"), man("none", "Rossi")];
        let mut report = InboxMessage::new(
            "youth-scout-1".into(),
            String::new(),
            String::new(),
            "Ann Scout".into(),
            "2026-09-01".into(),
        );
        report.actions = prospects
            .iter()
            .map(|prospect| MessageAction {
                id: format!("prospect:{}", prospect.id),
                label: String::new(),
                action_type: ActionType::Acknowledge,
                resolved: prospect.match_name == "Rossi",
                label_key: None,
            })
            .collect();
        report.context = MessageContext {
            youth_prospects: Some(prospects),
            ..MessageContext::default()
        };
        let mut game = crate::test_support::game_with_user_at_user(Vec::new(), Vec::new());
        game.messages = vec![report];

        assert!(!three_join_bari(&mut game, "Ricci").contains("Ricci"));
        assert!(three_join_bari(&mut game, "Rossi").contains("Rossi"));
    }

    /// Given a man called Da Silva, and a pool that writes it da Silva
    /// When another is told apart from him
    /// Then he is called something else, because the pitch writes both in capitals.
    #[test]
    fn two_surnames_that_differ_only_in_capitals_are_one() {
        let pool = NamePool {
            first_names: vec!["Marco".into()],
            last_names: vec!["da Silva".into(), "Costa".into()],
        };
        let names = NamesDefinition {
            version: 1,
            description: String::new(),
            pools: [("IT".to_string(), pool)].into(),
        };
        let mut surnames = HashSet::new();
        let mut rng = rng_from_u64(3);
        tell_apart(
            &mut man("bari", "Da Silva"),
            &mut surnames,
            &names,
            &mut rng,
        );
        let mut second = man("bari", "da Silva");

        tell_apart(&mut second, &mut surnames, &names, &mut rng);

        assert_eq!(second.match_name, "Costa");
    }

    /// Given the names the game ships
    /// When their spellings are compared
    /// Then no pool writes one name in two ways that differ only in capitals.
    #[test]
    fn a_shipped_pool_writes_each_name_in_one_way() {
        for (code, pool) in &default_names_definition().pools {
            for list in [&pool.first_names, &pool.last_names] {
                let spellings: HashSet<&String> = list.iter().collect();
                let names: HashSet<String> = list.iter().map(|one| one.to_lowercase()).collect();
                assert_eq!(spellings.len(), names.len(), "{code}");
            }
        }
    }

    /// Given a new world
    /// When every club has its players
    /// Then in none of them two men share a surname.
    #[test]
    fn a_new_world_has_no_club_with_a_surname_twice() {
        let (_, players, _) = crate::generator::generate_world_with_rng(
            rng_from_u64(597),
            &crate::generator::WorldGenConfig::compact(),
            &crate::generator::DefinitionSources::embedded_only(),
        );
        let mut seen = HashSet::new();
        let twice: Vec<_> = players
            .iter()
            .filter(|player| player.team_id.is_some())
            .filter(|player| !seen.insert((&player.team_id, &player.match_name)))
            .map(|player| &player.full_name)
            .collect();
        assert!(seen.len() > 300);
        assert!(twice.is_empty(), "{twice:?}");
    }

    /// Given a pool of three surnames and a squad of four
    /// When they are told apart
    /// Then the first three have one each, and the fourth keeps a name although it is taken.
    #[test]
    fn a_surname_is_repeated_only_when_there_is_no_other_left() {
        let pool = NamePool {
            first_names: vec!["Marco".into()],
            last_names: vec!["Ricci".into(), "Rossi".into(), "Bianchi".into()],
        };
        let names = NamesDefinition {
            version: 1,
            description: String::new(),
            pools: [("IT".to_string(), pool)].into(),
        };
        let mut rng = rng_from_u64(3);
        let mut surnames = HashSet::new();
        let squad: Vec<Player> = (0..4)
            .map(|_| {
                let mut player =
                    crate::generator::generate_national_team_player("IT", 5, 2026, &mut rng);
                player.match_name = "Ricci".into();
                tell_apart(&mut player, &mut surnames, &names, &mut rng);
                player
            })
            .collect();
        assert_eq!(surnames.len(), 3);
        for player in &squad[1..3] {
            assert_eq!(player.full_name, format!("Marco {}", player.match_name));
        }
    }

    /// Given a player's own names file with two surnames in all, far fewer than a squad
    /// When a world is created with it
    /// Then every club still has its whole squad, named from those two and repeating them.
    #[test]
    fn a_world_named_from_two_surnames_is_still_a_whole_world() {
        let dir = std::env::temp_dir().join(format!("ofm-two-surnames-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("default_names.json"),
            r#"{"pools":{"IT":{"first_names":["Marco"],"last_names":["Ricci","Rossi"]}}}"#,
        )
        .unwrap();
        let config = crate::generator::WorldGenConfig::compact();

        let (teams, players, _) = crate::generator::generate_world_with_rng(
            rng_from_u64(597),
            &config,
            &crate::generator::DefinitionSources::searching([dir.clone()]),
        );
        std::fs::remove_dir_all(&dir).unwrap();

        assert!(!teams.is_empty());
        for team in &teams {
            let squad = players
                .iter()
                .filter(|player| player.team_id.as_ref() == Some(&team.id));
            assert_eq!(squad.count(), crate::generator::GENERATED_CLUB_PLAYERS);
        }
        let surnames: HashSet<&str> = players.iter().map(|one| &*one.match_name).collect();
        assert_eq!(surnames, HashSet::from(["Ricci", "Rossi"]));
    }
}
