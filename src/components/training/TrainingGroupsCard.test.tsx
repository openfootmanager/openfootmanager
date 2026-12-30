import { useState, type ComponentProps } from "react";
import { useTrainingSave } from "./useTrainingSave";
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import {
  useGameStore,
  type GameStateData,
  type PlayerData,
  type TeamData,
} from "../../store/gameStore";
import type { TrainingGroupData } from "../../store/types";
import { i18nReady } from "../../i18n";
import TrainingGroupsCard from "./TrainingGroupsCard";
import { createSeasonContext, createTeam } from "../../test-utils/factories";

const setTrainingGroupsMock = vi.fn();
const setPlayerTrainingFocusMock = vi.fn();

vi.mock("../../hooks/usePositionGroups", async () => {
  const { cannedPositionsModule } = await import("../../test-utils/positionTable");
  return cannedPositionsModule();
});

vi.mock("../../hooks/useConditionBands", async () => {
  const { cannedConditionBandsModule } = await import("../../test-utils/conditionBands");
  return cannedConditionBandsModule();
});
vi.mock("../../services/trainingService", () => ({
  setTrainingGroups: (...args: unknown[]) => setTrainingGroupsMock(...args),
  setPlayerTrainingFocus: (...args: unknown[]) => setPlayerTrainingFocusMock(...args),
}));

vi.mock("react-i18next", () => ({
  initReactI18next: { type: "3rdParty", init: () => undefined },
  useTranslation: () => ({
    t: (key: string, _params?: Record<string, string | number>, fallback?: string) => {
      if (key === "training.groups.trainingGroups") return "Training Groups";
      if (key === "training.groups.noGroups") return "No groups";
      if (key === "training.groups.addGroup") return "Add Group";
      if (key === "training.groups.groupName") return "Group Name";
      if (key === "training.groups.trainingGroupsDesc") return "Groups description";
      if (key === "training.groups.teamDefault") return "Team Default";
      if (key === "training.groups.group") return "Group";
      if (key === "training.effectiveFocus") return "Effective Focus";
      if (key === "training.groups.removeGroup") return "Remove Group";
      if (key.startsWith("training.groups.defaultGroupNames.")) return fallback ?? "Group";
      if (key.startsWith("training.focuses.")) return key.replace("training.focuses.", "");
      if (key === "common.player") return "Player";
      if (key === "common.position") return "Position";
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

function createGameState(team: TeamData): GameStateData {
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
    teams: [team],
    players: [createPlayer()],
    staff: [],
    messages: [],
    news: [],
    league: null,
    scouting_assignments: [],
    board_objectives: [],
  };
}

function GroupHost({
  setIsSaving,
  onGameUpdate,
  ...props
}: Omit<ComponentProps<typeof TrainingGroupsCard>, "save"> & {
  setIsSaving: (value: boolean) => void;
  onGameUpdate: (game: GameStateData) => void;
}) {
  const { save, error } = useTrainingSave(setIsSaving, onGameUpdate);
  return (
    <>
      {error && <p role="alert">{error}</p>}
      <TrainingGroupsCard {...props} save={save} />
    </>
  );
}

const keepers: TrainingGroupData = {
  id: "grp-1",
  name: "Keepers",
  focus: "Technical",
  player_ids: ["player-1"],
};

function EditableGroups() {
  const [team, setTeam] = useState(() => createTeam({ training_groups: [keepers] }));
  const [isSaving, setIsSaving] = useState(false);
  return (
    <GroupHost
      team={team}
      onGameUpdate={(game) => setTeam(game.teams[0])}
      roster={[createPlayer()]}
      isSaving={isSaving}
      setIsSaving={setIsSaving}
      trainingFocusIds={["Physical", "Technical", "Recovery"]}
      trainingFocusIcons={{}}
    />
  );
}

function editGroup() {
  const user = userEvent.setup();
  setTrainingGroupsMock.mockImplementation(async (groups: TrainingGroupData[]) =>
    createGameState(createTeam({ training_groups: groups })),
  );
  render(<EditableGroups />);
  return { user, input: screen.getByRole("textbox", { name: "Group Name" }) };
}

function delayNextSave() {
  let finish!: () => void;
  const pending = new Promise<void>((resolve) => {
    finish = resolve;
  });
  setTrainingGroupsMock.mockImplementationOnce(async (groups: TrainingGroupData[]) => {
    await pending;
    return createGameState(createTeam({ training_groups: groups }));
  });
  return finish;
}

async function changeFocusSlowly() {
  const editor = editGroup();
  const finish = delayNextSave();
  const focus = screen.getByRole("combobox", { name: /Keepers/ });
  await editor.user.click(focus);
  await editor.user.click(screen.getByRole("option", { name: "Recovery.label" }));
  expect(focus).toBeDisabled();
  return { ...editor, focus, finish };
}

describe("TrainingGroupsCard", () => {
  beforeEach(() => {
    setTrainingGroupsMock.mockReset();
    setPlayerTrainingFocusMock.mockReset();
  });

  /** Given a saved group, when the manager types quickly and tabs out, then one save carries the complete name. */
  it("saves the whole typed name once on blur", async () => {
    const { user, input } = editGroup();
    await user.clear(input);
    await user.type(input, "First Team Keepers");
    expect(input).toHaveValue("First Team Keepers");
    expect(setTrainingGroupsMock).not.toHaveBeenCalled();
    await user.tab();
    expect(setTrainingGroupsMock).toHaveBeenCalledTimes(1);
    expect(setTrainingGroupsMock).toHaveBeenCalledWith([
      { ...keepers, name: "First Team Keepers" },
    ]);
    expect(input).toHaveValue("First Team Keepers");
  });

  /** Given a new name, when Enter confirms it and focus moves, then blur cannot save twice. */
  it("saves a rename once on Enter", async () => {
    const { user, input } = editGroup();
    await user.type(input, " A{Enter}");
    expect(setTrainingGroupsMock).toHaveBeenCalledWith([{ ...keepers, name: "Keepers A" }]);
    expect(input).toHaveFocus();
    await user.tab();
    expect(setTrainingGroupsMock).toHaveBeenCalledTimes(1);
  });

  /** Given an edit, when the original name is retyped, then no save starts. */
  it("skips an unchanged name", async () => {
    const { user, input } = editGroup();
    await user.clear(input);
    await user.type(input, "Keepers");
    await user.tab();
    expect(setTrainingGroupsMock).not.toHaveBeenCalled();
  });

  /** Given a draft, when Escape cancels it, then the saved name returns without a write on blur. */
  it("restores the saved name on Escape", async () => {
    const { user, input } = editGroup();
    await user.type(input, " B{Escape}");
    expect(input).toHaveValue("Keepers");
    await user.tab();
    expect(setTrainingGroupsMock).not.toHaveBeenCalled();
  });

  /** Given a changed name, when the game refuses it, then the alert explains why the saved name returned. */
  it("shows the translated refusal and restores the saved name", async () => {
    await i18nReady;
    const { user, input } = editGroup();
    setTrainingGroupsMock.mockRejectedValueOnce("be.error.careerChanged");
    await user.type(input, " B{Enter}");
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "The career changed before this could be saved.",
    );
    expect(setTrainingGroupsMock).toHaveBeenCalledTimes(1);
    expect(input).toHaveValue("Keepers");
    expect(input).toHaveFocus();
  });

  /** Given a named group, when its name is cleared and confirmed, then the empty string is saved unchanged. */
  it("allows an empty group name", async () => {
    const { user, input } = editGroup();
    await user.clear(input);
    await user.tab();
    expect(setTrainingGroupsMock).toHaveBeenCalledWith([{ ...keepers, name: "" }]);
    expect(input).toHaveValue("");
  });

  /** Given a slow focus save, when its reply arrives midword, then typing continues from the draft. */
  it("keeps letters typed before and after another save finishes", async () => {
    const { user, input, finish, focus } = await changeFocusSlowly();
    await user.clear(input);
    await user.type(input, "De");
    expect(input).toHaveValue("De");
    await act(async () => finish());
    expect(focus).toHaveTextContent("Recovery.label");
    await user.keyboard("fence");
    expect(input).toHaveValue("Defence");
    await user.tab();
    expect(setTrainingGroupsMock).toHaveBeenLastCalledWith([
      { ...keepers, name: "Defence", focus: "Recovery" },
    ]);
  });

  /** Given a pending focus change, when Enter submits a rename, then the rename includes the new focus. */
  it("waits for the saved group list when a rename overlaps another save", async () => {
    const { user, input, finish } = await changeFocusSlowly();
    await user.type(input, " B{Enter}");
    expect(setTrainingGroupsMock).toHaveBeenCalledTimes(1);
    await act(async () => finish());
    expect(setTrainingGroupsMock).toHaveBeenCalledTimes(2);
    expect(setTrainingGroupsMock).toHaveBeenLastCalledWith([
      { ...keepers, name: "Keepers B", focus: "Recovery" },
    ]);
    expect(input).toHaveValue("Keepers B");
  });

  /** Given two submitted names, when the first save finishes, then the second name stays visible. */
  it("keeps the latest name visible while earlier renames finish", async () => {
    const { user, input } = editGroup();
    const first = delayNextSave();
    const second = delayNextSave();
    await user.type(input, " B{Enter}");
    await user.clear(input);
    await user.type(input, "Reserves{Enter}");
    await act(async () => first());
    expect(input).toHaveValue("Reserves");
    expect(setTrainingGroupsMock).toHaveBeenLastCalledWith([{ ...keepers, name: "Reserves" }]);
    await act(async () => second());
    expect(input).toHaveValue("Reserves");
  });

  /** Given a rename waiting for a focus change, when a new career opens, then neither old edit reaches it. */
  it("drops a queued rename and its preceding reply when the career changes", async () => {
    const { user, input, finish } = await changeFocusSlowly();
    await user.type(input, " B{Enter}");
    const { careerEpoch } = useGameStore.getState();
    try {
      act(() => useGameStore.setState({ careerEpoch: careerEpoch + 1 }));
      await act(async () => finish());
      expect(setTrainingGroupsMock).toHaveBeenCalledTimes(1);
      expect(screen.getByRole("combobox", { name: /Keepers/ })).toHaveTextContent(
        "Technical.label",
      );
    } finally {
      act(() => useGameStore.setState({ careerEpoch }));
    }
  });

  /** Given matching group IDs in two careers, when the career changes, then the unsaved draft stays behind. */
  it("starts with the saved name when another career uses the same group ID", async () => {
    const { user, input } = editGroup();
    await user.type(input, " draft");
    const { careerEpoch } = useGameStore.getState();
    try {
      act(() => useGameStore.setState({ careerEpoch: careerEpoch + 1 }));
      expect(screen.getByRole("textbox", { name: "Group Name" })).toHaveValue("Keepers");
      expect(setTrainingGroupsMock).not.toHaveBeenCalled();
    } finally {
      act(() => useGameStore.setState({ careerEpoch }));
    }
  });

  function renderGroup() {
    const onGameUpdate = vi.fn();
    render(
      <GroupHost
        team={createTeam({
          training_groups: [{ id: "grp-1", name: "Keepers", focus: "Technical", player_ids: [] }],
        })}
        onGameUpdate={onGameUpdate}
        roster={[createPlayer({ training_focus: "Recovery" })]}
        isSaving={false}
        setIsSaving={vi.fn()}
        trainingFocusIds={["Physical", "Technical", "Recovery"]}
        trainingFocusIcons={{}}
      />,
    );
    return onGameUpdate;
  }

  /** Given a player on Recovery, when a new focus is refused, then the player keeps Recovery and sees the reason. */
  it("keeps the individual focus after a refused change", async () => {
    await i18nReady;
    setPlayerTrainingFocusMock.mockRejectedValueOnce("be.error.unknownTrainingFocus");
    const update = renderGroup();
    const control = screen.getByRole("combobox", { name: /Effective Focus.*J\. Smith/ });
    fireEvent.click(control);
    fireEvent.click(screen.getByRole("option", { name: "Technical.label" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("Unknown training focus");
    expect(setPlayerTrainingFocusMock).toHaveBeenCalledWith("player-1", "Technical");
    expect(control).toHaveTextContent("Recovery.label");
    expect(update).not.toHaveBeenCalled();
  });

  /** Given a technical group, when its focus is refused, then the group retains its focus with a translated error. */
  it("keeps the group focus after a refused change", async () => {
    await i18nReady;
    setTrainingGroupsMock.mockRejectedValueOnce("be.error.unknownTrainingFocus");
    const update = renderGroup();
    const control = screen.getByRole("combobox", { name: /Keepers/ });
    fireEvent.click(control);
    fireEvent.click(screen.getByRole("option", { name: "Physical.label" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("Unknown training focus");
    expect(control).toHaveTextContent("Technical.label");
    expect(update).not.toHaveBeenCalled();
  });

  /**
   * Given a training group and a squad player at 72% condition
   * When the card lists the squad below the group
   * Then the percentage uses the backend's fair tone for the tiring band.
   */
  it("paints a player's condition in its backend band", () => {
    render(
      <GroupHost
        // The player rows are drawn once there is a group.
        team={createTeam({
          training_groups: [{ id: "grp-1", name: "Group 1", focus: "Physical", player_ids: [] }],
        })}
        onGameUpdate={vi.fn()}
        roster={[createPlayer({ condition: 72 })]}
        isSaving={false}
        setIsSaving={vi.fn()}
        trainingFocusIds={["Physical", "Technical", "Recovery"]}
        trainingFocusIcons={{}}
      />,
    );

    expect(screen.getByText("72%")).toHaveClass("text-tone-fair");
  });

  it("renders the empty groups state", () => {
    render(
      <GroupHost
        team={createTeam()}
        onGameUpdate={vi.fn()}
        roster={[createPlayer()]}
        isSaving={false}
        setIsSaving={vi.fn()}
        trainingFocusIds={["Physical", "Technical", "Recovery"]}
        trainingFocusIcons={{}}
      />,
    );

    expect(screen.getByText("Training Groups")).toBeInTheDocument();
    expect(screen.getByText("No groups")).toBeInTheDocument();
  });

  it("adds a training group and forwards the updated game state", async () => {
    const updatedState = createGameState(
      createTeam({
        training_groups: [
          {
            id: "grp-1",
            name: "Group 1",
            focus: "Physical",
            player_ids: [],
          },
        ],
      }),
    );
    const onGameUpdate = vi.fn();
    const setIsSaving = vi.fn();
    setTrainingGroupsMock.mockResolvedValue(updatedState);

    render(
      <GroupHost
        team={createTeam()}
        onGameUpdate={onGameUpdate}
        roster={[createPlayer()]}
        isSaving={false}
        setIsSaving={setIsSaving}
        trainingFocusIds={["Physical", "Technical", "Recovery"]}
        trainingFocusIcons={{}}
      />,
    );

    fireEvent.click(screen.getByRole("button", { name: /Add Group/i }));

    await waitFor(() => {
      expect(setTrainingGroupsMock).toHaveBeenCalledTimes(1);
      expect(onGameUpdate).toHaveBeenCalledWith(updatedState);
      expect(setIsSaving).toHaveBeenCalledWith(true);
      expect(setIsSaving).toHaveBeenCalledWith(false);
    });
  });
});
