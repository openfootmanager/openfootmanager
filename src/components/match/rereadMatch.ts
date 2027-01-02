import { getMatchSnapshot } from "../../services/liveMatchService";
import { extractErrorMessage } from "../../utils/errorText";
import type { MatchSnapshot } from "./types";

/**
 * Reads the match again after the engine refused something, because the match itself says what has
 * changed. When there is no live match any more (something else finished it) the screen has nothing
 * left to wait for, and `onMatchGone` leaves it. Any other failed read changes nothing.
 */
export async function rereadMatch(
  onSnapshotUpdate: (snapshot: MatchSnapshot) => void,
  onMatchGone: () => void,
): Promise<void> {
  try {
    onSnapshotUpdate(await getMatchSnapshot());
  } catch (error) {
    if (extractErrorMessage(error) === "be.error.noActiveLiveMatch") onMatchGone();
  }
}
