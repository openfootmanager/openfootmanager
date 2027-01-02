import { describe, expect, it } from "vitest";

import { LOCALE_FILES, localeValue } from "../../../i18n/i18nTestHelpers";
import {
  PLAY_STYLES,
  buildParticipantSpec,
  choicesIncludingWritten,
  labelOrWritten,
  emptyCompetition,
  emptyConfederation,
  emptyCountry,
  emptyMeta,
  emptyNamesDefinition,
  emptyPlayer,
  parseRating,
  parseOptionalWhole,
  WIRE_MAX,
  emptyTeam,
  entityRowKey,
  repeatedIds,
  makeRange,
  mergeFallbackLeague,
  parsePoolText,
  parseRangeBound,
} from "./helpers";
import type { SelectorSpec } from "./types";

// Derived from the locale directory; this file kept its own eleven-entry list.
const LOCALE_BUNDLES = LOCALE_FILES;

describe("parseRangeBound", () => {
  it("returns null for empty string", () => {
    expect(parseRangeBound("")).toBeNull();
  });

  it("returns null for a non-numeric string", () => {
    expect(parseRangeBound("abc")).toBeNull();
  });

  it("returns null for the string 'NaN'", () => {
    expect(parseRangeBound("NaN")).toBeNull();
  });

  it("parses a valid integer string", () => {
    expect(parseRangeBound("42")).toBe(42);
  });

  it("parses a negative integer string", () => {
    expect(parseRangeBound("-10")).toBe(-10);
  });

  it("parses zero", () => {
    expect(parseRangeBound("0")).toBe(0);
  });

  it("parses a string with a leading zero (parseInt strips the zero)", () => {
    expect(parseRangeBound("007")).toBe(7);
  });
});

describe("makeRange", () => {
  it("returns null when the first bound is null", () => {
    expect(makeRange(null, 50)).toBeNull();
  });

  it("returns null when the second bound is null", () => {
    expect(makeRange(10, null)).toBeNull();
  });

  it("returns null when both bounds are null", () => {
    expect(makeRange(null, null)).toBeNull();
  });

  it("returns a tuple when both bounds are provided", () => {
    expect(makeRange(10, 50)).toEqual([10, 50]);
  });

  it("does not enforce min <= max (no validation is the contract)", () => {
    expect(makeRange(50, 10)).toEqual([50, 10]);
  });

  it("allows equal bounds", () => {
    expect(makeRange(30, 30)).toEqual([30, 30]);
  });

  it("allows zero as a valid bound", () => {
    expect(makeRange(0, 100)).toEqual([0, 100]);
  });
});

describe("emptyTeam", () => {
  it("defaults reputation and finance ranges to null", () => {
    const team = emptyTeam();
    expect(team.reputationRange).toBeNull();
    expect(team.financeRange).toBeNull();
  });

  it("defaults play style to Balanced", () => {
    expect(emptyTeam().playStyle).toBe("Balanced");
  });

  it("defaults logo to null", () => {
    expect(emptyTeam().logo).toBeNull();
  });

  it("returns a new object on each call (not a shared reference)", () => {
    expect(emptyTeam()).not.toBe(emptyTeam());
  });

  it("returns an object with new colors reference on each call", () => {
    expect(emptyTeam().colors).not.toBe(emptyTeam().colors);
  });
});

describe("emptyMeta", () => {
  it("defaults package type to database", () => {
    expect(emptyMeta().packageType).toBe("database");
  });

  it("defaults version to 1.0.0", () => {
    expect(emptyMeta().version).toBe("1.0.0");
  });

  it("defaults baseYear to null", () => {
    expect(emptyMeta().baseYear).toBeNull();
  });

  it("defaults formatVersion to 1", () => {
    expect(emptyMeta().formatVersion).toBe(1);
  });

  it("defaults defaultFollowedRegions to an empty array", () => {
    expect(emptyMeta().defaultFollowedRegions).toEqual([]);
  });

  it("returns a new object on each call (not a shared reference)", () => {
    expect(emptyMeta()).not.toBe(emptyMeta());
  });
});

describe("parsePoolText", () => {
  it("returns empty array for empty string", () => {
    expect(parsePoolText("")).toEqual([]);
  });

  it("splits on newlines", () => {
    expect(parsePoolText("Alice\nBob")).toEqual(["Alice", "Bob"]);
  });

  it("trims whitespace from each entry", () => {
    expect(parsePoolText("  Alice  \n  Bob  ")).toEqual(["Alice", "Bob"]);
  });

  it("filters out blank lines", () => {
    expect(parsePoolText("Alice\n\nBob\n\n")).toEqual(["Alice", "Bob"]);
  });

  it("filters lines that are only whitespace", () => {
    expect(parsePoolText("Alice\n   \nBob")).toEqual(["Alice", "Bob"]);
  });

  it("returns single-element array for a single name", () => {
    expect(parsePoolText("Carlos")).toEqual(["Carlos"]);
  });

  it("returns empty array for whitespace-only input", () => {
    expect(parsePoolText("   \n   ")).toEqual([]);
  });
});

describe("buildParticipantSpec", () => {
  const noopSelector: SelectorSpec = { kind: "topByReputation", excludeCompetitions: [] };

  it("explicit mode returns the parsed team list under explicit key", () => {
    const result = buildParticipantSpec("explicit", "team-a\nteam-b", noopSelector);
    expect(result.explicit).toEqual(["team-a", "team-b"]);
  });

  it("explicit mode does NOT include a selector key", () => {
    const result = buildParticipantSpec("explicit", "team-a", noopSelector);
    expect(result.selector).toBeUndefined();
  });

  it("explicit mode with empty text yields empty array, not undefined", () => {
    const result = buildParticipantSpec("explicit", "", noopSelector);
    expect(result.explicit).toEqual([]);
  });

  it("explicit mode strips blank lines from the team list", () => {
    const result = buildParticipantSpec("explicit", "team-a\n\nteam-b\n", noopSelector);
    expect(result.explicit).toEqual(["team-a", "team-b"]);
  });

  it("selector mode returns the selector under selector key", () => {
    const sel: SelectorSpec = { kind: "allInCountry", country: "ENG", excludeCompetitions: [] };
    const result = buildParticipantSpec("selector", "ignored-text", sel);
    expect(result.selector).toEqual(sel);
  });

  it("selector mode does NOT include an explicit key", () => {
    const result = buildParticipantSpec("selector", "team-a", noopSelector);
    expect(result.explicit).toBeUndefined();
  });

  it("selector mode ignores the explicit text argument", () => {
    const sel: SelectorSpec = { kind: "allInRegion", region: "europe", excludeCompetitions: [] };
    const r1 = buildParticipantSpec("selector", "team-x", sel);
    const r2 = buildParticipantSpec("selector", "", sel);
    expect(r1).toEqual(r2);
  });
});

describe("emptyConfederation", () => {
  it("returns an object with empty id and name", () => {
    expect(emptyConfederation()).toEqual({ id: "", name: "" });
  });

  it("returns a new object on each call", () => {
    expect(emptyConfederation()).not.toBe(emptyConfederation());
  });
});

describe("emptyCountry", () => {
  it("returns an object with empty id, name, and confederation", () => {
    expect(emptyCountry()).toEqual({ id: "", name: "", confederation: "" });
  });

  it("returns a new object on each call", () => {
    expect(emptyCountry()).not.toBe(emptyCountry());
  });
});

describe("parseRating", () => {
  it("reads a plain rating and clamps it to 1-99", () => {
    expect(parseRating("70")).toBe(70);
    expect(parseRating("140")).toBe(99);
    expect(parseRating("0")).toBe(1);
  });

  it("reads scientific notation as the number it is", () => {
    // `<input type="number">` accepts `1e2`; parseInt stopped at the `e` and
    // returned 1, so asking for the top of the range produced the bottom.
    expect(parseRating("1e2")).toBe(99);
    expect(parseRating("5e1")).toBe(50);
  });

  it("treats blank and unparseable entries as absent, not as the worst rating", () => {
    expect(parseRating("")).toBeNull();
    expect(parseRating("   ")).toBeNull();
    expect(parseRating("abc")).toBeNull();
  });

  it("rounds a fractional entry rather than truncating toward zero", () => {
    expect(parseRating("70.6")).toBe(71);
  });
});

// A number typed into a player field that has no game range of its own here. The
// backend validator owns every game range (a weak foot of 1-5, a condition of
// 0-100), so this only keeps what is typed loadable: a package file is rejected
// whole when a number does not fit the type it is stored in.
describe("parseOptionalWhole", () => {
  it("reads a whole number as written, past any game range", () => {
    expect(parseOptionalWhole("64", WIRE_MAX.u8)).toBe(64);
    // 150 is not a legal condition, but saying so is the validator's job, and
    // clamping it here would hide the mistake it reports.
    expect(parseOptionalWhole("150", WIRE_MAX.u8)).toBe(150);
  });

  it("treats blank and unparseable entries as absent, not as zero", () => {
    expect(parseOptionalWhole("", WIRE_MAX.u8)).toBeNull();
    expect(parseOptionalWhole("   ", WIRE_MAX.u8)).toBeNull();
    expect(parseOptionalWhole("abc", WIRE_MAX.u8)).toBeNull();
    expect(parseOptionalWhole("Infinity", WIRE_MAX.u8)).toBeNull();
  });

  it("keeps a real zero, which is a value and not an absence", () => {
    expect(parseOptionalWhole("0", WIRE_MAX.u32)).toBe(0);
  });

  it("never produces a negative, which an unsigned field cannot load", () => {
    expect(parseOptionalWhole("-5", WIRE_MAX.u32)).toBe(0);
    expect(parseOptionalWhole("-1e3", WIRE_MAX.u8)).toBe(0);
  });

  it("caps at what the field's type holds, so a typo cannot make the file unloadable", () => {
    expect(parseOptionalWhole("300", WIRE_MAX.u8)).toBe(255);
    expect(parseOptionalWhole("99999999999", WIRE_MAX.u32)).toBe(4_294_967_295);
    expect(parseOptionalWhole("1e30", WIRE_MAX.safe)).toBe(Number.MAX_SAFE_INTEGER);
  });

  it("rounds a fraction, because a whole-number field rejects 4.6", () => {
    expect(parseOptionalWhole("4.6", WIRE_MAX.u8)).toBe(5);
    expect(parseOptionalWhole("4.4", WIRE_MAX.u8)).toBe(4);
  });

  it("reads scientific notation as the number it is", () => {
    expect(parseOptionalWhole("1e2", WIRE_MAX.u8)).toBe(100);
  });
});

describe("emptyPlayer", () => {
  it("defaults position to Goalkeeper", () => {
    expect(emptyPlayer().position).toBe("Goalkeeper");
  });

  it("defaults all optional fields to null", () => {
    const p = emptyPlayer();
    expect(p.dateOfBirth).toBeNull();
    expect(p.overall).toBeNull();
    expect(p.attributes).toBeNull();
    // Null, not absent: a new player hands their ceiling back to the engine's
    // age-based roll, which is what every package did before the field existed.
    expect(p.potential).toBeNull();
  });

  it("uses the backend-aligned `footedness` key (not `foot`)", () => {
    const p = emptyPlayer();
    // The Rust PlayerDef field is `footedness`; a `foot` key would be dropped
    // on save and the authored foot lost. Pin the contract here.
    expect("footedness" in p).toBe(true);
    expect((p as unknown as Record<string, unknown>).foot).toBeUndefined();
    expect(p.footedness).toBeNull();
  });

  it("returns a new object on each call", () => {
    expect(emptyPlayer()).not.toBe(emptyPlayer());
  });
});

describe("emptyNamesDefinition", () => {
  it("defaults version to 1", () => {
    expect(emptyNamesDefinition().version).toBe(1);
  });

  it("defaults pools to an empty object", () => {
    expect(emptyNamesDefinition().pools).toEqual({});
  });

  it("returns a new object on each call", () => {
    expect(emptyNamesDefinition()).not.toBe(emptyNamesDefinition());
  });
});

describe("emptyCompetition", () => {
  it("defaults type to League", () => {
    expect(emptyCompetition().type).toBe("League");
  });

  it("defaults scope to Domestic", () => {
    expect(emptyCompetition().scope).toBe("Domestic");
  });

  it("defaults format kind to LeagueTable", () => {
    expect(emptyCompetition().format.kind).toBe("LeagueTable");
  });

  it("defaults participants to explicit empty list", () => {
    expect(emptyCompetition().participants.explicit).toEqual([]);
    expect(emptyCompetition().participants.selector).toBeUndefined();
  });

  it("returns a new object on each call", () => {
    expect(emptyCompetition()).not.toBe(emptyCompetition());
  });
});

describe("mergeFallbackLeague", () => {
  it("creates a config from the first override set", () => {
    expect(mergeFallbackLeague(null, { name: "Premier Division" })).toEqual({
      name: "Premier Division",
    });
  });

  it("keeps previously set overrides when patching another field", () => {
    const withName = mergeFallbackLeague(null, { name: "Premier Division" });
    expect(mergeFallbackLeague(withName, { legs: 1 })).toEqual({
      name: "Premier Division",
      legs: 1,
    });
  });

  it("collapses to null once every override is cleared", () => {
    const config = mergeFallbackLeague({ name: "Premier Division" }, { legs: 2 });
    const nameCleared = mergeFallbackLeague(config, { name: null });
    expect(nameCleared).toEqual({ name: null, legs: 2 });
    expect(mergeFallbackLeague(nameCleared, { legs: null })).toBeNull();
  });

  it("treats an all-blank patch as no config rather than an empty object", () => {
    expect(mergeFallbackLeague(null, { name: "", legs: null, scope: null })).toBeNull();
  });

  it("keeps a scope-only config", () => {
    expect(mergeFallbackLeague(null, { scope: "Continental" })).toEqual({
      scope: "Continental",
    });
  });
});

describe("entityRowKey", () => {
  /**
   * Given an entity with an id
   * When its row is keyed
   * Then the key follows the id, wherever the row sits
   */
  it("is stable for an id, whatever else is in the list", () => {
    expect(entityRowKey({ id: "fc-test" })).toBe(entityRowKey({ id: "fc-test" }));
    expect(entityRowKey({ id: "fc-test" })).not.toBe(entityRowKey({ id: "fc-other" }));
  });

  /**
   * Given an imported record whose id is literally the key a blank-id row would be given
   * When both rows are keyed
   * Then they still get different keys: one React and focus identity per row
   */
  it("keeps an imported id that looks like a generated key apart from a blank-id row", () => {
    const blank = { id: "" };
    const generated = entityRowKey(blank);

    expect(entityRowKey({ id: generated })).not.toBe(generated);
  });

  /**
   * Given a package that arrives with several blank ids
   * When their rows are keyed
   * Then each gets its own key, or one row's state would show on another
   */
  it("gives entities without an id distinct keys", () => {
    expect(entityRowKey({ id: "" })).not.toBe(entityRowKey({ id: "" }));
  });

  /**
   * Given two records that share an id and one with an id of its own
   * When their rows are keyed with the list's repeated ids, and again once one twin is gone
   * Then the twins have different keys, the other is keyed by its id, and the twin that is left
   *      keeps the key it had, so its row is not drawn anew under the user
   */
  it("gives records that share an id distinct keys that outlast their twin", () => {
    const records = [{ id: "twin" }, { id: "twin" }, { id: "own" }];
    const repeated = repeatedIds(records);

    const [first, second, own] = records.map((record) => entityRowKey(record, repeated));

    expect(first).not.toBe(second);
    expect(own).toBe(entityRowKey({ id: "own" }));
    expect(entityRowKey(records[1], repeatedIds(records.slice(1)))).toBe(second);
  });

  /**
   * Given a blank-id record in a list
   * When rows are inserted or removed above it (an undo) and it is keyed again
   * Then it keeps the key it had: the key follows the record, not its index
   */
  it("keeps a blank-id record's key when the rows above it change", () => {
    const first = { id: "" };
    const second = { id: "" };
    const keyBefore = entityRowKey(second);

    const after = [first, second].filter((row) => row !== first);

    expect(entityRowKey(after[0])).toBe(keyBefore);
  });

  /**
   * Given a blank-id record's fallback key
   * When an author enters that same text as another record's id
   * Then the two rows still have different keys.
   */
  it("cannot collide with an id an author enters", () => {
    const fallback = entityRowKey({ id: "" });

    expect(entityRowKey({ id: fallback })).not.toBe(fallback);
  });
});

describe("PLAY_STYLES", () => {
  it("offers exactly the styles the engine accepts", () => {
    // `play_style_from_str` in the generator matches these names and falls back
    // to Balanced for anything else, silently. The editor previously offered
    // "Pressing", which is not a variant, so picking it produced a Balanced
    // club with no warning — and Possession and HighPress were unreachable.
    expect([...PLAY_STYLES].sort()).toEqual([
      "Attacking",
      "Balanced",
      "Counter",
      "Defensive",
      "HighPress",
      "Possession",
    ]);
  });

  it("has a translation in every supported locale for every style it offers", () => {
    // LabeledSelect renders raw option values unless given labels, so every
    // style must resolve through playStyles.* — and in every locale we ship,
    // not just English, or a missing entry ships as a raw enum name.
    for (const [code, bundle] of Object.entries(LOCALE_BUNDLES)) {
      for (const style of PLAY_STYLES) {
        const label = localeValue(bundle, `common.playStyles.${style}`);
        expect(label, `${code} is missing common.playStyles.${style}`).toBeTruthy();
      }
    }
  });
});

/** Given a picker's choices, when the package holds one of them, then only the choices are offered. */
it("offers only the picker's own choices for a value it has", () => {
  expect(choicesIncludingWritten(PLAY_STYLES, "Counter")).toEqual(PLAY_STYLES);
});

/** Given a picker's choices, when the package holds another text, then that text is offered last. */
it("offers the author's own text beside the picker's choices", () => {
  expect(choicesIncludingWritten(PLAY_STYLES, "Pressing")).toEqual([...PLAY_STYLES, "Pressing"]);
});

/** Given a picker's labels, when the package holds a name every object inherits, then the author's
 * own text is shown. */
it.each(["__proto__", "constructor", "toString"])("shows %s as it is written", (written) => {
  expect(labelOrWritten({ Right: "Right foot" }, written)).toBe(written);
});
