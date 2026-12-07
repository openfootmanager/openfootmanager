import { useCallback, useEffect, useMemo, useState } from "react";
import type { JSX } from "react";
import { useTranslation } from "react-i18next";

import { autoPickStartingXi } from "../../lib/autoPickStartingXi";
import { isMatchDayEligible } from "../../lib/playerSquad";
import type { PlayerSelectionOptions } from "../../store/gameStore";
import type { PlayerRole } from "../../store/types";
import { slotPositionsOf } from "../squad/SquadTab.helpers";
import { Button } from "../ui";
import { applyDropAction } from "./applyDropAction";
import type { DropTarget } from "./dragResolve";
import TacticsBenchList from "./TacticsBenchList";
import TacticsPitch from "./TacticsPitch";
import TacticsPlayerDetailDrawer from "./TacticsPlayerDetailDrawer";
import type { useTacticsLineup } from "./useTacticsLineup";
import { useTacticsDrag } from "./useTacticsDrag";
import { useTacticsUndo, type UndoSnapshot } from "./useTacticsUndo";

type LineupState = ReturnType<typeof useTacticsLineup>;

interface TacticsBoardViewProps {
  state: LineupState;
  playerRoles: Record<string, PlayerRole> | undefined;
  onRoleChange: (playerId: string, role: PlayerRole) => void;
  onSelectPlayer: (id: string, options?: PlayerSelectionOptions) => void;
}

/**
 * 战术板：球场（主操作面）+ 右侧球员列表 + 详情抽屉。
 * 持有拖拽状态机、撤销栈、一键最佳首发与点选详情。
 */
export default function TacticsBoardView({
  state,
  playerRoles,
  onRoleChange,
  onSelectPlayer,
}: TacticsBoardViewProps): JSX.Element {
  const { t } = useTranslation();
  const {
    pitchSlots,
    bench,
    formation,
    lineup,
    familiarity,
    positionTable,
    playersById,
    available,
    startingXI,
    persistStartingXI,
    handleFormationChange,
    handleSlotPositionChange,
    effectiveMatchRoles,
    outOfPositionCount,
    lineupReady,
    selectedPlayerId,
    comparePlayerId,
    team,
  } = state;

  const [selectedForDetail, setSelectedForDetail] = useState<string | null>(null);
  const [announcement, setAnnouncement] = useState("");

  const startingXiIds = useMemo(() => startingXI.map((p) => p.id), [startingXI]);

  // 拖拽判定所需的实时阵容事实。
  const resolveCtx = useMemo(
    () => ({
      slotOccupant: (slotIndex: number) =>
        pitchSlots.find((s) => s.index === slotIndex)?.player?.id ?? null,
      isGoalkeeperSlot: (slotIndex: number) =>
        positionTable.groupOf(
          pitchSlots.find((s) => s.index === slotIndex)?.position ?? "",
        ) === "Goalkeeper",
      isGoalkeeper: (playerId: string) =>
        positionTable.groupOf(playersById.get(playerId)?.position ?? "") === "Goalkeeper",
      isEligible: (playerId: string) =>
        isMatchDayEligible(playersById.get(playerId) ?? { match_day_eligible: false }),
    }),
    [pitchSlots, positionTable, playersById],
  );

  // 用指针坐标命中落点：槽位 > 替补区 > 球场外。
  const hitTest = useCallback((x: number, y: number): DropTarget | null => {
    const el = document.elementFromPoint(x, y);
    const slotEl = el?.closest<HTMLElement>("[data-slot-index]");
    if (slotEl) return { kind: "slot", slotIndex: Number(slotEl.dataset.slotIndex) };
    if (el?.closest("[data-bench-list]")) return { kind: "bench" };
    return null;
  }, []);

  // 当前快照（写入前压栈用）。
  const snapshot = useCallback(
    (): UndoSnapshot => ({
      startingXiIds,
      formation,
      slotPositions: pitchSlots.map((s) => s.position),
    }),
    [startingXiIds, formation, pitchSlots],
  );

  // 撤销重放：把状态写回快照值。
  const replay = useCallback(
    async (snap: UndoSnapshot) => {
      if (snap.formation !== formation) await handleFormationChange(snap.formation);
      for (let i = 0; i < snap.slotPositions.length; i++) {
        const current = pitchSlots.find((s) => s.index === i)?.position;
        if (snap.slotPositions[i] && snap.slotPositions[i] !== current) {
          await handleSlotPositionChange(i, snap.slotPositions[i] as string);
        }
      }
      if (snap.startingXiIds.join(",") !== startingXiIds.join(",")) {
        await persistStartingXI(snap.startingXiIds);
      }
    },
    [formation, pitchSlots, startingXiIds, handleFormationChange, handleSlotPositionChange, persistStartingXI],
  );

  const undo = useTacticsUndo({ replay });

  // 落点：判定 → 应用 → 压撤销快照 → 持久化。
  const onDrop = useCallback(
    (action: import("./dragResolve").DropAction) => {
      const next = applyDropAction(action, {
        startingXiIds,
        playersById,
        formation,
        positionTable,
        familiarity,
        lineup,
        available,
      });
      if (!next) return;
      undo.push(snapshot());
      void persistStartingXI(next);
      // 拖拽结果播报（无障碍）。
      const nameOf = (id: string) => playersById.get(id)?.match_name ?? id;
      if (action.type === "swap") {
        setAnnouncement(
          t("tactics.dragAnnounce.swap", {
            a: nameOf(startingXiIds[action.a]),
            b: nameOf(startingXiIds[action.b]),
          }),
        );
      } else if (action.type === "promote") {
        setAnnouncement(t("tactics.dragAnnounce.promote", { player: nameOf(action.playerId) }));
      } else if (action.type === "demote") {
        setAnnouncement(t("tactics.dragAnnounce.demote", { player: nameOf(action.playerId) }));
      }
    },
    [startingXiIds, playersById, formation, positionTable, familiarity, lineup, available, persistStartingXI, undo, snapshot],
  );

  const onSelect = useCallback((playerId: string) => setSelectedForDetail(playerId), []);

  const drag = useTacticsDrag({ onDrop, onSelect, hitTest, resolveCtx });

  // 一键最佳首发。
  const handleAutoPick = useCallback(() => {
    const slotPositions = slotPositionsOf(formation, lineup);
    const next = autoPickStartingXi({
      players: available,
      slotPositions,
      positionTable,
      familiarity,
      currentXiIds: startingXiIds,
    });
    if (!next) return;
    undo.push(snapshot());
    void persistStartingXI(next);
  }, [formation, lineup, available, positionTable, familiarity, startingXiIds, persistStartingXI, undo, snapshot]);

  // Ctrl+Z 撤销。
  useEffect(() => {
    function onKey(e: KeyboardEvent) {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "z") {
        e.preventDefault();
        void undo.undo();
      }
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [undo]);

  const detailPlayer = selectedForDetail ? playersById.get(selectedForDetail) ?? null : null;
  const detailSlot = detailPlayer
    ? pitchSlots.find((s) => s.player?.id === detailPlayer.id)
    : undefined;
  const detailIsStarter = Boolean(detailSlot);

  return (
    <div className="flex h-full min-h-0 gap-4">
      {/* 球场：主操作面，充满可用高度。 */}
      <div className="flex min-w-0 flex-1 items-center justify-center">
        <div className="flex h-full w-full max-w-[40rem] flex-col">
          {/* 一键最佳首发 + 撤销：球场上方工具条（不再绝对定位盖住卡片标题）。 */}
          <div className="mb-2 flex shrink-0 gap-2">
            <Button size="sm" variant="outline" onClick={handleAutoPick} disabled={!lineupReady || undo.isReplaying}>
              {t("tactics.autoPick")}
            </Button>
            <Button size="sm" variant="outline" onClick={() => void undo.undo()} disabled={!undo.canUndo || undo.isReplaying}>
              {t("tactics.undo")}
            </Button>
          </div>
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
            onBeginDrag={drag.beginDrag}
            onSelectPlayer={onSelect}
            ghost={drag.ghost}
            draggingPlayerId={drag.dragging?.playerId ?? null}
            hoverSlot={drag.hoverTarget?.kind === "slot" ? drag.hoverTarget.slotIndex : null}
          />
        </div>
      </div>

      {/* 右侧球员列表：可拖上场，点选开详情。拖拽悬停时高亮为落点。 */}
      <div
        data-bench-list
        className={`w-64 shrink-0 overflow-hidden rounded-lg border border-line bg-panel ${
          drag.hoverTarget?.kind === "bench" ? "ring-2 ring-accent-300/70" : ""
        }`}
      >
        <TacticsBenchList
          players={bench}
          onBeginDrag={drag.beginDrag}
          onSelectPlayer={onSelect}
          selectedPlayerId={selectedForDetail}
        />
      </div>

      {/* 详情抽屉：点选球员后从右侧滑入。 */}
      {detailPlayer ? (
        <TacticsPlayerDetailDrawer
          player={detailPlayer}
          position={detailSlot?.position ?? detailPlayer.position}
          role={playerRoles?.[detailPlayer.id] ?? null}
          onRoleChange={onRoleChange}
          matchRoles={effectiveMatchRoles}
          onAssignMatchRole={(role, playerId) => state.handleAssignMatchRole(role, playerId)}
          onPromote={(playerId) => void state.handlePromoteBenchPlayer(playerId)}
          onDemote={(playerId) => void state.handleDemoteStarter(playerId)}
          onAssignBestFit={(playerId) => void state.handleAssignBestFit(playerId)}
          onOpenProfile={onSelectPlayer}
          onClose={() => setSelectedForDetail(null)}
          canPromote={!detailIsStarter}
          canDemote={detailIsStarter}
        />
      ) : null}

      {/* 拖拽结果播报（屏幕阅读器）。 */}
      <div aria-live="polite" className="sr-only">
        {announcement}
      </div>

      {/* 拖拽幽灵：跟随指针。 */}
      {drag.ghost && drag.dragging ? (
        <div
          className="pointer-events-none fixed z-50 -translate-x-1/2 -translate-y-1/2 rounded-lg bg-accent-500/90 px-2 py-1 text-xs font-bold text-white shadow-lg"
          style={{ left: drag.ghost.x, top: drag.ghost.y }}
        >
          {playersById.get(drag.dragging.playerId)?.match_name ?? ""}
        </div>
      ) : null}
    </div>
  );
}
