// The staged changes as the tray words them: who comes off and on, what state each is in, and the
// role the engine says the substitute will have. Pure: the screen hands it what it knows.
import type { PlayerRole } from "../../../store/types";
import { resolveBackendText } from "../../../utils/backendI18n";
import type { ConditionStatus } from "../../../store/types";
import type { EnginePlayerData } from "../types";
import type { TrayLine } from "./ChangesTray";
import type { StagedPlan } from "./stagedChanges";

export interface TrayLineInputs {
  plan: StagedPlan;
  players: ReadonlyMap<string, EnginePlayerData>;
  numberOf: (playerId: string) => number | null | undefined;
  conditionOf: (playerId: string) => ConditionStatus | undefined;
  /** The engine's answer for a swap, once it has given it. */
  roleAfter: (offId: string, onId: string) => PlayerRole | undefined;
  /** The backend's line rank of a position, so "another line" is its table's word, not ours. */
  lineRankOf: (position: string) => number;
  t: (key: string, options?: Record<string, unknown>) => string;
}

/** "Exhausted 33": the band's word and the number, as the tables show them. */
export function conditionWords(
  status: ConditionStatus | undefined,
  condition: number | undefined,
): string {
  const word = status ? resolveBackendText(status.label_key, "") : "";
  return `${word} ${Math.round(condition ?? 0)}`.trim();
}

export function buildTrayLines({
  plan,
  players,
  numberOf,
  conditionOf,
  roleAfter,
  lineRankOf,
  t,
}: TrayLineInputs): TrayLine[] {
  const nameOf = (id: string) => {
    const number = numberOf(id);
    return `${number == null ? "" : `#${number} `}${players.get(id)?.name ?? ""}`;
  };
  return plan.map((change) => {
    if (change.kind === "role") {
      const current = players.get(change.playerId)?.role ?? "Standard";
      return {
        change,
        text: `${nameOf(change.playerId)}: ${t(`tactics.playerRoles.${current}`)} → ${t(
          `tactics.playerRoles.${change.role}`,
        )}`,
        facts: "",
      };
    }
    const off = players.get(change.offId);
    const on = players.get(change.onId);
    const role = roleAfter(change.offId, change.onId);
    const facts = [
      `${conditionWords(conditionOf(change.offId), off?.condition)} → ${conditionWords(
        conditionOf(change.onId),
        on?.condition,
      )}`,
      off && on && lineRankOf(off.position) !== lineRankOf(on.position)
        ? t("substitutions.otherLine")
        : "",
      role ? t("substitutions.roleOnComingOn", { role: t(`tactics.playerRoles.${role}`) }) : "",
    ].filter((fact) => fact !== "");
    return {
      change,
      text: `${nameOf(change.offId)} → ${nameOf(change.onId)}`,
      facts: facts.join(" · "),
    };
  });
}
