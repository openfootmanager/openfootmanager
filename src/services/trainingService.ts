import { invoke } from "@tauri-apps/api/core";

import type { TrainingFocus } from "../store/generated/TrainingFocus";
import type { TrainingIntensity } from "../store/generated/TrainingIntensity";
import type { TrainingSchedule } from "../store/generated/TrainingSchedule";
import type { GameStateData } from "../store/gameStore";
import type { TrainingFocusAttributesData, TrainingGroupData } from "../store/types";
import { invokeForCareer } from "./careerInvoke";

// Lives in `store/types.ts` with the rest of the wire shape — `TeamData.training_groups` needs
// it, and a type the store depends on cannot sit in a service the store does not import.
// Re-exported here so existing imports keep working.
export type { TrainingGroupData } from "../store/types";

export async function setTraining(
  focus: TrainingFocus,
  intensity: TrainingIntensity,
): Promise<GameStateData> {
  return invokeForCareer<GameStateData>("set_training", {
    focus,
    intensity,
  });
}

export async function setTrainingSchedule(schedule: TrainingSchedule): Promise<GameStateData> {
  return invokeForCareer<GameStateData>("set_training_schedule", {
    schedule,
  });
}

export async function setTrainingGroups(groups: TrainingGroupData[]): Promise<GameStateData> {
  return invokeForCareer<GameStateData>("set_training_groups", {
    groups,
  });
}

export async function setPlayerTrainingFocus(
  playerId: string,
  focus: TrainingFocus | null,
): Promise<GameStateData> {
  return invokeForCareer<GameStateData>("set_player_training_focus", {
    playerId,
    focus,
  });
}

export async function getTrainingFocusAttributes(): Promise<TrainingFocusAttributesData[]> {
  return invoke<TrainingFocusAttributesData[]>("get_training_focus_attributes");
}
