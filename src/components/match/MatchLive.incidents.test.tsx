// The live match stops when the manager's own side loses a player, and asks what to do (#1843).
import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { type ComponentProps, useState } from "react";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

import { ThemeProvider } from "../../context/ThemeContext";
import { i18nReady } from "../../i18n";
import type { GameStateData } from "../../store/gameStore";
import { emptyTeamStats } from "../../test-utils/teamStats";
import MatchLive from "./MatchLive";
import type {
  EnginePlayerData,
  MatchEvent,
  MatchIncident,
  MatchSnapshot,
  MinuteResult,
} from "./types";

const invokeMock = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));
vi.mock("react-i18next", () => ({
  initReactI18next: { type: "3rdParty", init: () => undefined },
  useTranslation: () => ({
    // The second argument is a default text where a screen passes a string.
    t: (key: string, options?: Record<string, unknown> | string) =>
      typeof options === "object" && !("defaultValue" in options)
        ? `${key} ${JSON.stringify(options)}`
        : key,
    i18n: { language: "en" },
  }),
}));
vi.mock("../../hooks/usePositionGroups", async () => {
  const { cannedPositionsModule } = await import("../../test-utils/positionTable");
  return cannedPositionsModule();
});
vi.mock("../../hooks/useRatingTiers", () => ({ useRatingTiers: () => () => "Rest" }));
vi.mock("../../hooks/useMoraleBands", () => ({ useMoraleBands: () => ({}) }));

// The theme provider asks the system for its colour scheme; jsdom has no matchMedia.
Object.defineProperty(window, "matchMedia", {
  writable: true,
  value: vi.fn().mockImplementation((query: string) => ({
    matches: false,
    media: query,
    onchange: null,
    addListener: vi.fn(),
    removeListener: vi.fn(),
    addEventListener: vi.fn(),
    removeEventListener: vi.fn(),
    dispatchEvent: vi.fn(),
  })),
});

const player = (id: string, name: string, position: string) =>
  ({
    id,
    name,
    position,
    ovr: 60,
    condition: 80,
    role: "Standard",
    handling: 12,
    reflexes: 21,
    positioning: 43,
  }) as EnginePlayerData;

const KEEPER = player("gk", "Keeper", "Goalkeeper");
const STOPPER = player("d1", "Stopper", "Defender");
const SCHULZ = player("m1", "Schulz", "Midfielder");
const NKOSI = player("f1", "Nkosi", "Forward");
const ELEVEN = [
  KEEPER,
  STOPPER,
  ...["d2", "d3", "d4"].map((id) => player(id, `Back ${id}`, "Defender")),
  SCHULZ,
  ...["m2", "m3", "m4"].map((id) => player(id, `Mid ${id}`, "Midfielder")),
  NKOSI,
  player("f2", "Front f2", "Forward"),
];
const RESERVE = player("b1", "Barbosa", "Goalkeeper");
const SECOND_RESERVE = player("b2", "Maes", "Goalkeeper");
const STEVENS = player("b3", "Stevens", "Midfielder");
const TAKERS = { free_kick_taker: null, corner_taker: null, penalty_taker: null, captain: null };

const PLAYING: MatchSnapshot = {
  phase: "FirstHalf",
  current_minute: 30,
  home_score: 0,
  away_score: 0,
  possession: "Home",
  ball_zone: "Midfield",
  home_team: {
    id: "home",
    name: "Home FC",
    formation: "4-4-2",
    play_style: "Balanced",
    players: ELEVEN,
  },
  away_team: {
    id: "away",
    name: "Away FC",
    formation: "4-4-2",
    play_style: "Balanced",
    players: [],
  },
  home_bench: [RESERVE, STEVENS],
  away_bench: [],
  home_possession_pct: 50,
  away_possession_pct: 50,
  events: [],
  home_subs_made: 0,
  away_subs_made: 0,
  max_subs: 5,
  home_set_pieces: TAKERS,
  away_set_pieces: TAKERS,
  substitutions: [],
  allows_extra_time: false,
  home_stats: emptyTeamStats(),
  away_stats: emptyTeamStats(),
  home_yellows: {},
  away_yellows: {},
  sent_off: [],
  injured_off: [],
  home_needs_keeper: false,
  home_can_come_on: [RESERVE.id, STEVENS.id],
};

const event = (event_type: string, player_id: string | null, minute = 31): MatchEvent => ({
  minute,
  event_type,
  side: "Home",
  zone: "Midfield",
  player_id,
  secondary_player_id: null,
});

const GAME = {
  teams: [],
  players: ELEVEN.map((starter, index) => ({ id: starter.id, jersey_number: index + 1 })),
} as unknown as GameStateData;

/** The match the backend holds: what each step leaves, and how it answers a command. */
let backend: {
  snapshot: MatchSnapshot;
  minutes: { result: MinuteResult; after: MatchSnapshot }[];
  answer: (command: Record<string, unknown>) => MatchSnapshot;
};

const minuteOf = (after: MatchSnapshot, incidents: MatchIncident[] = []): MinuteResult => ({
  minute: after.current_minute,
  phase: after.phase,
  events: after.events,
  home_score: 0,
  away_score: 0,
  possession: "Home",
  ball_zone: "Midfield",
  is_finished: after.phase === "Finished",
  incidents,
});

/** The next minute played costs the manager's side these players, and the match is then `after`. */
function nextMinuteLoses(
  lost: { player: EnginePlayerData; kind: MatchIncident["kind"] }[],
  after: Partial<MatchSnapshot> = {},
) {
  const off = (kind: MatchIncident["kind"]) =>
    lost.filter((loss) => loss.kind === kind).map((loss) => loss.player.id);
  const snapshot: MatchSnapshot = {
    ...PLAYING,
    current_minute: 31,
    sent_off: off("SentOff"),
    injured_off: off("SeriousInjury"),
    events: lost.map((loss) =>
      event(loss.kind === "SentOff" ? "RedCard" : "Injury", loss.player.id),
    ),
    home_needs_keeper: lost.some((loss) => loss.player.position === "Goalkeeper"),
    ...after,
  };
  const incidents = lost.map((loss) => ({ kind: loss.kind, player_id: loss.player.id }));
  backend.minutes.push({ result: minuteOf(snapshot, incidents), after: snapshot });
}

/** The match screen with a parent that keeps the snapshot, as the match page does. */
function MatchHost(props: ComponentProps<typeof MatchLive>) {
  const [snapshot, setSnapshot] = useState(props.snapshot);
  return <MatchLive {...props} snapshot={snapshot} onSnapshotUpdate={setSnapshot} />;
}

function renderMatch(overrides: Partial<ComponentProps<typeof MatchLive>> = {}) {
  const props: ComponentProps<typeof MatchLive> = {
    snapshot: backend.snapshot,
    gameState: GAME,
    userSide: "Home",
    isSpectator: false,
    importantEvents: [],
    preferredSpeed: "fast",
    onSnapshotUpdate: () => undefined,
    onImportantEvent: () => undefined,
    onHalfTime: vi.fn(),
    onFullTime: vi.fn(),
    ...overrides,
  };
  render(
    <ThemeProvider>
      <MatchHost {...props} />
    </ThemeProvider>,
  );
  return props;
}

const play = (ms: number) =>
  act(async () => {
    await vi.advanceTimersByTimeAsync(ms);
  });
const settle = () => play(0);
/** Plays the one minute that is due at Fast (200 ms). */
const playAMinute = () => play(250);

const steps = () => invokeMock.mock.calls.filter(([command]) => command === "step_live_match");
const commands = () =>
  invokeMock.mock.calls
    .filter(([command]) => command === "apply_match_command")
    .map(([, args]) => args.command);
const prompt = () => screen.getByRole("alertdialog");
const noPrompt = () => expect(screen.queryByRole("alertdialog")).toBeNull();
const action = (name: RegExp) => within(prompt()).getByRole("button", { name });
const board = () => screen.getByRole("dialog", { name: "match.substitutions" });
const closeBoard = () =>
  fireEvent.click(within(board()).getByRole("button", { name: "common.close" }));

const PLAY_ON = /match\.incident\.playOnWith/;
const CONTINUE = "match.continue";
const SUBSTITUTE = "match.makeSubstitution";
const PUT_IN_GOAL = /^match\.incident\.putInGoal/;

describe("MatchLive, when the manager's side loses a player", () => {
  beforeAll(async () => {
    await i18nReady;
  });
  beforeEach(() => {
    vi.useFakeTimers();
    vi.spyOn(console, "error").mockImplementation(() => {});
    backend = { snapshot: PLAYING, minutes: [], answer: () => backend.snapshot };
    invokeMock.mockReset();
    invokeMock.mockImplementation(async (command: string, args) => {
      switch (command) {
        case "step_live_match": {
          const next = backend.minutes.shift();
          if (!next) return [];
          backend.snapshot = next.after;
          return [next.result];
        }
        case "get_match_snapshot":
          return backend.snapshot;
        case "apply_match_command":
          backend.snapshot = backend.answer(args.command);
          return backend.snapshot;
        case "get_live_player_status":
          return { players: {} };
        default:
          return [];
      }
    });
  });
  afterEach(() => vi.useRealTimers());

  /**
   * Given a match playing at Fast with substitutions left
   * When an outfielder goes off with a serious injury
   * Then the match stops, names him and offers a substitution or playing on with ten, and nothing
   * about the shape.
   */
  it("stops and asks what to do about an injured outfielder", async () => {
    nextMinuteLoses([{ player: SCHULZ, kind: "SeriousInjury" }]);
    renderMatch();

    await playAMinute();
    await play(5_000);

    expect(steps()).toHaveLength(1);
    expect(prompt()).toHaveAccessibleName(/match\.incident\.injured.*"Schulz".*31/);
    expect(prompt()).toHaveAccessibleDescription(/withoutASubstitution.*10/);
    const offered = within(prompt()).getAllByRole("button");
    expect(offered).toHaveLength(2);
    expect(offered[0]).toHaveAccessibleName(SUBSTITUTE);
    expect(offered[1]).toHaveAccessibleName(/match\.incident\.playOnWith.*10/);
  });

  /**
   * Given the match stopped for an injured outfielder
   * When the manager plays on with ten
   * Then the match goes on by itself at the speed it had.
   */
  it("plays on at the speed it had", async () => {
    nextMinuteLoses([{ player: SCHULZ, kind: "SeriousInjury" }]);
    renderMatch();
    await playAMinute();

    fireEvent.click(action(PLAY_ON));
    await playAMinute();

    noPrompt();
    expect(steps()).toHaveLength(2);
    expect(screen.getByRole("radio", { name: "match.fast" })).toBeChecked();
  });

  /** Given the match stopped for an injured outfielder, when Escape is pressed, then it plays on. */
  it("takes Escape as playing on", async () => {
    nextMinuteLoses([{ player: SCHULZ, kind: "SeriousInjury" }]);
    renderMatch();
    await playAMinute();

    fireEvent.keyDown(prompt(), { key: "Escape" });
    await playAMinute();

    noPrompt();
    expect(steps()).toHaveLength(2);
  });

  /**
   * Given the match stopped for an injured outfielder
   * When the manager opens the substitutions from the prompt and closes them without a change
   * Then the injured player was chosen to come off, and the prompt is there again.
   */
  it("opens the substitutions on the injured player and asks again when nothing was changed", async () => {
    nextMinuteLoses([{ player: SCHULZ, kind: "SeriousInjury" }]);
    renderMatch();
    await playAMinute();

    fireEvent.click(action(new RegExp(SUBSTITUTE)));
    await settle();

    noPrompt();
    const eleven = within(board()).getByRole("group", { name: "substitutions.onThePitch" });
    expect(within(eleven).getByRole("button", { name: /Schulz/ })).toHaveAttribute(
      "aria-pressed",
      "true",
    );

    closeBoard();
    await play(5_000);

    expect(prompt()).toHaveAccessibleName(/"Schulz"/);
    expect(steps()).toHaveLength(1);
  });

  /**
   * Given the substitutions opened for an injured outfielder
   * When he is replaced
   * Then the prompt is answered and the match goes on.
   */
  it("goes on once the injured player is replaced", async () => {
    nextMinuteLoses([{ player: SCHULZ, kind: "SeriousInjury" }]);
    backend.answer = () => ({
      ...backend.snapshot,
      home_team: {
        ...PLAYING.home_team,
        players: ELEVEN.map((starter) => (starter.id === SCHULZ.id ? STEVENS : starter)),
      },
      home_bench: [RESERVE],
      home_subs_made: 1,
    });
    renderMatch();
    await playAMinute();

    fireEvent.click(action(new RegExp(SUBSTITUTE)));
    const bench = within(board()).getByRole("group", { name: "match.bench" });
    fireEvent.click(within(bench).getByRole("button", { name: /Stevens/ }));
    fireEvent.click(within(board()).getByRole("button", { name: /substitutions\.confirmCount/ }));
    await settle();
    await playAMinute();

    expect(commands()).toEqual([
      { Substitute: { side: "Home", player_off_id: "m1", player_on_id: "b3" } },
    ]);
    noPrompt();
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(steps()).toHaveLength(2);
  });

  /**
   * Given a side that has used all its substitutions
   * When an outfielder goes off injured
   * Then the prompt says none are left and only offers to continue.
   */
  it("says so when no substitution is left", async () => {
    nextMinuteLoses([{ player: SCHULZ, kind: "SeriousInjury" }], {
      home_subs_made: 5,
      home_can_come_on: [],
    });
    renderMatch();
    await playAMinute();

    expect(prompt()).toHaveAccessibleDescription(/noSubstitutionsLeft.*10/);
    expect(within(prompt()).getAllByRole("button")).toHaveLength(1);
    expect(action(new RegExp(CONTINUE))).toBeInTheDocument();
  });

  /**
   * Given substitutions left and nobody on the bench who may come on
   * When an outfielder goes off injured
   * Then the prompt says nobody can come on, not that the substitutions are used up.
   */
  it("says so when nobody on the bench can come on", async () => {
    nextMinuteLoses([{ player: SCHULZ, kind: "SeriousInjury" }], { home_can_come_on: [] });
    renderMatch();
    await playAMinute();

    expect(prompt()).toHaveAccessibleDescription(/nobodyCanComeOn/);
  });

  /**
   * Given an outfielder sent off
   * When the prompt opens
   * Then it offers a substitution, a change of shape and to continue.
   */
  it("offers a reshuffle when an outfielder is sent off", async () => {
    nextMinuteLoses([{ player: NKOSI, kind: "SentOff" }]);
    renderMatch();
    await playAMinute();

    expect(prompt()).toHaveAccessibleName(/match\.incident\.sentOff.*"Nkosi"/);
    const offered = within(prompt())
      .getAllByRole("button")
      .map((button) => button.textContent);
    expect(offered).toEqual([SUBSTITUTE, "match.incident.changeShape", CONTINUE]);
  });

  /**
   * Given an outfielder sent off
   * When the manager changes the formation from the prompt and closes the dialog
   * Then it opened on the Shape tab, and the change answered the prompt: the match goes on.
   */
  it("takes a change of shape as the answer to a sending-off", async () => {
    nextMinuteLoses([{ player: NKOSI, kind: "SentOff" }]);
    renderMatch();
    await playAMinute();

    fireEvent.click(action(/changeShape/));
    expect(within(board()).getByRole("tab", { name: "substitutions.tabShape" })).toHaveAttribute(
      "aria-selected",
      "true",
    );
    fireEvent.click(within(board()).getByRole("combobox", { name: "tactics.formation" }));
    fireEvent.click(screen.getByRole("option", { name: "4-5-1" }));
    await settle();
    closeBoard();
    await playAMinute();

    expect(commands()).toEqual([{ ChangeFormation: { side: "Home", formation: "4-5-1" } }]);
    noPrompt();
    expect(steps()).toHaveLength(2);
  });

  /**
   * Given a minute that costs the side two players, one injured and one sent off
   * When the match stops
   * Then one prompt names both.
   */
  it("asks once about two players lost in one minute", async () => {
    nextMinuteLoses([
      { player: SCHULZ, kind: "SeriousInjury" },
      { player: NKOSI, kind: "SentOff" },
    ]);
    renderMatch();
    await playAMinute();

    expect(prompt()).toHaveAccessibleName(/injured.*"Schulz".*sentOff.*"Nkosi"/);
    expect(prompt()).toHaveAccessibleDescription(/"players":9/);
    fireEvent.click(action(PLAY_ON));
    await settle();
    noPrompt();
  });

  /**
   * Given a goalkeeper sent off
   * When Escape is pressed on the prompt
   * Then it stays, says why, and offers no way to play on.
   */
  it("can't be dismissed while nobody is in goal", async () => {
    nextMinuteLoses([{ player: KEEPER, kind: "SentOff" }]);
    renderMatch();
    await playAMinute();

    fireEvent.keyDown(prompt(), { key: "Escape" });
    await play(5_000);

    expect(prompt()).toHaveAccessibleName(/sentOff.*"Keeper"/);
    expect(prompt()).toHaveAccessibleDescription(/match\.incident\.keeperNeeded/);
    expect(within(prompt()).queryByRole("button", { name: CONTINUE })).toBeNull();
    expect(within(prompt()).queryByRole("button", { name: PLAY_ON })).toBeNull();
    expect(steps()).toHaveLength(1);
  });

  /**
   * Given a goalkeeper sent off, and a penalty waiting for the other side, for his own or for nobody
   * When the match stops
   * Then the prompt says that whoever goes in goal faces it, only when the other side is to take it.
   */
  it.each([
    { kicker: "Away", isTold: true },
    { kicker: "Home", isTold: false },
    { kicker: null, isTold: false },
  ] as const)("says a penalty waits for an empty goal: $kicker", async ({ kicker, isTold }) => {
    nextMinuteLoses([{ player: KEEPER, kind: "SentOff" }], { penalty_to_take: kicker });
    renderMatch();
    await playAMinute();

    expect(/facesAPenalty/.test(prompt().textContent ?? "")).toBe(isTold);
  });

  /**
   * Given a goalkeeper injured and one reserve goalkeeper who can come on
   * When the manager takes the offer to bring him on
   * Then the offer named him, and the substitutions open on the injured keeper.
   */
  it("names the only reserve goalkeeper", async () => {
    nextMinuteLoses([{ player: KEEPER, kind: "SeriousInjury" }]);
    renderMatch();
    await playAMinute();

    fireEvent.click(action(/match\.incident\.bringOn .*"Barbosa"/));

    const eleven = within(board()).getByRole("group", { name: "substitutions.onThePitch" });
    expect(within(eleven).getByRole("button", { name: /Keeper/ })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
    const preview = within(board()).getByRole("region", { name: "substitutions.previewTitle" });
    expect(within(preview).getByText(/Barbosa/)).toBeInTheDocument();
  });

  /**
   * Given two reserve goalkeepers who can come on
   * When the goalkeeper is lost
   * Then the prompt offers a reserve goalkeeper without choosing between them.
   */
  it("leaves the choice between two reserve goalkeepers to the manager", async () => {
    nextMinuteLoses([{ player: KEEPER, kind: "SeriousInjury" }], {
      home_bench: [RESERVE, SECOND_RESERVE],
      home_can_come_on: [RESERVE.id, SECOND_RESERVE.id],
    });
    renderMatch();
    await playAMinute();

    expect(action(/bringOnAReserveKeeper/)).toBeInTheDocument();
    expect(within(prompt()).queryByText(/Barbosa|Maes/)).toBeNull();
  });

  /**
   * Given a lost goalkeeper and a substitution left, with or without a reserve goalkeeper to bring on
   * When the prompt opens
   * Then the main button, first and focused, is the one that fills the goal.
   */
  it.each([
    { on: "a reserve", bench: [RESERVE, STEVENS], order: [/bringOn .*"Barbosa"/, PUT_IN_GOAL] },
    { on: "no reserve", bench: [STEVENS], order: [PUT_IN_GOAL, new RegExp(SUBSTITUTE)] },
  ])("leads with what fills the goal with $on goalkeeper", async ({ bench, order }) => {
    nextMinuteLoses([{ player: KEEPER, kind: "SentOff" }], {
      home_bench: bench,
      home_can_come_on: bench.map((reserve) => reserve.id),
    });
    renderMatch();
    await playAMinute();

    const [main, second, ...others] = within(prompt()).getAllByRole("button");
    expect(main).toHaveAccessibleName(order[0]);
    expect(main).toHaveFocus();
    expect(main).toHaveClass("text-on-brand");
    expect(second).toHaveAccessibleName(order[1]);
    expect(second).not.toHaveClass("text-on-brand");
    expect(others).toEqual([]);
  });

  /**
   * Given a goalkeeper sent off with no reserve who can come on
   * When the manager chooses an outfielder and confirms
   * Then nothing was sent before the confirmation, he is put in goal, and the match goes on
   * without asking about the sent-off goalkeeper again.
   */
  it("puts the chosen outfielder in goal and goes on", async () => {
    nextMinuteLoses([{ player: KEEPER, kind: "SentOff" }], {
      home_subs_made: 5,
      home_can_come_on: [],
    });
    backend.answer = () => ({ ...backend.snapshot, home_needs_keeper: false });
    renderMatch();
    await playAMinute();
    expect(prompt()).toHaveAccessibleDescription(/noReserveKeeper/);

    fireEvent.click(action(PUT_IN_GOAL));
    const choices = within(prompt()).getAllByRole("radio");
    expect(choices).toHaveLength(10);
    expect(action(PUT_IN_GOAL)).toBeDisabled();
    fireEvent.click(within(prompt()).getByRole("radio", { name: /Stopper/ }));
    expect(commands()).toEqual([]);
    fireEvent.click(action(/confirmInGoal.*"Stopper"/));
    await settle();
    await playAMinute();

    expect(commands()).toEqual([{ PutInGoal: { side: "Home", player_id: "d1" } }]);
    noPrompt();
    expect(steps()).toHaveLength(2);
  });

  /**
   * Given an outfielder chosen for the empty goal
   * When the engine refuses him
   * Then the prompt says why and stays.
   */
  it("says why the engine refused a player for the goal", async () => {
    nextMinuteLoses([{ player: KEEPER, kind: "SentOff" }]);
    backend.answer = () => {
      throw "be.error.liveMatch.playerNotOnPitch";
    };
    renderMatch();
    await playAMinute();

    fireEvent.click(action(PUT_IN_GOAL));
    fireEvent.click(within(prompt()).getByRole("radio", { name: /Stopper/ }));
    fireEvent.click(action(/confirmInGoal/));
    await settle();

    expect(within(prompt()).getByRole("alert")).toHaveTextContent("Player not on pitch");
    expect(action(/confirmInGoal/)).toBeEnabled();
  });

  /**
   * Given the prompt for an empty goal
   * When the choice is refused and the match can't be read again, because something else has
   *      finished it or because the read failed
   * Then the screen is left for full time only if the match is gone; otherwise the prompt stays.
   */
  it.each([
    { failure: "be.error.noActiveLiveMatch", leaves: 1 },
    { failure: "the read failed", leaves: 0 },
  ])("leaves an unanswerable prompt only when the match is gone: $failure", async (gone) => {
    nextMinuteLoses([{ player: KEEPER, kind: "SentOff" }]);
    const { onFullTime } = renderMatch();
    await playAMinute();
    invokeMock.mockImplementation(async () => {
      throw gone.failure;
    });

    fireEvent.click(action(PUT_IN_GOAL));
    fireEvent.click(within(prompt()).getByRole("radio", { name: /Stopper/ }));
    fireEvent.click(action(/confirmInGoal/));
    await settle();

    expect(onFullTime).toHaveBeenCalledTimes(gone.leaves);
    expect(prompt()).toBeInTheDocument();
  });

  /**
   * Given a match that something else has finished while this screen still shows it
   * When the next minute is refused
   * Then the screen is left for full time, instead of a match that can never go on.
   */
  it("leaves a match that is gone when a minute is refused", async () => {
    const { onFullTime } = renderMatch();
    invokeMock.mockImplementation(async () => {
      throw "be.error.noActiveLiveMatch";
    });

    await playAMinute();

    expect(onFullTime).toHaveBeenCalledOnce();
  });

  /**
   * Given a goalkeeper and an outfielder both injured in one minute
   * When somebody is put in goal
   * Then the outfielder is still asked about, and that prompt can be dismissed.
   */
  it("still asks about the other injured player once the goal is filled", async () => {
    nextMinuteLoses([
      { player: KEEPER, kind: "SeriousInjury" },
      { player: SCHULZ, kind: "SeriousInjury" },
    ]);
    backend.answer = () => ({ ...backend.snapshot, home_needs_keeper: false });
    renderMatch();
    await playAMinute();

    fireEvent.click(action(PUT_IN_GOAL));
    fireEvent.click(within(prompt()).getByRole("radio", { name: /Stopper/ }));
    fireEvent.click(action(/confirmInGoal/));
    await settle();

    expect(prompt()).toHaveAccessibleName(/"Schulz"/);
    expect(prompt()).not.toHaveAccessibleName(/"Keeper"/);
    expect(action(PLAY_ON)).toBeInTheDocument();
  });

  /**
   * Given a match left while its goal was empty
   * When the match screen opens on it again, with no minute played on this screen
   * Then the prompt is there at once and no minute is asked for.
   */
  it("asks again about an empty goal when the match is reopened", async () => {
    backend.snapshot = {
      ...PLAYING,
      sent_off: [KEEPER.id],
      events: [event("SecondYellow", KEEPER.id, 12)],
      home_needs_keeper: true,
    };
    renderMatch();
    await play(5_000);

    expect(prompt()).toHaveAccessibleName(/sentOff.*"Keeper".*12/);
    expect(steps()).toHaveLength(0);
  });

  /**
   * Given a side whose goalkeeper was sent off, and whose reserve came on and is then lost too
   * When the match stops for the reserve, or the screen is opened again on that match
   * Then the prompt is about him alone, whether he was injured or sent off, in a later minute or
   *      the same one.
   */
  it.each([
    { kind: "SeriousInjury", secondAt: 60, reopened: false },
    { kind: "SentOff", secondAt: 60, reopened: false },
    { kind: "SeriousInjury", secondAt: 60, reopened: true },
    { kind: "SentOff", secondAt: 20, reopened: true },
  ] as const)(
    "asks about the last goalkeeper lost: $kind, minute $secondAt, reopened $reopened",
    async ({ kind, secondAt, reopened }) => {
      const before: MatchSnapshot = {
        ...PLAYING,
        current_minute: secondAt - 1,
        home_team: {
          ...PLAYING.home_team,
          players: [KEEPER, RESERVE, ...ELEVEN.slice(2)],
        },
        home_bench: [SECOND_RESERVE],
        home_can_come_on: [SECOND_RESERVE.id],
        sent_off: [KEEPER.id],
        events: [event("RedCard", KEEPER.id, 20)],
      };
      const after: MatchSnapshot = {
        ...before,
        current_minute: secondAt,
        sent_off: kind === "SentOff" ? [KEEPER.id, RESERVE.id] : [KEEPER.id],
        injured_off: kind === "SeriousInjury" ? [RESERVE.id] : [],
        events: [
          ...before.events,
          event(kind === "SentOff" ? "RedCard" : "Injury", RESERVE.id, secondAt),
        ],
        home_needs_keeper: true,
      };
      if (reopened) {
        backend.snapshot = after;
      } else {
        backend.snapshot = before;
        backend.minutes.push({
          result: minuteOf(after, [{ kind, player_id: RESERVE.id }]),
          after,
        });
      }
      renderMatch();
      await playAMinute();

      expect(prompt()).toHaveAccessibleName(/"Barbosa"/);
      expect(prompt()).not.toHaveAccessibleName(/"Keeper"/);
    },
  );

  /**
   * Given a side that lost its reserve goalkeeper to an injury after its first was sent off
   * When somebody is put in goal
   * Then nothing more is asked about either of them.
   */
  it("is done with both goalkeepers once the goal is filled", async () => {
    nextMinuteLoses([{ player: RESERVE, kind: "SeriousInjury" }], {
      home_team: { ...PLAYING.home_team, players: [KEEPER, RESERVE, ...ELEVEN.slice(2)] },
      sent_off: [KEEPER.id],
      events: [event("RedCard", KEEPER.id, 20), event("Injury", RESERVE.id)],
    });
    backend.answer = () => ({ ...backend.snapshot, home_needs_keeper: false });
    renderMatch();
    await playAMinute();

    fireEvent.click(action(PUT_IN_GOAL));
    fireEvent.click(within(prompt()).getByRole("radio", { name: /Schulz/ }));
    fireEvent.click(action(/confirmInGoal/));
    await settle();

    noPrompt();
  });

  /**
   * Given a screen that has not heard that the goal is empty
   * When the engine refuses the next minute
   * Then the match is read again and the prompt shows, instead of a match that will not go on.
   */
  it("reads the match again when a minute is refused", async () => {
    renderMatch();
    backend.snapshot = { ...PLAYING, injured_off: [KEEPER.id], home_needs_keeper: true };
    const answer = invokeMock.getMockImplementation();
    invokeMock.mockImplementation(async (command: string, args) => {
      if (command === "step_live_match") throw "be.error.liveMatch.noKeeper";
      return answer?.(command, args);
    });
    await playAMinute();

    expect(prompt()).toHaveAccessibleName(/"Keeper"/);
  });

  /**
   * Given a sending-off that leaves the side too few players to go on
   * When the match is abandoned in that minute
   * Then only the notice of the abandoned match shows.
   */
  it("gives way to the notice of an abandoned match", async () => {
    nextMinuteLoses([{ player: NKOSI, kind: "SentOff" }], {
      phase: "Finished",
      events: [event("RedCard", NKOSI.id), event("MatchAbandoned", null)],
    });
    renderMatch();
    await playAMinute();

    noPrompt();
    expect(screen.getByText("match.abandoned.title")).toBeInTheDocument();
  });

  /** Holds back every answer to a step until the test gives it; `refusal` refuses the step. */
  function holdBackSteps() {
    const answer = invokeMock.getMockImplementation();
    const waiting: ((refusal?: string) => void)[] = [];
    invokeMock.mockImplementation((command: string, args) => {
      if (command !== "step_live_match") return answer?.(command, args);
      return new Promise((resolve, reject) => {
        waiting.push((refusal) => (refusal ? reject(refusal) : resolve(answer?.(command, args))));
      });
    });
    return async (refusal?: string) => {
      waiting.shift()?.(refusal);
      await settle();
    };
  }
  const minute = (current_minute: number) => {
    const after = { ...PLAYING, current_minute };
    return { result: minuteOf(after), after };
  };
  const stepOnce = () => fireEvent.click(screen.getByRole("button", { name: "match.step1Min" }));

  /**
   * Given a paused match whose next minute costs the side a player
   * When Step is pressed twice before the engine has answered the first
   * Then one minute is asked for, and the prompt about that minute shows.
   */
  it("plays one minute for two quick presses of Step", async () => {
    nextMinuteLoses([{ player: SCHULZ, kind: "SeriousInjury" }]);
    backend.minutes.push(minute(32));
    const answerStep = holdBackSteps();
    renderMatch();
    fireEvent.click(screen.getByRole("button", { name: /^match\.pause/ }));

    stepOnce();
    stepOnce();
    await answerStep();
    await answerStep();

    expect(steps()).toHaveLength(1);
    expect(prompt()).toHaveAccessibleName(/"Schulz"/);
  });

  /**
   * Given a step answered only after the match was resumed and the next minute came due, with the
   *       minute it plays or with a refusal that leaves the match as it was
   * When the answer has come
   * Then the match goes on by itself.
   */
  it.each([undefined, "the engine was busy"])(
    "goes on by itself after a slow answer, refusal: %s",
    async (refusal) => {
      backend.minutes.push(minute(31));
      const answerStep = holdBackSteps();
      renderMatch();
      const speed = () => screen.getByRole("button", { name: /^match\.(pause|resume)/ });
      fireEvent.click(speed());
      stepOnce();
      fireEvent.click(speed());
      await playAMinute();
      expect(steps()).toHaveLength(1);

      await answerStep(refusal);
      // A refused step pauses the match, and the manager resumes it.
      if (refusal) fireEvent.click(speed());
      await playAMinute();

      expect(steps()).toHaveLength(2);
    },
  );

  /**
   * Given a step whose refusal pauses the match while it is still being read again
   * When the manager resumes before that read is answered, and it leaves the match as it was
   * Then the match goes on by itself.
   */
  it("goes on by itself when it was resumed during a slow read", async () => {
    const answer = invokeMock.getMockImplementation();
    let answerRead = () => {};
    invokeMock.mockImplementation((command: string, args) => {
      if (command === "step_live_match") return Promise.reject("the engine was busy");
      if (command !== "get_match_snapshot") return answer?.(command, args);
      return new Promise((resolve) => {
        answerRead = () => resolve(PLAYING);
      });
    });
    renderMatch();
    await playAMinute();
    fireEvent.click(screen.getByRole("button", { name: /^match\.resume/ }));
    await playAMinute();
    expect(steps()).toHaveLength(1);

    answerRead();
    await settle();
    await playAMinute();

    expect(steps()).toHaveLength(2);
  });

  /**
   * Given the last minute still being played when the manager opens the substitutions
   * When the match ends in it
   * Then the board closes, and the match hands over to full time by itself.
   */
  it("closes an open board when the match ends, and hands over", async () => {
    const answer = invokeMock.getMockImplementation();
    const after = { ...PLAYING, phase: "Finished", current_minute: 90 };
    let endTheMatch = () => {};
    invokeMock.mockImplementation((command: string, args) => {
      if (command !== "step_live_match") return answer?.(command, args);
      return new Promise((resolve) => {
        endTheMatch = () => {
          backend.snapshot = after;
          resolve([minuteOf(after)]);
        };
      });
    });
    const { onFullTime } = renderMatch();
    await playAMinute();
    fireEvent.click(screen.getByRole("button", { name: /match\.subs/ }));
    await settle();
    expect(board()).toBeInTheDocument();

    endTheMatch();
    await settle();
    // The hand-over timer starts only once the finished match is drawn.
    await play(700);

    expect(screen.queryByRole("dialog")).toBeNull();
    expect(onFullTime).toHaveBeenCalledOnce();
  });

  /**
   * Given the user only watching a match his own club plays in
   * When that club loses a player
   * Then nothing stops and nothing is asked.
   */
  it("asks a spectator nothing", async () => {
    nextMinuteLoses([{ player: SCHULZ, kind: "SeriousInjury" }]);
    renderMatch({ isSpectator: true });
    await playAMinute();
    await playAMinute();

    noPrompt();
    expect(steps()).toHaveLength(2);
  });

  /**
   * Given the minute that ends the first half costs the side a player
   * When the prompt is answered
   * Then half time came only after the answer, not over the prompt.
   */
  it("hands over to half time once the prompt is answered", async () => {
    nextMinuteLoses([{ player: SCHULZ, kind: "SeriousInjury" }], { phase: "HalfTime" });
    const { onHalfTime } = renderMatch();
    await playAMinute();
    await play(5_000);
    expect(prompt()).toBeInTheDocument();
    expect(onHalfTime).not.toHaveBeenCalled();

    fireEvent.click(action(PLAY_ON));
    await settle();
    await play(700);

    expect(onHalfTime).toHaveBeenCalledWith("HalfTime");
    expect(steps()).toHaveLength(1);
  });

  /**
   * Given a manager working with the keyboard
   * When the prompt opens and is answered
   * Then the focus is on its first action, and afterwards on the match's pause button.
   */
  it("takes the focus and gives it to the speed control afterwards", async () => {
    nextMinuteLoses([{ player: SCHULZ, kind: "SeriousInjury" }]);
    renderMatch();
    await playAMinute();
    expect(action(new RegExp(SUBSTITUTE))).toHaveFocus();

    fireEvent.click(action(PLAY_ON));
    await settle();

    expect(screen.getByRole("button", { name: /^match\.pause/ })).toHaveFocus();
  });
});
