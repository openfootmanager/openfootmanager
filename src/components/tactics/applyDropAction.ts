import type { FamiliarityTable } from "../../hooks/useFamiliarity";
import type { PositionTable } from "../../lib/positionTable";
import type { PlayerData } from "../../store/gameStore";
import type { TacticsLineup } from "../../store/generated/TacticsLineup";
import { buildDemoteFromStartingXi } from "../squad/SquadTab.helpers";
import type { DropAction } from "./dragResolve";

export interface ApplyDropArgs {
  startingXiIds: string[];
  playersById: Map<string, PlayerData>;
  formation: string;
  positionTable: PositionTable;
  familiarity: FamiliarityTable;
  lineup: TacticsLineup | null;
  /** 可上场的全部球员（撤下时自动补位用）。 */
  available: PlayerData[];
}

/**
 * 把一个 DropAction 变成新的首发数组。
 * swap/promote 直接改写数组；demote 复用 buildDemoteFromStartingXi（自动补位，无替补可补则 null）。
 * 无变化或被拒返回 null（不触发写入）。
 */
export function applyDropAction(action: DropAction, args: ApplyDropArgs): string[] | null {
  const { startingXiIds } = args;

  switch (action.type) {
    case "none":
      return null;

    case "swap": {
      const next = [...startingXiIds];
      [next[action.a], next[action.b]] = [next[action.b], next[action.a]];
      return next.join(",") === startingXiIds.join(",") ? null : next;
    }

    case "promote": {
      if (startingXiIds[action.toSlot] === action.playerId) return null;
      const next = [...startingXiIds];
      next[action.toSlot] = action.playerId;
      return next;
    }

    case "demote":
      return buildDemoteFromStartingXi(
        startingXiIds,
        args.available,
        args.formation,
        action.playerId,
        args.positionTable,
        args.familiarity,
        args.lineup,
      );
  }
}
