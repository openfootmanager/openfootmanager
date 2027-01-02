import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { ThemeProvider } from "../../context/ThemeContext";
import type { GameStateData } from "../../store/gameStore";
import MatchLive from "./MatchLive";
import type { EngineTeamData, MatchEvent, MatchSnapshot, MinuteResult } from "./types";
import { emptyTeamStats } from "../../test-utils/teamStats";

const invokeMock = vi.hoisted(() => vi.fn());
vi.mock("../../hooks/usePositionGroups", async () => {
  const { cannedPositionsModule } = await import("../../test-utils/positionTable");
  return cannedPositionsModule();
});

vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key, i18n: { language: "en" } }),
  initReactI18next: { type: "3rdParty", init: () => {} },
}));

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

const team = (id: string): EngineTeamData =>
  ({ id, name: id, formation: "4-4-2", play_style: "Balanced", players: [] }) as EngineTeamData;

const SNAPSHOT = {
  phase: "FirstHalf",
  current_minute: 44,
  home_score: 0,
  away_score: 0,
  possession: "Home",
  ball_zone: "Midfield",
  home_team: team("home"),
  away_team: team("away"),
  home_bench: [],
  away_bench: [],
  home_possession_pct: 50,
  away_possession_pct: 50,
  events: [],
  home_subs_made: 0,
  away_subs_made: 0,
  max_subs: 5,
  home_set_pieces: {
    free_kick_taker: null,
    corner_taker: null,
    penalty_taker: null,
    captain: null,
  },
  away_set_pieces: {
    free_kick_taker: null,
    corner_taker: null,
    penalty_taker: null,
    captain: null,
  },
  substitutions: [],
  allows_extra_time: false,
  home_stats: emptyTeamStats(),
  away_stats: emptyTeamStats(),
  home_yellows: {},
  away_yellows: {},
  sent_off: [],
  injured_off: [],
} as unknown as MatchSnapshot;

const HALF_TIME: MinuteResult = {
  minute: 45,
  phase: "HalfTime",
  events: [],
  home_score: 0,
  away_score: 0,
  possession: "Home",
  ball_zone: "Midfield",
  is_finished: false,
};

const ABANDONED: MatchEvent = {
  minute: 45,
  event_type: "MatchAbandoned",
  side: "Away",
  zone: "Midfield",
  player_id: null,
  secondary_player_id: null,
};

const GAME = { teams: [], players: [] } as unknown as GameStateData;

function renderLive(overrides: Partial<React.ComponentProps<typeof MatchLive>> = {}) {
  const props = {
    snapshot: SNAPSHOT,
    gameState: GAME,
    userSide: "Home" as const,
    isSpectator: false,
    importantEvents: [],
    preferredSpeed: "fast" as const,
    onSnapshotUpdate: vi.fn(),
    onImportantEvent: vi.fn(),
    onHalfTime: vi.fn(),
    onFullTime: vi.fn(),
    ...overrides,
  };
  const view = render(
    <ThemeProvider>
      <MatchLive {...props} />
    </ThemeProvider>,
  );
  return {
    ...props,
    rerenderEvents(importantEvents: MatchEvent[]) {
      view.rerender(
        <ThemeProvider>
          <MatchLive {...props} importantEvents={importantEvents} />
        </ThemeProvider>,
      );
    },
    rerenderSnapshot(snapshot: MatchSnapshot) {
      view.rerender(
        <ThemeProvider>
          <MatchLive {...props} snapshot={snapshot} />
        </ThemeProvider>,
      );
    },
  };
}

const stepCalls = () => invokeMock.mock.calls.filter(([command]) => command === "step_live_match");

function mockScrollGeometry(
  panel: HTMLElement,
  {
    contentHeight,
    viewportHeight,
    scrollTop,
  }: { contentHeight: number; viewportHeight: number; scrollTop: number },
) {
  // jsdom has no layout: model measurements and clamping, not automatic scrolling.
  Object.defineProperties(panel, {
    clientHeight: { configurable: true, value: viewportHeight },
    scrollHeight: { configurable: true, writable: true, value: contentHeight },
    scrollTop: {
      configurable: true,
      get: () => scrollTop,
      set: (value: number) => {
        scrollTop = Math.max(0, Math.min(value, panel.scrollHeight - panel.clientHeight));
      },
    },
  });
}

describe("MatchLive", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    invokeMock.mockReset();
    invokeMock.mockImplementation(async (command: string) =>
      command === "step_live_match" ? [HALF_TIME] : SNAPSHOT,
    );
  });
  afterEach(() => vi.useRealTimers());

  /**
   * Given a long match with team controls and many key events
   * When the sidebar is rendered
   * Then only the event list flexes and scrolls, with a short-window fallback on the sidebar.
   */
  it("keeps the controls outside the independently scrolling key-event list", () => {
    const goals: MatchEvent[] = Array.from({ length: 24 }, (_, minute) => ({
      minute: minute + 1,
      event_type: "Goal",
      side: "Home",
      zone: "Midfield",
      player_id: null,
      secondary_player_id: null,
    }));
    renderLive({ importantEvents: goals });
    const sidebar = screen.getByRole("complementary");
    const list = within(sidebar).getByRole("region", { name: "match.keyEvents" });
    const heading = within(sidebar).getByRole("heading", { name: "match.keyEvents" });
    const speedControls = within(sidebar).getByRole("button", { name: /^match\.pause/ });
    const teamControls = within(sidebar).getByRole("heading", { name: "match.teamControls" });

    // jsdom cannot measure flex layout; protect the sizing and overflow contract explicitly.
    expect(sidebar).toHaveClass("flex", "flex-col", "overflow-y-auto");
    expect(speedControls.parentElement?.parentElement).toHaveClass("shrink-0");
    expect(teamControls.parentElement).toHaveClass("shrink-0");
    expect(heading.parentElement).toBe(list.parentElement);
    expect(heading).toHaveClass("shrink-0");
    expect(list.parentElement).toHaveClass("flex-1", "min-h-40", "flex", "flex-col");
    expect(list.parentElement).not.toHaveClass("shrink-0");
    expect(list).toHaveClass("min-h-0", "flex-1", "overflow-auto");
    expect(list).not.toContainElement(speedControls);
    expect(list).not.toContainElement(teamControls);
    expect(within(list).getByText("24'")).toBeInTheDocument();
    expect(within(list).getByText("13'")).toBeInTheDocument();
    expect(within(list).queryByText("12'")).toBeNull();
  });

  /** Given the key-events sidebar, when its list receives focus, then it is named and visibly focused. */
  it("gives keyboard users a named focus target for scrolling key events", () => {
    renderLive();
    const list = screen.getByRole("region", { name: "match.keyEvents" });

    expect(list).toHaveAttribute("tabindex", "0");
    expect(list).toHaveClass("focus-visible:ring-2", "focus-visible:ring-focus");
    act(() => list.focus());
    expect(list).toHaveFocus();
  });

  /**
   * Given the commentary's scrollable panel is at the bottom of its history
   * When a new play arrives and the history grows
   * Then that panel scrolls to the new bottom, revealing the latest play.
   */
  it("scrolls the commentary panel to the latest play when a new event arrives", () => {
    const kickoff: MatchEvent = {
      minute: 0,
      event_type: "KickOff",
      side: "Home",
      zone: "Midfield",
      player_id: null,
      secondary_player_id: null,
    };
    const { rerenderEvents } = renderLive({ importantEvents: [kickoff] });
    const panel = screen.getByRole("region", { name: "match.events" });

    mockScrollGeometry(panel, { contentHeight: 600, viewportHeight: 240, scrollTop: 360 });
    fireEvent.scroll(panel);
    Object.defineProperty(panel, "scrollHeight", { value: 720 });

    rerenderEvents([kickoff, { ...kickoff, minute: 1, event_type: "Foul" }]);

    expect(screen.getByText("1'")).toBeInTheDocument();
    expect(panel.scrollTop).toBe(480);
  });

  /**
   * Given a match that is being played
   * When a minute abandons it because the away side fell short
   * Then the screen stays until the manager moves on, instead of leaving by itself
   */
  it("waits for the manager when the match is abandoned", async () => {
    const abandoned: MinuteResult = {
      ...HALF_TIME,
      phase: "Finished",
      is_finished: true,
      events: [ABANDONED],
    };
    invokeMock.mockImplementation(async (command: string) =>
      command === "step_live_match" ? [abandoned] : SNAPSHOT,
    );
    const { onFullTime, onImportantEvent } = renderLive();

    await act(() => vi.advanceTimersByTimeAsync(10_000));
    // A hand-over timer starts only once the first `act` has drawn the abandoned match.
    await act(() => vi.advanceTimersByTimeAsync(10_000));

    expect(onImportantEvent).toHaveBeenCalledWith(ABANDONED);
    expect(onFullTime).not.toHaveBeenCalled();
  });

  /**
   * Given a match that has just been abandoned
   * When the manager reads why and continues
   * Then the match screen hands over to what follows full time
   */
  it("says why an abandoned match ended and moves on from there", () => {
    const { onFullTime } = renderLive({
      snapshot: { ...SNAPSHOT, phase: "Finished", events: [ABANDONED] },
    });

    const notice = screen.getByRole("alert");
    expect(notice).toHaveTextContent("match.abandoned.oneShort");
    fireEvent.click(within(notice).getByRole("button", { name: "match.continue" }));

    expect(onFullTime).toHaveBeenCalledOnce();
  });

  /**
   * Given the substitutions open when the match is abandoned
   * When the board closes by itself
   * Then the focus is on the notice's Continue, not on the speed control behind it.
   */
  it("puts the focus on Continue when an abandoned match closes the board", () => {
    invokeMock.mockImplementation(async (command: string) =>
      command === "get_live_player_status" ? { players: {} } : [],
    );
    const { rerenderSnapshot } = renderLive();
    const subs = screen.getByRole("button", { name: /match\.subs/ });
    subs.focus();
    fireEvent.click(subs);
    expect(screen.getByRole("dialog")).toContainElement(document.activeElement as HTMLElement);

    rerenderSnapshot({ ...SNAPSHOT, phase: "Finished", events: [ABANDONED] });

    expect(screen.queryByRole("dialog")).toBeNull();
    const notice = screen.getByRole("alert");
    expect(within(notice).getByRole("button", { name: "match.continue" })).toHaveFocus();
  });

  /** Given older plays are being read, when new plays arrive, then the reading position stays put. */
  it("preserves the reading position when new commentary arrives", () => {
    const { rerenderEvents } = renderLive();
    const panel = screen.getByRole("region", { name: "match.events" });
    mockScrollGeometry(panel, { contentHeight: 600, viewportHeight: 240, scrollTop: 120 });
    fireEvent.scroll(panel);
    const event: MatchEvent = {
      minute: 1,
      event_type: "Foul",
      side: "Home",
      zone: "Midfield",
      player_id: null,
      secondary_player_id: null,
    };
    Object.defineProperty(panel, "scrollHeight", { value: 720 });
    rerenderEvents([event]);
    expect(screen.getByText("1'")).toBeInTheDocument();
    expect(panel.scrollTop).toBe(120);
    Object.defineProperty(panel, "scrollHeight", { value: 840 });
    rerenderEvents([event, { ...event, minute: 2 }]);
    expect(panel.scrollTop).toBe(120);
  });

  /** Given following was paused by scrolling up, when the user reaches the bottom, then new plays are followed. */
  it("resumes following after scrolling back to the bottom", () => {
    const { rerenderEvents } = renderLive();
    const panel = screen.getByRole("region", { name: "match.events" });
    mockScrollGeometry(panel, { contentHeight: 600, viewportHeight: 240, scrollTop: 120 });
    fireEvent.scroll(panel);
    panel.scrollTop = 360;
    fireEvent.scroll(panel);
    Object.defineProperty(panel, "scrollHeight", { value: 720 });
    rerenderEvents([
      {
        minute: 1,
        event_type: "Foul",
        side: "Home",
        zone: "Midfield",
        player_id: null,
        secondary_player_id: null,
      },
    ]);
    expect(panel.scrollTop).toBe(480);
  });

  /**
   * Given the reader has scrolled up to review earlier commentary
   * When they use the Back to live action
   * Then the history returns to the latest play, the action goes away, and new plays follow again.
   */
  it("offers Back to live while reading older commentary and resumes following", () => {
    const { rerenderEvents } = renderLive();
    const panel = screen.getByRole("region", { name: "match.events" });

    mockScrollGeometry(panel, { contentHeight: 600, viewportHeight: 240, scrollTop: 120 });
    fireEvent.scroll(panel);

    const back = screen.getByRole("button", { name: "match.backToLive" });
    back.focus();
    fireEvent.click(back);

    expect(panel.scrollTop).toBe(360);
    expect(panel).toHaveFocus();
    expect(screen.queryByRole("button", { name: "match.backToLive" })).toBeNull();

    Object.defineProperty(panel, "scrollHeight", { value: 720 });
    rerenderEvents([
      {
        minute: 1,
        event_type: "Foul",
        side: "Home",
        zone: "Midfield",
        player_id: null,
        secondary_player_id: null,
      },
    ]);

    expect(panel.scrollTop).toBe(480);
  });

  /** Given the latest play is already in view, when commentary renders, then no Back to live action is offered. */
  it("offers no Back to live while the latest play is in view", () => {
    renderLive();

    expect(screen.queryByRole("button", { name: "match.backToLive" })).toBeNull();
  });

  /**
   * Given the reader is following the latest play at the bottom
   * When the feed grows and the resize observer runs before the auto-follow effect
   * Then following stays on and the next play still scrolls into view.
   */
  it("keeps following when the feed grows at the bottom", () => {
    const original = window.ResizeObserver;
    let notify: (() => void) | null = null;
    const observed: Element[] = [];
    class Observer {
      constructor(callback: ResizeObserverCallback) {
        notify = () => callback([], this as unknown as ResizeObserver);
      }
      observe(target: Element) {
        observed.push(target);
      }
      unobserve() {}
      disconnect() {}
    }
    window.ResizeObserver = Observer as unknown as typeof ResizeObserver;

    try {
      const { rerenderEvents } = renderLive();
      const panel = screen.getByRole("region", { name: "match.events" });
      mockScrollGeometry(panel, { contentHeight: 600, viewportHeight: 240, scrollTop: 360 });
      fireEvent.scroll(panel);
      expect(observed).toContain(panel);

      Object.defineProperty(panel, "scrollHeight", { configurable: true, value: 720 });
      act(() => notify?.());

      rerenderEvents([
        {
          minute: 1,
          event_type: "Foul",
          side: "Home",
          zone: "Midfield",
          player_id: null,
          secondary_player_id: null,
        },
      ]);

      expect(panel.scrollTop).toBe(480);
    } finally {
      window.ResizeObserver = original;
    }
  });

  /**
   * Given the reader paused following by scrolling up
   * When the viewport grows and the unchanged scrollTop reaches the bottom
   * Then following resumes and the Back to live action goes away.
   */
  it("resumes following when the viewport grows to the bottom", () => {
    const original = window.ResizeObserver;
    let notify: (() => void) | null = null;
    class Observer {
      constructor(callback: ResizeObserverCallback) {
        notify = () => callback([], this as unknown as ResizeObserver);
      }
      observe() {}
      unobserve() {}
      disconnect() {}
    }
    window.ResizeObserver = Observer as unknown as typeof ResizeObserver;

    try {
      const { rerenderEvents } = renderLive();
      const panel = screen.getByRole("region", { name: "match.events" });
      mockScrollGeometry(panel, { contentHeight: 600, viewportHeight: 240, scrollTop: 120 });
      fireEvent.scroll(panel);
      expect(screen.getByRole("button", { name: "match.backToLive" })).toBeInTheDocument();

      Object.defineProperty(panel, "clientHeight", { configurable: true, value: 480 });
      act(() => notify?.());

      expect(screen.queryByRole("button", { name: "match.backToLive" })).toBeNull();

      // Following resumed, not just the button hidden: a later play scrolls to the new bottom.
      Object.defineProperty(panel, "scrollHeight", { configurable: true, value: 720 });
      rerenderEvents([
        {
          minute: 1,
          event_type: "Foul",
          side: "Home",
          zone: "Midfield",
          player_id: null,
          secondary_player_id: null,
        },
      ]);
      // The panel's maximum scrollTop (720 content - 480 viewport): following resumed, not just
      // the button hidden, so a later play still scrolls to the bottom.
      expect(panel.scrollTop).toBe(240);
    } finally {
      window.ResizeObserver = original;
    }
  });

  /**
   * Given the reader is following at the bottom of the history
   * When the viewport shrinks
   * Then the latest play stays in view: the unchanged scrollTop is no longer the bottom.
   */
  it("stays pinned to the latest play when the viewport shrinks", () => {
    const original = window.ResizeObserver;
    let notify: (() => void) | null = null;
    class Observer {
      constructor(callback: ResizeObserverCallback) {
        notify = () => callback([], this as unknown as ResizeObserver);
      }
      observe() {}
      unobserve() {}
      disconnect() {}
    }
    window.ResizeObserver = Observer as unknown as typeof ResizeObserver;

    try {
      renderLive();
      const panel = screen.getByRole("region", { name: "match.events" });
      mockScrollGeometry(panel, { contentHeight: 600, viewportHeight: 240, scrollTop: 360 });
      fireEvent.scroll(panel);

      Object.defineProperty(panel, "clientHeight", { configurable: true, value: 200 });
      act(() => notify?.());

      expect(panel.scrollTop).toBe(400);
    } finally {
      window.ResizeObserver = original;
    }
  });

  /**
   * Given the reader paused following and pressed Back to live
   * When a new play arrives before its queued scroll event is dispatched
   * Then the stale event does not end following, and the new play is scrolled to.
   */
  it("keeps following when Back to live's scroll lands after a new play", () => {
    const { rerenderEvents } = renderLive();
    const panel = screen.getByRole("region", { name: "match.events" });
    mockScrollGeometry(panel, { contentHeight: 600, viewportHeight: 240, scrollTop: 120 });
    fireEvent.scroll(panel);

    fireEvent.click(screen.getByRole("button", { name: "match.backToLive" }));
    expect(panel.scrollTop).toBe(360);

    Object.defineProperty(panel, "scrollHeight", { configurable: true, value: 840 });
    fireEvent.scroll(panel); // the queued event, still at the old bottom

    rerenderEvents([
      {
        minute: 1,
        event_type: "Foul",
        side: "Home",
        zone: "Midfield",
        player_id: null,
        secondary_player_id: null,
      },
    ]);

    expect(panel.scrollTop).toBe(600);
    expect(screen.queryByRole("button", { name: "match.backToLive" })).toBeNull();
  });

  /**
   * Given Back to live owns keyboard focus
   * When the viewport grows until the history fits and the action disappears without a click
   * Then focus stays in the commentary history rather than falling to the page.
   */
  it("keeps focus in the history when Back to live disappears without a click", () => {
    const original = window.ResizeObserver;
    let notify: (() => void) | null = null;
    class Observer {
      constructor(callback: ResizeObserverCallback) {
        notify = () => callback([], this as unknown as ResizeObserver);
      }
      observe() {}
      unobserve() {}
      disconnect() {}
    }
    window.ResizeObserver = Observer as unknown as typeof ResizeObserver;

    try {
      renderLive();
      const panel = screen.getByRole("region", { name: "match.events" });
      mockScrollGeometry(panel, { contentHeight: 600, viewportHeight: 240, scrollTop: 120 });
      fireEvent.scroll(panel);
      screen.getByRole("button", { name: "match.backToLive" }).focus();

      Object.defineProperty(panel, "clientHeight", { configurable: true, value: 480 });
      act(() => notify?.());

      expect(screen.queryByRole("button", { name: "match.backToLive" })).toBeNull();
      expect(panel).toHaveFocus();
    } finally {
      window.ResizeObserver = original;
    }
  });

  /**
   * Given the reader paused following by scrolling up
   * When the panel grows until the whole history fits
   * Then the latest play is in view again, so the Back to live action goes away.
   */
  it("hides Back to live when the panel grows to fit the history", () => {
    const original = window.ResizeObserver;
    let notify: (() => void) | null = null;
    class Observer {
      constructor(callback: ResizeObserverCallback) {
        notify = () => callback([], this as unknown as ResizeObserver);
      }
      observe() {}
      unobserve() {}
      disconnect() {}
    }
    window.ResizeObserver = Observer as unknown as typeof ResizeObserver;

    try {
      renderLive();
      const panel = screen.getByRole("region", { name: "match.events" });
      mockScrollGeometry(panel, { contentHeight: 600, viewportHeight: 240, scrollTop: 120 });
      fireEvent.scroll(panel);
      expect(screen.getByRole("button", { name: "match.backToLive" })).toBeInTheDocument();

      Object.defineProperty(panel, "scrollHeight", { configurable: true, value: 240 });
      act(() => notify?.());

      expect(screen.queryByRole("button", { name: "match.backToLive" })).toBeNull();
    } finally {
      window.ResizeObserver = original;
    }
  });

  /**
   * Given the user is viewing statistics with commentary already available
   * When they return to commentary without another event arriving
   * Then the commentary panel follows the latest play.
   */
  it("follows the latest play when returning from statistics to commentary", () => {
    renderLive({
      importantEvents: [
        {
          minute: 1,
          event_type: "Foul",
          side: "Home",
          zone: "Midfield",
          player_id: null,
          secondary_player_id: null,
        },
      ],
    });
    const history = screen.getByRole("region", { name: "match.events" });
    mockScrollGeometry(history, { contentHeight: 600, viewportHeight: 240, scrollTop: 120 });
    fireEvent.scroll(history);
    fireEvent.click(screen.getByRole("button", { name: "match.stats" }));
    const panel = screen.getByRole("region", { name: "match.stats" });
    mockScrollGeometry(panel, { contentHeight: 720, viewportHeight: 240, scrollTop: 0 });

    fireEvent.click(screen.getByRole("button", { name: "match.events" }));

    expect(screen.getByRole("region", { name: "match.events" }).scrollTop).toBe(480);
  });

  /** Given commentary is scrolled down, when another tab opens, then it starts at the top. */
  it.each(["lineups", "stats"])("opens %s at the top after leaving commentary", (tab) => {
    renderLive();
    const panel = screen.getByRole("region", { name: "match.events" });
    mockScrollGeometry(panel, { contentHeight: 1200, viewportHeight: 240, scrollTop: 960 });
    fireEvent.scroll(panel);
    fireEvent.click(screen.getByRole("button", { name: `match.${tab}` }));
    expect(screen.getByRole("region", { name: `match.${tab}` }).scrollTop).toBe(0);
  });

  /**
   * Given the user has scrolled through the statistics panel
   * When another commentary event arrives
   * Then the statistics panel keeps its reading position.
   */
  it("does not scroll statistics when a commentary event arrives", () => {
    const { rerenderEvents } = renderLive();
    fireEvent.click(screen.getByRole("button", { name: "match.stats" }));
    const panel = screen.getByRole("region", { name: "match.stats" });
    Object.defineProperty(panel, "scrollHeight", { configurable: true, value: 720 });
    panel.scrollTop = 120;

    rerenderEvents([
      {
        minute: 1,
        event_type: "Foul",
        side: "Home",
        zone: "Midfield",
        player_id: null,
        secondary_player_id: null,
      },
    ]);

    expect(panel.scrollTop).toBe(120);
  });

  /**
   * Given a match at Fast that has just reached half time (the break shows 600ms later)
   * When Space is pressed inside that window
   * Then the match doesn't step on into the second half, and the break still shows: before the fix
   * Space resumed it and the next step started the second half before the team talk.
   */
  it("doesn't step past half time when Space is pressed before the break shows", async () => {
    const props = renderLive();
    await act(async () => {
      await vi.advanceTimersByTimeAsync(250);
    });
    expect(stepCalls()).toHaveLength(1);

    fireEvent.keyDown(document.body, { key: " ", code: "Space" });
    fireEvent.click(screen.getByRole("button", { name: "match.step1Min" }));
    await act(async () => {
      await vi.advanceTimersByTimeAsync(500);
    });
    expect(stepCalls()).toHaveLength(1);

    await act(async () => {
      await vi.advanceTimersByTimeAsync(200);
    });
    expect(props.onHalfTime).toHaveBeenCalledWith("HalfTime");
    expect(stepCalls()).toHaveLength(1);
  });

  /**
   * Given the substitutions panel open over the match
   * When Space is pressed
   * Then the match isn't paused or resumed behind the dialog.
   */
  it("leaves Space alone while the substitutions panel is open", async () => {
    invokeMock.mockImplementation(async () => []);
    renderLive();
    fireEvent.click(screen.getByRole("button", { name: /match\.subs/ }));
    // The open dialog hides the rest of the screen from the accessibility tree, hence `hidden`;
    // a hidden query also counts the button's aria-hidden key hint, hence the prefix.
    const pause = { name: /^match\.pause/, hidden: true };
    expect(screen.getByRole("button", pause)).toBeInTheDocument();

    fireEvent.keyDown(document.body, { key: " ", code: "Space" });

    expect(screen.getByRole("button", pause)).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /^match\.resume/, hidden: true })).toBeNull();
  });

  /**
   * Given a match the user is playing in
   * When the substitutions control is pressed
   * Then the new substitutions dialog opens and asks the backend for the players' live condition.
   */
  it("opens the substitutions dialog and reads the players' live status", async () => {
    invokeMock.mockImplementation(async (command: string) =>
      command === "get_live_player_status" ? { players: {} } : [],
    );
    renderLive();

    fireEvent.click(screen.getByRole("button", { name: /match\.subs/ }));

    expect(screen.getByRole("dialog", { name: "match.substitutions" })).toBeInTheDocument();
    expect(invokeMock).toHaveBeenCalledWith("get_live_player_status");
  });

  /**
   * Given the engine refusing a formation change
   * When the manager picks another formation in the sidebar
   * Then the refusal is shown there as text, instead of nothing happening.
   */
  it("shows a refused formation change in the sidebar", async () => {
    vi.useRealTimers();
    vi.spyOn(console, "error").mockImplementation(() => {});
    invokeMock.mockImplementation(async (command: string) => {
      if (command === "apply_match_command") throw "be.error.noActiveLiveMatch";
      return [];
    });
    renderLive();

    fireEvent.click(screen.getByRole("button", { name: "4-3-3" }));

    expect(await screen.findByRole("alert")).toHaveTextContent("match.shapeNotChanged");
  });

  /**
   * Given the one-step pause at the end of extra time, where the engine refuses substitutions
   * When the match screen is shown
   * Then the substitutions control is disabled, instead of opening a panel whose every change
   *      comes back refused.
   */
  it("closes the substitutions control at the end of extra time", () => {
    renderLive({ snapshot: { ...SNAPSHOT, phase: "ExtraTimeEnd" } as typeof SNAPSHOT });

    const subs = screen.getByRole("button", { name: /match\.subs/ });

    expect(subs).toBeDisabled();
    fireEvent.click(subs);
    expect(screen.queryByRole("dialog", { hidden: true })).toBeNull();
  });

  /**
   * Given the substitutions control closed at the end of extra time
   * When the match screen is shown
   * Then the reason is on the screen and described to the button, not only in a tooltip that a
   *      keyboard or touch user cannot reach.
   */
  it("says why the substitutions control is closed, as visible text", () => {
    renderLive({ snapshot: { ...SNAPSHOT, phase: "ExtraTimeEnd" } as typeof SNAPSHOT });

    const subs = screen.getByRole("button", { name: /match\.subs/ });

    expect(screen.getByText("match.subsClosed")).toBeVisible();
    expect(subs).toHaveAccessibleDescription("match.subsClosed");
  });

  /**
   * Given a match that has finished, which the screen still shows for a moment
   * When the manager looks at the team controls
   * Then none of them takes a change any more, and no reason about extra time is given.
   */
  it("closes the team controls once the match is over", () => {
    renderLive({ snapshot: { ...SNAPSHOT, phase: "Finished" } as typeof SNAPSHOT });

    for (const name of [/match\.subs/, "4-3-3", "common.playStyles.Attacking"]) {
      expect(screen.getByRole("button", { name })).toBeDisabled();
    }
    expect(screen.queryByText("match.subsClosed")).toBeNull();
  });

  /**
   * Given the break between the two halves of extra time, where substitutions are allowed
   * When the match screen is shown
   * Then the substitutions control stays open: only the end of extra time closes it.
   */
  it("keeps the substitutions control open at the break in extra time", () => {
    renderLive({ snapshot: { ...SNAPSHOT, phase: "ExtraTimeHalfTime" } as typeof SNAPSHOT });

    const subs = screen.getByRole("button", { name: /match\.subs/ });

    expect(subs).toBeEnabled();
    expect(subs).not.toHaveAccessibleDescription();
    expect(screen.queryByText("match.subsClosed")).toBeNull();
  });
});
