import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { i18nReady } from "../../i18n";
import { riskLevels } from "./SquadTab.testMocks";
import { makeGameState } from "./SquadTab.testFixtures";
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

describe("SquadTab roster menus", () => {
  beforeEach(() => {
    resetSquadTabHarness();
  });

  it("shows contract risk badge for expiring players and opens renewal from context menu", async () => {
    const onSelectPlayer = vi.fn();
    const gameState = makeGameState();
    gameState.clock.current_date = "2026-08-01";
    gameState.players[0].contract_end = "2026-10-15";
    riskLevels.current = { gk1: "critical" };

    renderSquadTab(gameState, { onSelectPlayer });

    const keeperRow = screen.getByRole("row", { name: /GK1/ });
    expect(within(keeperRow).getByText("Critical")).toBeInTheDocument();
    // Table C's contract column: the stage chip and the month the contract ends, on one line.
    expect(within(keeperRow).getByText(/Oct 2026/)).toBeInTheDocument();
    expect(within(keeperRow).queryByText("Expires 15 October 2026")).toBeNull();

    const playerRow = screen.getByText("GK1").closest("tr");
    expect(playerRow).not.toBeNull();
    fireEvent.contextMenu(playerRow as HTMLTableRowElement);

    await waitFor(() => {
      expect(screen.getByRole("menuitem", { name: "Renew Contract" })).toBeInTheDocument();
    });

    fireEvent.click(screen.getByRole("menuitem", { name: "Renew Contract" }));

    expect(onSelectPlayer).toHaveBeenCalledWith("gk1", {
      openRenewal: true,
    });
  });

  it("offers contract actions from the roster context menu", async () => {
    const gameState = makeGameState();
    const onGameUpdate = vi.fn();
    const onSelectPlayer = vi.fn();
    renderSquadTab(gameState, { onGameUpdate, onSelectPlayer });
    mockedInvoke.mockResolvedValue({ game: gameState });

    const playerRow = screen.getByText("GK1").closest("tr");
    expect(playerRow).not.toBeNull();
    fireEvent.contextMenu(playerRow as HTMLTableRowElement);

    fireEvent.click(screen.getByRole("menuitem", { name: "Let Expire" }));

    await waitFor(() => {
      expect(mockedInvoke).toHaveBeenCalledWith("set_contract_exit_intent", {
        careerToken: 0,
        playerId: "gk1",
        reason: "manager_squad_action",
      });
      expect(onGameUpdate).toHaveBeenCalledWith(gameState);
    });

    fireEvent.contextMenu(playerRow as HTMLTableRowElement);
    fireEvent.click(screen.getByRole("menuitem", { name: "Terminate Now" }));

    expect(onSelectPlayer).toHaveBeenCalledWith("gk1", {
      openTermination: true,
    });
  });

  it("shows loan-listed status immediately after using the roster context menu", async () => {
    const gameState = makeGameState();
    const updatedGameState = {
      ...gameState,
      players: gameState.players.map((player) =>
        player.id === "gk1" ? { ...player, loan_listed: true } : player,
      ),
    };
    const onGameUpdate = vi.fn();
    renderSquadTab(gameState, { onGameUpdate });
    mockedInvoke.mockResolvedValue(updatedGameState);

    const playerRow = screen.getByText("GK1").closest("tr");
    expect(playerRow).not.toBeNull();
    fireEvent.contextMenu(playerRow as HTMLTableRowElement);
    fireEvent.click(screen.getByRole("menuitem", { name: "Add to Loan List" }));

    await waitFor(() => {
      expect(mockedInvoke).toHaveBeenCalledWith("toggle_loan_list", {
        careerToken: 0,
        playerId: "gk1",
      });
      expect(onGameUpdate).toHaveBeenCalledWith(updatedGameState);
      expect(screen.getByText("GK1").closest("tr")).toHaveTextContent("Loan");
    });
  });

  /**
   * Given the backend refusing to transfer-list a player
   * When the manager lists him from the roster menu
   * Then the refusal is shown under the roster, not swallowed with the menu closing on nothing.
   */
  it("shows why a listing from the roster menu failed", async () => {
    renderSquadTab(makeGameState());
    // A backend error is a translation key: the player reads its words, never the key.
    mockedInvoke.mockRejectedValue("be.error.careerChanged");

    fireEvent.contextMenu(screen.getByText("GK1").closest("tr") as HTMLTableRowElement);
    fireEvent.click(await screen.findByRole("menuitem", { name: /transfer/i }));

    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("The career changed before this could be saved.");
    expect(alert).not.toHaveTextContent("be.error");
  });

  /**
   * Given a roster showing why an earlier listing failed
   * When the manager's next action from the menu succeeds
   * Then the old error goes, so the roster never shows a failure that no longer stands.
   */
  it("clears an earlier failure once a menu action succeeds", async () => {
    const gameState = makeGameState();
    renderSquadTab(gameState);
    mockedInvoke.mockRejectedValueOnce("Listing failed");
    fireEvent.contextMenu(screen.getByText("GK1").closest("tr") as HTMLTableRowElement);
    fireEvent.click(await screen.findByRole("menuitem", { name: /transfer/i }));
    expect(await screen.findByRole("alert")).toHaveTextContent("Listing failed");

    mockedInvoke.mockResolvedValueOnce(gameState);
    fireEvent.contextMenu(screen.getByText("GK1").closest("tr") as HTMLTableRowElement);
    fireEvent.click(await screen.findByRole("menuitem", { name: "Add to Loan List" }));
    await waitFor(() => expect(screen.queryByRole("alert")).toBeNull());
  });

  it("reopens talks from context menu for planned-expiry players", async () => {
    const gameState = makeGameState();
    gameState.players[0].morale_core = {
      manager_trust: 50,
      renewal_state: {
        status: "Blocked",
        manager_blocked_until: null,
        last_attempt_date: "2026-08-01",
        last_assistant_attempt_date: null,
        last_outcome: "BlockedByManager",
        conversation_round: 0,
        exit_intent: {
          kind: "let_expire",
          set_on: "2026-08-01",
          reason: "manager_squad_action",
        },
      },
    };
    renderSquadTab(gameState);
    mockedInvoke.mockResolvedValue({ game: gameState });

    const playerRow = screen.getByText("GK1").closest("tr");
    expect(playerRow).not.toBeNull();
    fireEvent.contextMenu(playerRow as HTMLTableRowElement);
    fireEvent.click(screen.getByRole("menuitem", { name: "Reopen Talks" }));

    await waitFor(() => {
      expect(mockedInvoke).toHaveBeenCalledWith("clear_contract_exit_intent", {
        careerToken: 0,
        playerId: "gk1",
      });
    });
  });

  it("delegates eligible players to the youth academy from the roster context menu", async () => {
    const gameState = makeGameState();
    // The squad projection's verdict: he is young enough for the academy.
    gameState.players[0].youth_age_eligible = true;
    const updatedGameState = {
      ...gameState,
      players: gameState.players.map((player) =>
        player.id === "gk1" ? { ...player, squad_role: "Youth" as const } : player,
      ),
      teams: gameState.teams.map((team) => ({
        ...team,
        starting_xi_ids: team.starting_xi_ids.filter((id) => id !== "gk1"),
      })),
    };
    const onGameUpdate = vi.fn();
    renderSquadTab(gameState, { onGameUpdate });
    mockedInvoke.mockResolvedValue(updatedGameState);

    const playerRow = screen.getByText("GK1").closest("tr");
    expect(playerRow).not.toBeNull();
    fireEvent.contextMenu(playerRow as HTMLTableRowElement);
    fireEvent.click(screen.getByRole("menuitem", { name: "Delegate to youth academy" }));

    await waitFor(() => {
      expect(mockedInvoke).toHaveBeenCalledWith("set_player_squad_role", {
        careerToken: 0,
        playerId: "gk1",
        squadRole: "Youth",
      });
      expect(onGameUpdate).toHaveBeenCalledWith(updatedGameState);
    });
  });

  it("promotes a bench player into the starting xi from the roster context menu", async () => {
    const gameState = makeGameState();
    const updatedGameState = {
      ...gameState,
      teams: gameState.teams.map((team) => ({
        ...team,
        starting_xi_ids: ["gk1", "d1", "d5", "d3", "d4", "m1", "m2", "m3", "m4", "f1", "f2"],
      })),
    };
    const onGameUpdate = vi.fn();
    // The club's 4-4-2 as the backend's lineup has it: every slot as the formation's own.
    const lineup = {
      formation: "4-4-2",
      eleven: gameState.teams[0].starting_xi_ids.map((id, slot) => ({
        position: [
          "Goalkeeper",
          "LeftBack",
          "CenterBack",
          "CenterBack",
          "RightBack",
          "LeftMidfielder",
          "CentralMidfielder",
          "CentralMidfielder",
          "RightMidfielder",
          "Striker",
          "Striker",
        ][slot],
        player_id: id,
        role: "Standard",
        familiarity: "natural",
        can_become: [],
      })),
      slot_positions: [
        "Goalkeeper",
        "LeftBack",
        "CenterBack",
        "CenterBack",
        "RightBack",
        "LeftMidfielder",
        "CentralMidfielder",
        "CentralMidfielder",
        "RightMidfielder",
        "Striker",
        "Striker",
      ],
      substitutes: [],
      reserves: [],
    };
    renderSquadTab(gameState, { onGameUpdate, lineup });
    await act(async () => {}); // the squad and the lineup have answered for this revision
    mockedInvoke.mockResolvedValue(updatedGameState);

    const benchRow = screen.getByText("Bench DEF").closest("tr");
    expect(benchRow).not.toBeNull();
    fireEvent.contextMenu(benchRow as HTMLTableRowElement);
    // d5 is a coarse "Defender", graded as a centre back as the backend reads him: he is natural at
    // the first centre-back slot (replacing d2), not at the first slot that merely adapts him.
    expect(screen.getByRole("menuitem", { name: "squad.makeStarter" })).toBeEnabled();
    fireEvent.click(screen.getByRole("menuitem", { name: "squad.makeStarter" }));

    await waitFor(() => {
      expect(mockedInvoke).toHaveBeenCalledWith("set_starting_xi", {
        careerToken: 0,
        playerIds: ["gk1", "d1", "d5", "d3", "d4", "m1", "m2", "m3", "m4", "f1", "f2"],
      });
      expect(onGameUpdate).toHaveBeenCalledWith(updatedGameState);
    });
  });
});
