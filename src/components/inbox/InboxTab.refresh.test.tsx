import { act, fireEvent, render, screen } from "@testing-library/react";
import { invoke } from "@tauri-apps/api/core";
import { createInstance } from "i18next";
import { beforeEach, describe, expect, it, vi } from "vitest";

import en from "../../i18n/locales/en.json";
import { type GameStateData, type MessageData, useGameStore } from "../../store/gameStore";
import { boardPreview } from "../../test-utils/boardPreview";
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

const PREVIEW = en.home.board.previewTitle;
const OFFER_ID = "job_offer_team-2_2026-08-01";

/** The offer of the job at team-2, still to be answered or already `resolved`. */
function jobOffer(resolved: boolean, overrides: Partial<MessageData> = {}): MessageData {
  return {
    id: OFFER_ID,
    subject: "A job for you",
    body: "",
    sender: "The board",
    sender_role: "Chairman",
    date: "2026-08-01",
    read: true,
    category: "JobOffer",
    priority: "Normal",
    actions: [
      {
        id: "respond",
        label: "Respond",
        action_type: {
          ChooseOption: { options: [{ id: "accept", label: "Accept", description: "" }] },
        },
        resolved,
      },
    ],
    context: {
      team_id: "team-2",
      player_id: null,
      fixture_id: null,
      youth_target_position: null,
      match_result: null,
    },
    ...overrides,
  };
}

function gameAt(revision: number, messages: MessageData[]): GameStateData {
  return { ...createGameState([]), career_token: 1, revision, messages };
}

function inbox(game: GameStateData) {
  return <InboxTab gameState={game} onGameUpdate={vi.fn()} initialMessageId={OFFER_ID} />;
}

/** The answers to the inbox's fetches, in the order it asked; each waits until it is given. */
let mailAnswers: ((messages: MessageData[]) => void)[] = [];

beforeEach(() => {
  mailAnswers = [];
  vi.mocked(invoke).mockReset();
  vi.mocked(invoke).mockImplementation((command: string) => {
    if (command === "get_messages_page") {
      return new Promise((resolve) => mailAnswers.push(resolve));
    }
    return Promise.resolve(command === "get_job_board_preview" ? boardPreview() : null);
  });
});

async function answerMail(request: number, messages: MessageData[]): Promise<void> {
  await act(async () => mailAnswers[request](messages));
}

describe("the inbox above its archive", () => {
  /**
   * Given an inbox with an open message
   * When it is drawn
   * Then the list and the message keep a height of their own, whatever the archive below them takes
   */
  it("keeps the open message's height when the archive grows", async () => {
    const { container } = render(inbox(gameAt(1, [jobOffer(false)])));
    await answerMail(0, [jobOffer(false)]);

    const row = screen.getByTestId(`inbox-row-${OFFER_ID}`);
    const panes = [...container.querySelectorAll(".flex-1")].find((pane) => pane.contains(row));
    expect(panes).toHaveClass("min-h-72");
  });
});

describe("an inbox whose game changes from outside", () => {
  /**
   * Given an open job offer with what its board would ask
   * When a newer game comes in where the offer is answered, and the mail is still on its way
   * Then neither the preview nor the answer is offered any more
   */
  it("closes an offer that the newer game no longer holds open", async () => {
    const { rerender } = render(inbox(gameAt(1, [jobOffer(false)])));
    await answerMail(0, [jobOffer(false)]);
    expect(await screen.findByText(PREVIEW)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /Accept/ })).toBeInTheDocument();

    rerender(inbox(gameAt(2, [jobOffer(true)])));

    expect(screen.queryByText(PREVIEW)).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /Accept/ })).not.toBeInTheDocument();
  });

  /**
   * Given an inbox that has shown its mail
   * When a newer game comes in on the same day
   * Then the mail is fetched again and shown
   */
  it("fetches the mail again for a newer game of the same day", async () => {
    const { rerender } = render(inbox(gameAt(1, [])));
    await answerMail(0, []);

    rerender(inbox(gameAt(2, [])));
    expect(mailAnswers).toHaveLength(2);
    await answerMail(1, [jobOffer(false, { id: "job_offer_new", subject: "A second job" })]);

    expect(screen.getByText("A second job")).toBeInTheDocument();
  });

  /**
   * Given a newer game that came in before the older game's mail did
   * When the older mail arrives after the newer
   * Then the newer stays
   */
  it("drops an older game's mail that arrives late", async () => {
    const { rerender } = render(inbox(gameAt(1, [jobOffer(false)])));
    rerender(inbox(gameAt(2, [jobOffer(true)])));
    await answerMail(1, [jobOffer(true)]);

    await answerMail(0, [jobOffer(false)]);

    expect(screen.queryByRole("button", { name: /Accept/ })).not.toBeInTheDocument();
  });

  /**
   * Given a message the player opens while the inbox's first fetch is on its way
   * When the fetch, asked before the reading, answers with it unread
   * Then the message stays read
   */
  it("keeps a message read when a fetch asked before the reading comes in", async () => {
    const unread = jobOffer(false, { id: "m1", subject: "News for you", read: false });
    const read = { ...unread, read: true };
    vi.mocked(invoke).mockImplementation((command: string) => {
      if (command === "get_messages_page") {
        return new Promise((resolve) => mailAnswers.push(resolve));
      }
      return Promise.resolve(command === "mark_message_read" ? [read] : null);
    });
    render(inbox(gameAt(1, [unread])));
    const unreadView = () => screen.queryByRole("button", { name: /^Unread/ });
    expect(unreadView()).toHaveTextContent("1");

    await act(async () => fireEvent.click(screen.getByText("News for you")));
    await answerMail(0, [unread]);

    expect(unreadView()).not.toBeInTheDocument();
  });
});

/** The inbox as the dashboard draws it: from the game the store holds. */
function InboxOfTheStore() {
  const game = useGameStore((state) => state.gameState);
  return game && inbox(game);
}

function installCareer(careerToken: number, messages: MessageData[]): void {
  useGameStore.getState().setGameState({ ...gameAt(1, messages), career_token: careerToken });
}

describe("an inbox whose career is replaced from outside", () => {
  beforeEach(() => {
    useGameStore.getState().clearGame();
  });

  /**
   * Given a message being marked as read in one career
   * When another career is opened, and the answer for the first comes in after it
   * Then the inbox and the game both keep the second career's mail
   */
  it("drops the old career's answer", async () => {
    const old = jobOffer(false, { id: "old", subject: "Old career's news", read: false });
    const current = jobOffer(false, { id: "current", subject: "This career's news" });
    let answerReading: (messages: MessageData[]) => void = () => {};
    vi.mocked(invoke).mockImplementation((command: string) =>
      command === "mark_message_read"
        ? new Promise((resolve) => {
            answerReading = resolve;
          })
        : new Promise(() => {}),
    );
    installCareer(1, [old]);
    render(<InboxOfTheStore />);
    fireEvent.click(screen.getByText("Old career's news"));

    act(() => installCareer(2, [current]));
    await act(async () => answerReading([{ ...old, read: true }]));

    expect(screen.getByText("This career's news")).toBeInTheDocument();
    expect(screen.queryByText("Old career's news")).not.toBeInTheDocument();
    expect(useGameStore.getState().gameState?.messages.map((message) => message.id)).toEqual([
      "current",
    ]);
  });

  /**
   * Given a deletion waiting to be confirmed in one career
   * When another career is opened that holds an offer with the same id
   * Then nothing is left to confirm
   */
  it("forgets a deletion that waited to be confirmed", () => {
    installCareer(1, [jobOffer(false)]);
    render(<InboxOfTheStore />);
    fireEvent.click(screen.getByRole("button", { name: en.inbox.deleteMessage }));
    expect(screen.getByRole("dialog")).toBeInTheDocument();

    act(() => installCareer(2, [jobOffer(false)]));

    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });
});
