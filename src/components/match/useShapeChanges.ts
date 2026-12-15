// Formation and play style changes a manager makes in a live match, and the engine's refusal of one.
import { useState } from "react";

import { extractErrorMessage } from "../../utils/errorText";
import { sendMatchCommand } from "./matchCommands";
import type { MatchSnapshot } from "./types";

/**
 * The two changes that take effect at once, for the manager's side (`null`: a spectator, so
 * nothing is sent). A refusal is kept as the engine's translation key, for `ShapeFailure` to say in
 * words, until the next change goes through; the screen's snapshot is passed on only for a change
 * the engine took.
 */
export function useShapeChanges(
  side: "Home" | "Away" | null,
  onSnapshot: (snapshot: MatchSnapshot) => void,
) {
  const [failure, setFailure] = useState<string | null>(null);

  async function send(command: Record<string, unknown>) {
    if (!side) return;
    try {
      onSnapshot(await sendMatchCommand(command));
      setFailure(null);
    } catch (error) {
      console.error("Shape change failed:", error);
      setFailure(extractErrorMessage(error, String(error)));
    }
  }

  return {
    failure,
    changeFormation: (formation: string) => send({ ChangeFormation: { side, formation } }),
    changePlayStyle: (playStyle: string) =>
      send({ ChangePlayStyle: { side, play_style: playStyle } }),
  };
}
