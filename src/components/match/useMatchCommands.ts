import { useState } from "react";

import type { MatchSnapshot } from "./types";
import { sendMatchCommand } from "./matchCommands";

interface UseMatchCommandsArgs {
  userSide: "Home" | "Away" | null;
  isSpectator: boolean;
  onSnapshotUpdate: (snap: MatchSnapshot) => void;
}

/**
 * The in-match commands a manager can send from the live screen at once (formation and play style),
 * and the visibility of the substitutions dialog. Swaps and roles are staged and sent by the
 * dialog itself. Kept out of `MatchLive` so the screen carries only the match's lifecycle.
 */
export function useMatchCommands({
  userSide,
  isSpectator,
  onSnapshotUpdate,
}: UseMatchCommandsArgs) {
  const [showSubPanel, setShowSubPanel] = useState(false);

  const handleFormationChange = async (formation: string) => {
    if (!userSide || isSpectator) return;
    try {
      const snap = await sendMatchCommand({ ChangeFormation: { side: userSide, formation } });
      onSnapshotUpdate(snap);
    } catch (err) {
      console.error("Formation change failed:", err);
    }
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
    handleFormationChange,
    handlePlayStyleChange,
  };
}
