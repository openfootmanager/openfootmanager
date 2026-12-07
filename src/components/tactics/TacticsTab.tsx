import type { JSX } from "react";
import { useCallback, useEffect, useMemo, useState } from "react";
import type { GameStateData, PlayerSelectionOptions } from "../../store/gameStore";
import type { PlayerRole } from "../../store/types";
import { useTranslation } from "react-i18next";
import { setPlayerRole } from "../../services/squadService";
import { resolveTranslatedErrorMessage } from "../../utils/errorMessage";
import { autoPickStartingXi } from "../../lib/autoPickStartingXi";
import { isMatchDayEligible } from "../../lib/playerSquad";
import { slotPositionsOf } from "../squad/SquadTab.helpers";
import { applyDropAction } from "./applyDropAction";
import type { DropTarget } from "./dragResolve";
import TacticsBenchList from "./TacticsBenchList";
import TacticsLineupSection from "./TacticsLineupSection";
import { effectivePlayerRoles, setupKey } from "./TacticsTab.helpers";
import TacticsPlayerDetailDrawer from "./TacticsPlayerDetailDrawer";
import TacticsSetPieces from "./TacticsSetPieces";
import TacticsWorkbench from "./TacticsWorkbench";
import TacticsCommandBar from "./TacticsCommandBar";
import TacticsDialogs from "./TacticsDialogs";
import { usePresetChoice } from "./usePresetChoice";
import { useTacticsDrag } from "./useTacticsDrag";
import { useTacticsLibrary } from "./useTacticsLibrary";
import { useTacticsLineup } from "./useTacticsLineup";
import { useTacticsUndo, type UndoSnapshot } from "./useTacticsUndo";

interface TacticsTabProps {
  gameState: GameStateData | null;
  onSelectPlayer: (id: string, options?: PlayerSelectionOptions) => void;
  onGameUpdate: (g: GameStateData) => void;
}

export default function TacticsTab({
  gameState,
  onSelectPlayer,
  onGameUpdate: onGameUpdateProp,
}: TacticsTabProps): JSX.Element {
  const { t } = useTranslation();
  // Why the last tactic write did not save, in the player's language. A write that succeeds
  // clears it: the screen then shows what the backend holds.
  const [writeError, setWriteError] = useState<string | null>(null);
  const onWriteError = useCallback((error: unknown) => {
    setWriteError(resolveTranslatedErrorMessage(error));
  }, []);
  const onGameUpdate = useCallback(
    (game: GameStateData) => {
      setWriteError(null);
      onGameUpdateProp(game);
    },
    [onGameUpdateProp],
  );

  const lineupState = useTacticsLineup({ gameState, onGameUpdate, onWriteError });
  const {
    team,
    formation,
    activePlayStyle,
    initialPreset,
    roster,
    startingXI,
    autoSetPieces,
    selectedPlayer,
    comparePlayer,
    canConfirmSwap,
    swapBlockedReason,
    handleFormationChange,
    handleSlotPositionChange,
    handlePlayStyleChange,
    handleApplyTacticPreset,
    clearLineupSelection,
    handleConfirmSwap,
    handleTacticsPhaseChange,
    lineupReady,
    lineup,
    pitchSlots,
    bench,
    familiarity,
    positionTable,
    playersById,
    available,
    persistStartingXI,
    effectiveMatchRoles,
    handleAssignMatchRole,
    handlePromoteBenchPlayer,
    handleDemoteStarter,
    handleAssignBestFit,
  } = lineupState;

  // The roles shown in the table and on the pitch: the match's own (the lineup's), not a stored one
  // a move to another slot left stale.
  const effectiveRoles = effectivePlayerRoles(lineup, team?.player_roles);

  // ── Drag state machine, lifted from the board view so the bench list (a workbench column) and
  // the pitch (the lineup's centre column) share one beginDrag / hoverTarget / ghost. ──
  const [selectedForDetail, setSelectedForDetail] = useState<string | null>(null);
  const [announcement, setAnnouncement] = useState("");

  const startingXiIds = useMemo(() => startingXI.map((p) => p.id), [startingXI]);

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

  const hitTest = useCallback((x: number, y: number): DropTarget | null => {
    const el = document.elementFromPoint(x, y);
    const slotEl = el?.closest<HTMLElement>("[data-slot-index]");
    if (slotEl) return { kind: "slot", slotIndex: Number(slotEl.dataset.slotIndex) };
    if (el?.closest("[data-bench-list]")) return { kind: "bench" };
    return null;
  }, []);

  const snapshot = useCallback(
    (): UndoSnapshot => ({
      startingXiIds,
      formation,
      slotPositions: pitchSlots.map((s) => s.position),
    }),
    [startingXiIds, formation, pitchSlots],
  );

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
      const nameOf = (id: string) => playersById.get(id)?.match_name ?? id;
      if (action.type === "swap") {
        setAnnouncement(
          t("tactics.dragAnnounce.swap", { a: nameOf(startingXiIds[action.a]), b: nameOf(startingXiIds[action.b]) }),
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

  // The bench list, a workbench column: drag it onto the pitch, click it to open the detail.
  const benchList = (
    <div
      data-bench-list
      className={`h-full overflow-hidden rounded-lg border border-line bg-panel ${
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
  );

  // A role chosen in the table or on the pitch: one write, and a refusal is shown, not only logged.
  function changePlayerRole(playerId: string, role: PlayerRole) {
    void setPlayerRole(playerId, role)
      .then(onGameUpdate)
      .catch((error: unknown) => {
        console.error("Failed to set player role:", error);
        onWriteError(error);
      });
  }

  const {
    activeTactic,
    tacticLibrary,
    isCommandBarDirty,
    libraryLoaded,
    canResetTactic,
    handleResetTactic,
    applyTacticSelection,
    runAfterApplies,
    isTacticWriteOut,
    handleCreateCustomTactic,
    handleDuplicateTactic,
    handleSaveTactic,
    canDeleteTactic,
    handleDeleteTactic,
    canRenameTactic,
    handleRenameTactic,
  } = useTacticsLibrary({
    gameState,
    formation,
    activePlayStyle,
    initialPreset,
    onApplyPreset: handleApplyTacticPreset,
    onKeepInstructions: (nextFormation, playStyle) =>
      handleApplyTacticPreset(nextFormation, playStyle, { keepInstructions: true }),
    onGameUpdate,
    onWriteError,
    onWriteSaved: () => setWriteError(null),
  });

  const presetChoice = usePresetChoice(
    (tactic, keepInstructions) => applyTacticSelection(tactic, { keepInstructions }),
    setupKey(formation, activePlayStyle),
    runAfterApplies,
  );
  const isBusy = isTacticWriteOut || presetChoice.lookingUp;

  if (!team) {
    return <p className="text-gray-500 dark:text-gray-400">{t("common.noTeam")}</p>;
  }

  return (
    // The tab fills the workspace (it is one of `tabFillsWorkspace`'s): its regions scroll, the page
    // doesn't.
    <div className="flex min-h-0 w-full flex-1 flex-col gap-4">
      {writeError ? (
        <p
          role="alert"
          className="rounded-lg border border-line bg-danger-tint px-4 py-2 text-body font-medium text-danger"
        >
          {writeError}
        </p>
      ) : null}
      {lineupReady ? null : (
        <p role="status" className="text-caption text-fg-muted">
          {t("common.lineupLoading")}
        </p>
      )}

      <TacticsWorkbench
        tacticsPhase={team?.tactics_phase}
        onTacticsPhaseChange={(patch) => {
          void handleTacticsPhaseChange(patch);
        }}
        setPieces={
          <TacticsSetPieces
            allSquad={roster}
            autoSetPieces={autoSetPieces}
            matchRoles={team.match_roles}
            onGameUpdate={onGameUpdate}
            onWriteError={onWriteError}
            startingPlayers={startingXI}
          />
        }
        rightColumn={benchList}
      >
        <TacticsLineupSection
          state={lineupState}
          playerRoles={effectiveRoles}
          onRoleChange={changePlayerRole}
          onSlotPositionChange={(slotIndex, position) =>
            void runAfterApplies(() => handleSlotPositionChange(slotIndex, position))
          }
          onSelectPlayer={onSelectPlayer}
          onBeginDrag={drag.beginDrag}
          ghost={drag.ghost}
          draggingPlayerId={drag.dragging?.playerId ?? null}
          hoverSlot={drag.hoverTarget?.kind === "slot" ? drag.hoverTarget.slotIndex : null}
          onDetailSelect={onSelect}
          handleAutoPick={handleAutoPick}
          undo={undo}
          commandBar={
            <TacticsCommandBar
              activeTactic={activeTactic}
              activePlayStyle={activePlayStyle}
              formation={formation}
              isDirty={isCommandBarDirty}
              libraryLoaded={libraryLoaded}
              busy={isBusy}
              canReset={canResetTactic}
              onReset={() => {
                presetChoice.invalidate();
                void handleResetTactic();
              }}
              canDelete={canDeleteTactic}
              canRename={canRenameTactic}
              onRename={handleRenameTactic}
              onCreateNew={handleCreateCustomTactic}
              onDelete={handleDeleteTactic}
              onDuplicate={handleDuplicateTactic}
              onFormationChange={(nextFormation) => {
                // At the edit, not when its write lands: the setupKey check cannot see it until the reply.
                presetChoice.invalidate();
                void runAfterApplies(() => handleFormationChange(nextFormation));
              }}
              onPlayStyleChange={(playStyle) => {
                presetChoice.invalidate();
                void runAfterApplies(() => handlePlayStyleChange(playStyle));
              }}
              onSave={handleSaveTactic}
              onSelectTactic={(id) => {
                const nextTactic = tacticLibrary.find((entry) => entry.id === id);
                if (!nextTactic) {
                  return;
                }

                void presetChoice.choose(nextTactic);
              }}
              tacticLibrary={tacticLibrary}
            />
          }
        />
      </TacticsWorkbench>

      <TacticsDialogs
        presetChoice={presetChoice}
        selectedPlayer={selectedPlayer}
        comparePlayer={comparePlayer}
        canConfirmSwap={canConfirmSwap}
        swapBlockedReason={swapBlockedReason}
        onCloseCompare={clearLineupSelection}
        onConfirmSwap={() => {
          void handleConfirmSwap();
        }}
      />

      {/* Detail drawer: slides in from the right when a player is picked (pitch or bench list). */}
      {detailPlayer ? (
        <TacticsPlayerDetailDrawer
          player={detailPlayer}
          position={detailSlot?.position ?? detailPlayer.position}
          role={effectiveRoles?.[detailPlayer.id] ?? null}
          onRoleChange={changePlayerRole}
          matchRoles={effectiveMatchRoles}
          onAssignMatchRole={handleAssignMatchRole}
          onPromote={(playerId) => void handlePromoteBenchPlayer(playerId)}
          onDemote={(playerId) => void handleDemoteStarter(playerId)}
          onAssignBestFit={(playerId) => void handleAssignBestFit(playerId)}
          onOpenProfile={onSelectPlayer}
          onClose={() => setSelectedForDetail(null)}
          canPromote={!detailIsStarter}
          canDemote={detailIsStarter}
        />
      ) : null}

      {/* Drag result announcement (screen reader). */}
      <div aria-live="polite" className="sr-only">
        {announcement}
      </div>

      {/* Drag ghost: follows the pointer. */}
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
