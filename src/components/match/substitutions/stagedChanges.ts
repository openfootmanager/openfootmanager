// The changes a manager has lined up in the substitutions screen but not yet confirmed: swaps and
// role changes, in the order he made them. Pure rules over a list; the screen holds the list and the
// engine hears about it only when he confirms (`confirmChanges`).

import type { PlayerRole } from "../../../store/types";

export type StagedChange =
  | { kind: "swap"; offId: string; onId: string }
  | { kind: "role"; playerId: string; role: PlayerRole };

export type StagedPlan = readonly StagedChange[];

export const EMPTY_PLAN: StagedPlan = [];

const isSwap = (change: StagedChange): change is Extract<StagedChange, { kind: "swap" }> =>
  change.kind === "swap";

/** The swaps of a plan, in the order they would be sent. */
export function stagedSwaps(plan: StagedPlan): Extract<StagedChange, { kind: "swap" }>[] {
  return plan.filter(isSwap);
}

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
 * swap that names either replaces the earlier one, and takes that one's place in the order. A role
 * staged for the starter goes with him, and one staged for a player whose swap is replaced goes
 * with that swap (unless he is still the one coming on): he would still be on the bench when it
 * was sent. Unchanged when the substitutions left cannot cover it.
 */
export function stageSwap(
  plan: StagedPlan,
  offId: string,
  onId: string,
  substitutionsLeft: number,
): StagedPlan {
  const replaced = plan.filter(isSwap).filter((swap) => swap.offId === offId || swap.onId === onId);
  const isReplaced = new Set<StagedChange>(replaced);
  // The player this swap brings on keeps his role: he still comes on, whoever he replaces.
  const droppedIncoming = new Set(
    replaced.map((swap) => swap.onId).filter((incoming) => incoming !== onId),
  );
  const kept = plan.filter(
    (change) =>
      !isReplaced.has(change) &&
      !(
        change.kind === "role" &&
        (change.playerId === offId || droppedIncoming.has(change.playerId))
      ),
  );
  if (swapsStaged(kept) + 1 > substitutionsLeft) {
    return plan;
  }
  const swap: StagedChange = { kind: "swap", offId, onId };
  const firstReplaced = plan.findIndex((change) => isReplaced.has(change));
  if (firstReplaced < 0) {
    return [...kept, swap];
  }
  const place = plan.slice(0, firstReplaced).filter((change) => kept.includes(change)).length;
  return [...kept.slice(0, place), swap, ...kept.slice(place)];
}

/**
 * Lines up a role for a starter. Naming the role he already has takes a staged one back, and a
 * starter who is coming off takes no role.
 */
export function stageRole(
  plan: StagedPlan,
  playerId: string,
  role: PlayerRole,
  currentRole: PlayerRole,
): StagedPlan {
  if (plan.some((change) => isSwap(change) && change.offId === playerId)) {
    return plan;
  }
  const without = plan.filter((change) => isSwap(change) || change.playerId !== playerId);
  return role === currentRole ? without : [...without, { kind: "role", playerId, role }];
}

/** Takes one staged change back; a swap takes the role staged for its incoming player with it. */
export function unstage(plan: StagedPlan, change: StagedChange): StagedPlan {
  return plan.filter(
    (staged) =>
      !sameChange(staged, change) &&
      !(change.kind === "swap" && staged.kind === "role" && staged.playerId === change.onId),
  );
}

/** How many substitutions the plan uses; a role uses none. */
export function swapsStaged(plan: StagedPlan): number {
  return plan.filter(isSwap).length;
}

/**
 * The plan without the staged roles the engine would now refuse: a role staged for a starter whose
 * admitted roles, as the engine last said them, no longer include it (a formation change moved him
 * to a slot that does not admit it). The same plan when nothing is refused; a player the engine
 * lists no roles for keeps his.
 */
export function withoutRefusedRoles(
  plan: StagedPlan,
  admitted: Readonly<Record<string, readonly PlayerRole[]>>,
): StagedPlan {
  const kept = plan.filter((change) => {
    if (change.kind !== "role") return true;
    const roles = admitted[change.playerId];
    return roles === undefined || roles.includes(change.role);
  });
  return kept.length === plan.length ? plan : kept;
}

/** The role staged for a player, if any. */
export function stagedRoleOf(plan: StagedPlan, playerId: string): PlayerRole | undefined {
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
