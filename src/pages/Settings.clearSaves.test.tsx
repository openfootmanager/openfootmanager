import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import i18n, { i18nReady } from "../i18n";
import { useGameStore } from "../store/gameStore";
import type { ClearSavesReport } from "../store/generated/ClearSavesReport";
import { ClearSavesSetting } from "./Settings.clearSaves";

const invoke = vi.hoisted(() => vi.fn<(command: string) => Promise<ClearSavesReport>>());
vi.mock("@tauri-apps/api/core", () => ({ invoke, isTauri: () => false }));

const cleared: ClearSavesReport = {
  kept: null,
  failed_names: [],
  unread_count: 0,
  index_update_failed: false,
};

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
    invoke.mockResolvedValue({
      ...cleared,
      kept: { save_id: "save-1", name: "be.save.defaultName?manager=Jane%20Doe" },
    });
    render(<ClearSavesSetting />);
    expect(screen.getByRole("button", { name: "Clear" })).toHaveAccessibleDescription(
      "Permanently delete all saved games except the open career, with their copies from before an update",
    );

    confirmClear();

    const message = "Jane Doe's Career is open, so it stays. Leave the career first.";
    expect(await screen.findByText(message)).toBeVisible();
    expect(screen.getByRole("status")).toHaveTextContent(message);
    expect(screen.queryByText("Saves cleared!")).toBeNull();
  });

  /** Given no open career, when all saves are cleared, then the original success message is announced. */
  it("announces plain success from the main menu", async () => {
    invoke.mockResolvedValue(cleared);
    render(<ClearSavesSetting />);
    expect(screen.getByRole("button", { name: "Clear" })).toHaveAccessibleDescription(
      "Permanently delete all saved games, with their copies from before an update",
    );

    confirmClear();

    expect(await screen.findByText("Saves cleared!")).toBeVisible();
    expect(screen.getByRole("status")).toHaveTextContent(/^Saves cleared!$/);
    expect(screen.queryByRole("alert")).toBeNull();
  });

  /** Given a partial clear, when Settings shows what stayed, then it uses the names from Load Game. */
  it("names every failed save without claiming success", async () => {
    invoke.mockResolvedValue({
      ...cleared,
      failed_names: ["be.save.defaultName?manager=Jane%20Doe", "Cup run"],
    });
    render(<ClearSavesSetting />);

    confirmClear();

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Couldn't delete Jane Doe's Career, Cup run.",
    );
    expect(screen.queryByText("Saves cleared!")).toBeNull();
  });

  /** Given unread files, when clearing finishes, then the count uses the player's language and number form. */
  it.each([
    [
      "en",
      1,
      "1 save file couldn't be read and is still in the saves folder. Open Load Game to try again.",
    ],
    [
      "en",
      2,
      "2 save files couldn't be read and are still in the saves folder. Open Load Game to try again.",
    ],
    ["cs", 3, "Ve složce uložených her zůstaly 3 soubory, které se teď nepodařilo přečíst."],
    ["cs", 5, "Ve složce uložených her zůstalo 5 souborů, které se teď nepodařilo přečíst."],
    ["ru", 21, "В папке сохранений остался 21 файл, который сейчас не удалось прочитать."],
    ["ru", 22, "В папке сохранений осталось 22 файла, которые сейчас не удалось прочитать."],
    ["ru", 11, "В папке сохранений осталось 11 файлов, которые сейчас не удалось прочитать."],
    [
      "id",
      1,
      "1 file simpanan belum bisa dibaca dan masih ada di folder penyimpanan. Buka Muat Permainan untuk mencoba lagi.",
    ],
  ] as const)("reports unread files in %s for %i", async (language, count, message) => {
    await i18n.changeLanguage(language);
    invoke.mockResolvedValue({ ...cleared, unread_count: count });
    render(<ClearSavesSetting />);
    fireEvent.click(screen.getByRole("button", { name: i18n.t("settings.clear") }));
    fireEvent.click(screen.getByRole("button", { name: i18n.t("common.confirm") }));

    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent(message);
    expect(alert).toHaveTextContent(i18n.t("menu.loadGame"));
    expect(screen.getByRole("status")).toBeEmptyDOMElement();
  });

  /** Given a deleted file, when only its index update failed, then the player knows how to remove stale listings. */
  it("reports a late index failure without saying the file stayed", async () => {
    invoke.mockResolvedValue({ ...cleared, index_update_failed: true });
    render(<ClearSavesSetting />);

    confirmClear();

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "The saves were deleted. Load Game may still list them until you clear again.",
    );
    expect(screen.getByRole("status")).toBeEmptyDOMElement();
  });

  /** Given an open career and several problems, when clearing finishes, then no message hides another. */
  it("explains the open career alongside all the warnings", async () => {
    useGameStore.getState().setGameActive(true, "Alex Manager");
    invoke.mockResolvedValue({
      kept: { save_id: "open", name: "League" },
      failed_names: ["Treble"],
      unread_count: 1,
      index_update_failed: true,
    });
    render(<ClearSavesSetting />);

    confirmClear();

    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("Couldn't delete Treble.");
    expect(alert).toHaveTextContent(
      "1 save file couldn't be read and is still in the saves folder.",
    );
    expect(alert).toHaveTextContent(
      "Deleted saves may still appear in Load Game until you clear again.",
    );
    expect(alert).not.toHaveTextContent("The saves were deleted.");
    expect(alert).toHaveTextContent("League is open, so it stays.");
    expect(screen.getByRole("status")).toBeEmptyDOMElement();
    expect(screen.queryByText("Saves cleared!")).toBeNull();
  });

  /** Given a clear in progress, when Clear is pressed again, then it cannot start another clear. */
  it("ignores a second clear until the first finishes", async () => {
    let finish!: (report: ClearSavesReport) => void;
    invoke.mockReturnValue(
      new Promise((resolve) => {
        finish = resolve;
      }),
    );
    render(<ClearSavesSetting />);
    confirmClear();

    const clear = screen.getByRole("button", { name: "Clear" });
    expect(clear).toHaveFocus();
    fireEvent.click(clear);
    expect(screen.queryByRole("button", { name: "Confirm" })).toBeNull();
    expect(invoke).toHaveBeenCalledTimes(1);
    await act(async () => finish(cleared));
    expect(screen.getByRole("status")).toHaveTextContent("Saves cleared!");
  });

  /** Given a blocked save, when a later clear succeeds, then the old warning is gone. */
  it("replaces the first report on a second clear", async () => {
    invoke
      .mockResolvedValueOnce({ ...cleared, failed_names: ["Cup"] })
      .mockResolvedValueOnce(cleared);
    render(<ClearSavesSetting />);
    confirmClear();
    expect(await screen.findByRole("alert")).toHaveTextContent("Cup");

    fireEvent.click(screen.getByRole("button", { name: "Clear" }));
    fireEvent.click(screen.getByRole("button", { name: "Confirm" }));

    expect(await screen.findByText("Saves cleared!")).toBeVisible();
    expect(screen.queryByRole("alert")).toBeNull();
  });

  /** Given a file or index failure, when clearing ends, then Settings announces the cause and allows retry. */
  it.each([
    [
      "busy folder",
      "be.error.saveCopy.busy",
      "Another window is using these saves. Try again shortly.",
    ],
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
