import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

const crashNotice = vi.fn();
const dismissCrashNotice = vi.fn();
const logError = vi.fn();

vi.mock("../../services/reportService", () => ({
  crashNotice: () => crashNotice(),
  dismissCrashNotice: () => dismissCrashNotice(),
}));
vi.mock("../../lib/logger", () => ({
  logError: (message: string) => logError(message),
}));
vi.mock("react-i18next", () => ({
  initReactI18next: { type: "3rdParty", init: () => undefined },
  // Interpolations are written out after the key, so a test can see what a sentence was given.
  useTranslation: () => ({
    t: (key: string, options?: Record<string, unknown>) =>
      options === undefined ? key : `${key} ${JSON.stringify(options)}`,
    i18n: { language: "en" },
  }),
}));

import { CrashReportPrompt } from "./CrashReportPrompt";

const NOTICE = {
  occurred_at: "2026-10-02T21:14:00+00:00",
  app_version: "0.3.0",
  // As the backend sends it: already through the bundle's redactor.
  message: "index out of bounds reading ~/.local/share/ofm/saves/a.db",
};

describe("CrashReportPrompt", () => {
  beforeEach(() => {
    crashNotice.mockReset().mockResolvedValue(NOTICE);
    dismissCrashNotice.mockReset().mockResolvedValue(undefined);
    logError.mockReset();
  });

  /**
   * Given the last session ended in a crash,
   * when the game opens on the main menu,
   * then a dialog offers to report it, saying when it happened and in which version.
   */
  it("offers to report a crash from the last session", async () => {
    render(<CrashReportPrompt onReport={vi.fn()} />);

    const dialog = await screen.findByRole("dialog", { name: "crashPrompt.title" });
    expect(dialog).toHaveTextContent("crashPrompt.body");
    expect(dialog).toHaveTextContent("2 October 2026");
    expect(dialog).toHaveTextContent("0.3.0");
  });

  /**
   * Given the last session ended cleanly,
   * when the game opens,
   * then no prompt appears.
   */
  it("shows nothing after a clean session", async () => {
    crashNotice.mockResolvedValue(null);
    render(<CrashReportPrompt onReport={vi.fn()} />);

    await waitFor(() => expect(crashNotice).toHaveBeenCalled());
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  /**
   * Given the prompt is showing,
   * when the player chooses Not now,
   * then it closes, the backend records the answer, and no report is started.
   */
  it("goes away for this launch when the player declines", async () => {
    const onReport = vi.fn();
    render(<CrashReportPrompt onReport={onReport} />);
    await screen.findByRole("dialog");

    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "crashPrompt.notNow" }));
    });

    expect(screen.queryByRole("dialog")).toBeNull();
    expect(dismissCrashNotice).toHaveBeenCalledTimes(1);
    expect(onReport).not.toHaveBeenCalled();
  });

  /**
   * Given the prompt is showing,
   * when the player chooses to report,
   * then it closes, the answer is recorded, and the report dialog is asked for.
   */
  it("opens the report when the player accepts", async () => {
    const onReport = vi.fn();
    render(<CrashReportPrompt onReport={onReport} />);
    await screen.findByRole("dialog");

    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "crashPrompt.report" }));
    });

    expect(screen.queryByRole("dialog")).toBeNull();
    expect(dismissCrashNotice).toHaveBeenCalledTimes(1);
    expect(onReport).toHaveBeenCalledTimes(1);
  });

  /**
   * Given a crash whose panic message the backend has already redacted,
   * when the player chooses to report it,
   * then the report opens with "what happened" filled in: when, which version, and what the game
   * said, in the player's language and editable like anything they type (#569).
   */
  it("fills the report with when, which version and what the game said", async () => {
    const onReport = vi.fn();
    render(<CrashReportPrompt onReport={onReport} />);
    await screen.findByRole("dialog");

    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "crashPrompt.report" }));
    });

    expect(onReport).toHaveBeenCalledTimes(1);
    const draft = onReport.mock.calls[0]?.[0] as
      | { whatHappened?: string; expected?: string }
      | undefined;
    expect(draft?.whatHappened).toContain("crashPrompt.prefill");
    expect(draft?.whatHappened).toContain("2 October 2026");
    expect(draft?.whatHappened).toContain("0.3.0");
    expect(draft?.whatHappened).toContain(NOTICE.message);
    expect(draft?.expected).toBe("");
  });

  /**
   * Given a crash notice that carries the panic message,
   * when the launch prompt shows,
   * then it says when and which version, and not what the game said: the message is for the
   * report, where the player sees it in a field they can edit before anything leaves.
   */
  it("keeps the panic message off the launch prompt", async () => {
    render(<CrashReportPrompt onReport={vi.fn()} />);

    const dialog = await screen.findByRole("dialog");
    expect(dialog).not.toHaveTextContent("index out of bounds");
  });

  /**
   * Given the prompt is showing,
   * when the player presses Escape,
   * then it is treated as Not now.
   */
  it("treats Escape as not now", async () => {
    const onReport = vi.fn();
    render(<CrashReportPrompt onReport={onReport} />);
    const dialog = await screen.findByRole("dialog");
    // The keyboard listener is attached in the same effect pass that focuses the heading, which
    // can run after the dialog is in the DOM; pressing Escape before that is pressing it into
    // nothing. Focus on the heading is the signal that the listener is attached.
    await waitFor(() => expect(within(dialog).getByRole("heading")).toHaveFocus());

    fireEvent.keyDown(window, { key: "Escape" });

    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(dismissCrashNotice).toHaveBeenCalledTimes(1);
    expect(onReport).not.toHaveBeenCalled();
  });

  /**
   * Given a clean last session,
   * when the prompt finds nothing to ask,
   * then it says it has settled, so the main menu can ask its next question.
   */
  it("settles at once after a clean session", async () => {
    crashNotice.mockResolvedValue(null);
    const onSettled = vi.fn();
    render(<CrashReportPrompt onReport={vi.fn()} onSettled={onSettled} />);

    await waitFor(() => expect(onSettled).toHaveBeenCalledTimes(1));
  });

  /**
   * Given a backend that cannot say whether there was a crash,
   * when the prompt gives up,
   * then it still says it has settled, so the next question is not held up.
   */
  it("settles when the backend cannot answer", async () => {
    crashNotice.mockRejectedValue(new Error("no backend"));
    const onSettled = vi.fn();
    render(<CrashReportPrompt onReport={vi.fn()} onSettled={onSettled} />);

    await waitFor(() => expect(onSettled).toHaveBeenCalledTimes(1));
  });

  /**
   * Given the prompt is showing,
   * when the player chooses to report,
   * then the report is asked for and the prompt says it has settled.
   */
  it("settles when the player chooses to report", async () => {
    const onReport = vi.fn();
    const onSettled = vi.fn();
    render(<CrashReportPrompt onReport={onReport} onSettled={onSettled} />);
    await screen.findByRole("dialog");

    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "crashPrompt.report" }));
    });

    expect(onReport).toHaveBeenCalledTimes(1);
    expect(onSettled).toHaveBeenCalledTimes(1);
  });

  /**
   * Given the prompt is showing,
   * when the player answers it,
   * then it says it has nothing more to ask only then, not while it waits for the answer.
   */
  it("settles once the player answers", async () => {
    const onSettled = vi.fn();
    render(<CrashReportPrompt onReport={vi.fn()} onSettled={onSettled} />);
    await screen.findByRole("dialog");
    expect(onSettled).not.toHaveBeenCalled();

    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "crashPrompt.notNow" }));
    });

    expect(onSettled).toHaveBeenCalledTimes(1);
  });

  /**
   * Given a backend that cannot say whether there was a crash,
   * when the game opens,
   * then no prompt appears and the failure goes to the log.
   */
  it("stays out of the way when the backend cannot answer", async () => {
    crashNotice.mockRejectedValue(new Error("no backend"));
    render(<CrashReportPrompt onReport={vi.fn()} />);

    await waitFor(() => expect(logError).toHaveBeenCalled());
    expect(screen.queryByRole("dialog")).toBeNull();
  });
});
