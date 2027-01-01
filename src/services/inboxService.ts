import { invoke } from "@tauri-apps/api/core";

import type { GameStateData, MessageData } from "../store/gameStore";
import type { UnreadMail } from "../store/generated/UnreadMail";
import { invokeForCareer } from "./careerInvoke";

export async function fetchMessages(): Promise<MessageData[]> {
  return invoke<MessageData[]>("get_messages_page", { query: {} });
}

/** How many messages in the inbox are unread, and how many of those are urgent. */
export async function getUnreadMail(): Promise<UnreadMail> {
  return invoke<UnreadMail>("get_unread_mail");
}

/** Where the previous page of archived mail ended; pass it back to read the next one. */
export interface ArchiveCursor {
  date: string;
  id: string;
}

export interface ArchivedMessagesPage {
  items: MessageData[];
  next_before: ArchiveCursor | null;
}

/**
 * Read mail older than half a year, newest first, one page at a time. The inbox itself holds only
 * recent mail; the rest is kept in the save and fetched here on demand.
 */
export async function fetchArchivedMessages(
  before: ArchiveCursor | null,
  limit = 50,
): Promise<ArchivedMessagesPage> {
  return invoke<ArchivedMessagesPage>("get_archived_messages", { before, limit });
}

export interface ResolveMessageActionResult {
  game: GameStateData;
  effect: string | null;
  effect_i18n_key?: string | null;
  effect_i18n_params?: Record<string, string | number> | null;
}

// Inbox-only mutations return just the updated message list (not the whole
// game), so the UI patches its message slice instead of round-tripping the
// entire world on every read/delete.
export async function markMessageRead(messageId: string): Promise<MessageData[]> {
  return invokeForCareer<MessageData[]>("mark_message_read", {
    messageId,
  });
}

export async function resolveMessageAction(
  messageId: string,
  actionId: string,
  optionId?: string | null,
): Promise<ResolveMessageActionResult> {
  return invokeForCareer<ResolveMessageActionResult>("resolve_message_action", {
    messageId,
    actionId,
    optionId: optionId ?? null,
  });
}

export async function markAllMessagesRead(): Promise<MessageData[]> {
  return invokeForCareer<MessageData[]>("mark_all_messages_read");
}

export async function clearOldMessages(): Promise<MessageData[]> {
  return invokeForCareer<MessageData[]>("clear_old_messages");
}

export async function deleteMessage(messageId: string): Promise<MessageData[]> {
  return invokeForCareer<MessageData[]>("delete_message", {
    messageId,
  });
}

export async function deleteMessages(messageIds: string[]): Promise<MessageData[]> {
  return invokeForCareer<MessageData[]>("delete_messages", {
    messageIds,
  });
}
