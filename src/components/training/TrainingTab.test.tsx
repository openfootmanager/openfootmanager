import { useState } from "react";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

import { useGameStore, type GameStateData, type PlayerData } from "../../store/gameStore";
import type { TrainingFocusAttributesData, TrainingGroupData } from "../../store/types";
import TrainingTab from "./TrainingTab";
import { i18nReady } from "../../i18n";

import {
  createConditionStatus,
  createSeasonContext,
  createSquadFitness,
  createTeam,
} from "../../test-utils/factories";

beforeAll(async () => {
  await i18nReady;
});

const invokeMock = vi.fn();

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => invokeMock(...args),
}));

vi.mock("../../hooks/useMoraleBands", () => ({
  useMoraleBands: () => ({ 88: { label_key: "tactics.moraleLevels.poor", tone: "low" } }),
}));

vi.mock("react-i18next", () => ({
  initReactI18next: { type: "3rdParty", init: () => undefined },
  useTranslation: () => ({
    t: (key: string, params?: Record<string, string | number>, fallback?: string) => {
      if (key === "common.noTeam") return "No team";
      if (key === "training.staffAlert") return "Staff alert";
      if (key === "training.goalkeepersLabel") return "Goalkeepers";
      if (key === "training.staffWarning") return "Staff warning";
      if (key === "training.staffSuggestion") return "Staff suggestion";
      if (key === "training.staffAdvice.critical")
        return `Critical advice ${params?.criticalCount} ${params?.scheduleAdvice}`;
      if (key === "training.staffAdvice.warn")
        return `Warning advice ${params?.avgCondition} ${params?.exhaustedCount} ${params?.scheduleAdvice}`;
      if (key === "training.staffAdvice.ok") return "Squad is in a good place";
      if (key === "training.criticalCondition") return `Critical players ${params?.count}`;
      if (key === "training.exhaustedPlayers") return `Exhausted players ${params?.count}`;
      if (key === "training.weeklySchedule") return "Weekly Schedule";
      if (key === "training.trainingFocus") return "Training Focus";
      if (key === "training.intensity") return "Intensity";
      if (key === "training.trainingAppliedNote") return "Applied note";
      if (key === "training.recoveryNote") return "Recovery note";
      if (key === "training.squadFitness") return "Squad Fitness";
      if (key === "training.playerFitness") return "Player Fitness";
      if (key === "training.groups.trainingGroups") return "Training Groups";
      if (key === "training.groups.noGroups") return "No groups";
      if (key === "training.todayIs") return `${params?.day} is ${params?.type}`;
      if (key === "training.aTrainingDay") return "a training day";
      if (key === "training.aRestDay") return "a rest day";
      if (key === "training.train") return "Train";
      if (key === "training.rest") return "Rest";
      if (key.startsWith("training.schedules.")) return key.replace("training.schedules.", "");
      if (key.startsWith("training.staffAdvice.scheduleAdvice.")) {
        return key.replace("training.staffAdvice.scheduleAdvice.", "");
      }
      if (key.startsWith("training.focuses.")) return key.replace("training.focuses.", "");
      if (key.startsWith("training.intensities.")) return key.replace("training.intensities.", "");
      if (key.startsWith("training.days.")) return key.replace("training.days.", "");
      if (key.startsWith("common.attributes.")) return key.replace("common.attributes.", "");
      return fallback ?? key;
    },
  }),
}));

function createPlayer(overrides: Partial<PlayerData> = {}): PlayerData {
  return {
    id: "player-1",
    match_name: "J. Smith",
    full_name: "John Smith",
    date_of_birth: "2002-01-01",
    nationality: "GB",
    position: "Forward",
    natural_position: "Forward",
    alternate_positions: [],
    training_focus: null,
    attributes: {
      pace: 60,
      stamina: 60,
      strength: 60,
      agility: 60,
      passing: 60,
      shooting: 60,
      tackling: 60,
      dribbling: 60,
      defending: 60,
      positioning: 60,
      vision: 60,
      decisions: 60,
      composure: 60,
      aggression: 60,
      teamwork: 60,
      leadership: 60,
      handling: 20,
      reflexes: 20,
      aerial: 60,
    },
    condition: 80,
    morale: 75,
    injury: null,
    team_id: "team-1",
    retired: false,
    contract_end: "2027-06-30",
    wage: 12000,
    market_value: 350000,
    stats: {
      appearances: 0,
      goals: 0,
      assists: 0,
      clean_sheets: 0,
      yellow_cards: 0,
      red_cards: 0,
      avg_rating: 0,
      minutes_played: 0,
    },
    career: [],
    transfer_listed: false,
    loan_listed: false,
    transfer_offers: [],
    traits: [],
    ...overrides,
  };
}

function createGameState(withTeam: boolean): GameStateData {
  return {
    season_context: createSeasonContext(),
    clock: {
      current_date: "2026-08-11T00:00:00Z",
      start_date: "2026-07-01T00:00:00Z",
    },
    manager: {
      display_name: "Jane Doe",
      id: "manager-1",
      first_name: "Jane",
      last_name: "Doe",
      date_of_birth: "1980-01-01",
      nationality: "GB",
      reputation: 50,
      satisfaction: 50,
      fan_approval: 50,
      team_id: "team-1",
      career_stats: {
        matches_managed: 0,
        wins: 0,
        draws: 0,
        losses: 0,
        trophies: 0,
        best_finish: null,
      },
      career_history: [],
    },
    teams: withTeam ? [createTeam()] : [],
    players: withTeam ? [createPlayer()] : [],
    staff: [],
    messages: [],
    news: [],
    league: null,
    scouting_assignments: [],
    board_objectives: [],
  };
}

describe("TrainingTab", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    const defaultState = createGameState(true);
    const defaultRoster = defaultState.players.filter((p) => p.team_id === "team-1");
    invokeMock.mockImplementation(async (command: string) => {
      if (command === "get_squad") return defaultRoster;
      if (command === "get_training_focus_attributes") return [];
      if (command === "get_squad_fitness") return createSquadFitness();
      return defaultState;
    });
  });

  it("renders the no-team state when the manager has no club", () => {
    render(<TrainingTab gameState={createGameState(false)} />);

    expect(screen.getByText("No team")).toBeInTheDocument();
  });

  // Given the backend says goalkeepers train handling and reflexes under Technical, when the tab renders, then the focus card lists them.
  it("lists the attributes the backend reports for each focus", async () => {
    const state = createGameState(true);
    const roster = state.players.filter((p) => p.team_id === "team-1");
    invokeMock.mockImplementation(async (command: string) => {
      if (command === "get_squad") return roster;
      if (command === "get_training_focus_attributes") {
        return [
          { focus: "Physical", outfield: ["pace"], goalkeeper: ["pace"] },
          { focus: "Technical", outfield: ["passing", "shooting"], goalkeeper: ["handling"] },
        ] satisfies TrainingFocusAttributesData[];
      }
      if (command === "get_squad_fitness") return createSquadFitness();
      return state;
    });

    render(<TrainingTab gameState={state} />);

    expect(await screen.findByText("handling")).toBeInTheDocument();
    expect(screen.getAllByText("Goalkeepers:").length).toBeGreaterThan(0);
  });

  /** Given a saved plan, when a change fails, then the tab explains the refusal and keeps the saved selection. */
  it.each([
    {
      setting: "focus",
      choice: /Technical\.label/,
      saved: /Tactical\.label/,
      key: "unknownTrainingFocus",
      message: "Unknown training focus",
    },
    {
      setting: "intensity",
      choice: /High\.label/,
      saved: /Low\.label/,
      key: "unknownTrainingIntensity",
      message: "Unknown training intensity",
    },
    {
      setting: "schedule",
      choice: /Intense\.label/,
      saved: /Light\.label/,
      key: "unknownTrainingSchedule",
      message: "Unknown training schedule",
    },
  ])(
    "keeps the saved $setting and shows why the change failed",
    async ({ choice, saved, key, message }) => {
      const game = createGameState(true);
      game.teams[0] = createTeam({
        training_focus: "Tactical",
        training_intensity: "Low",
        training_schedule: "Light",
      });
      const update = vi.fn();
      render(<TrainingTab gameState={game} onGameUpdate={update} />);
      invokeMock.mockRejectedValueOnce(`be.error.${key}`);
      fireEvent.click(screen.getByRole("button", { name: choice }));
      expect(await screen.findByRole("alert")).toHaveTextContent(message);
      expect(screen.getByRole("button", { name: saved, pressed: true })).toBeEnabled();
      expect(screen.getByRole("button", { name: choice, pressed: false })).toBeEnabled();
      expect(update).not.toHaveBeenCalled();
    },
  );

  /** Given a visible refusal, when another career loads with the same club, then the open tab drops the alert. */
  it("clears the training refusal when another career replaces the open one", async () => {
    const previous = useGameStore.getState();
    const game = createGameState(true);
    game.career_token = 1;
    game.teams[0] = createTeam({ training_schedule: "Light" });
    const replacement = createGameState(true);
    replacement.career_token = 2;
    replacement.teams[0] = createTeam({ training_schedule: "Balanced" });

    function OpenTrainingTab() {
      const current = useGameStore((state) => state.gameState);
      return <TrainingTab gameState={current} />;
    }

    try {
      previous.setGameState(game);
      render(<OpenTrainingTab />);
      invokeMock.mockRejectedValueOnce("be.error.unknownTrainingSchedule");
      fireEvent.click(screen.getByRole("button", { name: /Intense\.label/ }));
      expect(await screen.findByRole("alert")).toHaveTextContent("Unknown training schedule");

      await act(async () => previous.setGameState(replacement));
      expect(screen.getByRole("button", { name: /Balanced\.label/, pressed: true })).toBeEnabled();
      expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    } finally {
      act(() => useGameStore.setState(previous));
    }
  });

  /** Given a player on Recovery, when his change fails, then the shared alert explains the saved selection. */
  it("shows a player refusal on the training tab and keeps the roster selection", async () => {
    const game = createGameState(true);
    game.players[0].training_focus = "Recovery";
    game.teams[0].training_groups = [
      { id: "g1", name: "Keepers", focus: "Physical", player_ids: [] },
    ];
    invokeMock.mockImplementation(async (command: string) => {
      if (command === "get_squad") return game.players;
      if (command === "get_squad_fitness") return createSquadFitness();
      if (command === "set_player_training_focus") throw new Error("be.error.unknownTrainingFocus");
      return [];
    });
    render(<TrainingTab gameState={game} />);
    const control = await screen.findByRole("combobox", {
      name: /training.effectiveFocus.*J\. Smith/,
    });
    fireEvent.click(control);
    fireEvent.click(screen.getByRole("option", { name: "Technical.label" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("Unknown training focus");
    expect(control).toHaveTextContent("Recovery.label");
    expect(control).toBeEnabled();
  });

  /** Given a draft name, when Add Group blurs the field, then the new group joins the renamed one. */
  it("adds a group on the first click while the name is being saved", async () => {
    const user = userEvent.setup();
    const initial = createGameState(true);
    const group: TrainingGroupData = {
      id: "g1",
      name: "Keepers",
      focus: "Technical",
      player_ids: ["player-1"],
    };
    initial.teams[0].training_groups = [group];
    const writes: TrainingGroupData[][] = [];
    let finishRename!: () => void;
    const pending = new Promise<void>((resolve) => {
      finishRename = resolve;
    });
    invokeMock.mockImplementation(
      async (command: string, args: { groups: TrainingGroupData[] }) => {
        if (command === "get_squad") return initial.players;
        if (command === "get_squad_fitness") return createSquadFitness();
        if (command !== "set_training_groups") return [];
        writes.push(args.groups);
        if (writes.length === 1) await pending;
        const updated = createGameState(true);
        updated.teams[0].training_groups = args.groups;
        return updated;
      },
    );
    function Host() {
      const [game, setGame] = useState(initial);
      return <TrainingTab gameState={game} onGameUpdate={setGame} />;
    }
    render(<Host />);
    const add = screen.getByRole("button", { name: "training.groups.addGroup" });
    const schedule = screen.getByRole("button", { name: /Intense\.label/ });
    await user.type(screen.getByRole("textbox", { name: "training.groups.groupName" }), " B");
    await user.click(add);
    const renamed = { ...group, name: "Keepers B" };
    expect(writes).toEqual([[renamed]]);
    expect(schedule).toBeDisabled();
    await act(async () => finishRename());
    expect(writes).toEqual([[renamed], [renamed, expect.objectContaining({ focus: "Physical" })]]);
    expect(screen.getAllByRole("textbox", { name: "training.groups.groupName" })).toHaveLength(2);
    expect(schedule).toBeEnabled();
  });

  /** Given a failed schedule, when the manager saves a group, then the old refusal disappears. */
  it("clears a schedule refusal when a group is saved", async () => {
    const game = createGameState(true);
    const update = vi.fn();
    render(<TrainingTab gameState={game} onGameUpdate={update} />);
    invokeMock.mockRejectedValueOnce("be.error.unknownTrainingSchedule");
    fireEvent.click(screen.getByRole("button", { name: /Intense\.label/ }));
    await screen.findByRole("alert");
    const updated = createGameState(true);
    updated.teams[0].training_groups = [
      { id: "g1", name: "Keepers", focus: "Physical", player_ids: [] },
    ];
    invokeMock.mockResolvedValueOnce(updated);
    fireEvent.click(screen.getByRole("button", { name: "training.groups.addGroup" }));
    await waitFor(() => expect(update).toHaveBeenCalledWith(updated));
    expect(screen.queryByRole("alert")).toBeNull();
  });

  /** Given a refused schedule, when a retry succeeds, then the returned week replaces the old one and the alert clears. */
  it("clears the refusal after a successful retry", async () => {
    function Host() {
      const [game, setGame] = useState(() => createGameState(true));
      return <TrainingTab gameState={game} onGameUpdate={setGame} />;
    }
    render(<Host />);
    invokeMock.mockRejectedValueOnce("be.error.unknownTrainingSchedule");
    const intense = screen.getByRole("button", { name: /Intense\.label/ });
    fireEvent.click(intense);
    await screen.findByRole("alert");
    const updated = createGameState(true);
    updated.teams[0].training_schedule = "Intense";
    invokeMock.mockResolvedValueOnce(updated);
    fireEvent.click(intense);
    expect(await screen.findByText("Intense.detail")).toBeInTheDocument();
    expect(screen.queryByRole("alert")).toBeNull();
  });

  /** Given a team's training, when one setting changes, then the command keeps the other. */
  it.each([
    { choice: /Technical\.label/, focus: "Technical", intensity: "Medium" },
    { choice: /High\.label/, focus: "Physical", intensity: "High" },
    { from: "Tactical" as const, choice: /High\.label/, focus: "Tactical", intensity: "High" },
  ])(
    "sends $focus and $intensity when changing one training setting",
    async ({ from, choice, focus, intensity }) => {
      const state = createGameState(true);
      if (from) state.teams[0].training_focus = from;
      render(<TrainingTab gameState={state} />);

      fireEvent.click(screen.getByRole("button", { name: choice }));

      await waitFor(() => {
        expect(invokeMock).toHaveBeenCalledWith("set_training", {
          careerToken: 0,
          focus,
          intensity,
        });
      });
    },
  );

  function renderSaturdayOf(schedule: "Intense" | "Balanced") {
    const game = createGameState(true);
    game.clock.current_date = "2026-08-15T00:00:00Z";
    game.teams[0] = createTeam({ training_schedule: schedule });
    render(<TrainingTab gameState={game} />);
  }

  /** Given an Intense week, when the tab opens on a Saturday, then it is a training day. */
  it("calls a Saturday of an intense week a training day", () => {
    renderSaturdayOf("Intense");

    expect(screen.getByText("sat is a training day")).toBeInTheDocument();
  });

  /** Given a Balanced week, when the tab opens on a Saturday, then it is a rest day. */
  it("calls a Saturday of a balanced week a rest day", () => {
    renderSaturdayOf("Balanced");

    expect(screen.getByText("sat is a rest day")).toBeInTheDocument();
  });

  /** Given a balanced week, when the manager chooses Intense, then the tab forwards the new week. */
  it("updates the weekly schedule and forwards the refreshed state", async () => {
    const updatedState = createGameState(true);
    updatedState.teams[0].training_schedule = "Intense";
    const defaultRoster = updatedState.players.filter((p) => p.team_id === "team-1");
    const onGameUpdate = vi.fn();
    invokeMock.mockImplementation(async (command: string) => {
      if (command === "get_squad") return defaultRoster;
      if (command === "get_training_focus_attributes") return [];
      if (command === "get_squad_fitness") return createSquadFitness();
      return updatedState;
    });

    render(<TrainingTab gameState={createGameState(true)} onGameUpdate={onGameUpdate} />);

    expect(screen.getByText("Balanced.detail")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: /Intense.label/i }));

    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("set_training_schedule", {
        careerToken: 0,
        schedule: "Intense",
      });
      expect(onGameUpdate).toHaveBeenCalledWith(updatedState);
    });
  });

  it("renders the critical staff advice banner for an exhausted squad", async () => {
    const exhaustedState = createGameState(true);
    exhaustedState.players = [
      createPlayer({ id: "p1", condition: 18 }),
      createPlayer({ id: "p2", condition: 20 }),
      createPlayer({ id: "p3", condition: 24 }),
      createPlayer({ id: "p4", condition: 55 }),
    ];
    invokeMock.mockImplementation(async (command: string) => {
      if (command === "get_squad")
        return exhaustedState.players.filter((p) => p.team_id === "team-1");
      if (command === "get_squad_fitness") {
        return createSquadFitness({
          average_condition: 29,
          exhausted_count: 3,
          critical_count: 3,
          warning: "Critical",
        });
      }
      return exhaustedState;
    });

    render(<TrainingTab gameState={exhaustedState} />);

    await waitFor(() => {
      expect(screen.getByText("Staff alert")).toBeInTheDocument();
    });
    expect(screen.getByText(/Critical advice/)).toBeInTheDocument();
  });

  it("ignores youth academy players in first-team training summaries", async () => {
    const state = createGameState(true);
    state.players = [
      createPlayer({ id: "senior-1", condition: 80 }),
      createPlayer({ id: "youth-1", condition: 10, squad_role: "Youth" }),
    ];
    invokeMock.mockImplementation(async (command: string) => {
      if (command === "get_squad") return state.players.filter((p) => p.team_id === "team-1");
      if (command === "get_squad_fitness") {
        return createSquadFitness({ players: 1, average_condition: 80 });
      }
      return state;
    });

    render(<TrainingTab gameState={state} />);

    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("get_squad_fitness");
    });
    expect(screen.queryByText(/Critical advice/)).not.toBeInTheDocument();
  });
  // Given backend-selected youth, when Training opens, then the called-up row
  // and his fatigue contribute to first-team training; excluded youth stay hidden.
  it("shows called-up youth in Training using backend eligibility", async () => {
    const state = createGameState(true);
    state.teams[0].training_groups = [
      { id: "recovery", name: "Recovery", focus: "Recovery", player_ids: [] },
    ];
    state.players = [
      createPlayer({ id: "senior", full_name: "Senior Player", condition: 80 }),
      createPlayer({
        id: "called",
        full_name: "Called Youth",
        match_name: "Called Youth",
        condition: 10,
        squad_role: "Youth",
        match_day_eligible: true,
      }),
      createPlayer({
        id: "excluded",
        full_name: "Excluded Youth",
        match_name: "Excluded Youth",
        squad_role: "Youth",
        match_day_eligible: false,
      }),
    ];
    invokeMock.mockImplementation(async (command: string) => {
      if (command === "get_squad_fitness") {
        return createSquadFitness({
          average_condition: 45,
          exhausted_count: 1,
          critical_count: 1,
          warning: "Warning",
        });
      }
      return command === "get_squad" ? state.players : state;
    });
    render(<TrainingTab gameState={state} />);
    expect(await screen.findByRole("row", { name: /Called Youth/ })).toBeInTheDocument();
    expect(screen.queryByRole("row", { name: /Excluded Youth/ })).not.toBeInTheDocument();
    expect(screen.getByText(/Warning advice 45/)).toBeInTheDocument();
  });

  /**
   * Given a squad averaging 49.6, which the screen shows as 50, and the backend's warning about it,
   *       the one that also sent the inbox message
   * When Training opens
   * Then the staff give the same warning there, beside the 50
   */
  it("warns about an average that only rounds up to fifty, as the inbox does", async () => {
    const state = createGameState(true);
    invokeMock.mockImplementation(async (command: string) => {
      if (command === "get_squad_fitness") {
        return createSquadFitness({ average_condition: 49.6, warning: "Warning" });
      }
      return command === "get_squad" ? state.players : state;
    });

    render(<TrainingTab gameState={state} />);

    expect(await screen.findByText(/Warning advice 50/)).toBeInTheDocument();
  });

  /**
   * Given the backend counts three players below 40 of whom one is below 25
   * When Training shows the squad fitness
   * Then it shows one critical and three exhausted: the two counts are not swapped.
   */
  it("shows the exhausted and critical counts the backend gives, apart", async () => {
    const state = createGameState(true);
    state.players = [createPlayer({ id: "p1", condition: 80 })];
    invokeMock.mockImplementation(async (command: string) => {
      if (command === "get_squad_fitness") {
        return createSquadFitness({ average_condition: 60, exhausted_count: 3, critical_count: 1 });
      }
      return command === "get_squad" ? state.players : state;
    });

    render(<TrainingTab gameState={state} />);

    expect(await screen.findByText("Critical players 1")).toBeInTheDocument();
    expect(screen.getByText("Exhausted players 3")).toBeInTheDocument();
  });

  /**
   * Given the backend has not answered yet, and then answers that no healthy first-team player can
   *       be averaged
   * When Training shows the squad fitness
   * Then the average is a dash and there is no staff advice: an unanswered 0% is not "tired".
   */
  it("shows no average and no staff advice without an average from the backend", async () => {
    const state = createGameState(true);
    state.players = [createPlayer({ id: "p1", condition: 80 })];
    let answer: (value: unknown) => void = () => {};
    invokeMock.mockImplementation((command: string) => {
      if (command === "get_squad_fitness") {
        return new Promise((resolve) => {
          answer = resolve;
        });
      }
      return Promise.resolve(command === "get_squad" ? state.players : state);
    });

    render(<TrainingTab gameState={state} />);

    expect(await screen.findByText("—")).toBeInTheDocument();
    expect(screen.queryByText(/advice/i)).not.toBeInTheDocument();
    answer(createSquadFitness({ players: 0, average_condition: null }));
    await waitFor(() => expect(invokeMock).toHaveBeenCalledWith("get_squad_fitness"));
    expect(screen.getByText("—")).toBeInTheDocument();
    expect(screen.queryByText(/advice/i)).not.toBeInTheDocument();
  });

  /**
   * Given a player on 90 whom the backend marks critical (he is injured, on 90 in the list but the
   *       band is the backend's) and one on 10 whom it marks fresh
   * When Training lists the players
   * Then each row shows the backend's word for the band and paints it, and the bar, in the
   *      backend's tone, not in a colour picked from his condition.
   */
  it("shows each player's band in the backend's word and tone, not from his condition", async () => {
    const state = createGameState(true);
    state.players = [
      createPlayer({ id: "p-critical", match_name: "Flagged Critical", condition: 90 }),
      createPlayer({ id: "p-fresh", match_name: "Flagged Fresh", condition: 10 }),
    ];
    invokeMock.mockImplementation(async (command: string) => {
      if (command === "get_squad_fitness") {
        return createSquadFitness({
          statuses: {
            "p-critical": createConditionStatus("Critical"),
            "p-fresh": createConditionStatus("Fresh"),
          },
        });
      }
      return command === "get_squad" ? state.players : state;
    });

    render(<TrainingTab gameState={state} />);

    const critical = await screen.findByRole("listitem", { name: /Flagged Critical/ });
    expect(within(critical).getByText("Critical")).toHaveClass("text-tone-bad");
    const criticalBar = within(critical).getByRole("progressbar", { name: "common.condition" });
    expect(criticalBar.firstElementChild).toHaveClass("bg-tone-bad-solid");
    const fresh = screen.getByRole("listitem", { name: /Flagged Fresh/ });
    expect(within(fresh).getByText("Fresh")).toHaveClass("text-tone-good");
    const freshBar = within(fresh).getByRole("progressbar", { name: "common.condition" });
    expect(freshBar.firstElementChild).toHaveClass("bg-tone-good-solid");
  });

  /**
   * Given a player with a name too long for one line
   * When Training lists the players
   * Then the name may wrap and the bar sits outside its line, so nothing cuts the name off.
   */
  it("gives a long player name its own line and never cuts it off", async () => {
    const state = createGameState(true);
    const longName = "Bartholomew Featherstonehaugh-Montgomery";
    state.players = [createPlayer({ id: "p-long", match_name: longName, condition: 80 })];
    invokeMock.mockImplementation(async (command: string) => {
      if (command === "get_squad_fitness") return createSquadFitness();
      return command === "get_squad" ? state.players : state;
    });

    render(<TrainingTab gameState={state} />);

    const row = await screen.findByRole("listitem", { name: new RegExp(longName) });
    const name = within(row).getByText(new RegExp(longName));
    const bar = within(row).getByRole("progressbar", { name: "common.condition" });
    expect(name).not.toHaveClass("truncate");
    expect(name.parentElement).not.toContainElement(bar);
  });

  /** Given a different roster mean, when Training opens, then it grades the average supplied by the club. */
  it("uses the supplied first-team morale and tone", async () => {
    const state = createGameState(true);
    invokeMock.mockImplementation(async (command: string) => {
      if (command === "get_squad_fitness") return createSquadFitness({ average_morale: 88 });
      return command === "get_squad" ? state.players : state;
    });
    render(<TrainingTab gameState={state} />);
    expect(await screen.findByTitle("88% · Poor")).toHaveClass("text-tone-low");
    expect(screen.getByText("Poor").closest('[class~="@container/morale"]')).toBeInTheDocument();
    expect(screen.getByRole("img", { name: "88% · Poor" })).toBeInTheDocument();
  });

  /**
   * Given an average of 90 that the backend's band rule paints bad (the fixture contradicts the
   *       number on purpose)
   * When Training draws the squad's average condition
   * Then its bar is filled in the backend's tone, not the green a 70-up threshold picked.
   */
  it("paints the average condition bar in the backend's tone", async () => {
    const state = createGameState(true);
    invokeMock.mockImplementation(async (command: string) => {
      if (command === "get_squad_fitness") {
        return createSquadFitness({
          average_condition: 90,
          average_status: createConditionStatus("Critical"),
        });
      }
      return command === "get_squad" ? state.players : state;
    });

    render(<TrainingTab gameState={state} />);

    const average = await screen.findByRole("progressbar", { name: "training.avgCondition" });
    await waitFor(() => expect(average.firstElementChild).toHaveClass("bg-tone-bad-solid"));
    expect(average.firstElementChild).not.toHaveClass("bg-positive-solid");
  });

  /**
   * Given a squad whose only player is injured, so the backend has no healthy first-team player to
   *       average (its average is null) but still a band for him
   * When Training has the backend's answer (his band is on the list)
   * Then the average's bar is no progress bar: "Avg Condition 0%" would read out a number that
   * doesn't exist.
   */
  it("exposes no average progress bar while there is no average", async () => {
    const state = createGameState(true);
    state.players = [
      createPlayer({
        id: "p-injured",
        match_name: "Sidelined",
        condition: 30,
        injury: { name: "hamstring_strain", days_remaining: 9 },
      }),
    ];
    invokeMock.mockImplementation(async (command: string) => {
      if (command === "get_squad_fitness") {
        return createSquadFitness({
          players: 0,
          average_condition: null,
          statuses: { "p-injured": createConditionStatus("Exhausted") },
        });
      }
      return command === "get_squad" ? state.players : state;
    });

    render(<TrainingTab gameState={state} />);

    const injured = await screen.findByRole("listitem", { name: /Sidelined/ });
    expect(await within(injured).findByText("Exhausted")).toBeInTheDocument();
    expect(screen.queryByRole("progressbar", { name: "training.avgCondition" })).toBeNull();
  });
});
