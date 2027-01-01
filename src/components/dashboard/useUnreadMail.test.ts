import { act, renderHook } from "@testing-library/react";
import { invoke } from "@tauri-apps/api/core";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { GameStateData, MessageData } from "../../store/gameStore";
import { createGameState } from "../../test-utils/staffFixtures";
import { useUnreadMail } from "./useUnreadMail";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
const mockedInvoke = vi.mocked(invoke);

function message(id: string, read: boolean): MessageData {
  return {
    id,
    subject: "Subject",
    body: "Body",
    sender: "Sender",
    sender_role: "Role",
    date: "2026-08-10",
    read,
    category: "System",
    priority: "Normal",
    actions: [],
    context: { team_id: null, player_id: null, fixture_id: null, match_result: null },
  };
}

/** The game at `revision` with these messages: a new object each time, as the store holds. */
function gameWith(revision: number, messages: MessageData[]): GameStateData {
  return { ...createGameState([]), career_token: 17, revision, messages };
}

async function drawn(game: GameStateData) {
  const hook = renderHook(({ state }) => useUnreadMail(state), { initialProps: { state: game } });
  await act(async () => {});
  return hook;
}

describe("useUnreadMail", () => {
  beforeEach(() => {
    mockedInvoke.mockReset().mockResolvedValue({ unread: 1, urgent: 0 });
  });

  /**
   * Given a count on screen
   * When a message is read, which leaves the game's revision where it was
   * Then the backend counts again and the new count is shown
   */
  it("counts again when a message is read", async () => {
    const { result, rerender } = await drawn(gameWith(4, [message("m1", false)]));
    expect(result.current).toEqual({ unread: 1, urgent: 0 });
    mockedInvoke.mockResolvedValue({ unread: 0, urgent: 0 });

    await act(async () => rerender({ state: gameWith(4, [message("m1", true)]) }));

    expect(result.current).toEqual({ unread: 0, urgent: 0 });
  });

  /**
   * Given a count on screen
   * When the game moves to its next revision with the same unread mail, as on a quiet day
   * Then the backend counts again: a message may have come into the inbox with the day
   */
  it("counts again when the game's revision moves", async () => {
    const { rerender } = await drawn(gameWith(4, [message("m1", false)]));

    await act(async () => rerender({ state: gameWith(5, [message("m1", false)]) }));

    expect(mockedInvoke).toHaveBeenCalledTimes(2);
  });

  /**
   * Given a count on screen
   * When the screen is drawn again with the same game in a new object
   * Then nothing is asked
   */
  it("asks nothing more on a redraw", async () => {
    const { rerender } = await drawn(gameWith(4, [message("m1", false)]));

    await act(async () => rerender({ state: gameWith(4, [message("m1", false)]) }));

    expect(mockedInvoke).toHaveBeenCalledTimes(1);
  });
});
