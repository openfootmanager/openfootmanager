import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import type { SaveCopyCandidate } from "../../store/generated/SaveCopyCandidate";
import type { SaveCopyPlan } from "../../store/generated/SaveCopyPlan";
import type { SaveCopyReport } from "../../store/generated/SaveCopyReport";

vi.mock("../../lib/logger", () => ({ logError: vi.fn() }));
vi.mock("../../utils/backendI18n", () => ({
  resolveBackendError: (error: unknown) => `resolved:${String(error)}`,
  // These tests name careers in plain text, which the real resolver returns unchanged.
  saveDisplayName: (name: string) => name,
}));
vi.mock("react-i18next", () => ({
  initReactI18next: { type: "3rdParty", init: () => undefined },
  useTranslation: () => ({ t: (key: string) => key, i18n: { language: "en" } }),
}));

import { ChannelSaveCopyDialog } from "./ChannelSaveCopyPrompt";

function save(name: string, overrides: Partial<SaveCopyCandidate> = {}): SaveCopyCandidate {
  return {
    db_filename: `${name.toLowerCase().replace(/ /g, "-")}.db`,
    name,
    manager_name: "Ada Lovelace",
    team_name: "London FC",
    last_played_at: "2026-11-01T10:00:00Z",
    ...overrides,
  };
}

const PLAN: SaveCopyPlan = {
  copyable: [save("Treble Season")],
  newer: [],
  played_since: [],
  unreadable: [],
};
const NOTHING_DONE: SaveCopyReport = {
  copied: [],
  copied_as_new: [],
  already_present: [],
  newer: [],
  failed: [],
};

function openFromSettings(offer: SaveCopyPlan = PLAN) {
  const copy = vi.fn().mockResolvedValue({ ...NOTHING_DONE, copied: [save("Treble Season")] });
  const decline = vi.fn().mockResolvedValue(undefined);
  const onClose = vi.fn();
  const onCopied = vi.fn();
  render(
    <ChannelSaveCopyDialog
      offer={offer}
      from="stable"
      mode="settings"
      copy={copy}
      decline={decline}
      onClose={onClose}
      onCopied={onCopied}
    />,
  );
  return { copy, decline, onClose, onCopied };
}

describe("ChannelSaveCopyDialog names the build the careers come from", () => {
  /**
   * Given the stable build's Settings copy, whose careers come from the nightly,
   * when it opens,
   * then its title and text name the nightly build.
   */
  it("names the nightly in Settings on the stable build", () => {
    render(
      <ChannelSaveCopyDialog
        offer={PLAN}
        from="nightly"
        mode="settings"
        copy={vi.fn()}
        onClose={vi.fn()}
      />,
    );

    const dialog = screen.getByRole("dialog", { name: "nightlySaveCopy.settingsTitle" });
    expect(dialog).toHaveTextContent("nightlySaveCopy.settingsBody");
  });

  /**
   * Given the stable build's Settings copy, with nothing in the nightly it can take,
   * when it opens,
   * then it says the nightly has nothing to copy.
   */
  it("says the nightly has nothing to copy", () => {
    render(
      <ChannelSaveCopyDialog
        offer={{ ...PLAN, copyable: [] }}
        from="nightly"
        mode="settings"
        copy={vi.fn()}
        onClose={vi.fn()}
      />,
    );

    expect(screen.getByText("nightlySaveCopy.nothingToCopy")).toBeVisible();
  });
});

describe("ChannelSaveCopyDialog and careers played on in the other build", () => {
  const PLAYED_ON = save("Treble Season", { last_played_at: "2099-03-01T12:00:00Z" });

  /**
   * Given a career copied once, then played on in the other build,
   * when the copy lists what it will do,
   * then that career is listed apart, as a newer copy that arrives as a new career, with
   * when it was last played there, so two such copies can be told apart.
   */
  it("lists a career played on there apart, with when it was last played", () => {
    openFromSettings({ ...PLAN, copyable: [], played_since: [PLAYED_ON] });

    const list = screen.getByRole("list", { name: "stableSaveCopy.playedSinceHeading" });
    expect(list).toHaveTextContent("Treble Season");
    expect(list).toHaveTextContent("stableSaveCopy.lastPlayed");
    expect(screen.queryByRole("list", { name: "stableSaveCopy.copyableHeading" })).toBeNull();
  });

  /**
   * Given only careers played on there to copy,
   * when the copy opens,
   * then the player can copy: there is something to copy.
   */
  it("can copy when only careers played on there are listed", () => {
    openFromSettings({ ...PLAN, copyable: [], played_since: [PLAYED_ON] });

    expect(screen.getByRole("button", { name: "stableSaveCopy.copy" })).toBeEnabled();
    expect(screen.queryByText("stableSaveCopy.nothingToCopy")).toBeNull();
  });

  /**
   * Given a copy that brought a career over as a second career,
   * when it reports the outcome,
   * then that career is listed as copied as a new career, and the caller is told careers
   * came over.
   */
  it("reports careers copied as new careers", async () => {
    const copy = vi.fn().mockResolvedValue({ ...NOTHING_DONE, copied_as_new: [PLAYED_ON] });
    const onCopied = vi.fn();
    render(
      <ChannelSaveCopyDialog
        offer={{ ...PLAN, copyable: [], played_since: [PLAYED_ON] }}
        from="stable"
        mode="settings"
        copy={copy}
        onClose={vi.fn()}
        onCopied={onCopied}
      />,
    );

    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "stableSaveCopy.copy" }));
    });

    const done = await screen.findByRole("dialog", { name: "stableSaveCopy.doneTitle" });
    expect(
      within(done).getByRole("list", { name: "stableSaveCopy.copiedAsNewHeading" }),
    ).toHaveTextContent("Treble Season");
    expect(onCopied).toHaveBeenCalledTimes(1);
  });
});

describe("ChannelSaveCopyDialog from Settings", () => {
  /**
   * Given the copy opened from Settings,
   * when it shows the careers,
   * then it names itself as the Settings copy, says nothing about being asked once, and offers
   * Copy or Cancel.
   */
  it("presents the copy as a Settings action, not a one-time question", () => {
    openFromSettings();

    const dialog = screen.getByRole("dialog", { name: "stableSaveCopy.settingsTitle" });
    expect(dialog).toHaveTextContent("stableSaveCopy.settingsBody");
    expect(dialog).not.toHaveTextContent("stableSaveCopy.onceOnly");
    expect(within(dialog).getByRole("button", { name: "stableSaveCopy.copy" })).toBeEnabled();
    expect(within(dialog).getByRole("button", { name: "common.cancel" })).toBeEnabled();
  });

  /**
   * Given the copy opened from Settings,
   * when the player cancels,
   * then it closes and records nothing: there is no answer to give from Settings.
   */
  it("closes on Cancel without recording a refusal", () => {
    const { decline, onClose } = openFromSettings();

    fireEvent.click(screen.getByRole("button", { name: "common.cancel" }));

    expect(onClose).toHaveBeenCalledTimes(1);
    expect(decline).not.toHaveBeenCalled();
  });

  /**
   * Given the copy opened from Settings, nothing started,
   * when the player presses Escape,
   * then it closes, as any dialog with nothing to lose does.
   */
  it("closes on Escape before the copy starts", async () => {
    const { onClose } = openFromSettings();
    const dialog = screen.getByRole("dialog", { name: "stableSaveCopy.settingsTitle" });
    await waitFor(() => expect(within(dialog).getByRole("heading", { level: 2 })).toHaveFocus());

    fireEvent.keyDown(window, { key: "Escape" });

    expect(onClose).toHaveBeenCalledTimes(1);
  });

  /**
   * Given the copy opened from Settings,
   * when the player copies,
   * then the copy runs and the outcome is listed, and the caller is told careers came over.
   */
  it("copies and lists what came over", async () => {
    const { copy, onCopied } = openFromSettings();

    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "stableSaveCopy.copy" }));
    });

    expect(copy).toHaveBeenCalledTimes(1);
    const done = await screen.findByRole("dialog", { name: "stableSaveCopy.doneTitle" });
    expect(
      within(done).getByRole("list", { name: "stableSaveCopy.copiedHeading" }),
    ).toHaveTextContent("Treble Season");
    expect(onCopied).toHaveBeenCalledTimes(1);
  });

  /**
   * Given a stable build with no career this nightly can take,
   * when the copy is opened from Settings,
   * then it says so and Copy cannot be pressed.
   */
  it("says when there is nothing to copy", () => {
    openFromSettings({
      copyable: [],
      newer: [save("From The Future")],
      played_since: [],
      unreadable: [],
    });

    const dialog = screen.getByRole("dialog", { name: "stableSaveCopy.settingsTitle" });
    expect(dialog).toHaveTextContent("stableSaveCopy.nothingToCopy");
    expect(within(dialog).getByRole("button", { name: "stableSaveCopy.copy" })).toBeDisabled();
  });

  /**
   * Given every stable career already in the nightly from an earlier copy,
   * when the player copies again from Settings,
   * then the outcome says they were already here, not that they were copied.
   */
  it("lists careers already here apart from the ones copied", async () => {
    const copy = vi
      .fn()
      .mockResolvedValue({ ...NOTHING_DONE, already_present: [save("Treble Season")] });
    render(
      <ChannelSaveCopyDialog
        offer={PLAN}
        from="stable"
        mode="settings"
        copy={copy}
        onClose={vi.fn()}
      />,
    );

    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "stableSaveCopy.copy" }));
    });

    const done = await screen.findByRole("dialog", { name: "stableSaveCopy.doneTitle" });
    expect(
      within(done).getByRole("list", { name: "stableSaveCopy.alreadyHereHeading" }),
    ).toHaveTextContent("Treble Season");
    expect(within(done).queryByRole("list", { name: "stableSaveCopy.copiedHeading" })).toBeNull();
  });

  /**
   * Given a stable career too new for this nightly (its newer save format only shows once
   * copied),
   * when the player copies from Settings,
   * then it is listed as not copied with the loader's reason in words, never as copied or
   * already here, and the caller is not told careers came over.
   */
  it("lists a too-new career as not copied, with its reason", async () => {
    const copy = vi.fn().mockResolvedValue({
      ...NOTHING_DONE,
      failed: [
        {
          save: save("Treble Season"),
          error: "be.error.saveLoad.incompatibleVersion?saveVersion=10&supported=9",
        },
      ],
    });
    const onCopied = vi.fn();
    render(
      <ChannelSaveCopyDialog
        offer={PLAN}
        from="stable"
        mode="settings"
        copy={copy}
        onClose={vi.fn()}
        onCopied={onCopied}
      />,
    );

    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "stableSaveCopy.copy" }));
    });

    const done = await screen.findByRole("dialog", { name: "stableSaveCopy.doneTitle" });
    const notCopied = within(done).getByRole("list", { name: "stableSaveCopy.failedHeading" });
    expect(notCopied).toHaveTextContent("Treble Season");
    expect(notCopied).toHaveTextContent(
      "resolved:be.error.saveLoad.incompatibleVersion?saveVersion=10&supported=9",
    );
    expect(within(done).queryByRole("list", { name: "stableSaveCopy.copiedHeading" })).toBeNull();
    expect(
      within(done).queryByRole("list", { name: "stableSaveCopy.alreadyHereHeading" }),
    ).toBeNull();
    expect(onCopied).not.toHaveBeenCalled();
  });

  /**
   * Given the copy opened from Settings,
   * when the copy itself fails (another window importing, say),
   * then the dialog says why in words, is no longer busy, offers Done, and does not tell the
   * caller careers came over.
   */
  it("explains a Settings copy that could not run", async () => {
    const copy = vi.fn().mockRejectedValue("be.error.saveCopy.busy");
    const onClose = vi.fn();
    const onCopied = vi.fn();
    render(
      <ChannelSaveCopyDialog
        offer={PLAN}
        from="stable"
        mode="settings"
        copy={copy}
        onClose={onClose}
        onCopied={onCopied}
      />,
    );

    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "stableSaveCopy.copy" }));
    });

    const failed = await screen.findByRole("dialog", { name: "stableSaveCopy.failedTitle" });
    expect(failed).toHaveTextContent("resolved:be.error.saveCopy.busy");
    expect(failed).not.toHaveAttribute("aria-busy", "true");
    const done = within(failed).getByRole("button", { name: "stableSaveCopy.done" });
    expect(done).toBeEnabled();
    expect(onCopied).not.toHaveBeenCalled();
    fireEvent.click(done);
    expect(onClose).toHaveBeenCalledTimes(1);
  });
});
