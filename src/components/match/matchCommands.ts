import { resolveTranslatedErrorMessage } from "../../utils/errorMessage";
import type { PlayerMove, PlayerMoveAnswer } from "./formationPitchMoves";
import type { MatchSnapshot } from "./types";
import type { PitchSpot } from "../../store/generated/PitchSpot";
import {
  currentCareerToken,
  invokeForCareer,
  type ScreenWriteCommand,
} from "../../services/careerInvoke";

// Tauri does not order independent invokes, so two quick changes could be answered newest first and
// the older snapshot would overwrite the newer. Every in-play command goes through one chain, so
// the engine receives them, and the screen hears their snapshots, in the order they were given.
let chain: Promise<unknown> = Promise.resolve();

/**
 * Starts a fresh chain for a new live session. One command whose invoke never answers would
 * otherwise hold up every later command, in this match and the next, until the app reloads.
 */
export function resetMatchCommands(): void {
  chain = Promise.resolve();
}

/**
 * Over once every command asked so far has been answered, a refused one included. A screen about
 * to hand the match on (kick-off) waits for it, so that nothing it sent reaches the match after.
 */
export function matchCommandsAnswered(): Promise<void> {
  return chain.then(() => undefined);
}

/**
 * Sends one command to the live match once every earlier one has been answered. A refused command
 * rejects only its own caller; the commands behind it still go out.
 */
export function sendMatchCommand(command: Record<string, unknown>): Promise<MatchSnapshot> {
  return sendInOrder("apply_match_command", { command });
}

/**
 * Stands one of the user's starters at a spot for this match, or puts him back (`null`), in the same
 * order as the commands: a placement and a swap made one after the other must be answered so.
 */
export function sendPlayerPlacement(
  playerId: string,
  spot: PitchSpot | null,
): Promise<MatchSnapshot> {
  return sendInOrder("place_live_match_player", { playerId, spot });
}

/**
 * Sends what a player's token was moved as on a match pitch (`FormationPitch`'s `onPlayerMove`): a
 * swap of two starters, or standing one at a spot. Both are for this match only.
 */
export function sendPlayerMove(
  side: "Home" | "Away",
  playerId: string,
  move: PlayerMove,
): Promise<MatchSnapshot> {
  if (move.kind === "swap") {
    return sendMatchCommand({
      SwapStarters: { side, player_a_id: playerId, player_b_id: move.withPlayerId },
    });
  }
  return sendPlayerPlacement(playerId, move.spot);
}

/**
 * Sends a move made on a match pitch for `side` and hands the match's answer to the screen
 * (`onSnapshot`). What every screen with a movable pitch gives it as `onPlayerMove`: a refusal is
 * answered with its reason in the player's language, for the pitch to show.
 */
export async function sendPitchMove(
  side: "Home" | "Away",
  playerId: string,
  move: PlayerMove,
  onSnapshot: (snapshot: MatchSnapshot) => void,
): Promise<PlayerMoveAnswer> {
  try {
    onSnapshot(await sendPlayerMove(side, playerId, move));
    return undefined;
  } catch (error) {
    console.error("Player move failed:", error);
    return { refused: resolveTranslatedErrorMessage(error) };
  }
}

function sendInOrder(
  command: ScreenWriteCommand,
  args: Record<string, unknown>,
): Promise<MatchSnapshot> {
  // The token of the career the command was asked in, not the one showing when its turn comes:
  // a command queued behind a slow one must not land in a career installed meanwhile.
  const careerToken = currentCareerToken();
  const send = () => invokeForCareer<MatchSnapshot>(command, args, careerToken);
  const result = chain.then(send, send);
  chain = result.catch(() => undefined);
  return result;
}
