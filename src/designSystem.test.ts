import { describe, expect, it } from "vitest";

/**
 * The design system's rules, checked in every folder that has been brought up to standard.
 *
 * A folder joins FINISHED_FOLDERS in the same commit that makes it pass, so the list only ever
 * names finished work, never a known violation. When every folder is in, the list goes and the
 * checks cover all of `src/`. The rules themselves are in src/CLAUDE.md §2.
 */
const FINISHED_FOLDERS = [
  "./components/ui/",
  // The whole player profile: its dialogs, banners, scout button and stat tile, the Career and
  // Contract tabs, and everything else under the folder. A file added there is checked from the
  // first commit.
  "./components/playerProfile/",
  // The dashboard shell. The rest of components/dashboard (its modals) joins with them, and these
  // four entries become the one folder.
  "./components/dashboard/DashboardAlerts.tsx",
  "./components/dashboard/DashboardHeader.tsx",
  // The header's search and the class names it shares with the header.
  "./components/dashboard/DashboardSearch.tsx",
  "./components/dashboard/dashboardStyles.ts",
  // Home's board card, built on the tokens from its first commit (#1512).
  "./components/home/HomeBoardCard.tsx",
  // The pieces it shares with the preview of a club's board before the user takes the club (#1526).
  "./components/board/",
  // That preview in a job offer. The rest of the inbox is not finished.
  "./components/inbox/InboxBoardPreview.tsx",
  "./components/dashboard/DashboardSidebar.tsx",
  "./components/dashboard/DashboardWorkspaceContent.tsx",
  "./pages/Dashboard.tsx",
  // The Managers directory's table view. Its cards join when they move onto EntityCard.
  "./components/manager/ManagersTables.tsx",
  // The Teams directory: its search, accordion, table and cards.
  "./components/teams/",
  // The penalty shootout's kick sheet (shootout redesign B, approved 31 Oct 2026).
  "./components/match/KickSheet.tsx",
  // Why a match ended early, on the match, post-match and report screens (#1843).
  "./components/match/AbandonedMatchNotice.tsx",
  // The stop when the manager's side loses a player, and who goes in goal (#1843).
  "./components/match/IncidentPrompt.tsx",
  "./components/match/GoalkeeperPicker.tsx",
  "./components/match/PenaltyShootoutScreen.tsx",
  // Its order picker, step 1 of the same redesign.
  "./components/match/ShootoutOrderPicker.tsx",
  "./components/match/shootoutOrder.ts",
  // The Staff list's table view. Its cards join when they move onto EntityCard.
  "./components/staff/StaffTable.tsx",
  // The Players list: its table, cards, filters, pager and alerts.
  "./components/players/",
  // The Squad roster's cards view. The rest of components/squad joins when its table and filters
  // are redrawn.
  "./components/squad/SquadCardsView.tsx",
  "./components/squad/SquadCardGrid.tsx",
  // The Hall of Fame's legends list: its filters and table. Its cards and the rest of the page wait
  // for their redraw.
  "./components/hallOfFame/LegendsSection.tsx",
  "./components/hallOfFame/LegendsTable.tsx",
  // The card menu the squad and youth grids share, and the youth prospects' filtered list.
  "./components/PlayerCardMenu.tsx",
  "./components/youthAcademy/YouthProspects.tsx",
  // The World Editor's home (the approved sidebar and library, 10 Nov 2026). The editor's own screens
  // and the new-world form join with their redesign.
  "./components/worldEditor/home/",
  // Choose your club (team selection A, approved 10 Nov 2026): the page and its stepper, rail,
  // table and chosen-club card. The simulation settings it opens are the dialog's slice, T3.
  "./pages/TeamSelection.tsx",
  "./components/teamSelection/",
  // Tournaments' and Schedule's notes about the time between two seasons (#1839).
  "./components/tournaments/FinalTableNote.tsx",
  "./components/tournaments/FinalTablePending.tsx",
  "./components/tournaments/PreseasonCard.tsx",
  // The missed matches' progress, shown while a career starts or loads.
  "./components/MissedDaysBar.tsx",
  // The substitutions dialog (A+B, approved 8 Dec 2026): its pitch, the two tables, the tray, the
  // preview and the Shape tab. The half-time page that opens it is not finished.
  "./components/match/substitutions/",
];

/**
 * SVG artwork whose colours are data, not design: a club's crest or kit, a player's generated
 * portrait. They are the only places a colour literal may appear, and their SVG `fontSize` is in
 * viewBox units, which scale with the drawing, not text sizes.
 */
const ARTWORK_FILES: Record<string, string> = {
  "./components/ui/GeneratedCrest.tsx": "paints a club's colours, or ones derived from its name",
  "./components/ui/GeneratedAvatar.tsx": "paints a player's generated portrait colours",
  "./components/ui/JerseyIcon.tsx": "paints a club's kit, with shading over the kit colours",
};

// The rules police what ships. A `*.harness.*` or `*.mocks.*` file is test-only support (its
// fixtures carry a club's colours as data, as a test of the screen must), imported by `*.test.*`
// files and by nothing in production, so it is read like a test, not like a screen.
const SOURCES = import.meta.glob(
  ["./**/*.{ts,tsx}", "!./**/*.test.{ts,tsx}", "!./**/*.{harness,mocks}.{ts,tsx}"],
  {
    query: "?raw",
    import: "default",
    eager: true,
  },
) as Record<string, string>;

/** Source with comments blanked out, keeping line numbers. URLs inside strings survive. */
function withoutComments(source: string): string {
  return source
    .replace(/\/\*[\s\S]*?\*\//g, (block) => block.replace(/[^\n]/g, " "))
    .replace(/(^|[^:"'`])\/\/.*$/gm, "$1");
}

function linesMatching(source: string, pattern: RegExp): string[] {
  return withoutComments(source)
    .split("\n")
    .flatMap((line, index) => {
      const hits = line.match(pattern);
      return hits ? hits.map((hit) => `${index + 1}: ${hit}`) : [];
    });
}

const SIZE_CLASS = /(?<![\w-])text-(?:xs|sm|base|lg|[2-9]?xl)(?![\w-])/g;
const ARBITRARY_SIZE = /(?<![\w-])text-\[(?:length:)?[\d.]+(?:px|rem|em)\]/g;
const INLINE_FONT_SIZE = /\bfontSize\s*[:=]/g;

/** Rule 1: role sizes only. No Tailwind size names, no arbitrary sizes, no inline font sizes. */
function typeViolations(source: string, isArtwork = false): string[] {
  return [
    ...linesMatching(source, SIZE_CLASS),
    ...linesMatching(source, ARBITRARY_SIZE),
    ...(isArtwork ? [] : linesMatching(source, INLINE_FONT_SIZE)),
  ];
}

const COLOUR_LITERAL =
  /#[0-9a-fA-F]{6}\b|["'`]#[0-9a-fA-F]{3}["'`]|\[#[0-9a-fA-F]{3,8}\]|\b(?:rgba?|hsla?)\(/g;

/** Rule 2: no colour literal in code. Colours come from tokens, or from data in a listed file. */
function colourLiterals(source: string): string[] {
  return linesMatching(source, COLOUR_LITERAL);
}

const PALETTE_CLASS =
  /(?<![\w-])(?:bg|text|border|ring|ring-offset|outline|fill|stroke|from|via|to|divide|placeholder|decoration|shadow|accent|caret)-(?:white|black|gray|slate|zinc|neutral|stone|red|orange|amber|yellow|lime|green|emerald|teal|cyan|sky|blue|indigo|violet|purple|fuchsia|pink|rose)(?![\w])(?:-\d{2,3})?(?:\/\d+)?/g;

/** Rule 3: no raw Tailwind palette colour. Role, tone and brand tokens only. */
function paletteClasses(source: string): string[] {
  return linesMatching(source, PALETTE_CLASS);
}

/** Rule 4: one modal shell. Only ui/Dialog draws a full-screen overlay. */
function overlayViolations(path: string, source: string): string[] {
  if (path === "./components/ui/Dialog.tsx") return [];
  return linesMatching(source, /\bfixed inset-0\b/g);
}

/** A quoted string on one line, or a template literal, which may run over several. */
const CLASS_STRING = /(["'])((?:(?!\1)[^\n])*)\1|`([^`]*)`/g;

/**
 * Rule 5: no text on a -solid fill. Solids are for bars and dots; white on them is under 4.5:1.
 * Checked per class string, since a fill and its text are set together.
 */
function textOnSolid(source: string): string[] {
  const code = withoutComments(source);
  return [...code.matchAll(CLASS_STRING)]
    .map((match) => ({ classes: match[2] ?? match[3], index: match.index }))
    .filter(
      ({ classes }) => /\bbg-[\w-]+-solid\b/.test(classes) && /\btext-on-brand\b/.test(classes),
    )
    .map(({ classes, index }) => `${code.slice(0, index).split("\n").length}: ${classes}`);
}

/** A focus-state ring class: its variant (group 1) and what follows `ring-` (group 2). */
const FOCUS_RING =
  /(?<![\w-])((?:peer-|group-)?focus(?:-visible|-within)?):ring-([\w-]+(?:\/\d+)?)/g;
/**
 * What may follow `ring-` besides `focus`: a width, inset, an offset width, or an offset in the
 * surface the control sits on, so the gap between control and ring matches what is behind it.
 */
const RING_ALLOWED = /^(?:\d+|inset|offset-(?:\d+|page|panel|sunken|chrome))$/;

/**
 * Rule 6: one focus ring. It is drawn on focus-visible, never plain focus (a click would light it),
 * its colour is ring-focus, the themed one that reaches 3:1 everywhere, and its offset is a surface.
 */
function focusRingViolations(source: string): string[] {
  const focusState = linesMatching(source, FOCUS_RING).filter((hit) => {
    const [, variant, rest] = /: ((?:peer-|group-)?focus(?:-visible|-within)?):ring-(.+)$/.exec(
      hit,
    ) ?? ["", "", ""];
    const plainFocus = !variant.endsWith("-visible") && !variant.endsWith("-within");
    return plainFocus || !(rest === "focus" || RING_ALLOWED.test(rest));
  });
  return [...focusState, ...linesMatching(source, TRANSLUCENT_FOCUS)];
}

/**
 * ring-focus drawn without a focus variant marks a list's keyboard-active option, where real focus
 * stays on the trigger (aria-activedescendant). It is then the only sign of where the arrow keys
 * are, so it is drawn at full strength: at /40 it falls under 3:1 in every theme. No prefix hides
 * it: a theme or state (`dark:`, `hover:`), a data or aria value (`data-[active]:`, the likely way
 * to mark that option), a child (`*:`) or an arbitrary variant (`[&>li]:`). A focus variant is
 * FOCUS_RING's to report, so it is reported once. A class starts after a space, a quote or a brace.
 */
const TRANSLUCENT_FOCUS = /(?<=^|[\s"'`{(])(?:(?![^\s:"'`]*focus)[^\s:"'`]+:)*ring-focus\/\d+/g;

/**
 * The files where the brand green is a brand moment, not a state: the primary button and the
 * header's Continue, the selected navigation item, the brand's own badge, card and bar variants,
 * and the dashboard's loading spinner. Rule 8 keeps `primary-*` to these.
 */
const BRAND_FILES: Record<string, string> = {
  "./components/ui/Button.tsx": "the primary button is the brand fill",
  "./components/ui/Badge.tsx": "the `primary` badge variant",
  "./components/ui/Card.tsx": "the `primary` card's brand top border",
  "./components/ui/ProgressBar.tsx": "the `primary` bar colour",
  "./components/dashboard/DashboardHeader.tsx": "the header's Continue button",
  "./components/dashboard/DashboardSidebar.tsx": "the selected navigation item",
  "./pages/Dashboard.tsx": "the loading spinner",
};

const BRAND_CLASS =
  /(?<![\w-])(?:bg|text|border(?:-(?:[trblxyse]|bs|be))?|ring|inset-ring|ring-offset|outline|fill|stroke|from|via|to|divide|placeholder|decoration|shadow|drop-shadow|accent|caret)-primary-\d{2,3}(?:\/\d+)?/g;

/**
 * Rule 8: a control that is on or chosen is painted in the `selected` role (a switch's track, a
 * checked box, a strong segmented option, a count badge, the chosen option in a list), so one
 * token changes how "chosen" looks. The brand green stays for brand moments, in BRAND_FILES.
 */
function brandOutsideBrandFiles(path: string, source: string): string[] {
  return path in BRAND_FILES ? [] : linesMatching(source, BRAND_CLASS);
}

/**
 * Rule 7 runs over these folders: one home per vocabulary. A folder joins when the round-4 PR that
 * redraws it moves its positions, tiers and condition bands onto the ui primitives and the backend's
 * tones (round-4 PR 1b adds components/squad). It never covers components/ui, the vocabulary's
 * home, and it grows to all of src/ by round-4 PR 7.
 */
const VOCABULARY_FOLDERS: string[] = ["./components/squad/", "./components/match/substitutions/"];

/**
 * The words a colour may be keyed by only in its one home: the positions, the rating tiers' letters
 * and the condition bands. A screen that keys a colour by one of them is a second copy of a rule.
 */
const VOCABULARY_KEYS = [
  ...["Goalkeeper", "Defender", "Midfielder", "Forward", "RightBack", "CenterBack", "LeftBack"],
  ...["RightWingBack", "LeftWingBack", "DefensiveMidfielder", "CentralMidfielder"],
  ...["AttackingMidfielder", "RightMidfielder", "LeftMidfielder", "RightWinger", "LeftWinger"],
  ...["Striker", "S", "A", "B", "Fresh", "Tiring", "Exhausted", "Critical"],
];
const VOCABULARY_COLOUR_MAP = new RegExp(
  // A plain, quoted or computed key (`[Position.Goalkeeper]`), then a string holding a colour class.
  `(?<![\\w-])(?:\\[[\\w.]*?\\.)?["']?(?:${VOCABULARY_KEYS.join("|")})["']?\\]?\\s*:\\s*["'\`][^"'\`\\n]*(?<![\\w-])(?:bg|text|border|ring)-[\\w-]+`,
  "g",
);

/**
 * A rated value judged against a number on a screen, in either order, by order or equality. Known
 * to over-match a has-a-value guard (`potential > 0`, as in InboxMessageDetailPane): when that
 * folder joins, the guard is rewritten as a presence check rather than exempted.
 */
const RATED_THRESHOLD =
  /\b(?:condition|ovr|potential|morale|reputation)\s*(?:===|!==|==|!=|>=|<=|>|<)\s*\d+|\b\d+\s*(?:===|!==|==|!=|>=|<=|>|<)\s*[\w.?]*\b(?:condition|ovr|potential|morale|reputation)\b/g;

/**
 * Helpers whose primitive has landed: importing one is a way around it. Each round-4 PR adds the
 * helper it retires and deletes it (knip then catches a stray copy). A dynamic `import("…")` (the
 * dashboard lazy-loads its tabs that way) isn't matched; deleting the helper makes one fail to
 * build anyway.
 */
const RETIRED_HELPERS: string[] = [];

/**
 * Rule 7: one home per vocabulary. No colour map keyed by a position, a tier letter or a condition
 * band; no rated value compared with a number in a component (the backend picks the tone); no
 * import of a retired helper.
 */
function vocabularyViolations(path: string, source: string, retired = RETIRED_HELPERS): string[] {
  const retiredImport =
    retired.length === 0
      ? []
      : // The module specifier, wherever it sits: an import spread over several lines ends on its
        // `} from "…"` line, and a re-export names the module the same way.
        linesMatching(
          source,
          new RegExp(
            `\\b(?:from|import)\\s*["'][^"'\\n]*\\b(?:${retired.join("|")})\\b[^"'\\n]*["']`,
            "g",
          ),
        );
  return [
    ...linesMatching(source, VOCABULARY_COLOUR_MAP),
    ...(path.endsWith(".tsx") ? linesMatching(source, RATED_THRESHOLD) : []),
    ...retiredImport,
  ];
}

function finishedFiles(): Array<[string, string]> {
  return Object.entries(SOURCES).filter(([path]) =>
    FINISHED_FOLDERS.some((folder) => path.startsWith(folder)),
  );
}

function report(check: (path: string, source: string) => string[]): string[] {
  return finishedFiles().flatMap(([path, source]) =>
    check(path, source).map((hit) => `${path}:${hit}`),
  );
}

/** Given each filter group, when a filter is active, then it uses the tested on-brand pair. */
it.each([
  ["inbox/inboxHelpers", 1],
  ["news/NewsTab", 2],
  ["staff/StaffTab", 4],
  ["schedule/ScheduleTab", 1],
] as const)("uses the readable selected fill for filters in %s", (file, count) => {
  const source = SOURCES[`./components/${file}.tsx`];
  const choices = [...source.matchAll(/"([^"\n]+)"/g)]
    .map((match) => match[1].split(/\s+/))
    .filter((classes) => classes.includes("bg-selected-fill"));
  expect(choices).toHaveLength(count);
  for (const classes of choices) expect(classes).toContain("text-on-brand");
});

const RAW_TEXT =
  /(?<![\w:-])(?:(?!dark:)[\w-]+:)*text-(?:(?:primary|green|emerald|success|teal|lime)-\d+|indigo-[345]00)\b/g;

// Only these fragments are exempt. A new label elsewhere in the same file still fails.
const ICON_OR_CHROME: Record<string, RegExp> = {
  // Always navy, including in light mode. The scout link and manager details stay bright.
  "./components/ScoutPlayerCard.tsx": /hover:text-primary-400 transition-colors flex items-center/,
  "./components/manager/ManagerTab.tsx":
    /text-3xl text-primary-400 border-2|text-primary-400 text-sm font-semibold mt-0\.5(?: hover:text-primary-300)?/g,
  // Icon maps and wrappers beside a label.
  "./components/inbox/inboxHelpers.tsx": /(?:Welcome|Training|Finance|Contract): "text-\w+-500"/g,
  "./components/staff/StaffTab.tsx": /Coach: "text-primary-500"/,
  "./components/training/TrainingTab.tsx": /Balanced: "text-primary-500"/,
  "./components/match/TeamTalkIcons.tsx": /color: "text-green-400"/,
  "./components/home/HomeOnboardingChecklistCard.tsx":
    /flex-shrink-0 \$\{step\.done \? "text-primary-500"/g,
  "./components/diagnostics/PreviewRow.tsx": /text-primary-600 dark:text-primary-400 shrink-0/,
  "./components/diagnostics/ReportDialogHeader.tsx":
    /text-primary-600 dark:text-primary-400 shrink-0/,
  "./components/dashboard/DashboardExitSavingModal.tsx":
    /rounded-full bg-primary-100 text-primary-600/,
  "./components/dashboard/DashboardSimulatingModal.tsx":
    /rounded-full bg-primary-100 text-primary-600/g,
};

/** Skip decorative icons, including the three world cards' icon boxes, and native checkboxes. */
function rawTextColours(path: string, source: string): string[] {
  if (path.startsWith("./dev/") || path === "./pages/SimLab.tsx") return [];
  if (source.search(RAW_TEXT) === -1) return [];
  const exception = ICON_OR_CHROME[path];
  const code = exception ? source.replace(exception, "") : source;
  const text = code
    .replace(
      /<(Briefcase|CalendarClock|CheckCircle2|Clock|GraduationCap|Package|Play|Save|ScanSearch|Shield|Swords|Trophy|User|Users) className="[^"]*" \/>/g,
      "",
    )
    .replace(/text-primary-700(?=[^"]*">\s*<(?:Medal|TrendingUp|UserRound) )/g, "")
    .replace(/<span className="text-primary-500">\{icon\}<\/span>/g, "")
    .replace(/<input\s+type="checkbox"[^<]*?\/>/g, (tag) => tag.replace("text-primary-500", ""));
  return linesMatching(text, RAW_TEXT);
}

/** Given a shipped screen, when its text is shown or hovered, then green and indigo use roles. */
it("keeps raw greens and pale indigo off light theme text across src", () => {
  const failures = Object.entries(SOURCES).flatMap(([path, source]) =>
    rawTextColours(path, source).map((hit) => `${path}:${hit}`),
  );
  expect(failures).toEqual([]);
});

// One class string only. This misses joined fragments and icons inside a coloured parent.
function whiteOnPaleGreen(path: string, source: string): string[] {
  const code = withoutComments(source);
  const fill = /(?<![\w-])(?:bg|from|via|to)-primary-[56]00(?:\/100)?(?![\w/-])/;
  const ink = /(?<![\w-])(?:text|fill|stroke)-(?:white|on-brand)\b/;
  return [...code.matchAll(CLASS_STRING)].flatMap((match) => {
    const classes = match[2] ?? match[3] ?? "";
    if (!fill.test(classes) || !ink.test(classes)) return [];
    return [`${path}:${code.slice(0, match.index).split("\n").length}: ${classes}`];
  });
}

/** Given all screens, when a fill carries white ink, then no stop uses pale green. */
it("keeps white text and icons off pale green across src", () => {
  const failures = Object.entries(SOURCES).flatMap(([path, source]) =>
    whiteOnPaleGreen(path, source),
  );
  expect(failures).toEqual([]);
});

function outlinesSwitchedOff(path: string, source: string): string[] {
  const code = withoutComments(source);
  return [...code.matchAll(CLASS_STRING)].flatMap((match) => {
    const classes = match[2] ?? match[3] ?? "";
    // Without a focus state, outline-hidden draws its contrast-theme outline all the time.
    const hiddenAtRest = /(?<!focus[\w-]*:(?:[\w-]+:)*)(?<![\w-])outline-hidden\b/;
    if (!/(?<![\w-])outline-none\b/.test(classes) && !hiddenAtRest.test(classes)) return [];
    return [`${path}:${code.slice(0, match.index).split("\n").length}: ${classes}`];
  });
}

/** Given one class string, when its outline is hidden, then only a focus state may hide it. */
it.each([
  ["outline-none", 1],
  ["focus:outline-none", 1],
  ["outline-hidden", 1],
  ["md:outline-hidden", 1],
  ["focus:outline-hidden", 0],
  ["focus-visible:outline-hidden", 0],
  ["peer-focus:outline-hidden", 0],
  ["md:focus:outline-hidden", 0],
])("judges the outline of %s", (classes, faults) => {
  expect(outlinesSwitchedOff("Fixture.tsx", `<a className="${classes}" />`)).toHaveLength(faults);
});

/**
 * Given all screens, when a control hides the browser's outline, then it keeps the one that only
 * Windows contrast themes show. They drop shadows, and the focus ring is a shadow.
 */
it("keeps keyboard focus visible in contrast themes across src", () => {
  const failures = Object.entries(SOURCES).flatMap(([path, source]) =>
    outlinesSwitchedOff(path, source),
  );
  expect(failures).toEqual([]);
});

function insetRingsWithAnOutsideOutline(path: string, source: string): string[] {
  const code = withoutComments(source);
  return [...code.matchAll(CLASS_STRING)].flatMap((match) => {
    const classes = match[2] ?? match[3] ?? "";
    // Under `has-` the focus is on a control inside, which draws the outline around itself.
    if (!/(?<!has-)focus(?:-visible|-within)?:ring-inset\b/.test(classes)) return [];
    if (/(?<![\w-])forced-colors:focus:-outline-offset-2\b/.test(classes)) return [];
    return [`${path}:${code.slice(0, match.index).split("\n").length}: ${classes}`];
  });
}

/** Given one class string, when its focus ring is inset, then its contrast-theme outline is too. */
it.each([
  ["focus:outline-hidden focus-visible:ring-inset", 1],
  ["focus:outline-hidden focus-visible:ring-inset forced-colors:focus:-outline-offset-2", 0],
  ["focus:outline-hidden focus-visible:ring-offset-2", 0],
  ["ring-1 ring-inset ring-line", 0],
  ["has-focus-visible:ring-2 has-focus-visible:ring-inset", 0],
  ["has-focus-visible:ring-inset focus-visible:ring-inset", 1],
])("judges the inset ring of %s", (classes, faults) => {
  expect(
    insetRingsWithAnOutsideOutline("Fixture.tsx", `<a className="${classes}" />`),
  ).toHaveLength(faults);
});

/**
 * Given all screens, when a control draws its focus ring inside itself, then the outline that
 * contrast themes show is drawn inside too: the box around such a control clips what is outside.
 */
it("keeps the contrast-theme outline of an inset ring inside the control across src", () => {
  const failures = Object.entries(SOURCES).flatMap(([path, source]) =>
    insetRingsWithAnOutsideOutline(path, source),
  );
  expect(failures).toEqual([]);
});

const ROLE_TEXT =
  /^(?:fg(?:-muted|-subtle)?|match-home|match-away|on-brand|chrome-fg(?:-muted)?|selected|positive|warning|danger|info|tone-(?:top|good|fair|low|bad))$/;

const NON_COLOUR_TEXT =
  /^(?:caption|body|lead|heading|title|display|xs|sm|base|lg|[2-9]?xl|\[[\d.]+(?:px|rem|em)\]|left|center|right|justify|start|end|ellipsis|clip|wrap|nowrap|balance|pretty)$/;

/** Compare colours in the same state only. A raw base colour can have a role on hover. */
function darkTextOverrides(classes: string): string[] {
  const states = new Set<string>();
  const overrides = new Map<string, string>();
  for (const token of classes.split(/\s+/)) {
    const parts = token.split(":");
    const utility = parts.pop();
    if (!utility?.startsWith("text-")) continue;
    const colour = utility.slice(5).split("/")[0];
    if (!parts.includes("dark")) {
      if (ROLE_TEXT.test(colour)) states.add(parts.join(":"));
    } else if (!NON_COLOUR_TEXT.test(colour)) {
      overrides.set(parts.filter((part) => part !== "dark").join(":"), token);
    }
  }
  return [...overrides].filter(([state]) => states.has(state)).map(([, token]) => token);
}

/** Given all screens, when dark mode is active, then the theme still controls each role colour. */
it("leaves role text colours to the theme across src", () => {
  const failures: string[] = [];
  for (const [path, source] of Object.entries(SOURCES)) {
    if (!source.includes("dark:")) continue;
    const code = withoutComments(source);
    for (const match of code.matchAll(CLASS_STRING)) {
      // Quoted alternatives in a template belong to different branches.
      const lists = (match[2] ?? match[3]).split(/["']/);
      for (const token of lists.flatMap(darkTextOverrides)) {
        failures.push(`${path}:${code.slice(0, match.index).split("\n").length}: ${token}`);
      }
    }
  }
  expect(failures).toEqual([]);
});

describe("design system rules in finished folders", () => {
  /**
   * Given a finished folder,
   * when its source is read,
   * then text sizes are role tokens only (text-caption … text-display), so ui_scale moves all of
   * them and nothing is drawn under 12px.
   */
  it("uses role type sizes only", () => {
    expect(report((path, source) => typeViolations(source, path in ARTWORK_FILES))).toEqual([]);
  });

  /**
   * Given a finished folder,
   * when its source is read,
   * then it has no colour literal, except in SVG artwork whose colours are data.
   */
  it("has no colour literals outside artwork files", () => {
    expect(report((path, source) => (path in ARTWORK_FILES ? [] : colourLiterals(source)))).toEqual(
      [],
    );
  });

  /**
   * Given a finished folder,
   * when its source is read,
   * then it uses no raw Tailwind palette colour (gray-500, red-400, white …), only role, tone and
   * brand tokens, which switch with the theme by themselves.
   */
  it("uses no raw palette colours", () => {
    expect(report((_, source) => paletteClasses(source))).toEqual([]);
  });

  /**
   * Given a finished folder,
   * when its source is read,
   * then no file but ui/Dialog draws a full-screen overlay.
   */
  it("draws overlays only through Dialog", () => {
    expect(report(overlayViolations)).toEqual([]);
  });

  /**
   * Given a finished folder,
   * when its source is read,
   * then no class string puts on-brand text on a -solid fill.
   */
  it("puts no text on a solid fill", () => {
    expect(report((_, source) => textOnSolid(source))).toEqual([]);
  });

  /**
   * Given a finished folder,
   * when its source is read,
   * then every focus ring is ring-focus, shown on focus-visible, so it is the themed colour that
   * reaches 3:1 in every theme.
   */
  it("draws every focus ring in the focus colour", () => {
    expect(report((_, source) => focusRingViolations(source))).toEqual([]);
  });

  /**
   * Given a folder on rule 7's list,
   * when its source is read,
   * then it keys no colour by a position, tier or band, judges no rated value against a number,
   * and imports no retired helper: each vocabulary has one home.
   */
  it("keeps each vocabulary in its one home", () => {
    const hits = Object.entries(SOURCES)
      .filter(([path]) => VOCABULARY_FOLDERS.some((folder) => path.startsWith(folder)))
      .flatMap(([path, source]) =>
        vocabularyViolations(path, source).map((hit) => `${path}:${hit}`),
      );
    expect(hits).toEqual([]);
  });

  /** Given the artwork list, then every file on it exists, so a rename can't leave a stale exemption. */
  it("lists only files that exist as artwork files", () => {
    expect(Object.keys(ARTWORK_FILES).filter((path) => !(path in SOURCES))).toEqual([]);
  });

  /**
   * Given a finished folder,
   * when its source is read,
   * then the brand green appears only in a brand file; an on or chosen control uses `selected`.
   */
  it("keeps the brand green to brand moments", () => {
    expect(report(brandOutsideBrandFiles)).toEqual([]);
  });

  /** Given the brand list, then every file on it exists, so a rename can't leave a stale exemption. */
  it("lists only files that exist as brand files", () => {
    expect(Object.keys(BRAND_FILES).filter((path) => !(path in SOURCES))).toEqual([]);
  });
});

/** Each check is proved against a fixture that breaks it and one that keeps it. */
describe("the rule checks themselves", () => {
  /** Given white ink on pale green, when checked, then the file and line are reported. */
  it.each([
    "bg-primary-500 text-white",
    "text-on-brand hover:bg-primary-600",
    "dark:from-primary-500 to-primary-800 dark:fill-white",
    "stroke-on-brand\nhover:via-primary-600/100",
  ])("reports white ink on pale green in %s", (classes) => {
    expect(whiteOnPaleGreen("card.tsx", `\nconst colour = \`${classes}\`;`)).toEqual([
      `card.tsx:2: ${classes}`,
    ]);
  });

  /** Given a tint or shadow, when checked, then it is not a full-strength fill. */
  it.each(["bg-primary-500/10 text-white", "bg-primary-700 text-on-brand shadow-primary-500"])(
    "allows %s",
    (classes) => {
      expect(whiteOnPaleGreen("card.tsx", `className="${classes}"`)).toEqual([]);
    },
  );

  /** Given a control whose outline is off, or drawn at rest, when checked, then it is reported. */
  it.each(["focus:outline-none", "p-2 outline-none", "p-2 outline-hidden"])(
    "reports the outline in %s",
    (classes) => {
      expect(outlinesSwitchedOff("card.tsx", `\nclassName="${classes}"`)).toEqual([
        `card.tsx:2: ${classes}`,
      ]);
    },
  );

  /** Given an outline hidden only while focused, when checked, then it is allowed. */
  it.each(["focus:outline-hidden", "peer-focus:outline-hidden"])("allows %s", (classes) => {
    expect(outlinesSwitchedOff("card.tsx", `className="${classes}"`)).toEqual([]);
  });

  /** Given a role and a dark override, when they apply in the same state, then the override is reported. */
  it.each([
    ["text-fg-muted dark:text-primary-500", "dark:text-primary-500"],
    ["dark:hover:text-white hover:text-fg", "dark:hover:text-white"],
    ["text-selected dark:text-current", "dark:text-current"],
    ["text-fg dark:text-panel", "dark:text-panel"],
    ["text-match-away dark:text-indigo-400", "dark:text-indigo-400"],
    ["text-tone-good hover:text-selected hover:dark:text-gray-200", "hover:dark:text-gray-200"],
  ])("finds the dark override in %s", (classes, override) => {
    expect(darkTextOverrides(classes)).toEqual([override]);
  });

  /** Given a role colour, when dark mode only changes the size, then the colour is unaffected. */
  it("allows a dark text size alongside a role colour", () => {
    expect(darkTextOverrides("text-fg dark:text-caption")).toEqual([]);
  });

  /** Given a raw base colour, when only hover uses a role, then the base dark colour is allowed. */
  it("keeps hover separate from the base colour", () => {
    expect(darkTextOverrides("text-gray-700 dark:text-gray-200 hover:text-selected")).toEqual([]);
  });

  /** Given a light colour, when it appears in a state or map, then the guard reports it. */
  it.each([
    "text-green-600",
    "hover:text-emerald-400",
    "group-hover:text-primary-600",
    "text-indigo-400",
    "text-success-500",
  ])("finds %s on light text", (colour) => {
    expect(rawTextColours("card.tsx", `<p className="${colour}">Club</p>`)).toEqual([
      `1: ${colour}`,
    ]);
  });

  /** Given a navy header, when a new label appears below it, then only the header is exempt. */
  it("still checks the light part of the manager profile", () => {
    const source = '"text-primary-400 text-sm font-semibold mt-0.5"\n"text-primary-400"';
    expect(rawTextColours("./components/manager/ManagerTab.tsx", source)).toEqual([
      "2: text-primary-400",
    ]);
  });

  /** Given a label or a colour map, when the rule runs, then it catches light variants only. */
  it("distinguishes light text and hover colours from dark overrides and icons", () => {
    const source = [
      'const colour = "text-primary-500 dark:text-primary-400"',
      '<button className="hover:text-primary-500">View</button>',
      '<span className="text-positive dark:text-primary-500">Done</span>',
      '<Clock className="text-primary-500" />',
      '<button className="hover:text-selected dark:hover:text-primary-500">Back</button>',
    ];
    expect(rawTextColours("card.tsx", source.join("\n"))).toEqual([
      "1: text-primary-500",
      "2: hover:text-primary-500",
    ]);
  });

  /** Given a size class, an arbitrary px size and an inline font size, then each is reported. */
  it("catches a Tailwind size, an arbitrary size and an inline font size", () => {
    expect(typeViolations('<p className="text-sm text-[10px]" style={{ fontSize: 9 }} />')).toEqual(
      ["1: text-sm", "1: text-[10px]", "1: fontSize:"],
    );
  });

  /** Given an SVG font size in an artwork file, then it is not a text size and is not reported. */
  it("leaves SVG artwork font sizes alone", () => {
    expect(typeViolations('<text fontSize="15">AB</text>', true)).toEqual([]);
  });

  /** Given role sizes and alignment or colour classes that start with text-, then none is reported. */
  it("accepts role sizes and other text- classes", () => {
    expect(
      typeViolations('<p className="text-caption text-left text-fg text-center text-heading" />'),
    ).toEqual([]);
  });

  /** Given white text on a danger-solid fill, then it is reported; on the brand fill it is not. */
  it("catches text on a solid fill and accepts it on the brand fill", () => {
    expect(textOnSolid('<span className="bg-danger-solid text-on-brand" />')).toEqual([
      "1: bg-danger-solid text-on-brand",
    ]);
    expect(textOnSolid('<span className="bg-primary-700 text-on-brand" />')).toEqual([]);
    expect(
      textOnSolid('<span className="bg-danger-solid" /><b className="text-on-brand" />'),
    ).toEqual([]);
  });

  /** Given a class string that spans lines in a template literal, then text on a solid is reported. */
  it("catches text on a solid fill across the lines of a template literal", () => {
    expect(
      textOnSolid("const a = 1;\n<span className={`bg-danger-solid\n  text-on-brand`} />"),
    ).toEqual(["2: bg-danger-solid\n  text-on-brand"]);
  });

  /**
   * Given a focus ring in a brand colour, one on plain focus and one on a peer, then each is
   * reported; given the focus colour on focus-visible, then nothing is.
   */
  it("catches a focus ring that is not ring-focus on focus-visible", () => {
    expect(
      focusRingViolations(
        'className="focus-visible:ring-primary-500 focus:ring-2 dark:focus:ring-offset-navy-800 peer-focus:ring-focus"',
      ),
    ).toEqual([
      "1: focus-visible:ring-primary-500",
      "1: focus:ring-2",
      "1: focus:ring-offset-navy-800",
      "1: peer-focus:ring-focus",
    ]);
    expect(
      focusRingViolations(
        'className="focus:outline-hidden focus-visible:ring-2 focus-visible:ring-focus focus-visible:ring-offset-2 focus-visible:ring-offset-page peer-focus-visible:ring-inset"',
      ),
    ).toEqual([]);
  });

  /**
   * Given a list's keyboard-active option marked with a translucent ring-focus, then it is
   * reported; at full strength it is not.
   */
  it("catches a translucent focus marker", () => {
    expect(focusRingViolations('className="ring-2 ring-inset ring-focus/40"')).toEqual([
      "1: ring-focus/40",
    ]);
    expect(focusRingViolations('className="ring-2 ring-inset ring-focus"')).toEqual([]);
    // A theme prefix doesn't hide it; a focus variant is reported once, by the focus-state check.
    expect(focusRingViolations('className="dark:ring-focus/40"')).toEqual([
      "1: dark:ring-focus/40",
    ]);
    expect(focusRingViolations('className="focus-visible:ring-focus/40"')).toEqual([
      "1: focus-visible:ring-focus/40",
    ]);
    // Nor a data or aria value, a child variant or an arbitrary one.
    expect(
      focusRingViolations(
        'className="data-[active]:ring-focus/40 aria-[selected=true]:ring-focus/40 *:ring-focus/40 [&>li]:ring-focus/40"',
      ),
    ).toEqual([
      "1: data-[active]:ring-focus/40",
      "1: aria-[selected=true]:ring-focus/40",
      "1: *:ring-focus/40",
      "1: [&>li]:ring-focus/40",
    ]);
  });

  /**
   * Given a focus ring offset in a brand colour on focus-visible, then it is reported; given an
   * offset in the surface the control sits on (page, panel, sunken, chrome), then it is not.
   */
  it("catches a focus ring offset that is not a surface colour", () => {
    expect(focusRingViolations('className="focus-visible:ring-offset-navy-800"')).toEqual([
      "1: focus-visible:ring-offset-navy-800",
    ]);
    expect(
      focusRingViolations(
        'className="focus-visible:ring-offset-sunken focus-visible:ring-offset-panel focus-visible:ring-offset-chrome focus-visible:ring-offset-1"',
      ),
    ).toEqual([]);
  });

  /** Given a hex, an rgb() and a quoted short hex, then each is reported. */
  it("catches colour literals in code", () => {
    expect(
      colourLiterals('const a = "#10b981"; const b = "rgb(1 2 3)"; const c = "#fff";'),
    ).toEqual(["1: #10b981", "1: rgb(", '1: "#fff"']);
  });

  /** Given short and alpha hex values inside arbitrary classes, then each is reported. */
  it("catches hex values in arbitrary classes", () => {
    expect(colourLiterals('<p className="bg-[#fff] text-[#1234]" />')).toEqual([
      "1: [#fff]",
      "1: [#1234]",
    ]);
  });

  /** Given issue references in comments and a CSS variable, then nothing is reported. */
  it("ignores issue references in comments and CSS variables", () => {
    expect(
      colourLiterals('// fixes #272 and #305\n/* see #282 */\nconst c = "var(--color-panel)";'),
    ).toEqual([]);
  });

  /** Given raw palette classes, with and without variants and opacity, then each is reported. */
  it("catches raw palette classes", () => {
    expect(
      paletteClasses('className="bg-white dark:text-gray-400 hover:border-red-500 bg-black/50"'),
    ).toEqual(["1: bg-white", "1: text-gray-400", "1: border-red-500", "1: bg-black/50"]);
  });

  /** Given role, tone and brand tokens, then nothing is reported. */
  it("accepts role, tone and brand tokens", () => {
    expect(
      paletteClasses(
        'className="bg-panel text-fg-muted border-line bg-tone-good-tint bg-primary-700 text-on-brand"',
      ),
    ).toEqual([]);
  });

  /** Given a full-screen overlay outside Dialog, then it is reported; inside Dialog it is not. */
  it("catches an overlay outside Dialog only", () => {
    const overlay = '<div className="fixed inset-0 bg-overlay" />';
    expect(overlayViolations("./components/tactics/TacticsTab.tsx", overlay)).toEqual([
      "1: fixed inset-0",
    ]);
    expect(overlayViolations("./components/ui/Dialog.tsx", overlay)).toEqual([]);
  });

  /**
   * Given brand-green classes, with variants, a side border and opacity, outside a brand file,
   * then each is reported; in a brand file, and for the selected role, nothing is.
   */
  it("catches the brand green outside a brand file only", () => {
    const chosen =
      'className="peer-checked:bg-primary-600 dark:text-primary-400 border-t-primary-500 border-s-primary-500 border-be-primary-500 ring-primary-500/40 inset-ring-primary-400 drop-shadow-primary-500"';
    expect(brandOutsideBrandFiles("./components/ui/Checkbox.tsx", chosen)).toEqual([
      "1: bg-primary-600",
      "1: text-primary-400",
      "1: border-t-primary-500",
      "1: border-s-primary-500",
      "1: border-be-primary-500",
      "1: ring-primary-500/40",
      "1: inset-ring-primary-400",
      "1: drop-shadow-primary-500",
    ]);
    expect(brandOutsideBrandFiles("./components/ui/Button.tsx", chosen)).toEqual([]);
    expect(
      brandOutsideBrandFiles(
        "./components/ui/Checkbox.tsx",
        'className="bg-selected-fill text-on-brand bg-selected-tint text-selected"',
      ),
    ).toEqual([]);
  });

  /**
   * Given a screen with its own colour per position, per tier letter or per condition band
   * When rule 7 reads it
   * Then each such entry is reported: those colours have one home, the ui primitive.
   */
  it("catches a colour map keyed by a position, a tier or a band", () => {
    const source = [
      "const POSITION_COLOR = {",
      '  Goalkeeper: "bg-amber-500",',
      "  CenterBack: 'text-tone-good',",
      "};",
      'const TIER = { S: "bg-tone-top-tint text-tone-top", A: "bg-tone-good-tint" };',
      'const BAND = { "Tiring": "text-tone-fair" };',
    ].join("\n");
    expect(vocabularyViolations("./components/squad/X.tsx", source)).toEqual([
      '2: Goalkeeper: "bg-amber-500',
      "3: CenterBack: 'text-tone-good",
      '5: S: "bg-tone-top-tint text-tone-top',
      '5: A: "bg-tone-good-tint',
      '6: "Tiring": "text-tone-fair',
    ]);
  });

  /** Given a colour map keyed by a computed key (an enum member), then it is reported too. */
  it("catches a colour map with computed keys", () => {
    const source =
      'const COLOUR = { [Position.Goalkeeper]: "bg-tone-top-tint", [Band.Critical]: "text-tone-bad" };';
    expect(vocabularyViolations("./components/squad/X.tsx", source)).toEqual([
      '1: [Position.Goalkeeper]: "bg-tone-top-tint',
      '1: [Band.Critical]: "text-tone-bad',
    ]);
  });

  /** Given a rated value tested for equality with a number, then it is reported like any comparison. */
  it("catches a rated value compared for equality with a number", () => {
    const source = [
      "if (player.condition === 70) tone = good;",
      "const capped = 99 !== player.ovr;",
    ].join("\n");
    expect(vocabularyViolations("./components/squad/X.tsx", source)).toEqual([
      "1: condition === 70",
      "2: 99 !== player.ovr",
    ]);
  });

  /** Given a map keyed by those words whose values aren't colours, then it is left alone. */
  it("leaves a vocabulary map that holds no colour alone", () => {
    const source = 'const GROUPS = { Goalkeeper: "Goalkeeper", CenterBack: "Defender", S: 90 };';
    expect(vocabularyViolations("./components/squad/X.tsx", source)).toEqual([]);
  });

  /**
   * Given a component comparing a rated value with a number, in either order
   * When rule 7 reads it
   * Then it is reported (the backend picks a rated value's tone); in a .ts helper it isn't this
   * rule's business, since a sort or a filter may compare numbers.
   */
  it("catches a rated value compared with a number in a component", () => {
    const source = [
      "const tone = player.condition >= 70 ? good : bad;",
      "if (75 <= player?.ovr) return;",
      "const old = player.age > 30;",
    ].join("\n");
    expect(vocabularyViolations("./components/squad/X.tsx", source)).toEqual([
      "1: condition >= 70",
      "2: 75 <= player?.ovr",
    ]);
    expect(vocabularyViolations("./lib/sort.ts", source)).toEqual([]);
  });

  /** Given a retired helper, then importing it is reported. */
  it("catches an import of a retired helper", () => {
    const source = 'import { getPositionColor } from "../../lib/positionColors";';
    expect(vocabularyViolations("./components/squad/X.tsx", source, ["positionColors"])).toEqual([
      '1: from "../../lib/positionColors"',
    ]);
    expect(vocabularyViolations("./components/squad/X.tsx", source, [])).toEqual([]);
  });

  /** Given a retired helper imported over several lines, or re-exported, then it is reported. */
  it("catches a retired helper in a multi-line import and a re-export", () => {
    const source = [
      "import {",
      "  getPositionColor,",
      '} from "../../lib/positionColors";',
      'export { POSITION_COLOR } from "../lib/positionColors";',
    ].join("\n");
    expect(vocabularyViolations("./components/squad/X.tsx", source, ["positionColors"])).toEqual([
      '3: from "../../lib/positionColors"',
      '4: from "../lib/positionColors"',
    ]);
  });
});
