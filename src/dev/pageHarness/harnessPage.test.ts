import { describe, expect, it } from "vitest";

import {
  HARNESS_PAGES,
  HARNESS_BOARDS,
  HARNESS_OFFERS,
  HARNESS_PROFILES,
  readHarnessLanguage,
  readHarnessMatch,
  readHarnessOffer,
  readHarnessPage,
  readHarnessBoard,
  readHarnessProfile,
  readHarnessWorlds,
} from "./harnessPage";

describe("readHarnessWorlds", () => {
  /**
   * Given ?page=worlds with a library, or without one
   * When it is read
   * Then the World Editor's home is mounted with that library, a populated one by default; any other
   *      page is not the worlds page.
   */
  it("reads the World Editor's home and the library it opens on", () => {
    expect(readHarnessWorlds("?page=worlds")).toBe("populated");
    expect(readHarnessWorlds("?theme=dark&page=worlds&library=empty")).toBe("empty");
    expect(readHarnessWorlds("?page=worlds&library=nonsense")).toBe("populated");
    expect(readHarnessWorlds("?page=squad")).toBeNull();
    expect(readHarnessWorlds("?theme=dark")).toBeNull();
    expect(readHarnessPage("?page=worlds")).toBeNull();
  });
});

describe("readHarnessMatch", () => {
  /**
   * Given ?page=match with a case, or without one
   * When it is read
   * Then the live match is mounted with that case, an injured outfielder by default; any other page
   *      is not the match.
   */
  it("reads the live match and whom it loses", () => {
    expect(readHarnessMatch("?page=match")).toBe("injured");
    expect(readHarnessMatch("?theme=dark&page=match&lost=keeperSentOff")).toBe("keeperSentOff");
    expect(readHarnessMatch("?page=match&lost=nonsense")).toBe("injured");
    expect(readHarnessMatch("?page=squad")).toBeNull();
    expect(readHarnessPage("?page=match")).toBeNull();
  });
});

describe("readHarnessLanguage", () => {
  /** Given ?lang=de, then the page renders in German, the longest labels the layout check measures. */
  it("reads a shipped language", () => {
    expect(readHarnessLanguage("?page=squad&lang=de")).toBe("de");
    expect(readHarnessLanguage("?lang=pt-BR")).toBe("pt-BR");
  });

  /** Given no language, or one the game doesn't ship, then English. */
  it("falls back to English", () => {
    expect(readHarnessLanguage("?page=squad")).toBe("en");
    expect(readHarnessLanguage("?lang=klingon")).toBe("en");
  });
});

describe("readHarnessPage", () => {
  /** Given ?page=squad or ?page=home among other options, then that page is mounted. */
  it("reads a page the harness can mount", () => {
    expect(readHarnessPage("?theme=dark&page=squad")).toBe("squad");
    expect(readHarnessPage("?page=home")).toBe("home");
  });

  /** Given ?page=tactics, then the dashboard opens on the Tactics tab, the redesign's first screen. */
  it("reads the tactics page", () => {
    expect(readHarnessPage("?page=tactics")).toBe("tactics");
  });

  /** Given a Youth page link, when the harness reads it, then it selects the academy tab. */
  it("opens the youth academy from the page link", () => {
    expect(readHarnessPage("?page=youth")).toBe("youth");
    expect(HARNESS_PAGES).toMatchObject({ youth: "Youth" });
  });

  /** Given each world list's page, then the dashboard opens on that tab. */
  it("reads the world lists: players, teams, managers and staff", () => {
    expect(readHarnessPage("?page=players")).toBe("players");
    expect(readHarnessPage("?page=teams")).toBe("teams");
    expect(readHarnessPage("?page=managers")).toBe("managers");
    expect(readHarnessPage("?page=staff")).toBe("staff");
    expect(HARNESS_PAGES).toMatchObject({
      players: "Players",
      teams: "Teams",
      managers: "Managers",
      staff: "Staff",
    });
  });

  /**
   * Given ?page=tournaments
   * When it is read
   * Then the dashboard opens on the Tournaments tab
   */
  it("reads the tournaments page", () => {
    expect(readHarnessPage("?page=tournaments")).toBe("tournaments");
    expect(HARNESS_PAGES.tournaments).toBe("Tournaments");
  });

  /** Given no page, or one the harness doesn't know, then the style guide itself renders. */
  it("leaves the style guide alone otherwise", () => {
    expect(readHarnessPage("?theme=dark")).toBeNull();
    expect(readHarnessPage("?page=training")).toBeNull();
  });
});

describe("readHarnessPage: the player profile", () => {
  /** Given ?page=profile, then the dashboard opens on a player's profile (under the Players tab). */
  it("reads the profile page", () => {
    expect(readHarnessPage("?page=profile&player=rival")).toBe("profile");
    expect(HARNESS_PAGES.profile).toBe("Players");
  });
});

describe("readHarnessProfile", () => {
  /** Given each of the states the club can have of a player, then that one is read. */
  it("reads each state the profile can be in", () => {
    expect(HARNESS_PROFILES).toEqual([
      "own",
      "keeper",
      "injured",
      "loaned",
      "rival",
      "scouted",
      "unknown",
      "freeAgent",
      "retired",
    ]);
    for (const player of HARNESS_PROFILES) {
      expect(readHarnessProfile(`?page=profile&player=${player}`)).toBe(player);
    }
  });

  /** Given no player, or one the harness doesn't know, then the club's own player. */
  it("falls back to the club's own player", () => {
    expect(readHarnessProfile("?page=profile")).toBe("own");
    expect(readHarnessProfile("?page=profile&player=nobody")).toBe("own");
  });
});

describe("readHarnessBoard", () => {
  /** Given each state of the board's card, then that one is read. */
  it("reads each state the board's card can be in", () => {
    expect(HARNESS_BOARDS).toEqual([
      "fixture",
      "offCourse",
      "onCourse",
      "takeover",
      "inDebt",
      "finalWarning",
      "unjudged",
      "olderSave",
    ]);
    for (const board of HARNESS_BOARDS) {
      expect(readHarnessBoard(`?page=home&board=${board}`)).toBe(board);
    }
  });

  /** Given no board state, or one the harness doesn't know, then the generated career's own. */
  it("falls back to the generated career's board", () => {
    expect(readHarnessBoard("?page=home")).toBe("fixture");
    expect(readHarnessBoard("?page=home&board=sacked")).toBe("fixture");
  });
});

describe("readHarnessOffer", () => {
  /**
   * Given ?page=inbox and each job offer it can open on
   * When the offer is read from the address
   * Then it is that one
   */
  it("reads each job offer the inbox can open on", () => {
    expect(readHarnessPage("?page=inbox&offer=midSeason")).toBe("inbox");
    expect(HARNESS_OFFERS).toEqual(["beforeSeason", "midSeason", "noTarget"]);
    for (const offer of HARNESS_OFFERS) {
      expect(readHarnessOffer(`?page=inbox&offer=${offer}`)).toBe(offer);
    }
  });

  /**
   * Given no offer, or one the harness doesn't know
   * When the offer is read from the address
   * Then it is the one before the season
   */
  it("falls back to the offer before the season", () => {
    expect(readHarnessOffer("?page=inbox")).toBe("beforeSeason");
    expect(readHarnessOffer("?page=inbox&offer=expired")).toBe("beforeSeason");
  });
});
