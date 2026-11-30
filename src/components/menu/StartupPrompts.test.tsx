import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

const crashNotice = vi.fn();
const dismissCrashNotice = vi.fn();
const stableSaveCopyOffer = vi.fn();
const answerStableSaveCopyOffer = vi.fn();

vi.mock("../../services/reportService", () => ({
  crashNotice: () => crashNotice(),
  dismissCrashNotice: () => dismissCrashNotice(),
}));
vi.mock("../../services/stableSaveCopyService", () => ({
  stableSaveCopyOffer: () => stableSaveCopyOffer(),
  answerStableSaveCopyOffer: (copy: boolean) => answerStableSaveCopyOffer(copy),
}));
vi.mock("../../lib/logger", () => ({ logError: vi.fn() }));
vi.mock("react-i18next", () => ({
  initReactI18next: { type: "3rdParty", init: () => undefined },
  useTranslation: () => ({ t: (key: string) => key, i18n: { language: "en" } }),
}));

import { StartupPrompts } from "./StartupPrompts";

const CRASH = { occurred_at: "2026-10-02T21:14:00+00:00", app_version: "0.3.0" };
const OFFER = {
  copyable: [
    {
      db_filename: "career.db",
      name: "Treble Season",
      manager_name: "Ada Lovelace",
      team_name: "London FC",
      last_played_at: "2026-11-01T10:00:00Z",
    },
  ],
  newer: [],
  unreadable: [],
};

describe("StartupPrompts", () => {
  beforeEach(() => {
    crashNotice.mockReset().mockResolvedValue(null);
    dismissCrashNotice.mockReset().mockResolvedValue(undefined);
    stableSaveCopyOffer.mockReset().mockResolvedValue(OFFER);
    answerStableSaveCopyOffer.mockReset();
  });

  /**
   * Given a clean last session and stable saves to offer,
   * when the main menu opens,
   * then the copy offer appears.
   */
  it("shows the copy offer when there is no crash to report", async () => {
    render(<StartupPrompts onReport={vi.fn()} suspended={false} />);

    expect(await screen.findByRole("dialog", { name: "stableSaveCopy.title" })).toBeVisible();
  });

  /**
   * Given a crash to report and stable saves to offer,
   * when the main menu opens,
   * then only the crash prompt shows, and the copy offer follows once it is answered: two
   * dialogs never trap focus at once.
   */
  it("asks about the crash first and the saves after", async () => {
    crashNotice.mockResolvedValue(CRASH);
    render(<StartupPrompts onReport={vi.fn()} suspended={false} />);

    await screen.findByRole("dialog", { name: "crashPrompt.title" });
    expect(screen.getAllByRole("dialog")).toHaveLength(1);
    expect(stableSaveCopyOffer).not.toHaveBeenCalled();

    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "crashPrompt.notNow" }));
    });

    expect(await screen.findByRole("dialog", { name: "stableSaveCopy.title" })).toBeVisible();
    expect(screen.getAllByRole("dialog")).toHaveLength(1);
  });

  /**
   * Given the player chose to report the crash, so the report dialog is open,
   * when the crash prompt closes,
   * then the copy offer waits until the report dialog is closed.
   */
  it("holds the copy offer while another dialog is open", async () => {
    const { rerender } = render(<StartupPrompts onReport={vi.fn()} suspended />);
    await waitFor(() => expect(crashNotice).toHaveBeenCalled());

    expect(screen.queryByRole("dialog")).toBeNull();
    expect(stableSaveCopyOffer).not.toHaveBeenCalled();

    rerender(<StartupPrompts onReport={vi.fn()} suspended={false} />);

    expect(await screen.findByRole("dialog", { name: "stableSaveCopy.title" })).toBeVisible();
  });
});
