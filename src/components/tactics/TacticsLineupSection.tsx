import { useState } from "react";
import type { JSX, ReactNode } from "react";
import { useTranslation } from "react-i18next";

import type { PlayerSelectionOptions } from "../../store/gameStore";
import type { PlayerRole } from "../../store/types";
import TacticsBoardView from "./TacticsBoardView";
import TacticsPlayerTable from "./TacticsPlayerTable";
import type { useTacticsLineup } from "./useTacticsLineup";
import type { useTacticsDrag } from "./useTacticsDrag";
import type { useTacticsUndo } from "./useTacticsUndo";

type DragState = ReturnType<typeof useTacticsDrag>;
type UndoState = ReturnType<typeof useTacticsUndo>;

type LineupState = ReturnType<typeof useTacticsLineup>;

interface TacticsLineupSectionProps {
  state: LineupState;
  playerRoles: Record<string, PlayerRole> | undefined;
  onRoleChange: (playerId: string, role: PlayerRole) => void;
  onSlotPositionChange: (slotIndex: number, position: string) => void;
  onSelectPlayer: (id: string, options?: PlayerSelectionOptions) => void;
  /** 指令条（阵型/风格/战术/保存）：渲染在标签行右侧，两个标签下都可见。 */
  commandBar?: ReactNode;
  /** 拖拽机（由 TacticsTab 持有，球场与人员列表共用）。 */
  onBeginDrag: DragState["beginDrag"];
  ghost: DragState["ghost"];
  draggingPlayerId: string | null;
  hoverSlot: number | null;
  onDetailSelect: (playerId: string) => void;
  handleAutoPick: () => void;
  undo: UndoState;
}

type BoardTab = "board" | "data";

/** 每个槽位按索引的位置（数据视图表格的后备）。 */
function slotPositionsByIndex(slots: readonly { index: number; position: string }[]): string[] {
  const positions: string[] = [];
  for (const slot of slots) positions[slot.index] = slot.position;
  return positions;
}

/**
 * 阵容区域：标签式容器。"战术板"标签是球场主操作面（拖拽/点选），
 * "数据视图"标签是原球员表（下拉框与菜单，键盘可达路径）。
 */
export default function TacticsLineupSection({
  state,
  playerRoles,
  onRoleChange,
  onSlotPositionChange,
  onSelectPlayer,
  commandBar,
  onBeginDrag,
  ghost,
  draggingPlayerId,
  hoverSlot,
  onDetailSelect,
  handleAutoPick,
  undo,
}: TacticsLineupSectionProps): JSX.Element {
  const { t } = useTranslation();
  const [tab, setTab] = useState<BoardTab>("board");
  const { startingXI, bench, pitchSlots, lineup, effectiveMatchRoles } = state;

  return (
    <div className="flex h-full min-h-0 flex-col gap-2">
      {/* 标签行：左侧视图切换，右侧指令条——两个视图下阵型/风格/保存都改得到。 */}
      <div className="flex flex-wrap items-center gap-2">
        <div role="tablist" aria-label={t("tactics.playerTable")} className="flex gap-1">
        <button
          type="button"
          role="tab"
          data-testid="tactics-tab-board"
          aria-selected={tab === "board"}
          onClick={() => setTab("board")}
          className={`rounded-lg px-3 py-1.5 text-sm font-semibold ${
            tab === "board" ? "bg-accent-500/15 text-fg" : "text-fg-muted hover:text-fg"
          }`}
        >
          {t("tactics.boardTab")}
        </button>
        <button
          type="button"
          role="tab"
          data-testid="tactics-tab-data"
          aria-selected={tab === "data"}
          onClick={() => setTab("data")}
          className={`rounded-lg px-3 py-1.5 text-sm font-semibold ${
            tab === "data" ? "bg-accent-500/15 text-fg" : "text-fg-muted hover:text-fg"
          }`}
        >
          {t("tactics.dataViewTab")}
        </button>
        </div>
        {commandBar ? <div className="ml-auto min-w-0">{commandBar}</div> : null}
      </div>
      <div className="min-h-0 flex-1 overflow-hidden" role="tabpanel">
        {tab === "board" ? (
          <TacticsBoardView
            state={state}
            onBeginDrag={onBeginDrag}
            ghost={ghost}
            draggingPlayerId={draggingPlayerId}
            hoverSlot={hoverSlot}
            onDetailSelect={onDetailSelect}
            handleAutoPick={handleAutoPick}
            undo={undo}
          />
        ) : (
          <TacticsPlayerTable
            starters={startingXI}
            others={bench}
            slotPositions={slotPositionsByIndex(pitchSlots)}
            lineup={lineup}
            playerRoles={playerRoles}
            matchRoles={effectiveMatchRoles}
            selectedPlayerId={state.selectedPlayerId}
            comparePlayerId={state.comparePlayerId}
            onTacticalSelect={(playerId, section) => {
              void state.handleLineupPlayerClick(playerId, section);
            }}
            onRoleChange={onRoleChange}
            onSlotPositionChange={onSlotPositionChange}
            onOpenPlayerProfile={onSelectPlayer}
            onAssignMatchRole={(role, playerId) => {
              void state.handleAssignMatchRole(role, playerId);
            }}
            onPromoteBench={(playerId) => {
              void state.handlePromoteBenchPlayer(playerId);
            }}
            onDemoteStarter={(playerId) => {
              void state.handleDemoteStarter(playerId);
            }}
            onAssignBestFit={(playerId) => {
              void state.handleAssignBestFit(playerId);
            }}
            onClearSelection={state.clearLineupSelection}
          />
        )}
      </div>
    </div>
  );
}
