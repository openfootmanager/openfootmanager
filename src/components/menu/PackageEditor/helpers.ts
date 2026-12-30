import type {
  CompetitionDef,
  CompetitionFormat,
  CompetitionScope,
  CompetitionType,
  ConfederationDef,
  CountryDef,
  FallbackLeagueConfig,
  NamesDefinition,
  ParticipantSpec,
  PlayerAttributesDef,
  PlayerCareerEntryDef,
  PlayerDef,
  Position,
  SelectorKind,
  SelectorSpec,
  StaffDef,
  TeamDef,
  WorldMetaDef,
} from "./types";

/**
 * Club play styles, matching `play_style_from_str` in the generator exactly.
 * That function falls back to Balanced for any unrecognised name *silently*,
 * so an entry here that the engine does not know produces a Balanced club with
 * no error — which is what "Pressing" used to do.
 */
export const PLAY_STYLES = [
  "Balanced",
  "Attacking",
  "Defensive",
  "Possession",
  "Counter",
  "HighPress",
];
/**
 * Coerce a stored play style to one the engine and the editor both know.
 *
 * The editor used to offer "Pressing", which was never a `PlayStyle` variant —
 * the generator silently read it as Balanced. Packages authored then still
 * carry it, and binding a value the select does not list leaves the control
 * blank and writes the invalid value straight back on save.
 */
export function normalizePlayStyle(value: string | null | undefined): string {
  const trimmed = (value ?? "").trim();
  return PLAY_STYLES.includes(trimmed) ? trimmed : "Balanced";
}

export const PACKAGE_TYPES = ["database", "patch", "assets"];

export const POSITIONS: Position[] = [
  "Goalkeeper",
  "Defender",
  "Midfielder",
  "Forward",
  "RightBack",
  "CenterBack",
  "LeftBack",
  "RightWingBack",
  "LeftWingBack",
  "DefensiveMidfielder",
  "CentralMidfielder",
  "AttackingMidfielder",
  "RightMidfielder",
  "LeftMidfielder",
  "RightWinger",
  "LeftWinger",
  "Striker",
];

// Position badge colours live in src/lib/positionColors.ts, shared with the
// tactics pitch; re-exported here for the players list and the preview card.
export { POSITION_COLOR } from "../../../lib/positionColors";

// Player attribute groups shown both as editable sliders (PlayerForm) and as
// read-only bars (PlayerPreviewCard). Single source so the form and its preview
// render the same attributes in the same order.
export const PLAYER_ATTR_GROUPS = [
  { groupKey: "physical", keys: ["pace", "stamina", "strength", "agility"] },
  { groupKey: "technical", keys: ["passing", "shooting", "tackling", "dribbling", "defending"] },
  {
    groupKey: "mental",
    keys: [
      "positioning",
      "vision",
      "decisions",
      "composure",
      "aggression",
      "teamwork",
      "leadership",
    ],
  },
  { groupKey: "goalkeeper", keys: ["handling", "reflexes", "aerial"] },
] as const;

export type PlayerAttrKey = (typeof PLAYER_ATTR_GROUPS)[number]["keys"][number];

export const COMPETITION_TYPES: CompetitionType[] = [
  "League",
  "Cup",
  "ContinentalClub",
  "InternationalClub",
  "InternationalNation",
  "FriendlyCup",
];

export const COMPETITION_SCOPES: CompetitionScope[] = [
  "Domestic",
  "Regional",
  "Continental",
  "International",
];

export const COMPETITION_FORMATS: CompetitionFormat[] = [
  "LeagueTable",
  "Knockout",
  "GroupAndKnockout",
];

export const SELECTOR_KINDS: SelectorKind[] = [
  "topByReputation",
  "allInCountry",
  "allInRegion",
  "championsOf",
];

export function emptyMeta(): WorldMetaDef {
  return {
    id: "",
    name: "",
    description: "",
    version: "1.0.0",
    author: "",
    license: "",
    packageType: "database",
    gameMinVersion: "",
    baseYear: null,
    formatVersion: 1,
    defaultActiveRegions: [],
    defaultActiveCompetitions: [],
    logo: null,
  };
}

export function emptyTeam(): TeamDef {
  return {
    id: "",
    name: "",
    shortName: "",
    city: "",
    country: "",
    colors: { primary: "#cc0000", secondary: "#ffffff" },
    playStyle: "Balanced",
    stadiumName: "",
    reputationRange: null,
    financeRange: null,
    logo: null,
    kitPattern: null,
    foundedYear: null,
  };
}

export function emptyConfederation(): ConfederationDef {
  return { id: "", name: "" };
}

export function emptyCountry(): CountryDef {
  return { id: "", name: "", confederation: "" };
}

export function emptyAttributes(): PlayerAttributesDef {
  return {
    pace: 50,
    stamina: 50,
    strength: 50,
    agility: 50,
    passing: 50,
    shooting: 50,
    tackling: 50,
    dribbling: 50,
    defending: 50,
    positioning: 50,
    vision: 50,
    decisions: 50,
    composure: 50,
    aggression: 50,
    teamwork: 50,
    leadership: 50,
    handling: 50,
    reflexes: 50,
    aerial: 50,
  };
}

export function emptyPlayer(): PlayerDef {
  return {
    id: "",
    name: "",
    firstName: "",
    lastName: "",
    club: "",
    nationality: "",
    position: "Goalkeeper",
    dateOfBirth: null,
    age: null,
    overall: null,
    potential: null,
    attributes: null,
    footedness: null,
  };
}

/**
 * A career row as it starts out: no club, no season, nothing played.
 *
 * `teamId` is left out rather than null because a club the package does not
 * define has no id, and the season of 0 is deliberate, not a default year: the
 * backend validator reports it until the author fills it in, which is better than
 * a plausible-looking year nobody chose.
 */
export function emptyCareerEntry(): PlayerCareerEntryDef {
  return { season: 0, teamName: "", appearances: 0, goals: 0, assists: 0 };
}

export const STAFF_ROLES = ["AssistantManager", "Coach", "Scout", "Physio"] as const;
export const COACHING_SPECIALIZATIONS = [
  "Fitness",
  "Technique",
  "Tactics",
  "Defending",
  "Attacking",
  "GoalKeeping",
  "Youth",
] as const;

export function emptyStaff(): StaffDef {
  return {
    id: "",
    firstName: "",
    lastName: "",
    club: "",
    nationality: "",
    role: "Coach",
    attributes: null,
    specialization: null,
    dateOfBirth: null,
    age: null,
    knownAs: null,
  };
}

export function toSlug(name: string): string {
  return name
    .toLowerCase()
    .replace(/[^a-z0-9\s-]/g, "")
    .replace(/\s+/g, "-")
    .replace(/-+/g, "-")
    .replace(/^-+|-+$/g, "")
    .slice(0, 64);
}

/** The key each record its id cannot name was given, by object identity (see [`entityRowKey`]). */
const identityKeys = new WeakMap<object, string>();
let identityKeyCount = 0;

/** The ids more than one record carries, in a package still to be repaired. */
export function repeatedIds(records: readonly { id: string }[]): ReadonlySet<string> {
  const seen = new Set<string>();
  const repeated = new Set<string>();
  for (const { id } of records) {
    if (seen.has(id)) repeated.add(id);
    else seen.add(id);
  }
  return repeated;
}

/**
 * React key for an entity row in the editor's lists.
 *
 * The id is the right identity when there is one: it survives an insert or a
 * delete that shifts every index, so `EntityRow`'s delete-confirmation state
 * and a virtual list's keyboard focus stay on the row that owns them (prefixed `id:`, so an imported id
 * that happens to read like a generated key, "#row-1", cannot collide with one). But an id
 * is blank until the entity is named, and a package can arrive with several
 * already blank — `id` is `#[serde(default)]` on the Rust side, and repairing
 * such a package is exactly what the editor is for. Two blank ids would collapse
 * into one key, and an index would hand a row's state to its neighbour as soon
 * as an undo removed a row above it.
 *
 * A blank-id record is therefore keyed by the record object itself: the editor
 * keeps every row it did not touch as the same object through inserts, deletes
 * and undo, so the key follows the record, not its position. The `#` prefix is
 * one `toSlug` can never emit, so a generated id cannot collide with it.
 *
 * An id two records share names neither, so a list that passes its `repeated` ids has those records
 * keyed the same way: a delete asked of one is never confirmed on the other. A record keyed by its
 * object stays so while it is that object, even once its twin is gone.
 */
export function entityRowKey(record: { id: string }, repeated?: ReadonlySet<string>): string {
  const given = identityKeys.get(record);
  if (given !== undefined) return given;
  if (record.id && !repeated?.has(record.id)) return `id:${record.id}`;
  identityKeyCount += 1;
  const key = `#row-${identityKeyCount}`;
  identityKeys.set(record, key);
  return key;
}

export function emptyNamesDefinition(): NamesDefinition {
  return { version: 1, description: "", pools: {} };
}

export function emptyCompetition(): CompetitionDef {
  return {
    id: "",
    name: "",
    type: "League",
    scope: "Domestic",
    priority: 0,
    format: { kind: "LeagueTable" },
    participants: { explicit: [] },
  };
}

export function parseRangeBound(v: string): number | null {
  if (v === "") return null;
  const n = parseInt(v, 10);
  return Number.isNaN(n) ? null : n;
}

/** The 1–99 band every player ability and ceiling is expressed in. */
export const RATING_MIN = 1;
export const RATING_MAX = 99;

/**
 * Read a rating out of a numeric input, clamped to 1–99.
 *
 * `Number` rather than `parseInt`: an `<input type="number">` treats `1e2` as a
 * perfectly valid 100, but `parseInt` stops at the `e` and returns 1 — so asking
 * for the top of the range quietly produced the bottom of it. An entry that is
 * not a number at all reads as absent rather than as the worst possible rating.
 */
export function parseRating(v: string): number | null {
  if (v.trim() === "") return null;
  const parsed = Number(v);
  if (!Number.isFinite(parsed)) return null;
  return Math.min(RATING_MAX, Math.max(RATING_MIN, Math.round(parsed)));
}

/**
 * The widest whole number each type a package stores a field in can hold.
 *
 * These are the wire's limits, not the game's. The backend validator owns every
 * game range (a weak foot of 1–5, a condition of 0–100); this only stops a typo
 * producing a file that cannot be loaded, because a number that does not fit its
 * type fails the whole entity, not just the field. Generating the editor's types
 * from the Rust definitions would make these derivable instead of restated.
 */
export const WIRE_MAX = {
  /** `u8`: condition, morale and weak foot. */
  u8: 255,
  /** `u32`: age, wage, contract length, and a career entry's season and counts. */
  u32: 4_294_967_295,
  /** `u64` held to what a JavaScript number represents exactly: market value. */
  safe: Number.MAX_SAFE_INTEGER,
} as const;

/**
 * Read an optional whole number out of a numeric input, bounded to what its
 * stored type can hold and to nothing else.
 *
 * A game range is not applied here, on purpose: a condition of 150 is a mistake
 * the validator reports, and clamping it to 100 would hide the mistake it exists
 * to show. Negative entries become 0 and oversized ones `max`, because those
 * would not load at all. Blank and unparseable entries read as absent, which
 * leaves the engine to decide, rather than as zero. A fraction is rounded, since
 * a whole-number field rejects 4.6. `Number` rather than `parseInt`, for the same
 * `1e2` reason as [`parseRating`].
 */
export function parseOptionalWhole(v: string, max: number): number | null {
  if (v.trim() === "") return null;
  const parsed = Number(v);
  if (!Number.isFinite(parsed)) return null;
  return Math.min(max, Math.max(0, Math.round(parsed)));
}

export function makeRange(a: number | null, b: number | null): [number, number] | null {
  if (a == null || b == null) return null;
  return [a, b];
}

export function parsePoolText(text: string): string[] {
  return text
    .split("\n")
    .map((s) => s.trim())
    .filter((s) => s.length > 0);
}

export function buildParticipantSpec(
  mode: "explicit" | "selector",
  explicitText: string,
  selector: SelectorSpec,
): ParticipantSpec {
  if (mode === "explicit") {
    return { explicit: parsePoolText(explicitText) };
  }
  return { selector };
}

/**
 * Apply a patch to the optional fallback-league config, collapsing back to
 * `null` once every field is blank. Each field is an override of an engine
 * default, so a config with nothing set carries no meaning — dropping it keeps
 * an empty object out of the package manifest.
 */
export function mergeFallbackLeague(
  current: FallbackLeagueConfig | null | undefined,
  patch: Partial<FallbackLeagueConfig>,
): FallbackLeagueConfig | null {
  const next: FallbackLeagueConfig = { ...(current ?? {}), ...patch };
  const isEmpty = !next.name && !next.legs && !next.scope;
  return isEmpty ? null : next;
}
