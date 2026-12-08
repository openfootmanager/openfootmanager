// The changes a manager has lined up in the substitutions screen but not yet confirmed: swaps and
// role changes, in the order he made them. Pure rules over a list; the screen holds the list and the
// engine hears about it only when he confirms (`confirmChanges`).
//
// This file is a scaffold for the red tests: the rules arrive with the implementation commit.

export type StagedChange =
  | { kind: "swap"; offId: string; onId: string }
  | { kind: "role"; playerId: string; role: string };

export type StagedPlan = readonly StagedChange[];

export const EMPTY_PLAN: StagedPlan = [];

/** Lines up `onId` to replace `offId`; unchanged when no substitution is left for it. */
export function stageSwap(
  plan: StagedPlan,
  _offId: string,
  _onId: string,
  _substitutionsLeft: number,
): StagedPlan {
  return plan;
}

/** Lines up a role for a starter; naming the role he already has takes a staged one back. */
export function stageRole(
  plan: StagedPlan,
  _playerId: string,
  _role: string,
  _currentRole: string,
): StagedPlan {
  return plan;
}

/** Takes one staged change back. */
export function unstage(plan: StagedPlan, _change: StagedChange): StagedPlan {
  return plan;
}

/** How many substitutions the plan uses. */
export function swapsStaged(_plan: StagedPlan): number {
  return -1;
}

/** The role staged for a player, if any. */
export function stagedRoleOf(_plan: StagedPlan, _playerId: string): string | undefined {
  return "unset";
}

/** Whether leaving the screen would lose something the manager has not confirmed. */
export function hasUnconfirmed(_plan: StagedPlan): boolean {
  return false;
}
