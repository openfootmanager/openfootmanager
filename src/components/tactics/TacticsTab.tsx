import type { JSX } from "react";
import { useCallback, useEffect, useRef, useState } from "react";
import type { GameStateData, PlayerSelectionOptions } from "../../store/gameStore";
import type { PlayerRole } from "../../store/types";
import { useTranslation } from "react-i18next";
import { setPlayerRole } from "../../services/squadService";
import { resolveTranslatedErrorMessage } from "../../utils/errorMessage";

import TacticsLineupSection from "./TacticsLineupSection";
import { effectivePlayerRoles, setupKey } from "./TacticsTab.helpers";
import TacticsSetPieces from "./TacticsSetPieces";
import TacticsWorkbench from "./TacticsWorkbench";
import TacticsCommandBar from "./TacticsCommandBar";
import TacticsDialogs from "./TacticsDialogs";
import { usePresetChoice } from "./usePresetChoice";
import { useTacticsLibrary } from "./useTacticsLibrary";
import { useTacticsLineup } from "./useTacticsLineup";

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
  // The formation of the game the last write was answered with, known the moment it is answered:
  // the write queued behind it runs before the screen has drawn that answer.
  const savedFormation = useRef<string | null>(null);
  const onGameUpdate = useCallback(
    (game: GameStateData) => {
      setWriteError(null);
      const managed = game.teams.find((club) => club.id === game.manager.team_id);
      if (managed) savedFormation.current = managed.formation;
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
    handleSlotSpotChange,
    handlePlayStyleChange,
    handleApplyTacticPreset,
    clearLineupSelection,
    handleConfirmSwap,
    handleTacticsPhaseChange,
    lineupReady,
    lineup,
  } = lineupState;

  // A formation that changed some other way (another screen, an agent) is the saved one too.
  useEffect(() => {
    savedFormation.current = formation;
  }, [formation]);

  // The roles shown in the table and on the pitch: the match's own (the lineup's), not a stored one
  // a move to another slot left stale.
  const effectiveRoles = effectivePlayerRoles(lineup, team?.player_roles);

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

  // A slot is a number in the formation the pitch drew when it was dropped. A drop made while a
  // change of shape was still saving waits behind it, and by its turn that number is another slot
  // of the new shape, whose spots the change has just cleared: it is not saved.
  const placeSlotOfDrawnFormation = async (
    slotIndex: number,
    spot: Parameters<typeof handleSlotSpotChange>[1],
  ): Promise<boolean> => {
    const drawnFormation = formation;
    const saved = await runAfterApplies(() =>
      (savedFormation.current ?? drawnFormation) === drawnFormation
        ? handleSlotSpotChange(slotIndex, spot)
        : Promise.resolve(false),
    );
    return saved === true;
  };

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
      >
        <TacticsLineupSection
          state={lineupState}
          playerRoles={effectiveRoles}
          onRoleChange={changePlayerRole}
          onSlotPositionChange={(slotIndex, position) =>
            void runAfterApplies(() => handleSlotPositionChange(slotIndex, position))
          }
          // Queued behind a tactic still being applied; a write that never ran saved nothing.
          onSlotSpotChange={placeSlotOfDrawnFormation}
          onSelectPlayer={onSelectPlayer}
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
    </div>
  );
}
