import { describe, expect, it } from "vitest";

import type { PlayerRole } from "../../../store/types";
import {
  EMPTY_PLAN,
  hasUnconfirmed,
  stageRole,
  stageSwap,
  stagedRoleOf,
  swapsStaged,
  unstage,
  withoutRefusedRoles,
} from "./stagedChanges";

const swap = (offId: string, onId: string) => ({ kind: "swap", offId, onId }) as const;
const role = (playerId: string, newRole: PlayerRole) =>
  ({ kind: "role", playerId, role: newRole }) as const;

describe("staging a swap", () => {
  /**
   * Given nothing staged and two substitutions left
   * When a swap is staged
   * Then it is the plan, and one substitution is used.
   */
  it("lines a swap up", () => {
    const plan = stageSwap(EMPTY_PLAN, "a", "x", 2);

    expect(plan).toEqual([swap("a", "x")]);
    expect(swapsStaged(plan)).toBe(1);
  });

  /**
   * Given a swap staged for starter a
   * When another bench player is chosen for the same starter
   * Then the new one takes the old one's place: a starter comes off once.
   */
  it("replaces the swap of a starter who is already coming off", () => {
    const plan = stageSwap(stageSwap(EMPTY_PLAN, "a", "x", 3), "a", "y", 3);

    expect(plan).toEqual([swap("a", "y")]);
  });

  /**
   * Given a swap staged for bench player x
   * When x is chosen for another starter
   * Then x goes on for the new one only: a bench player comes on once.
   */
  it("replaces the swap of a bench player who is already going on", () => {
    const plan = stageSwap(stageSwap(EMPTY_PLAN, "a", "x", 3), "b", "x", 3);

    expect(plan).toEqual([swap("b", "x")]);
  });

  /**
   * Given two substitutions left and two swaps staged
   * When a third is staged
   * Then the plan stays as it was: no substitution is left for it.
   */
  it("refuses a swap the substitutions left cannot cover", () => {
    const two = stageSwap(stageSwap(EMPTY_PLAN, "a", "x", 2), "b", "y", 2);

    expect(stageSwap(two, "c", "z", 2)).toEqual(two);
  });

  /**
   * Given one substitution left, already spoken for by a swap staged for starter a
   * When another bench player is chosen for a
   * Then it still goes through: replacing uses no extra substitution.
   */
  it("lets a replacement through when the substitutions left are all spoken for", () => {
    const one = stageSwap(EMPTY_PLAN, "a", "x", 1);

    expect(stageSwap(one, "a", "y", 1)).toEqual([swap("a", "y")]);
  });

  /**
   * Given a role staged for starter a
   * When a swap takes a off
   * Then his role goes with him: it would be a change to a player who has left the pitch.
   */
  it("drops the staged role of a starter who is swapped off", () => {
    const plan = stageSwap(stageRole(EMPTY_PLAN, "a", "Stopper", "Standard"), "a", "x", 2);

    expect(plan).toEqual([swap("a", "x")]);
  });
});

describe("a swap's incoming player", () => {
  /**
   * Given a swap a→x with a role staged for the incoming x
   * When another bench player is chosen for a
   * Then x's role goes with his swap: it would be sent while he is still on the bench.
   */
  it("drops the staged role of the incoming player when his swap is replaced", () => {
    const withRole = stageRole(stageSwap(EMPTY_PLAN, "a", "x", 3), "x", "Poacher", "Standard");

    expect(stageSwap(withRole, "a", "y", 3)).toEqual([swap("a", "y")]);
  });

  /**
   * Given a swap a→x with a role staged for the incoming x
   * When x is chosen for another starter b instead
   * Then x still comes on, so his role stays, after the swap that brings him on.
   */
  it("keeps the role of an incoming player whose swap is re-pointed to another starter", () => {
    const withRole = stageRole(stageSwap(EMPTY_PLAN, "a", "x", 3), "x", "Poacher", "Standard");

    expect(stageSwap(withRole, "b", "x", 3)).toEqual([swap("b", "x"), role("x", "Poacher")]);
  });

  /**
   * Given a swap a→x with a role staged for the incoming x
   * When the swap is taken back
   * Then x's role is taken back with it, and a role for somebody else stays.
   */
  it("takes back the role staged for the incoming player with his swap", () => {
    const plan = stageRole(
      stageRole(stageSwap(EMPTY_PLAN, "a", "x", 3), "x", "Poacher", "Standard"),
      "b",
      "Stopper",
      "Standard",
    );

    expect(unstage(plan, swap("a", "x"))).toEqual([role("b", "Stopper")]);
  });

  /**
   * Given swaps a→x, b→y and c→z staged in that order
   * When another bench player is chosen for b
   * Then the new swap keeps b's place in the order: the tray does not reshuffle.
   */
  it("keeps the place of a replaced swap in the order", () => {
    const plan = stageSwap(
      stageSwap(stageSwap(stageSwap(EMPTY_PLAN, "a", "x", 5), "b", "y", 5), "c", "z", 5),
      "b",
      "w",
      5,
    );

    expect(plan).toEqual([swap("a", "x"), swap("b", "w"), swap("c", "z")]);
  });
});

describe("staging a role", () => {
  /**
   * Given a starter on Standard
   * When Stopper is staged for him
   * Then the plan holds it, and it can be read back.
   */
  it("lines a role up for a starter", () => {
    const plan = stageRole(EMPTY_PLAN, "a", "Stopper", "Standard");

    expect(plan).toEqual([role("a", "Stopper")]);
    expect(stagedRoleOf(plan, "a")).toBe("Stopper");
    expect(stagedRoleOf(plan, "b")).toBeUndefined();
  });

  /**
   * Given Stopper staged for a
   * When another role is chosen for him
   * Then the new role replaces it.
   */
  it("replaces the role already staged for a player", () => {
    const first = stageRole(EMPTY_PLAN, "a", "Stopper", "Standard");
    const plan = stageRole(first, "a", "CoverCB", "Standard");

    expect(plan).toEqual([role("a", "CoverCB")]);
  });

  /**
   * Given Stopper staged for a starter on Standard
   * When Standard is chosen for him again
   * Then the staged role is taken back: he is on the role he has.
   */
  it("takes a role back when his current role is chosen again", () => {
    const staged = stageRole(EMPTY_PLAN, "a", "Stopper", "Standard");

    expect(stageRole(staged, "a", "Standard", "Standard")).toEqual([]);
  });

  /**
   * Given a swap staged for a starter
   * When a role is staged for him
   * Then it is refused: he is coming off.
   */
  it("refuses a role for a starter who is coming off", () => {
    const plan = stageSwap(EMPTY_PLAN, "a", "x", 2);

    expect(stageRole(plan, "a", "Stopper", "Standard")).toEqual(plan);
  });

  /**
   * Given only a role staged
   * When the plan's substitutions are counted
   * Then it uses none: a role is no substitution.
   */
  it("uses no substitution for a role", () => {
    expect(swapsStaged(stageRole(EMPTY_PLAN, "a", "Stopper", "Standard"))).toBe(0);
  });
});

describe("taking a change back and leaving", () => {
  /**
   * Given a plan of a swap, a role and another swap
   * When the role is taken back
   * Then the two swaps stay, in their order.
   */
  it("takes one change back and keeps the order of the rest", () => {
    const plan = stageSwap(
      stageRole(stageSwap(EMPTY_PLAN, "a", "x", 3), "b", "Stopper", "Standard"),
      "c",
      "y",
      3,
    );

    expect(unstage(plan, role("b", "Stopper"))).toEqual([swap("a", "x"), swap("c", "y")]);
  });

  /**
   * Given nothing staged, and then one change
   * When leaving is considered
   * Then it asks only when something would be lost.
   */
  it("asks about leaving only when something is staged", () => {
    expect(hasUnconfirmed(EMPTY_PLAN)).toBe(false);
    expect(hasUnconfirmed(stageSwap(EMPTY_PLAN, "a", "x", 1))).toBe(true);
    expect(hasUnconfirmed(stageRole(EMPTY_PLAN, "a", "Stopper", "Standard"))).toBe(true);
  });
});

describe("dropping the roles the engine now refuses", () => {
  /**
   * Given a role staged for a right-back and a swap
   * When the engine's admitted roles no longer include his role (a formation change)
   * Then only that role is dropped, and the swap stays.
   */
  it("drops a staged role his slot no longer admits and keeps the rest", () => {
    const plan = [role("rb", "AttackingFB"), swap("a", "x")];

    const next = withoutRefusedRoles(plan, { rb: ["Standard", "Stopper"], a: ["Standard"] });

    expect(next).toEqual([swap("a", "x")]);
  });

  /**
   * Given every staged role still admitted, or a player the engine lists no roles for
   * When the plan is reconciled
   * Then it is the same plan, not a copy.
   */
  it("returns the same plan when nothing is refused", () => {
    const plan = [role("rb", "AttackingFB"), role("gone", "Poacher")];

    expect(withoutRefusedRoles(plan, { rb: ["Standard", "AttackingFB"] })).toBe(plan);
  });
});
