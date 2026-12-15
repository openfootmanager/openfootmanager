import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { ChannelSaveCopyOffer } from "../../store/generated/ChannelSaveCopyOffer";
import type { SaveCopyPlan } from "../../store/generated/SaveCopyPlan";
import type { SaveCopyReport } from "../../store/generated/SaveCopyReport";

const channelSaveCopyOffer = vi.fn();
const answerChannelSaveCopyOffer = vi.fn();
const logError = vi.fn();

vi.mock("../../services/channelSaveCopyService", () => ({
  channelSaveCopyOffer: () => channelSaveCopyOffer(),
  answerChannelSaveCopyOffer: (copy: boolean) => answerChannelSaveCopyOffer(copy),
}));
vi.mock("../../lib/logger", () => ({
  logError: (message: string) => logError(message),
}));
vi.mock("../../utils/backendI18n", () => ({
  resolveBackendError: (error: unknown) => `resolved:${String(error)}`,
  // These tests name careers in plain text, which the real resolver returns unchanged.
  saveDisplayName: (name: string) => name,
}));
vi.mock("react-i18next", () => ({
  initReactI18next: { type: "3rdParty", init: () => undefined },
  useTranslation: () => ({ t: (key: string) => key, i18n: { language: "en" } }),
}));

import { ChannelSaveCopyPrompt } from "./ChannelSaveCopyPrompt";

function save(name: string, overrides: Partial<SaveCopyPlan["copyable"][number]> = {}) {
  return {
    db_filename: `${name.toLowerCase().replace(/ /g, "-")}.db`,
    name,
    manager_name: "Ada Lovelace",
    team_name: "London FC",
    last_played_at: "2026-11-01T10:00:00Z",
    ...overrides,
  };
}

const OFFER: ChannelSaveCopyOffer = {
  from: "stable",
  plan: {
    copyable: [save("Treble Season"), save("Relegation Fight")],
    newer: [],
    played_since: [],
    unreadable: [],
  },
};

const NOTHING_DONE: SaveCopyReport = {
  copied: [],
  copied_as_new: [],
  already_present: [],
  newer: [],
  failed: [],
};

async function openOffer() {
  render(<ChannelSaveCopyPrompt />);
  return screen.findByRole("dialog", { name: "stableSaveCopy.title" });
}

describe("ChannelSaveCopyPrompt", () => {
  beforeEach(() => {
    channelSaveCopyOffer.mockReset().mockResolvedValue(OFFER);
    answerChannelSaveCopyOffer.mockReset().mockResolvedValue(NOTHING_DONE);
    logError.mockReset();
  });

  /**
   * Given the stable build, and a nightly with careers the stable build can open,
   * when the main menu opens,
   * then the offer names the nightly build as where the careers come from, not the stable one.
   */
  it("names the nightly build when the stable build makes the offer", async () => {
    channelSaveCopyOffer.mockResolvedValue({ ...OFFER, from: "nightly" });
    render(<ChannelSaveCopyPrompt />);

    const dialog = await screen.findByRole("dialog", { name: "nightlySaveCopy.title" });
    expect(dialog).toHaveTextContent("nightlySaveCopy.body");
    expect(dialog).toHaveTextContent("nightlySaveCopy.onceOnly");
    expect(dialog).not.toHaveTextContent("stableSaveCopy.body");
  });

  /**
   * Given a nightly with no saves and a stable build with two careers it can open,
   * when the main menu opens,
   * then a dialog offers to copy them, naming each career with its manager and club.
   */
  it("offers to copy the stable build's careers", async () => {
    const dialog = await openOffer();

    expect(dialog).toHaveTextContent("stableSaveCopy.body");
    const careers = within(dialog).getByRole("list", { name: "stableSaveCopy.copyableHeading" });
    const items = within(careers).getAllByRole("listitem");
    expect(items.map((item) => item.textContent)).toEqual([
      expect.stringContaining("Treble Season"),
      expect.stringContaining("Relegation Fight"),
    ]);
    expect(items[0]).toHaveTextContent("Ada Lovelace");
    expect(items[0]).toHaveTextContent("London FC");
  });

  /**
   * Given no offer to make (the stable build, an answered offer, or a nightly with saves),
   * when the main menu opens,
   * then no dialog appears.
   */
  it("shows nothing when there is no offer", async () => {
    channelSaveCopyOffer.mockResolvedValue(null);
    render(<ChannelSaveCopyPrompt />);

    await waitFor(() => expect(channelSaveCopyOffer).toHaveBeenCalled());
    await act(async () => {});
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  /**
   * Given a stable folder that also holds a career from a newer version and a file that is not
   * a save,
   * when the offer opens,
   * then those two are listed apart, as left where they are, the file with why it is left.
   */
  it("lists saves it will leave behind apart from the ones it will copy", async () => {
    channelSaveCopyOffer.mockResolvedValue({
      from: "stable",
      plan: {
        ...OFFER.plan,
        newer: [save("From The Future")],
        unreadable: [
          {
            save: save("broken", { manager_name: "", team_name: "" }),
            error: "be.error.saveCopy.unreadable",
          },
        ],
      },
    });

    const dialog = await openOffer();

    const copyable = within(dialog).getByRole("list", { name: "stableSaveCopy.copyableHeading" });
    expect(copyable).not.toHaveTextContent("From The Future");
    const newer = within(dialog).getByRole("list", { name: "stableSaveCopy.newerHeading" });
    expect(newer).toHaveTextContent("From The Future");
    const unreadable = within(dialog).getByRole("list", {
      name: "stableSaveCopy.unreadableHeading",
    });
    expect(unreadable).toHaveTextContent("broken");
    expect(unreadable).toHaveTextContent("resolved:be.error.saveCopy.unreadable");
  });

  /**
   * Given the offer on screen,
   * when the player copies,
   * then the backend is told yes, and the dialog then lists what was copied and what was not,
   * with the reason for each failure in words.
   */
  it("copies on request and reports each save's outcome", async () => {
    answerChannelSaveCopyOffer.mockResolvedValue({
      ...NOTHING_DONE,
      copied: [save("Treble Season")],
      failed: [{ save: save("Relegation Fight"), error: "be.error.saveCopy.sourceInUse" }],
    });
    const dialog = await openOffer();

    await act(async () => {
      fireEvent.click(within(dialog).getByRole("button", { name: "stableSaveCopy.copy" }));
    });

    expect(answerChannelSaveCopyOffer).toHaveBeenCalledWith(true);
    const done = await screen.findByRole("dialog", { name: "stableSaveCopy.doneTitle" });
    const copied = within(done).getByRole("list", { name: "stableSaveCopy.copiedHeading" });
    expect(copied).toHaveTextContent("Treble Season");
    const failed = within(done).getByRole("list", { name: "stableSaveCopy.failedHeading" });
    expect(failed).toHaveTextContent("Relegation Fight");
    expect(failed).toHaveTextContent("resolved:be.error.saveCopy.sourceInUse");

    fireEvent.click(within(done).getByRole("button", { name: "stableSaveCopy.done" }));
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  /**
   * Given a copy where one career was already in the nightly from an earlier copy and one was
   * made by a newer version,
   * when the copy finishes,
   * then the one already there is listed with the copied careers and the newer one as left
   * where it is.
   */
  it("lists careers already copied with the copied ones, and newer ones apart", async () => {
    answerChannelSaveCopyOffer.mockResolvedValue({
      ...NOTHING_DONE,
      copied: [save("Treble Season")],
      already_present: [save("Relegation Fight")],
      newer: [save("From The Future")],
    });
    const dialog = await openOffer();

    await act(async () => {
      fireEvent.click(within(dialog).getByRole("button", { name: "stableSaveCopy.copy" }));
    });

    const done = await screen.findByRole("dialog", { name: "stableSaveCopy.doneTitle" });
    const copied = within(done).getByRole("list", { name: "stableSaveCopy.copiedHeading" });
    expect(copied).toHaveTextContent("Treble Season");
    expect(copied).toHaveTextContent("Relegation Fight");
    expect(copied).not.toHaveTextContent("From The Future");
    const newer = within(done).getByRole("list", { name: "stableSaveCopy.newerHeading" });
    expect(newer).toHaveTextContent("From The Future");
  });

  /**
   * Given the main menu listening for copied careers (an open Load Game list),
   * when a copy brings careers over,
   * then it is told once, so it can list them.
   */
  it("announces careers that were copied", async () => {
    answerChannelSaveCopyOffer.mockResolvedValue({
      ...NOTHING_DONE,
      copied: [save("Treble Season")],
    });
    const onCopied = vi.fn();
    render(<ChannelSaveCopyPrompt onCopied={onCopied} />);
    const dialog = await screen.findByRole("dialog", { name: "stableSaveCopy.title" });

    await act(async () => {
      fireEvent.click(within(dialog).getByRole("button", { name: "stableSaveCopy.copy" }));
    });

    expect(onCopied).toHaveBeenCalledTimes(1);
  });

  /**
   * Given the main menu listening for copied careers,
   * when a copy brings nothing over,
   * then it is not told: there is nothing new to list.
   */
  it("announces nothing when no career came over", async () => {
    answerChannelSaveCopyOffer.mockResolvedValue({
      ...NOTHING_DONE,
      failed: [{ save: save("Treble Season"), error: "be.error.saveCopy.copyFailed" }],
    });
    const onCopied = vi.fn();
    render(<ChannelSaveCopyPrompt onCopied={onCopied} />);
    const dialog = await screen.findByRole("dialog", { name: "stableSaveCopy.title" });

    await act(async () => {
      fireEvent.click(within(dialog).getByRole("button", { name: "stableSaveCopy.copy" }));
    });

    await screen.findByRole("dialog", { name: "stableSaveCopy.doneTitle" });
    expect(onCopied).not.toHaveBeenCalled();
  });

  /**
   * Given the player pressed Copy,
   * while the copy runs,
   * then neither button can be pressed again and the dialog says it is busy.
   */
  it("cannot be answered twice while copying", async () => {
    let finish: (report: SaveCopyReport) => void = () => {};
    answerChannelSaveCopyOffer.mockReturnValue(
      new Promise<SaveCopyReport>((resolve) => {
        finish = resolve;
      }),
    );
    const dialog = await openOffer();

    fireEvent.click(within(dialog).getByRole("button", { name: "stableSaveCopy.copy" }));

    expect(dialog).toHaveAttribute("aria-busy", "true");
    expect(within(dialog).getByRole("button", { name: "stableSaveCopy.copying" })).toBeDisabled();
    expect(within(dialog).getByRole("button", { name: "stableSaveCopy.decline" })).toBeDisabled();
    fireEvent.click(within(dialog).getByRole("button", { name: "stableSaveCopy.copying" }));
    fireEvent.click(within(dialog).getByRole("button", { name: "stableSaveCopy.decline" }));
    await act(async () => finish(NOTHING_DONE));
    expect(answerChannelSaveCopyOffer).toHaveBeenCalledTimes(1);
  });

  /**
   * Given the offer on screen,
   * when the player declines,
   * then the dialog closes and the backend is told no, so it is not asked again.
   */
  it("closes and records a refusal", async () => {
    const dialog = await openOffer();

    await act(async () => {
      fireEvent.click(within(dialog).getByRole("button", { name: "stableSaveCopy.decline" }));
    });

    expect(screen.queryByRole("dialog")).toBeNull();
    expect(answerChannelSaveCopyOffer).toHaveBeenCalledWith(false);
  });

  /**
   * Given another nightly window importing the saves right now,
   * when the player declines and the backend answers that the copy is busy,
   * then the dialog stays open and says why in words, and both answers can still be given:
   * the refusal was not recorded, so it is not silently lost.
   */
  it("keeps the offer open and explains when a decline cannot be recorded", async () => {
    answerChannelSaveCopyOffer.mockRejectedValue("be.error.saveCopy.busy");
    const dialog = await openOffer();

    await act(async () => {
      fireEvent.click(within(dialog).getByRole("button", { name: "stableSaveCopy.decline" }));
    });

    const stillOpen = screen.getByRole("dialog", { name: "stableSaveCopy.title" });
    expect(within(stillOpen).getByRole("alert")).toHaveTextContent(
      "resolved:be.error.saveCopy.busy",
    );
    expect(within(stillOpen).getByRole("button", { name: "stableSaveCopy.decline" })).toBeEnabled();
    expect(within(stillOpen).getByRole("button", { name: "stableSaveCopy.copy" })).toBeEnabled();
  });

  /**
   * Given the player declined,
   * while the backend records the answer,
   * then neither button can be pressed again.
   */
  it("cannot be answered twice while a decline is recorded", async () => {
    answerChannelSaveCopyOffer.mockReturnValue(new Promise<SaveCopyReport>(() => {}));
    const dialog = await openOffer();

    fireEvent.click(within(dialog).getByRole("button", { name: "stableSaveCopy.decline" }));

    expect(within(dialog).getByRole("button", { name: "stableSaveCopy.decline" })).toBeDisabled();
    expect(within(dialog).getByRole("button", { name: "stableSaveCopy.copy" })).toBeDisabled();
    expect(answerChannelSaveCopyOffer).toHaveBeenCalledTimes(1);
  });

  /**
   * Given the copy command itself fails,
   * when the player copies,
   * then the dialog says so in words and can be closed.
   */
  it("explains a copy that could not run", async () => {
    answerChannelSaveCopyOffer.mockRejectedValue("be.error.saveManagerUnavailable");
    const dialog = await openOffer();

    await act(async () => {
      fireEvent.click(within(dialog).getByRole("button", { name: "stableSaveCopy.copy" }));
    });

    const failed = await screen.findByRole("dialog", { name: "stableSaveCopy.failedTitle" });
    expect(failed).toHaveTextContent("resolved:be.error.saveManagerUnavailable");
    fireEvent.click(within(failed).getByRole("button", { name: "stableSaveCopy.done" }));
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  /**
   * Given the offer on screen, whose refusal is permanent,
   * when the player presses Escape,
   * then nothing is answered and the offer stays: only a button can decline it.
   */
  it("does not treat Escape as an answer to the offer", async () => {
    const dialog = await openOffer();
    await waitFor(() => expect(within(dialog).getByRole("heading", { level: 2 })).toHaveFocus());

    fireEvent.keyDown(window, { key: "Escape" });

    expect(screen.getByRole("dialog", { name: "stableSaveCopy.title" })).toBeVisible();
    expect(answerChannelSaveCopyOffer).not.toHaveBeenCalled();
  });

  /**
   * Given the copy has finished and the dialog shows what happened,
   * when the player presses Escape,
   * then it closes, as any dialog with nothing left to decide does.
   */
  it("closes the finished copy on Escape", async () => {
    answerChannelSaveCopyOffer.mockResolvedValue({
      ...NOTHING_DONE,
      copied: [save("Treble Season")],
    });
    const dialog = await openOffer();
    await act(async () => {
      fireEvent.click(within(dialog).getByRole("button", { name: "stableSaveCopy.copy" }));
    });
    const done = await screen.findByRole("dialog", { name: "stableSaveCopy.doneTitle" });
    await waitFor(() => expect(within(done).getByRole("heading", { level: 2 })).toHaveFocus());

    fireEvent.keyDown(window, { key: "Escape" });

    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  });

  /**
   * Given the player pressed Copy,
   * while the copy runs,
   * then a status line says it is copying, so a screen reader hears more than the question again.
   */
  it("says that it is copying", async () => {
    answerChannelSaveCopyOffer.mockReturnValue(new Promise<SaveCopyReport>(() => {}));
    const dialog = await openOffer();

    fireEvent.click(within(dialog).getByRole("button", { name: "stableSaveCopy.copy" }));

    expect(within(dialog).getByRole("status")).toHaveTextContent("stableSaveCopy.copying");
  });

  /**
   * Given a copy that could not run,
   * when the failure step opens,
   * then focus is on its heading and the reason is the dialog's description, read with it.
   */
  it("reads out why the copy could not run", async () => {
    answerChannelSaveCopyOffer.mockRejectedValue("be.error.saveManagerUnavailable");
    const dialog = await openOffer();
    await act(async () => {
      fireEvent.click(within(dialog).getByRole("button", { name: "stableSaveCopy.copy" }));
    });

    const failed = await screen.findByRole("dialog", { name: "stableSaveCopy.failedTitle" });

    await waitFor(() => expect(within(failed).getByRole("heading", { level: 2 })).toHaveFocus());
    expect(failed).toHaveAccessibleDescription("resolved:be.error.saveManagerUnavailable");
  });

  /**
   * Given a list of careers longer than the dialog,
   * when a keyboard player reaches it,
   * then the scrolling area can take focus, so it can be scrolled without a mouse.
   */
  it("lets the keyboard reach the scrolling list", async () => {
    const dialog = await openOffer();

    const region = within(dialog).getByRole("region", { name: "stableSaveCopy.title" });
    expect(region).toHaveAttribute("tabindex", "0");
    expect(region).toContainElement(
      within(dialog).getByRole("list", { name: "stableSaveCopy.copyableHeading" }),
    );
  });

  /**
   * Given a backend that cannot say whether there is an offer,
   * when the main menu opens,
   * then nothing appears and the failure goes to the log.
   */
  it("stays out of the way when the backend cannot answer", async () => {
    channelSaveCopyOffer.mockRejectedValue(new Error("no backend"));
    render(<ChannelSaveCopyPrompt />);

    await waitFor(() => expect(logError).toHaveBeenCalled());
    expect(screen.queryByRole("dialog")).toBeNull();
  });
});
