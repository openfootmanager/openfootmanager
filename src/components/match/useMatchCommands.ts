import { useState } from "react";

import type {
  MatchSnapshot,
  RoleChangeOutcome,
  SubstitutionOutcome,
  SubstitutionSwap,
} from "./types";
import { applyRoleChange } from "./applyRoleChange";
import { applySubstitutions } from "./applySubstitutions";
import type { PlayerMove } from "./formationPitchMoves";
import { sendMatchCommand, sendPlayerMove } from "./matchCommands";

interface UseMatchCommandsArgs {
  userSide: "Home" | "Away" | null;
  isSpectator: boolean;
  onSnapshotUpdate: (snap: MatchSnapshot) => void;
}

/**
 * The in-match commands a manager can send from the live screen, and the substitution panel's
 * visibility. Kept out of `MatchLive` so the screen carries only the match's lifecycle.
 */
export function useMatchCommands({
  userSide,
  isSpectator,
  onSnapshotUpdate,
}: UseMatchCommandsArgs) {
  const [showSubPanel, setShowSubPanel] = useState(false);

  // Apply the queued substitutions; the screen closes only when every one went through.
  const handleSubstitutions = async (swaps: SubstitutionSwap[]): Promise<SubstitutionOutcome> => {
    if (!userSide || isSpectator) {
      return { applied: true };
    }
    const outcome = await applySubstitutions(userSide, swaps, onSnapshotUpdate);
    if (outcome.applied) {
      setShowSubPanel(false);
    }
    return outcome;
  };

  const handleFormationChange = async (formation: string) => {
    if (!userSide || isSpectator) return;
    try {
      const snap = await sendMatchCommand({ ChangeFormation: { side: userSide, formation } });
      onSnapshotUpdate(snap);
    } catch (err) {
      console.error("Formation change failed:", err);
    }
  };

  // Two starters swapped or one stood somewhere on the panel's pitch: for this match only.
  const handlePlayerMove = async (playerId: string, move: PlayerMove) => {
    if (!userSide || isSpectator) return;
    try {
      onSnapshotUpdate(await sendPlayerMove(userSide, playerId, move));
    } catch (err) {
      console.error("Player move failed:", err);
    }
  };

  const handleRoleChange = async (playerId: string, role: string): Promise<RoleChangeOutcome> => {
    if (!userSide || isSpectator) return { applied: true };
    return applyRoleChange(userSide, playerId, role, onSnapshotUpdate);
  };

  const handlePlayStyleChange = async (playStyle: string) => {
    if (!userSide || isSpectator) return;
    try {
      const snap = await sendMatchCommand({
        ChangePlayStyle: { side: userSide, play_style: playStyle },
      });
      onSnapshotUpdate(snap);
    } catch (err) {
      console.error("Play style change failed:", err);
    }
  };

  return {
    showSubPanel,
    setShowSubPanel,
    handleSubstitutions,
    handleFormationChange,
    handleRoleChange,
    handlePlayStyleChange,
    handlePlayerMove,
  };
}
