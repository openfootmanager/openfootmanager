import { fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import i18n, { i18nReady } from "../i18n";
import { useGameStore } from "../store/gameStore";
import type { KeptCareer } from "../store/generated/KeptCareer";
import { ClearSavesSetting } from "./Settings.clearSaves";

const invoke = vi.hoisted(() => vi.fn<(command: string) => Promise<KeptCareer | null>>());
vi.mock("@tauri-apps/api/core", () => ({ invoke, isTauri: () => false }));

beforeEach(async () => {
  invoke.mockReset();
  await i18nReady;
  await i18n.changeLanguage("en");
});

afterEach(() => {
  useGameStore.getState().clearGame();
});

function confirmClear() {
  fireEvent.click(screen.getByRole("button", { name: "Clear" }));
  expect(invoke).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Confirm" }));
  expect(invoke).toHaveBeenCalledWith("clear_all_saves");
  expect(invoke).toHaveBeenCalledTimes(1);
}

describe("Clear All Saves", () => {
  /** Given an open career, when clearing keeps it, then Settings explains why using its translated name. */
  it("announces which career stayed open and why", async () => {
    useGameStore.getState().setGameActive(true, "Alex Manager");
    invoke.mockResolvedValue({ save_id: "save-1", name: "be.save.defaultName?manager=Jane%20Doe" });
    render(<ClearSavesSetting />);
    expect(screen.getByRole("button", { name: "Clear" })).toHaveAccessibleDescription(
      "Permanently delete all saved games except the open career, with what was kept of them from before an update",
    );

    confirmClear();

    const message = "Jane Doe's Career is open, so it stays. Leave the career first.";
    expect(await screen.findByText(message)).toBeVisible();
    expect(screen.getByRole("status")).toHaveTextContent(message);
    expect(screen.queryByText("Saves cleared!")).toBeNull();
  });

  /** Given no open career, when all saves are cleared, then the original success message is announced. */
  it("announces plain success from the main menu", async () => {
    invoke.mockResolvedValue(null);
    render(<ClearSavesSetting />);
    expect(screen.getByRole("button", { name: "Clear" })).toHaveAccessibleDescription(
      "Permanently delete all saved games, with what was kept of them from before an update",
    );

    confirmClear();

    expect(await screen.findByText("Saves cleared!")).toBeVisible();
    expect(screen.getByRole("status")).toHaveTextContent(/^Saves cleared!$/);
    expect(screen.queryByRole("alert")).toBeNull();
  });

  /** Given a file or index failure, when clearing ends, then Settings announces the cause and allows retry. */
  it.each([
    ["file deletion", "be.error.saveDeleteFailed", "Failed to delete the save file."],
    ["index update", "be.error.saveIndex.writeFailed", "Failed to update the save index."],
  ])("announces a %s error without claiming success", async (_, key, message) => {
    invoke.mockRejectedValue(key);
    render(<ClearSavesSetting />);

    confirmClear();

    expect(await screen.findByRole("alert")).toHaveTextContent(message);
    expect(screen.getByRole("status")).toBeEmptyDOMElement();
    expect(screen.queryByText("Saves cleared!")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Clear" }));
    expect(screen.getByRole("button", { name: "Confirm" })).toBeVisible();
    expect(screen.queryByRole("alert")).toBeNull();
    expect(invoke).toHaveBeenCalledTimes(1);
  });

  /** Given focus on Clear, when the player cancels confirmation, then focus stays in the row and nothing is deleted. */
  it("keeps focus on the safe choice through cancellation", () => {
    render(<ClearSavesSetting />);
    const clear = screen.getByRole("button", { name: "Clear" });
    clear.focus();
    fireEvent.click(clear);
    const cancel = screen.getByRole("button", { name: "Cancel" });
    expect(cancel).toHaveFocus();
    fireEvent.click(cancel);
    expect(screen.getByRole("button", { name: "Clear" })).toHaveFocus();
    expect(invoke).not.toHaveBeenCalled();
  });
});
