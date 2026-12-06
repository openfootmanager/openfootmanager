import type { JSX } from "react";
import { useTranslation } from "react-i18next";

import type { PlayerData } from "../../store/gameStore";
import { getPreferredPositions, translatePositionLabel } from "../squad/SquadTab.helpers";
import { PlayerAvatar } from "../ui";
import type { DragSource } from "./dragResolve";

interface TacticsBenchListProps {
  /** 替补 + 后备（不在首发里的全部合格球员）。 */
  players: PlayerData[];
  onBeginDrag: (source: DragSource, event: React.PointerEvent) => void;
  onSelectPlayer: (playerId: string) => void;
  selectedPlayerId: string | null;
}

/**
 * 战术板右侧的球员列表：可拖拽到球场上场，点选打开详情抽屉。
 */
export default function TacticsBenchList({
  players,
  onBeginDrag,
  onSelectPlayer,
  selectedPlayerId,
}: TacticsBenchListProps): JSX.Element {
  const { t } = useTranslation();
  return (
    <ul
      aria-label={t("tactics.benchList")}
      className="flex h-full flex-col gap-1 overflow-y-auto p-2"
    >
      {players.map((player) => (
        <li
          key={player.id}
          data-testid={`bench-item-${player.id}`}
          onPointerDown={(event) => onBeginDrag({ kind: "bench", playerId: player.id }, event)}
          onClick={() => onSelectPlayer(player.id)}
          className={`flex cursor-grab items-center gap-2 rounded-lg px-2 py-1.5 ${
            selectedPlayerId === player.id
              ? "bg-accent-500/15 ring-1 ring-accent-300/60"
              : "hover:bg-panel-2"
          }`}
        >
          <PlayerAvatar player={player} />
          <span className="flex min-w-0 flex-col">
            <span className="truncate text-sm font-semibold">
              {player.match_name || player.full_name}
            </span>
            {/* 可踢位置（自然位 + 备选位）：不点开详情也能看出谁能顶哪个槽。 */}
            <span className="truncate text-caption text-fg-muted">
              {getPreferredPositions(player)
                .map((position) => translatePositionLabel(t, position))
                .join(" · ")}
            </span>
          </span>
        </li>
      ))}
    </ul>
  );
}
