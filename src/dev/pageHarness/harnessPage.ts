import { SUPPORTED_LANGUAGES, type SupportedLanguageCode } from "../../i18n";

/** `?lang=de` renders the page in that language (German has the longest labels); English otherwise. */
export function readHarnessLanguage(search: string): SupportedLanguageCode {
  const lang = new URLSearchParams(search).get("lang");
  return SUPPORTED_LANGUAGES.find((language) => language.code === lang)?.code ?? "en";
}

/** The pages the harness can mount, by the Dashboard tab each opens on. */
export const HARNESS_PAGES = {
  home: "Home",
  squad: "Squad",
  youth: "Youth",
  players: "Players",
  teams: "Teams",
  managers: "Managers",
  staff: "Staff",
  // A player's profile opens over the Players tab, as it does from a list.
  profile: "Players",
  tactics: "Tactics",
  // The inbox opens on a job offer (HARNESS_OFFERS).
  inbox: "Inbox",
  // The league shows last season's final table, as before a new season's first match.
  tournaments: "Tournaments",
} as const;
export type HarnessPage = keyof typeof HARNESS_PAGES;

function isHarnessPage(page: string | null): page is HarnessPage {
  return page !== null && Object.keys(HARNESS_PAGES).includes(page);
}

/** `?page=squad` and the like; a page the harness doesn't know is the style guide itself. */
export function readHarnessPage(search: string): HarnessPage | null {
  const page = new URLSearchParams(search).get("page");
  return isHarnessPage(page) ? page : null;
}

/**
 * The states a player's profile is in, by how the club knows him (`ofm_core::player_knowledge`):
 * its own player, a rival in its division, one a scout reported on, one it knows nothing of, a free
 * agent whose last contract ran out, and one who has retired. Each shows different facts, so each is a case of the layout check.
 */
export const HARNESS_PROFILES = [
  "own",
  "keeper",
  "injured",
  "loaned",
  "rival",
  "scouted",
  "unknown",
  "freeAgent",
  "retired",
] as const;
export type HarnessProfile = (typeof HARNESS_PROFILES)[number];

/** `?page=profile&player=rival` and the like; the club's own player when it names none. */
export function readHarnessProfile(search: string): HarnessProfile {
  const player = new URLSearchParams(search).get("player");
  return HARNESS_PROFILES.find((profile) => profile === player) ?? "own";
}

/**
 * The board's states Home's board card is drawn in (#1512): the generated career's mandate for the
 * season ahead, a manager off course and warned over results and finances, one on course, a
 * contract for the matches left after a takeover, a club in debt within its wage budget before any
 * warning, one on course on the pitch and on a final warning over its finances, an edition under way
 * before its first judged match, and an older save's objectives with no mandate. Each reads
 * differently, so each is a screenshot.
 */
export const HARNESS_BOARDS = [
  "fixture",
  "offCourse",
  "onCourse",
  "takeover",
  "inDebt",
  "finalWarning",
  "unjudged",
  "olderSave",
] as const;
export type HarnessBoard = (typeof HARNESS_BOARDS)[number];

/** `?page=home&board=offCourse` and the like; the generated career's own when it names none. */
export function readHarnessBoard(search: string): HarnessBoard {
  const board = new URLSearchParams(search).get("board");
  return HARNESS_BOARDS.find((state) => state === board) ?? "fixture";
}

/**
 * The job offers the inbox opens on (#1526), by what the offering club's board would ask: a whole
 * season's target, points from the matches left when its season is under way, and nothing, which
 * shows no preview.
 */
export const HARNESS_OFFERS = ["beforeSeason", "midSeason", "noTarget"] as const;
export type HarnessOffer = (typeof HARNESS_OFFERS)[number];

/** `?page=inbox&offer=midSeason` and the like; the offer before the season when it names none. */
export function readHarnessOffer(search: string): HarnessOffer {
  const offer = new URLSearchParams(search).get("offer");
  return HARNESS_OFFERS.find((state) => state === offer) ?? "beforeSeason";
}

/**
 * The two states of the World Editor's library the harness mounts: a library with worlds in it, and a
 * new editor with none (which says how to start).
 */
export const HARNESS_WORLD_LIBRARIES = ["populated", "empty"] as const;
export type HarnessWorldLibrary = (typeof HARNESS_WORLD_LIBRARIES)[number];

/**
 * `?page=worlds&library=empty` and the like: the World Editor's home, which is a route of its own and
 * not a dashboard tab. Null for any other page; `populated` when it names no library.
 */
export function readHarnessWorlds(search: string): HarnessWorldLibrary | null {
  const params = new URLSearchParams(search);
  if (params.get("page") !== "worlds") return null;
  return (
    HARNESS_WORLD_LIBRARIES.find((library) => library === params.get("library")) ?? "populated"
  );
}

/**
 * The live match at the minute the user's side loses a player, by who goes and what can still be done:
 * an outfielder hurt, with and without a substitution left, one sent off, the goalkeeper hurt with a
 * reserve on the bench, sent off with none, and the list of players who can go in goal.
 */
export const HARNESS_MATCHES = [
  "injured",
  "injuredNoSubs",
  "sentOff",
  "keeperInjured",
  "keeperSentOff",
  "goalkeeperPicker",
] as const;
export type HarnessMatch = (typeof HARNESS_MATCHES)[number];

/**
 * `?page=match&lost=keeperInjured` and the like: the live match, a route of its own and not a dashboard
 * tab. Null for any other page; an injured outfielder when it names no case.
 */
export function readHarnessMatch(search: string): HarnessMatch | null {
  const params = new URLSearchParams(search);
  if (params.get("page") !== "match") return null;
  return HARNESS_MATCHES.find((match) => match === params.get("lost")) ?? "injured";
}
