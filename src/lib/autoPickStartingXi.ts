import type { FamiliarityTable } from "../hooks/useFamiliarity";
import type { PlayerData } from "../store/gameStore";
import { getPlayerOvr } from "./helpers";
import { isMatchDayEligible } from "./playerSquad";
import type { PositionTable } from "./positionTable";

/** 位置适配系数（精确值，spec 第 3 节）。 */
const FIT_MULTIPLIER: Record<string, number> = { natural: 1.0, adapted: 0.9, out: 0.7 };

export interface AutoPickArgs {
  /** 一线队全部球员（首发 + 替补 + 后备）。 */
  players: PlayerData[];
  /** 每个槽位的位置，由调用方经 slotPositionsOf 算好（lib 不导入组件层）。 */
  slotPositions: string[];
  positionTable: PositionTable;
  familiarity: FamiliarityTable;
  /** 当前首发，用于判断"无变化"。 */
  currentXiIds: string[];
}

/** 球员在某槽的排序分：OVR × (状态/100) × 适配系数。 */
function scoreFor(player: PlayerData, slotPosition: string, familiarity: FamiliarityTable): number {
  const word = familiarity.familiarityOf(player.id, slotPosition);
  const fit = word === "natural" ? "natural" : word === "out_of_position" ? "out" : "adapted";
  return getPlayerOvr(player) * (player.condition / 100) * FIT_MULTIPLIER[fit];
}

/**
 * 按位置线排最佳首发：每槽取"OVR×状态×适配"最高且未用过的合格球员，门将槽只收门将。
 * 补不满 11 或无变化时返回 null（不触发写入）。
 */
export function autoPickStartingXi(args: AutoPickArgs): string[] | null {
  const { players, slotPositions, positionTable, familiarity, currentXiIds } = args;
  if (!positionTable.loaded || !familiarity.loaded) return null;

  const eligible = players.filter(isMatchDayEligible);
  const used = new Set<string>();
  const next: string[] = [];

  for (const slotPosition of slotPositions) {
    const isGkSlot = positionTable.groupOf(slotPosition) === "Goalkeeper";
    const candidates = eligible
      .filter((p) => !used.has(p.id))
      .filter((p) => (isGkSlot ? positionTable.groupOf(p.position) === "Goalkeeper" : true))
      .sort((a, b) => scoreFor(b, slotPosition, familiarity) - scoreFor(a, slotPosition, familiarity));
    const pick = candidates[0];
    if (!pick) break; // 合格球员用尽
    used.add(pick.id);
    next.push(pick.id);
  }

  if (next.length < slotPositions.length) return null; // 补不满 11，不写
  if (next.join(",") === currentXiIds.join(",")) return null; // 无变化
  return next;
}
