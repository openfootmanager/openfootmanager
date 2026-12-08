// Sends the changes a manager has staged to the engine, in the order he staged them.
//
// This file is a scaffold for the red tests: it sends nothing yet; the real body arrives with the
// implementation commit.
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

export async function confirmChanges(
  _side: "Home" | "Away",
  plan: StagedPlan,
  _onSnapshot: (snapshot: MatchSnapshot) => void,
): Promise<ConfirmOutcome> {
  return { appliedCount: 0, total: plan.length, remaining: [...plan] };
}
