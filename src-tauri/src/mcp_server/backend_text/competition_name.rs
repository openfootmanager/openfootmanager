//! A division's or competition's display name, in English: `competitionDisplayName` in
//! `src/lib/competitionName.ts`, which the screen calls from `normalizeDivisionName` and
//! `normalizeReportCompetitionName` in `src/utils/backendI18n.ts`. A generated competition is
//! stored under an English template name ("Germany Second Division"); the notice or report also
//! carries its name key, country, season, tier and phase, so the name reads as every other screen
//! names it. `src/utils/backendTextGolden.json` holds the two sides to the same text.

use super::{english, interpolate, resolve, ExtraTranslations, Params};
use domain::league::{Fixture, FixtureCompetition, League};
use ofm_core::end_of_season::{
    division_phase as division_phase_of, division_tier as division_tier_of,
};
use ofm_core::game::Game;

const DIVISION_CHANGE_SUBJECTS: [&str; 2] =
    ["be.msg.promotion.subject", "be.msg.relegation.subject"];
const REPORT_COMPETITION_BODY: &str = "be.news.matchReport.reportCompetition.body";
const SEASON_PREVIEW_BODY: &str = "be.news.seasonPreview.body";
const SEASON_AWARDS_BODY: &str = "be.news.seasonAwards.";

/// The names with a tier in them, which a split-season division's phase is appended to.
const TIER_TEMPLATES: [&str; 4] = [
    "tournaments.competitions.league",
    "tournaments.competitions.firstDivision",
    "tournaments.competitions.secondDivision",
    "tournaments.competitions.tierDivision",
];
const PHASE_OPENING: &str = "tournaments.competitions.phaseOpening";
const PHASE_CLOSING: &str = "tournaments.competitions.phaseClosing";

/// What `competitionDisplayName` is given: the stored name and the key it is named from, and the
/// parts a template can read.
struct NamedCompetition<'a> {
    stored: &'a str,
    translations: &'a ExtraTranslations,
    name_key: &'a str,
    country_id: Option<&'a str>,
    season: Option<String>,
    /// A division's tier, when the notice carries one (a whole number above zero).
    tier: Option<i64>,
    /// `opening` or `closing` for a split-season division; any other phase names nothing.
    phase: Option<&'a str>,
}

/// A promotion or relegation names the division the club moved to by its name key, country, season,
/// tier and phase (`normalizeDivisionName`); without a key the stored name stands.
pub(super) fn apply_message(
    subject_key: Option<&str>,
    params: &mut Params,
    translations: &ExtraTranslations,
) {
    let is_division_change = subject_key.is_some_and(|key| DIVISION_CHANGE_SUBJECTS.contains(&key));
    if !is_division_change {
        return;
    }
    let Some(name_key) = params.get("divisionKey").filter(|key| !key.is_empty()) else {
        return;
    };
    let name = display_name(&NamedCompetition {
        stored: params.get("division").map_or("", String::as_str),
        translations,
        name_key,
        country_id: params.get("divisionCountry").map(String::as_str),
        season: season_year(params.get("divisionSeason")),
        tier: division_tier(params.get("divisionTier")),
        phase: division_phase(params.get("divisionPhase")),
    });
    params.insert("division".to_string(), name);
}

/// A match report, a season preview and the season awards name their competition the same way
/// (`normalizeReportCompetitionName`: the key, country, season and, when the article carries them,
/// the tier and phase). A preview written before it named its division has none, and says "The
/// league" rather than show a placeholder (`normalizeSeasonPreviewDivision`).
pub(super) fn apply_article(
    body_key: Option<&str>,
    params: &mut Params,
    translations: &ExtraTranslations,
) {
    let names_a_competition = body_key.is_some_and(|key| {
        key == REPORT_COMPETITION_BODY
            || key == SEASON_PREVIEW_BODY
            || key.starts_with(SEASON_AWARDS_BODY)
    });
    if !names_a_competition {
        return;
    }
    if let Some(name_key) = params.get("competitionKey").filter(|key| !key.is_empty()) {
        let name = display_name(&NamedCompetition {
            stored: params.get("competition").map_or("", String::as_str),
            translations,
            name_key,
            country_id: params.get("competitionCountry").map(String::as_str),
            season: season_year(params.get("competitionSeason")),
            tier: division_tier(params.get("competitionTier")),
            phase: division_phase(params.get("competitionPhase")),
        });
        params.insert("competition".to_string(), name);
    }
    let unnamed = params.get("competition").is_none_or(String::is_empty);
    if body_key == Some(SEASON_PREVIEW_BODY) && unnamed {
        let league = resolve(
            Some("be.news.seasonPreview.leagueFallback"),
            "The league",
            &Params::new(),
        );
        params.insert("competition".to_string(), league);
    }
}

/// The league last season's awards were won in, once [`apply_article`] has named it. The player reads
/// it at the head of the ceremony, and no sentence of the article says it. An article from before the
/// league was saved has none.
pub(super) fn of_season_awards<'a>(body_key: Option<&str>, params: &'a Params) -> Option<&'a str> {
    body_key.filter(|key| key.starts_with(SEASON_AWARDS_BODY))?;
    params
        .get("competition")
        .map(String::as_str)
        .filter(|league| !league.is_empty())
}

/// `getFixtureDisplayLabel` in `src/lib/fixtures.ts` for the kinds that are no competition's, and
/// the competition's own name for the rest.
pub(super) fn of_fixture(game: &Game, competition: &League, fixture: &Fixture) -> String {
    let label = match fixture.competition {
        FixtureCompetition::Friendly => "season.friendly",
        FixtureCompetition::PreseasonTournament => "season.preseasonTournament",
        FixtureCompetition::League
        | FixtureCompetition::Cup
        | FixtureCompetition::ContinentalClub
        | FixtureCompetition::InternationalClub
        | FixtureCompetition::InternationalNation
        | FixtureCompetition::FriendlyCup => return of(competition, game),
    };
    resolve(Some(label), label, &Params::new())
}

/// A competition's name as the screens show it (`competitionDisplayName`), in English: the stored
/// name of a generated one is a template, and two countries' second divisions would read alike.
fn of(competition: &League, game: &Game) -> String {
    let name_key = competition.name_key.as_deref().unwrap_or_default();
    display_name(&NamedCompetition {
        stored: &competition.name,
        translations: &game.extra_translations,
        name_key,
        country_id: competition.country_id.as_deref(),
        season: Some(competition.season.to_string()),
        tier: division_tier_of(competition).map(i64::from),
        phase: division_phase_of(competition),
    })
}

/// The English text the career's packages give `key`. The screens read it only for a key the game
/// has no text for (`src/lib/extraTranslations.ts`), and so does [`display_name`]. A regional
/// English (`en-us`) is English there, and here; plain `en` is read first.
fn package_text<'a>(translations: &'a ExtraTranslations, key: &str) -> Option<&'a str> {
    let mut bundles: Vec<_> = translations
        .iter()
        .filter(|(locale, _)| locale.split(['-', '_']).next() == Some("en"))
        .collect();
    bundles.sort_by(|a, b| a.0.cmp(b.0));
    bundles.into_iter().find_map(|(_, bundle)| {
        key.split('.')
            .try_fold(bundle, |texts, part| texts.get(part))?
            .as_str()
    })
}

/// `competitionDisplayName` for a name key, in English: the key's text with the season, the
/// country's name and the tier filled in, and the phase of a split-season division after it. A
/// stored name stands when there is no key, when a `...tierDivision` key has no tier to name, or
/// when neither the locale file nor a package has text for the key.
fn display_name(competition: &NamedCompetition) -> String {
    let NamedCompetition {
        stored,
        translations,
        name_key,
        country_id,
        season,
        tier,
        phase,
    } = competition;
    if name_key.is_empty() {
        return stored.to_string();
    }
    if name_key.ends_with(".tierDivision") && tier.is_none() {
        return stored.to_string();
    }
    let country = match country_id.filter(|id| !id.is_empty()) {
        Some(id) => resolve(
            Some(&format!("nations.{}", id.to_lowercase())),
            id,
            &Params::new(),
        ),
        None => String::new(),
    };
    let mut params = Params::new();
    params.insert("country".to_string(), country);
    // The screen passes the year to the translation even when there is none, and a value that is
    // not there reads as nothing ("World Cup"), unlike a param the call never names.
    params.insert("year".to_string(), season.clone().unwrap_or_default());
    params.insert(
        "tier".to_string(),
        tier.map(|tier| tier.to_string()).unwrap_or_default(),
    );
    let template = english()
        .get(*name_key)
        .map(String::as_str)
        .or_else(|| package_text(translations, name_key))
        .unwrap_or(stored);
    let name = interpolate(template, &params, false).trim().to_string();
    let phase_key = match *phase {
        Some("opening") => PHASE_OPENING,
        Some("closing") => PHASE_CLOSING,
        _ => return name,
    };
    if !TIER_TEMPLATES.contains(name_key) {
        return name;
    }
    let phase_name = resolve(Some(phase_key), phase_key, &Params::new());
    format!("{name} {phase_name}").trim().to_string()
}

/// JavaScript's `Number(text)` for a param: nothing when the param is not there or is no number,
/// 0 for an empty text.
fn number_of(text: Option<&String>) -> Option<f64> {
    let number: f64 = match text?.trim() {
        "" => 0.0,
        digits => digits.parse().ok()?,
    };
    number.is_finite().then_some(number)
}

/// `Number(text)` kept when it is finite, written as `String(number)` would.
fn season_year(text: Option<&String>) -> Option<String> {
    let number = number_of(text)?;
    Some(if number.fract() == 0.0 && number.abs() < 1e15 {
        format!("{}", number as i64)
    } else {
        number.to_string()
    })
}

/// A tier the notice carries: a whole number above zero, else none.
fn division_tier(text: Option<&String>) -> Option<i64> {
    let number = number_of(text)?;
    (number.fract() == 0.0 && number > 0.0 && number < 1e15).then_some(number as i64)
}

/// The phase of a split-season division, when the notice names one the screen knows.
fn division_phase(text: Option<&String>) -> Option<&str> {
    text.map(String::as_str)
        .filter(|phase| ["annual", "opening", "closing"].contains(phase))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROMOTION: Option<&str> = Some("be.msg.promotion.subject");

    fn params(pairs: &[(&str, &str)]) -> Params {
        pairs
            .iter()
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .collect()
    }

    /// The division a promotion to `key` in Spain names, with the notice's `extra` params.
    fn division_named(key: &str, extra: &[(&str, &str)]) -> String {
        let mut notice = params(&[
            ("division", "Stored Name"),
            ("divisionKey", key),
            ("divisionCountry", "ES"),
            ("divisionSeason", "2029"),
        ]);
        notice.extend(params(extra));
        apply_message(PROMOTION, &mut notice, &ExtraTranslations::new());
        notice["division"].clone()
    }

    /// The competition a report names from `key`, with the report's `extra` params.
    fn competition_named(key: &str, extra: &[(&str, &str)]) -> String {
        let mut report = params(&[("competition", "Stored Cup"), ("competitionKey", key)]);
        report.extend(params(extra));
        apply_article(
            Some(REPORT_COMPETITION_BODY),
            &mut report,
            &ExtraTranslations::new(),
        );
        report["competition"].clone()
    }

    /// The English text a season preview's division resolves to, for the preview's `extra` params.
    fn preview_competition(extra: &[(&str, &str)]) -> Params {
        let mut preview = params(extra);
        apply_article(
            Some(SEASON_PREVIEW_BODY),
            &mut preview,
            &ExtraTranslations::new(),
        );
        preview
    }

    /// Given a season preview written before it named its division (no `competition` param)
    /// When it is resolved
    /// Then the division is "The league", as the screen says (`normalizeSeasonPreviewDivision`),
    ///      never the literal placeholder; an empty one reads the same.
    #[test]
    fn an_old_season_preview_names_its_division_the_league() {
        let old = preview_competition(&[("teamCount", "8")]);
        let empty = preview_competition(&[("competition", "")]);

        assert_eq!(old["competition"], "The league");
        assert_eq!(empty["competition"], "The league");
    }

    /// Given a season preview that names its division by key, country, season, tier and phase
    /// When it is resolved
    /// Then the division reads as every other screen names it, phase included (a stored name
    ///      stands when there is no key).
    #[test]
    fn a_season_preview_names_its_division_from_its_key_tier_and_phase() {
        let named = preview_competition(&[
            ("competition", "Germany Division 2"),
            ("competitionKey", "tournaments.competitions.tierDivision"),
            ("competitionCountry", "DE"),
            ("competitionSeason", "2032"),
            ("competitionTier", "2"),
            ("competitionPhase", "opening"),
        ]);
        let handmade = preview_competition(&[("competition", "Sunday League")]);

        assert_eq!(
            named["competition"],
            "Germany Division 2 Opening tournament"
        );
        assert_eq!(handmade["competition"], "Sunday League");
    }

    /// Given a generic tier name and the tier the notice carries
    /// When the division is named
    /// Then the tier is in the name
    #[test]
    fn a_tier_division_is_named_from_the_tier() {
        let key = "tournaments.competitions.tierDivision";

        assert_eq!(
            division_named(key, &[("divisionTier", "3")]),
            "Spain Division 3"
        );
    }

    /// Given a generic tier name and a notice with no tier, or one that is no whole number above zero
    /// When the division is named
    /// Then the stored name stands
    #[test]
    fn a_tier_division_without_a_usable_tier_keeps_the_stored_name() {
        let key = "tournaments.competitions.tierDivision";

        assert_eq!(division_named(key, &[]), "Stored Name");
        assert_eq!(
            division_named(key, &[("divisionTier", "2.5")]),
            "Stored Name"
        );
        assert_eq!(division_named(key, &[("divisionTier", "0")]), "Stored Name");
    }

    /// Given a split-season division in its opening or closing phase
    /// When it is named
    /// Then the phase follows the name
    #[test]
    fn a_phase_follows_a_name_with_a_tier_in_it() {
        let tier_key = "tournaments.competitions.tierDivision";
        let league_key = "tournaments.competitions.league";

        assert_eq!(
            division_named(
                tier_key,
                &[("divisionTier", "3"), ("divisionPhase", "opening")]
            ),
            "Spain Division 3 Opening tournament"
        );
        assert_eq!(
            division_named(league_key, &[("divisionPhase", "closing")]),
            "Spain League Closing tournament"
        );
    }

    /// Given an annual division, an unknown phase, and a phase on a name that has no tier in it
    /// When each is named
    /// Then none of them gets a phase
    #[test]
    fn a_phase_that_does_not_apply_is_left_out() {
        let second = "tournaments.competitions.secondDivision";
        let cup = "tournaments.competitions.nationalCup";

        assert_eq!(
            division_named(second, &[("divisionPhase", "annual")]),
            "Spain Second Division"
        );
        assert_eq!(
            division_named(second, &[("divisionPhase", "weekly")]),
            "Spain Second Division"
        );
        assert_eq!(
            division_named(cup, &[("divisionPhase", "opening")]),
            "Spain Cup"
        );
    }

    /// Given a country the locale file has no name for
    /// When the division is named
    /// Then the country is its code
    #[test]
    fn a_country_with_no_name_of_its_own_is_its_code() {
        let mut notice = params(&[
            ("division", "Xland League"),
            ("divisionKey", "tournaments.competitions.league"),
            ("divisionCountry", "XL"),
        ]);

        apply_message(PROMOTION, &mut notice, &ExtraTranslations::new());

        assert_eq!(notice["division"], "XL League");
    }

    /// Given a notice that is no promotion or relegation, and one with no name key
    /// When a division is named
    /// Then the params are left as they were
    #[test]
    fn a_notice_that_names_no_division_is_left_alone() {
        // A real key and country, so that naming it would change the stored name.
        let mut other = params(&[
            ("division", "Stored Name"),
            ("divisionKey", "tournaments.competitions.secondDivision"),
            ("divisionCountry", "ES"),
        ]);
        apply_message(
            Some("be.msg.intlCallup.subject"),
            &mut other,
            &ExtraTranslations::new(),
        );
        let mut keyless = params(&[("division", "Stored Name")]);
        apply_message(PROMOTION, &mut keyless, &ExtraTranslations::new());

        assert_eq!(other["division"], "Stored Name");
        assert_eq!(keyless["division"], "Stored Name");
    }

    /// Given a competition report with a key, a country and a season
    /// When the competition is named
    /// Then it is the key's name, not the stored one
    #[test]
    fn a_report_names_its_competition_from_the_key() {
        let name = competition_named(
            "tournaments.competitions.nationalCup",
            &[("competitionCountry", "DE"), ("competitionSeason", "2026")],
        );

        assert_eq!(name, "Germany Cup");
    }

    /// Given an article that is no competition report, or has no body key, carrying the same
    ///       competition params, with a key and a country that WOULD name it
    /// When the competition is named
    /// Then the stored name is left alone: only a competition report is read
    #[test]
    fn an_article_that_is_no_competition_report_is_left_alone() {
        let carrying = || {
            params(&[
                ("competition", "Stored Cup"),
                ("competitionKey", "tournaments.competitions.nationalCup"),
                ("competitionCountry", "DE"),
                ("competitionSeason", "2026"),
            ])
        };
        let mut roundup = carrying();
        apply_article(
            Some("be.news.roundup.body"),
            &mut roundup,
            &ExtraTranslations::new(),
        );
        let mut keyless = carrying();
        apply_article(None, &mut keyless, &ExtraTranslations::new());

        assert_eq!(roundup["competition"], "Stored Cup");
        assert_eq!(keyless["competition"], "Stored Cup");
    }

    /// Given a competition report with no name key
    /// When the competition is named
    /// Then the stored name stands
    #[test]
    fn a_report_without_a_key_keeps_the_stored_name() {
        let mut report = params(&[("competition", "The Shield")]);

        apply_article(
            Some(REPORT_COMPETITION_BODY),
            &mut report,
            &ExtraTranslations::new(),
        );

        assert_eq!(report["competition"], "The Shield");
    }

    /// Given a name that reads the year, with a season, a blank one and none
    /// When it is named
    /// Then the year is the season, 0 for a blank one (as `Number("")`), and nothing for none
    #[test]
    fn a_name_that_reads_the_year_takes_it_from_the_season() {
        let key = "tournaments.competitions.worldCup";

        assert_eq!(
            competition_named(key, &[("competitionSeason", "2026")]),
            "2026 World Cup"
        );
        assert_eq!(
            competition_named(key, &[("competitionSeason", "")]),
            "0 World Cup"
        );
        assert_eq!(competition_named(key, &[]), "World Cup");
    }
}
