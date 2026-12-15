import { fireEvent, render, screen, within } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import i18n, { i18nReady } from "../../i18n";
import type { SaveCopyReport } from "../../store/generated/SaveCopyReport";

vi.mock("../../lib/logger", () => ({ logError: vi.fn() }));

import { ChannelSaveCopyDialog } from "./ChannelSaveCopyPrompt";

// The real i18n instance, not a mocked resolver: what is under test is the wording the player
// reads for a refused copy. The same backend keys come back whichever build is copying, so the
// words must hold on the stable build copying from the nightly as well as the other way round.

function career(db_filename: string, name: string) {
  return {
    db_filename,
    name,
    manager_name: "Ada Lovelace",
    team_name: "Paris FC",
    last_played_at: "2026-08-17T20:23:31Z",
  };
}

const OFFER = {
  copyable: [career("busy.db", "Mid Write"), career("full.db", "No Room")],
  newer: [],
  played_since: [],
  unreadable: [],
};

/** The stable build's copy dialog, offering the nightly's careers. */
function openOnTheStableBuild(copy: () => Promise<SaveCopyReport>) {
  render(
    <ChannelSaveCopyDialog
      offer={OFFER}
      from="nightly"
      mode="settings"
      copy={copy}
      decline={vi.fn().mockResolvedValue(undefined)}
      onClose={vi.fn()}
      onCopied={vi.fn()}
    />,
  );
  fireEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Copy careers" }));
}

const NAMES_A_BUILD = /stable version|nightly build/i;

beforeEach(async () => {
  await i18nReady;
  await i18n.changeLanguage("en");
});

describe("ChannelSaveCopyDialog: why a copy was refused, on the stable build", () => {
  /**
   * Given the stable build copying a nightly career the nightly is still writing, and one its
   * own folder cannot take
   * When the dialog reports the outcome
   * Then each reason names neither build: the nightly was the one writing, and the stable
   * folder the one that could not take it.
   */
  it("gives each refused career a reason that names neither build", async () => {
    openOnTheStableBuild(() =>
      Promise.resolve({
        copied: [],
        copied_as_new: [],
        already_present: [],
        newer: [],
        failed: [
          { save: OFFER.copyable[0], error: "be.error.saveCopy.sourceInUse" },
          { save: OFFER.copyable[1], error: "be.error.saveCopy.copyFailed" },
        ],
      }),
    );

    const done = await screen.findByRole("dialog", { name: "Copy finished" });
    expect(done).toHaveTextContent("The other version of the game was saving this career");
    expect(done).toHaveTextContent("could not be copied into this version's saves folder");
    expect(done).not.toHaveTextContent(NAMES_A_BUILD);
  });

  /**
   * Given another stable window already copying
   * When this one's copy is refused as busy
   * Then the message names neither build.
   */
  it("says another window of this version is copying, without naming a build", async () => {
    openOnTheStableBuild(() => Promise.reject("be.error.saveCopy.busy"));

    const failed = await screen.findByRole("dialog", { name: "The careers could not be copied" });
    expect(failed).toHaveTextContent("Another window of this version is already copying");
    expect(failed).not.toHaveTextContent(NAMES_A_BUILD);
  });
});
