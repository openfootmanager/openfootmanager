import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { i18nReady } from "../../i18n";
import { ratingTierClass } from "../../lib/ratingTier";
import SquadTab from "./SquadTab";
import { riskLevels } from "./SquadTab.testMocks";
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

describe("SquadTab", () => {
  beforeEach(() => {
    resetSquadTabHarness();
  });

  /**
   * Given a centre back whom the old rule tagged a wonderkid, beside an attribute trait
   * When Squad lists him
   * Then his row shows the attribute trait and no Wonderkid chip: a list never carries it
   *      (maintainer, 1 Nov)
   */
  it("shows no Wonderkid chip in the roster", async () => {
    const state = makeGameState();
    state.players[1] = { ...state.players[1], traits: ["Wonderkid", "Speedster"] };

    renderSquadTab(state);

    // He appears in more than one place on the screen; every one of them leaves the chip off.
    expect((await screen.findAllByText("traits.Speedster.label")).length).toBeGreaterThan(0);
    expect(screen.queryAllByText("traits.Wonderkid.label")).toHaveLength(0);
  });

  /**
   * Given a player on 30 whom the backend's squad projection rates fresh
   * When Squad lists him
   * Then his condition bar is painted in the backend's tone, not in a colour picked from 30.
   */
  it("paints each condition bar in the backend's tone", async () => {
    const state = makeGameState();
    state.players = [
      makePlayer("p1", "Forward", {
        full_name: "Rated Fresh",
        match_name: "Rated Fresh",
        condition: 30,
        condition_status: { band: "Fresh", label_key: "be.condition.fresh", tone: "good" },
      }),
    ];
    renderSquadTab(state);

    const row = await screen.findByRole("row", { name: /Rated Fresh/ });
    const bar = within(row).getByRole("progressbar", { name: "common.condition" });
    expect(bar.firstElementChild).toHaveClass("bg-tone-good-solid");
    expect(bar.firstElementChild).not.toHaveClass("bg-danger-solid");
  });

  /**
   * Given a player the backend rates tiring
   * When Squad lists him
   * Then his condition says the band's word beside the bar, so the colour isn't the only sign.
   */
  it("names each player's condition band beside the bar", async () => {
    const state = makeGameState();
    state.players = [
      makePlayer("p1", "Forward", {
        match_name: "Tiring Forward",
        condition: 64,
        condition_status: { band: "Tiring", label_key: "be.condition.tiring", tone: "fair" },
      }),
    ];
    renderSquadTab(state);

    const row = await screen.findByRole("row", { name: /Tiring Forward/ });
    expect(within(row).getByText("Tiring")).toHaveClass("text-tone-fair");
  });

  /**
   * Given the squad
   * When the roster renders
   * Then it is one table named for the squad, sorted by position by default, and its headers say
   * so (aria-sort) and ask to sort by another column.
   */
  it("draws the roster as a named table whose headers say and change its sort", async () => {
    const onSortStateChange = vi.fn();
    render(
      <SquadTab
        gameState={makeGameState()}
        managerId="mgr1"
        onSelectPlayer={vi.fn()}
        onGameUpdate={vi.fn()}
        sortState={{ sortKey: "pos", sortDir: "asc" }}
        onSortStateChange={onSortStateChange}
      />,
    );

    expect(screen.getByRole("table", { name: "squad.title" })).toBeInTheDocument();
    expect(screen.getByRole("columnheader", { name: /squad\.pos/ })).toHaveAttribute(
      "aria-sort",
      "ascending",
    );
    fireEvent.click(screen.getByRole("button", { name: "common.ovr" }));
    expect(onSortStateChange).toHaveBeenCalledWith({
      sortKey: "ovr",
      sortDir: "desc",
      before: [{ sortKey: "pos", sortDir: "asc" }],
    });
  });

  /**
   * Given a squad numbered 1 to 11, and a bench defender with no shirt number
   * When the roster is sorted by number, up and then down
   * Then the numbered players run 1 to 11 and then 11 to 1, and the bench defender is the last row
   *      both times, not the first going down.
   */
  it("keeps a player with no shirt number at the foot of the roster in both directions", () => {
    const state = makeGameState();
    state.players = state.players.map((player, index) => ({
      ...player,
      jersey_number: player.id === "d5" ? null : index + 1,
    }));
    const roster = (sortDir: "asc" | "desc") => (
      <SquadTab
        gameState={state}
        managerId="mgr1"
        onSelectPlayer={vi.fn()}
        onGameUpdate={vi.fn()}
        sortState={{ sortKey: "jersey", sortDir }}
        onSortStateChange={vi.fn()}
      />
    );
    const rowNames = () =>
      within(screen.getByRole("table", { name: "squad.title" }))
        .getAllByRole("row")
        .slice(1)
        .map((row) => within(row).getAllByRole("button")[0].getAttribute("aria-label"));

    // Numbered 1 to 11 in the fixture's order: the keeper, four defenders, four midfielders, two
    // forwards.
    const numbered = ["GK1", "D1", "D2", "D3", "D4", "M1", "M2", "M3", "M4", "F1", "F2"];

    const { rerender } = render(roster("asc"));
    expect(rowNames()).toEqual([...numbered, "Bench DEF"]);

    rerender(roster("desc"));
    expect(rowNames()).toEqual([...numbered].reverse().concat("Bench DEF"));
  });

  /**
   * Given a starter, an injured bench player and a fit bench player
   * When the roster renders
   * Then the starter's row carries the starter accent, the injured player's the can't-play one,
   * and the fit bench player's none.
   */
  it("marks starters and players who can't play with the row accent", async () => {
    const state = makeGameState();
    state.players.push(
      makePlayer("inj", "Forward", {
        match_name: "Hurt Forward",
        injury: { name: "Knee bruise", days_remaining: 10 },
        match_day_eligible: false,
      }),
    );
    renderSquadTab(state);

    expect(await screen.findByRole("row", { name: /GK1/ })).toHaveAttribute(
      "data-accent",
      "selected",
    );
    expect(screen.getByRole("row", { name: /Hurt Forward/ })).toHaveAttribute(
      "data-accent",
      "danger",
    );
    expect(screen.getByRole("row", { name: /Bench DEF/ })).not.toHaveAttribute("data-accent");
  });

  /**
   * Given the squad not yet fetched, so the roster is the game state's own players, which carry no
   *       match-day verdict
   * When the roster renders
   * Then no row carries the can't-play accent: an absent verdict means not yet, not no.
   */
  it("marks no row as unable to play before the backend's verdict arrives", () => {
    const state = makeGameState();
    state.players = state.players.map((player) => ({ ...player, match_day_eligible: undefined }));
    // The squad fetch never answers: the roster stays the one drawn before it.
    mockedInvoke.mockReturnValueOnce(new Promise(() => {}));

    render(
      <SquadTab
        gameState={state}
        managerId="mgr1"
        onSelectPlayer={vi.fn()}
        onGameUpdate={vi.fn()}
      />,
    );

    expect(screen.getByRole("row", { name: /Bench DEF/ })).toBeInTheDocument();
    const redRows = screen
      .getAllByRole("row")
      .filter((row) => row.getAttribute("data-accent") === "danger");
    expect(redRows).toHaveLength(0);
  });

  /**
   * Given a starter and an injured bench player
   * When a screen reader reads their rows
   * Then the starter's says he starts, the injured player's names his injury, and each names the
   * player's nationality: none of it hidden inside the name's open button, and none of it only a
   * colour.
   */
  it("says in words who starts, who is hurt and where each is from", async () => {
    const state = makeGameState();
    state.players.push(
      makePlayer("inj", "Forward", {
        match_name: "Hurt Forward",
        nationality: "GB",
        injury: { name: "Knee bruise", days_remaining: 10 },
        match_day_eligible: false,
      }),
    );
    renderSquadTab(state);

    const starter = await screen.findByRole("row", { name: /GK1/ });
    expect(within(starter).getByText("squad.startingXi")).toBeInTheDocument();
    const hurt = screen.getByRole("row", { name: /Hurt Forward/ });
    const injury = within(hurt).getAllByRole("img", { name: /Knee bruise/ });
    expect(injury.some((badge) => badge.closest("button") === null)).toBe(true);
    const flags = within(hurt)
      .getAllByRole("img")
      .filter((img) => img.closest("button") === null);
    expect(flags.length).toBeGreaterThanOrEqual(2);
    expect(
      within(screen.getByRole("row", { name: /Bench DEF/ })).queryByText("squad.startingXi"),
    ).toBeNull();
  });

  /**
   * Given the roster
   * When a keyboard user opens a player's menu from its button
   * Then the menu opens with its items, and Escape closes it and returns focus to the button.
   */
  it("opens a player's menu from the keyboard and gives focus back on Escape", async () => {
    renderSquadTab(makeGameState());
    const [button] = await screen.findAllByRole("button", { name: /common\.playerActions/ });
    button.focus();
    expect(button).toHaveAttribute("aria-expanded", "false");
    fireEvent.click(button);
    expect(await screen.findByRole("menuitem", { name: "Renew Contract" })).toBeInTheDocument();
    // The button says its menu is open while it is, and closed again after Escape.
    expect(button).toHaveAttribute("aria-expanded", "true");
    fireEvent.keyDown(document.activeElement ?? document.body, { key: "Escape" });
    await waitFor(() =>
      expect(screen.queryByRole("menuitem", { name: "Renew Contract" })).toBeNull(),
    );
    expect(button).toHaveFocus();
    expect(button).toHaveAttribute("aria-expanded", "false");
  });

  /**
   * Given a row right-clicked with the mouse
   * When its menu opens
   * Then it opens where the pointer is.
   */
  it("opens a row's menu at the pointer on a mouse right-click", async () => {
    renderSquadTab(makeGameState());
    const row = (await screen.findByText("GK1")).closest("tr") as HTMLTableRowElement;
    fireEvent.contextMenu(row, { clientX: 50, clientY: 60 });
    const menu = await screen.findByRole("menu");
    expect(menu).toHaveStyle({ left: "50px", top: "60px" });
  });

  /**
   * Given a row's menu asked for from the keyboard (the Menu key or Shift+F10 send a right-click
   * at 0,0)
   * When it opens
   * Then it opens at the row, under its left edge, not in the window's top-left corner.
   */
  it("opens a row's menu at the row on a keyboard right-click", async () => {
    renderSquadTab(makeGameState());
    const row = (await screen.findByText("GK1")).closest("tr") as HTMLTableRowElement;
    vi.spyOn(row, "getBoundingClientRect").mockReturnValue(
      DOMRect.fromRect({ x: 120, y: 260, width: 600, height: 40 }),
    );
    fireEvent.contextMenu(row, { clientX: 0, clientY: 0 });
    const menu = await screen.findByRole("menu");
    expect(menu).toHaveStyle({ left: "120px", top: "300px" });
  });

  /**
   * Given a transfer-listed player on a stable contract and a transfer-listed one whose contract
   * is critical
   * When the roster renders
   * Then each contract shows one chip, as table C does: the listing for the first, the critical
   * stage for the second (the more urgent of the two), never two chips side by side.
   */
  it("shows one contract chip, the urgent stage before a listing", async () => {
    const state = makeGameState();
    state.players[0].transfer_listed = true;
    state.players[1].transfer_listed = true;
    riskLevels.current = { d1: "critical" };
    renderSquadTab(state);

    const listed = await screen.findByRole("row", { name: /GK1/ });
    expect(within(listed).getByText("Transfer")).toBeInTheDocument();
    expect(within(listed).queryByText("finances.contractRiskStable")).toBeNull();
    const urgent = screen.getByRole("row", { name: /D1/ });
    expect(within(urgent).getByText("Critical")).toBeInTheDocument();
    expect(within(urgent).queryByText("Transfer")).toBeNull();
  });

  /**
   * Given two senior players rated 76 and 77, either side of the A-tier cut-off
   * When the roster renders
   * Then each rating takes the colour of its backend tier (B and A).
   */
  it("colours each rating in the roster by its backend tier", async () => {
    const state = makeGameState();
    state.players = [
      makePlayer("gk1", "Goalkeeper", { ovr: 76, match_name: "Seventy Six" }),
      makePlayer("f1", "Forward", { ovr: 77, match_name: "Seventy Seven" }),
    ];
    state.teams[0].starting_xi_ids = [];

    renderSquadTab(state);

    // Each rating is a RatingChip: the number in its tier's tone, the tier in words.
    const aTier = (await screen.findByText("77")).parentElement;
    expect(aTier).toHaveClass(...ratingTierClass("A", "badge").split(" "));
    expect(screen.getByText("76").parentElement).toHaveClass(
      ...ratingTierClass("B", "badge").split(" "),
    );
    expect(
      within(screen.getByRole("row", { name: /Seventy Seven/ })).getByText(
        "common.overallRatingTier",
      ),
    ).toBeInTheDocument();
  });

  // Given a backend-called-up youth, when Squad opens, then the manager can see him.
  it("shows called-up youth in the senior roster", async () => {
    const state = makeGameState();
    state.players = [
      makePlayer("gk1", "Goalkeeper"),
      makePlayer("called", "Forward", {
        full_name: "Called Youth",
        match_name: "Called Youth",
        squad_role: "Youth",
        match_day_eligible: true,
      }),
      makePlayer("excluded", "Forward", {
        full_name: "Excluded Youth",
        match_name: "Excluded Youth",
        squad_role: "Youth",
        match_day_eligible: false,
      }),
    ];
    renderSquadTab(state);
    expect(await screen.findByRole("row", { name: /Called Youth/ })).toBeInTheDocument();
    expect(screen.queryByRole("row", { name: /Excluded Youth/ })).not.toBeInTheDocument();
  });
  it("renders only the full roster table and not the moved tactics controls", async () => {
    renderSquadTab(makeGameState());
    await act(async () => {}); // the squad has answered for this revision

    expect(screen.getByText("squad.title")).toBeInTheDocument();
    expect(screen.getByText("Bench DEF")).toBeInTheDocument();
    expect(screen.queryByText("What this changes")).not.toBeInTheDocument();
    expect(screen.queryByTestId("bench-player-d5")).not.toBeInTheDocument();
    expect(screen.queryByTestId("pitch-slot-1")).not.toBeInTheDocument();
    expect(screen.queryByText("squad.planStatus")).not.toBeInTheDocument();
    // Familiarity rides on the Position column's badges: no column of its own.
    expect(screen.getByRole("columnheader", { name: /squad\.pos/ })).toBeInTheDocument();
    expect(
      screen.queryByRole("columnheader", { name: "squad.formationFit" }),
    ).not.toBeInTheDocument();
    // The game does not tell the manager how well a player suits the play style: no column, no chip.
    expect(screen.queryByText(/styleFit/)).not.toBeInTheDocument();
    expect(screen.getByRole("columnheader", { name: "squad.traits" })).toBeInTheDocument();
    expect(screen.getByText(/squad.currentPlan/)).toBeInTheDocument();
    expect(screen.getByText("squad.coverageTitle")).toBeInTheDocument();
    expect(screen.getAllByText(/squad.needsCover/).length).toBeGreaterThan(0);
    expect(screen.queryByText(/squad.styleFitValues./)).not.toBeInTheDocument();
  });

  /**
   * Given an OVR sort, high to low, saved on the dashboard, and two forwards the backend rates 30
   *       and 90, the weaker listed first
   * When Squad opens
   * Then the 90 is drawn above the 30.
   */
  it("honors a persisted OVR sort state from the dashboard", () => {
    const gameState = makeGameState();
    // The rating is the backend's `ovr`; the list never derives one from attributes. Without it
    // both read 0, and the order would rest on how a tie falls.
    gameState.players = [
      makePlayer("low", "Forward", { match_name: "Low OVR", ovr: 30 }),
      makePlayer("high", "Forward", { match_name: "High OVR", ovr: 90 }),
    ];

    render(
      <SquadTab
        gameState={gameState}
        managerId="mgr1"
        onSelectPlayer={vi.fn()}
        onGameUpdate={vi.fn()}
        sortState={{ sortKey: "ovr", sortDir: "desc" }}
        onSortStateChange={vi.fn()}
      />,
    );

    const rowTexts = screen.getAllByRole("row").map((row) => row.textContent ?? "");
    const highIndex = rowTexts.findIndex((text) => text.includes("High OVR"));
    const lowIndex = rowTexts.findIndex((text) => text.includes("Low OVR"));

    expect(highIndex).toBeGreaterThan(-1);
    expect(lowIndex).toBeGreaterThan(-1);
    expect(highIndex).toBeLessThan(lowIndex);
  });

  /**
   * Given a strong striker and a weak goalkeeper, both in the starting XI
   * When the squad is sorted by position (the default)
   * Then the goalkeeper's row comes first: the order is the backend's table's rank, not the OVR
   *      the two would tie-break on.
   */
  it("sorts the roster by the table's position order, not by rating", () => {
    const gameState = makeGameState();
    const weak = (id: string, position: string) =>
      makePlayer(id, position, {
        match_name: id,
        attributes: {
          ...makePlayer(`base-${id}`, position).attributes,
          pace: 30,
          shooting: 30,
          passing: 30,
          dribbling: 30,
          handling: 30,
          reflexes: 30,
        },
      });
    gameState.players = [
      makePlayer("Striker Strong", "Striker", {
        match_name: "Striker Strong",
        attributes: {
          ...makePlayer("base-strong", "Striker").attributes,
          pace: 90,
          shooting: 90,
          passing: 90,
          dribbling: 90,
        },
      }),
      weak("Keeper Weak", "Goalkeeper"),
    ];

    render(
      <SquadTab
        gameState={gameState}
        managerId="mgr1"
        onSelectPlayer={vi.fn()}
        onGameUpdate={vi.fn()}
        sortState={{ sortKey: "pos", sortDir: "asc" }}
        onSortStateChange={vi.fn()}
      />,
    );

    const rowTexts = screen.getAllByRole("row").map((row) => row.textContent ?? "");
    const keeperIndex = rowTexts.findIndex((text) => text.includes("Keeper Weak"));
    const strikerIndex = rowTexts.findIndex((text) => text.includes("Striker Strong"));

    expect(keeperIndex).toBeGreaterThan(-1);
    expect(strikerIndex).toBeGreaterThan(-1);
    expect(keeperIndex).toBeLessThan(strikerIndex);
  });

  /**
   * Given a strong striker and a weak goalkeeper of the same age
   * When the squad is sorted by age, which ties
   * Then the tie keeps the roster's own order: the goalkeeper's line first, not the striker's
   *      higher rating.
   */
  it("keeps a tie in the roster's own order: line first, then rating", () => {
    const gameState = makeGameState();
    const weak = (id: string, position: string) =>
      makePlayer(id, position, {
        match_name: id,
        attributes: {
          ...makePlayer(`base-${id}`, position).attributes,
          pace: 30,
          shooting: 30,
          passing: 30,
          dribbling: 30,
          handling: 30,
          reflexes: 30,
        },
      });
    gameState.players = [
      makePlayer("Striker Strong", "Striker", {
        match_name: "Striker Strong",
        attributes: {
          ...makePlayer("base-strong", "Striker").attributes,
          pace: 90,
          shooting: 90,
          passing: 90,
          dribbling: 90,
        },
      }),
      weak("Keeper Weak", "Goalkeeper"),
    ];

    render(
      <SquadTab
        gameState={gameState}
        managerId="mgr1"
        onSelectPlayer={vi.fn()}
        onGameUpdate={vi.fn()}
        sortState={{ sortKey: "age", sortDir: "asc" }}
        onSortStateChange={vi.fn()}
      />,
    );

    const rowTexts = screen.getAllByRole("row").map((row) => row.textContent ?? "");
    const keeperIndex = rowTexts.findIndex((text) => text.includes("Keeper Weak"));
    const strikerIndex = rowTexts.findIndex((text) => text.includes("Striker Strong"));

    expect(keeperIndex).toBeGreaterThan(-1);
    expect(strikerIndex).toBeGreaterThan(-1);
    expect(keeperIndex).toBeLessThan(strikerIndex);
  });

  it("names each roster filter after its visible label", async () => {
    renderSquadTab(makeGameState());

    // Each control has to be named, or a screen reader announces unnamed fields and these queries
    // find nothing. Positions are the shared chips.
    expect(
      await screen.findByRole("textbox", { name: "players.searchPlaceholder" }),
    ).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "transfers.allPositions" })).toBeInTheDocument();
    expect(screen.getByRole("combobox", { name: "common.status" })).toBeInTheDocument();
  });

  it("keeps the same column-header node when a filter changes", async () => {
    // A header that remounts throws away focus and any in-flight transition. A component declared
    // inside the render body does it — Biome's noNestedComponentDefinitions catches that case —
    // but so does anything else that changes the header's identity, such as a key derived from
    // filter state, which no lint rule sees.
    renderSquadTab(makeGameState());

    const headerBefore = await screen.findByRole("columnheader", {
      name: "squad.jerseyNumberFull",
    });
    expect(headerBefore).toHaveTextContent("squad.jerseyNumber");

    fireEvent.change(screen.getByRole("textbox", { name: "players.searchPlaceholder" }), {
      target: { value: "z" },
    });

    await waitFor(() => {
      expect(screen.getByRole("columnheader", { name: "squad.jerseyNumberFull" })).toBe(
        headerBefore,
      );
    });
  });
});
