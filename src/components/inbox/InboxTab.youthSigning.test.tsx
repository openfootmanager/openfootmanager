import { fireEvent, render, screen } from "@testing-library/react";
import { invoke } from "@tauri-apps/api/core";
import { createInstance } from "i18next";
import { type JSX, useState } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import en from "../../i18n/locales/en.json";
import { formatMarketValue } from "../../lib/helpers";
import type { GameStateData, MessageData } from "../../store/gameStore";
import { createPlayer } from "../../test-utils/factories";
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

/** A game whose inbox holds a report on one prospect, who is at `teamId` or has no club yet. */
function gameWithReportOnProspect(teamId: string | null): GameStateData {
  const report: MessageData = {
    id: "youth-scout-1",
    subject: "Youth prospects found",
    body: "",
    sender: "Ann Scout",
    sender_role: "Scout",
    date: "2026-08-01",
    read: true,
    category: "ScoutReport",
    priority: "Normal",
    actions: [
      {
        id: "prospect:leo",
        label: "Leo Builder",
        action_type: {
          ChooseOption: {
            options: [{ id: "sign", label: "Sign to academy", description: "" }],
          },
        },
        resolved: teamId !== null,
      },
    ],
    context: {
      team_id: "team-1",
      player_id: null,
      fixture_id: null,
      youth_target_position: null,
      match_result: null,
      youth_prospects: [createPlayer({ id: "leo", full_name: "Leo Builder", team_id: teamId })],
    },
  };
  return { ...createGameState([]), messages: [report] };
}

/** The inbox with the game it was last given, as the dashboard keeps it. */
function Inbox(): JSX.Element {
  const [game, setGame] = useState(() => gameWithReportOnProspect(null));
  return <InboxTab gameState={game} onGameUpdate={setGame} initialMessageId="youth-scout-1" />;
}

beforeEach(() => {
  vi.mocked(invoke).mockReset();
});

describe("signing a prospect from an open youth report", () => {
  /**
   * Given an open youth report on a prospect whose value the club only knows as a range
   * When the manager signs him from it
   * Then his card shows his exact value: he is the club's own player now, on the same day
   */
  it("shows the exact value of a prospect signed from the open report", async () => {
    let game = gameWithReportOnProspect(null);
    let value: { from: number; to: number | null } = { from: 300_000, to: 500_000 };
    vi.mocked(invoke).mockImplementation(async (command: string) => {
      if (command === "resolve_message_action") {
        game = gameWithReportOnProspect("team-1");
        value = { from: 380_517, to: null };
        return { game, effect: null };
      }
      if (command === "get_messages_page") return game.messages;
      return command === "get_youth_prospect_values" ? { leo: value } : null;
    });
    render(<Inbox />);
    await screen.findByText(`Market Value: ${formatMarketValue(300_000, 500_000)}`);

    fireEvent.click(screen.getByRole("button", { name: "Sign to academy" }));

    expect(
      await screen.findByText(`Market Value: ${formatMarketValue(380_517, null)}`),
    ).toBeInTheDocument();
  });
});
