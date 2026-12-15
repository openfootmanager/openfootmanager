import { fireEvent, render, screen, within } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import i18n, { i18nReady } from "../../i18n";
import type { SaveCopyPlan } from "../../store/generated/SaveCopyPlan";
import type { SaveCopyReport } from "../../store/generated/SaveCopyReport";

vi.mock("../../lib/logger", () => ({ logError: vi.fn() }));

import { ChannelSaveCopyDialog } from "./ChannelSaveCopyPrompt";

// The real i18n instance, not a mocked `t`: what is under test is the name the player reads for a
// career the game stored as a translation key (#1528), which only i18next itself resolves.

/** How the game stores a career's default name: a key plus the manager's name. */
const STORED_AS_KEY = "be.save.defaultName?manager=Carlo%20Ancelotti";

function career(db_filename: string) {
  return {
    db_filename,
    name: STORED_AS_KEY,
    manager_name: "Carlo Ancelotti",
    team_name: "Paris FC",
    last_played_at: "2026-08-17T20:23:31Z",
  };
}

const NOTHING_DONE: SaveCopyReport = {
  copied: [],
  copied_as_new: [],
  already_present: [],
  newer: [],
  failed: [],
};

function openWith(offer: SaveCopyPlan, report: SaveCopyReport = NOTHING_DONE) {
  render(
    <ChannelSaveCopyDialog
      offer={offer}
      from="stable"
      mode="settings"
      copy={vi.fn().mockResolvedValue(report)}
      decline={vi.fn().mockResolvedValue(undefined)}
      onClose={vi.fn()}
      onCopied={vi.fn()}
    />,
  );
  return screen.getByRole("dialog");
}

beforeEach(async () => {
  await i18nReady;
  await i18n.changeLanguage("en");
});

describe("ChannelSaveCopyDialog: career names", () => {
  /**
   * Given stable careers whose names the game stored as a translation key, one it can copy and
   * one it cannot read
   * When the copy dialog lists them
   * Then each is named in words, and no raw key reaches the screen.
   */
  it("names careers stored as a key in words in the list of what it will copy", () => {
    const dialog = openWith({
      copyable: [career("paris.db")],
      newer: [],
      played_since: [],
      unreadable: [{ save: career("broken.db"), error: "be.error.saveCopy.unreadable" }],
    });

    expect(within(dialog).getAllByText("Carlo Ancelotti's Career")).toHaveLength(2);
    expect(dialog).not.toHaveTextContent("be.save.defaultName");
  });

  /**
   * Given those careers copied, one of them refused
   * When the dialog reports the outcome
   * Then the copied one and the refused one are both named in words.
   */
  it("names careers stored as a key in words in the outcome", async () => {
    const dialog = openWith(
      {
        copyable: [career("paris.db"), career("refused.db")],
        newer: [],
        played_since: [],
        unreadable: [],
      },
      {
        ...NOTHING_DONE,
        copied: [career("paris.db")],
        failed: [{ save: career("refused.db"), error: "be.error.saveCopy.copyFailed" }],
      },
    );

    fireEvent.click(within(dialog).getByRole("button", { name: "Copy careers" }));

    const done = await screen.findByRole("dialog", { name: "Copy finished" });
    expect(within(done).getAllByText("Carlo Ancelotti's Career")).toHaveLength(2);
    expect(done).not.toHaveTextContent("be.save.defaultName");
  });

  /**
   * Given the player reading the game in French
   * When the copy dialog lists a career stored as a key
   * Then its name is in French, as on the Load Game list.
   */
  it("names a career stored as a key in the player's language", async () => {
    await i18n.changeLanguage("fr");

    const dialog = openWith({
      copyable: [career("paris.db")],
      newer: [],
      played_since: [],
      unreadable: [],
    });

    expect(within(dialog).getByText("Carrière de Carlo Ancelotti")).toBeInTheDocument();
  });
});
