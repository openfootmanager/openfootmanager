import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi, beforeEach } from "vitest";

import { knownPlayers } from "../../lib/playerKnowledge";
import type { GameStateData, PlayerData } from "../../store/gameStore";
import type { Position } from "../../store/generated/Position";
import type { TacticsLineup } from "../../store/generated/TacticsLineup";
import PlayerProfileActionsMenu from "./PlayerProfileActionsMenu";
import {
  benchStarter,
  getSquad,
  getTacticsLineup,
  setPlayerSquadRole,
  setStartingXi,
} from "../../services/squadService";
import { toggleLoanList, toggleTransferList } from "../../services/transfersService";

// Whether the backend's position table has arrived; a test says it has not.
const positionTableState = vi.hoisted(() => ({ arrived: true }));

vi.mock("../../hooks/usePositionGroups", async () => {
  const { cannedPositionsModule } = await import("../../test-utils/positionTable");
  const { createPositionTable } = await import("../../lib/positionTable");
  const canned = cannedPositionsModule();
  const notArrived = createPositionTable([]);
  return {
    ...canned,
    usePositionTable: () => {
      const arrived = canned.usePositionTable();
      return positionTableState.arrived ? arrived : notArrived;
    },
  };
});

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(),
}));

vi.mock("../../services/transfersService", () => ({
  toggleTransferList: vi.fn(),
  toggleLoanList: vi.fn(),
}));

vi.mock("../../services/squadService", () => ({
  benchStarter: vi.fn(),
  getSquad: vi.fn(),
  getTacticsLineup: vi.fn(),
  setPlayerSquadRole: vi.fn(),
  setStartingXi: vi.fn(),
}));

vi.mock("react-i18next", () => ({
  initReactI18next: { type: "3rdParty", init: () => undefined },
  useTranslation: () => ({
    t: (key: string) => key,
  }),
}));

function buildPlayer(overrides: Partial<PlayerData> = {}): PlayerData {
  return {
    id: "p1",
    full_name: "Test Player",
    team_id: "team-1",
    position: "Striker",
    date_of_birth: "1995-03-01",
    contract_end: "2028-06-30",
    wage: 5000,
    market_value: 1_000_000,
    transfer_listed: false,
    loan_listed: false,
    retired: false,
    squad_role: "Senior",
    injury: null,
    stats: {},
    career: [],
    ...overrides,
  } as unknown as PlayerData;
}

// The game the test built last: get_squad answers with its players, each with the verdict the
// backend would give a healthy senior.
let currentGame: GameStateData | null = null;

function buildGameState(players: PlayerData[]): GameStateData {
  currentGame = {
    manager: { team_id: "team-1" },
    teams: [
      {
        id: "team-1",
        name: "My Club",
        formation: "4-4-2",
        starting_xi_ids: [],
      },
      {
        id: "team-2",
        name: "Rival Club",
        formation: "4-4-2",
        starting_xi_ids: [],
      },
    ],
    players,
    staff: [],
    clock: { current_date: "2026-07-01" },
  } as unknown as GameStateData;
  return currentGame;
}

function baseProps(player: PlayerData, gameState: GameStateData) {
  return {
    player,
    gameState,
    isFreeAgent: false,
    hasLetExpireIntent: false,
    contractRiskLevel: "stable" as const,
    actionSubmitting: false,
    onGameUpdate: vi.fn(),
    onOpenRenewal: vi.fn(),
    onMarkLetExpire: vi.fn(),
    onClearLetExpire: vi.fn(),
    onOpenTermination: vi.fn(),
    onOpenBid: vi.fn(),
    onOpenFreeAgentContract: vi.fn(),
    onError: vi.fn(),
  };
}

function openMenu(): void {
  fireEvent.click(screen.getByText("common.actions"));
}

beforeEach(() => {
  vi.resetAllMocks();
  vi.mocked(getSquad).mockImplementation(async (teamId: string) =>
    knownPlayers((currentGame?.players ?? []).filter((player) => player.team_id === teamId)).map(
      (player) => ({ ...player, match_day_eligible: true }),
    ),
  );
});

describe("PlayerProfileActionsMenu", () => {
  /**
   * Given the manager's own player on loan at another club (the backend refuses to release him),
   *       and one with no contract end
   * When the menu is opened
   * Then "Terminate" is disabled in both, the same rule the Contract tab's sheet shows
   */
  it("disables Terminate for a player on loan and for one with no contract end", () => {
    const loan = {
      parent_team_id: "team-1",
      loan_team_id: "team-2",
      start_date: "2026-07-01",
      end_date: "2027-06-30",
      wage_contribution_pct: 50,
      buy_option_fee: null,
      previous_seasons_minutes: 0,
      previous_seasons_appearances: 0,
    };
    for (const patch of [{ active_loan: loan }, { contract_end: null }]) {
      const player = buildPlayer(patch);
      const props = baseProps(player, buildGameState([player]));
      const { unmount } = render(<PlayerProfileActionsMenu {...props} isManagerOwnedProfile />);
      openMenu();

      expect(
        screen.getByRole("menuitem", { name: "playerProfile.terminateContract" }),
      ).toBeDisabled();
      unmount();
    }
  });

  it("shows contract, market and squad actions for the manager's own player", () => {
    const player = buildPlayer();
    const game = buildGameState([player]);
    (game.teams[0] as { starting_xi_ids: string[] }).starting_xi_ids = [player.id];
    const props = baseProps(player, game);

    render(<PlayerProfileActionsMenu {...props} isManagerOwnedProfile />);
    openMenu();

    expect(screen.getByText("common.renewContract")).toBeInTheDocument();
    expect(screen.getByText("playerProfile.letContractExpire")).toBeInTheDocument();
    expect(screen.getByText("playerProfile.terminateContract")).toBeInTheDocument();
    expect(screen.getByText("squad.addToTransferList")).toBeInTheDocument();
    expect(screen.getByText("squad.addToLoanList")).toBeInTheDocument();
    // the saved eleven names him, so he is in it
    expect(screen.getByRole("menuitem", { name: "squad.sendToBench" })).toBeInTheDocument();
  });

  /**
   * Given the manager's own player, whom the saved eleven does not name but the backend's lineup
   *       fields
   * When the menu is opened once the lineup has answered
   * Then it offers "Send to bench": who starts is the backend's eleven, not the saved one.
   */
  it("reads who starts from the backend's lineup, not from the saved eleven", async () => {
    const player = buildPlayer();
    const game = buildGameState([player]);
    const team = game.teams[0] as { formation: string; starting_xi_ids: string[] };
    team.formation = "3-5-2";
    team.starting_xi_ids = [];
    vi.mocked(getTacticsLineup).mockResolvedValue({
      formation: "3-5-2",
      eleven: [
        {
          position: "Striker",
          player_id: player.id,
          role: "Standard",
          familiarity: "natural",
          can_become: ["Striker"],
        },
      ],
      slot_positions: ["Striker"],
      substitutes: [],
      reserves: [],
    });

    render(<PlayerProfileActionsMenu {...baseProps(player, game)} isManagerOwnedProfile />);
    await act(async () => {});
    openMenu();

    expect(screen.getByRole("menuitem", { name: "squad.sendToBench" })).toBeInTheDocument();
    expect(screen.queryByRole("menuitem", { name: "squad.makeStarter" })).not.toBeInTheDocument();
  });

  /**
   * Given the manager's own player, in the XI, and the position table loaded or not
   * When the menu is opened
   * Then "Send to bench" is enabled once the table has loaded and disabled before: a lineup change
   *      is not made without it, and a disabled item says so where a silent no-op would not.
   */
  it("disables the lineup actions until the position table has loaded", async () => {
    const starters = Array.from({ length: 11 }, (_, i) =>
      buildPlayer({ id: `s${i}`, full_name: `Starter ${i}` }),
    );
    const bench = buildPlayer({ id: "bench", full_name: "Bench Player" });
    const game = buildGameState([...starters, bench]);
    (game.teams[0] as { starting_xi_ids: string[] }).starting_xi_ids = starters.map((p) => p.id);
    const props = baseProps(starters[0], game);

    positionTableState.arrived = false;
    try {
      const { unmount } = render(<PlayerProfileActionsMenu {...props} isManagerOwnedProfile />);
      openMenu();
      expect(screen.getByRole("menuitem", { name: "squad.sendToBench" })).toBeDisabled();
      unmount();
    } finally {
      positionTableState.arrived = true;
    }

    render(<PlayerProfileActionsMenu {...props} isManagerOwnedProfile />);
    await act(async () => {}); // the squad has answered for this revision
    openMenu();
    expect(screen.getByRole("menuitem", { name: "squad.sendToBench" })).toBeEnabled();
  });

  /**
   * Given a starter's profile, with a player on the bench
   * When "Send to bench" is chosen
   * Then the backend benches him and picks who comes in: the profile sends no eleven, and hands on
   *      the saved game.
   */
  it("leaves who comes in for a benched starter to the backend", async () => {
    const starters = Array.from({ length: 11 }, (_, i) =>
      buildPlayer({ id: `s${i}`, full_name: `Starter ${i}` }),
    );
    const game = buildGameState([...starters, buildPlayer({ id: "bench" })]);
    (game.teams[0] as { starting_xi_ids: string[] }).starting_xi_ids = starters.map((p) => p.id);
    const props = baseProps(starters[3], game);
    const saved = { saved: true } as unknown as GameStateData;
    vi.mocked(benchStarter).mockResolvedValue(saved);

    render(<PlayerProfileActionsMenu {...props} isManagerOwnedProfile />);
    await act(async () => {}); // the squad has answered for this revision
    openMenu();
    fireEvent.click(screen.getByRole("menuitem", { name: "squad.sendToBench" }));

    await waitFor(() => expect(props.onGameUpdate).toHaveBeenCalledWith(saved));
    expect(benchStarter).toHaveBeenCalledExactlyOnceWith("s3");
    expect(setStartingXi).not.toHaveBeenCalled();
  });

  /**
   * Given a bench player's profile, and the position table not loaded
   * When the menu is opened
   * Then "Make starter" is disabled (loaded, it is enabled).
   */
  it("disables Make starter on a bench player's profile until the table has loaded", async () => {
    const starters = Array.from({ length: 11 }, (_, i) =>
      buildPlayer({ id: `s${i}`, full_name: `Starter ${i}` }),
    );
    const bench = buildPlayer({ id: "bench", full_name: "Bench Player" });
    const game = buildGameState([...starters, bench]);
    (game.teams[0] as { starting_xi_ids: string[] }).starting_xi_ids = starters.map((p) => p.id);
    const props = baseProps(bench, game);

    positionTableState.arrived = false;
    try {
      const { unmount } = render(<PlayerProfileActionsMenu {...props} isManagerOwnedProfile />);
      openMenu();
      expect(screen.getByRole("menuitem", { name: "squad.makeStarter" })).toBeDisabled();
      unmount();
    } finally {
      positionTableState.arrived = true;
    }

    render(<PlayerProfileActionsMenu {...props} isManagerOwnedProfile />);
    await act(async () => {}); // the squad has answered for this revision
    openMenu();
    expect(screen.getByRole("menuitem", { name: "squad.makeStarter" })).toBeEnabled();
  });

  /**
   * Given a bench defensive midfielder's profile, slot 8 (right midfield) moved to defensive
   *       midfield by the manager, the squad answered and the backend's lineup still pending
   * When the menu is opened and "Make starter" is clicked, and then the lineup answers
   * Then it is disabled and saves nothing while the lineup is pending (the formation's own
   *      positions would send him to an unmoved midfield slot), and once it has answered he is
   *      saved into the moved slot.
   */
  it("saves a promote into the moved slot only once the backend's lineup has answered", async () => {
    const positions: Position[] = [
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
    ];
    const starters = positions.map((position, i) =>
      buildPlayer({
        id: `s${i}`,
        full_name: `Starter ${i}`,
        position,
        natural_position: position,
      } as Partial<PlayerData>),
    );
    const bench = buildPlayer({
      id: "bench",
      full_name: "Bench DM",
      position: "DefensiveMidfielder",
      natural_position: "DefensiveMidfielder",
    } as Partial<PlayerData>);
    const game = buildGameState([...starters, bench]);
    const team = game.teams[0] as { starting_xi_ids: string[]; slot_positions: string[] };
    team.starting_xi_ids = starters.map((p) => p.id);
    team.slot_positions = positions.map((position, i) =>
      i === 8 ? "DefensiveMidfielder" : position,
    );
    let answerLineup: (lineup: TacticsLineup) => void = () => {};
    vi.mocked(getTacticsLineup).mockReturnValue(
      new Promise<TacticsLineup>((resolve) => (answerLineup = resolve)),
    );
    vi.mocked(setStartingXi).mockResolvedValue(game);

    render(<PlayerProfileActionsMenu {...baseProps(bench, game)} isManagerOwnedProfile />);
    await act(async () => {}); // the squad has answered for this revision
    openMenu();
    const makeStarter = screen.getByRole("menuitem", { name: "squad.makeStarter" });
    expect(makeStarter).toBeDisabled();
    fireEvent.click(makeStarter);
    await act(async () => {});
    expect(setStartingXi).not.toHaveBeenCalled();

    await act(async () =>
      answerLineup({
        formation: "4-4-2",
        eleven: positions.map((position, i) => ({
          position: i === 8 ? "DefensiveMidfielder" : position,
          player_id: `s${i}`,
          role: "Standard",
          familiarity: "natural",
          can_become: [position],
        })),
        slot_positions: positions.map((position, i) =>
          i === 8 ? "DefensiveMidfielder" : position,
        ),
        substitutes: ["bench"],
        reserves: [],
      }),
    );
    expect(screen.getByRole("menuitem", { name: "squad.makeStarter" })).toBeEnabled();
    fireEvent.click(screen.getByRole("menuitem", { name: "squad.makeStarter" }));

    await waitFor(() => expect(setStartingXi).toHaveBeenCalledTimes(1));
    const saved = vi.mocked(setStartingXi).mock.calls[0][0];
    expect(saved[8]).toBe("bench");
  });

  /**
   * Given a bench player's profile, and get_squad has not answered for this revision
   * When the menu is opened and "Make starter" is clicked, and then the squad answers
   * Then it is disabled and saves nothing while the squad is pending, and enabled once it has
   *      answered: the eligibility the lineup is worked out from is the backend's, not a guess.
   */
  it("saves nothing from a profile promote while get_squad is in flight", async () => {
    const starters = Array.from({ length: 11 }, (_, i) =>
      buildPlayer({ id: `s${i}`, full_name: `Starter ${i}` }),
    );
    const bench = buildPlayer({ id: "bench", full_name: "Bench Player" });
    const game = buildGameState([...starters, bench]);
    (game.teams[0] as { starting_xi_ids: string[] }).starting_xi_ids = starters.map((p) => p.id);
    const squad = knownPlayers(game.players).map((player) => ({
      ...player,
      match_day_eligible: true,
    }));
    let answer: (players: PlayerData[]) => void = () => {};
    vi.mocked(getSquad).mockReturnValue(new Promise((resolve) => (answer = resolve)));

    render(<PlayerProfileActionsMenu {...baseProps(bench, game)} isManagerOwnedProfile />);
    openMenu();
    const makeStarter = screen.getByRole("menuitem", { name: "squad.makeStarter" });
    expect(makeStarter).toBeDisabled();
    fireEvent.click(makeStarter);
    await act(async () => {});
    expect(setStartingXi).not.toHaveBeenCalled();

    await act(async () => answer(squad));
    expect(screen.getByRole("menuitem", { name: "squad.makeStarter" })).toBeEnabled();
  });

  it("toggles the transfer list and propagates the updated game state", async () => {
    const player = buildPlayer();
    const props = baseProps(player, buildGameState([player]));
    const updated = { updated: true } as unknown as GameStateData;
    vi.mocked(toggleTransferList).mockResolvedValue(updated);

    render(<PlayerProfileActionsMenu {...props} isManagerOwnedProfile />);
    openMenu();
    fireEvent.click(screen.getByText("squad.addToTransferList"));

    await waitFor(() => {
      expect(toggleTransferList).toHaveBeenCalledWith("p1");
      expect(props.onGameUpdate).toHaveBeenCalledWith(updated);
    });
    expect(toggleLoanList).not.toHaveBeenCalled();
  });

  it("reports mutation failures through onError", async () => {
    const player = buildPlayer();
    const props = baseProps(player, buildGameState([player]));
    vi.mocked(toggleTransferList).mockRejectedValue(new Error("boom"));

    render(<PlayerProfileActionsMenu {...props} isManagerOwnedProfile />);
    openMenu();
    fireEvent.click(screen.getByText("squad.addToTransferList"));

    await waitFor(() => {
      expect(props.onError).toHaveBeenCalled();
    });
    expect(props.onGameUpdate).not.toHaveBeenCalled();
  });

  // The profile's player carries no age verdict; the backend's squad row does.
  const answerSquad = (game: GameStateData, youthAgeEligible: boolean) => {
    vi.mocked(getSquad).mockResolvedValue(
      knownPlayers(game.players).map((row) => ({
        ...row,
        match_day_eligible: true,
        youth_age_eligible: youthAgeEligible,
      })),
    );
  };

  it("delegates eligible under-21 players to the youth academy", async () => {
    const player = buildPlayer({ date_of_birth: "2007-01-01" });
    const game = buildGameState([player]);
    answerSquad(game, true);
    const props = baseProps(player, game);
    const updated = { updated: true } as unknown as GameStateData;
    vi.mocked(setPlayerSquadRole).mockResolvedValue(updated);

    render(<PlayerProfileActionsMenu {...props} isManagerOwnedProfile />);
    openMenu();
    fireEvent.click(await screen.findByText("youthAcademy.delegateToYouthAcademy"));

    await waitFor(() => {
      expect(setPlayerSquadRole).toHaveBeenCalledWith("p1", "Youth");
      expect(props.onGameUpdate).toHaveBeenCalledWith(updated);
    });
  });

  /**
   * Given a player born in 2007 whom the backend's squad says is too old for the academy
   * When his profile menu is opened and the squad has answered
   * Then it does not offer to delegate him.
   */
  it("does not offer the academy when the backend says he is too old", async () => {
    const player = buildPlayer({ date_of_birth: "2007-01-01" });
    const game = buildGameState([player]);
    answerSquad(game, false);

    render(<PlayerProfileActionsMenu {...baseProps(player, game)} isManagerOwnedProfile />);
    await act(async () => {});
    openMenu();

    expect(screen.getByRole("menuitem", { name: "squad.addToTransferList" })).toBeInTheDocument();
    expect(screen.queryByText("youthAcademy.delegateToYouthAcademy")).not.toBeInTheDocument();
  });

  it("offers a transfer bid for another club's player", () => {
    const player = buildPlayer({ id: "p2", team_id: "team-2" });
    const props = baseProps(player, buildGameState([player]));

    render(<PlayerProfileActionsMenu {...props} isManagerOwnedProfile={false} />);
    openMenu();

    fireEvent.click(screen.getByText("transfers.makeBid"));
    expect(props.onOpenBid).toHaveBeenCalled();
    expect(screen.queryByText("common.renewContract")).not.toBeInTheDocument();
  });

  it("offers a contract to free agents", () => {
    const player = buildPlayer({ id: "p3", team_id: null });
    const props = baseProps(player, buildGameState([player]));

    render(<PlayerProfileActionsMenu {...props} isManagerOwnedProfile={false} isFreeAgent />);
    openMenu();

    fireEvent.click(screen.getByText("transfers.offerContract"));
    expect(props.onOpenFreeAgentContract).toHaveBeenCalled();
  });

  /**
   * Given the manager's own player's profile
   * When the actions menu is opened and closed with Escape
   * Then the Actions button says so through aria-expanded, open and then closed again.
   */
  it("says on its button whether the actions menu is open", async () => {
    const player = buildPlayer();
    const props = baseProps(player, buildGameState([player]));

    render(<PlayerProfileActionsMenu {...props} isManagerOwnedProfile />);
    const button = screen.getByRole("button", { name: "common.playerActions" });
    expect(button).toHaveAttribute("aria-expanded", "false");

    openMenu();
    expect(await screen.findByRole("menu")).toBeInTheDocument();
    expect(button).toHaveAttribute("aria-expanded", "true");

    fireEvent.keyDown(document.activeElement ?? document.body, { key: "Escape" });
    await waitFor(() => expect(screen.queryByRole("menu")).toBeNull());
    expect(button).toHaveAttribute("aria-expanded", "false");
  });

  it("renders nothing for retired players outside the manager's club", () => {
    const player = buildPlayer({ id: "p4", team_id: null, retired: true });
    const props = baseProps(player, buildGameState([player]));

    const { container } = render(
      <PlayerProfileActionsMenu {...props} isManagerOwnedProfile={false} />,
    );

    expect(container).toBeEmptyDOMElement();
  });

  it("renders nothing for retired players even when manager-owned", () => {
    const player = buildPlayer({ retired: true });
    const props = baseProps(player, buildGameState([player]));

    const { container } = render(<PlayerProfileActionsMenu {...props} isManagerOwnedProfile />);

    expect(container).toBeEmptyDOMElement();
  });
});
