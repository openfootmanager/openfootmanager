import { render, screen, within } from "@testing-library/react";
import { afterAll, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";

import i18n, { i18nReady } from "../../i18n";

vi.mock("../../lib/logger", () => ({ logError: vi.fn() }));

import { ChannelSaveCopyDialog } from "./ChannelSaveCopyPrompt";

// The real i18n instance, not a mocked resolver: what is under test is the date the player reads
// beside a career played on in the other build (#583).

function career(db_filename: string, last_played_at: string) {
  return {
    db_filename,
    name: "Treble",
    manager_name: "Ada Lovelace",
    team_name: "Paris FC",
    last_played_at,
  };
}

// The time of day is shown in the player's time zone: pinned, so the expected text holds
// wherever the suite runs.
beforeAll(() => {
  vi.stubEnv("TZ", "UTC");
});
afterAll(() => {
  vi.unstubAllEnvs();
});

beforeEach(async () => {
  await i18nReady;
  await i18n.changeLanguage("en");
});

describe("ChannelSaveCopyDialog: careers played on in the other build", () => {
  /**
   * Given the nightly build offering a stable career that was played on there twice in one day,
   * the first play already copied once and this the second
   * When the offer lists it
   * Then it says when it was last played there to the minute, not only the day
   */
  it("says when a career was last played there, to the minute", () => {
    render(
      <ChannelSaveCopyDialog
        offer={{
          copyable: [],
          newer: [],
          played_since: [career("treble.db", "2099-03-01T18:05:00Z")],
          unreadable: [],
        }}
        from="stable"
        mode="settings"
        copy={vi.fn()}
        decline={vi.fn().mockResolvedValue(undefined)}
        onClose={vi.fn()}
        onCopied={vi.fn()}
      />,
    );

    expect(
      within(screen.getByRole("dialog")).getByText((_content, element) => {
        const text = element?.textContent ?? "";
        return (
          element?.tagName === "P" &&
          text.startsWith("Last played there on ") &&
          /1 March 2099.*18:05$/.test(text)
        );
      }),
    ).toBeInTheDocument();
  });
});
