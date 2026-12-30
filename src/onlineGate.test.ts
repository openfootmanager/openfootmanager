import { describe, expect, it } from "vitest";

/**
 * The frontend opens no connection of its own (#583, slice B). The backend reaches the network
 * only through its online gate (`application::online`); a `fetch` or socket in the webview would
 * be a way around it, so none may ship. `src/dev/` is the developer harness, not the game.
 */
const sourceModules = import.meta.glob(["./**/*.ts", "./**/*.tsx"], {
  eager: true,
  import: "default",
  query: "?raw",
}) as Record<string, string>;

const NETWORK_CALLS = [
  /\bfetch\s*\(/,
  /new\s+XMLHttpRequest\b/,
  /new\s+WebSocket\b/,
  /new\s+EventSource\b/,
  /navigator\.sendBeacon\b/,
];

function shipsInTheGame(path: string): boolean {
  return !path.startsWith("./dev/") && !/\.test\.tsx?$/.test(path) && !path.includes("/test-");
}

/** The shipped modules that make a network call of their own. */
function modulesReachingTheNetwork(modules: Record<string, string>): string[] {
  return Object.entries(modules)
    .filter(([path]) => shipsInTheGame(path))
    .filter(([, source]) => NETWORK_CALLS.some((call) => call.test(source)))
    .map(([path]) => path);
}

describe("the frontend's way to the network", () => {
  /**
   * Given every module that ships in the game
   * When they are searched for a network call
   * Then there is none: the game goes online only through the backend's gate.
   */
  it("makes no network call of its own", () => {
    expect(modulesReachingTheNetwork(sourceModules)).toEqual([]);
  });

  /**
   * Given a shipped module that fetches, and the same call in the developer harness and a test
   * When the search runs
   * Then only the shipped one is reported.
   */
  it("finds a network call in shipped code and only there", () => {
    expect(
      modulesReachingTheNetwork({
        "./lib/sneaky.ts": 'await fetch("https://example.test");',
        "./dev/benchUi.ts": "await fetch(collector);",
        "./lib/sneaky.test.ts": "fetch(url);",
        "./lib/fine.ts": "const fetched = load();",
      }),
    ).toEqual(["./lib/sneaky.ts"]);
  });
});
