import { act, render, screen, waitFor, within } from "@testing-library/react";
import { createInstance } from "i18next";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";

import en from "../../i18n/locales/en.json";
import { formatVal } from "../../lib/helpers";
import type { MessageData } from "../../store/gameStore";
import type { BoardPreview } from "../../store/generated/BoardPreview";
import type { PotentialOpinion } from "../../store/generated/PotentialOpinion";
import { boardPreview, midSeasonBoardPreview } from "../../test-utils/boardPreview";
import { createPlayer } from "../../test-utils/factories";
import InboxMessageDetailPane from "./InboxMessageDetailPane";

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

/** A youth report from Ann Scout naming two prospects. */
const youthReport: MessageData = {
  id: "youth-scout-1",
  subject: "Youth prospects found",
  body: "",
  sender: "Ann Scout",
  sender_role: "Scout",
  date: "2026-09-01",
  read: true,
  category: "ScoutReport",
  priority: "Normal",
  actions: [],
  context: {
    team_id: "team-1",
    player_id: null,
    fixture_id: null,
    youth_target_position: null,
    match_result: null,
    youth_prospects: [
      createPlayer({ id: "judged", full_name: "Leo Builder", team_id: null }),
      createPlayer({ id: "unjudged", full_name: "Rui Prospect", team_id: null }),
    ],
  },
};

const annsOpinion: PotentialOpinion = {
  low: 76,
  high: 84,
  band: "A",
  certainty: "fairly_sure",
  source: { kind: "scout", scout_name: "Ann Scout", scouted_on: "2026-09-01", current: true },
  wonderkid: false,
};

beforeEach(() => {
  vi.mocked(invoke).mockReset();
});

describe("the youth report's opinions of its prospects", () => {
  /**
   * Given a youth report saved with the context names the backend has always written
   * When the report is open
   * Then its position, region and objective badges show the translated stored values.
   */
  it("reads an old report's stored context names", () => {
    const oldReport: MessageData = {
      ...youthReport,
      context: {
        ...youthReport.context,
        youth_target_position: "Goalkeeper",
        youth_search_region: "International",
        youth_search_objective: "ReadySoon",
      },
    };

    render(
      <InboxMessageDetailPane
        effectFeedback={null}
        currentTeamId="team-1"
        currentTeamName="Test FC"
        language="en"
        knowledgeRevision="r1"
        gameRevision={0}
        competitions={undefined}
        selectedMessage={oldReport}
        isActionInFlight={false}
        actionError={null}
        onAction={vi.fn()}
        onCloseSelectedMessage={vi.fn()}
        onRequestDelete={vi.fn()}
        onScoutPlayerClick={vi.fn()}
      />,
    );

    expect(screen.getByText("Goalkeeper")).toBeInTheDocument();
    expect(screen.getByText("International")).toBeInTheDocument();
    expect(screen.getByText("Ready soon")).toBeInTheDocument();
  });

  /**
   * Given a youth report on two prospects, one 16 today to the backend, the other with a birth date
   *       it could not read
   * When the report is open
   * Then each card shows what came for that prospect: 16, and no number
   */
  it("shows each prospect's age as the backend sends it", () => {
    const report = {
      ...youthReport,
      context: { ...youthReport.context, youth_prospect_ages: { judged: 16 } },
    } as MessageData;

    render(pane(report));

    expect(screen.getByText("Age 16")).toBeInTheDocument();
    expect(screen.getByText("Age NaN")).toBeInTheDocument();
  });

  /**
   * Given a youth report whose scout judged one of its two prospects 76-84, as the backend holds
   * When the report is open
   * Then the judged prospect's card shows her opinion, asked of the backend for this report, and
   *      the other prospect's shows none
   */
  it("shows the opinion the backend gives of each prospect", async () => {
    vi.mocked(invoke).mockImplementation(async (command: string) =>
      command === "get_youth_prospect_opinions" ? { judged: annsOpinion } : null,
    );

    render(
      <InboxMessageDetailPane
        effectFeedback={null}
        currentTeamId="team-1"
        currentTeamName="Test FC"
        language="en"
        knowledgeRevision="r1"
        gameRevision={0}
        competitions={undefined}
        selectedMessage={youthReport}
        isActionInFlight={false}
        actionError={null}
        onAction={vi.fn()}
        onCloseSelectedMessage={vi.fn()}
        onRequestDelete={vi.fn()}
        onScoutPlayerClick={vi.fn()}
      />,
    );

    const opinion = await screen.findByRole("region", { name: "Scout's opinion" });
    expect(within(opinion).getByText("Potential 76–84")).toBeInTheDocument();
    expect(screen.getAllByRole("region", { name: "Scout's opinion" })).toHaveLength(1);
    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith("get_youth_prospect_opinions", {
        messageId: "youth-scout-1",
      }),
    );
  });

  /**
   * Given a youth report on two prospects, one of whom the backend says is worth 300K to 500K
   * When the report is open
   * Then his card shows that range, asked of the backend for this report, and the other shows no
   *      value
   */
  it("shows the value range the backend gives of each prospect", async () => {
    vi.mocked(invoke).mockImplementation(async (command: string) =>
      command === "get_youth_prospect_values" ? { judged: { from: 300_000, to: 500_000 } } : null,
    );

    render(
      <InboxMessageDetailPane
        effectFeedback={null}
        currentTeamId="team-1"
        currentTeamName="Test FC"
        language="en"
        knowledgeRevision="r1"
        gameRevision={0}
        competitions={undefined}
        selectedMessage={youthReport}
        isActionInFlight={false}
        actionError={null}
        onAction={vi.fn()}
        onCloseSelectedMessage={vi.fn()}
        onRequestDelete={vi.fn()}
        onScoutPlayerClick={vi.fn()}
      />,
    );

    const range = `${formatVal(300_000)}–${formatVal(500_000)}`;
    expect(await screen.findByText(`Market Value: ${range}`)).toBeInTheDocument();
    expect(screen.getAllByText(/Market Value/)).toHaveLength(1);
    expect(invoke).toHaveBeenCalledWith("get_youth_prospect_values", {
      messageId: "youth-scout-1",
    });
  });
});

/** A job at Northbridge, still to be answered: accept or decline. */
const jobOffer: MessageData = {
  id: "job_offer_team-2_2026-09-01",
  subject: "Northbridge want you",
  body: "The job is yours if you want it.",
  sender: "Northbridge",
  sender_role: "Board",
  date: "2026-09-01",
  read: true,
  category: "JobOffer",
  priority: "Normal",
  actions: [
    {
      id: "respond",
      label: "Respond",
      action_type: {
        ChooseOption: {
          options: [
            { id: "accept", label: "Accept the position", description: "Take the job" },
            { id: "decline", label: "Decline the offer", description: "Stay where you are" },
          ],
        },
      },
      resolved: false,
    },
  ],
  context: { team_id: "team-2", player_id: null, fixture_id: null, match_result: null },
};

const PREVIEW = "What the board would ask of you";

/** The backend's answer about a club's board, and nothing for any other command. */
function answerBoardPreview(answer: () => Promise<BoardPreview | null>) {
  vi.mocked(invoke).mockImplementation(async (command: string) =>
    command === "get_job_board_preview" ? answer() : null,
  );
}

function pane(message: MessageData, gameRevision = 0) {
  return (
    <InboxMessageDetailPane
      effectFeedback={null}
      currentTeamId="team-1"
      currentTeamName="Test FC"
      language="en"
      knowledgeRevision="r1"
      gameRevision={gameRevision}
      competitions={undefined}
      selectedMessage={message}
      isActionInFlight={false}
      actionError={null}
      onAction={vi.fn()}
      onCloseSelectedMessage={vi.fn()}
      onRequestDelete={vi.fn()}
      onScoutPlayerClick={vi.fn()}
    />
  );
}

/** Lets a request that has been answered, or has failed, reach the screen. */
const settle = () => act(async () => {});

describe("what a job offer's board would ask", () => {
  /**
   * Given a job offer still to be answered, from a club whose board would set a target
   * When it is open
   * Then what that board would ask is shown under its own heading, above the choice to accept,
   *      asked of the backend for the club that made the offer
   */
  it("is shown before the choice to accept", async () => {
    answerBoardPreview(async () => boardPreview());

    render(pane(jobOffer));

    const preview = await screen.findByRole("region", { name: PREVIEW });
    expect(within(preview).getByRole("heading", { level: 4, name: PREVIEW })).toBeInTheDocument();
    expect(
      within(preview).getByRole("heading", { level: 5, name: "League target" }),
    ).toBeInTheDocument();
    expect(preview).toHaveTextContent("Target: 5th or better, or 52 points");
    const accept = screen.getByRole("button", { name: /Accept the position/ });
    expect(preview.compareDocumentPosition(accept)).toBe(Node.DOCUMENT_POSITION_FOLLOWING);
    expect(invoke).toHaveBeenCalledWith("get_job_board_preview", { teamId: "team-2" });
  });

  /**
   * Given an offer from a club whose league season is under way
   * When it is open
   * Then its board would ask for points from the matches left
   */
  it("asks for points from the matches left in mid-season", async () => {
    answerBoardPreview(async () => midSeasonBoardPreview());

    render(pane(jobOffer));

    expect(
      await screen.findByText("Target: 21 points from the 18 matches left"),
    ).toBeInTheDocument();
  });

  /**
   * Given an offer from a club whose board would set no target, one whose preview can't be read,
   *       and one not answered yet
   * When each is open
   * Then there is no preview and no empty card, and the offer can still be accepted
   */
  it.each([
    ["no target", async () => null],
    ["a failure", async () => Promise.reject("be.error.noActiveGameSession")],
    ["no answer yet", () => new Promise<null>(() => {})],
  ])("is left out with %s", async (_, answer) => {
    vi.spyOn(console, "error").mockImplementation(() => {});
    answerBoardPreview(answer);

    render(pane(jobOffer));
    await settle();

    expect(invoke).toHaveBeenCalledWith("get_job_board_preview", { teamId: "team-2" });
    expect(screen.queryByRole("region", { name: PREVIEW })).toBeNull();
    expect(screen.queryByText(PREVIEW)).toBeNull();
    expect(screen.getByRole("button", { name: /Accept the position/ })).toBeEnabled();
    vi.mocked(console.error).mockRestore();
  });

  /**
   * Given an offer already answered, and a message that is no job offer but has a choice and a club
   * When each is open
   * Then no board is asked about
   */
  it.each([
    [
      "an answered offer",
      { ...jobOffer, actions: jobOffer.actions.map((action) => ({ ...action, resolved: true })) },
    ],
    ["another message", { ...jobOffer, id: "board_request_team-2" }],
  ])("is not asked for %s", async (_, message) => {
    answerBoardPreview(async () => boardPreview());

    render(pane(message));
    await settle();

    expect(invoke).not.toHaveBeenCalledWith("get_job_board_preview", expect.anything());
    expect(screen.queryByText(PREVIEW)).toBeNull();
  });

  /**
   * Given an open offer whose board's request is on the screen
   * When the game changes on the same day, and the board would now ask for something else
   * Then the board is asked again, and the old target is never shown beside the new game
   */
  it("is asked again when the game changes", async () => {
    answerBoardPreview(async () => boardPreview());
    const { rerender } = render(pane(jobOffer, 7));
    await screen.findByText("Target: 5th or better, or 52 points");
    answerBoardPreview(async () => boardPreview({ position_target: 4, points_floor: 55 }));

    rerender(pane(jobOffer, 8));

    expect(screen.queryByText("Target: 5th or better, or 52 points")).toBeNull();
    expect(await screen.findByText("Target: 4th or better, or 55 points")).toBeInTheDocument();
  });
});

describe("an open message in a small window", () => {
  const scrollArea = () => {
    const area = screen
      .getByRole("heading", { name: jobOffer.subject })
      .closest(".overflow-y-auto");
    if (!(area instanceof HTMLElement)) throw new Error("the subject is outside the scroll area");
    return area;
  };

  /**
   * Given a job offer whose heading alone could fill the smallest window
   * When it is open
   * Then its heading scrolls together with the answers, so they can always be reached
   */
  it("scrolls its heading together with the answers", async () => {
    answerBoardPreview(async () => null);

    render(pane(jobOffer));
    await settle();

    expect(
      within(scrollArea()).getByRole("button", { name: /Accept the position/ }),
    ).toBeInTheDocument();
  });

  /**
   * Given an open message scrolled down to its answers
   * When another message is opened
   * Then the new one starts at its heading
   */
  it("starts another message at its heading", async () => {
    answerBoardPreview(async () => null);
    const { rerender } = render(pane(jobOffer));
    await settle();
    scrollArea().scrollTop = 120;

    rerender(pane({ ...jobOffer, id: "job_offer_team-3" }));
    await settle();

    expect(scrollArea().scrollTop).toBe(0);
  });
});
