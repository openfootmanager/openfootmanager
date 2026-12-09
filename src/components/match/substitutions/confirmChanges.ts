// Sends the changes a manager has staged to the engine, in the order he staged them.
import { applyRoleChange } from "../applyRoleChange";
import { applySubstitutions } from "../applySubstitutions";
import type { MatchSnapshot } from "../types";
import type { StagedChange, StagedPlan } from "./stagedChanges";

/** How a confirmation went: how many changes the engine took, and what is still staged. */
export interface ConfirmOutcome {
  appliedCount: number;
  total: number;
  /** The refused change and every change after it, still staged. Empty when all went through. */
  remaining: StagedChange[];
  /** The change the engine refused, with its reason (a translation key). */
  refused?: { change: StagedChange; reason: string };
}

/**
 * Each change is validated by the engine on its own, so the first refusal stops the confirmation:
 * what was applied stays applied (and is reported through `onSnapshot` as it happens), and the
 * refused change and the ones after it are left staged for the manager to look at.
 */
export async function confirmChanges(
  side: "Home" | "Away",
  plan: StagedPlan,
  onSnapshot: (snapshot: MatchSnapshot) => void,
): Promise<ConfirmOutcome> {
  for (const [index, change] of plan.entries()) {
    const result =
      change.kind === "swap"
        ? await applySubstitutions(side, [{ offId: change.offId, onId: change.onId }], onSnapshot)
        : await applyRoleChange(side, change.playerId, change.role, onSnapshot);
    if (!result.applied) {
      return {
        appliedCount: index,
        total: plan.length,
        remaining: plan.slice(index),
        refused: { change, reason: result.reason },
      };
    }
  }
  return { appliedCount: plan.length, total: plan.length, remaining: [] };
}
