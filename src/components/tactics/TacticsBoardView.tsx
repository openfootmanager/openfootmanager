import type { JSX } from "react";

import TacticsPitch from "./TacticsPitch";
import type { useTacticsLineup } from "./useTacticsLineup";
import type { useTacticsDrag } from "./useTacticsDrag";
import type { useTacticsUndo } from "./useTacticsUndo";

type LineupState = ReturnType<typeof useTacticsLineup>;
type DragState = ReturnType<typeof useTacticsDrag>;
type UndoState = ReturnType<typeof useTacticsUndo>;

interface TacticsBoardViewProps {
  state: LineupState;
  /** 拖拽机由 TacticsTab 持有（人员列表是工作台的另一列，共用同一台）。 */
  onBeginDrag: DragState["beginDrag"];
  ghost: DragState["ghost"];
  draggingPlayerId: string | null;
  hoverSlot: number | null;
  onDetailSelect: (playerId: string) => void;
  handleAutoPick: () => void;
  undo: UndoState;
}

/**
 * 战术板的球场列：主操作面 + 一键最佳首发/撤销工具条。
 * 拖拽机、人员列表、详情抽屉、幽灵与播报都在 TacticsTab（人员列表是工作台右列）。
 */
export default function TacticsBoardView({
  state,
  onBeginDrag,
  ghost,
  draggingPlayerId,
  hoverSlot,
  onDetailSelect,
  handleAutoPick,
  undo,
}: TacticsBoardViewProps): JSX.Element {
  const {
    pitchSlots,
    formation,
    familiarity,
    effectiveMatchRoles,
    outOfPositionCount,
    lineupReady,
    selectedPlayerId,
    comparePlayerId,
    team,
  } = state;

  return (
    <div className="flex h-full min-h-0 items-center justify-center">
      <div className="flex h-full w-full max-w-[40rem] flex-col">
        {/* 一键最佳首发 + 撤销已移进球场卡片头部：球场是自包含的阵容工作台。 */}
        <TacticsPitch
          familiarity={familiarity}
          lineupReady={lineupReady}
          formation={formation}
          matchRoles={effectiveMatchRoles}
          tacticsPhase={team?.tactics_phase}
          selectedPlayerId={selectedPlayerId}
          comparePlayerId={comparePlayerId}
          outOfPositionCount={outOfPositionCount}
          pitchSlots={pitchSlots}
          onBeginDrag={onBeginDrag}
          onSelectPlayer={onDetailSelect}
          ghost={ghost}
          draggingPlayerId={draggingPlayerId}
          hoverSlot={hoverSlot}
          handleAutoPick={handleAutoPick}
          undo={undo}
        />
      </div>
    </div>
  );
}
