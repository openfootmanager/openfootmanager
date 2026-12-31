//! Authoring format for user-defined competitions.
//!
//! A `CompetitionDefinitionFile` describes leagues, cups, and tournaments that
//! the game resolves into runnable competitions. Definitions can ship inside a
//! world package or be imported as standalone files at new-game time. They are
//! validated strictly: an invalid file is rejected with a structured list of
//! errors so modders get precise, localizable feedback.

use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::{DateTime, Datelike, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use domain::league::{
    CompetitionFormat, CompetitionScope, CompetitionType, FixtureCompetition, League, StandingEntry,
};
use domain::team::Team;

use crate::world::ladder::{LadderTable, parallel_groups, same_division};

mod pending_feeders;
mod shared_clubs;

// Qualification berths live in `domain` so the runtime `League` can carry them;
// re-export here so authored definitions and `ofm_core::generator` consumers
// keep referring to them through this module.
pub use domain::league::{Berth, BerthRule};

/// A bundle of competition definitions, as authored in a JSON file.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct CompetitionDefinitionFile {
    #[serde(default = "default_format_version")]
    pub format_version: u32,
    #[serde(default)]
    pub competitions: Vec<CompetitionDefinition>,
}

fn default_format_version() -> u32 {
    1
}

/// The highest schema version this build understands.
pub const SUPPORTED_DEFINITION_FORMAT_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct CompetitionDefinition {
    pub id: String,
    pub name: String,
    pub r#type: CompetitionType,
    pub scope: CompetitionScope,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub region_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub country_id: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub required_region_ids: Vec<String>,
    #[serde(default)]
    pub priority: u32,
    pub format: FormatDef,
    pub participants: ParticipantSpec,
    /// Qualification berths this competition awards into other competitions,
    /// evaluated from the season's real results at rollover (Phase C).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub berths: Vec<Berth>,
    /// Calendar month the season starts (1–12). Defaults to 8 (August).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub season_start_month: Option<u8>,
    /// Day of month the season starts (1–31). Defaults to 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub season_start_day: Option<u8>,
    /// Optional i18n key for the competition name. When set, the frontend
    /// translates via `t(nameKey, { year })` instead of displaying `name` raw.
    /// Package authors can set this to a built-in key or to a custom key whose
    /// translation is provided in the package's `translations.{locale}.json` file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name_key: Option<String>,
    /// Optional path to a logo/badge image, relative to the package root.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logo: Option<String>,
    /// Explicit phase identity and optional authored closing window.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calendar: Option<domain::competition_calendar::SeasonCalendar>,
}

impl CompetitionDefinition {
    /// Whether it builds a rung of a domestic pyramid.
    pub(super) fn is_ladder_table(&self) -> bool {
        crate::world::ladder::is_ladder_shape(&self.r#type, &self.scope, &self.format.kind)
    }
}

impl<'a> From<&'a CompetitionDefinition> for LadderTable<'a> {
    fn from(competition: &'a CompetitionDefinition) -> Self {
        Self {
            id: &competition.id,
            priority: competition.priority,
            berths: &competition.berths,
            country_id: competition.country_id.as_deref(),
            clubs: competition
                .participants
                .explicit
                .as_deref()
                .unwrap_or_default(),
        }
    }
}

/// Format-specific configuration. `kind` selects the shape; the other fields
/// apply only to the relevant kinds and otherwise fall back to sensible
/// defaults.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct FormatDef {
    pub kind: CompetitionFormat,
    /// Round-robin legs (LeagueTable / GroupAndKnockout groups). Default 2.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub legs: Option<u8>,
    /// Clubs per group (GroupAndKnockout). Default 4.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_size: Option<u32>,
    /// Clubs advancing per group (GroupAndKnockout). Default 2.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub qualifiers_per_group: Option<u32>,
    /// Best next-placed finishers that also advance (GroupAndKnockout).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub best_third_qualifiers: Option<u32>,
}

impl FormatDef {
    /// Ordinary-table leg resolution, also used by its retained metadata.
    pub(crate) fn league_table_legs(&self) -> u8 {
        self.legs.unwrap_or(2)
    }

    /// The effective authored shape, shared by validation and construction.
    fn group_stage_config(&self) -> crate::group_stage::GroupStageConfig {
        let defaults = crate::group_stage::GroupStageConfig::default();
        crate::group_stage::GroupStageConfig {
            group_size: self.group_size.unwrap_or(defaults.group_size),
            legs: self.legs.unwrap_or(defaults.legs),
            qualifiers_per_group: self
                .qualifiers_per_group
                .unwrap_or(defaults.qualifiers_per_group),
            best_third_qualifiers: self
                .best_third_qualifiers
                .unwrap_or(defaults.best_third_qualifiers),
            ..defaults
        }
    }
}

/// How a competition's participants are chosen. Exactly one variant must be
/// supplied.
#[derive(Debug, Clone, Serialize, Deserialize, Default, TS)]
#[serde(rename_all = "camelCase")]
pub struct ParticipantSpec {
    /// Explicit team ids.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub explicit: Option<Vec<String>>,
    /// A rule that resolves to team ids against the world.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selector: Option<SelectorSpec>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SelectorSpec {
    pub kind: SelectorKind,
    /// Country code (for country-scoped selectors).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub country: Option<String>,
    /// Region id (for region-scoped selectors).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub region: Option<String>,
    /// Maximum teams to take (for ranked / capped selectors).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<u32>,
    /// Other competition ids whose participants are excluded (e.g. a second
    /// division excludes the clubs already placed in the first).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exclude_competitions: Vec<String>,
    /// Competition id this selector draws champions/qualifiers from
    /// (`championsOf`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_competition: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum SelectorKind {
    /// Strongest `count` clubs of a country by reputation.
    TopByReputation,
    /// Every club of a country.
    AllInCountry,
    /// Every club of a region.
    AllInRegion,
    /// Top `count` finishers of another competition (continental qualification).
    ChampionsOf,
}

impl SelectorSpec {
    // championsOf ranks its source directly, without filtering out other tables.
    fn effective_exclusions(&self) -> &[String] {
        match self.kind {
            SelectorKind::ChampionsOf => &[],
            SelectorKind::TopByReputation
            | SelectorKind::AllInCountry
            | SelectorKind::AllInRegion => &self.exclude_competitions,
        }
    }

    fn participant_limit(&self) -> usize {
        match self.kind {
            SelectorKind::TopByReputation | SelectorKind::ChampionsOf => {
                self.count.map_or(usize::MAX, |count| count as usize)
            }
            SelectorKind::AllInCountry | SelectorKind::AllInRegion => usize::MAX,
        }
    }
}

/// A single validation problem. `code` is an i18n key; `params` fills its
/// placeholders. `competition_id` locates the offending entry (empty for
/// file-level problems).
///
/// `competition_index` is the *occurrence* that raised it, and is what callers
/// should locate by. An id cannot do that job: two competitions may declare the
/// same one, and every competition missing an id shares the blank — so keyed by
/// id, an error has to guess which declaration it meant. The index never has to
/// guess. It is `None` only for problems that belong to the file rather than to
/// one entry, such as an unsupported format version or a selector cycle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DefinitionError {
    pub code: String,
    pub competition_id: String,
    pub competition_index: Option<usize>,
    pub params: Vec<(String, String)>,
}

impl DefinitionError {
    fn new(code: &str, competition_id: &str) -> Self {
        Self {
            code: code.to_string(),
            competition_id: competition_id.to_string(),
            competition_index: None,
            params: Vec::new(),
        }
    }

    fn with(mut self, key: &str, value: impl Into<String>) -> Self {
        self.params.push((key.to_string(), value.into()));
        self
    }
}

/// A club as competition selectors see it: who it is, which football nation it plays under, and the
/// reputation it is ranked by.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct FieldClub {
    pub(super) id: String,
    /// The football nation: [`team_country`] of the built club, and for an authored one the same
    /// decision taken on its declared country (see `competition_field_of_package`).
    pub(super) nation: String,
    pub(super) reputation: u32,
    /// A club the package gave no id: it is an entrant and has a nation, but no id an author could
    /// write in a participant list names it, so it is not among the ids a definition may reference.
    pub(super) anonymous: bool,
}

/// Everything competition selectors read from a world, and nothing else: its clubs and its region
/// catalog. Validation and construction both resolve participants from this one projection, so the
/// verdict on a package can be reached without generating its squads, and cannot differ from the
/// construction's, because there is one resolver and one input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompetitionField {
    pub(super) clubs: Vec<FieldClub>,
    pub(super) regions: Vec<super::WorldRegionDefinition>,
}

impl CompetitionField {
    pub(super) fn new(clubs: Vec<FieldClub>, regions: Vec<super::WorldRegionDefinition>) -> Self {
        Self { clubs, regions }
    }

    /// The field of a built world: its clubs as they are, and its region catalog.
    pub fn of_world(world: &super::WorldData) -> Self {
        Self::new(
            world
                .teams
                .iter()
                .map(|team| FieldClub {
                    id: team.id.clone(),
                    nation: team_country(team).to_string(),
                    reputation: team.reputation,
                    anonymous: world.anonymous_club_ids.contains(&team.id),
                })
                .collect(),
            world.regions.clone(),
        )
    }
}

/// The world facts a definition is validated against.
pub struct WorldValidationContext<'a> {
    pub team_ids: HashSet<&'a str>,
    pub country_codes: HashSet<&'a str>,
    pub region_ids: HashSet<&'a str>,
}

impl<'a> WorldValidationContext<'a> {
    pub fn from_world(world: &'a super::WorldData) -> Self {
        Self::from_parts(
            world
                .teams
                .iter()
                .map(|team| (Some(team.id.as_str()), team_country(team))),
            &world.regions,
        )
    }

    pub(super) fn from_field(field: &'a CompetitionField) -> Self {
        Self::from_parts(
            field.clubs.iter().map(|club| {
                (
                    (!club.anonymous).then_some(club.id.as_str()),
                    club.nation.as_str(),
                )
            }),
            &field.regions,
        )
    }

    /// `clubs` as (the id a definition may reference, if any, and the football nation).
    fn from_parts(
        clubs: impl Iterator<Item = (Option<&'a str>, &'a str)>,
        regions: &'a [super::WorldRegionDefinition],
    ) -> Self {
        let mut team_ids = HashSet::new();
        let mut country_codes: HashSet<&'a str> = HashSet::new();
        for (id, nation) in clubs {
            team_ids.extend(id);
            country_codes.insert(nation);
        }
        country_codes.extend(
            regions
                .iter()
                .flat_map(|region| region.country_codes.iter().map(String::as_str)),
        );
        // Include builtin nations so competition selectors that reference them
        // pass validation here, matching what competition_findings
        // uses at build/install time. `all_nations()`, not the World Cup pool:
        // being a World Cup entrant has nothing to do with being able to host a
        // league, and entity validation already accepts all 211 (#458).
        for nation in crate::nations::all_nations() {
            country_codes.insert(nation.code);
        }
        let mut region_ids: HashSet<&'a str> =
            regions.iter().map(|region| region.id.as_str()).collect();
        // Same source as the country loop above. Today this adds nothing —
        // every `ADDITIONAL_NATIONS` region already appears in the World Cup
        // pool — but keeping the two loops on one catalog means a nation added
        // with a new region cannot leave region validation behind.
        for nation in crate::nations::all_nations() {
            region_ids.insert(nation.region_id);
        }
        Self {
            team_ids,
            country_codes,
            region_ids,
        }
    }
}

/// Validate a definition file against the world. Returns every problem found
/// (not just the first), so the UI can present a complete list.
pub fn validate_definitions(
    file: &CompetitionDefinitionFile,
    ctx: &WorldValidationContext,
) -> Vec<DefinitionError> {
    let mut errors = validate_entries(file, ctx);
    detect_duplicate_tier_priorities(file, &receiving_tables(file, None), false, &mut errors);
    errors
}

fn validate_entries(
    file: &CompetitionDefinitionFile,
    ctx: &WorldValidationContext,
) -> Vec<DefinitionError> {
    let mut errors = Vec::new();

    if file.format_version > SUPPORTED_DEFINITION_FORMAT_VERSION {
        errors.push(
            DefinitionError::new("be.error.competitionDef.unsupportedVersion", "")
                .with("version", file.format_version.to_string())
                .with("supported", SUPPORTED_DEFINITION_FORMAT_VERSION.to_string()),
        );
    }

    let known_ids: HashSet<&str> = file.competitions.iter().map(|c| c.id.as_str()).collect();
    let mut seen_ids: HashSet<&str> = HashSet::new();

    for (index, competition) in file.competitions.iter().enumerate() {
        // Stamp the occurrence onto whatever this iteration raises, rather than
        // threading an index through all six validators and every constructor
        // in them. The errors a competition produces are exactly the ones
        // appended while it is being checked.
        let raised_before = errors.len();
        let id = competition.id.as_str();
        if id.is_empty() {
            errors.push(DefinitionError::new("be.error.competitionDef.emptyId", ""));
        } else if !seen_ids.insert(id) {
            errors.push(
                DefinitionError::new("be.error.competitionDef.duplicateId", id).with("id", id),
            );
        }
        if competition.name.trim().is_empty() {
            errors.push(DefinitionError::new(
                "be.error.competitionDef.emptyName",
                id,
            ));
        }

        validate_region_and_country(competition, ctx, &mut errors);
        validate_format(competition, &mut errors);
        if crate::calendar_identity::invalid_definition_calendar(competition) {
            errors.push(DefinitionError::new(
                "be.error.competitionDef.invalidCalendar",
                &competition.id,
            ));
        }
        validate_participants(competition, ctx, &known_ids, &mut errors);
        validate_berths(competition, &known_ids, &mut errors);

        for error in &mut errors[raised_before..] {
            error.competition_index = Some(index);
        }
    }

    detect_selector_cycles(file, &mut errors);
    errors
}

/// Before a patch meets its base, explicit club ids already identify halves.
/// Selector membership needs the full field and must wait for resolution.
fn receiving_tables<'a>(
    file: &'a CompetitionDefinitionFile,
    resolved: Option<&'a HashMap<String, Vec<String>>>,
) -> BTreeMap<&'a str, &'a str> {
    crate::world::ladder::receiving_divisions(
        file.competitions
            .iter()
            .filter(|table| table.is_ladder_table())
            .filter_map(|table| {
                let clubs = match resolved {
                    Some(fields) => fields.get(&table.id)?,
                    None => table.participants.explicit.as_ref()?,
                };
                (clubs.len() >= 2).then_some((
                    table.id.as_str(),
                    table.country_id.as_deref(),
                    clubs.as_slice(),
                ))
            }),
    )
}

/// Ordinary domestic tiers need a ladder order. Targets and parallel
/// feeders exchange clubs through declared places instead.
fn detect_duplicate_tier_priorities(
    file: &CompetitionDefinitionFile,
    divisions: &BTreeMap<&str, &str>,
    is_patch: bool,
    errors: &mut Vec<DefinitionError>,
) {
    // Existing packages may give a position berth's target the source's
    // priority, even within one division. Keep that authoring exception.
    // Only external routes can make the sources parallel groups below.
    let is_tier = CompetitionDefinition::is_ladder_table;
    let berth_targets: HashSet<_> = file
        .competitions
        .iter()
        .flat_map(|source| &source.berths)
        .filter(|berth| matches!(berth.rule, BerthRule::PositionRange { .. }))
        .map(|berth| berth.target.as_str())
        .collect();
    // Only a berth into a tier makes siblings, because only those leave the
    // runtime ladder. Counting a continental cup here would excuse the very
    // shape `create_game` ships — every first division berths into the same cup
    // — so two equal-ranked divisions would be waved through as "siblings" and
    // then silently refused promotion at runtime.
    let tiers: Vec<LadderTable<'_>> = file
        .competitions
        .iter()
        .filter(|competition| is_tier(competition))
        .map(LadderTable::from)
        .collect();
    let mut sibling_feeders: HashSet<&str> = parallel_groups(&tiers, divisions)
        .into_iter()
        .flatten()
        .map(|table| table.id)
        .collect();

    if is_patch {
        sibling_feeders.extend(pending_feeders::awaiting_base(
            file,
            &tiers,
            divisions,
            errors.is_empty(),
        ));
    }

    let mut by_country: BTreeMap<(&str, u32), Vec<(usize, &CompetitionDefinition)>> =
        BTreeMap::new();
    for (index, competition) in file.competitions.iter().enumerate() {
        if !is_tier(competition)
            || berth_targets.contains(competition.id.as_str())
            || sibling_feeders.contains(competition.id.as_str())
        {
            continue;
        }
        let Some(country) = competition.country_id.as_deref() else {
            continue;
        };
        by_country
            .entry((country, competition.priority))
            .or_default()
            .push((index, competition));
    }

    for ((country, priority), tiers) in by_country {
        if tiers.len() < 2 {
            continue;
        }
        // Blame every member: any one of them could be the one to renumber.
        for (index, competition) in tiers {
            let mut error = DefinitionError::new(
                "be.error.competitionDef.duplicateTierPriority",
                &competition.id,
            )
            .with("country", country.to_string())
            .with("priority", priority.to_string());
            error.competition_index = Some(index);
            errors.push(error);
        }
    }
}

fn validate_berths(
    competition: &CompetitionDefinition,
    known_ids: &HashSet<&str>,
    errors: &mut Vec<DefinitionError>,
) {
    let is_league = competition.format.kind == CompetitionFormat::LeagueTable;
    let is_knockout = matches!(
        competition.format.kind,
        CompetitionFormat::Knockout | CompetitionFormat::GroupAndKnockout
    );

    for berth in &competition.berths {
        check_berth_target(competition, &berth.target, known_ids, errors);
        if let Some(fallback) = &berth.fallback_to {
            check_berth_target(competition, fallback, known_ids, errors);
        }

        match &berth.rule {
            BerthRule::PositionRange { from, to } => {
                validate_range(competition, *from, *to, errors);
                require_league(competition, is_league, errors);
            }
            BerthRule::PlayoffWinner { from, to } => {
                validate_range(competition, *from, *to, errors);
                require_league(competition, is_league, errors);
                if to.saturating_sub(*from) + 1 < 2 {
                    errors.push(DefinitionError::new(
                        "be.error.competitionDef.berthPlayoffTooSmall",
                        &competition.id,
                    ));
                }
            }
            BerthRule::CupWinner => {
                if !is_knockout {
                    errors.push(DefinitionError::new(
                        "be.error.competitionDef.berthRequiresCup",
                        &competition.id,
                    ));
                }
            }
        }
    }
}

pub(super) const UNKNOWN_BERTH_TARGET: &str = "be.error.competitionDef.berthUnknownTarget";

fn check_berth_target(
    competition: &CompetitionDefinition,
    target: &str,
    known_ids: &HashSet<&str>,
    errors: &mut Vec<DefinitionError>,
) {
    if !known_ids.contains(target) {
        errors.push(
            DefinitionError::new(UNKNOWN_BERTH_TARGET, &competition.id)
                .with("target", target.to_string()),
        );
        return;
    }
    // A berth sends clubs somewhere else. Pointed at itself it validates
    // cleanly, marks the competition as berth-fed, and quietly takes it off
    // its own country's promotion ladder — a typo that costs a whole pyramid.
    if target == competition.id {
        errors.push(
            DefinitionError::new("be.error.competitionDef.berthSelfTarget", &competition.id)
                .with("target", target.to_string()),
        );
    }
}

fn validate_range(
    competition: &CompetitionDefinition,
    from: u32,
    to: u32,
    errors: &mut Vec<DefinitionError>,
) {
    if from < 1 || to < from {
        errors.push(
            DefinitionError::new("be.error.competitionDef.berthInvalidRange", &competition.id)
                .with("from", from.to_string())
                .with("to", to.to_string()),
        );
    }
}

fn require_league(
    competition: &CompetitionDefinition,
    is_league: bool,
    errors: &mut Vec<DefinitionError>,
) {
    if !is_league {
        errors.push(DefinitionError::new(
            "be.error.competitionDef.berthRequiresLeague",
            &competition.id,
        ));
    }
}

fn validate_region_and_country(
    competition: &CompetitionDefinition,
    ctx: &WorldValidationContext,
    errors: &mut Vec<DefinitionError>,
) {
    if let Some(region) = &competition.region_id
        && !ctx.region_ids.contains(region.as_str())
    {
        errors.push(
            DefinitionError::new("be.error.competitionDef.unknownRegion", &competition.id)
                .with("region", region.clone()),
        );
    }
    if let Some(country) = &competition.country_id
        && !ctx.country_codes.contains(country.as_str())
    {
        errors.push(
            DefinitionError::new("be.error.competitionDef.unknownCountry", &competition.id)
                .with("country", country.clone()),
        );
    }
    for region in &competition.required_region_ids {
        if !ctx.region_ids.contains(region.as_str()) {
            errors.push(
                DefinitionError::new("be.error.competitionDef.unknownRegion", &competition.id)
                    .with("region", region.clone()),
            );
        }
    }
}

fn validate_format(competition: &CompetitionDefinition, errors: &mut Vec<DefinitionError>) {
    let format = &competition.format;
    if format.kind != CompetitionFormat::GroupAndKnockout
        && (format.group_size.is_some()
            || format.qualifiers_per_group.is_some()
            || format.best_third_qualifiers.is_some())
    {
        errors.push(DefinitionError::new(
            "be.error.competitionDef.groupConfigOnNonGroupFormat",
            &competition.id,
        ));
    }
    if let Some(month) = competition.season_start_month
        && !(1..=12).contains(&month)
    {
        errors.push(
            DefinitionError::new(
                "be.error.competitionDef.invalidSeasonMonth",
                &competition.id,
            )
            .with("month", month.to_string()),
        );
    }
    if let Some(day) = competition.season_start_day
        && !(1..=31).contains(&day)
    {
        errors.push(
            DefinitionError::new("be.error.competitionDef.invalidSeasonDay", &competition.id)
                .with("day", day.to_string()),
        );
    }
    // Cross-check month + day using a leap year as probe so Feb 29 is accepted
    // (it clamps to Feb 28 at runtime). This rejects truly impossible dates
    // such as Apr 31 or Feb 30 that pass the independent range checks above.
    if let (Some(month), Some(day)) = (competition.season_start_month, competition.season_start_day)
        && (1..=12).contains(&month)
        && (1..=31).contains(&day)
        && NaiveDate::from_ymd_opt(2000, month as u32, day as u32).is_none()
    {
        errors.push(
            DefinitionError::new("be.error.competitionDef.invalidSeasonDay", &competition.id)
                .with("day", day.to_string()),
        );
    }
    if let Some(group_size) = format.group_size
        && group_size < domain::league::MIN_GROUP_SIZE
    {
        errors.push(
            DefinitionError::new("be.error.competitionDef.groupSizeTooSmall", &competition.id)
                .with("groupSize", group_size.to_string()),
        );
    }
    validate_group_qualification(
        competition,
        competition.participants.explicit.as_ref().map(Vec::len),
        errors,
    );
    if let Some(legs) = format.legs
        && legs == 0
    {
        errors.push(DefinitionError::new(
            "be.error.competitionDef.zeroLegs",
            &competition.id,
        ));
    }
}

/// Qualification must be attainable in every balanced group. Extra qualifiers
/// are next-placed finishers, so shorter groups may have none to supply.
fn validate_group_qualification(
    competition: &CompetitionDefinition,
    entrants: Option<usize>,
    errors: &mut Vec<DefinitionError>,
) {
    if competition.format.kind != CompetitionFormat::GroupAndKnockout {
        return;
    }
    let config = competition.format.group_stage_config();
    let size = config.group_size as usize;
    if size < domain::league::MIN_GROUP_SIZE as usize {
        return; // Reported by validate_format; avoid division by zero.
    }
    let qualifiers = config.qualifiers_per_group as usize;
    let extra = config.best_third_qualifiers as usize;
    let incompatible = qualifiers == 0
        || qualifiers > size
        || entrants.is_some_and(|entrants| {
            let groups = crate::group_stage::group_count(entrants, size);
            let smallest = entrants / groups;
            let available_extra = if smallest > qualifiers {
                groups
            } else if smallest == qualifiers {
                entrants % groups
            } else {
                0
            };
            smallest < domain::league::MIN_GROUP_SIZE as usize
                || qualifiers > smallest
                || extra > available_extra
                || groups * qualifiers + extra < 2
        });
    if incompatible {
        errors.push(DefinitionError::new(
            "be.error.competitionDef.invalidGroupQualification",
            &competition.id,
        ));
    }
}

/// How the `topByReputation` and `championsOf` selectors rank clubs.
///
/// A package's clubs have a reputation *range*, and a world built from it samples one value per
/// club. Ranking by the sampled value would let the same package resolve to different fields from
/// one career to the next, and differently from the editor's check, so a package ranks by the
/// authored value, the middle of the range (see [`authored_reputations`]). Every other world ranks
/// by the reputation its clubs already have.
#[derive(Clone, Copy)]
pub enum ReputationBasis<'a> {
    /// The club's own `reputation`.
    Stored,
    /// The authored reputation of each club by id; a club that is not in the map ranks by its own.
    Authored(&'a HashMap<String, u32>),
}

impl ReputationBasis<'_> {
    fn of(&self, club: &FieldClub) -> u32 {
        match self {
            Self::Stored => club.reputation,
            Self::Authored(authored) => authored.get(&club.id).copied().unwrap_or(club.reputation),
        }
    }
}

/// Validate against the actual selector results, using the same resolver as
/// construction. A selector's requested count is only an upper bound.
pub fn validate_definitions_for_world(
    file: &CompetitionDefinitionFile,
    world: &super::WorldData,
) -> Vec<DefinitionError> {
    validate_definitions_for_world_ranked(file, world, ReputationBasis::Stored)
}

/// [`validate_definitions_for_world`], ranking clubs by `basis`.
pub fn validate_definitions_for_world_ranked(
    file: &CompetitionDefinitionFile,
    world: &super::WorldData,
    basis: ReputationBasis<'_>,
) -> Vec<DefinitionError> {
    validate_definitions_for_field(file, &CompetitionField::of_world(world), basis)
}

/// [`validate_definitions_for_world_ranked`] on the projection, so a package can be validated without
/// building the world its clubs would make.
pub fn validate_definitions_for_field(
    file: &CompetitionDefinitionFile,
    field: &CompetitionField,
    basis: ReputationBasis<'_>,
) -> Vec<DefinitionError> {
    definition_findings(file, field, basis, false).0
}

/// Blocking errors and conditional warnings use the same resolved fields.
pub(super) fn definition_findings(
    file: &CompetitionDefinitionFile,
    field: &CompetitionField,
    basis: ReputationBasis<'_>,
    is_patch: bool,
) -> (Vec<DefinitionError>, Vec<DefinitionError>) {
    let mut errors = validate_entries(file, &WorldValidationContext::from_field(field));
    let mut warnings = Vec::new();
    let participants = errors
        .is_empty()
        .then(|| resolve_definition_participants(file, field, basis));
    let divisions = receiving_tables(file, participants.as_ref());
    detect_duplicate_tier_priorities(file, &divisions, is_patch, &mut errors);
    let Some(participants) = participants.as_ref() else {
        return (errors, warnings);
    };
    validate_feeder_rosters(file, participants, &divisions, &mut errors, &mut warnings);
    for (index, competition) in file.competitions.iter().enumerate() {
        if competition.participants.selector.is_none() {
            continue; // Explicit lists were checked by validate_format.
        }
        let entrants = participants[&competition.id].len();
        if entrants < 2 {
            continue; // Construction skips these selectors instead of creating a cup.
        }
        let raised_before = errors.len();
        validate_group_qualification(competition, Some(entrants), &mut errors);
        for error in &mut errors[raised_before..] {
            error.competition_index = Some(index);
        }
    }
    (errors, warnings)
}

struct FeederRoute<'a> {
    index: usize,
    target: &'a str,
    has_reachable_place: bool,
}

type FeedersByDivision<'a> = BTreeMap<&'a str, BTreeMap<&'a str, FeederRoute<'a>>>;

/// Match the domestic exchange: any table can award a place, but only a domestic
/// league table can receive it. Construction skips fields with fewer than two clubs.
fn validate_feeder_rosters(
    file: &CompetitionDefinitionFile,
    participants: &HashMap<String, Vec<String>>,
    divisions: &BTreeMap<&str, &str>,
    errors: &mut Vec<DefinitionError>,
    warnings: &mut Vec<DefinitionError>,
) {
    let built = file
        .competitions
        .iter()
        .enumerate()
        .filter(|(_, definition)| {
            definition.format.kind == CompetitionFormat::LeagueTable
                && participants[&definition.id].len() >= 2
        });
    let mut targets = FeedersByDivision::new();
    for (index, source) in built {
        for berth in &source.berths {
            if let BerthRule::PositionRange { from, .. } = berth.rule
                && let Some(&division) = divisions.get(berth.target.as_str())
                && !same_division(divisions, &source.id, &berth.target)
            {
                let route = targets
                    .entry(division)
                    .or_default()
                    .entry(source.id.as_str())
                    .or_insert(FeederRoute {
                        index,
                        target: &berth.target,
                        has_reachable_place: false,
                    });
                route.target = route.target.min(berth.target.as_str());
                route.has_reachable_place |= from as usize <= participants[&source.id].len();
            }
        }
    }
    shared_clubs::warn_about_offers(file, participants, divisions, &targets, warnings);
    for (division, feeders) in targets {
        let fields = feeders
            .iter()
            .map(|(&id, route)| (route.index, participants[id].as_slice()));
        if let Some((first, second, club)) = crate::world::ladder::partial_feeder_overlap(fields) {
            let other = &file.competitions[second].id;
            let mut error =
                DefinitionError::new("be.error.competitionDef.overlappingFeeders", other)
                    .with("team", club)
                    .with("first", &file.competitions[first].id)
                    .with("second", other);
            error.competition_index = Some(second);
            errors.push(error);
        } else {
            shared_clubs::warn_about_returns(participants, division, &feeders, warnings);
        }
    }
}

/// A participant list naming a club the world does not define. `pub(super)`: a patch package
/// leaves exactly this one to its stack (`package::validate_references`).
pub(super) const UNKNOWN_TEAM: &str = "be.error.competitionDef.unknownTeam";

fn validate_participants(
    competition: &CompetitionDefinition,
    ctx: &WorldValidationContext,
    known_ids: &HashSet<&str>,
    errors: &mut Vec<DefinitionError>,
) {
    let spec = &competition.participants;
    match (&spec.explicit, &spec.selector) {
        (None, None) => errors.push(DefinitionError::new(
            "be.error.competitionDef.noParticipants",
            &competition.id,
        )),
        (Some(_), Some(_)) => errors.push(DefinitionError::new(
            "be.error.competitionDef.bothParticipantSources",
            &competition.id,
        )),
        (Some(explicit), None) => {
            validate_explicit_participants(competition, explicit, ctx, errors)
        }
        (None, Some(selector)) => {
            validate_selector(competition, selector, ctx, known_ids, errors);
        }
    }
}

fn validate_explicit_participants(
    competition: &CompetitionDefinition,
    explicit: &[String],
    ctx: &WorldValidationContext,
    errors: &mut Vec<DefinitionError>,
) {
    if explicit.len() < 2 {
        errors.push(DefinitionError::new(
            "be.error.competitionDef.tooFewParticipants",
            &competition.id,
        ));
    }
    for team_id in explicit {
        if !ctx.team_ids.contains(team_id.as_str()) {
            errors.push(
                DefinitionError::new(UNKNOWN_TEAM, &competition.id).with("team", team_id.clone()),
            );
        }
    }
    // A club listed twice would get two rows in a league table, and its
    // reputation would be judged once per row. Selectors draw from the world's
    // clubs, whose ids are unique, so only an authored list can repeat one.
    let mut seen = HashSet::new();
    let mut reported = HashSet::new();
    for team_id in explicit {
        if !seen.insert(team_id.as_str()) && reported.insert(team_id.as_str()) {
            errors.push(
                DefinitionError::new("be.error.competitionDef.duplicateTeam", &competition.id)
                    .with("team", team_id.clone()),
            );
        }
    }
}

fn validate_selector(
    competition: &CompetitionDefinition,
    selector: &SelectorSpec,
    ctx: &WorldValidationContext,
    known_ids: &HashSet<&str>,
    errors: &mut Vec<DefinitionError>,
) {
    let require_country = |errors: &mut Vec<DefinitionError>| match &selector.country {
        Some(country) if ctx.country_codes.contains(country.as_str()) => {}
        Some(country) => errors.push(
            DefinitionError::new("be.error.competitionDef.unknownCountry", &competition.id)
                .with("country", country.clone()),
        ),
        None => errors.push(DefinitionError::new(
            "be.error.competitionDef.selectorMissingCountry",
            &competition.id,
        )),
    };

    match selector.kind {
        SelectorKind::TopByReputation => {
            require_country(errors);
            if selector.count.unwrap_or(0) < 2 {
                errors.push(DefinitionError::new(
                    "be.error.competitionDef.selectorCountTooSmall",
                    &competition.id,
                ));
            }
        }
        SelectorKind::AllInCountry => require_country(errors),
        SelectorKind::AllInRegion => match &selector.region {
            Some(region) if ctx.region_ids.contains(region.as_str()) => {}
            Some(region) => errors.push(
                DefinitionError::new("be.error.competitionDef.unknownRegion", &competition.id)
                    .with("region", region.clone()),
            ),
            None => errors.push(DefinitionError::new(
                "be.error.competitionDef.selectorMissingRegion",
                &competition.id,
            )),
        },
        SelectorKind::ChampionsOf => match &selector.source_competition {
            Some(source) if known_ids.contains(source.as_str()) => {}
            Some(source) => errors.push(
                DefinitionError::new(
                    "be.error.competitionDef.unknownSourceCompetition",
                    &competition.id,
                )
                .with("source", source.clone()),
            ),
            None => errors.push(DefinitionError::new(
                "be.error.competitionDef.selectorMissingSource",
                &competition.id,
            )),
        },
    }

    for excluded in &selector.exclude_competitions {
        if !known_ids.contains(excluded.as_str()) {
            errors.push(
                DefinitionError::new(
                    "be.error.competitionDef.unknownExcludedCompetition",
                    &competition.id,
                )
                .with("excluded", excluded.clone()),
            );
        }
    }
}

/// `championsOf` selectors create dependencies between competitions; a cycle
/// would make resolution impossible.
fn detect_selector_cycles(file: &CompetitionDefinitionFile, errors: &mut Vec<DefinitionError>) {
    let mut dependencies: HashMap<&str, &str> = HashMap::new();
    for competition in &file.competitions {
        if let Some(selector) = &competition.participants.selector
            && selector.kind == SelectorKind::ChampionsOf
            && let Some(source) = &selector.source_competition
        {
            dependencies.insert(competition.id.as_str(), source.as_str());
        }
    }

    for start in dependencies.keys().copied() {
        let mut visited: HashSet<&str> = HashSet::new();
        let mut current = start;
        while let Some(&next) = dependencies.get(current) {
            if next == start {
                errors.push(
                    DefinitionError::new("be.error.competitionDef.selectorCycle", start)
                        .with("competition", start),
                );
                break;
            }
            if !visited.insert(next) {
                break;
            }
            current = next;
        }
    }
}

// ---------------------------------------------------------------------------
// Season date helpers
// ---------------------------------------------------------------------------

/// Converts (year, month, day) to midnight UTC, clamping `day` down to the
/// last valid day of the month when necessary (e.g. Feb 29 in a non-leap year
/// becomes Feb 28). Month and day are also clamped into their valid ranges so
/// this function is infallible even for DB-sourced values.
pub(crate) fn date_utc(year: i32, month: u8, day: u8) -> DateTime<Utc> {
    let m = month.clamp(1, 12);
    let d = day.clamp(1, 31);
    for candidate in (1..=d).rev() {
        if let Some(naive) = NaiveDate::from_ymd_opt(year, m as u32, candidate as u32) {
            return naive.and_hms_opt(0, 0, 0).unwrap().and_utc();
        }
    }
    // m is 1..=12 after clamp, so day 1 always exists.
    NaiveDate::from_ymd_opt(year, m as u32, 1)
        .expect("month is 1–12")
        .and_hms_opt(0, 0, 0)
        .unwrap()
        .and_utc()
}

/// At game-open: returns the competition's start date for the first season and
/// whether it is already mid-season at that point (i.e. the competition's
/// start date falls before `game_start`).
pub fn start_date_at_game_open(
    game_start: DateTime<Utc>,
    month: u8,
    day: u8,
) -> (DateTime<Utc>, bool) {
    // A late-year management anchor belongs to the following calendar season,
    // so Jan–Mar competitions use their next occurrence.
    let year = if game_start.month() >= 10 && month <= 3 {
        game_start.year() + 1
    } else {
        game_start.year()
    };
    let date = date_utc(year, month, day);
    let is_mid_season = date <= game_start;
    (date, is_mid_season)
}

/// At rollover: the next calendar occurrence of (month, day) strictly after
/// `after`. Used to compute each competition's own next-season start without a
/// single global rollover anchor.
pub fn next_season_start(after: DateTime<Utc>, month: u8, day: u8) -> DateTime<Utc> {
    let same_year = date_utc(after.year(), month, day);
    if same_year >= after {
        same_year
    } else {
        date_utc(after.year() + 1, month, day)
    }
}

// ---------------------------------------------------------------------------
// Resolution
// ---------------------------------------------------------------------------

fn fixture_competition_for(kind: &CompetitionType) -> FixtureCompetition {
    match kind {
        CompetitionType::ContinentalClub => FixtureCompetition::ContinentalClub,
        CompetitionType::InternationalClub => FixtureCompetition::InternationalClub,
        CompetitionType::InternationalNation => FixtureCompetition::InternationalNation,
        CompetitionType::FriendlyCup => FixtureCompetition::FriendlyCup,
        CompetitionType::League => FixtureCompetition::League,
        CompetitionType::Cup => FixtureCompetition::Cup,
    }
}

fn team_country(team: &Team) -> &str {
    if team.football_nation.is_empty() {
        team.country.as_str()
    } else {
        team.football_nation.as_str()
    }
}

/// Country code -> region id, taken from the world's region catalog.
fn country_to_region(field: &CompetitionField) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for region in &field.regions {
        for country in &region.country_codes {
            map.insert(country.clone(), region.id.clone());
        }
    }
    map
}

/// Rewrite a competition's id everywhere it is referenced, so a generated
/// competition can adopt its definition's stable id.
fn reassign_competition_id(competition: &mut League, new_id: &str) {
    let old = competition.id.clone();
    competition.id = new_id.to_string();
    for fixture in &mut competition.fixtures {
        fixture.competition_id = new_id.to_string();
        // Fixture ids were derived from the competition's name and teams; two authored cups
        // that share both would share every id. The definition's own id tells them apart.
        fixture.id = crate::seed::derived_id(&["authored-fixture", new_id, &fixture.id]);
    }
    for round in &mut competition.knockout_rounds {
        round.id = round.id.replace(&old, new_id);
    }
    for group in &mut competition.groups {
        group.id = group.id.replace(&old, new_id);
    }
}

/// The selector dependencies of a definition (other competitions it reads).
fn dependency_ids(def: &CompetitionDefinition) -> Vec<String> {
    let mut deps = Vec::new();
    if let Some(selector) = &def.participants.selector {
        if let Some(source) = &selector.source_competition {
            deps.push(source.clone());
        }
        deps.extend(selector.exclude_competitions.iter().cloned());
    }
    deps
}

fn resolve_participants(
    def: &CompetitionDefinition,
    field: &CompetitionField,
    basis: ReputationBasis<'_>,
    region_by_country: &HashMap<String, String>,
    resolved: &HashMap<String, Vec<String>>,
) -> Vec<String> {
    let spec = &def.participants;
    if let Some(explicit) = &spec.explicit {
        return explicit.clone();
    }
    let Some(selector) = &spec.selector else {
        return Vec::new();
    };

    let excluded: HashSet<String> = selector
        .effective_exclusions()
        .iter()
        .flat_map(|id| resolved.get(id).cloned().unwrap_or_default())
        .collect();

    match selector.kind {
        SelectorKind::TopByReputation => {
            let country = selector.country.clone().unwrap_or_default();
            let mut clubs: Vec<&FieldClub> = field
                .clubs
                .iter()
                .filter(|team| team.nation == country)
                .filter(|team| !excluded.contains(&team.id))
                .collect();
            clubs.sort_by(|a, b| basis.of(b).cmp(&basis.of(a)).then(a.id.cmp(&b.id)));
            clubs
                .into_iter()
                .take(selector.participant_limit())
                .map(|team| team.id.clone())
                .collect()
        }
        SelectorKind::AllInCountry => {
            let country = selector.country.clone().unwrap_or_default();
            field
                .clubs
                .iter()
                .filter(|team| team.nation == country)
                .filter(|team| !excluded.contains(&team.id))
                .map(|team| team.id.clone())
                .collect()
        }
        SelectorKind::AllInRegion => {
            let region = selector.region.clone().unwrap_or_default();
            field
                .clubs
                .iter()
                .filter(|team| {
                    region_by_country
                        .get(team.nation.as_str())
                        .is_some_and(|r| r == &region)
                })
                .filter(|team| !excluded.contains(&team.id))
                .map(|team| team.id.clone())
                .collect()
        }
        SelectorKind::ChampionsOf => {
            // At world creation there is no prior season, so qualification is
            // seeded by the source competition's strongest clubs. Once seasons
            // are played, continental fields are re-qualified from real domestic
            // standings at rollover (see
            // `end_of_season::continental_qualified_entrants`).
            let source = selector.source_competition.clone().unwrap_or_default();
            let mut clubs: Vec<&FieldClub> = resolved
                .get(&source)
                .map(|ids| {
                    ids.iter()
                        .filter_map(|id| field.clubs.iter().find(|team| &team.id == id))
                        .collect()
                })
                .unwrap_or_default();
            clubs.sort_by(|a, b| basis.of(b).cmp(&basis.of(a)).then(a.id.cmp(&b.id)));
            clubs
                .into_iter()
                .take(selector.participant_limit())
                .map(|team| team.id.clone())
                .collect()
        }
    }
}

fn build_competition(
    def: &CompetitionDefinition,
    team_ids: &[String],
    season: u32,
    season_start: DateTime<Utc>,
) -> Option<League> {
    if team_ids.len() < 2 {
        return None;
    }
    let fixture_competition = fixture_competition_for(&def.r#type);

    let mut competition = match def.format.kind {
        CompetitionFormat::LeagueTable => {
            let mut league = League::new(def.id.clone(), def.name.clone(), season, team_ids);
            league.fixtures = crate::schedule::build_round_robin_fixtures_with(
                &def.id,
                team_ids,
                season_start.date_naive().into(),
                fixture_competition,
                def.format.league_table_legs(),
                crate::schedule::LEAGUE_MATCHDAY_GAP_DAYS.into(),
            );
            league
        }
        CompetitionFormat::Knockout => {
            let mut cup = League::new(def.id.clone(), def.name.clone(), season, team_ids);
            cup.standings.clear();
            cup.rules.format = CompetitionFormat::Knockout;
            crate::schedule::seed_knockout_round(
                &mut cup,
                team_ids,
                season_start.into(),
                fixture_competition,
            );
            cup
        }
        CompetitionFormat::GroupAndKnockout => {
            let config = def.format.group_stage_config();
            let mut cup = crate::group_stage::generate_group_knockout_cup_with(
                &def.name,
                season,
                team_ids,
                season_start.into(),
                def.r#type.clone(),
                def.scope.clone(),
                &config,
            );
            reassign_competition_id(&mut cup, &def.id);
            cup
        }
    };

    competition.kind = def.r#type.clone();
    competition.scope = def.scope.clone();
    competition.region_id = def.region_id.clone();
    competition.country_id = def.country_id.clone();
    competition.required_region_ids = def.required_region_ids.clone();
    competition.participant_ids = team_ids.to_vec();
    competition.priority = def.priority;
    competition.berths = def.berths.clone();
    competition.season_start_month = def.season_start_month.unwrap_or(8);
    competition.season_start_day = def.season_start_day.unwrap_or(1);
    competition.name_key = def.name_key.clone();
    competition.logo = def.logo.clone();
    crate::calendar_identity::attach_definition_calendar(&mut competition, def, season_start);
    // Rebuild standings to match the resolved participants for table formats.
    if def.format.kind == CompetitionFormat::LeagueTable {
        competition.standings = team_ids
            .iter()
            .map(|id| StandingEntry::new(id.clone()))
            .collect();
    }
    Some(competition)
}

pub(super) fn resolve_definition_participants(
    file: &CompetitionDefinitionFile,
    field: &CompetitionField,
    basis: ReputationBasis<'_>,
) -> HashMap<String, Vec<String>> {
    let region_by_country = country_to_region(field);

    // Resolve participant lists in dependency order (selectors that read other
    // competitions resolve after their sources). Validation has already ruled
    // out cycles, so this terminates.
    let mut resolved: HashMap<String, Vec<String>> = HashMap::new();
    let mut pending: Vec<&CompetitionDefinition> = file.competitions.iter().collect();
    loop {
        let mut progressed = false;
        pending.retain(|def| {
            let ready = dependency_ids(def)
                .iter()
                .all(|dep| resolved.contains_key(dep));
            if ready {
                let ids = resolve_participants(def, field, basis, &region_by_country, &resolved);
                resolved.insert(def.id.clone(), ids);
                progressed = true;
                false
            } else {
                true
            }
        });
        if pending.is_empty() || !progressed {
            break;
        }
    }
    // Any unresolved (e.g. a dependency pointing outside the file) resolve
    // ignoring the missing dependency, so nothing is silently dropped.
    for def in pending {
        let ids = resolve_participants(def, field, basis, &region_by_country, &resolved);
        resolved.insert(def.id.clone(), ids);
    }

    resolved
}

/// Turn a validated definition file into runnable competitions. Selectors are
/// resolved against the world (in dependency order), and competitions whose
/// participant list comes out below two clubs are skipped. Call only after
/// [`validate_definitions_for_world`] has returned no errors.
///
/// `game_start` is the game's anchor date (July 1 of the chosen start year).
/// Each competition derives its own season-start date from its
/// `season_start_month`/`season_start_day` fields.
pub fn resolve_definitions(
    file: &CompetitionDefinitionFile,
    world: &super::WorldData,
    season: u32,
    game_start: DateTime<Utc>,
) -> Vec<League> {
    resolve_definitions_ranked(file, world, ReputationBasis::Stored, season, game_start)
}

/// [`resolve_definitions`], ranking clubs by `basis`.
pub fn resolve_definitions_ranked(
    file: &CompetitionDefinitionFile,
    world: &super::WorldData,
    basis: ReputationBasis<'_>,
    season: u32,
    game_start: DateTime<Utc>,
) -> Vec<League> {
    let resolved = resolve_definition_participants(file, &CompetitionField::of_world(world), basis);

    // Build in authoring order so priorities line up predictably.
    file.competitions
        .iter()
        .filter_map(|def| {
            let team_ids = resolved.get(&def.id).cloned().unwrap_or_default();
            let month = def.season_start_month.unwrap_or(8);
            let day = def.season_start_day.unwrap_or(1);
            let (comp_start, _) = start_date_at_game_open(game_start, month, day);
            build_competition(def, &team_ids, season, comp_start)
        })
        .collect()
}

/// Build a single competition from a definition whose participants are listed
/// explicitly (no selectors), at a caller-chosen start date. This is the
/// construction path the built-in foundation world uses so generated and
/// imported competitions flow through the same [`build_competition`] core; the
/// per-call start lets built-ins keep their staggered calendar. Returns `None`
/// when the explicit list has fewer than two clubs.
pub fn build_explicit_competition(
    def: &CompetitionDefinition,
    season: u32,
    season_start: DateTime<Utc>,
) -> Option<League> {
    let team_ids = def.participants.explicit.clone().unwrap_or_default();
    build_competition(def, &team_ids, season, season_start)
}

#[cfg(test)]
mod tests {
    /// Given two authored group cups with the same name and the same teams but different ids,
    /// When both are built,
    /// Then no fixture id is shared: ids are keyed by the definition, not just by what it is
    ///      called, or match statistics for one would be overwritten by the other.
    #[test]
    fn two_group_cups_with_one_name_and_different_ids_share_no_fixture_id() {
        let teams: Vec<String> = (1..=8).map(|n| format!("team_{n}")).collect();
        use chrono::TimeZone;
        let start = chrono::Utc.with_ymd_and_hms(2026, 8, 1, 0, 0, 0).unwrap();
        let build = |id: &str| {
            let mut cup = crate::group_stage::generate_group_knockout_cup_with(
                "Same Name",
                2026,
                &teams,
                start.into(),
                CompetitionType::Cup,
                CompetitionScope::Domestic,
                &crate::group_stage::GroupStageConfig::default(),
            );
            reassign_competition_id(&mut cup, id);
            cup
        };

        let (one, two) = (build("cup-one"), build("cup-two"));

        assert!(!one.fixtures.is_empty());
        let ids: std::collections::BTreeSet<&String> = one.fixtures.iter().map(|f| &f.id).collect();
        assert!(two.fixtures.iter().all(|f| !ids.contains(&f.id)));
    }

    use super::*;

    fn ctx() -> WorldValidationContext<'static> {
        WorldValidationContext {
            team_ids: ["team-a", "team-b", "team-c"].into_iter().collect(),
            country_codes: ["TR", "ENG"].into_iter().collect(),
            region_ids: ["europe", "asia"].into_iter().collect(),
        }
    }

    fn explicit(id: &str, teams: &[&str]) -> CompetitionDefinition {
        CompetitionDefinition {
            id: id.to_string(),
            name: format!("{id} name"),
            r#type: CompetitionType::League,
            scope: CompetitionScope::Domestic,
            region_id: None,
            country_id: Some("TR".to_string()),
            required_region_ids: vec![],
            priority: 0,
            format: FormatDef {
                kind: CompetitionFormat::LeagueTable,
                legs: None,
                group_size: None,
                qualifiers_per_group: None,
                best_third_qualifiers: None,
            },
            participants: ParticipantSpec {
                explicit: Some(teams.iter().map(|t| t.to_string()).collect()),
                selector: None,
            },
            berths: Vec::new(),
            season_start_month: None,
            season_start_day: None,
            name_key: None,
            logo: None,
            calendar: None,
        }
    }

    fn codes(errors: &[DefinitionError]) -> Vec<&str> {
        errors.iter().map(|e| e.code.as_str()).collect()
    }

    #[test]
    fn a_valid_explicit_league_passes() {
        let file = CompetitionDefinitionFile {
            format_version: 1,
            competitions: vec![explicit("tr-1", &["team-a", "team-b"])],
        };
        assert!(validate_definitions(&file, &ctx()).is_empty());
    }

    /// Two divisions of one country at the same rank are peers, and the ladder
    /// refuses to promote across them rather than guess the order — silently.
    /// The package editor and the scaffold both default a new competition to
    /// the same number, so this is easy to author by accident.
    #[test]
    fn two_domestic_league_tables_in_one_country_must_not_share_a_priority() {
        let mut first = explicit("tr-1", &["team-a", "team-b"]);
        let mut second = explicit("tr-2", &["team-b", "team-c"]);
        first.priority = 1;
        second.priority = 1;
        let file = CompetitionDefinitionFile {
            format_version: 1,
            competitions: vec![first, second],
        };

        let errors = validate_definitions(&file, &ctx());
        assert_eq!(
            codes(&errors),
            vec![
                "be.error.competitionDef.duplicateTierPriority",
                "be.error.competitionDef.duplicateTierPriority",
            ],
            "both divisions are blamed, because either could be the one to renumber"
        );
    }

    /// The shape `create_game` ships: every first division berths into the same
    /// continental cup. A cup is not a rung, so the two divisions are not
    /// siblings at runtime — they stay in one ladder run and are refused
    /// promotion for sharing a rank. Counting every berth target here excused
    /// exactly that case.
    #[test]
    fn a_shared_continental_berth_does_not_excuse_a_duplicate_priority() {
        let mut first = explicit("tr-1", &["team-a", "team-b"]);
        let mut second = explicit("tr-2", &["team-b", "team-c"]);
        first.priority = 1;
        second.priority = 1;
        for division in [&mut first, &mut second] {
            division.berths = vec![Berth {
                target: "ucl".to_string(),
                rule: BerthRule::PositionRange { from: 1, to: 1 },
                fallback_to: None,
            }];
        }
        let mut cup = explicit("ucl", &["team-a", "team-b"]);
        cup.r#type = CompetitionType::ContinentalClub;
        cup.scope = CompetitionScope::Continental;
        cup.country_id = None;
        cup.region_id = Some("europe".to_string());
        cup.format.kind = CompetitionFormat::GroupAndKnockout;

        let file = CompetitionDefinitionFile {
            format_version: 1,
            competitions: vec![first, second, cup],
        };

        assert_eq!(
            codes(&validate_definitions(&file, &ctx())),
            vec![
                "be.error.competitionDef.duplicateTierPriority",
                "be.error.competitionDef.duplicateTierPriority",
            ],
            "a continental berth does not make two divisions siblings"
        );
    }

    /// Ranked apart, the very same pair is an ordinary two-tier pyramid.""
    #[test]
    fn two_domestic_league_tables_ranked_apart_are_a_valid_pyramid() {
        let mut first = explicit("tr-1", &["team-a", "team-b"]);
        let mut second = explicit("tr-2", &["team-b", "team-c"]);
        first.priority = 0;
        second.priority = 1;
        let file = CompetitionDefinitionFile {
            format_version: 1,
            competitions: vec![first, second],
        };
        assert!(validate_definitions(&file, &ctx()).is_empty());
    }

    /// A berth sends clubs somewhere else. Pointed at itself it used to
    /// validate cleanly, then mark the competition as berth-fed and take it off
    /// its own country's ladder — one typo costing a whole pyramid.
    #[test]
    fn a_berth_cannot_target_its_own_competition() {
        let mut league = explicit("tr-1", &["team-a", "team-b"]);
        league.berths = vec![Berth {
            target: "tr-1".to_string(),
            rule: BerthRule::PositionRange { from: 1, to: 1 },
            fallback_to: None,
        }];
        let file = CompetitionDefinitionFile {
            format_version: 1,
            competitions: vec![league],
        };

        assert_eq!(
            codes(&validate_definitions(&file, &ctx())),
            vec!["be.error.competitionDef.berthSelfTarget"]
        );
    }

    fn berth(target: &str, rule: BerthRule) -> Berth {
        Berth {
            target: target.to_string(),
            rule,
            fallback_to: None,
        }
    }

    fn tied_halves() -> CompetitionDefinitionFile {
        CompetitionDefinitionFile {
            format_version: 1,
            competitions: vec![
                explicit("opening", &["tr-a", "tr-b"]),
                explicit("closing", &["tr-b", "tr-a"]),
            ],
        }
    }

    /// Given tied halves linked by a position berth, when the full world resolves,
    /// then the existing package remains valid even though the route moves no clubs.
    #[test]
    fn tied_halves_keep_the_declared_target_exception() {
        let mut file = tied_halves();
        file.competitions[0].berths.push(berth(
            "closing",
            BerthRule::PositionRange { from: 1, to: 1 },
        ));
        let errors = validate_definitions_for_world(&file, &world());
        assert!(errors.is_empty(), "{errors:?}");
    }

    /// Given tied halves without berths, when priorities are checked,
    /// then their shared field alone cannot exempt either table from the ladder check.
    #[test]
    fn unlinked_halves_still_need_distinct_priorities() {
        let errors = validate_definitions_for_world(&tied_halves(), &world());
        assert_eq!(
            codes(&errors),
            ["be.error.competitionDef.duplicateTierPriority"; 2]
        );
    }

    /// Given a third league tied with two linked halves, when priorities are checked,
    /// then the unrelated league and the untargeted half still conflict.
    #[test]
    fn an_internal_berth_does_not_excuse_a_third_league() {
        let mut file = tied_halves();
        file.competitions[0].berths.push(berth(
            "closing",
            BerthRule::PositionRange { from: 1, to: 1 },
        ));
        file.competitions.push(explicit("other", &["tr-c", "tr-d"]));
        let errors = validate_definitions_for_world(&file, &world());
        assert_eq!(
            codes(&errors),
            ["be.error.competitionDef.duplicateTierPriority"; 2]
        );
        assert_eq!(errors[0].competition_id, "opening");
        assert_eq!(errors[1].competition_id, "other");
    }

    #[test]
    fn valid_berths_pass() {
        let mut league = explicit("tr-1", &["team-a", "team-b"]);
        league.berths = vec![
            berth("ucl", BerthRule::PositionRange { from: 1, to: 2 }),
            berth("ucl", BerthRule::PlayoffWinner { from: 1, to: 2 }),
        ];
        let mut cup = explicit("tr-cup", &["team-a", "team-b"]);
        cup.format.kind = CompetitionFormat::Knockout;
        cup.berths = vec![berth("ucl", BerthRule::CupWinner)];
        let ucl = explicit("ucl", &["team-a", "team-b"]);

        let file = CompetitionDefinitionFile {
            format_version: 1,
            competitions: vec![league, cup, ucl],
        };
        assert!(validate_definitions(&file, &ctx()).is_empty());
    }

    #[test]
    fn berth_unknown_target_and_invalid_range_are_reported() {
        let mut league = explicit("tr-1", &["team-a", "team-b"]);
        league.berths = vec![
            berth("ghost", BerthRule::PositionRange { from: 0, to: 2 }),
            Berth {
                target: "tr-1".to_string(),
                rule: BerthRule::PositionRange { from: 1, to: 2 },
                fallback_to: Some("also-ghost".to_string()),
            },
        ];
        let file = CompetitionDefinitionFile {
            format_version: 1,
            competitions: vec![league],
        };
        let errors = validate_definitions(&file, &ctx());
        let reported = codes(&errors);
        assert!(reported.contains(&"be.error.competitionDef.berthUnknownTarget"));
        assert!(reported.contains(&"be.error.competitionDef.berthInvalidRange"));
    }

    #[test]
    fn berth_rule_must_match_host_format() {
        // cupWinner on a league table, and a position range on a knockout cup.
        let mut league = explicit("tr-1", &["team-a", "team-b"]);
        league.berths = vec![berth("tr-1", BerthRule::CupWinner)];
        let mut cup = explicit("tr-cup", &["team-a", "team-b"]);
        cup.format.kind = CompetitionFormat::Knockout;
        cup.berths = vec![berth("tr-cup", BerthRule::PositionRange { from: 1, to: 2 })];

        let file = CompetitionDefinitionFile {
            format_version: 1,
            competitions: vec![league, cup],
        };
        let errors = validate_definitions(&file, &ctx());
        let reported = codes(&errors);
        assert!(reported.contains(&"be.error.competitionDef.berthRequiresCup"));
        assert!(reported.contains(&"be.error.competitionDef.berthRequiresLeague"));
    }

    #[test]
    fn berth_playoff_needs_at_least_two_contestants() {
        let mut league = explicit("tr-1", &["team-a", "team-b"]);
        league.berths = vec![berth("tr-1", BerthRule::PlayoffWinner { from: 5, to: 5 })];
        let file = CompetitionDefinitionFile {
            format_version: 1,
            competitions: vec![league],
        };
        let errors = validate_definitions(&file, &ctx());
        let reported = codes(&errors);
        assert!(reported.contains(&"be.error.competitionDef.berthPlayoffTooSmall"));
    }

    #[test]
    fn unknown_team_country_and_region_are_reported() {
        let mut def = explicit("tr-1", &["team-a", "ghost"]);
        def.country_id = Some("XX".to_string());
        def.region_id = Some("atlantis".to_string());
        let file = CompetitionDefinitionFile {
            format_version: 1,
            competitions: vec![def],
        };
        let errors = validate_definitions(&file, &ctx());
        assert!(codes(&errors).contains(&"be.error.competitionDef.unknownTeam"));
        assert!(codes(&errors).contains(&"be.error.competitionDef.unknownCountry"));
        assert!(codes(&errors).contains(&"be.error.competitionDef.unknownRegion"));
    }

    /// Given a league whose explicit list names one club three times
    /// When the definitions are validated
    /// Then the repeat is reported once, naming that club, because a club
    /// listed twice would be given two rows in the league table
    #[test]
    fn a_club_listed_twice_in_an_explicit_list_is_rejected() {
        let file = CompetitionDefinitionFile {
            format_version: 1,
            competitions: vec![explicit(
                "tr-1",
                &["team-a", "team-b", "team-a", "team-c", "team-a"],
            )],
        };

        let errors = validate_definitions(&file, &ctx());

        let repeats: Vec<_> = errors
            .iter()
            .filter(|e| e.code == "be.error.competitionDef.duplicateTeam")
            .collect();
        assert_eq!(repeats.len(), 1, "reported once: {:?}", codes(&errors));
        assert_eq!(repeats[0].competition_id, "tr-1");
        assert_eq!(
            repeats[0].params,
            vec![("team".to_string(), "team-a".to_string())]
        );
    }

    #[test]
    fn duplicate_ids_are_rejected() {
        let file = CompetitionDefinitionFile {
            format_version: 1,
            competitions: vec![
                explicit("tr-1", &["team-a", "team-b"]),
                explicit("tr-1", &["team-a", "team-c"]),
            ],
        };
        let errors = validate_definitions(&file, &ctx());
        assert!(codes(&errors).contains(&"be.error.competitionDef.duplicateId"));
    }

    #[test]
    fn participants_must_be_exactly_one_source() {
        let mut none = explicit("tr-1", &["team-a", "team-b"]);
        none.participants = ParticipantSpec::default();
        let mut both = explicit("tr-2", &["team-a", "team-b"]);
        both.participants.selector = Some(SelectorSpec {
            kind: SelectorKind::AllInCountry,
            country: Some("TR".to_string()),
            region: None,
            count: None,
            exclude_competitions: vec![],
            source_competition: None,
        });
        let file = CompetitionDefinitionFile {
            format_version: 1,
            competitions: vec![none, both],
        };
        let errors = validate_definitions(&file, &ctx());
        let codes = codes(&errors);
        assert!(codes.contains(&"be.error.competitionDef.noParticipants"));
        assert!(codes.contains(&"be.error.competitionDef.bothParticipantSources"));
    }

    /// Given the selectors saved by the form, when checked against known countries,
    /// regions and a source league, then every example passes structural validation.
    #[test]
    fn the_editor_can_author_every_valid_selector() {
        let selectors: Vec<SelectorSpec> =
            serde_json::from_str(include_str!("testdata/editor-selectors.json")).unwrap();
        assert_eq!(selectors.len(), 4);
        for selector in selectors {
            let mut target = explicit("target", &[]);
            target.priority = 1;
            target.participants = ParticipantSpec {
                explicit: None,
                selector: Some(selector),
            };
            let file = CompetitionDefinitionFile {
                format_version: 1,
                competitions: vec![explicit("tr-1", &["team-a", "team-b"]), target],
            };
            let errors = validate_definitions(&file, &ctx());
            assert!(errors.is_empty(), "{:?}", codes(&errors));
        }
    }

    #[test]
    fn top_by_reputation_needs_a_known_country_and_count() {
        let mut def = explicit("tr-1", &[]);
        def.participants = ParticipantSpec {
            explicit: None,
            selector: Some(SelectorSpec {
                kind: SelectorKind::TopByReputation,
                country: Some("XX".to_string()),
                region: None,
                count: Some(1),
                exclude_competitions: vec![],
                source_competition: None,
            }),
        };
        let file = CompetitionDefinitionFile {
            format_version: 1,
            competitions: vec![def],
        };
        let errors = validate_definitions(&file, &ctx());
        let codes = codes(&errors);
        assert!(codes.contains(&"be.error.competitionDef.unknownCountry"));
        assert!(codes.contains(&"be.error.competitionDef.selectorCountTooSmall"));
    }

    #[test]
    fn champions_of_must_reference_a_known_competition_and_not_cycle() {
        let mut a = explicit("a", &[]);
        a.participants = ParticipantSpec {
            explicit: None,
            selector: Some(SelectorSpec {
                kind: SelectorKind::ChampionsOf,
                country: None,
                region: None,
                count: Some(4),
                exclude_competitions: vec![],
                source_competition: Some("b".to_string()),
            }),
        };
        let mut b = explicit("b", &[]);
        b.participants = ParticipantSpec {
            explicit: None,
            selector: Some(SelectorSpec {
                kind: SelectorKind::ChampionsOf,
                country: None,
                region: None,
                count: Some(4),
                exclude_competitions: vec![],
                source_competition: Some("a".to_string()),
            }),
        };
        let file = CompetitionDefinitionFile {
            format_version: 1,
            competitions: vec![a, b],
        };
        let errors = validate_definitions(&file, &ctx());
        assert!(codes(&errors).contains(&"be.error.competitionDef.selectorCycle"));

        // An unknown source is reported too.
        let mut lonely = explicit("c", &[]);
        lonely.participants = ParticipantSpec {
            explicit: None,
            selector: Some(SelectorSpec {
                kind: SelectorKind::ChampionsOf,
                country: None,
                region: None,
                count: Some(2),
                exclude_competitions: vec![],
                source_competition: Some("ghost".to_string()),
            }),
        };
        let file = CompetitionDefinitionFile {
            format_version: 1,
            competitions: vec![lonely],
        };
        let errors = validate_definitions(&file, &ctx());
        assert!(codes(&errors).contains(&"be.error.competitionDef.unknownSourceCompetition"));
    }

    // --- resolution ---

    fn world() -> super::super::WorldData {
        let make = |id: &str, nation: &str, reputation: u32| {
            let mut team = Team::new(
                id.to_string(),
                id.to_string(),
                id.to_string(),
                "Country".to_string(),
                "City".to_string(),
                "Stadium".to_string(),
                10_000,
            );
            team.football_nation = nation.to_string();
            team.reputation = reputation;
            team
        };
        super::super::WorldData {
            teams: vec![
                make("tr-a", "TR", 900),
                make("tr-b", "TR", 800),
                make("tr-c", "TR", 700),
                make("tr-d", "TR", 600),
                make("jp-a", "JP", 850),
                make("jp-b", "JP", 750),
            ],
            regions: vec![
                super::super::WorldRegionDefinition {
                    id: "europe".to_string(),
                    name: "Europe".to_string(),
                    country_codes: vec!["TR".to_string()],
                },
                super::super::WorldRegionDefinition {
                    id: "asia".to_string(),
                    name: "Asia".to_string(),
                    country_codes: vec!["JP".to_string()],
                },
            ],
            ..Default::default()
        }
    }

    fn start() -> DateTime<Utc> {
        use chrono::TimeZone;
        Utc.with_ymd_and_hms(2026, 8, 1, 0, 0, 0).unwrap()
    }

    fn selector_def(
        id: &str,
        ty: CompetitionType,
        format: CompetitionFormat,
        selector: SelectorSpec,
    ) -> CompetitionDefinition {
        CompetitionDefinition {
            id: id.to_string(),
            name: id.to_string(),
            r#type: ty,
            scope: CompetitionScope::Domestic,
            region_id: None,
            country_id: None,
            required_region_ids: vec![],
            priority: 0,
            format: FormatDef {
                kind: format,
                legs: None,
                group_size: None,
                qualifiers_per_group: None,
                best_third_qualifiers: None,
            },
            participants: ParticipantSpec {
                explicit: None,
                selector: Some(selector),
            },
            berths: Vec::new(),
            season_start_month: None,
            season_start_day: None,
            name_key: None,
            logo: None,
            calendar: None,
        }
    }

    fn feeder_definitions(second: &[&str]) -> CompetitionDefinitionFile {
        let mut north = selector_def(
            "north",
            CompetitionType::League,
            CompetitionFormat::LeagueTable,
            SelectorSpec {
                kind: SelectorKind::TopByReputation,
                country: Some("TR".into()),
                count: Some(2),
                region: None,
                exclude_competitions: vec![],
                source_competition: None,
            },
        );
        north.country_id = Some("TR".into());
        let mut south = explicit("south", second);
        for feeder in [&mut north, &mut south] {
            feeder
                .berths
                .push(berth("top", BerthRule::PositionRange { from: 1, to: 1 }));
        }
        CompetitionDefinitionFile {
            format_version: 1,
            competitions: vec![south, explicit("top", &["jp-a", "jp-b"]), north],
        }
    }

    /// Given a patch feeder with both an explicit field and a selector pointing
    /// to itself, when priorities are checked, then the cycle is reported.
    #[test]
    fn a_cyclic_feeder_with_an_explicit_list_returns_its_validation_errors() {
        let mut file = feeder_definitions(&["tr-c", "tr-d"]);
        let north = &mut file.competitions[2].participants;
        north.explicit = Some(vec!["tr-a".into(), "tr-b".into()]);
        let selector = north.selector.as_mut().unwrap();
        selector.kind = SelectorKind::ChampionsOf;
        selector.source_competition = Some("north".into());
        let field = CompetitionField::of_world(&world());
        let (errors, _) = definition_findings(&file, &field, ReputationBasis::Stored, true);
        let reported = codes(&errors);
        assert!(reported.contains(&"be.error.competitionDef.bothParticipantSources"));
        assert!(reported.contains(&"be.error.competitionDef.selectorCycle"));
    }

    fn separate_targets(other: &[&str]) -> CompetitionDefinitionFile {
        let mut file = feeder_definitions(&["tr-c", "tr-b"]);
        file.competitions[0].berths[0].target = "other".into();
        file.competitions[0].priority = 2;
        file.competitions[2].priority = 1;
        file.competitions.push(explicit("other", other));
        file
    }

    /// Given one selector feeder and one explicit feeder naming opposite halves,
    /// when either order resolves, then their partial overlap names both leagues.
    #[test]
    fn a_split_target_unites_its_feeders_during_validation() {
        let mut file = separate_targets(&["jp-b", "jp-a"]);
        for _ in 0..2 {
            let errors = validate_definitions_for_world(&file, &world());
            assert_eq!(
                codes(&errors),
                ["be.error.competitionDef.overlappingFeeders"]
            );
            for (key, value) in [("team", "tr-b"), ("first", "north"), ("second", "south")] {
                assert!(errors[0].params.contains(&(key.into(), value.into())));
            }
            file.competitions.reverse();
        }
    }

    /// Given tied, disjoint feeders into opening and closing tables,
    /// when priorities are checked, then they are peers of one receiving division.
    #[test]
    fn feeders_to_different_halves_can_share_a_priority() {
        let mut file = separate_targets(&["jp-b", "jp-a"]);
        file.competitions[0] = explicit("south", &["tr-c", "tr-d"]);
        file.competitions[0].berths =
            vec![berth("other", BerthRule::PositionRange { from: 1, to: 1 })];
        file.competitions[0].priority = 1;
        assert!(validate_definitions_for_world(&file, &world()).is_empty());
    }

    /// Given unrelated targets with different fields, when the feeders overlap,
    /// then the separate destinations allow the two registrations.
    #[test]
    fn unrelated_destinations_do_not_make_sibling_feeders() {
        let file = separate_targets(&["jp-a", "tr-d"]);
        assert!(validate_definitions_for_world(&file, &world()).is_empty());
    }

    fn shared_club_warnings(file: &CompetitionDefinitionFile) -> Vec<DefinitionError> {
        let field = CompetitionField::of_world(&world());
        let (errors, warnings) = definition_findings(file, &field, ReputationBasis::Stored, false);
        assert!(errors.is_empty(), "{errors:?}");
        warnings
            .into_iter()
            .filter(|warning| warning.code == "be.warning.package.sharedClub")
            .collect()
    }

    /// Given a selected league and an explicit league share a club, when both can send it
    /// to different divisions, then repeated places and file order do not change the warning.
    #[test]
    fn a_selected_club_gets_one_warning_per_pair_of_leagues() {
        let mut file = separate_targets(&["jp-a", "tr-d"]);
        file.competitions.push(explicit("third", &["jp-b", "tr-d"]));
        file.competitions[0]
            .berths
            .push(berth("third", BerthRule::PositionRange { from: 2, to: 2 }));
        for index in [0, 4] {
            let warnings = shared_club_warnings(&file);
            assert_eq!(warnings.len(), 1);
            assert_eq!(warnings[0].competition_index, Some(index));
            assert_eq!(warnings[0].competition_id, "south");
            for (key, value) in [("team", "tr-b"), ("other", "north")] {
                assert!(warnings[0].params.contains(&(key.into(), value.into())));
            }
            file.competitions.reverse();
        }
    }

    /// Given two halves with the same clubs, when they offer different destinations,
    /// then neither counts as a registration the club keeps after leaving the other.
    #[test]
    fn two_halves_of_one_feeder_do_not_warn_about_double_registration() {
        let mut file = separate_targets(&["jp-a", "tr-d"]);
        file.competitions[0].participants.explicit = Some(vec!["tr-b".into(), "tr-a".into()]);
        assert!(shared_club_warnings(&file).is_empty());
    }

    /// Given a split regional league, when its halves feed different divisions,
    /// then a winner leaves both halves together.
    #[test]
    fn regional_halves_also_share_one_registration() {
        let mut file = separate_targets(&["jp-a", "tr-d"]);
        file.competitions[0].participants.explicit = Some(vec!["tr-b".into(), "tr-a".into()]);
        for index in [0, 2] {
            file.competitions[index].scope = CompetitionScope::Regional;
        }
        assert!(shared_club_warnings(&file).is_empty());
    }

    /// Given two feeders share a club and name opposite halves, when their lists overlap,
    /// then only the existing overlap error applies.
    #[test]
    fn a_split_destination_is_not_two_offers() {
        let mut file = separate_targets(&["jp-b", "jp-a"]);
        // Keep another destination in play without offering the shared club a place there.
        let mut east = explicit("east", &["tr-d", "jp-b"]);
        east.priority = 3;
        east.berths
            .push(berth("third", BerthRule::PositionRange { from: 1, to: 1 }));
        file.competitions
            .extend([east, explicit("third", &["jp-a", "tr-a"])]);
        let field = CompetitionField::of_world(&world());
        let (errors, warnings) = definition_findings(&file, &field, ReputationBasis::Stored, false);
        assert_eq!(
            codes(&errors),
            ["be.error.competitionDef.overlappingFeeders"]
        );
        assert!(warnings.is_empty(), "{warnings:?}");
    }

    /// Given one place below the last finisher, when the leagues share a club,
    /// then the club cannot get two offers.
    #[test]
    fn an_unreachable_place_cannot_create_a_second_offer() {
        let mut file = separate_targets(&["jp-a", "tr-d"]);
        file.competitions[0].berths[0].rule = BerthRule::PositionRange { from: 3, to: 3 };
        assert!(shared_club_warnings(&file).is_empty());
    }

    /// Given a single feeder, when it offers places in two divisions,
    /// then the club has no second registration to keep.
    #[test]
    fn two_destinations_from_one_league_do_not_warn_about_double_registration() {
        let mut file = separate_targets(&["jp-a", "tr-d"]);
        let south = file.competitions.remove(0);
        file.competitions[1].berths.extend(south.berths);
        assert!(shared_club_warnings(&file).is_empty());
    }

    /// Given the same two feeders on one priority, when they are checked,
    /// then both are flagged: sharing a club does not say which of them ranks higher.
    #[test]
    fn tied_feeders_of_unrelated_divisions_still_need_a_ladder_order() {
        let mut file = separate_targets(&["jp-a", "tr-d"]);
        file.competitions[0].priority = file.competitions[2].priority;
        assert_eq!(
            codes(&validate_definitions_for_world(&file, &world())),
            ["be.error.competitionDef.duplicateTierPriority"; 2]
        );
    }

    /// Given identical target fields in different countries, when checked,
    /// then the countries keep independent divisions.
    #[test]
    fn a_shared_field_does_not_join_two_countries() {
        let mut file = separate_targets(&["jp-b", "jp-a"]);
        file.competitions[3].country_id = Some("JP".into());
        assert!(validate_definitions_for_world(&file, &world()).is_empty());
    }

    /// Given a selector and an explicit feeder, when resolved in either order,
    /// then the conflict identifies the shared club and both competitions.
    #[test]
    fn selector_results_are_checked_for_partial_overlap() {
        let mut file = feeder_definitions(&["tr-c", "tr-b"]);
        for index in [0, 2] {
            let errors = validate_definitions_for_world(&file, &world());
            assert_eq!(
                codes(&errors),
                ["be.error.competitionDef.overlappingFeeders"]
            );
            assert_eq!(errors[0].competition_index, Some(index));
            for (key, value) in [("team", "tr-b"), ("first", "north"), ("second", "south")] {
                assert!(errors[0].params.contains(&(key.into(), value.into())));
            }
            file.competitions.reverse();
        }
    }

    /// Given two halves listing the same clubs in opposite orders,
    /// when the selector resolves, then the division is accepted.
    #[test]
    fn matching_feeders_can_list_the_same_clubs_in_different_orders() {
        let file = feeder_definitions(&["tr-b", "tr-a"]);
        assert!(validate_definitions_for_world(&file, &world()).is_empty());
    }

    /// Given a regional table wholly contained in another feeder,
    /// when both award domestic places, then the smaller roster is still a partial overlap.
    #[test]
    fn a_regional_subset_cannot_feed_the_same_division() {
        let mut file = feeder_definitions(&["tr-b", "tr-a", "tr-d"]);
        file.competitions[2].scope = CompetitionScope::Regional;
        assert_eq!(
            codes(&validate_definitions_for_world(&file, &world())),
            ["be.error.competitionDef.overlappingFeeders"]
        );
    }

    /// Given a shared continental cup, when its sources overlap,
    /// then qualification does not make them domestic siblings.
    #[test]
    fn continental_places_do_not_require_disjoint_feeders() {
        let mut file = feeder_definitions(&["tr-c", "tr-b"]);
        file.competitions[1].scope = CompetitionScope::Continental;
        file.competitions[1].r#type = CompetitionType::ContinentalClub;
        file.competitions[0].priority = 1;
        assert!(validate_definitions_for_world(&file, &world()).is_empty());
    }

    #[test]
    fn resolves_top_by_reputation_with_exclusions_into_a_pyramid() {
        // First division: top 2 Turkish clubs. Second division: next clubs,
        // excluding the first division's.
        let first = selector_def(
            "tr-1",
            CompetitionType::League,
            CompetitionFormat::LeagueTable,
            SelectorSpec {
                kind: SelectorKind::TopByReputation,
                country: Some("TR".to_string()),
                region: None,
                count: Some(2),
                exclude_competitions: vec![],
                source_competition: None,
            },
        );
        let second = selector_def(
            "tr-2",
            CompetitionType::League,
            CompetitionFormat::LeagueTable,
            SelectorSpec {
                kind: SelectorKind::TopByReputation,
                country: Some("TR".to_string()),
                region: None,
                count: Some(2),
                exclude_competitions: vec!["tr-1".to_string()],
                source_competition: None,
            },
        );
        let file = CompetitionDefinitionFile {
            format_version: 1,
            competitions: vec![first, second],
        };

        let competitions = resolve_definitions(&file, &world(), 2026, start());

        let div1 = competitions.iter().find(|c| c.id == "tr-1").unwrap();
        let div2 = competitions.iter().find(|c| c.id == "tr-2").unwrap();
        assert_eq!(div1.participant_ids, vec!["tr-a", "tr-b"]);
        assert_eq!(div2.participant_ids, vec!["tr-c", "tr-d"]);
        // The competition's stable id flows onto its fixtures.
        assert!(div1.fixtures.iter().all(|f| f.competition_id == "tr-1"));
        assert_eq!(div1.fixtures.len(), 2); // 2 clubs, home & away
    }

    #[test]
    fn resolves_champions_of_into_a_group_knockout_with_a_stable_id() {
        let league = selector_def(
            "tr-1",
            CompetitionType::League,
            CompetitionFormat::LeagueTable,
            SelectorSpec {
                kind: SelectorKind::TopByReputation,
                country: Some("TR".to_string()),
                region: None,
                count: Some(4),
                exclude_competitions: vec![],
                source_competition: None,
            },
        );
        let mut continental = selector_def(
            "afc",
            CompetitionType::ContinentalClub,
            CompetitionFormat::GroupAndKnockout,
            SelectorSpec {
                kind: SelectorKind::ChampionsOf,
                country: None,
                region: None,
                count: Some(4),
                exclude_competitions: vec![],
                source_competition: Some("tr-1".to_string()),
            },
        );
        continental.scope = CompetitionScope::Continental;
        // Author the continental cup BEFORE its source to exercise dependency
        // ordering.
        let file = CompetitionDefinitionFile {
            format_version: 1,
            competitions: vec![continental, league],
        };

        let competitions = resolve_definitions(&file, &world(), 2026, start());

        let afc = competitions.iter().find(|c| c.id == "afc").unwrap();
        assert_eq!(afc.rules.format, CompetitionFormat::GroupAndKnockout);
        // Top 4 Turkish clubs by reputation qualified.
        assert_eq!(afc.participant_ids, vec!["tr-a", "tr-b", "tr-c", "tr-d"]);
        // The generated id was rewritten to the stable definition id everywhere.
        assert!(afc.fixtures.iter().all(|f| f.competition_id == "afc"));
        assert!(afc.groups.iter().all(|g| g.id.starts_with("afc-group-")));
    }

    #[test]
    fn group_config_on_a_league_is_rejected_and_future_versions_blocked() {
        let mut def = explicit("tr-1", &["team-a", "team-b"]);
        def.format.group_size = Some(4);
        let file = CompetitionDefinitionFile {
            format_version: 99,
            competitions: vec![def],
        };
        let errors = validate_definitions(&file, &ctx());
        let codes = codes(&errors);
        assert!(codes.contains(&"be.error.competitionDef.groupConfigOnNonGroupFormat"));
        assert!(codes.contains(&"be.error.competitionDef.unsupportedVersion"));
    }
}
