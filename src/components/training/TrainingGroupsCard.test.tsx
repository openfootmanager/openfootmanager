import type { ComponentProps } from "react";
import { useTrainingSave } from "./useTrainingSave";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { GameStateData, PlayerData, TeamData } from "../../store/gameStore";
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

describe("TrainingGroupsCard", () => {
  beforeEach(() => {
    setTrainingGroupsMock.mockReset();
    setPlayerTrainingFocusMock.mockReset();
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
