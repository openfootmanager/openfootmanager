import { invoke } from "@tauri-apps/api/core";
import { expect, it, vi } from "vitest";

import { clearAllSaves } from "./sessionService";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

/** Given a partial clear, when Settings asks for its result, then every part reaches the caller. */
it("passes on the whole clear report", async () => {
  const report = {
    kept: { save_id: "one", name: "Treble" },
    failed_names: ["League"],
    unread_count: 2,
    index_update_failed: true,
  };
  vi.mocked(invoke).mockResolvedValueOnce(report);

  await expect(clearAllSaves()).resolves.toEqual(report);
  expect(invoke).toHaveBeenCalledWith("clear_all_saves");
});

/** Given an unreadable index, when the clear cannot start, then the caller gets the translation key. */
it("passes on a refused clear", async () => {
  vi.mocked(invoke).mockRejectedValueOnce("be.error.saveIndex.loadFailed");
  await expect(clearAllSaves()).rejects.toBe("be.error.saveIndex.loadFailed");
});
