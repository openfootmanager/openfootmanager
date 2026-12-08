import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { invoke } from "@tauri-apps/api/core";
import { describe, expect, it, vi } from "vitest";

import { resetMatchCommands } from "./matchCommands";
import PreMatchSetup from "./PreMatchSetup";
import { ratingTierClass } from "../../lib/ratingTier";
import type { FixtureData, GameStateData, LeagueData } from "../../store/gameStore";
import { useGameStore } from "../../store/gameStore";
import type { MatchSnapshot } from "./types";

// Mock the few external dependencies PreMatchSetup pulls in at render time so we
// can exercise the real component tree (the opponent scout panel in particular).
vi.mock("../../hooks/usePositionGroups", async () => {
  const { cannedPositionsModule } = await import("../../test-utils/positionTable");
  return cannedPositionsModule();
});

vi.mock("../../hooks/useRatingTiers", async () => {
  const { cannedRatingTiersModule } = await import("../../test-utils/ratingTiers");
  return cannedRatingTiersModule();
});
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("react-i18next", () => ({
  initReactI18next: { type: "3rdParty", init: () => undefined },
  useTranslation: () => ({
    t: (key: string, opts?: unknown) => {
      if (key === "tournaments.competitions.nationalCup") return "Copa Nacional";
      if (typeof opts === "string") return opts;
      if (opts && typeof opts === "object" && "defaultValue" in opts) {
        return (opts as { defaultValue: string }).defaultValue;
      }
      return key;
    },
    i18n: { language: "en" },
  }),
}));
vi.mock("../../context/ThemeContext", () => ({
  useTheme: () => ({ isDark: false, toggleTheme: vi.fn() }),
}));

function enginePlayer(over: Record<string, unknown>): Record<string, unknown> {
  return {
    id: "p",
    name: "Player",
    position: "Midfielder",
    condition: 100,
    pace: 50,
    stamina: 50,
    strength: 50,
    agility: 50,
    passing: 50,
    shooting: 50,
    tackling: 50,
    dribbling: 50,
    defending: 50,
    positioning: 50,
    vision: 50,
    decisions: 50,
    composure: 50,
    aggression: 50,
    teamwork: 50,
    leadership: 50,
    handling: 50,
    reflexes: 50,
    aerial: 50,
    ovr: 60,
    traits: [],
    ...over,
  };
}

const homePlayers = [
  enginePlayer({ id: "h-gk", name: "Home GK", position: "Goalkeeper" }),
  enginePlayer({ id: "h-df", name: "Home Def", position: "Defender" }),
  enginePlayer({ id: "h-mf", name: "Home Mid", position: "Midfielder" }),
  enginePlayer({ id: "h-fw", name: "Home Fwd", position: "Forward" }),
];
const awayPlayers = [
  enginePlayer({ id: "a-gk", name: "Away GK", position: "Goalkeeper" }),
  enginePlayer({ id: "a-fw", name: "Away Fwd", position: "Forward" }),
];

const emptySetPieces = {
  free_kick_taker: null,
  corner_taker: null,
  penalty_taker: null,
  captain: null,
};

function snapshot(awayRoster: Record<string, unknown>[] = awayPlayers): Record<string, unknown> {
  return {
    home_team: {
      id: "home1",
      name: "Home FC",
      formation: "4-4-2",
      play_style: "Balanced",
      players: homePlayers,
    },
    away_team: {
      id: "away1",
      name: "Away FC",
      formation: "4-3-3", // distinct from home, so it only appears in the opponent panel
      play_style: "Counter",
      players: awayRoster,
    },
    home_bench: [],
    away_bench: [],
    home_set_pieces: emptySetPieces,
    away_set_pieces: emptySetPieces,
  };
}

function gameState(): Record<string, unknown> {
  return {
    clock: { current_date: "2026-08-01" },
    players: [],
    teams: [
      {
        id: "home1",
        name: "Home FC",
        short_name: "HOM",
        colors: { primary: "#10b981", secondary: "#1a3a6b" },
      },
      {
        id: "away1",
        name: "Away FC",
        short_name: "AWY",
        colors: { primary: "#6366f1", secondary: "#1a3a6b" },
      },
    ],
  };
}

function renderSetup(
  currentFixture?: FixtureData,
  competitions?: LeagueData[],
  awayRoster?: Record<string, unknown>[],
) {
  const state = gameState();
  if (competitions) state.competitions = competitions;
  return render(
    <PreMatchSetup
      // The two fixtures build partial objects deliberately — this test exercises the setup
      // screen, not the full match snapshot — so the cast is the honest spelling of "stands in
      // for". It goes through `unknown` because the shapes genuinely do not overlap, and the
      // two `eslint-disable` lines it used to carry were decorative: there is no ESLint here.
      snapshot={snapshot(awayRoster) as unknown as MatchSnapshot}
      gameState={state as unknown as GameStateData}
      currentFixture={currentFixture}
      userSide="Home"
      onStart={vi.fn()}
      onUpdateSnapshot={vi.fn()}
    />,
  );
}

describe("PreMatchSetup opponent scout panel", () => {
  /** Given a pre-match token, when its player name is hovered,
   * then its summary appears outside the clipped pitch. */
  it("shows a pre-match token summary when its name is hovered", () => {
    renderSetup();
    const control = screen.getByRole("button", { name: "Home GK" });
    fireEvent.mouseEnter(within(control).getByText("HOME GK"));
    const tooltip = screen.getByRole("tooltip");
    expect(tooltip).toHaveTextContent("squad.pitchTokenTooltip");
    expect(control).not.toContainElement(tooltip);
  });

  /** Given a pre-match token, when its player control receives keyboard focus,
   * then its summary is visible and described without replacing the player's name. */
  it("keeps the pre-match player name while describing its focused token", () => {
    renderSetup();
    const control = screen.getByRole("button", { name: "Home GK" });
    act(() => control.focus());
    expect(control).toHaveFocus();
    expect(control).toHaveAccessibleName("Home GK");
    expect(control).toHaveAccessibleDescription("squad.pitchTokenTooltip");
    expect(screen.getByRole("tooltip")).toHaveTextContent("squad.pitchTokenTooltip");
    expect(screen.getByRole("tooltip")).toHaveAttribute(
      "id",
      control.getAttribute("aria-describedby"),
    );
    act(() => control.blur());
    expect(screen.queryByRole("tooltip")).not.toBeInTheDocument();
  });

  /** Given a focused player and its visible tooltip, when Escape is pressed,
   * then the tooltip closes while focus and the accessible description remain. */
  it("dismisses the focused player tooltip with Escape without moving focus", () => {
    renderSetup();
    const control = screen.getByRole("button", { name: "Home GK" });
    act(() => control.focus());
    expect(screen.getByRole("tooltip")).toBeInTheDocument();
    fireEvent.keyDown(control, { key: "Escape" });
    expect(screen.queryByRole("tooltip")).not.toBeInTheDocument();
    expect(control).toHaveFocus();
    expect(control).toHaveAccessibleDescription("squad.pitchTokenTooltip");
  });

  it("scouts the opponent squad on the Opponent tab", () => {
    renderSetup();

    // Default "Your Team" view: opponent players are not listed.
    expect(screen.queryByText("Away Fwd")).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: /Away FC/ }));

    // The opponent scout panel lists the opponent's players by name.
    expect(screen.getByText("Away GK")).toBeTruthy();
    expect(screen.getByText("Away Fwd")).toBeTruthy();
  });

  /**
   * Given opponent players rated 76 and 77 (and key stats of 76 and 77), either side of the A-tier
   *       cut-off
   * When the opponent scout panel lists them
   * Then each rating and key stat takes the colour of its backend tier (B and A).
   */
  it("colours the opponent's ratings and key stats by their backend tier", () => {
    renderSetup(undefined, undefined, [
      enginePlayer({ id: "a-b", name: "Away B", position: "Forward", ovr: 76, shooting: 76 }),
      enginePlayer({ id: "a-a", name: "Away A", position: "Forward", ovr: 77, shooting: 77 }),
    ]);

    fireEvent.click(screen.getByRole("button", { name: /Away FC/ }));

    const statsOf = (name: string, rating: string) =>
      within(screen.getByText(name).closest("div.flex") as HTMLElement)
        .getAllByText(rating)
        .filter((element) => element.className.includes("tabular-nums"));
    // The rating and the shooting stat of each player: an empty list must not pass the loops below.
    const aTier = statsOf("Away A", "77");
    const bTier = statsOf("Away B", "76");
    expect(aTier.length).toBeGreaterThanOrEqual(2);
    expect(bTier.length).toBeGreaterThanOrEqual(2);
    for (const element of aTier) {
      expect(element).toHaveClass(...ratingTierClass("A", "text").split(" "));
    }
    for (const element of bTier) {
      expect(element).toHaveClass(...ratingTierClass("B", "text").split(" "));
    }
  });

  it("shows the translated competition name for the current named cup fixture", () => {
    const fixture: FixtureData = {
      competitive: true,
      advancing_team_id: null,
      id: "cup-match",
      competition_id: "cup-2026",
      competition: "Cup",
      matchday: 1,
      date: "2026-08-01",
      home_team_id: "home1",
      away_team_id: "away1",
      status: "Scheduled",
      result: null,
    };
    renderSetup(fixture, [
      {
        id: "cup-2026",
        name: "National Cup",
        name_key: "tournaments.competitions.nationalCup",
        season: 2026,
        fixtures: [fixture],
        standings: [],
      },
    ]);

    expect(screen.getByText("Copa Nacional")).toBeInTheDocument();
  });
});

describe("PreMatchSetup auto-select", () => {
  /**
   * Given a lineup that needs two swaps, asked for while the screen shows career 7
   * When the screen comes to show career 8 between the two swaps
   * Then both swaps go out with career 7's token: the loop reads it once, when it was asked.
   */
  it("sends every swap with the token of the career it was asked in", async () => {
    const mockedInvoke = vi.mocked(invoke);
    mockedInvoke.mockReset();
    useGameStore.setState({ gameState: { career_token: 7 } as unknown as GameStateData });
    let swaps = 0;
    mockedInvoke.mockImplementation(async (command: string) => {
      if (command === "apply_match_command") {
        swaps += 1;
        if (swaps === 1) {
          useGameStore.setState({ gameState: { career_token: 8 } as unknown as GameStateData });
        }
        return snapshot();
      }
      return undefined;
    });
    const raw = snapshot() as {
      home_team: { formation: string; players: Record<string, unknown>[] };
      home_bench: Record<string, unknown>[];
    };
    raw.home_team.formation = "1-1-1";
    // Eleven on the pitch, the seven extra midfielders weak, so two of them give way to the bench.
    raw.home_team.players = [
      ...homePlayers,
      ...Array.from({ length: 7 }, (_, i) =>
        enginePlayer({ id: `weak-${i}`, name: `Weak ${i}`, position: "Midfielder", ovr: 40 }),
      ),
    ];
    raw.home_bench = [
      enginePlayer({ id: "b-df", name: "Bench Def", position: "Defender", ovr: 90 }),
      enginePlayer({ id: "b-mf", name: "Bench Mid", position: "Midfielder", ovr: 90 }),
    ];
    render(
      <PreMatchSetup
        snapshot={raw as unknown as MatchSnapshot}
        gameState={gameState() as unknown as GameStateData}
        userSide="Home"
        onStart={vi.fn()}
        onUpdateSnapshot={vi.fn()}
      />,
    );

    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "match.autoSelectXI" }));
    });

    const sent = mockedInvoke.mock.calls.filter(([command]) => command === "apply_match_command");
    expect(sent).toHaveLength(2);
    for (const [, args] of sent) {
      expect(args).toMatchObject({ careerToken: 7 });
    }
  });
});

describe("PreMatchSetup moving players", () => {
  /** The screen for career 5, whose match answers every write with a snapshot of its own. */
  function renderMovable() {
    const mockedInvoke = vi.mocked(invoke);
    mockedInvoke.mockReset();
    useGameStore.setState({ gameState: { career_token: 5 } as unknown as GameStateData });
    const answer = snapshot();
    mockedInvoke.mockImplementation(async (command: string) =>
      command === "apply_match_command" || command === "place_live_match_player"
        ? answer
        : undefined,
    );
    const onUpdateSnapshot = vi.fn();
    render(
      <PreMatchSetup
        snapshot={snapshot() as unknown as MatchSnapshot}
        gameState={gameState() as unknown as GameStateData}
        userSide="Home"
        onStart={vi.fn()}
        onUpdateSnapshot={onUpdateSnapshot}
      />,
    );
    return { mockedInvoke, onUpdateSnapshot, answer };
  }

  /**
   * Given the pre-match pitch with a midfielder and a forward in the eleven
   * When the manager picks the midfielder and then the forward
   * Then nothing is sent to the match, and the forward is now the one selected: a second pick
   *      moves the selection, as it always did, and does not swap the two.
   */
  it("moves the selection on a second pick, and swaps nobody", async () => {
    const { mockedInvoke } = renderMovable();

    fireEvent.click(screen.getByRole("button", { name: "Home Mid" }));
    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "Home Fwd" }));
    });

    expect(mockedInvoke).not.toHaveBeenCalled();
    expect(screen.getByRole("button", { name: "Home Fwd" })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
    expect(screen.getByRole("button", { name: "Home Mid" })).toHaveAttribute(
      "aria-pressed",
      "false",
    );
  });

  /**
   * Given the pre-match pitch with a midfielder and a forward in the eleven
   * When Alt and Enter are pressed on the midfielder and then on the forward
   * Then the match is given one swap command naming the two, for the manager's side, and the
   *      screen shows the match's answer: the keyboard swaps two starters without a pointer.
   */
  it("swaps two starters picked with Alt and Enter", async () => {
    const { mockedInvoke, onUpdateSnapshot, answer } = renderMovable();

    fireEvent.keyDown(screen.getByRole("button", { name: "Home Mid" }), {
      key: "Enter",
      altKey: true,
    });
    await act(async () => {
      fireEvent.keyDown(screen.getByRole("button", { name: "Home Fwd" }), {
        key: "Enter",
        altKey: true,
      });
    });

    expect(mockedInvoke).toHaveBeenCalledTimes(1);
    expect(mockedInvoke).toHaveBeenCalledWith("apply_match_command", {
      careerToken: 5,
      command: {
        SwapStarters: { side: "Home", player_a_id: "h-mf", player_b_id: "h-fw" },
      },
    });
    expect(onUpdateSnapshot).toHaveBeenCalledWith(answer);
  });

  /**
   * Given a midfielder's token with the keyboard's focus, drawn half way across and 62% up the pitch
   * When Alt and the up arrow are pressed
   * Then the match is asked to stand him two points further up for this match (the placement
   *      command, not the saved team's), and the screen shows the match's answer.
   */
  it("stands a player where he is moved, through the match's placement command", async () => {
    const { mockedInvoke, onUpdateSnapshot, answer } = renderMovable();

    await act(async () => {
      fireEvent.keyDown(screen.getByRole("button", { name: "Home Mid" }), {
        key: "ArrowUp",
        altKey: true,
      });
    });

    expect(mockedInvoke).toHaveBeenCalledTimes(1);
    expect(mockedInvoke).toHaveBeenCalledWith("place_live_match_player", {
      careerToken: 5,
      playerId: "h-mf",
      spot: { depth: 64, lateral: 50 },
    });
    expect(onUpdateSnapshot).toHaveBeenCalledWith(answer);
  });

  /**
   * Given a midfielder moved on the pre-match pitch, whose move the match has not answered yet
   * When the manager changes the formation
   * Then the match is given the change of shape only once the move has been answered: a change of
   *      shape clears every placement, so it must not overtake the move made before it.
   */
  it("sends a formation change after a move still waiting for its answer", async () => {
    const mockedInvoke = vi.mocked(invoke);
    mockedInvoke.mockReset();
    resetMatchCommands();
    useGameStore.setState({ gameState: { career_token: 5 } as unknown as GameStateData });
    let answerMove: (answer: unknown) => void = () => {};
    mockedInvoke.mockImplementation((command: string) =>
      command === "place_live_match_player"
        ? new Promise((resolve) => {
            answerMove = resolve;
          })
        : Promise.resolve(snapshot()),
    );
    const formationChangesSent = () =>
      mockedInvoke.mock.calls.filter(
        ([command, args]) =>
          command === "apply_match_command" &&
          "ChangeFormation" in (args as { command: Record<string, unknown> }).command,
      );
    render(
      <PreMatchSetup
        snapshot={snapshot() as unknown as MatchSnapshot}
        gameState={gameState() as unknown as GameStateData}
        userSide="Home"
        onStart={vi.fn()}
        onUpdateSnapshot={vi.fn()}
      />,
    );

    await act(async () => {
      fireEvent.keyDown(screen.getByRole("button", { name: "Home Mid" }), {
        key: "ArrowUp",
        altKey: true,
      });
    });
    fireEvent.click(screen.getByRole("combobox", { name: "tactics.formation" }));
    await act(async () => {
      fireEvent.click(screen.getByRole("option", { name: "4-3-3" }));
    });
    expect(formationChangesSent()).toHaveLength(0);

    await act(async () => {
      answerMove(snapshot());
    });
    expect(formationChangesSent()).toHaveLength(1);
    expect(formationChangesSent()[0][1]).toMatchObject({
      careerToken: 5,
      command: { ChangeFormation: { side: "Home", formation: "4-3-3" } },
    });
  });

  /**
   * Given the pre-match pitch
   * When it is looked at
   * Then it says how players are swapped and moved, and that it is for this match only.
   */
  it("says how to swap and move players, for this match only", () => {
    renderMovable();

    expect(screen.getByText("preMatch.pitchMoveHint")).toBeInTheDocument();
  });
});

describe("PreMatchSetup starting the match", () => {
  /** The screen for career 5; `placement` is what the match answers a player placement with. */
  function renderStartable(placement: () => Promise<unknown>) {
    const mockedInvoke = vi.mocked(invoke);
    mockedInvoke.mockReset();
    resetMatchCommands();
    useGameStore.setState({ gameState: { career_token: 5 } as unknown as GameStateData });
    mockedInvoke.mockImplementation((command: string) =>
      command === "place_live_match_player" ? placement() : Promise.resolve(snapshot()),
    );
    const onStart = vi.fn();
    render(
      <PreMatchSetup
        snapshot={snapshot() as unknown as MatchSnapshot}
        gameState={gameState() as unknown as GameStateData}
        userSide="Home"
        onStart={onStart}
        onUpdateSnapshot={vi.fn()}
      />,
    );
    return onStart;
  }
  const startButton = () => screen.getByRole("button", { name: "match.startMatch" });

  /**
   * Given a move made on the pre-match pitch that the match has not answered yet
   * When Start is pressed, twice
   * Then the match is not started until the move has been answered, and then once: a swap or a
   *      move still on its way would otherwise reach the match after kick-off and be refused,
   *      leaving the eleven the manager did not pick.
   */
  it("waits for a change still on its way, then starts the match once", async () => {
    let answerMove: (answer: unknown) => void = () => {};
    const onStart = renderStartable(
      () =>
        new Promise((resolve) => {
          answerMove = resolve;
        }),
    );
    await act(async () => {
      fireEvent.keyDown(screen.getByRole("button", { name: "Home Mid" }), {
        key: "ArrowUp",
        altKey: true,
      });
    });

    await act(async () => {
      fireEvent.click(startButton());
      fireEvent.click(startButton());
    });
    expect(onStart).not.toHaveBeenCalled();

    await act(async () => {
      answerMove(snapshot());
    });
    expect(onStart).toHaveBeenCalledTimes(1);
  });

  /**
   * Given nothing on its way to the match
   * When Start is pressed
   * Then the match is started.
   */
  it("starts the match when nothing is on its way", async () => {
    const onStart = renderStartable(() => Promise.resolve(snapshot()));

    await act(async () => {
      fireEvent.click(startButton());
    });

    expect(onStart).toHaveBeenCalledTimes(1);
  });

  /**
   * Given a move still on its way to the match, and Start pressed, so kick-off is waiting for it
   * When the manager moves another player during the wait
   * Then that move is not sent: once Start is pressed the lineup is closed, since a change made
   *      now would be sent after the ones kick-off waits for and reach a match under way.
   */
  it("closes the lineup once Start is pressed", async () => {
    let answerMove: (answer: unknown) => void = () => {};
    const onStart = renderStartable(
      () =>
        new Promise((resolve) => {
          answerMove = resolve;
        }),
    );
    const placementsSent = () =>
      vi.mocked(invoke).mock.calls.filter(([command]) => command === "place_live_match_player");
    await act(async () => {
      fireEvent.keyDown(screen.getByRole("button", { name: "Home Mid" }), {
        key: "ArrowUp",
        altKey: true,
      });
    });
    await act(async () => {
      fireEvent.click(startButton());
    });

    await act(async () => {
      fireEvent.keyDown(screen.getByRole("button", { name: "Home Fwd" }), {
        key: "ArrowUp",
        altKey: true,
      });
    });
    expect(placementsSent()).toHaveLength(1);

    await act(async () => {
      answerMove(snapshot());
    });
    expect(onStart).toHaveBeenCalledTimes(1);
    expect(placementsSent()).toHaveLength(1);
  });
});

describe("PreMatchSetup pitch tokens", () => {
  /**
   * Given the pre-match pitch, whose own-side token stands taller than the Tactics pitch's: it
   *       holds a role select under the shared token
   * When a starter's token is drawn
   * Then its place is held 4.25rem inside the top and bottom edges, and 3.25rem inside the sides:
   *      a player stood on a goal line is drawn whole, not cut off above or below.
   */
  it("holds its taller token further inside the top and bottom edges", () => {
    vi.mocked(invoke).mockReset();
    render(
      <PreMatchSetup
        snapshot={snapshot() as unknown as MatchSnapshot}
        gameState={gameState() as unknown as GameStateData}
        userSide="Home"
        onStart={vi.fn()}
        onUpdateSnapshot={vi.fn()}
      />,
    );

    const place = screen.getByRole("button", { name: "Home Mid" }).style;

    expect(place.getPropertyValue("--token-reach-y")).toBe("4.25rem");
    expect(place.getPropertyValue("--token-reach-x")).toBe("3.25rem");
  });

  /**
   * Given a match that refuses a move made on the pre-match pitch
   * When a midfielder is moved with Alt and an arrow
   * Then the pitch shows an alert saying why, instead of only snapping him back.
   */
  it("shows why the match refused a move", async () => {
    const consoleError = vi.spyOn(console, "error").mockImplementation(() => {});
    const mockedInvoke = vi.mocked(invoke);
    mockedInvoke.mockReset();
    resetMatchCommands();
    useGameStore.setState({ gameState: { career_token: 5 } as unknown as GameStateData });
    mockedInvoke.mockImplementation((command: string) =>
      command === "place_live_match_player"
        ? Promise.reject("be.error.slotSpotEmptiesALine")
        : Promise.resolve(snapshot()),
    );
    render(
      <PreMatchSetup
        snapshot={snapshot() as unknown as MatchSnapshot}
        gameState={gameState() as unknown as GameStateData}
        userSide="Home"
        onStart={vi.fn()}
        onUpdateSnapshot={vi.fn()}
      />,
    );

    await act(async () => {
      fireEvent.keyDown(screen.getByRole("button", { name: "Home Mid" }), {
        key: "ArrowUp",
        altKey: true,
      });
    });

    expect(screen.getByRole("alert").textContent).not.toBe("");
    consoleError.mockRestore();
  });
});
