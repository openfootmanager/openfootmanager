import { beforeAll, describe, expect, it } from "vitest";

import { i18nReady } from "../../../i18n";
import type { ConditionStatus } from "../../../store/types";
import type { EnginePlayerData } from "../types";
import type { StagedPlan } from "./stagedChanges";
import { buildTrayLines, type TrayLineInputs } from "./trayLines";

beforeAll(async () => {
  await i18nReady;
});

const player = (id: string, name: string, position: string, role = "Standard") =>
  ({ id, name, position, role, condition: id === "a" ? 33 : 100 }) as EnginePlayerData;

const PLAYERS = new Map([
  ["a", player("a", "Maes", "Midfielder")],
  ["x", player("x", "Stevens", "Midfielder", "Mezzala")],
  ["y", player("y", "Barbosa", "Goalkeeper")],
]);

const exhausted: ConditionStatus = {
  band: "Exhausted",
  label_key: "be.condition.exhausted",
  tone: "low",
};

const inputs = (plan: StagedPlan, overrides: Partial<TrayLineInputs> = {}): TrayLineInputs => ({
  plan,
  players: PLAYERS,
  numberOf: (id) => ({ a: 10, x: 16, y: 13 })[id as "a" | "x" | "y"],
  conditionOf: (id) => (id === "a" ? exhausted : undefined),
  roleAfter: () => undefined,
  lineRankOf: (position) => ({ Goalkeeper: 0, Midfielder: 2 })[position] ?? 9,
  t: (key, options) => (options ? `${key} ${JSON.stringify(options)}` : key),
  ...overrides,
});

describe("buildTrayLines", () => {
  /**
   * Given a swap of an exhausted midfielder for a fresh one
   * When the tray's line is built
   * Then it names both with their shirt numbers and says each one's condition.
   */
  it("words a swap with the players' numbers and conditions", () => {
    const [line] = buildTrayLines(inputs([{ kind: "swap", offId: "a", onId: "x" }]));

    expect(line.text).toBe("#10 Maes → #16 Stevens");
    expect(line.facts).toContain("100");
    expect(line.facts).toMatch(/33/);
  });

  /**
   * Given the engine has said the substitute keeps no role but Standard
   * When the swap's line is built
   * Then the fact is the engine's role, translated, and not a guess from the positions.
   */
  it("says the role the engine gave, once it has", () => {
    const plan: StagedPlan = [{ kind: "swap", offId: "a", onId: "x" }];

    const without = buildTrayLines(inputs(plan))[0].facts;
    const withRole = buildTrayLines(inputs(plan, { roleAfter: () => "Standard" }))[0].facts;

    expect(without).not.toContain("roleOnComingOn");
    expect(withRole).toContain("substitutions.roleOnComingOn");
    // The engine's role, not the incoming player's own (Mezzala).
    expect(withRole).toContain("tactics.playerRoles.Standard");
    expect(withRole).not.toContain("tactics.playerRoles.Mezzala");
  });

  /**
   * Given a goalkeeper coming on for a midfielder
   * When the swap's line is built
   * Then it says it is another line, by the backend's line ranks; the same line says nothing.
   */
  it("says another line when the positions are on different lines", () => {
    const another = buildTrayLines(inputs([{ kind: "swap", offId: "a", onId: "y" }]))[0].facts;
    const same = buildTrayLines(inputs([{ kind: "swap", offId: "a", onId: "x" }]))[0].facts;

    expect(another).toContain("substitutions.otherLine");
    expect(same).not.toContain("substitutions.otherLine");
  });

  /**
   * Given a role staged for a starter
   * When the line is built
   * Then it names the starter and the role he has and the one he will have.
   */
  it("words a role change from the role he has to the new one", () => {
    const [line] = buildTrayLines(inputs([{ kind: "role", playerId: "x", role: "Carrilero" }]));

    expect(line.text).toBe(
      "#16 Stevens: tactics.playerRoles.Mezzala → tactics.playerRoles.Carrilero",
    );
    expect(line.facts).toBe("");
  });
});
