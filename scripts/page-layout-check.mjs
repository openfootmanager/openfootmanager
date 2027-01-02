#!/usr/bin/env node
// Loads the dev style guide and the page harness's pages in headless Chrome at the windows,
// scales and languages that have broken layouts before, and reports any page that scrolls
// sideways, reaches past the window's right edge, asks for a command the fixture can't answer,
// or renders nothing. Round 2's layout rule: no sideways scroll at 960×640, at any UI scale. A
// harness page must not scroll down either: the app's pages scroll inside their panels.
//
//   npm run dev                              # in another terminal
//   node scripts/page-layout-check.mjs [http://localhost:1420]
//
// Exits 1 when a case fails. Not a CI gate yet: it needs Chrome and a running dev server. It also
// needs Node 22 or later, for the built-in WebSocket (the project otherwise runs on Node 18+); on an
// older Node it says so and exits rather than adding a dependency for a dev-only tool.

import { spawn } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const WINDOWS = [
  { width: 1280, height: 800, scale: "normal", lang: "en" },
  { width: 960, height: 640, scale: "normal", lang: "en" },
  // The reviewer's worst case for #956: German labels at extra-large scale in the minimum window.
  { width: 960, height: 640, scale: "xlarge", lang: "de" },
];

/** The harness's pages (HARNESS_PAGES in src/dev/pageHarness/harnessPage.ts; a test holds them equal). */
const PAGES = [
  "home",
  "squad",
  "youth",
  "players",
  "teams",
  "managers",
  "staff",
  "tactics",
  "inbox",
  "tournaments",
];

/**
 * The player profile, which looks different for each way the club can know a player (HARNESS_PROFILES
 * in the same file; a test holds them equal): measured in each, at every window.
 */
const PROFILES = [
  "own",
  "keeper",
  "injured",
  "loaned",
  "rival",
  "scouted",
  "unknown",
  "freeAgent",
  "retired",
];

/**
 * The lists whose cards draw on the shared card shell, measured in their cards view too: a card that
 * lets its contents out stretches the page, as the cards' screen-reader text did before the card
 * was positioned.
 */
const CARD_VIEWS = ["players", "squad", "teams", "youth"];
const CARD_WINDOWS = WINDOWS.filter((window) => window.scale === "normal" && window.lang === "en");

/**
 * The World Editor's home, which is a route and not a dashboard tab (`?page=worlds`): measured with
 * worlds in its library and with none, which shows the empty state.
 */
const WORLD_LIBRARIES = ["populated", "empty"];

/**
 * The live match as it loses a player (`?page=match`, HARNESS_MATCHES in harnessPage.ts; a test holds
 * them equal): the prompt over it has to fit the window, whatever is left to do about it.
 */
const MATCHES = [
  "injured",
  "injuredNoSubs",
  "sentOff",
  "keeperInjured",
  "keeperSentOff",
  "goalkeeperPicker",
];

/**
 * The Tactics table's Russian labels are wider than the other locales', so it is also measured
 * in the minimum window in Russian at both scales (#1498).
 */
const TACTICS_RUSSIAN_WINDOWS = [
  { width: 960, height: 640, scale: "normal", lang: "ru" },
  { width: 960, height: 640, scale: "xlarge", lang: "ru" },
];

/**
 * The squad list with every attribute chosen as a column, which can never all fit: the ones that do
 * not have to move into the rows' details. Also at the small scale, whose window is the widest in rem
 * of the minimum ones, and in Russian, whose labels are the longest.
 */
const SQUAD_COLUMNS_WINDOWS = [
  ...WINDOWS,
  { width: 960, height: 640, scale: "small", lang: "ru" },
  { width: 960, height: 640, scale: "large", lang: "en" },
  { width: 1280, height: 800, scale: "normal", lang: "ru" },
];

/** Every page at every window; `page: undefined` is the style guide itself. */
export const CASES = [
  ...[undefined, ...PAGES].flatMap((page) => {
    const windows = page === "tactics" ? [...WINDOWS, ...TACTICS_RUSSIAN_WINDOWS] : WINDOWS;
    return windows.map((window) => ({
      page,
      // The Tactics workbench never scrolls the page: its lineup region (the table and the pitch) has
      // to show in the frame, and its table has to fit its columns, at every window.
      ...(page === "tactics"
        ? { regionsFit: '[data-region="tactics-lineup"]', tablesFit: true }
        : {}),
      ...window,
    }));
  }),
  ...PROFILES.flatMap((player) =>
    WINDOWS.map((window) => ({ page: "profile", player, ...window })),
  ),
  ...WORLD_LIBRARIES.flatMap((library) =>
    WINDOWS.map((window) => ({ page: "worlds", library, tablesFit: true, ...window })),
  ),
  ...MATCHES.flatMap((lost) =>
    WINDOWS.map((window) => ({
      page: "match",
      lost,
      regionsFit: '[role="alertdialog"]',
      ...window,
    })),
  ),
  ...SQUAD_COLUMNS_WINDOWS.map((window) => ({
    page: "squad",
    columns: "all",
    tablesFit: true,
    ...window,
  })),
  ...CARD_VIEWS.flatMap((page) =>
    CARD_WINDOWS.map((window) => ({ page, view: "cards", ...window })),
  ),
];

/** Why this Node can't run the check, or null when it can. */
export function nodeProblem(webSocket, version) {
  return typeof webSocket === "function"
    ? null
    : `page-layout-check needs Node 22 or later for the built-in WebSocket; you have ${version}`;
}

/**
 * The faces the app bundles (App.css's @fontsource imports and its Cyrillic @font-face blocks; a
 * test holds the two equal). A width measured while one of them hadn't loaded is the width of
 * whatever system font stood in, which is why two machines got different numbers: so every case
 * first loads each of these, and fails if one doesn't.
 *
 * A face scoped by `unicode-range` (the Cyrillic ones) only loads for text in its range, so its
 * entry names a `script` and a `sample` in it; the Latin faces are loaded with the default sample.
 */
export const REQUIRED_FACES = [
  ...[400, 500, 600, 700].map((weight) => ({ family: "Inter", weight })),
  ...[600, 700].map((weight) => ({ family: "Barlow Condensed", weight })),
  ...[400, 500, 600, 700].map((weight) => ({
    family: "Inter",
    weight,
    script: "cyrillic",
    sample: "Яё",
  })),
  ...[400, 500, 600, 700].map((weight) => ({
    family: "Inter",
    weight,
    script: "cyrillic-ext",
    sample: "Ѡ",
  })),
  ...[600, 700].map((weight) => ({
    family: "Fira Sans Extra Condensed",
    weight,
    script: "cyrillic",
    sample: "Яё",
  })),
];

/** A folded header still names its attribute, even when only the details show it. */
export function collectTableHeaders(doc) {
  return [...doc.querySelectorAll("table[aria-label]")]
    .filter((table) => table.clientHeight > 0)
    .map((table) => ({
      label: table.getAttribute("aria-label"),
      headers: [...table.querySelectorAll("thead th[aria-label]")].map((header) =>
        header.getAttribute("aria-label"),
      ),
    }));
}

function squadColumnProblems(lang, tables) {
  // The expectation comes from the case, independent of the URL the browser actually received.
  const locales = join(dirname(fileURLToPath(import.meta.url)), "../src/i18n/locales");
  const { squad, common } = JSON.parse(readFileSync(join(locales, `${lang}.json`), "utf8"));
  const [before, after] = squad.title.split("{{team}}");
  const roster = tables.find(({ label }) => label.startsWith(before) && label.endsWith(after));
  if (!roster) return ["no visible squad table"];
  const missing = Object.values(common.attributes).filter((name) => !roster.headers.includes(name));
  return missing.length ? [`missing squad columns: ${missing.join(", ")}`] : [];
}

/** What is wrong with one measured case; empty when it passes. */
export function judge({
  page,
  columns,
  lang,
  tableHeaders = [],
  scrollWidth,
  innerWidth,
  scrollHeight,
  innerHeight,
  unanswered,
  pastEdge,
  belowTheFold = [],
  tablesFit = false,
  tablesScroll = [],
  regionsFit = false,
  regionsOverflow = [],
  regionsMissing = false,
  rendered,
  faces,
}) {
  const problems = [];
  // The weight asked for, not just any: the browser stands the nearest weight it has in for one it
  // lacks, and a 600 drawn in place of a 700 has other widths.
  for (const { family, weight, script, loadedWeights } of faces) {
    if (!loadedWeights.includes(String(weight)))
      problems.push(
        `font not loaded: ${family} ${weight}${script ? ` ${script}` : ""} (a system fallback drew it)`,
      );
  }
  if (scrollWidth > innerWidth) {
    problems.push(`the page scrolls sideways (${scrollWidth} > ${innerWidth})`);
  }
  // The style guide is a long document; a harness page is the app, whose panels do the scrolling.
  if (page && scrollHeight > innerHeight) {
    problems.push(`the page scrolls down (${scrollHeight} > ${innerHeight})`);
  }
  if (pastEdge.length > 0) problems.push(`past the right edge: ${pastEdge.join(", ")}`);
  if (belowTheFold.length > 0) {
    problems.push(`below the bottom edge of the window: ${belowTheFold.join(", ")}`);
  }
  if (regionsFit && regionsOverflow.length > 0) {
    problems.push(`a region scrolls down inside the page: ${regionsOverflow.join(", ")}`);
  }
  if (regionsFit && regionsMissing) {
    problems.push("no visible region on the page matches the case's fit selector");
  }
  if (columns === "all") problems.push(...squadColumnProblems(lang, tableHeaders));
  if (tablesFit && tablesScroll.length > 0) {
    problems.push(`table scrolls sideways inside its container: ${tablesScroll.join(", ")}`);
  }
  if (unanswered.length > 0) problems.push(`unanswered commands: ${unanswered.join(", ")}`);
  if (!rendered) problems.push("nothing rendered");
  return problems;
}

/**
 * Loads each face and reports the weights it loaded at. Runs in the page (its source is sent
 * there), on `document.fonts`. `load()` resolves to the faces it loaded: none means no bundled face
 * matched, and a system font drew that text (`check()` can't tell: it answers true for a family it
 * has never heard of). A request that errors (the dev server refusing the font file) is a face that
 * didn't load, so the case names it instead of the error ending the run. The sample includes German
 * letters, the check's longest labels.
 */
export async function loadFaces(fonts, faces) {
  // Whether a loaded face is the one scoped to the sample's script, and not an unscoped face of the
  // same family that also covers it (a rangeless import claims every character, so `load()` returns
  // it for Cyrillic text too and would vouch for a Cyrillic face that did not match). It lives in
  // here because this function's source is what is sent to the page.
  const scopedTo = (face, sample) => {
    const range = String(face.unicodeRange ?? "")
      .replace(/\s/g, "")
      .toUpperCase();
    if (range === "" || range === "U+0-10FFFF") return false;
    const point = sample.codePointAt(0);
    return range.split(",").some((part) => {
      const [low, high = low] = part
        .replace(/^U\+/, "")
        .split("-")
        .map((hex) => Number.parseInt(hex, 16));
      return point >= low && point <= high;
    });
  };
  return Promise.all(
    faces.map(async ({ family, weight, script, sample }) => {
      const loaded = await fonts
        .load(`${weight} 16px "${family}"`, sample ?? "Aa ÄÖÜß")
        .catch(() => []);
      const ofScript = script ? loaded.filter((face) => scopedTo(face, sample)) : loaded;
      return {
        family,
        weight,
        ...(script ? { script } : {}),
        loadedWeights: ofScript.map((face) => face.weight),
      };
    }),
  );
}

/**
 * The regions of the page that scroll down, and the verdict on the ones a case asks to fit. Runs in
 * the page (its source is sent there), so it reaches nothing but its arguments.
 *
 * `all` lists every scrolling descendant of `<main>`, for diagnostics: a component may scroll (a
 * roster in its own box). `overflow` lists only the regions matching `fitSelector` that hold more
 * than they show: the page's workspace, which the document's own height never reveals (the
 * dashboard keeps the document the window's height and scrolls inside). `missing` is a selector that
 * matches nothing on the page. Each is named by a selector that identifies it (`nav[aria-label="..."]`
 * for a labelled region, else its tag and first classes, escaped), with its scroll height against its
 * visible height.
 */
export function collectRegions(doc, styleOf, fitSelector) {
  // CSS.escape lives in the page; a stand-in escapes what a selector needs where it does not exist.
  const escapeCss = (text) =>
    typeof CSS !== "undefined" && CSS.escape ? CSS.escape(text) : text.replace(/[^\w-]/g, "\\$&");
  // A name that can be pasted into the page: an attribute selector for a labelled region, else its
  // tag and first classes, escaped.
  const selectorOf = (element) => {
    const tag = element.tagName.toLowerCase();
    const label = element.getAttribute("aria-label");
    if (label) return `${tag}[aria-label="${label.replace(/["\\]/g, "\\$&")}"]`;
    return (
      tag +
      [...element.classList]
        .slice(0, 2)
        .map((name) => `.${escapeCss(name)}`)
        .join("")
    );
  };
  const describe = (element) =>
    `${selectorOf(element)} (${element.scrollHeight} > ${element.clientHeight})`;
  const holdsMore = (element) => element.scrollHeight > element.clientHeight + 1;
  const all = [...doc.querySelectorAll("main *")]
    .filter((element) => {
      const overflowY = styleOf(element).overflowY;
      return (overflowY === "auto" || overflowY === "scroll") && holdsMore(element);
    })
    .map(describe);
  // A region with no height (display: none, or squeezed to nothing) is not on the screen: it cannot
  // pass for fitting because it has nothing to overflow.
  const targets = fitSelector
    ? [...doc.querySelectorAll(fitSelector)].filter((element) => element.clientHeight > 0)
    : [];
  return {
    all,
    overflow: targets.filter(holdsMore).map(describe),
    missing: Boolean(fitSelector) && targets.length === 0,
  };
}

/** The measurement the page runs for a case; `fitSelector` is the region the case asks to fit. */
const measureExpression = (fitSelector) => `(async () => {
  await new Promise((resolve) => setTimeout(resolve, 2500));
  const faces = await (${loadFaces.toString()})(document.fonts, ${JSON.stringify(REQUIRED_FACES)});
  await document.fonts.ready;
  const harness = window.__pageHarness;
  const regions = (${collectRegions.toString()})(document, getComputedStyle, ${JSON.stringify(fitSelector ?? null)});
  return JSON.stringify({
    faces,
    loadedFaces: [...new Set([...document.fonts].filter((face) => face.status === "loaded").map((face) => face.family + " " + face.weight))],
    userAgent: navigator.userAgent,
    devicePixelRatio: window.devicePixelRatio,
    scrollWidth: document.documentElement.scrollWidth,
    innerWidth: window.innerWidth,
    scrollHeight: document.documentElement.scrollHeight,
    innerHeight: window.innerHeight,
    unanswered: harness ? harness.unanswered : [],
    pastEdge: harness ? harness.pastEdge() : [],
    belowTheFold: [...document.querySelectorAll("[data-keep-in-window]")]
      .filter((element) => element.getBoundingClientRect().bottom > window.innerHeight)
      .map((element) => (element.textContent ?? "").trim()),
    regionsScroll: regions.all,
    regionsOverflow: regions.overflow,
    regionsMissing: regions.missing,
    tableHeaders: (${collectTableHeaders.toString()})(document),
    // A table whose container scrolls sideways: the page's own width never shows it.
    tablesScroll: [...document.querySelectorAll("table")]
      .filter((table) => {
        let box = table.parentElement;
        while (box && getComputedStyle(box).overflowX !== "auto" && getComputedStyle(box).overflowX !== "scroll") box = box.parentElement;
        return box !== null && box.scrollWidth > box.clientWidth + 1;
      })
      .map((table) => table.getAttribute("aria-label") ?? "a table"),
    rendered: (document.getElementById("root")?.childElementCount ?? 0) > 0,
  });
})()`;

export function caseUrl(base, { page, player, view, columns, library, lost, scale, lang }) {
  const query = new URLSearchParams({ theme: "light", scale, lang });
  if (page) query.set("page", page);
  if (player) query.set("player", player);
  if (view) query.set("view", view);
  if (columns) query.set("columns", columns);
  if (library) query.set("library", library);
  if (lost) query.set("lost", lost);
  return `${base}/style-guide.html?${query}`;
}

/**
 * The page's DevTools socket. Chrome was asked for any free port (0) and writes the one it took to
 * DevToolsActivePort in its profile, so two runs at once never collide on a fixed port.
 */
async function devtools(profile, chrome) {
  const portFile = join(profile, "DevToolsActivePort");
  for (let attempt = 0; attempt < 75; attempt += 1) {
    if (chrome.startError) throw chrome.startError;
    if (chrome.exitCode !== null) throw new Error(`Chrome exited (${chrome.exitCode}) on start`);
    if (existsSync(portFile)) {
      const [port] = readFileSync(portFile, "utf-8").split("\n");
      try {
        const targets = await (await fetch(`http://127.0.0.1:${port}/json`)).json();
        const page = targets.find((target) => target.type === "page");
        if (page) return page.webSocketDebuggerUrl;
      } catch (error) {
        // The port file can appear a moment before the endpoint answers: say so, then retry.
        console.error(`waiting for Chrome's DevTools: ${error.message}`);
      }
    }
    await new Promise((resolve) => setTimeout(resolve, 200));
  }
  throw new Error("Chrome's DevTools endpoint never came up");
}

/** Stops Chrome's whole process group; one that has already gone is not an error. */
function stopChrome(chrome) {
  try {
    process.kill(-chrome.pid);
  } catch (error) {
    if (error.code !== "ESRCH") throw error;
  }
}

function connect(url) {
  const socket = new WebSocket(url);
  let nextId = 0;
  const pending = new Map();
  socket.addEventListener("message", (event) => {
    const reply = JSON.parse(event.data);
    pending.get(reply.id)?.(reply);
    pending.delete(reply.id);
  });
  const call = (method, params = {}) =>
    new Promise((resolve) => {
      nextId += 1;
      pending.set(nextId, resolve);
      socket.send(JSON.stringify({ id: nextId, method, params }));
    });
  return new Promise((resolve) => socket.addEventListener("open", () => resolve({ socket, call })));
}

/**
 * The region a case asks to fit: `regionsFit: true` is the dashboard's workspace (the element marked
 * `data-workspace`); a string is a CSS selector for the case's own region (a tab's main surface).
 */
function fitSelectorOf(testCase) {
  if (testCase.regionsFit === true) return "[data-workspace]";
  return testCase.regionsFit || null;
}

async function measure(call, base, testCase) {
  await call("Emulation.setDeviceMetricsOverride", {
    width: testCase.width,
    height: testCase.height,
    deviceScaleFactor: 1,
    mobile: false,
  });
  await call("Page.navigate", { url: caseUrl(base, testCase) });
  await new Promise((resolve) => setTimeout(resolve, 3000));
  const reply = await call("Runtime.evaluate", {
    expression: measureExpression(fitSelectorOf(testCase)),
    awaitPromise: true,
    returnByValue: true,
  });
  return JSON.parse(reply.result.result.value);
}

async function main(base) {
  const profile = mkdtempSync(join(tmpdir(), "page-layout-check-"));
  const chrome = spawn(
    "google-chrome",
    [
      "--headless=new",
      "--disable-gpu",
      "--no-sandbox",
      "--remote-debugging-port=0",
      // Pinned so a width doesn't depend on the machine: no hinting (it rounds glyph advances to the
      // pixel grid, and machines hint differently), and one device pixel per CSS pixel.
      "--font-render-hinting=none",
      "--force-device-scale-factor=1",
      `--user-data-dir=${profile}`,
      "about:blank",
    ],
    // Its own process group, so stopping it also stops the helper processes that write the profile.
    { stdio: "ignore", detached: true },
  );
  // Listen at once: a failed start (no google-chrome on PATH) is reported, not thrown unhandled.
  const exited = new Promise((resolve) => chrome.once("exit", resolve));
  chrome.once("error", (error) => {
    chrome.startError = error;
  });
  let failed = 0;
  try {
    const { socket, call } = await connect(await devtools(profile, chrome));
    for (const [index, testCase] of CASES.entries()) {
      const measured = await measure(call, base, testCase);
      if (index === 0) {
        // What the numbers were measured with, so two runs can be compared.
        console.log(`browser: ${measured.userAgent}`);
        console.log(`device pixel ratio: ${measured.devicePixelRatio}`);
        console.log(`fonts loaded: ${measured.loadedFaces.join(", ")}`);
      }
      const problems = judge({ ...testCase, ...measured });
      const label = `${testCase.page ?? "style guide"}${testCase.player ? ` (${testCase.player})` : ""}${testCase.view ? ` (${testCase.view})` : ""}${testCase.columns ? " (all columns)" : ""} ${testCase.width}×${testCase.height} ${testCase.scale} ${testCase.lang}`;
      console.log(
        `${problems.length === 0 ? "ok  " : "FAIL"} ${label}${problems.length ? `: ${problems.join("; ")}` : ""}`,
      );
      // What scrolls inside the page where no case asked it not to: a list's panel scrolls by design,
      // and the redesign's Tactics screen must not; the run shows which pages do, without failing them.
      if (!testCase.regionsFit && measured.regionsScroll?.length > 0) {
        console.log(`     scrolls inside: ${measured.regionsScroll.join(", ")}`);
      }
      if (problems.length > 0) failed += 1;
    }
    socket.close();
  } finally {
    if (chrome.pid !== undefined && chrome.exitCode === null) {
      stopChrome(chrome);
      await exited;
    }
    rmSync(profile, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
  }
  console.log(`${CASES.length - failed} of ${CASES.length} cases pass`);
  process.exitCode = failed > 0 ? 1 : 0;
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? "").href) {
  const problem = nodeProblem(globalThis.WebSocket, process.version);
  if (problem) {
    console.error(problem);
    process.exit(1);
  }
  await main(process.argv[2] ?? "http://localhost:1420");
}
