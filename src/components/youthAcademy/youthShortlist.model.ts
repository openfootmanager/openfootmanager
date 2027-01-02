import type { MessageData, PlayerData } from "../../store/gameStore";

/** A youngster the manager has put on the shortlist, to sign or discard later. */
export interface ShortlistedYouth {
  player: PlayerData;
  /** His age today, as the backend sends it beside his record. */
  age: number | undefined;
  /** The shortlist message that holds him, and the choice in it that is his. */
  messageId: string;
  actionId: string;
  scout: string;
  /** The day of the scout's report. */
  date: string;
}

/**
 * The start of the id of the message the backend opens for each youngster put on the shortlist
 * (`scouting.rs`). A scout's own report has another, and its youngsters stay in the inbox.
 */
const SHORTLIST_MESSAGE = "youth-shortlist-";

/** Every youngster on the shortlist who is neither signed nor discarded, the latest report first. */
export function shortlistedYouths(messages: readonly MessageData[]): ShortlistedYouth[] {
  return messages
    .filter(({ id }) => id.startsWith(SHORTLIST_MESSAGE))
    .flatMap((message) =>
      (message.context?.youth_prospects ?? []).flatMap((player) => {
        const action = message.actions.find(({ id }) => id === `prospect:${player.id}`);
        if (!action || action.resolved) return [];
        const { id: messageId, sender: scout, date } = message;
        const age = message.context?.youth_prospect_ages?.[player.id];
        return [{ player, age, messageId, actionId: action.id, scout, date }];
      }),
    )
    .sort((a, b) => b.date.localeCompare(a.date));
}
