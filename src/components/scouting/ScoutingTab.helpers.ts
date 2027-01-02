import type { ScoutingAssignment, StaffData } from "../../store/gameStore";
import { MAX_ASSIGNMENTS_PER_SCOUT } from "../../store/generated/GameRules";

type ScoutWorkloadAssignment = Pick<ScoutingAssignment, "scout_id">;

export function scoutAssignmentCount(
  assignments: ScoutWorkloadAssignment[],
  scoutId: string,
): number {
  return assignments.filter((assignment) => assignment.scout_id === scoutId).length;
}

export function calculateAvailableScouts(
  scouts: StaffData[],
  assignments: ScoutWorkloadAssignment[],
): StaffData[] {
  return scouts.filter(
    (scout) => scoutAssignmentCount(assignments, scout.id) < MAX_ASSIGNMENTS_PER_SCOUT,
  );
}
