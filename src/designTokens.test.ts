import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { contrastRatio } from "./lib/colorContrast";
import { kitWashScale } from "./lib/kitStyle";

import { gameState } from "./dev/pageHarness/fixture.generated";

// Paths are relative to the Vitest root (the repository root); `new URL(..., import.meta.url)`
// throws under jsdom.
const appCss = readFileSync("src/App.css", "utf-8");

/** The kit primaries the world generator hands out, read from the shipped definitions. */
const SHIPPED_PALETTE: string[] = (
  JSON.parse(readFileSync("src-tauri/crates/ofm_core/data/default_nations.json", "utf-8")) as {
    colorPalette: { primary: string }[];
  }
).colorPalette.map((colours) => colours.primary);

/** Kits at the edges of what kitStyle accepts (any six-digit hex): a modded club can be any. */
const BOUNDARY_KITS = [
  "#ffffff",
  "#ffff00",
  "#00ff00",
  "#00ffff",
  "#ff8000",
  "#ff3030",
  "#808080",
  "#000000",
  "#0000ff",
  // The approved mock's green, just under the full-wash threshold: it takes the whole share.
  "#16a34a",
];

/**
 * The custom properties declared in the one block whose line reads exactly `selector {`. A selector
 * that opens no block, or more than one, fails loudly instead of reading the wrong block.
 */
function declarationsIn(selector: string): Map<string, string> {
  const escaped = selector.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  const openings = [...appCss.matchAll(new RegExp(`^[ \\t]*${escaped} \\{$`, "gm"))];
  if (openings.length !== 1) {
    throw new Error(`Expected one "${selector} {" block in App.css, found ${openings.length}`);
  }
  const start = openings[0].index ?? 0;
  const body = appCss.slice(appCss.indexOf("{", start) + 1, appCss.indexOf("}", start));
  const declarations = new Map<string, string>();
  for (const match of body.matchAll(/(--[\w-]+)\s*:\s*([^;]+);/g)) {
    declarations.set(match[1], match[2].trim());
  }
  return declarations;
}

const theme = declarationsIn("@theme");
const dark = declarationsIn(".dark");
const highContrast = declarationsIn(".high-contrast");
const highContrastDark = declarationsIn(".high-contrast.dark");
const compact = declarationsIn(".density-compact");

type Rgba = [number, number, number, number];

function parseColour(value: string): Rgba {
  const hex = value.match(/^#([0-9a-f]{6})$/i);
  if (hex) {
    const n = Number.parseInt(hex[1], 16);
    return [(n >> 16) & 255, (n >> 8) & 255, n & 255, 1];
  }
  const rgb = value.match(/^rgb\(\s*(\d+)\s+(\d+)\s+(\d+)\s*(?:\/\s*([\d.]+))?\s*\)$/);
  if (rgb) return [Number(rgb[1]), Number(rgb[2]), Number(rgb[3]), rgb[4] ? Number(rgb[4]) : 1];
  throw new Error(`Not a colour this test understands: ${value}`);
}

/** A translucent colour as it actually appears over an opaque one. */
function over(top: Rgba, bottom: Rgba): Rgba {
  const alpha = top[3];
  return [0, 1, 2].map((i) => top[i] * alpha + bottom[i] * (1 - alpha)).concat(1) as Rgba;
}

function contrast(a: Rgba, b: Rgba): number {
  return contrastRatio({ r: a[0], g: a[1], b: a[2] }, { r: b[0], g: b[1], b: b[2] });
}

type Mode = "light" | "dark" | "high-contrast light" | "high-contrast dark";

/**
 * The blocks that set a token in each mode, winner first. App.tsx toggles .high-contrast in either
 * theme. In dark it competes with .dark at the same specificity and comes later in the file, so it
 * would win, but .high-contrast.dark is more specific and wins over both.
 */
const LAYERS: Record<Mode, Array<Map<string, string>>> = {
  light: [theme],
  dark: [dark, theme],
  "high-contrast light": [highContrast, theme],
  "high-contrast dark": [highContrastDark, highContrast, dark, theme],
};

function tokenIn(mode: Mode, name: string): string {
  const layers = LAYERS[mode];
  for (const layer of layers) {
    const value = layer.get(name);
    if (value) return value;
  }
  throw new Error(`${name} is not defined for ${mode}`);
}

/** The rendered colour of `name` in `mode`, with translucency resolved against the panel. */
function rendered(mode: Mode, name: string): Rgba {
  const panel = parseColour(tokenIn(mode, "--color-panel"));
  return over(parseColour(tokenIn(mode, name)), panel);
}

/** Colours that change with the theme. Chrome, brand, kit and pitch colours are the same in both. */
const THEMED_COLOURS = [
  "page",
  "panel",
  "sunken",
  "fg",
  "fg-muted",
  "fg-subtle",
  "line",
  "line-strong",
  "hover",
  "card-band",
  "focus",
  "match-home",
  "match-away",
  "series-1",
  "series-2",
  "selected",
  "selected-tint",
  "selected-fill",
  ...["positive", "warning", "danger", "info"].flatMap((s) => [s, `${s}-tint`]),
  ...["top", "good", "fair", "low", "bad"].flatMap((t) => [`tone-${t}`, `tone-${t}-tint`]),
].map((name) => `--color-${name}`);

/** Text colour, then every surface it is drawn on. */
const READABLE_PAIRS: Array<[string, string[]]> = [
  ["match-home", ["page", "panel", "sunken"]],
  ["match-away", ["page", "panel", "sunken"]],
  ["fg", ["page", "panel", "sunken"]],
  ["fg-muted", ["page", "panel", "sunken"]],
  ["fg-subtle", ["page", "panel", "sunken"]],
  // An entity card's status band: its labels are fg-muted, its values fg.
  ["fg", ["card-band"]],
  ["fg-muted", ["card-band"]],
  // The chosen option in a list (Select, DatePicker, the comboboxes) and its check mark.
  ["selected", ["panel", "selected-tint"]],
  ...["positive", "warning", "danger", "info"].map((status): [string, string[]] => [
    status,
    ["panel", `${status}-tint`],
  ]),
  // A rated value on a sunken inset too: the profile's opinion of a player's potential paints its
  // band in the tone on bg-sunken.
  ...["top", "good", "fair", "low", "bad"].map((tone): [string, string[]] => [
    `tone-${tone}`,
    ["panel", "sunken", `tone-${tone}-tint`],
  ]),
];

const MODES = Object.keys(LAYERS) as Mode[];

/** The text and tint on a control. A hover without its own ink keeps the base colour. */
function tintedContrast(mode: Mode, classes: string, surface: string, hovered: boolean): number {
  const utilities = classes.split(/\s+/);
  const colour = (prefix: string) =>
    utilities
      .find((name) => name.startsWith(prefix) && theme.has(`--color-${name.slice(prefix.length)}`))
      ?.slice(prefix.length);
  const text = (hovered && colour("hover:text-")) || colour("text-");
  const tintFor = (prefix: string) =>
    utilities.find((name) => name.startsWith(`${prefix}bg-primary-500/`));
  const tint = hovered
    ? tintFor("hover:")
    : (mode.endsWith("dark") && tintFor("dark:")) || tintFor("");
  if (!text || !tint) throw new Error(`Missing colour or tint on ${classes}`);
  const fill = rendered(mode, "--color-primary-500");
  fill[3] = Number(tint.split("/")[1]) / 100;
  return contrast(
    rendered(mode, `--color-${text}`),
    over(fill, rendered(mode, `--color-${surface}`)),
  );
}

describe.each(MODES)("tinted controls in %s", (mode) => {
  const isDark = mode.endsWith("dark");
  /** Given a highlighted row, when the club or value is shown, then the text clears its wash. */
  it.each([
    ["club in the standings", "selected", 1, 0.1, "panel"],
    ["club in a fixture", "selected", 0.5, 0.05, "panel"],
    ["club in a past result", "selected", 0.5, 0.05, "sunken"],
    ["league points", "fg", 1, 0.1, "panel"],
    ["scouting workload", "fg-muted", 1, 0.1, "panel"],
  ] as const)("keeps the %s readable on a highlighted row", (_, role, day, night, base) => {
    const wash = rendered(mode, isDark ? "--color-primary-500" : "--color-primary-50");
    wash[3] = isDark ? night : day;
    const surface = over(wash, rendered(mode, `--color-${base}`));
    expect(contrast(rendered(mode, `--color-${role}`), surface)).toBeGreaterThanOrEqual(4.5);
  });

  /** Given a chip on a tinted panel, when the theme changes, then its text still clears the fill. */
  it.each([
    ["editor selection", "selected", 0.15],
    ["name", "fg", 0.2],
    ["win", "positive", 0.2],
  ] as const)("keeps the %s chip readable", (_, role, opacity) => {
    const tint = rendered(mode, isDark ? "--color-primary-500" : "--color-primary-100");
    if (isDark) tint[3] = opacity;
    const base = over(tint, rendered(mode, "--color-panel"));
    expect(contrast(rendered(mode, `--color-${role}`), base)).toBeGreaterThanOrEqual(4.5);
  });

  /** Given a brand badge, when it sits on a card, then its label clears the tinted fill. */
  it("keeps the primary badge readable", () => {
    const fill = rendered(mode, isDark ? "--color-primary-900" : "--color-primary-100");
    if (isDark) fill[3] = 0.4;
    const badge = over(fill, rendered(mode, "--color-panel"));
    expect(contrast(rendered(mode, "--color-selected"), badge)).toBeGreaterThanOrEqual(4.5);
  });

  /** Given any kit, when the starter is selected, then even the darkest or lightest wash works. */
  it("keeps the starter number readable on a tinted selection", () => {
    const selected = rendered(mode, "--color-primary-500");
    selected[3] = 0.2;
    const row = over(selected, rendered(mode, isDark ? "--color-navy-800" : "--color-panel"));
    const channel = isDark ? 255 : 0;
    const badge = over([channel, channel, channel, 0x30 / 255], row);
    expect(contrast(rendered(mode, "--color-fg"), badge)).toBeGreaterThanOrEqual(4.5);
  });

  /** Given a scout report, when its badge has a rating, then the number reads on the inset. */
  it.each(["tone-good", "tone-top"])("keeps the %s scout assessment readable", (tone) => {
    const base = rendered(mode, isDark ? "--color-navy-600" : "--color-page");
    expect(contrast(rendered(mode, `--color-${tone}`), base)).toBeGreaterThanOrEqual(4.5);
  });

  /** Given the read state, when Home mutes the sender initial, then it remains readable. */
  it("keeps a read sender initial readable", () => {
    const base = rendered(mode, isDark ? "--color-navy-600" : "--color-page");
    expect(contrast(rendered(mode, "--color-fg-muted"), base)).toBeGreaterThanOrEqual(4.5);
  });

  // Both scoreboards fade to gray-200 at the edges in light mode.
  const edge = isDark ? rendered(mode, "--color-navy-800") : parseColour("#e5e7eb");

  /** Given a scoreboard, when a percentage reaches the gradient edge, then it stays readable. */
  it.each(["home", "away"])("keeps the %s percentage readable at the scoreboard edge", (side) => {
    expect(contrast(rendered(mode, `--color-match-${side}`), edge)).toBeGreaterThanOrEqual(4.5);
  });

  /** Given a team talk, when the pointer strengthens the tint, then the button text still reads. */
  it.each(["HalfTimeBreak", "PostMatchScreen"])(
    "keeps the hovered team talk readable in %s",
    (file) => {
      const source = readFileSync(`src/components/match/${file}.tsx`, "utf-8");
      const controls = source.match(/"[^"\n]*hover:bg-primary-500\/\d+[^"\n]*"/g) ?? [];
      expect(controls).toHaveLength(1);
      for (const control of controls) {
        expect(
          tintedContrast(mode, control.slice(1, -1), isDark ? "sunken" : "panel", true),
        ).toBeGreaterThanOrEqual(4.5);
      }
    },
  );

  // The row uses gray-50 in light mode. In dark it puts navy-700 over a panel of the same colour.
  const row = mode.endsWith("dark") ? "panel" : "sunken";

  /** Given a tinted control, when its background is composited, then every expected part reaches 4.5 to 1. */
  it.each([
    ["an unread sender initial", "home/HomeRecentMessagesCard", 1, "panel", false],
    [
      "an unread sender initial on a hovered row",
      "home/HomeRecentMessagesCard",
      1,
      isDark ? "navy-600" : "sunken",
      false,
    ],
    ["world history and package labels", "menu/WorldSelect", 2, row, false],
    ["the settings actions", "../pages/Settings", 2, isDark ? "sunken" : "panel", false],
    ["the hovered settings actions", "../pages/Settings", 2, isDark ? "sunken" : "panel", true],
    ["a transfer action", "transfers/TransfersPlayerRow", 1, "panel", false],
    ["a hovered transfer action", "transfers/TransfersPlayerRow", 1, row, true],
    ["a loan buy option", "transfers/TransfersPlayerOffers", 1, "panel", false],
    ["a hovered loan buy option", "transfers/TransfersPlayerOffers", 1, row, true],
    ["selected match tactics", "match/MatchSidebar", 2, "panel", false],
    ["the current set piece taker", "match/SetPieceSelector", 1, "panel", false],
    ["the scout action on a card", "scouting/ScoutingPlayerCards", 1, "card-band", false],
    ["the hovered scout action on a card", "scouting/ScoutingPlayerCards", 1, "card-band", true],
    ["the scout action in a row", "scouting/ScoutingPlayerCards", 1, "panel", false],
    ["the hovered scout action in a row", "scouting/ScoutingPlayerCards", 1, row, true],
  ] as const)("keeps %s readable on its tint", (_, file, count, surface, hovered) => {
    const source = readFileSync(`src/components/${file}.tsx`, "utf-8");
    const controls = source.match(/"[^"\n]*(?<![\w:-])bg-primary-500\/\d+[^"\n]*"/g) ?? [];
    expect(controls).toHaveLength(count);
    for (const control of controls) {
      expect(
        tintedContrast(mode, control.slice(1, -1), surface, hovered),
        control,
      ).toBeGreaterThanOrEqual(4.5);
    }
  });
});

describe("design tokens", () => {
  /**
   * Given a colour that changes with the theme,
   * when App.css is read,
   * then it has a light value in @theme and a dark value under .dark, so a component using it
   * never needs a `dark:` partner.
   */
  it.each(THEMED_COLOURS)("defines %s for light and for dark", (name) => {
    expect(theme.has(name), `${name} in @theme`).toBe(true);
    expect(dark.has(name), `${name} under .dark`).toBe(true);
  });

  /**
   * Given every text colour and the surfaces it sits on,
   * when each is rendered in light, dark and high-contrast dark (translucent tints composited
   * over the panel first, since a raw rgb(… / 0.45) proves nothing),
   * then each pair reaches WCAG AA 4.5:1.
   */
  it.each(MODES)("keeps every text colour readable in %s", (mode) => {
    const failures: string[] = [];
    for (const [text, surfaces] of READABLE_PAIRS) {
      for (const surface of surfaces) {
        const ratio = contrast(
          rendered(mode, `--color-${text}`),
          rendered(mode, `--color-${surface}`),
        );
        if (ratio < 4.5) failures.push(`${text} on ${surface}: ${ratio.toFixed(2)}`);
      }
    }
    expect(failures).toEqual([]);
  });

  /**
   * Given every club in the page harness's career, the shipped palette's twelve primaries, and the kits at the edges of what kitStyle
   * accepts (white, yellow, lime, cyan, orange, a light red, grey, black, pure blue), each card
   * header washed in its kit colour (--kit-wash-mix of the kit over the panel, scaled by
   * kitWashScale for a pale kit, as the kit-wash token mixes it)
   * When the header's name (fg) and meta line (fg-muted) sit on that wash in any mode
   * Then both reach 4.5:1, so the mix is safe for any six-digit kit, not only the fixture's.
   */
  it.each(MODES)("keeps a card header readable on every kit's wash in %s", (mode) => {
    const mix = Number.parseFloat(tokenIn(mode, "--kit-wash-mix")) / 100;
    const panel = parseColour(tokenIn(mode, "--color-panel"));
    const failures: string[] = [];
    const kits = [
      ...gameState.teams.map((team) => ({ name: team.name, primary: team.colors.primary })),
      ...SHIPPED_PALETTE.map((primary) => ({ name: `palette ${primary}`, primary })),
      ...BOUNDARY_KITS.map((primary) => ({ name: primary, primary })),
    ];
    for (const { name, primary } of kits) {
      const kit = parseColour(primary);
      const share = mix * kitWashScale(primary);
      const wash = [0, 1, 2].map((i) => kit[i] * share + panel[i] * (1 - share)).concat(1) as Rgba;
      for (const text of ["fg", "fg-muted"]) {
        const ratio = contrast(rendered(mode, `--color-${text}`), wash);
        if (ratio < 4.5) failures.push(`${text} on ${name}: ${ratio.toFixed(2)}`);
      }
    }
    expect(gameState.teams.length).toBeGreaterThan(0);
    expect(failures).toEqual([]);
  });

  /**
   * Given each solid fill on the backend's scale
   * When a condition bar shows that fill on chrome
   * Then the fill reaches at least 3:1 against its track.
   */
  it.each(MODES)("sets every rated fill apart from chrome in %s", (mode) => {
    const track = rendered(mode, "--color-chrome");
    for (const tone of ["top", "good", "fair", "low", "bad"]) {
      const fill = parseColour(tokenIn(mode, `--color-tone-${tone}-solid`));
      expect(contrast(over(fill, track), track), tone).toBeGreaterThanOrEqual(3);
    }
  });

  /**
   * Given a condition meter without a band
   * When the muted fill is drawn on the line token
   * Then the neutral bar reaches at least 3:1 against its track.
   */
  it.each(MODES)("keeps a muted condition meter visible in %s", (mode) => {
    const track = rendered(mode, "--color-line");
    const fill = parseColour(tokenIn(mode, "--color-fg-subtle"));
    expect(contrast(over(fill, track), track)).toBeGreaterThanOrEqual(3);
  });

  /**
   * Given a pitch or line-up waiting for the condition table
   * When the neutral fill is drawn on chrome
   * Then it reaches at least 3:1 against the track.
   */
  it.each(MODES)("keeps the loading condition fill visible on chrome in %s", (mode) => {
    const track = rendered(mode, "--color-chrome");
    const fill = parseColour(tokenIn(mode, "--color-chrome-fg-muted"));
    expect(contrast(over(fill, track), track)).toBeGreaterThanOrEqual(3);
  });

  /**
   * Given the focus ring,
   * when it is drawn against the page or a panel in any mode,
   * then it reaches the 3:1 that WCAG 1.4.11 asks of a non-text indicator.
   */
  it.each(MODES)("keeps the focus ring visible in %s", (mode) => {
    for (const surface of ["--color-page", "--color-panel"]) {
      const ratio = contrast(rendered(mode, "--color-focus"), rendered(mode, surface));
      expect(ratio, `focus on ${surface}`).toBeGreaterThanOrEqual(3);
    }
  });

  /**
   * Given on-brand text and the fills it is allowed on,
   * when white text sits on primary-700 (every primary button) or on chrome (the sidebar, match band),
   * then it reaches 4.5:1. The -solid colours carry no text, so they are not on this list.
   */
  it.each(["--color-primary-700", "--color-chrome"])(
    "keeps on-brand text readable on %s",
    (fill) => {
      const ratio = contrast(
        parseColour(tokenIn("light", "--color-on-brand")),
        parseColour(tokenIn("light", fill)),
      );
      expect(ratio).toBeGreaterThanOrEqual(4.5);
    },
  );

  /**
   * Given a control that is on or chosen (a switch, a checked box, a strong segmented option, a
   * count badge), drawn in selected-fill with on-brand text or a check mark on it,
   * when it is rendered in any mode,
   * then the text reaches 4.5:1 on the fill.
   */
  it.each(MODES)("keeps on-brand text readable on the selected fill in %s", (mode) => {
    const ratio = contrast(
      rendered(mode, "--color-on-brand"),
      rendered(mode, "--color-selected-fill"),
    );
    expect(ratio).toBeGreaterThanOrEqual(4.5);
  });

  /**
   * Given the selected fill marking a control as on (a switch's track, a checked box),
   * when it sits on the page, a panel or a sunken track in any mode,
   * then it reaches the 3:1 that WCAG 1.4.11 asks of a control's state, so "on" reads in dark too.
   */
  it.each(MODES)("sets the selected fill apart from every surface in %s", (mode) => {
    const failures = ["page", "panel", "sunken"]
      .map((surface) => ({
        surface,
        ratio: contrast(
          rendered(mode, "--color-selected-fill"),
          rendered(mode, `--color-${surface}`),
        ),
      }))
      .filter(({ ratio }) => ratio < 3)
      .map(({ surface, ratio }) => `selected-fill on ${surface}: ${ratio.toFixed(2)}`);
    expect(failures).toEqual([]);
  });

  /**
   * Given the six role-named type sizes,
   * when they are read,
   * then each is in rem (so ui_scale moves it) and none is below 0.75rem (12px at normal scale).
   */
  it("sets every role size in rem, none under 0.75rem", () => {
    const roles = ["caption", "body", "lead", "heading", "title", "display"];
    for (const role of roles) {
      const value = theme.get(`--text-${role}`);
      expect(value, `--text-${role}`).toMatch(/^[\d.]+rem$/);
      expect(Number.parseFloat(value ?? "0"), `--text-${role}`).toBeGreaterThanOrEqual(0.75);
    }
  });

  /**
   * Given the compact density,
   * when .density-compact applies,
   * then rows, panel headers and the toolbar shrink, and a row stays at least 2rem tall.
   */
  it("shrinks rows, panel headers and the toolbar under compact density", () => {
    for (const name of ["--spacing-row", "--spacing-panel-header", "--spacing-toolbar"]) {
      const comfortable = Number.parseFloat(theme.get(name) ?? "0");
      const dense = Number.parseFloat(compact.get(name) ?? "0");
      expect(dense, name).toBeGreaterThan(0);
      expect(dense, name).toBeLessThan(comfortable);
    }
    expect(Number.parseFloat(compact.get("--spacing-row") ?? "0")).toBeGreaterThanOrEqual(2);
  });

  /**
   * Given the one page width,
   * when it is read,
   * then it is 80rem, the value the maintainer settled (see fix/restore-page-max-width).
   */
  it("keeps the page width at 80rem", () => {
    expect(theme.get("--container-page")).toBe("80rem");
  });
});
