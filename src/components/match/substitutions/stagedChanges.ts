// The changes a manager has lined up in the substitutions screen but not yet confirmed: swaps and
// role changes, in the order he made them. Pure rules over a list; the screen holds the list and the
// engine hears about it only when he confirms (`confirmChanges`).

export type StagedChange =
  | { kind: "swap"; offId: string; onId: string }
  | { kind: "role"; playerId: string; role: string };

export type StagedPlan = readonly StagedChange[];

export const EMPTY_PLAN: StagedPlan = [];

const isSwap = (change: StagedChange): change is Extract<StagedChange, { kind: "swap" }> =>
  change.kind === "swap";

function sameChange(left: StagedChange, right: StagedChange): boolean {
  if (left.kind === "swap" && right.kind === "swap") {
    return left.offId === right.offId && left.onId === right.onId;
  }
  if (left.kind === "role" && right.kind === "role") {
    return left.playerId === right.playerId && left.role === right.role;
  }
  return false;
}

/**
 * Lines up `onId` to replace `offId`. A starter comes off once and a bench player goes on once, so a
 * swap that names either replaces the earlier one; a role staged for the starter goes with him.
 * Unchanged when the substitutions left cannot cover it.
 */
export function stageSwap(
  plan: StagedPlan,
  offId: string,
  onId: string,
  substitutionsLeft: number,
): StagedPlan {
  const kept = plan.filter((change) =>
    isSwap(change) ? change.offId !== offId && change.onId !== onId : change.playerId !== offId,
  );
  if (swapsStaged(kept) + 1 > substitutionsLeft) {
    return plan;
  }
  return [...kept, { kind: "swap", offId, onId }];
}

/**
 * Lines up a role for a starter. Naming the role he already has takes a staged one back, and a
 * starter who is coming off takes no role.
 */
export function stageRole(
  plan: StagedPlan,
  playerId: string,
  role: string,
  currentRole: string,
): StagedPlan {
  if (plan.some((change) => isSwap(change) && change.offId === playerId)) {
    return plan;
  }
  const without = plan.filter((change) => isSwap(change) || change.playerId !== playerId);
  return role === currentRole ? without : [...without, { kind: "role", playerId, role }];
}

/** Takes one staged change back. */
export function unstage(plan: StagedPlan, change: StagedChange): StagedPlan {
  return plan.filter((staged) => !sameChange(staged, change));
}

/** How many substitutions the plan uses; a role uses none. */
export function swapsStaged(plan: StagedPlan): number {
  return plan.filter(isSwap).length;
}

/** The role staged for a player, if any. */
export function stagedRoleOf(plan: StagedPlan, playerId: string): string | undefined {
  for (const change of plan) {
    if (change.kind === "role" && change.playerId === playerId) {
      return change.role;
    }
  }
  return undefined;
}

/** Whether leaving the screen would lose something the manager has not confirmed. */
export function hasUnconfirmed(plan: StagedPlan): boolean {
  return plan.length > 0;
}
