import { MessageCircle } from "lucide-react";
import { describe, expect, it } from "vitest";

import type { MessageData } from "../../store/gameStore";
import type { MessageAction } from "../../store/gameStore";
import {
  getCategoryColor,
  getCategoryIcon,
  getActionButtonClassName,
  getFilteredMessages,
  getNavigationTarget,
  isPlayerEventMessage,
  openJobOfferClubId,
  sortInboxMessages,
  toggleVisibleSelection,
  UNREAD_FILTER,
} from "./inboxHelpers";

function createMessage(overrides: Partial<MessageData> = {}): MessageData {
  return {
    id: "m1",
    subject: "Subject",
    body: "Body",
    sender: "Sender",
    sender_role: "Role",
    date: "2025-01-01",
    read: false,
    category: "System",
    priority: "Normal",
    actions: [],
    context: {
      team_id: null,
      player_id: null,
      fixture_id: null,
      match_result: null,
    },
    ...overrides,
  };
}

describe("inboxHelpers", () => {
  /** Given reports and crises share a category, when shown, then its glyph has no mood. */
  it("uses a neutral speech bubble for morale", () => {
    expect(getCategoryIcon("PlayerMorale")).toMatchObject({ type: MessageCircle });
    expect(getCategoryColor("PlayerMorale")).toBe("text-fg-muted");
  });

  it("filters unread and category-specific message sets", () => {
    const messages = [
      createMessage({ id: "m1", read: false, category: "System" }),
      createMessage({ id: "m2", read: true, category: "Finance" }),
      createMessage({ id: "m3", read: false, category: "Finance" }),
    ];

    expect(getFilteredMessages(messages, UNREAD_FILTER).map((message) => message.id)).toEqual([
      "m1",
      "m3",
    ]);
    expect(getFilteredMessages(messages, "Finance").map((message) => message.id)).toEqual([
      "m2",
      "m3",
    ]);
  });

  it("sorts inbox messages by newest or oldest date", () => {
    const messages = [
      createMessage({ id: "m1", date: "2025-01-03" }),
      createMessage({ id: "m2", date: "2025-01-01" }),
      createMessage({ id: "m3", date: "2025-01-02" }),
    ];

    expect(sortInboxMessages(messages, "newest").map((message) => message.id)).toEqual([
      "m1",
      "m3",
      "m2",
    ]);
    expect(sortInboxMessages(messages, "oldest").map((message) => message.id)).toEqual([
      "m2",
      "m3",
      "m1",
    ]);
  });

  it("maps team, tab, and simple routes into dashboard navigation targets", () => {
    expect(getNavigationTarget("/team/team-99")).toEqual({
      tab: "__selectTeam",
      context: { messageId: "team-99" },
      shouldResolveAction: false,
    });

    expect(getNavigationTarget("/player/player-99")).toEqual({
      tab: "__selectPlayer",
      context: { messageId: "player-99" },
      shouldResolveAction: false,
    });

    expect(getNavigationTarget("/dashboard?tab=Squad")).toEqual({
      tab: "Squad",
      shouldResolveAction: true,
    });

    expect(getNavigationTarget("/transfers")).toEqual({
      tab: "Transfers",
      shouldResolveAction: true,
    });
  });

  it("recognizes player-event message prefixes", () => {
    expect(isPlayerEventMessage("morale_talk_p1")).toBe(true);
    expect(isPlayerEventMessage("contract_concern_p2")).toBe(true);
    expect(isPlayerEventMessage("plain_message")).toBe(false);
  });
});

describe("toggleVisibleSelection", () => {
  /**
   * Given some visible messages are selected and others are not
   * When the visible set is toggled
   * Then every visible message becomes selected.
   */
  it("selects every visible message", () => {
    expect(toggleVisibleSelection(["a"], ["a", "b", "c"])).toEqual(["a", "b", "c"]);
  });

  /**
   * Given every visible message is already selected
   * When the visible set is toggled
   * Then nothing is selected.
   */
  it("clears the selection when every visible message is selected", () => {
    expect(toggleVisibleSelection(["a", "b"], ["a", "b"])).toEqual([]);
  });

  /**
   * Given nothing is visible
   * When the visible set is toggled
   * Then nothing is selected.
   */
  it("selects nothing when no message is visible", () => {
    expect(toggleVisibleSelection(["x"], [])).toEqual([]);
  });
});

describe("getActionButtonClassName", () => {
  /**
   * Given an open action of each look (primary, and the quiet Acknowledge / Dismiss)
   * When its button is disabled while a response is in flight
   * Then it looks disabled, like the option buttons.
   */
  it.each(["Acknowledge", "Dismiss", { NavigateTo: { route: "squad" } }])(
    "dims a disabled open action (%j)",
    (actionType) => {
      const action = { id: "a", label: "A", action_type: actionType, resolved: false };

      expect(getActionButtonClassName(action as unknown as MessageAction)).toContain(
        "disabled:opacity-50",
      );
    },
  );
});

describe("openJobOfferClubId", () => {
  const context = { team_id: "team-2", player_id: null, fixture_id: null, match_result: null };
  const respond = (resolved: boolean): MessageAction => ({
    id: "respond",
    label: "Respond",
    action_type: "Acknowledge",
    resolved,
  });

  /**
   * Given a job offer still to be answered, the same one answered, one with no choice left on it,
   *       and an open message of another kind about the same club
   * When the club offering a job is asked for
   * Then only the first names it
   */
  it("names the club of an offer still to be answered, and of nothing else", () => {
    const offer = createMessage({ id: "job_offer_team-2_2025-01-01", context });

    expect(openJobOfferClubId({ ...offer, actions: [respond(false)] })).toBe("team-2");
    expect(openJobOfferClubId({ ...offer, actions: [respond(true)] })).toBeNull();
    expect(openJobOfferClubId({ ...offer, actions: [] })).toBeNull();
    expect(openJobOfferClubId({ ...offer, id: "m1", actions: [respond(false)] })).toBeNull();
  });
});
