import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { invoke } from "@tauri-apps/api/core";
import { createInstance } from "i18next";
import { beforeEach, describe, expect, it, vi } from "vitest";

import en from "../../i18n/locales/en.json";
import type { MessageData } from "../../store/gameStore";
import { createGameState } from "../transfers/TransfersTab.testFixtures";
import InboxTab from "./InboxTab";

const translations = createInstance();
await translations.init({
  lng: "en",
  resources: { en: { translation: en } },
  interpolation: { escapeValue: false },
});
vi.mock("react-i18next", async (importOriginal) => ({
  ...(await importOriginal<typeof import("react-i18next")>()),
  useTranslation: () => ({ t: translations.t.bind(translations), i18n: translations }),
}));
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

function message(id: string, subject: string, read: boolean): MessageData {
  return {
    id,
    subject,
    body: `Body of ${subject}`,
    sender: "The board",
    sender_role: "Chairman",
    date: "2026-08-01",
    read,
    category: "System",
    priority: "Normal",
    actions: [],
    context: {
      team_id: null,
      player_id: null,
      fixture_id: null,
      youth_target_position: null,
      match_result: null,
    },
  };
}

/** The backend's inbox: reading a message changes what it answers from then on. */
let mail: MessageData[] = [];

beforeEach(() => {
  mail = [message("old", "Old news", true), message("last", "Last unread", false)];
  vi.mocked(invoke).mockReset();
  vi.mocked(invoke).mockImplementation(async (command: string, args?: unknown) => {
    if (command === "mark_message_read") {
      const { messageId } = args as { messageId: string };
      mail = mail.map((entry) => (entry.id === messageId ? { ...entry, read: true } : entry));
      return mail;
    }
    return command === "get_messages_page" ? mail : null;
  });
});

const button = (name: string) => screen.getByRole("button", { name });

/** The inbox with the unread filter on, after the last unread message was opened. */
async function readTheLastUnreadMessage() {
  const user = userEvent.setup();
  const game = { ...createGameState([]), career_token: 1, revision: 1, messages: mail };
  render(<InboxTab gameState={game} onGameUpdate={vi.fn()} />);
  await user.click(button("Unread (1)"));
  await user.click(button("Last unread"));
  expect(await screen.findByText(en.inbox.noMessages)).toBeInTheDocument();
  return user;
}

describe("the unread filter once everything is read", () => {
  /**
   * Given an inbox that shows only unread messages
   * When the last one is read
   * Then the unread filter is still there, pressed, with nothing left to read
   */
  it("stays on screen to explain the empty list", async () => {
    await readTheLastUnreadMessage();

    expect(button("Unread (0)")).toHaveAttribute("aria-pressed", "true");
  });

  /**
   * Given the unread filter on with nothing left to read
   * When the player presses it with the keyboard
   * Then every message is listed again, the filter's button goes, and the focus is on All
   */
  it("turns off with a press and hands the focus to All", async () => {
    const user = await readTheLastUnreadMessage();

    button("Unread (0)").focus();
    await user.keyboard("{Enter}");

    expect(button("Old news")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /^Unread/ })).not.toBeInTheDocument();
    expect(button("All (2)")).toHaveAttribute("aria-pressed", "true");
    expect(button("All (2)")).toHaveFocus();
  });

  /**
   * Given an inbox with unread messages and the unread filter on
   * When the player presses the filter again
   * Then the filter is off and its button keeps its place and the focus
   */
  it("turns off and stays while there is mail to read", async () => {
    const user = userEvent.setup();
    const game = { ...createGameState([]), career_token: 1, revision: 1, messages: mail };
    render(<InboxTab gameState={game} onGameUpdate={vi.fn()} />);
    await user.click(button("Unread (1)"));
    expect(screen.queryByRole("button", { name: "Old news" })).not.toBeInTheDocument();

    await user.click(button("Unread (1)"));

    expect(button("Old news")).toBeInTheDocument();
    expect(button("Unread (1)")).toHaveAttribute("aria-pressed", "false");
    expect(button("Unread (1)")).toHaveFocus();
  });
});
