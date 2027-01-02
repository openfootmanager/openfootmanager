import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { i18nReady } from "../../i18n";
import SquadTab from "./SquadTab";
import { familiarityState, positionTableState } from "./SquadTab.testMocks";
import { makeGameState, makePlayer } from "./SquadTab.testFixtures";
import { mockedInvoke, renderSquadTab, resetSquadTabHarness } from "./SquadTab.testHarness";
beforeAll(async () => {
  await i18nReady;
});

vi.mock("../../hooks/useFamiliarity", async () => {
  const { familiarityModule } = await import("./SquadTab.testMocks");
  return familiarityModule();
});

vi.mock("../../hooks/usePositionGroups", async () => {
  const { positionGroupsModule } = await import("./SquadTab.testMocks");
  return positionGroupsModule();
});

vi.mock("../../hooks/useContractWarningStages", async () => {
  const { contractRiskLevelsModule } = await import("./SquadTab.testMocks");
  return contractRiskLevelsModule();
});

vi.mock("../../hooks/useMoraleBands", () => ({ useMoraleBands: () => [] }));

vi.mock("../../hooks/useRatingTiers", async () => {
  const { ratingTiersModule } = await import("./SquadTab.testMocks");
  return ratingTiersModule();
});

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(),
}));

vi.mock("react-i18next", async () => {
  const { squadTabTranslation } = await import("./SquadTab.testMocks");
  return {
    useTranslation: () => ({ t: squadTabTranslation, i18n: { language: "en" } }),
    initReactI18next: { type: "3rdParty", init: () => {} },
  };
});

describe("SquadTab lineup loading gates", () => {
  beforeEach(() => {
    resetSquadTabHarness();
  });

  /**
   * Given a starting XI in which the goalkeeper and a forward have swapped slots
   * When the roster table renders
   * Then both are read as out of position on their Position badges, with no column of their own
   *      for it; and the unswapped XI states no such thing.
   */
  it("marks a player deployed out of position on his position badge", () => {
    renderSquadTab(makeGameState());
    expect(screen.queryAllByText(/, squad\.outOfPosition$/)).toHaveLength(0);

    cleanup();
    const swapped = makeGameState();
    swapped.teams[0].starting_xi_ids = [
      "f1",
      "d1",
      "d2",
      "d3",
      "d4",
      "m1",
      "m2",
      "m3",
      "m4",
      "gk1",
      "f2",
    ];
    renderSquadTab(swapped);

    expect(screen.getAllByText(/, squad\.outOfPosition$/)).toHaveLength(2);
    // The fixture's coarse buckets read as adapted in granular slots; only the swapped pair is warned.
    const warned = screen
      .getAllByTestId("familiarity-dot")
      .filter((dot) => dot.classList.contains("bg-warning-solid"));
    expect(warned).toHaveLength(2);
  });

  const swappedXi = ["f1", "d1", "d2", "d3", "d4", "m1", "m2", "m3", "m4", "gk1", "f2"];

  /**
   * Given a starting XI in which the keeper and a forward have swapped slots, and a familiarity
   *       that has not arrived (as on every refetch after a squad change)
   * When the roster renders
   * Then no player wears a fit mark, neither the swapped pair's warning nor an "adapted" one, no
   *      count claims a number, and one status line says why lineup changes wait.
   */
  it("claims no fit before the familiarity has loaded", async () => {
    familiarityState.arrived = false;
    try {
      const state = makeGameState();
      state.teams[0].starting_xi_ids = swappedXi;
      renderSquadTab(state);

      expect(screen.queryAllByTestId("familiarity-dot")).toHaveLength(0);
      expect(screen.queryAllByText(/, squad\.outOfPosition$/)).toHaveLength(0);
      expect(screen.queryByText(/^\d+ squad\.outOfPosition$/)).toBeNull();
      expect(screen.queryByText(/^\d+ squad\.naturalFit$/)).toBeNull();
      expect(screen.getByRole("status")).toHaveTextContent("common.lineupLoading");
    } finally {
      familiarityState.arrived = true;
    }

    cleanup();
    renderSquadTab(makeGameState());
    await act(async () => {}); // the squad has answered for this revision
    expect(screen.queryByText("common.lineupLoading")).toBeNull();
  });

  /**
   * Given the same swapped XI and a keeper the backend's projection does not hold
   * When the roster renders
   * Then the forward is still warned, and the keeper wears no mark: a missing grade is not a verdict.
   */
  it("shows no fit mark for a player missing from the projection", () => {
    const state = makeGameState();
    state.teams[0].starting_xi_ids = swappedXi;
    familiarityState.players.delete("gk1");

    renderSquadTab(state);

    expect(screen.getAllByText(/, squad\.outOfPosition$/)).toHaveLength(1);
    const keeperRow = screen.getByRole("row", { name: /GK1/ });
    expect(within(keeperRow).queryByTestId("familiarity-dot")).toBeNull();
  });

  /**
   * Given the squad answered once, and then the game moved on (a new revision) with its fetch
   *       still in flight
   * When a bench player's roster menu is opened
   * Then "Make starter" is disabled and nothing is saved: the eligibility is the previous
   *      revision's until get_squad answers.
   */
  it("disables the lineup actions while a newer get_squad is in flight", async () => {
    const state = makeGameState();
    mockedInvoke
      .mockResolvedValueOnce(state.players.filter((player) => player.team_id === "team1"))
      .mockReturnValue(new Promise(() => {}));
    const props = { managerId: "mgr1", onSelectPlayer: vi.fn(), onGameUpdate: vi.fn() };
    const { rerender } = render(<SquadTab gameState={state} {...props} />);
    await act(async () => {});
    rerender(<SquadTab gameState={{ ...state }} {...props} />);

    fireEvent.contextMenu(screen.getByText("Bench DEF").closest("tr") as HTMLTableRowElement);
    const makeStarter = screen.getByRole("menuitem", { name: "squad.makeStarter" });
    expect(makeStarter).toBeDisabled();
    fireEvent.click(makeStarter);
    await act(async () => {});

    expect(mockedInvoke).not.toHaveBeenCalledWith("set_starting_xi", expect.anything());
  });

  it("shows progressive injury details in the roster", () => {
    const gameState = makeGameState();
    gameState.players[0] = makePlayer("gk1", "Goalkeeper", {
      full_name: "Injured Keeper",
      wage: 14000,
      injury: {
        name: "Knee bruise",
        days_remaining: 10,
      },
      match_day_eligible: false,
    });

    render(
      <SquadTab
        gameState={gameState}
        managerId="mgr1"
        onSelectPlayer={vi.fn()}
        onGameUpdate={vi.fn()}
      />,
    );

    // In the keeper's own row; its details repeat the folded columns for a narrow window.
    const keeperRow = screen.getByRole("row", { name: /GK1/ });
    expect(within(keeperRow).getByRole("img", { name: /Knee bruise/ })).toBeInTheDocument();
    expect(within(keeperRow).getAllByText("10d").length).toBeGreaterThan(0);
  });

  /**
   * Given a squad whose starters are all in their natural slots
   * When the familiarity has arrived and when it has not
   * Then the natural-fit count is the backend's, and absent (not "0") before it arrives: the
   *      screen neither grades the lineup itself nor claims a count while it waits.
   */
  it("counts natural fits from the backend's familiarity, and claims no count before it arrives", async () => {
    const { unmount } = render(
      <SquadTab
        gameState={makeGameState()}
        managerId="mgr1"
        onSelectPlayer={vi.fn()}
        onGameUpdate={vi.fn()}
      />,
    );
    await act(async () => {}); // the squad has answered for this revision
    // Some starters are in their natural slots (the keeper at least), so the backend's grade gives a
    // non-zero count; how many is the formation's slot order, which this test does not pin.
    expect(screen.getByText(/^[1-9]\d* squad\.naturalFit$/)).toBeInTheDocument();
    unmount();

    familiarityState.arrived = false;
    try {
      render(
        <SquadTab
          gameState={makeGameState()}
          managerId="mgr1"
          onSelectPlayer={vi.fn()}
          onGameUpdate={vi.fn()}
        />,
      );

      expect(screen.queryByText(/^\d+ squad\.naturalFit$/)).toBeNull();
    } finally {
      familiarityState.arrived = true;
    }
  });

  /**
   * Given get_squad has not answered, so no player carries a match-day verdict yet
   * When Squad is drawn from the raw game state
   * Then the saved XI is still drawn (starters are marked), and no lineup action is open: both
   *      menu items stay disabled and nothing is saved.
   */
  it("draws the saved XI before get_squad answers and saves nothing", async () => {
    const state = makeGameState();
    state.players = state.players.map((player) => ({ ...player, match_day_eligible: undefined }));
    mockedInvoke.mockReturnValue(new Promise(() => {}));

    render(
      <SquadTab
        gameState={state}
        managerId="mgr1"
        onSelectPlayer={vi.fn()}
        onGameUpdate={vi.fn()}
      />,
    );

    expect(
      within(screen.getByRole("row", { name: /GK1/ })).getByText("squad.startingXi"),
    ).toBeInTheDocument();
    expect(
      within(screen.getByRole("row", { name: /Bench DEF/ })).queryByText("squad.startingXi"),
    ).toBeNull();
    fireEvent.contextMenu(screen.getByText("Bench DEF").closest("tr") as HTMLTableRowElement);
    const makeStarter = screen.getByRole("menuitem", { name: "squad.makeStarter" });
    expect(makeStarter).toBeDisabled();
    fireEvent.click(makeStarter);
    await act(async () => {});
    expect(mockedInvoke).not.toHaveBeenCalledWith("set_starting_xi", expect.anything());
  });

  /**
   * Given the backend's familiarity has not arrived (the position table has)
   * When a bench player is made a starter from the roster context menu
   * Then nothing is saved and the item is disabled: a lineup worked out without the grade must
   *      not be written.
   */
  it("saves no lineup change before the familiarity has loaded", async () => {
    familiarityState.arrived = false;
    try {
      renderSquadTab(makeGameState());

      const benchRow = screen.getByText("Bench DEF").closest("tr");
      fireEvent.contextMenu(benchRow as HTMLTableRowElement);
      const makeStarter = screen.getByRole("menuitem", { name: "squad.makeStarter" });
      expect(makeStarter).toBeDisabled();
      fireEvent.click(makeStarter);
      await act(async () => {});

      expect(mockedInvoke).not.toHaveBeenCalledWith("set_starting_xi", expect.anything());
    } finally {
      familiarityState.arrived = true;
    }
  });

  /**
   * Given the backend's familiarity has not arrived
   * When a starter's roster menu is opened
   * Then "Send to bench" is disabled until it has.
   */
  it("disables Send to bench in a starter's menu until the familiarity has loaded", () => {
    familiarityState.arrived = false;
    try {
      renderSquadTab(makeGameState());

      const starterRow = screen.getByText("GK1").closest("tr");
      fireEvent.contextMenu(starterRow as HTMLTableRowElement);

      expect(screen.getByRole("menuitem", { name: "squad.sendToBench" })).toBeDisabled();
    } finally {
      familiarityState.arrived = true;
    }
  });

  /**
   * Given the position table has not arrived (every slot would tie, and the keeper's is first)
   * When a bench player is made a starter from the roster context menu
   * Then nothing is saved: a lineup worked out without the lines must not be written.
   */
  it("saves no lineup change before the position table has loaded", async () => {
    positionTableState.arrived = false;
    try {
      renderSquadTab(makeGameState());

      const benchRow = screen.getByText("Bench DEF").closest("tr");
      fireEvent.contextMenu(benchRow as HTMLTableRowElement);
      const makeStarter = screen.getByRole("menuitem", { name: "squad.makeStarter" });
      // Disabled, so the item says it cannot be done yet instead of silently doing nothing.
      expect(makeStarter).toBeDisabled();
      fireEvent.click(makeStarter);
      await act(async () => {});

      expect(mockedInvoke).not.toHaveBeenCalledWith("set_starting_xi", expect.anything());
    } finally {
      positionTableState.arrived = true;
    }
  });

  /**
   * Given the position table has not arrived
   * When a starter's roster menu is opened
   * Then "Send to bench" is disabled: a lineup change is not made without the lines.
   */
  it("disables Send to bench in a starter's menu until the position table has loaded", () => {
    positionTableState.arrived = false;
    try {
      renderSquadTab(makeGameState());

      const starterRow = screen.getByText("GK1").closest("tr");
      fireEvent.contextMenu(starterRow as HTMLTableRowElement);

      expect(screen.getByRole("menuitem", { name: "squad.sendToBench" })).toBeDisabled();
    } finally {
      positionTableState.arrived = true;
    }
  });

  /**
   * Given the position table loaded or not
   * When the status filter's options are opened
   * Then "needs cover" is offered once the table has loaded and not before: without the lines
   *      it would drop players it should keep.
   */
  it("offers the needs-cover filter only once the position table has loaded", async () => {
    positionTableState.arrived = false;
    try {
      const { unmount } = render(
        <SquadTab
          gameState={makeGameState()}
          managerId="mgr1"
          onSelectPlayer={vi.fn()}
          onGameUpdate={vi.fn()}
        />,
      );
      fireEvent.click(screen.getByRole("combobox", { name: "common.status" }));
      expect(screen.queryByRole("option", { name: "squad.needsCover" })).toBeNull();
      expect(screen.queryByRole("option", { name: "squad.naturalFit" })).toBeNull();
      unmount();
    } finally {
      positionTableState.arrived = true;
    }

    renderSquadTab(makeGameState());
    await act(async () => {}); // the squad has answered for this revision
    fireEvent.click(screen.getByRole("combobox", { name: "common.status" }));
    expect(screen.getByRole("option", { name: "squad.needsCover" })).toBeInTheDocument();
  });

  /**
   * Given the position table has arrived but the backend's familiarity has not
   * When Squad is drawn
   * Then no coverage is claimed (the badges, the panel and the "needs cover" filter wait), because
   *      natural starters are counted by that grade and every role would read as thin.
   */
  it("claims no coverage until the familiarity has loaded", async () => {
    familiarityState.arrived = false;
    try {
      render(
        <SquadTab
          gameState={makeGameState()}
          managerId="mgr1"
          onSelectPlayer={vi.fn()}
          onGameUpdate={vi.fn()}
        />,
      );

      expect(screen.queryByText("squad.coverageTitle")).toBeNull();
      expect(screen.queryByText(/squad\.needsCover$/)).toBeNull();
      fireEvent.click(screen.getByRole("combobox", { name: "common.status" }));
      expect(screen.queryByRole("option", { name: "squad.needsCover" })).toBeNull();
      expect(screen.queryByRole("option", { name: "squad.naturalFit" })).toBeNull();
      expect(screen.queryByRole("option", { name: "squad.outOfPosition" })).toBeNull();
    } finally {
      familiarityState.arrived = true;
    }

    cleanup();
    renderSquadTab(makeGameState());
    await act(async () => {}); // the squad has answered for this revision
    expect(screen.getByText("squad.coverageTitle")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("combobox", { name: "common.status" }));
    expect(screen.getByRole("option", { name: "squad.naturalFit" })).toBeInTheDocument();
    expect(screen.getByRole("option", { name: "squad.outOfPosition" })).toBeInTheDocument();
  });
});
