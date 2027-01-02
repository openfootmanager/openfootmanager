import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { useState } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";

const crashNotice = vi.fn();
const dismissCrashNotice = vi.fn();
const channelSaveCopyOffer = vi.fn();
const answerChannelSaveCopyOffer = vi.fn();
const checkForUpdate = vi.fn();
const installUpdate = vi.fn();

vi.mock("../../services/reportService", () => ({
  crashNotice: () => crashNotice(),
  dismissCrashNotice: () => dismissCrashNotice(),
}));
vi.mock("../../services/channelSaveCopyService", () => ({
  channelSaveCopyOffer: () => channelSaveCopyOffer(),
  answerChannelSaveCopyOffer: (copy: boolean) => answerChannelSaveCopyOffer(copy),
}));
vi.mock("../../services/updateService", () => ({
  checkForUpdate: () => checkForUpdate(),
  installUpdate: (version: string) => installUpdate(version),
  dismissUpdate: () => Promise.resolve(),
}));
vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl: vi.fn() }));
vi.mock("../../lib/logger", () => ({ logError: vi.fn() }));
vi.mock("react-i18next", () => ({
  initReactI18next: { type: "3rdParty", init: () => undefined },
  useTranslation: () => ({ t: (key: string) => key, i18n: { language: "en" } }),
}));

import type { CrashNotice } from "../../store/generated/CrashNotice";
import { StartupPrompts } from "./StartupPrompts";

/** The main menu's part in this: the bug report it opens when the crash prompt asks for one. */
function MenuWithBugReport() {
  const [reportingBug, setReportingBug] = useState(false);
  return (
    <>
      <StartupPrompts onReport={() => setReportingBug(true)} suspended={reportingBug} />
      {reportingBug && (
        <div role="dialog" aria-label="bug report">
          <button type="button" onClick={() => setReportingBug(false)}>
            close bug report
          </button>
        </div>
      )}
    </>
  );
}

const CRASH: CrashNotice = {
  occurred_at: "2026-10-02T21:14:00+00:00",
  app_version: "0.3.0",
  message: "index out of bounds",
};
const OFFER = {
  from: "stable",
  plan: {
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
    played_since: [],
    unreadable: [],
  },
};
const UPDATE = {
  version: "0.4.1",
  current_version: "0.4.0",
  notes: "Faster matches.",
  route: "in_app",
  download_page: "https://github.com/openfootmanager/openfootmanager/releases/latest",
  install_without_asking: false,
};

describe("StartupPrompts", () => {
  beforeEach(() => {
    crashNotice.mockReset().mockResolvedValue(null);
    dismissCrashNotice.mockReset().mockResolvedValue(undefined);
    channelSaveCopyOffer.mockReset().mockResolvedValue(OFFER);
    answerChannelSaveCopyOffer.mockReset();
    checkForUpdate.mockReset().mockResolvedValue(null);
    // The install never settles on success: the game restarts.
    installUpdate.mockReset().mockReturnValue(new Promise(() => undefined));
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
    expect(channelSaveCopyOffer).not.toHaveBeenCalled();

    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "crashPrompt.notNow" }));
    });

    expect(await screen.findByRole("dialog", { name: "stableSaveCopy.title" })).toBeVisible();
    expect(screen.getAllByRole("dialog")).toHaveLength(1);
  });

  /**
   * Given another dialog already open when the crash notice arrives,
   * when the notice comes back from the backend,
   * then the crash prompt waits, and appears once that dialog closes.
   */
  it("holds the crash prompt while another dialog is open", async () => {
    crashNotice.mockResolvedValue(CRASH);
    const { rerender } = render(<StartupPrompts onReport={vi.fn()} suspended />);
    await act(async () => {});

    expect(crashNotice).toHaveBeenCalled();
    expect(screen.queryByRole("dialog")).toBeNull();

    rerender(<StartupPrompts onReport={vi.fn()} suspended={false} />);

    expect(await screen.findByRole("dialog", { name: "crashPrompt.title" })).toBeVisible();
  });

  /**
   * Given a crash to report and stable saves to offer,
   * when the player chooses to report the crash, so the bug report opens,
   * then the copy offer waits until the bug report is closed, and only then appears.
   */
  it("holds the copy offer while the bug report is open", async () => {
    crashNotice.mockResolvedValue(CRASH);
    render(<MenuWithBugReport />);
    await screen.findByRole("dialog", { name: "crashPrompt.title" });

    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "crashPrompt.report" }));
    });
    await act(async () => {});

    expect(screen.getByRole("dialog", { name: "bug report" })).toBeVisible();
    expect(screen.queryByRole("dialog", { name: "stableSaveCopy.title" })).toBeNull();
    expect(channelSaveCopyOffer).not.toHaveBeenCalled();

    fireEvent.click(screen.getByRole("button", { name: "close bug report" }));

    expect(await screen.findByRole("dialog", { name: "stableSaveCopy.title" })).toBeVisible();
    expect(screen.getAllByRole("dialog")).toHaveLength(1);
  });

  /**
   * Given no crash, no saves to copy, and an update,
   * when the main menu opens,
   * then the update offer appears.
   */
  it("offers the update when nothing else is asked", async () => {
    channelSaveCopyOffer.mockResolvedValue(null);
    checkForUpdate.mockResolvedValue(UPDATE);
    render(<StartupPrompts onReport={vi.fn()} suspended={false} />);

    expect(await screen.findByRole("dialog", { name: "updatePrompt.title" })).toBeVisible();
  });

  /**
   * Given stable saves to offer and an update,
   * when the main menu opens,
   * then the copy offer comes first, and the update offer only once it is answered: one modal
   * dialog at a time.
   */
  it("offers the update after the copy offer is answered", async () => {
    checkForUpdate.mockResolvedValue(UPDATE);
    answerChannelSaveCopyOffer.mockResolvedValue({
      copied: [],
      copied_as_new: [],
      already_present: [],
      newer: [],
      failed: [],
    });
    render(<StartupPrompts onReport={vi.fn()} suspended={false} />);

    await screen.findByRole("dialog", { name: "stableSaveCopy.title" });
    expect(checkForUpdate).not.toHaveBeenCalled();

    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "stableSaveCopy.decline" }));
    });

    expect(await screen.findByRole("dialog", { name: "updatePrompt.title" })).toBeVisible();
    expect(screen.getAllByRole("dialog")).toHaveLength(1);
  });

  /**
   * Given an update found while the bug report is open,
   * when the bug report closes,
   * then the update offer appears, from the one check this launch makes: the backend looks once
   * per launch, so the offer is held, never asked for again.
   */
  it("holds the update offer while the bug report is open", async () => {
    channelSaveCopyOffer.mockResolvedValue(null);
    checkForUpdate.mockResolvedValue(UPDATE);
    const { rerender } = render(<StartupPrompts onReport={vi.fn()} suspended={false} />);
    await screen.findByRole("dialog", { name: "updatePrompt.title" });

    rerender(<StartupPrompts onReport={vi.fn()} suspended />);
    expect(screen.queryByRole("dialog", { name: "updatePrompt.title" })).toBeNull();

    rerender(<StartupPrompts onReport={vi.fn()} suspended={false} />);
    expect(await screen.findByRole("dialog", { name: "updatePrompt.title" })).toBeVisible();
    expect(checkForUpdate).toHaveBeenCalledTimes(1);
  });

  /**
   * Given a nightly whose stable-save copy offer cannot be read, and an update,
   * when the main menu opens,
   * then the update offer still appears: a failed courtesy must not hold up the next one.
   */
  it("offers the update when the copy offer cannot be read", async () => {
    channelSaveCopyOffer.mockRejectedValue(new Error("no backend"));
    checkForUpdate.mockResolvedValue(UPDATE);
    render(<StartupPrompts onReport={vi.fn()} suspended={false} />);

    expect(await screen.findByRole("dialog", { name: "updatePrompt.title" })).toBeVisible();
  });

  /**
   * Given a stable build (no copy offer), a crash to report, and an update,
   * when the main menu opens,
   * then the crash prompt comes first and alone, nothing looks for the update while it is open,
   * and the update offer follows once it is answered.
   */
  it("asks about the crash before looking for an update", async () => {
    crashNotice.mockResolvedValue(CRASH);
    channelSaveCopyOffer.mockResolvedValue(null);
    checkForUpdate.mockResolvedValue(UPDATE);
    render(<StartupPrompts onReport={vi.fn()} suspended={false} />);

    expect(await screen.findByRole("dialog", { name: "crashPrompt.title" })).toBeVisible();
    expect(screen.getAllByRole("dialog")).toHaveLength(1);
    expect(checkForUpdate).not.toHaveBeenCalled();

    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "crashPrompt.notNow" }));
    });

    expect(await screen.findByRole("dialog", { name: "updatePrompt.title" })).toBeVisible();
    expect(screen.getAllByRole("dialog")).toHaveLength(1);
  });

  /**
   * Given a stable build, a crash the player chooses to report, and an update,
   * when the bug report opens,
   * then no update offer appears until the bug report is closed.
   */
  it("holds the update offer while the crash is being reported", async () => {
    crashNotice.mockResolvedValue(CRASH);
    channelSaveCopyOffer.mockResolvedValue(null);
    checkForUpdate.mockResolvedValue(UPDATE);
    render(<MenuWithBugReport />);
    await screen.findByRole("dialog", { name: "crashPrompt.title" });

    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "crashPrompt.report" }));
    });
    await act(async () => {});

    expect(screen.getByRole("dialog", { name: "bug report" })).toBeVisible();
    expect(screen.queryByRole("dialog", { name: "updatePrompt.title" })).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: "close bug report" }));

    expect(await screen.findByRole("dialog", { name: "updatePrompt.title" })).toBeVisible();
    expect(screen.getAllByRole("dialog")).toHaveLength(1);
  });

  /**
   * Given an update found with auto-install on, while the main menu is busy starting or loading
   * a career,
   * when the offer arrives,
   * then nothing is shown or installed until the menu is free again.
   */
  it("holds the update offer while a career starts or loads", async () => {
    channelSaveCopyOffer.mockResolvedValue(null);
    checkForUpdate.mockResolvedValue({ ...UPDATE, install_without_asking: true });
    const { rerender } = render(<StartupPrompts onReport={vi.fn()} suspended={false} busy />);
    await waitFor(() => expect(checkForUpdate).toHaveBeenCalled());
    await act(async () => {});

    expect(screen.queryByRole("dialog")).toBeNull();
    expect(installUpdate).not.toHaveBeenCalled();

    rerender(<StartupPrompts onReport={vi.fn()} suspended={false} busy={false} />);

    expect(
      await screen.findByRole("dialog", { name: "updatePrompt.installingTitle" }),
    ).toBeVisible();
    expect(installUpdate).toHaveBeenCalledTimes(1);
  });

  /**
   * Given a copy offer already settled (its read failed) and the update check still waiting,
   * when the player opens and closes the bug report,
   * then the copy prompt does not come back: only the update offer appears, one dialog at a time.
   */
  it("does not bring a settled copy offer back after the bug report", async () => {
    channelSaveCopyOffer.mockRejectedValue(new Error("no backend"));
    let answerCheck: (offer: unknown) => void = () => undefined;
    checkForUpdate.mockReturnValue(
      new Promise((resolve) => {
        answerCheck = resolve;
      }),
    );
    const { rerender } = render(<StartupPrompts onReport={vi.fn()} suspended={false} />);
    await waitFor(() => expect(checkForUpdate).toHaveBeenCalled());

    rerender(<StartupPrompts onReport={vi.fn()} suspended />);
    channelSaveCopyOffer.mockResolvedValue(OFFER);
    rerender(<StartupPrompts onReport={vi.fn()} suspended={false} />);
    await act(async () => answerCheck(UPDATE));

    expect(await screen.findByRole("dialog", { name: "updatePrompt.title" })).toBeVisible();
    expect(screen.getAllByRole("dialog")).toHaveLength(1);
    expect(channelSaveCopyOffer).toHaveBeenCalledTimes(1);
  });
});
