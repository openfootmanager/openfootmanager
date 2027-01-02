// @vitest-environment node
import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import {
  HARNESS_MATCHES,
  HARNESS_PAGES,
  HARNESS_PROFILES,
  HARNESS_WORLD_LIBRARIES as WORLD_LIBRARIES,
} from "../src/dev/pageHarness/harnessPage";
import { readStyleGuideOptions } from "../src/dev/styleGuide/styleGuideOptions";
import {
  CASES,
  caseUrl,
  judge,
  loadFaces,
  nodeProblem,
  REQUIRED_FACES,
} from "./page-layout-check.mjs";

describe("the Node check", () => {
  /** Given a Node without the built-in WebSocket (before 22), then the check says why it can't run. */
  it("names the Node version it needs", () => {
    expect(nodeProblem(undefined, "v18.19.0")).toBe(
      "page-layout-check needs Node 22 or later for the built-in WebSocket; you have v18.19.0",
    );
  });

  /** Given Node 22 or later, then there is nothing to say. */
  it("accepts a Node with the built-in WebSocket", () => {
    expect(nodeProblem(class {}, "v22.22.2")).toBeNull();
  });
});

const clean = {
  scrollWidth: 960,
  innerWidth: 960,
  scrollHeight: 640,
  innerHeight: 640,
  unanswered: [],
  pastEdge: [],
  rendered: true,
  faces: [{ family: "Inter", weight: 400, loadedWeights: ["400"] }],
};

describe("the fonts it measures with", () => {
  /**
   * Given a page where a bundled face didn't load (the browser drew that text in a system font)
   * When the case is judged
   * Then it fails, naming the face: a width measured in a fallback font isn't the app's width, and
   * two machines with different fallbacks would disagree.
   */
  it("fails a case measured without a bundled face", () => {
    expect(
      judge({
        ...clean,
        faces: [
          { family: "Inter", weight: 400, loadedWeights: ["400"] },
          { family: "Barlow Condensed", weight: 700, loadedWeights: [] },
        ],
      }),
    ).toEqual(["font not loaded: Barlow Condensed 700 (a system fallback drew it)"]);
  });

  /**
   * Given a family whose requested weight is missing, but another of its weights loaded in its
   * place (the browser picks the nearest weight it has)
   * When the case is judged
   * Then it fails too: a 600 drawn in place of a 700 has other widths.
   */
  it("fails a case where another weight stood in for the one asked for", () => {
    expect(
      judge({
        ...clean,
        faces: [{ family: "Barlow Condensed", weight: 700, loadedWeights: ["600"] }],
      }),
    ).toEqual(["font not loaded: Barlow Condensed 700 (a system fallback drew it)"]);
  });

  /**
   * Given a font request that errors (the dev server refuses the font file, as Vite does for a
   * node_modules outside its allowed folders)
   * When the faces are loaded
   * Then each is reported as not loaded, so the case fails naming it, rather than the error ending
   * the run with nothing said.
   */
  it("reports a face whose request errors as not loaded", async () => {
    const refusing = { load: () => Promise.reject(new Error("403")) };
    const faces = await loadFaces(refusing, REQUIRED_FACES.slice(0, 2));
    expect(faces).toEqual([
      { ...REQUIRED_FACES[0], loadedWeights: [] },
      { ...REQUIRED_FACES[1], loadedWeights: [] },
    ]);
    expect(judge({ ...clean, faces })).toEqual([
      `font not loaded: Inter 400 (a system fallback drew it)`,
      `font not loaded: Inter 500 (a system fallback drew it)`,
    ]);
  });

  /** Given faces that load, then each reports the weights it loaded at. */
  it("reports the weights each face loaded at", async () => {
    const serving = { load: (font) => Promise.resolve([{ weight: font.split(" ")[0] }]) };
    expect(await loadFaces(serving, [{ family: "Inter", weight: 600 }])).toEqual([
      { family: "Inter", weight: 600, loadedWeights: ["600"] },
    ]);
  });

  /**
   * Given the faces App.css bundles (its @fontsource imports)
   * When the check lists the faces it requires
   * Then they are the same families at the same weights, so a face added to the app is checked too.
   */
  it("requires exactly the faces the app bundles", () => {
    const css = readFileSync(new URL("../src/App.css", import.meta.url), "utf-8");
    // The Latin faces are @fontsource imports (no script: latin and latin-ext load by the default
    // sample); the Cyrillic ones are @font-face blocks, named by the file they load.
    const imported = [
      ...css.matchAll(/@import "@fontsource\/([a-z-]+)\/[a-z-]+-(\d+)\.css";/g),
    ].map(([, slug, weight]) => `${slug} ${weight}`);
    const declared = [...css.matchAll(/@font-face\s*\{[^}]*\}/g)].map(([block]) => {
      const [, slug, script, weight] =
        block.match(/files\/([a-z-]+?)-(cyrillic(?:-ext)?)-(\d+)-normal\.woff2/) ?? [];
      return `${slug.replace(/-cyrillic$/, "")} ${weight} ${script}`;
    });
    const bundled = new Set([...imported, ...declared]);
    const required = new Set(
      REQUIRED_FACES.map(
        ({ family, weight, script }) =>
          `${family.toLowerCase().replaceAll(" ", "-")} ${weight}${script ? ` ${script}` : ""}`,
      ),
    );
    expect(bundled.size).toBeGreaterThan(0);
    expect(required).toEqual(bundled);
  });

  /**
   * Given a face scoped by unicode-range (the Cyrillic ones)
   * When the faces are loaded
   * Then it is asked for with a sample in its range, because a face only loads for text it covers,
   * and a Latin sample would report it unloaded.
   */
  it("loads a scoped face with a sample in its script", async () => {
    const asked = [];
    const recording = {
      load: (font, text) => {
        asked.push([font, text]);
        return Promise.resolve([{ weight: font.split(" ")[0] }]);
      },
    };
    await loadFaces(recording, [
      { family: "Inter", weight: 400 },
      { family: "Inter", weight: 400, script: "cyrillic", sample: "Яё" },
    ]);
    expect(asked).toEqual([
      ['400 16px "Inter"', "Aa ÄÖÜß"],
      ['400 16px "Inter"', "Яё"],
    ]);
  });

  /**
   * Given a Cyrillic face whose range does not cover the sample, so that only an unscoped Inter face
   * (one claiming every character) comes back from the load
   * When the faces are loaded
   * Then the Cyrillic face is reported as not loaded: the unscoped face's weight is not proof of it.
   */
  it("does not take an unscoped face of the same family for the scoped one", async () => {
    const fallbackOnly = {
      load: (font) => Promise.resolve([{ weight: font.split(" ")[0], unicodeRange: "U+0-10FFFF" }]),
    };
    const scoped = { family: "Inter", weight: 400, script: "cyrillic", sample: "Яё" };
    const reported = { family: "Inter", weight: 400, script: "cyrillic" };
    expect(await loadFaces(fallbackOnly, [scoped])).toEqual([{ ...reported, loadedWeights: [] }]);

    const covering = {
      load: (font) =>
        Promise.resolve([
          {
            weight: font.split(" ")[0],
            unicodeRange: "U+301,U+400-45F,U+490-491,U+4B0-4B1,U+2116",
          },
        ]),
    };
    expect(await loadFaces(covering, [scoped])).toEqual([{ ...reported, loadedWeights: ["400"] }]);
  });

  /** Given a Cyrillic face that did not load, then the case names its script. */
  it("names the script of a scoped face that did not load", () => {
    expect(
      judge({
        ...clean,
        faces: [
          {
            family: "Fira Sans Extra Condensed",
            weight: 700,
            script: "cyrillic",
            loadedWeights: [],
          },
        ],
      }),
    ).toEqual([
      "font not loaded: Fira Sans Extra Condensed 700 cyrillic (a system fallback drew it)",
    ]);
  });
});

describe("page layout check", () => {
  /** Given a page that fits, answered every command and rendered, then it passes with no problems. */
  it("passes a page that fits", () => {
    expect(judge(clean)).toEqual([]);
  });

  /** Given a page wider than the window, then it fails: the page scrolls sideways. */
  it("fails a page that scrolls sideways", () => {
    expect(judge({ ...clean, scrollWidth: 1003 })).toEqual([
      "the page scrolls sideways (1003 > 960)",
    ]);
  });

  /**
   * Given a harness page taller than the window (a card's screen-reader-only text escaping the
   * card stretched the Teams page to 852px at 1280×800)
   * When the case is judged
   * Then it fails: the app's pages scroll inside their panels, never the whole window.
   */
  it("fails a harness page that scrolls down", () => {
    expect(judge({ ...clean, page: "players", scrollHeight: 852 })).toEqual([
      "the page scrolls down (852 > 640)",
    ]);
  });

  /** Given the style guide, a long document, taller than the window, then that is no problem. */
  it("lets the style guide scroll down", () => {
    expect(judge({ ...clean, page: undefined, scrollHeight: 4200 })).toEqual([]);
  });

  /**
   * Given the lists that use the shared player or team cards
   * When the layout cases are collected
   * Then each list is measured in card view at the desktop and minimum window sizes.
   */
  it("measures the card views of Players, Squad, Teams and Youth", () => {
    const cards = CASES.filter((c) => c.view === "cards").map(
      (c) => `${c.page} ${c.width}×${c.height}`,
    );
    expect(cards.sort()).toEqual(
      [
        "players 1280×800",
        "players 960×640",
        "squad 1280×800",
        "squad 960×640",
        "teams 1280×800",
        "teams 960×640",
        "youth 1280×800",
        "youth 960×640",
      ].sort(),
    );
  });

  /** Given elements past the right edge, then each is named. */
  it("names what reaches past the edge", () => {
    expect(judge({ ...clean, pastEdge: ["table", "button"] })).toEqual([
      "past the right edge: table, button",
    ]);
  });

  /**
   * Given a control the page marks as one that must stay in the window (the way back out) and that
   * sits below the fold, then it is named: scrolling a sidebar to find "Back" is a trap.
   */
  it("names a control that must stay in the window and is below it", () => {
    expect(judge({ ...clean, belowTheFold: ["Back to main menu"] })).toEqual([
      "below the bottom edge of the window: Back to main menu",
    ]);
  });

  /**
   * Given a case that asks its tables to fit (the World Editor's home: its row buttons are the way
   *       in, and a button scrolled out of the table's view is a way in lost), and a table that
   *       scrolls sideways inside its container
   * Then it is named; a case that does not ask (a wide data table may scroll) is not judged by it.
   */
  it("names a table that scrolls sideways when the case asks its tables to fit", () => {
    expect(judge({ ...clean, tablesFit: true, tablesScroll: ["Your worlds"] })).toEqual([
      "table scrolls sideways inside its container: Your worlds",
    ]);
    expect(judge({ ...clean, tablesScroll: ["Your worlds"] })).toEqual([]);
  });

  /**
   * Given a case that asks its region to fit, and a measurement that found the region holding more
   *       than it shows
   * When the case is judged
   * Then the region is named with its heights. (How it is measured is tested through the collector,
   *      in page-layout-check.regions.test.mjs.)
   */
  it("names a region that overflows when the case asks it to fit", () => {
    expect(judge({ ...clean, regionsFit: true, regionsOverflow: ["div (1180 > 640)"] })).toEqual([
      "a region scrolls down inside the page: div (1180 > 640)",
    ]);
  });

  /**
   * Given a case that asks its region to fit, and a measurement that found no such region on the page
   * When the case is judged
   * Then it fails saying so, rather than passing because there was nothing to measure.
   */
  it("fails a case whose region is missing from the page", () => {
    expect(judge({ ...clean, regionsFit: true, regionsMissing: true })).toEqual([
      "no visible region on the page matches the case's fit selector",
    ]);
  });

  /**
   * Given a case that does not ask its region to fit, and a measurement with an overflowing region and
   *       a missing one
   * When the case is judged
   * Then it passes: a list that scrolls in its panel is not judged by the gate.
   */
  it("does not judge a case that does not ask its region to fit", () => {
    expect(
      judge({ ...clean, regionsOverflow: ["div (1180 > 640)"], regionsMissing: true }),
    ).toEqual([]);
  });

  /**
   * Given a case that asks its region to fit, and a measurement of a region that fits
   * When the case is judged
   * Then it passes.
   */
  it("passes a case whose region fits", () => {
    expect(judge({ ...clean, regionsFit: true, regionsOverflow: [] })).toEqual([]);
  });

  /** Given a command the fixture didn't answer, or a page that never rendered, then it fails. */
  it("fails an unanswered command or a blank page", () => {
    expect(judge({ ...clean, unanswered: ["get_inbox"], rendered: false })).toEqual([
      "unanswered commands: get_inbox",
      "nothing rendered",
    ]);
  });

  /**
   * Given the cases, then they include the reviewer's worst case for #956 (German, extra large,
   * 960×640) on the style guide's long toolbar and on every harness page.
   */
  it("covers German at extra large in the minimum window", () => {
    const worst = CASES.filter(
      (c) => c.lang === "de" && c.scale === "xlarge" && c.width === 960 && c.height === 640,
    );
    const profiles = HARNESS_PROFILES.map(() => "profile");
    expect(worst.map((c) => c.page ?? "style guide").sort()).toEqual(
      [
        ...Object.keys(HARNESS_PAGES).filter((page) => page !== "profile"),
        ...profiles,
        // Once more, with every attribute as a column.
        "squad",
        ...WORLD_LIBRARIES.map(() => "worlds"),
        ...HARNESS_MATCHES.map(() => "match"),
        "style guide",
      ].sort(),
    );
  });

  /**
   * Given the prompt over a live match that has lost a player
   * When the cases are listed
   * Then each of the harness's matches is measured at every window, and its prompt has to fit.
   */
  it("judges the prompt of every match at every window", () => {
    const matches = CASES.filter((c) => c.page === "match");
    expect([...new Set(matches.map((c) => c.lost))]).toEqual([...HARNESS_MATCHES]);
    expect(matches).toHaveLength(HARNESS_MATCHES.length * 3);
    for (const testCase of matches) expect(testCase.regionsFit).toBe('[role="alertdialog"]');
    const [first] = matches;
    expect(caseUrl("", first)).toContain(`lost=${first.lost}`);
  });

  /**
   * Given the Tactics workbench, which never scrolls the page
   * When the cases are listed
   * Then every window judges its lineup region (the table and the pitch) and its table's columns,
   * so a layout that squeezes the lineup to a sliver fails here
   */
  it("judges the Tactics lineup region and its table at every window", () => {
    const tactics = CASES.filter((c) => c.page === "tactics");
    expect(tactics.length).toBeGreaterThan(0);
    for (const testCase of tactics) {
      expect(testCase.regionsFit).toBe('[data-region="tactics-lineup"]');
      expect(testCase.tablesFit).toBe(true);
    }
  });

  /**
   * Given the Tactics table's wider Russian labels
   * When the cases are listed
   * Then Russian is measured in the minimum window at normal and extra-large scale, so a table
   *      that does not fit there fails here (#1498)
   */
  it("measures the Tactics table in Russian at the minimum window", () => {
    const ru = CASES.filter((c) => c.page === "tactics" && c.lang === "ru").map(
      (c) => `${c.width}×${c.height} ${c.scale}`,
    );
    expect(ru.sort()).toEqual(["960×640 normal", "960×640 xlarge"].sort());
  });

  /**
   * Given the squad list with every attribute chosen as a column
   * When the cases are listed
   * Then its table has to fit at the minimum window at every scale.
   */
  it("judges the squad table with every attribute column", () => {
    const squad = CASES.filter((c) => c.page === "squad" && c.columns === "all");
    expect(squad.every((c) => c.tablesFit)).toBe(true);
    const minimum = squad.filter((c) => c.width === 960 && c.height === 640).map((c) => c.scale);
    expect(minimum.sort()).toEqual(["large", "normal", "small", "xlarge"]);
  });

  /** Given all columns, when the harness reads the case URL, then it selects every attribute. */
  it("passes the column choice through the layout check URL", () => {
    const squad = CASES.find((testCase) => testCase.page === "squad" && testCase.columns === "all");
    const url = new URL(caseUrl("http://localhost:1420", squad));
    expect(readStyleGuideOptions(url.search).squadColumns).toHaveLength(19);
  });

  /**
   * Given the player profile, which looks different for each state the club's knowledge of a player
   * can be in (its own, a rival, a scouted player, an unknown one, a retired one)
   * When the cases are listed
   * Then each state is measured at every window, so a state with a longer layout cannot hide
   */
  it("measures each state of the player profile at every window", () => {
    const profile = CASES.filter((c) => c.page === "profile").map(
      (c) => `${c.player} ${c.width}×${c.height} ${c.scale} ${c.lang}`,
    );
    const windows = CASES.filter((c) => c.page === "home").map(
      (c) => `${c.width}×${c.height} ${c.scale} ${c.lang}`,
    );
    expect(profile.sort()).toEqual(
      HARNESS_PROFILES.flatMap((player) => windows.map((window) => `${player} ${window}`)).sort(),
    );
  });
});
