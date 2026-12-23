import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { EMPTY_SQUAD_LIST_QUERY } from "./SquadRosterView.state";
import { useSquadMatches } from "./useSquadMatches";

// A plain double, not `vi.fn()`: a spy records each rejected promise it returns.
const service = vi.hoisted(() => ({
  answer: (_search: string): Promise<{ items: { id: string }[] }> => Promise.resolve({ items: [] }),
}));
vi.mock("../../services/playersService", () => ({
  fetchPlayersPage: (query: { search: string }) => service.answer(query.search),
}));

const search = (text: string) => ({ ...EMPTY_SQUAD_LIST_QUERY, search: text });

beforeEach(() => {
  service.answer = () => Promise.resolve({ items: [] });
});

describe("useSquadMatches", () => {
  /**
   * Given a search that matched nobody
   * When the search changes and the new answer is still on its way
   * Then the old empty answer is not applied to the new search: nothing is claimed yet.
   */
  it("does not apply an older search's answer to a newer search", async () => {
    const { result, rerender } = renderHook(({ text }) => useSquadMatches(search(text), "r1"), {
      initialProps: { text: "zz" },
    });
    await waitFor(() => expect(result.current.ids).not.toBeNull());
    service.answer = () => new Promise(() => undefined);

    rerender({ text: "ann" });

    expect(result.current.ids).toBeNull();
  });

  /**
   * Given an answered search
   * When the next search fails
   * Then the roster is not narrowed by the older answer, and the failure is said.
   */
  it("drops the older answer when the next search fails", async () => {
    const { result, rerender } = renderHook(({ text }) => useSquadMatches(search(text), "r1"), {
      initialProps: { text: "zz" },
    });
    await waitFor(() => expect(result.current.ids).not.toBeNull());
    service.answer = () => Promise.reject("be.error.noActiveGameSession");

    rerender({ text: "ann" });

    await waitFor(() => expect(result.current.error).not.toBeNull());
    expect(result.current.ids).toBeNull();
  });

  /**
   * Given a search whose answer is slow and a newer search answered first
   * When the older answer arrives afterwards
   * Then the newer search's matches stay.
   */
  it("keeps the newer answer when an older search resolves after it", async () => {
    const answers = new Map<string, (page: { items: { id: string }[] }) => void>();
    service.answer = (text) => new Promise((resolve) => answers.set(text, resolve));
    const { result, rerender } = renderHook(({ text }) => useSquadMatches(search(text), "r1"), {
      initialProps: { text: "an" },
    });
    rerender({ text: "ann" });

    await act(async () => answers.get("ann")?.({ items: [{ id: "newer" }] }));
    await act(async () => answers.get("an")?.({ items: [{ id: "older" }] }));

    expect([...(result.current.ids ?? [])]).toEqual(["newer"]);
  });
});
