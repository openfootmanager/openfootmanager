import { afterEach, describe, expect, it } from "vitest";

import { useSettingsStore } from "../../../store/settingsStore";
import {
  ageFromBirth,
  authoredAge,
  authoredOverall,
  type EditorPlayerQuery,
  filterPlayerRows,
} from "./PlayersTab.helpers";
import { emptyAttributes, emptyPlayer } from "./helpers";
import type { PlayerDef, Position } from "./types";
import { cannedPositionTable } from "../../../test-utils/positionTable";

function player(overrides: Partial<PlayerDef> = {}): PlayerDef {
  return { ...emptyPlayer(), ...overrides };
}

const NO_TEAMS = new Map<string, string>();
const TODAY = "2026-08-01";

/** The shared filters with nothing chosen, but for what a test names. */
function filters(patch: Partial<EditorPlayerQuery> = {}): EditorPlayerQuery {
  return {
    search: null,
    positions: [],
    age_min: null,
    age_max: null,
    ovr_min: null,
    ovr_max: null,
    value_min: null,
    value_max: null,
    ...patch,
  };
}

function rows(
  players: PlayerDef[],
  patch: Partial<EditorPlayerQuery> = {},
  extra: { youthOnly?: boolean; teamNames?: Map<string, string> } = {},
) {
  return filterPlayerRows({
    players,
    query: filters(patch),
    teamNames: NO_TEAMS,
    positions: cannedPositionTable(),
    today: TODAY,
    ...extra,
  });
}

describe("filterPlayerRows", () => {
  it("carries the original array index, which is what edit and delete address", () => {
    const players = [
      player({ id: "a", name: "Ana" }),
      player({ id: "b", name: "Bo" }),
      player({ id: "c", name: "Cyd" }),
      player({ id: "d", name: "Bo Reilly" }),
    ];

    const { filtered } = rows(players, { search: "bo" });

    expect(filtered.map(({ i }) => i)).toEqual([1, 3]);
  });

  it("scopes to youth or to seniors, still with unfiltered indices", () => {
    const players = [
      player({ id: "a", name: "Ana" }),
      player({ id: "b", name: "Bo", youth: true }),
      player({ id: "c", name: "Cyd" }),
    ];

    const youth = rows(players, {}, { youthOnly: true });
    const seniors = rows(players, {}, { youthOnly: false });

    expect(youth.filtered.map(({ i }) => i)).toEqual([1]);
    expect(seniors.filtered.map(({ i }) => i)).toEqual([0, 2]);
  });

  it("reports the scoped total separately from the matches", () => {
    const players = [player({ id: "a", name: "Ana" }), player({ id: "b", name: "Bo" })];

    const { scoped, filtered } = rows(players, { search: "ana" });

    expect(scoped).toHaveLength(2);
    expect(filtered).toHaveLength(1);
  });

  it("matches a club by the name shown in the row, not only by its id", () => {
    // The subtitle reads "Northshire FC" while the record stores "nsfc", so
    // searching for what is on screen used to find nothing.
    const players = [
      player({ id: "a", name: "Ana", club: "nsfc" }),
      player({ id: "b", name: "Bo", club: "hav" }),
    ];
    const teamNames = new Map([
      ["nsfc", "Northshire FC"],
      ["hav", "Havenport"],
    ]);

    const { filtered } = rows(players, { search: "northshire" }, { teamNames });

    expect(filtered.map(({ player: p }) => p.id)).toEqual(["a"]);
  });

  /**
   * Given a name written with a dotted capital İ and a club written with ß
   * When each is typed in plain letters
   * Then the player is found, as on the Players list.
   */
  it("folds names and clubs as the backend's searches do", () => {
    const players = [player({ id: "a", name: "İlkay", club: "gss" })];
    const teamNames = new Map([["gss", "Großstadt"]]);

    expect(rows(players, { search: "ilkay" }, { teamNames }).filtered).toHaveLength(1);
    expect(rows(players, { search: "grossstadt" }, { teamNames }).filtered).toHaveLength(1);
  });

  it("still matches the raw id, position and nationality", () => {
    const players = [
      player({
        id: "keeper-one",
        name: "Ana",
        position: "Goalkeeper" as Position,
        nationality: "BRA",
      }),
      player({
        id: "striker-one",
        name: "Bo",
        position: "Striker" as Position,
        nationality: "ARG",
      }),
    ];

    const byId = rows(players, { search: "keeper-o" });
    const byPosition = rows(players, { search: "goalkeeper" });
    const byNationality = rows(players, { search: "arg" });

    expect(byId.filtered.map(({ player: p }) => p.id)).toEqual(["keeper-one"]);
    expect(byPosition.filtered.map(({ player: p }) => p.id)).toEqual(["keeper-one"]);
    expect(byNationality.filtered.map(({ player: p }) => p.id)).toEqual(["striker-one"]);
  });

  it("falls back to the first and last name when there is no display name", () => {
    const players = [player({ id: "a", firstName: "Ana", lastName: "Reyes" })];

    expect(rows(players, { search: "reyes" }).filtered).toHaveLength(1);
  });
});

describe("filterPlayerRows by position", () => {
  const squad = [
    player({ id: "gk", name: "Ana", position: "Goalkeeper" as Position }),
    player({ id: "cb", name: "Bo", position: "CenterBack" as Position }),
    player({ id: "lb", name: "Bo Reilly", position: "LeftBack" as Position }),
    player({ id: "st", name: "Cyd", position: "Striker" as Position }),
    player({ id: "df", name: "Dee", position: "Defender" as Position }),
  ];
  const ids = (patch: Partial<EditorPlayerQuery>) =>
    rows(squad, patch).filtered.map(({ player: p }) => p.id);

  /**
   * Given players on detailed positions and one a package left on the broad "Defender"
   * When the whole defender group is chosen
   * Then all of them are listed, keeping their places in the package's array.
   */
  it("narrows to a group, the broad value included", () => {
    const { filtered } = rows(squad, { positions: [{ group: "Defender" }] });

    expect(filtered.map(({ i }) => i)).toEqual([1, 2, 4]);
  });

  /**
   * Given the same players
   * When exact positions are chosen
   * Then only players on one of them are listed.
   */
  it("narrows to the exact positions chosen", () => {
    expect(ids({ positions: [{ exact: "Goalkeeper" }, { exact: "LeftBack" }] })).toEqual([
      "gk",
      "lb",
    ]);
  });

  /**
   * Given a group and a search
   * When both are set
   * Then a player passes both.
   */
  it("applies the position and the search together", () => {
    expect(ids({ positions: [{ group: "Defender" }], search: "bo r" })).toEqual(["lb"]);
  });
});

describe("filterPlayerRows by a broad position alone", () => {
  /**
   * Given players left on a broad position, players with an exact one and a goalkeeper
   * When only those with no exact position are asked for
   * Then only the broad ones are listed: a goalkeeper has no finer position to lack.
   */
  it("lists only the players whose package names no exact position", () => {
    const broadNames: Position[] = ["Defender", "Midfielder", "Forward"];
    const names: Position[] = [...broadNames, "Goalkeeper", "CenterBack", "Striker"];

    const { filtered } = filterPlayerRows({
      players: names.map((position) => player({ id: position, position })),
      query: filters(),
      broadOnly: true,
      teamNames: NO_TEAMS,
      positions: cannedPositionTable(),
      today: TODAY,
    });

    expect(filtered.map((row) => row.player.id)).toEqual(broadNames);
  });
});

describe("filterPlayerRows by a figure", () => {
  const squad = [
    player({ id: "young", dateOfBirth: "2008-01-01", overall: 55, value: 100_000 }),
    player({ id: "old", dateOfBirth: "1992-01-01", overall: 80, value: 5_000_000 }),
    player({ id: "aged", age: 25, overall: 70, value: 900_000 }),
    player({ id: "open", overall: null, value: null }),
  ];
  const result = (patch: Partial<EditorPlayerQuery>) => {
    const { filtered, leftOut } = rows(squad, patch);
    return { ids: filtered.map(({ player: p }) => p.id), leftOut };
  };

  /**
   * Given players of 18 and 34, one written as 25 by age alone, and one with no age at all
   * When an age range is asked for
   * Then those in it are listed, and the one whose age the game decides is counted as left out.
   */
  it("filters by the age the package writes and counts the one it leaves open", () => {
    expect(result({ age_min: 20, age_max: 30 })).toEqual({ ids: ["aged"], leftOut: 1 });
  });

  /**
   * Given a player with no overall
   * When a rating range is asked for
   * Then he does not match it and is counted.
   */
  it("filters by the written overall", () => {
    expect(result({ ovr_min: 60 })).toEqual({ ids: ["old", "aged"], leftOut: 1 });
    expect(result({ ovr_max: 60 })).toEqual({ ids: ["young"], leftOut: 1 });
  });

  /**
   * Given a player with no value
   * When a value range is asked for
   * Then he does not match it and is counted.
   */
  it("filters by the written value", () => {
    expect(result({ value_min: 500_000, value_max: 1_000_000 })).toEqual({
      ids: ["aged"],
      leftOut: 1,
    });
  });

  /**
   * Given a player the range would leave out for a figure he does have
   * When he also has a figure the game decides
   * Then he is not counted: the written figure already rules him out.
   */
  it("counts only those a written figure does not already rule out", () => {
    const players = [player({ id: "a", overall: 40, value: null })];

    expect(rows(players, { ovr_min: 60, value_min: 1 }).leftOut).toBe(0);
  });

  /**
   * Given a player with an attribute block and an overall beside it, which the generator never reads
   * When a rating range is asked for that the overall would answer
   * Then he is counted as left out, not listed by a figure that is not his ability.
   */
  it("does not filter by an overall the attributes override", () => {
    const players = [player({ id: "a", overall: 40, attributes: emptyAttributes() })];

    expect(rows(players, { ovr_max: 50 })).toMatchObject({ filtered: [], leftOut: 1 });
    expect(authoredOverall(players[0])).toBeNull();
    expect(authoredOverall(player({ overall: 40 }))).toBe(40);
  });

  /**
   * Given a player whose date of birth tells when it is read
   * When the list is filtered by rating and value, and then by age
   * Then the date is read only for the age: a package of 17,000 is filtered on every key press.
   */
  it("works out ages only for an age range", () => {
    let reads = 0;
    const watched = Object.defineProperty(
      player({ id: "a", overall: 70, value: 1 }),
      "dateOfBirth",
      {
        get: () => {
          reads += 1;
          return "2000-01-01";
        },
      },
    );

    rows([watched], { ovr_min: 60, value_min: 1 });
    expect(reads).toBe(0);

    rows([watched], { age_min: 20 });
    expect(reads).toBeGreaterThan(0);
  });

  /**
   * Given no range
   * When the list is read
   * Then everyone is listed and nobody counted.
   */
  it("leaves nobody out without a range", () => {
    expect(result({})).toEqual({ ids: ["young", "old", "aged", "open"], leftOut: 0 });
  });
});

describe("filterPlayerRows by value in another currency", () => {
  const pick = (code: "GBP" | "USD", symbol: string, exchange_rate: number) =>
    useSettingsStore.setState({ currency: { code, symbol, exchange_rate } });
  const values = (patch: Partial<EditorPlayerQuery>, ...written: number[]) =>
    rows(
      written.map((value) => player({ id: `v${value}`, value })),
      patch,
    ).filtered.map(({ player: p }) => p.value);

  afterEach(() =>
    useSettingsStore.setState({ currency: { code: "EUR", symbol: "€", exchange_rate: 1 } }),
  );

  /**
   * Given values of €102, €103, €104 and €105, which in pounds at the game's rate are £88, £89, £89
   *       and £90
   * When £89 is the highest and then the lowest value asked for
   * Then both players shown at £89 are in the range each time, and the one past it is not.
   */
  it("keeps every player shown at the bound, whichever end it is", () => {
    pick("GBP", "£", 0.86);

    expect(values({ value_max: 89 }, 102, 103, 104, 105)).toEqual([102, 103, 104]);
    expect(values({ value_min: 89 }, 102, 103, 104, 105)).toEqual([103, 104, 105]);
  });

  /**
   * Given a value of €119, which is $129 at the game's rate
   * When $128 is the highest value asked for, and then $129 the lowest
   * Then he is above the first and inside the second.
   */
  it("leaves out a player shown just past the bound", () => {
    pick("USD", "$", 1.08);

    expect(values({ value_max: 128 }, 119)).toEqual([]);
    expect(values({ value_min: 129 }, 119)).toEqual([119]);
  });
});

describe("ageFromBirth", () => {
  /**
   * Given a date of birth in the past, one still to come, text that is no real day, and none
   * When the age it gives is asked for
   * Then only the past one gives an age.
   */
  it("gives an age only for a real day that has passed", () => {
    expect(ageFromBirth("2000-08-02", TODAY)).toBe(25);
    for (const none of ["2030-01-01", "1990", "2025-02-30", "", null, undefined]) {
      expect(ageFromBirth(none, TODAY)).toBeNull();
    }
  });
});

describe("ageFromBirth around a birthday", () => {
  /** Given a birthday today, when the age is asked for, then the new one counts already. */
  it("counts the birthday from its own day", () => {
    expect(ageFromBirth("2000-08-01", TODAY)).toBe(26);
  });

  /** Given a birth on 29 February, when the year has none, then the age changes on 1 March. */
  it("ages a leap-day birth on 1 March in a common year", () => {
    expect(ageFromBirth("2000-02-29", "2026-02-28")).toBe(25);
    expect(ageFromBirth("2000-02-29", "2026-03-01")).toBe(26);
  });

  /** Given a birth later this year, when the age is asked for, then there is none yet. */
  it("gives no age before the birth in the same year", () => {
    expect(ageFromBirth("2026-08-02", TODAY)).toBeNull();
  });
});

describe("authoredAge", () => {
  /**
   * Given a date of birth, a written age, both, an unreadable date and nothing
   * When the age is asked for
   * Then the date wins, the age stands in, and neither gives none.
   */
  it("reads the date of birth first, then the age", () => {
    expect(authoredAge(player({ dateOfBirth: "2000-08-02" }), TODAY)).toBe(25);
    expect(authoredAge(player({ dateOfBirth: "2000-08-01", age: 40 }), TODAY)).toBe(26);
    expect(authoredAge(player({ age: 19 }), TODAY)).toBe(19);
    expect(authoredAge(player({ dateOfBirth: "not a date", age: 19 }), TODAY)).toBe(19);
    expect(authoredAge(player(), TODAY)).toBeNull();
  });

  /**
   * Given a written age beside a year alone, a day that does not exist and a day written loosely,
   *       none of which the generator reads as a date
   * When the age is asked for
   * Then it is the written one, not a birthday made up from the text.
   */
  it.each(["1990", "2025-02-30", "1990-5-7", "05/17/1990"])(
    "reads the written age when the date of birth is %s",
    (dateOfBirth) => {
      expect(authoredAge(player({ dateOfBirth, age: 19 }), TODAY)).toBe(19);
    },
  );

  /**
   * Given a written age beside a real date of birth that is still to come
   * When the age is asked for
   * Then there is none today: the generator reads the date, and never the age beside it.
   */
  it("does not let the written age stand in for a date still to come", () => {
    expect(authoredAge(player({ dateOfBirth: "2030-01-01", age: 19 }), TODAY)).toBeNull();
  });
});
