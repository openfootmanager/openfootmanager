import { useClubAnswer } from "../../hooks/useClubAnswer";
import { getUnreadMail } from "../../services/inboxService";
import type { GameStateData } from "../../store/gameStore";
import type { UnreadMail } from "../../store/generated/UnreadMail";

/**
 * How much of the inbox is unread, as the backend counts it; null until it has answered. Asked
 * again when the game's revision moves, and when a message is read or deleted, which patches the
 * messages on screen and leaves that revision where it was.
 */
export function useUnreadMail(gameState: GameStateData | null): UnreadMail | null {
  // Only tells one inbox from another: which of these messages count is the backend's to say.
  const marks = (gameState?.messages ?? []).filter((message) => !message.read).length;
  return useClubAnswer(
    gameState,
    getUnreadMail,
    "the unread mail",
    `${gameState?.revision ?? 0}|${marks}`,
  ).value;
}
