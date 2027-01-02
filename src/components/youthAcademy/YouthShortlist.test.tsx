import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { createInstance } from "i18next";
import { beforeEach, describe, expect, it, vi } from "vitest";

import en from "../../i18n/locales/en.json";
import type { GameStateData, MessageData } from "../../store/gameStore";
import type { PotentialOpinion } from "../../store/generated/PotentialOpinion";
import { useSettingsStore } from "../../store/settingsStore";
import { createPlayer } from "../../test-utils/factories";
import YouthShortlist from "./YouthShortlist";

const invokeMock = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));
vi.mock("../../hooks/usePositionGroups", async () => {
  const { cannedPositionsModule } = await import("../../test-utils/positionTable");
  return cannedPositionsModule();
});
const translations = createInstance();
await translations.init({
  lng: "en",
  resources: { en: { translation: en } },
  interpolation: { escapeValue: false },
});
const t = translations.t.bind(translations);
vi.mock("react-i18next", async (importOriginal) => ({
  ...(await importOriginal<typeof import("react-i18next")>()),
  useTranslation: () => ({ t, i18n: translations }),
}));

/** A message about these youngsters; those in `decided` have been answered for. */
function report(id: string, date: string, names: string[], decided: string[] = []): MessageData {
  return {
    id,
    sender: "Ann Scout",
    date,
    actions: names.map((name) => ({
      id: `prospect:${name}`,
      label: name,
      action_type: { ChooseOption: { options: [] } },
      resolved: decided.includes(name),
    })),
    context: {
      youth_prospect_ages: Object.fromEntries(names.map((name) => [name, 16])),
      youth_prospects: names.map((name) =>
        createPlayer({
          id: name,
          full_name: name,
          team_id: null,
          ovr: 63,
          potential: 91,
          wage: 2_380,
          market_value: 412_345,
        }),
      ),
    },
  } as unknown as MessageData;
}

const OPINION: PotentialOpinion = {
  low: 76,
  high: 84,
  band: "A",
  certainty: "fairly_sure",
  source: { kind: "scout", scout_name: "Ann Scout", scouted_on: "2026-09-01", current: true },
  wonderkid: false,
};

const OPINION_WORDS = en.playerProfile.potentialOpinion.bandA;

const after = { messages: [] } as unknown as GameStateData;

function renderList(messages: MessageData[]) {
  const onGameUpdate = vi.fn();
  const gameState = {
    messages,
    manager: { team_id: "bari" },
    clock: { current_date: "2026-09-10" },
  } as unknown as GameStateData;
  render(<YouthShortlist gameState={gameState} onGameUpdate={onGameUpdate} />);
  return onGameUpdate;
}

function setListView(view: "table" | "cards") {
  useSettingsStore.setState({
    settings: { ...useSettingsStore.getState().settings, list_view: view },
  });
}

describe("YouthShortlist", () => {
  beforeEach(() => {
    setListView("table");
    invokeMock.mockReset();
    invokeMock.mockImplementation(async (command: string) =>
      command === "get_youth_prospect_opinions" ? { Rossi: OPINION } : { game: after },
    );
  });

  /**
   * Given two youngsters put on the shortlist and one already signed from it
   * When the academy lists the shortlist
   * Then it shows the two still to decide about, the latest first, with the scout's opinion.
   */
  it("lists those still to be decided about, the latest report first", async () => {
    renderList([
      report("youth-shortlist-1", "2026-07-01", ["Bianchi"]),
      report("youth-shortlist-2", "2026-09-01", ["Rossi"]),
      report("youth-shortlist-3", "2026-09-02", ["Verdi"], ["Verdi"]),
    ]);

    const rows = screen.getAllByRole("row").slice(1);
    expect(rows).toHaveLength(2);
    expect(rows[0]).toHaveTextContent("Rossi");
    expect(rows[1]).toHaveTextContent("Bianchi");
    expect(await within(rows[0]).findByText("Potential 76–84")).toBeInTheDocument();
    expect(rows[0]).toHaveTextContent(OPINION_WORDS);
    expect(rows[0]).not.toHaveTextContent(en.playerProfile.scoutReportOutOfDate);
    expect(rows[0]).toHaveTextContent(/Ann Scout/);
    expect(within(rows[0]).getByText("16")).toBeInTheDocument();
    expect(rows[0]).not.toHaveTextContent("91");
  });

  /**
   * Given a youngster whose record carries an exact wage and value
   * When the list is shown
   * Then it says the ranges the backend gives of both, and neither exact figure.
   */
  it("shows his wage and value as ranges only", async () => {
    invokeMock.mockImplementation(async (command: string) => {
      if (command === "get_youth_prospect_wages") return { Rossi: { from: 2_000, to: 3_000 } };
      if (command === "get_youth_prospect_values") return { Rossi: { from: 300_000, to: 500_000 } };
      return {};
    });
    renderList([report("youth-shortlist-2", "2026-09-01", ["Rossi"])]);

    expect(await screen.findAllByText(/2,000–.*3,000/)).not.toHaveLength(0);
    expect(await screen.findAllByText(/300K–.*500K/)).not.toHaveLength(0);
    expect(screen.getByRole("table")).not.toHaveTextContent(/2,380|2\.4K|412/);
  });

  /**
   * Given a youngster whose report is from before the last season end
   * When the list is shown
   * Then the scout's opinion is marked as out of date, as in his letter.
   */
  it("says when the scout's report is out of date", async () => {
    invokeMock.mockResolvedValue({
      Rossi: { ...OPINION, source: { ...OPINION.source, current: false } },
    });
    renderList([report("youth-shortlist-2", "2026-09-01", ["Rossi"])]);

    expect(await screen.findByText(t("playerProfile.scoutReportOutOfDate"))).toBeInTheDocument();
  });

  /**
   * Given two youngsters, each in his own letter
   * When the list is shown, the folded columns included
   * Then the backend is asked once a letter for the opinion, the wage and the value.
   */
  it("asks for each figure once a letter", async () => {
    renderList([
      report("youth-shortlist-1", "2026-07-01", ["Bianchi"]),
      report("youth-shortlist-2", "2026-09-01", ["Rossi"]),
    ]);

    await screen.findByText("Potential 76–84");
    const asked = invokeMock.mock.calls.map(([command, args]) => `${command} ${args.messageId}`);
    expect(asked.sort()).toEqual(
      ["opinions", "values", "wages"].flatMap((figure) => [
        `get_youth_prospect_${figure} youth-shortlist-1`,
        `get_youth_prospect_${figure} youth-shortlist-2`,
      ]),
    );
  });

  /**
   * Given the lists of the game set to cards
   * When the shortlist is shown
   * Then the youngster is a card with the same figures, and can be answered for from it.
   */
  it("shows cards when the lists are set to cards", async () => {
    setListView("cards");
    invokeMock.mockImplementation(async (command: string) => {
      if (command === "get_youth_prospect_opinions") return { Rossi: OPINION };
      if (command === "get_youth_prospect_wages") return { Rossi: { from: 2_000, to: 3_000 } };
      if (command === "get_youth_prospect_values") return { Rossi: { from: 300_000, to: 500_000 } };
      return { game: after };
    });
    const onGameUpdate = renderList([report("youth-shortlist-2", "2026-09-01", ["Rossi"])]);

    expect(screen.queryByRole("table")).not.toBeInTheDocument();
    const card = screen.getByRole("listitem");
    expect(await within(card).findByText("Potential 76–84")).toBeInTheDocument();
    expect(card).toHaveTextContent(/2,000–.*3,000/);
    expect(card).toHaveTextContent(/300K–.*500K/);
    expect(card).toHaveTextContent(/Ann Scout/);
    expect(card).not.toHaveTextContent(/63|91/);

    fireEvent.click(within(card).getByRole("button", { name: "Sign to academy: Rossi" }));
    await waitFor(() => expect(onGameUpdate).toHaveBeenCalledWith(after));
  });

  /**
   * Given the lists of the game set to cards, and nobody on the shortlist
   * When the academy is opened
   * Then the list says so.
   */
  it("says in cards too that nobody is on the shortlist", () => {
    setListView("cards");
    renderList([]);
    expect(screen.getByText("No youngsters on your shortlist.")).toBeInTheDocument();
  });

  /**
   * Given a youngster in the list
   * When his letter is answered in the inbox and the game comes back with it answered
   * Then he leaves the list without the page being opened again.
   */
  it("drops a youngster answered for in the inbox", () => {
    const game = (decided: string[]) =>
      ({
        messages: [report("youth-shortlist-2", "2026-09-01", ["Rossi"], decided)],
        manager: { team_id: "bari" },
        clock: { current_date: "2026-09-10" },
      }) as unknown as GameStateData;
    const { rerender } = render(<YouthShortlist gameState={game([])} onGameUpdate={vi.fn()} />);
    expect(screen.getByRole("table")).toHaveTextContent("Rossi");

    rerender(<YouthShortlist gameState={game(["Rossi"])} onGameUpdate={vi.fn()} />);

    expect(screen.queryByText("Rossi")).not.toBeInTheDocument();
  });

  /**
   * Given a scout's report still to answer, and one youngster put on the shortlist
   * When the academy lists the shortlist
   * Then only the one put there is in it: the scout's other proposals stay in the inbox.
   */
  it("leaves out the youngsters a scout has only proposed", () => {
    renderList([
      report("youth-scout-2", "2026-09-01", ["Rossi", "Verdi"]),
      report("youth-shortlist-1", "2026-07-01", ["Bianchi"]),
    ]);

    expect(screen.getAllByRole("row").slice(1)).toHaveLength(1);
    expect(screen.getByRole("table")).toHaveTextContent("Bianchi");
    expect(screen.getByRole("table")).not.toHaveTextContent("Rossi");
  });

  /**
   * Given a youngster in the list
   * When the manager signs him, or discards him
   * Then the message that brought him is answered so, and the screen gets the new game.
   */
  it.each([
    ["Sign to academy", "sign"],
    ["Discard", "discard"],
  ])("answers his message when %s is pressed", async (label, optionId) => {
    const onGameUpdate = renderList([report("youth-shortlist-2", "2026-09-01", ["Rossi"])]);
    fireEvent.click(screen.getByRole("button", { name: `${label}: Rossi` }));

    await waitFor(() => expect(onGameUpdate).toHaveBeenCalledWith(after));
    expect(invokeMock).toHaveBeenCalledWith(
      "resolve_message_action",
      expect.objectContaining({
        messageId: "youth-shortlist-2",
        actionId: "prospect:Rossi",
        optionId,
      }),
    );
  });

  /**
   * Given a refusal from the backend
   * When the manager signs a youngster
   * Then the reason is shown and he stays in the list.
   */
  it("says why a youngster could not be signed", async () => {
    invokeMock.mockImplementation(async (command: string) => {
      if (command === "resolve_message_action") throw "be.error.noActiveGameSession";
      return {};
    });
    const onGameUpdate = renderList([report("youth-shortlist-2", "2026-09-01", ["Rossi"])]);
    fireEvent.click(screen.getByRole("button", { name: "Sign to academy: Rossi" }));

    expect(await screen.findByRole("alert")).not.toBeEmptyDOMElement();
    expect(onGameUpdate).not.toHaveBeenCalled();
    expect(screen.getByRole("button", { name: "Sign to academy: Rossi" })).toBeEnabled();
  });

  /**
   * Given nobody on the shortlist
   * When the academy is opened
   * Then the list says so.
   */
  it("says when there is nobody on the shortlist", () => {
    renderList([]);
    expect(screen.getByText("No youngsters on your shortlist.")).toBeInTheDocument();
  });
});
