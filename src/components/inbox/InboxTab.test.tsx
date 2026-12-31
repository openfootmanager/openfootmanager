import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { i18nReady } from "../../i18n";
import { invoke } from "@tauri-apps/api/core";
import { beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import i18n from "../../i18n";

import type { GameStateData, MessageAction, MessageData, PlayerData } from "../../store/gameStore";
import { useSettingsStore } from "../../store/settingsStore";
import InboxTab from "./InboxTab";
import { createSeasonContext } from "../../test-utils/factories";

const mockTranslationState = vi.hoisted(() => ({
  language: "en",
  translations: {
    en: {
      "common.age": "Age",
      "common.cancel": "Cancel",
      "inbox.chooseResponseOutcomeVaries": "Choose your response — outcome varies",
      "inbox.deleteMessage": "Delete message",
      "inbox.effectOutcomeLabel": "Outcome",
      "inbox.markAsRead": "Mark as read",
      "inbox.openMessage": "Open message",
      "inbox.responded": "Response sent",
      "inbox.youthProspectSigned": "Signed to academy",
      "finances.marketValue": "Market Value",
      "finances.perYearSuffix": "/yr",
      "finances.perWeekSuffix": "/wk",
      "finances.wagePerYear": "Wage/yr",
      "finances.wagePerWeek": "Wage/wk",
      "playerProfile.contractInfo": "Contract",
      "scouting.youthTargetLabel": "Youth target",
      "scouting.youthAnyPosition": "Any position",
      "scouting.regionDomestic": "Domestic",
      "scouting.objectiveBalanced": "Balanced",
      "common.positions.LeftBack": "Left Back",
      "common.positions.Defender": "Defender",
      "common.positions.Forward": "Forward",
      "common.positions.Midfielder": "Midfielder",
      "squad.viewProfile": "View profile",
      "inbox.sortByDate": "Sort messages by date",
      "inbox.sortLabel": "Sort",
      "inbox.sortNewest": "Newest first",
      "inbox.sortOldest": "Oldest first",
      "jobs.switchConfirmAccept": "Accept new role",
      "jobs.switchConfirmTitle": "Leave your current club?",
      "youthAcademy.growth": "Growth",
      "youthAcademy.ovr": "OVR",
      "youthAcademy.potential": "Potential",
      "common.ratingTier.S": "S",
      "common.ratingTier.A": "A",
      "common.ratingTier.B": "B",
    },
    "pt-BR": {
      "inbox.effectOutcomeLabel": "Desfecho",
    },
  } as Record<string, Record<string, string>>,
}));

vi.mock("../../hooks/useRatingTiers", async () => {
  const { cannedRatingTiersModule } = await import("../../test-utils/ratingTiers");
  return cannedRatingTiersModule();
});

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(),
}));

// What a job offer's board would ask is the message pane's own test; here it would take the answers
// queued for the commands the tab itself sends.
vi.mock("../../services/boardService", () => ({
  getJobBoardPreview: async () => null,
}));

vi.mock("react-i18next", async (importOriginal) => {
  const actual = await importOriginal<typeof import("react-i18next")>();
  const mockI18n = {
    get language(): string {
      return mockTranslationState.language;
    },
    async changeLanguage(language: string): Promise<string> {
      mockTranslationState.language = language;
      return language;
    },
  };

  return {
    ...actual,
    useTranslation: () => ({
      t: (key: string, value?: unknown) => {
        const resolved = mockTranslationState.translations[mockTranslationState.language]?.[key];

        if (resolved) {
          return resolved;
        }

        if (typeof value === "string") {
          return value;
        }

        return key;
      },
      i18n: mockI18n,
    }),
  };
});

const mockedInvoke = vi.mocked(invoke);

beforeAll(function defineMatchMedia(): void {
  Object.defineProperty(window, "matchMedia", {
    writable: true,
    value: vi.fn().mockImplementation((query: string) => ({
      matches: false,
      media: query,
      onchange: null,
      addListener: vi.fn(),
      removeListener: vi.fn(),
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
      dispatchEvent: vi.fn(),
    })),
  });

  i18n.addResourceBundle(
    "en",
    "translation",
    {
      "test.effectFeedback": "Resolved morale {{delta}}",
      "be.msg.delegatedRenewals.subject": "Assistant Report — Contract Renewals",
      "be.msg.delegatedRenewals.body":
        "Boss, I went through our renewal list at {{team}}. {{successes}} completed, {{stalled}} still pending, {{failures}} failed.",
      "be.msg.delegatedRenewals.case.successful":
        "Completed: {{player}} agreed to {{years}} year(s) on {{wage}}/wk.",
      "be.msg.delegatedRenewals.case.stalled": "Still difficult: {{player}} — {{detail}}",
      "be.msg.delegatedRenewals.case.failed": "Failed: {{player}} — {{detail}}",
      "be.msg.delegatedRenewals.notes.beyondLimits":
        "Their camp want around {{wage}}/wk for {{years}} years, which is beyond the delegation limits.",
      "be.msg.delegatedRenewals.notes.boardWagePolicy":
        "Board wage policy blocks this renewal. Keep annual wages near {{budget}} while we recover.",
      "be.msg.delegatedRenewals.notes.relationshipBlocked":
        "They are not willing to commit through me under the current relationship and contract situation.",
      "be.msg.youthRecruitmentReport.subject": "Scout Report — Youth Recruitment",
      "be.msg.youthRecruitmentReport.bodyAny":
        "{{scout}} has completed the latest youth recruitment search for {{team}}. I found {{count}} prospects in the {{regionLabel}} market with a {{objectiveLabel}} profile.\n\nReview the attached cards and decide who should join the academy.",
      "be.msg.youthRecruitmentReport.bodyTargeted":
        "{{scout}} has completed the latest youth recruitment search for {{team}}. I found {{count}} prospects in the {{regionLabel}} market with a {{objectiveLabel}} profile, focused on {{targetLabel}}.\n\nReview the attached cards and decide who should join the academy.",
      "be.msg.youthRecruitment.option.sign.label": "Sign to academy",
      "be.msg.youthRecruitment.option.sign.description":
        "Offer this prospect a youth contract and add them to the academy.",
      "be.msg.youthRecruitment.option.shortlist.label": "Shortlist",
      "be.msg.youthRecruitment.option.shortlist.description":
        "Keep this prospect under consideration and move them into a separate shortlist message.",
      "be.msg.youthRecruitment.option.discard.label": "Discard",
      "be.msg.youthRecruitment.option.discard.description":
        "Pass on this prospect and remove them from the report.",
    },
    true,
    true,
  );

  i18n.addResourceBundle(
    "de",
    "translation",
    {
      "be.msg.delegatedRenewals.case.successful":
        "Completed: {{player}} agreed to {{years}} year(s) on {{wage}}/wk.",
      "be.msg.delegatedRenewals.case.failed": "Failed: {{player}} — {{detail}}",
      "be.msg.delegatedRenewals.notes.boardWagePolicy":
        "Board wage policy blocks this renewal. Keep annual wages near {{budget}} while we recover.",
    },
    true,
    true,
  );
});

beforeEach(function resetMocks(): void {
  mockedInvoke.mockReset();
  useSettingsStore.setState({
    settings: {
      ...useSettingsStore.getState().settings,
      currency: "EUR",
      language: "en",
    },
    currency: { code: "EUR", symbol: "€", exchange_rate: 1 },
  });
});

function createMessage(overrides: Partial<MessageData> = {}): MessageData {
  return {
    id: "m1",
    subject: "Test Message",
    body: "Test Body",
    sender: "Sender",
    sender_role: "Role",
    date: "2025-01-01",
    read: false,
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
    ...overrides,
  };
}

function createGameState(messages: MessageData[]): GameStateData {
  return {
    season_context: createSeasonContext(),
    clock: {
      current_date: "2025-01-01",
      start_date: "2025-01-01",
    },
    manager: {
      display_name: "John Doe",
      id: "manager-1",
      first_name: "John",
      last_name: "Doe",
      date_of_birth: "1980-01-01",
      nationality: "BR",
      reputation: 50,
      satisfaction: 50,
      fan_approval: 50,
      team_id: "t1",
      career_stats: {
        matches_managed: 0,
        wins: 0,
        draws: 0,
        losses: 0,
        trophies: 0,
        best_finish: null,
      },
      career_history: [],
    },
    teams: [],
    players: [],
    staff: [],
    messages,
    news: [],
    league: null,
    scouting_assignments: [],
    board_objectives: [],
  };
}

function createProspect(overrides: Partial<PlayerData> = {}) {
  return {
    id: "prospect-1",
    match_name: "R. Prospect",
    full_name: "Rui Prospect",
    date_of_birth: "2009-03-20",
    nationality: "BR",
    football_nation: "BR",
    position: "Defender",
    natural_position: "Defender",
    alternate_positions: [],
    footedness: "Right",
    weak_foot: 3,
    training_focus: null,
    attributes: {
      pace: 10,
      stamina: 10,
      strength: 10,
      agility: 10,
      passing: 10,
      shooting: 10,
      tackling: 10,
      dribbling: 10,
      defending: 10,
      positioning: 10,
      vision: 10,
      decisions: 10,
      composure: 10,
      aggression: 10,
      teamwork: 10,
      leadership: 10,
      handling: 10,
      reflexes: 10,
      aerial: 10,
    },
    condition: 88,
    morale: 74,
    injury: null,
    team_id: null,
    squad_role: "Youth" as const,
    contract_end: "2028-06-30",
    wage: 950,
    market_value: 180000,
    stats: {
      appearances: 0,
      goals: 0,
      assists: 0,
      clean_sheets: 0,
      yellow_cards: 0,
      red_cards: 0,
      avg_rating: 0,
      minutes_played: 0,
    },
    career: [],
    retired: false,
    transfer_listed: false,
    loan_listed: false,
    transfer_offers: [],
    traits: [],
    ovr: 63,
    potential: 72,
    ...overrides,
  };
}

async function renderInboxTab(options: {
  gameState: GameStateData;
  initialMessageId?: string | null;
  onGameUpdate?: (state: GameStateData) => void;
  onNavigate?: (tab: string, context?: { messageId?: string }) => void;
}): Promise<void> {
  // Prime the self-fetch so InboxTab's useEffect gets the same messages as
  // gameState rather than an undefined result (which would fall back fine, but
  // any test that uses mockResolvedValue for a mutation would accidentally
  // serve those mutation results to get_messages_page too).
  mockedInvoke.mockResolvedValueOnce(options.gameState.messages ?? []);

  await act(async () => {
    render(
      <InboxTab
        gameState={options.gameState}
        initialMessageId={options.initialMessageId}
        onGameUpdate={options.onGameUpdate ?? vi.fn()}
        onNavigate={options.onNavigate}
      />,
    );
  });
}

describe("InboxTab", (): void => {
  it("renders each message exactly once in the list", async (): Promise<void> => {
    const gameState = createGameState([
      createMessage({ id: "m1", subject: "Test Message 1" }),
      createMessage({ id: "m2", subject: "Test Message 2" }),
      createMessage({ id: "m3", subject: "Test Message 3" }),
    ]);

    await renderInboxTab({ gameState });

    expect(screen.getAllByText(/Test Message \d/)).toHaveLength(3);
  });

  it("marks an unread message as read when selected", async (): Promise<void> => {
    const updatedMessages = [createMessage({ id: "m1", read: true })];
    const onGameUpdate = vi.fn();

    mockedInvoke.mockResolvedValue(updatedMessages);

    await renderInboxTab({
      gameState: createGameState([createMessage({ id: "m1" })]),
      onGameUpdate,
    });

    fireEvent.click(screen.getByText("Test Message"));

    await waitFor((): void => {
      expect(mockedInvoke).toHaveBeenCalledWith("mark_message_read", {
        careerToken: 0,
        messageId: "m1",
      });
    });

    // Mutations update local fetchedMessages state, not gameState.
    expect(onGameUpdate).not.toHaveBeenCalled();
  });

  it("sorts messages by date when the sort order changes", async (): Promise<void> => {
    await renderInboxTab({
      gameState: createGameState([
        createMessage({
          id: "m1",
          subject: "Newest Message",
          date: "2025-01-03",
          read: true,
        }),
        createMessage({
          id: "m2",
          subject: "Oldest Message",
          date: "2025-01-01",
          read: true,
        }),
        createMessage({
          id: "m3",
          subject: "Middle Message",
          date: "2025-01-02",
          read: true,
        }),
      ]),
    });

    let rows = screen.getAllByTestId(/inbox-row-/);
    expect(within(rows[0]).getByText("Newest Message")).toBeInTheDocument();
    expect(within(rows[1]).getByText("Middle Message")).toBeInTheDocument();
    expect(within(rows[2]).getByText("Oldest Message")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("combobox", { name: "Sort messages by date" }));
    fireEvent.click(screen.getByRole("option", { name: "Oldest first" }));

    rows = screen.getAllByTestId(/inbox-row-/);
    expect(within(rows[0]).getByText("Oldest Message")).toBeInTheDocument();
    expect(within(rows[1]).getByText("Middle Message")).toBeInTheDocument();
    expect(within(rows[2]).getByText("Newest Message")).toBeInTheDocument();
  });

  it("confirms before deleting a single message", async (): Promise<void> => {
    const onGameUpdate = vi.fn();
    const updatedMessages: ReturnType<typeof createMessage>[] = [];

    mockedInvoke.mockResolvedValue(updatedMessages);

    await renderInboxTab({
      gameState: createGameState([createMessage({ id: "m1", read: true })]),
      initialMessageId: "m1",
      onGameUpdate,
    });

    fireEvent.click(screen.getByTestId("inbox-delete-message"));

    expect(screen.getByTestId("inbox-delete-confirm-modal")).toBeInTheDocument();
    expect(mockedInvoke).not.toHaveBeenCalledWith("delete_message", expect.anything());

    fireEvent.click(screen.getByTestId("inbox-confirm-delete"));

    await waitFor((): void => {
      expect(mockedInvoke).toHaveBeenCalledWith("delete_message", {
        careerToken: 0,
        messageId: "m1",
      });
    });

    // Mutations update local fetchedMessages state, not gameState.
    expect(onGameUpdate).not.toHaveBeenCalled();
  });

  it("opens the context menu on a message row and requests deletion", async (): Promise<void> => {
    await renderInboxTab({
      gameState: createGameState([createMessage({ id: "m1", read: true })]),
    });

    fireEvent.contextMenu(screen.getByTestId("inbox-row-m1"));
    fireEvent.click(screen.getByRole("menuitem", { name: "Delete message" }));

    expect(screen.getByTestId("inbox-delete-confirm-modal")).toBeInTheDocument();
  });

  it("confirms before deleting selected messages in bulk", async (): Promise<void> => {
    const onGameUpdate = vi.fn();
    const updatedMessages = [createMessage({ id: "m3", subject: "Keep Me", read: true })];

    mockedInvoke.mockResolvedValue(updatedMessages);

    await renderInboxTab({
      gameState: createGameState([
        createMessage({ id: "m1", subject: "Delete Me 1", read: true }),
        createMessage({ id: "m2", subject: "Delete Me 2", read: true }),
        createMessage({ id: "m3", subject: "Keep Me", read: true }),
      ]),
      onGameUpdate,
    });

    fireEvent.click(screen.getByTestId("inbox-toggle-selection-mode"));
    fireEvent.click(screen.getByTestId("inbox-select-message-m1"));
    fireEvent.click(screen.getByTestId("inbox-select-message-m2"));
    fireEvent.click(screen.getByTestId("inbox-delete-selected"));

    expect(screen.getByTestId("inbox-delete-confirm-modal")).toBeInTheDocument();
    expect(mockedInvoke).not.toHaveBeenCalledWith("delete_messages", expect.anything());

    fireEvent.click(screen.getByTestId("inbox-confirm-delete"));

    await waitFor((): void => {
      expect(mockedInvoke).toHaveBeenCalledWith("delete_messages", {
        careerToken: 0,
        messageIds: ["m1", "m2"],
      });
    });

    // Mutations update local fetchedMessages state, not gameState.
    expect(onGameUpdate).not.toHaveBeenCalled();
  });

  /**
   * Given an inbox of three messages and selection mode on
   * When the player ticks Select all and deletes
   * Then every message is deleted in one call.
   */
  it("selects every message with Select all and deletes them together", async (): Promise<void> => {
    mockedInvoke.mockResolvedValue([]);
    await renderInboxTab({
      gameState: createGameState([
        createMessage({ id: "m1", subject: "One", read: true, date: "2025-01-01" }),
        createMessage({ id: "m2", subject: "Two", read: true, date: "2025-01-02" }),
        createMessage({ id: "m3", subject: "Three", read: true, date: "2025-01-03" }),
      ]),
    });

    fireEvent.click(screen.getByTestId("inbox-toggle-selection-mode"));
    fireEvent.click(screen.getByTestId("inbox-select-all"));
    fireEvent.click(screen.getByTestId("inbox-delete-selected"));
    fireEvent.click(screen.getByTestId("inbox-confirm-delete"));

    await waitFor((): void => {
      expect(mockedInvoke).toHaveBeenCalledWith("delete_messages", {
        careerToken: 0,
        messageIds: ["m3", "m2", "m1"],
      });
    });
  });

  /**
   * Given a category filter is active
   * When the player ticks Select all
   * Then only the messages in that category are selected.
   */
  it("selects only the filtered messages with Select all", async (): Promise<void> => {
    await renderInboxTab({
      gameState: createGameState([
        createMessage({ id: "m1", subject: "Contract news", category: "Contract", read: true }),
        createMessage({ id: "m2", subject: "Injury news", category: "Injury", read: true }),
      ]),
    });

    fireEvent.click(screen.getByTestId("inbox-toggle-selection-mode"));
    fireEvent.click(screen.getByText(/inbox\.categories\.Injury/));
    fireEvent.click(screen.getByTestId("inbox-select-all"));

    expect(screen.getByTestId("inbox-select-message-m2")).toBeChecked();
    fireEvent.click(screen.getByText("common.all", { exact: false }));
    expect(screen.getByTestId("inbox-select-message-m1")).not.toBeChecked();
  });

  /**
   * Given every message is selected
   * When the player unticks Select all
   * Then nothing is selected and Delete is disabled.
   */
  it("clears the selection when Select all is unticked", async (): Promise<void> => {
    await renderInboxTab({
      gameState: createGameState([
        createMessage({ id: "m1", read: true }),
        createMessage({ id: "m2", read: true }),
      ]),
    });

    fireEvent.click(screen.getByTestId("inbox-toggle-selection-mode"));
    fireEvent.click(screen.getByTestId("inbox-select-all"));
    expect(screen.getByTestId("inbox-select-all")).toBeChecked();
    fireEvent.click(screen.getByTestId("inbox-select-all"));

    expect(screen.getByTestId("inbox-select-all")).not.toBeChecked();
    expect(screen.getByTestId("inbox-delete-selected")).toBeDisabled();
  });

  /**
   * Given everything is selected under the All view
   * When the player switches to a category
   * Then the selection is cleared, so Delete can only remove messages that are on screen.
   */
  it("clears the selection when the category filter changes", async (): Promise<void> => {
    await renderInboxTab({
      gameState: createGameState([
        createMessage({ id: "m1", subject: "Contract news", category: "Contract", read: true }),
        createMessage({ id: "m2", subject: "Injury news", category: "Injury", read: true }),
      ]),
    });

    fireEvent.click(screen.getByTestId("inbox-toggle-selection-mode"));
    fireEvent.click(screen.getByTestId("inbox-select-all"));
    fireEvent.click(screen.getByText(/inbox\.categories\.Injury/));

    expect(screen.getByTestId("inbox-select-message-m2")).not.toBeChecked();
    expect(screen.getByTestId("inbox-delete-selected")).toBeDisabled();
  });

  /**
   * Given two messages with one ticked
   * When the toolbar renders
   * Then Select all reads as mixed to assistive technology.
   */
  it("shows Select all as mixed when only some messages are selected", async (): Promise<void> => {
    await renderInboxTab({
      gameState: createGameState([
        createMessage({ id: "m1", read: true }),
        createMessage({ id: "m2", read: true }),
      ]),
    });

    fireEvent.click(screen.getByTestId("inbox-toggle-selection-mode"));
    fireEvent.click(screen.getByTestId("inbox-select-message-m1"));

    expect(screen.getByTestId("inbox-select-all")).toBePartiallyChecked();
  });

  /**
   * Given selection mode on an empty view
   * When the toolbar renders
   * Then Select all is disabled.
   */
  it("disables Select all when nothing is visible", async (): Promise<void> => {
    await renderInboxTab({ gameState: createGameState([]) });

    fireEvent.click(screen.getByTestId("inbox-toggle-selection-mode"));

    expect(screen.getByTestId("inbox-select-all")).toBeDisabled();
  });

  /**
   * Given a message ticked in the Unread view
   * When opening it marks it read and it leaves that view
   * Then it also leaves the selection, so Delete cannot remove what is no longer on screen.
   */
  it("drops a selected message from the selection when it leaves the view", async (): Promise<void> => {
    mockedInvoke.mockResolvedValue([
      createMessage({ id: "m1", subject: "First", read: false }),
      createMessage({ id: "m2", subject: "Second", read: true }),
    ]);
    await renderInboxTab({
      gameState: createGameState([
        createMessage({ id: "m1", subject: "First", read: false }),
        createMessage({ id: "m2", subject: "Second", read: false }),
      ]),
    });

    fireEvent.click(screen.getByText(/inbox\.unread/));
    fireEvent.click(screen.getByTestId("inbox-toggle-selection-mode"));
    fireEvent.click(screen.getByTestId("inbox-select-message-m1"));
    fireEvent.click(screen.getByTestId("inbox-select-message-m2"));
    fireEvent.click(screen.getByText("Second"));

    await waitFor((): void => {
      expect(screen.queryByTestId("inbox-select-message-m2")).not.toBeInTheDocument();
    });
    fireEvent.click(screen.getByTestId("inbox-delete-selected"));
    fireEvent.click(screen.getByTestId("inbox-confirm-delete"));

    await waitFor((): void => {
      expect(mockedInvoke).toHaveBeenCalledWith("delete_messages", {
        careerToken: 0,
        messageIds: ["m1"],
      });
    });
  });

  /**
   * Given selection mode is off
   * When the toolbar renders
   * Then there is no Select all control.
   */
  it("offers Select all only in selection mode", async (): Promise<void> => {
    await renderInboxTab({ gameState: createGameState([createMessage({ read: true })]) });

    expect(screen.queryByTestId("inbox-select-all")).not.toBeInTheDocument();
  });

  it("navigates to a team route without resolving the message action", async (): Promise<void> => {
    const onNavigate = vi.fn();
    const action: MessageAction = {
      id: "action-1",
      label: "Open Team",
      action_type: { NavigateTo: { route: "/team/team-99" } },
      resolved: false,
    };

    await renderInboxTab({
      gameState: createGameState([createMessage({ id: "m1", read: true, actions: [action] })]),
      initialMessageId: "m1",
      onNavigate,
    });

    fireEvent.click(screen.getByRole("button", { name: "Open Team" }));

    await waitFor((): void => {
      expect(onNavigate).toHaveBeenCalledWith("__selectTeam", {
        messageId: "team-99",
      });
    });

    expect(mockedInvoke).not.toHaveBeenCalledWith("resolve_message_action", expect.anything());
  });

  it("navigates to a player route without resolving the message action", async (): Promise<void> => {
    const onNavigate = vi.fn();
    const action: MessageAction = {
      id: "action-1",
      label: "Open Player",
      action_type: { NavigateTo: { route: "/player/player-99" } },
      resolved: false,
    };

    await renderInboxTab({
      gameState: createGameState([createMessage({ id: "m1", read: true, actions: [action] })]),
      initialMessageId: "m1",
      onNavigate,
    });

    fireEvent.click(screen.getByRole("button", { name: "Open Player" }));

    await waitFor((): void => {
      expect(onNavigate).toHaveBeenCalledWith("__selectPlayer", {
        messageId: "player-99",
      });
    });

    expect(mockedInvoke).not.toHaveBeenCalledWith("resolve_message_action", expect.anything());
  });

  it("navigates to a dashboard tab and still resolves the action", async (): Promise<void> => {
    const onGameUpdate = vi.fn();
    const onNavigate = vi.fn();
    const resolvedGameState = createGameState([createMessage({ id: "m1", read: true })]);
    const action: MessageAction = {
      id: "action-1",
      label: "Open Squad",
      action_type: { NavigateTo: { route: "/dashboard?tab=Squad" } },
      resolved: false,
    };

    mockedInvoke.mockResolvedValue({ game: resolvedGameState, effect: null });

    await renderInboxTab({
      gameState: createGameState([createMessage({ id: "m1", read: true, actions: [action] })]),
      initialMessageId: "m1",
      onGameUpdate,
      onNavigate,
    });

    fireEvent.click(screen.getByRole("button", { name: "Open Squad" }));

    await waitFor((): void => {
      expect(onNavigate).toHaveBeenCalledWith("Squad", undefined);
      expect(mockedInvoke).toHaveBeenCalledWith("resolve_message_action", {
        careerToken: 0,
        messageId: "m1",
        actionId: "action-1",
        optionId: null,
      });
    });

    expect(onGameUpdate).toHaveBeenCalledWith(resolvedGameState);
  });

  it("renders localized effect feedback when the backend returns an effect key", async (): Promise<void> => {
    const onGameUpdate = vi.fn();
    const action: MessageAction = {
      id: "respond",
      label: "Respond",
      action_type: {
        ChooseOption: {
          options: [
            {
              id: "praise_back",
              label: "Return the praise",
              description: "Tell them how much you value their contribution.",
            },
          ],
        },
      },
      resolved: false,
    };
    const resolvedGameState = createGameState([
      createMessage({ id: "happy_player_p1", read: true, actions: [action] }),
    ]);

    mockedInvoke.mockResolvedValue({
      game: resolvedGameState,
      effect: "",
      effect_i18n_key: "test.effectFeedback",
      effect_i18n_params: { delta: "+3" },
    });

    await renderInboxTab({
      gameState: createGameState([
        createMessage({ id: "happy_player_p1", read: true, actions: [action] }),
      ]),
      initialMessageId: "happy_player_p1",
      onGameUpdate,
    });

    fireEvent.click(screen.getByText("Return the praise"));

    await waitFor((): void => {
      expect(screen.getByText("Outcome: Resolved morale +3")).toBeInTheDocument();
    });

    expect(onGameUpdate).toHaveBeenCalledWith(resolvedGameState);
  });

  it("renders the outcome label from the active locale", async (): Promise<void> => {
    const previousLanguage = mockTranslationState.language;
    const onGameUpdate = vi.fn();
    const action: MessageAction = {
      id: "respond",
      label: "Respond",
      action_type: {
        ChooseOption: {
          options: [
            {
              id: "praise_back",
              label: "Return the praise",
              description: "Tell them how much you value their contribution.",
            },
          ],
        },
      },
      resolved: false,
    };
    const resolvedGameState = createGameState([
      createMessage({ id: "happy_player_p1", read: true, actions: [action] }),
    ]);

    mockedInvoke.mockResolvedValue({
      game: resolvedGameState,
      effect: "",
      effect_i18n_key: "test.effectFeedback",
      effect_i18n_params: { delta: "+3" },
    });

    mockTranslationState.language = "pt-BR";

    try {
      await renderInboxTab({
        gameState: createGameState([
          createMessage({
            id: "happy_player_p1",
            read: true,
            actions: [action],
          }),
        ]),
        initialMessageId: "happy_player_p1",
        onGameUpdate,
      });

      fireEvent.click(screen.getByText("Return the praise"));

      await waitFor((): void => {
        expect(screen.getByText("Desfecho: Resolved morale +3")).toBeInTheDocument();
      });
    } finally {
      mockTranslationState.language = previousLanguage;
    }
  });

  it("renders delegated renewal report details with settings-aware money formatting", async (): Promise<void> => {
    useSettingsStore.setState({
      settings: {
        ...useSettingsStore.getState().settings,
        currency: "GBP",
        language: "en",
      },
      currency: { code: "GBP", symbol: "£", exchange_rate: 1 },
    });

    await renderInboxTab({
      gameState: createGameState([
        createMessage({
          id: "delegated_renewals_2025-01-01_0",
          read: true,
          category: "Contract",
          subject_key: "be.msg.delegatedRenewals.subject",
          body_key: "be.msg.delegatedRenewals.body",
          i18n_params: {
            team: "Test FC",
            successes: "1",
            stalled: "1",
            failures: "1",
          },
          context: {
            team_id: "t1",
            player_id: null,
            fixture_id: null,
            match_result: null,
            delegated_renewal_report: {
              success_count: 1,
              failure_count: 1,
              stalled_count: 1,
              cases: [
                {
                  player_id: "p1",
                  player_name: "Alex Done",
                  status: "successful",
                  agreed_wage: 24000,
                  agreed_years: 3,
                },
                {
                  player_id: "p2",
                  player_name: "Ben Pending",
                  status: "stalled",
                  note_key: "be.msg.delegatedRenewals.notes.beyondLimits",
                  note_params: { wage: "26000", years: "4" },
                },
                {
                  player_id: "p3",
                  player_name: "Chris Failed",
                  status: "failed",
                  note_key: "be.msg.delegatedRenewals.notes.relationshipBlocked",
                  note_params: {},
                },
              ],
            },
          },
        }),
      ]),
      initialMessageId: "delegated_renewals_2025-01-01_0",
    });

    expect(screen.getByTestId("delegated-renewal-report")).toBeInTheDocument();
    expect(
      screen.getByText("Completed: Alex Done agreed to 3 year(s) on £24K/wk."),
    ).toBeInTheDocument();
    expect(
      screen.getByText(
        "Still difficult: Ben Pending — Their camp want around £26K/wk for 4 years, which is beyond the delegation limits.",
      ),
    ).toBeInTheDocument();
    expect(
      screen.getByText(
        "Failed: Chris Failed — They are not willing to commit through me under the current relationship and contract situation.",
      ),
    ).toBeInTheDocument();
  });

  it("opens the linked player profile from a message context button", async (): Promise<void> => {
    const onNavigate = vi.fn();
    const gameState = createGameState([
      createMessage({
        id: "injury-player-1",
        category: "Injury",
        read: true,
        context: {
          team_id: "t1",
          player_id: "player-1",
          fixture_id: null,
          match_result: null,
        },
      }),
    ]);

    await renderInboxTab({
      gameState,
      initialMessageId: "injury-player-1",
      onNavigate,
    });

    fireEvent.click(screen.getByRole("button", { name: "View profile" }));

    expect(onNavigate).toHaveBeenCalledWith("__selectPlayer", {
      messageId: "player-1",
    });
  });

  it("opens the referenced player profile from delegated renewal reports", async (): Promise<void> => {
    const onNavigate = vi.fn();

    await renderInboxTab({
      gameState: createGameState([
        createMessage({
          id: "delegated_renewals_linked_2025-01-01_0",
          read: true,
          category: "Contract",
          context: {
            team_id: "t1",
            player_id: null,
            fixture_id: null,
            match_result: null,
            delegated_renewal_report: {
              success_count: 1,
              failure_count: 0,
              stalled_count: 0,
              cases: [
                {
                  player_id: "p1",
                  player_name: "Alex Done",
                  status: "successful",
                  agreed_wage: 24000,
                  agreed_years: 3,
                },
              ],
            },
          },
        }),
      ]),
      initialMessageId: "delegated_renewals_linked_2025-01-01_0",
      onNavigate,
    });

    fireEvent.click(screen.getByRole("button", { name: "View profile" }));

    expect(onNavigate).toHaveBeenCalledWith("__selectPlayer", {
      messageId: "p1",
    });
  });

  function jobOfferAcceptDeclineAction(targetTeamId: string): MessageAction {
    return {
      id: `respond_${targetTeamId}`,
      label: "Respond",
      action_type: {
        ChooseOption: {
          options: [
            {
              id: "accept",
              label: "Accept the position",
              description: "Take the job",
            },
            {
              id: "decline",
              label: "Decline the offer",
              description: "Stay where you are",
            },
          ],
        },
      },
      resolved: false,
    };
  }

  function gameStateWithCurrentClub(
    messages: MessageData[],
    teamId: string | null,
    teamName = "Old FC",
  ): GameStateData {
    const state = createGameState(messages);
    state.manager.team_id = teamId;
    if (teamId) {
      (state.teams as unknown as Array<{ id: string; name: string }>).push({
        id: teamId,
        name: teamName,
      });
    }
    return state;
  }

  it("shows the switch-club confirm dialog when an employed manager accepts a job offer", async (): Promise<void> => {
    const action = jobOfferAcceptDeclineAction("team2");
    const message = createMessage({
      id: "job_offer_team2_2025-01-01",
      category: "JobOffer",
      read: true,
      actions: [action],
      context: {
        team_id: "team2",
        player_id: null,
        fixture_id: null,
        match_result: null,
      },
    });

    await renderInboxTab({
      gameState: gameStateWithCurrentClub([message], "t1", "Old FC"),
      initialMessageId: "job_offer_team2_2025-01-01",
    });

    fireEvent.click(screen.getByText("Accept the position"));

    expect(screen.getByTestId("switch-club-confirm-modal")).toBeInTheDocument();
    expect(mockedInvoke).not.toHaveBeenCalledWith("resolve_message_action", expect.anything());
  });

  it("does not invoke the action when the switch-club dialog is cancelled", async (): Promise<void> => {
    const action = jobOfferAcceptDeclineAction("team2");
    const message = createMessage({
      id: "job_offer_team2_2025-01-01",
      category: "JobOffer",
      read: true,
      actions: [action],
      context: {
        team_id: "team2",
        player_id: null,
        fixture_id: null,
        match_result: null,
      },
    });

    await renderInboxTab({
      gameState: gameStateWithCurrentClub([message], "t1"),
      initialMessageId: "job_offer_team2_2025-01-01",
    });

    fireEvent.click(screen.getByText("Accept the position"));
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));

    expect(screen.queryByTestId("switch-club-confirm-modal")).not.toBeInTheDocument();
    expect(mockedInvoke).not.toHaveBeenCalledWith("resolve_message_action", expect.anything());
  });

  it("invokes the action with optionId=accept when the switch-club dialog is confirmed", async (): Promise<void> => {
    const action = jobOfferAcceptDeclineAction("team2");
    const message = createMessage({
      id: "job_offer_team2_2025-01-01",
      category: "JobOffer",
      read: true,
      actions: [action],
      context: {
        team_id: "team2",
        player_id: null,
        fixture_id: null,
        match_result: null,
      },
    });
    mockedInvoke.mockResolvedValue({
      game: gameStateWithCurrentClub([], "team2", "New FC"),
      effect: null,
      effect_i18n_key: null,
      effect_i18n_params: null,
    });

    await renderInboxTab({
      gameState: gameStateWithCurrentClub([message], "t1"),
      initialMessageId: "job_offer_team2_2025-01-01",
    });

    fireEvent.click(screen.getByText("Accept the position"));
    fireEvent.click(screen.getByTestId("switch-club-confirm"));

    await waitFor((): void => {
      expect(mockedInvoke).toHaveBeenCalledWith("resolve_message_action", {
        careerToken: 0,
        messageId: "job_offer_team2_2025-01-01",
        actionId: "respond_team2",
        optionId: "accept",
      });
    });
  });

  it("does not show the switch-club dialog when an employed manager declines a job offer", async (): Promise<void> => {
    const action = jobOfferAcceptDeclineAction("team2");
    const message = createMessage({
      id: "job_offer_team2_2025-01-01",
      category: "JobOffer",
      read: true,
      actions: [action],
      context: {
        team_id: "team2",
        player_id: null,
        fixture_id: null,
        match_result: null,
      },
    });
    mockedInvoke.mockResolvedValue({
      game: gameStateWithCurrentClub([], "t1"),
      effect: null,
      effect_i18n_key: null,
      effect_i18n_params: null,
    });

    await renderInboxTab({
      gameState: gameStateWithCurrentClub([message], "t1"),
      initialMessageId: "job_offer_team2_2025-01-01",
    });

    fireEvent.click(screen.getByText("Decline the offer"));

    expect(screen.queryByTestId("switch-club-confirm-modal")).not.toBeInTheDocument();
    await waitFor((): void => {
      expect(mockedInvoke).toHaveBeenCalledWith("resolve_message_action", {
        careerToken: 0,
        messageId: "job_offer_team2_2025-01-01",
        actionId: "respond_team2",
        optionId: "decline",
      });
    });
  });

  it("does not show the switch-club dialog when an unemployed manager accepts a job offer", async (): Promise<void> => {
    const action = jobOfferAcceptDeclineAction("team2");
    const message = createMessage({
      id: "job_offer_team2_2025-01-01",
      category: "JobOffer",
      read: true,
      actions: [action],
      context: {
        team_id: "team2",
        player_id: null,
        fixture_id: null,
        match_result: null,
      },
    });
    mockedInvoke.mockResolvedValue({
      game: gameStateWithCurrentClub([], "team2", "New FC"),
      effect: null,
      effect_i18n_key: null,
      effect_i18n_params: null,
    });

    await renderInboxTab({
      gameState: gameStateWithCurrentClub([message], null),
      initialMessageId: "job_offer_team2_2025-01-01",
    });

    fireEvent.click(screen.getByText("Accept the position"));

    expect(screen.queryByTestId("switch-club-confirm-modal")).not.toBeInTheDocument();
    await waitFor((): void => {
      expect(mockedInvoke).toHaveBeenCalledWith("resolve_message_action", {
        careerToken: 0,
        messageId: "job_offer_team2_2025-01-01",
        actionId: "respond_team2",
        optionId: "accept",
      });
    });
  });

  /** Given an open match, when accepting a job fails, then the inbox explains why and allows retry. */
  it("shows the translated match refusal and keeps the job offer open", async () => {
    await i18nReady;
    const message = createMessage({
      id: "job_offer_team2_2025-01-01",
      category: "JobOffer",
      read: true,
      actions: [jobOfferAcceptDeclineAction("team2")],
      context: { team_id: "team2", player_id: null, fixture_id: null, match_result: null },
    });
    const onGameUpdate = vi.fn();
    await renderInboxTab({
      gameState: gameStateWithCurrentClub([message], null),
      initialMessageId: message.id,
      onGameUpdate,
    });
    const key = "be.error.liveMatch.inProgress";
    mockedInvoke.mockRejectedValueOnce(key);

    fireEvent.click(screen.getByRole("button", { name: /Accept the position/ }));

    expect(i18n.t(key)).not.toBe(key);
    expect(await screen.findByRole("alert")).toHaveTextContent(i18n.t(key));
    expect(screen.getByRole("button", { name: /Accept the position/ })).toBeEnabled();
    expect(onGameUpdate).not.toHaveBeenCalled();
  });

  it("formats delegated renewal money values only once in dot-separated locales", async (): Promise<void> => {
    const previousLanguage = i18n.language;
    const previousSettings = useSettingsStore.getState().settings;

    await i18n.changeLanguage("de");
    useSettingsStore.setState({
      settings: { ...previousSettings, language: "de", currency: "EUR" },
      currency: { code: "EUR", symbol: "€", exchange_rate: 1 },
    });

    try {
      await renderInboxTab({
        gameState: createGameState([
          createMessage({
            id: "delegated_renewals_locale_2025-01-01_0",
            read: true,
            category: "Contract",
            context: {
              team_id: "t1",
              player_id: null,
              fixture_id: null,
              match_result: null,
              delegated_renewal_report: {
                success_count: 1,
                failure_count: 1,
                stalled_count: 0,
                cases: [
                  {
                    player_id: "p1",
                    player_name: "Alex Done",
                    status: "successful",
                    agreed_wage: 24000,
                    agreed_years: 3,
                  },
                  {
                    player_id: "p2",
                    player_name: "Chris Failed",
                    status: "failed",
                    note_key: "be.msg.delegatedRenewals.notes.boardWagePolicy",
                    note_params: { budget: "24000" },
                  },
                ],
              },
            },
          }),
        ]),
        initialMessageId: "delegated_renewals_locale_2025-01-01_0",
      });

      expect(
        // getByText collapses the no-break space the German format uses into a plain space.
        screen.getByText("Completed: Alex Done agreed to 3 year(s) on 24.000 €/wk."),
      ).toBeInTheDocument();
      expect(
        screen.getByText(
          "Failed: Chris Failed — Board wage policy blocks this renewal. Keep annual wages near 24.000 € while we recover.",
        ),
      ).toBeInTheDocument();
    } finally {
      await i18n.changeLanguage(previousLanguage);
      useSettingsStore.setState({
        settings: previousSettings,
      });
    }
  });

  it("tells the user that player-event response outcomes vary", async (): Promise<void> => {
    const action: MessageAction = {
      id: "respond",
      label: "Respond",
      action_type: {
        ChooseOption: {
          options: [
            {
              id: "encourage",
              label: "Encourage them",
              description: "Try to lift their spirits.",
            },
          ],
        },
      },
      resolved: false,
    };

    await renderInboxTab({
      gameState: createGameState([
        createMessage({
          id: "morale_talk_p1",
          category: "PlayerMorale",
          read: true,
          actions: [action],
        }),
      ]),
      initialMessageId: "morale_talk_p1",
    });

    expect(screen.getByText("Choose your response — outcome varies")).toBeInTheDocument();
  });

  it("shows the selected youth scouting target on youth recruitment reports", async (): Promise<void> => {
    await renderInboxTab({
      gameState: createGameState([
        createMessage({
          id: "youth-scout-1",
          category: "ScoutReport",
          read: true,
          subject: "Youth prospect found",
          body: "Scout report body",
          context: {
            team_id: "t1",
            player_id: "p1",
            fixture_id: null,
            youth_target_position: "Defender",
            match_result: null,
          },
        }),
      ]),
      initialMessageId: "youth-scout-1",
    });

    expect(screen.getByText("Youth target")).toBeInTheDocument();
    expect(screen.getByText("Defender")).toBeInTheDocument();
  });

  /**
   * Given a youth prospect whose position is the coarse Defender group but who is a left back
   * When the youth recruitment report is read
   * Then the card names the left back beside the badge, not the group.
   */
  it("shows a youth prospect's natural position, not the coarse group", async (): Promise<void> => {
    await renderInboxTab({
      gameState: createGameState([
        createMessage({
          id: "youth-natural",
          category: "ScoutReport",
          read: true,
          subject: "Youth prospect found",
          body: "Scout report body",
          context: {
            team_id: "t1",
            player_id: null,
            fixture_id: null,
            youth_target_position: "Defender",
            youth_prospects: [
              createProspect({
                id: "prospect-lb",
                full_name: "Lucas Flank",
                team_id: null,
                position: "Defender",
                natural_position: "LeftBack",
              }),
            ],
            match_result: null,
          },
        }),
      ]),
      initialMessageId: "youth-natural",
    });

    expect(screen.getByText("Lucas Flank")).toBeInTheDocument();
    // The badge names his natural position (Left Back) in its tooltip, not the coarse group (Defender).
    expect(screen.getByTitle("Left Back")).toBeInTheDocument();
    expect(screen.queryByTitle("Defender")).not.toBeInTheDocument();
  });

  /**
   * Given a youth recruitment report with prospects whose true ceilings are 77 (A), 76 (B) and 60
   * When the report is read
   * Then no ceiling shows, nor its tier's letter: the club has only the scout's opinion (B3d)
   */
  it("never shows a youth prospect's true ceiling or its tier", async (): Promise<void> => {
    const prospect = (id: string, potential: number) =>
      createProspect({ id, full_name: `Prospect ${id}`, team_id: null, potential });
    await renderInboxTab({
      gameState: createGameState([
        createMessage({
          id: "youth-tiers",
          category: "ScoutReport",
          read: true,
          subject: "Youth prospects found",
          body: "Scout report body",
          context: {
            team_id: "t1",
            player_id: null,
            fixture_id: null,
            youth_prospects: [prospect("p-a", 77), prospect("p-b", 76), prospect("p-r", 60)],
            match_result: null,
          },
        }),
      ]),
      initialMessageId: "youth-tiers",
    });

    expect(screen.getByText("Prospect p-a")).toBeInTheDocument();
    expect(screen.queryByText("A", { selector: "p" })).not.toBeInTheDocument();
    expect(screen.queryByText("B", { selector: "p" })).not.toBeInTheDocument();
    for (const ceiling of ["77", "76", "60"]) {
      expect(screen.queryByText(new RegExp(`\\b${ceiling}\\b`))).not.toBeInTheDocument();
    }
  });

  it("renders without crashing when gameState is null", async (): Promise<void> => {
    mockedInvoke.mockResolvedValueOnce([]);

    await act(async () => {
      render(<InboxTab gameState={null} onGameUpdate={vi.fn()} />);
    });

    // Empty inbox — no message rows.
    expect(screen.queryByTestId(/inbox-row-/)).not.toBeInTheDocument();
  });

  it("renders translated youth recruitment reports with contract details and signed prospects still visible", async (): Promise<void> => {
    mockedInvoke.mockImplementation(async (command: string) =>
      command === "get_youth_prospect_values"
        ? {
            "prospect-signed": { from: 350_000, to: null },
            "prospect-open": { from: 300_000, to: 500_000 },
          }
        : undefined,
    );
    await renderInboxTab({
      gameState: createGameState([
        createMessage({
          id: "youth-scout-2",
          category: "ScoutReport",
          read: true,
          subject: "fallback subject",
          body: "fallback body",
          sender: "Joao Scout",
          sender_role: "Scout",
          subject_key: "be.msg.youthRecruitmentReport.subject",
          body_key: "be.msg.youthRecruitmentReport.bodyTargeted",
          i18n_params: {
            scout: "Joao Scout",
            team: "FC Test",
            count: "2",
            regionLabel: "scouting.regionDomestic",
            objectiveLabel: "scouting.objectiveBalanced",
            targetLabel: "common.positions.Defender",
          },
          context: {
            team_id: "t1",
            player_id: null,
            fixture_id: null,
            youth_target_position: "Defender",
            youth_search_region: "Domestic",
            youth_search_objective: "Balanced",
            youth_prospects: [
              createProspect({
                id: "prospect-signed",
                full_name: "Mateus Anchor",
                team_id: "t1",
              }),
              createProspect({
                id: "prospect-open",
                full_name: "Leo Builder",
                team_id: null,
                position: "Forward",
                natural_position: "Forward",
              }),
            ],
            match_result: null,
          },
          actions: [
            {
              id: "prospect:prospect-signed",
              label: "Respond",
              action_type: {
                ChooseOption: {
                  options: [],
                },
              },
              resolved: true,
            },
            {
              id: "prospect:prospect-open",
              label: "Respond",
              action_type: {
                ChooseOption: {
                  options: [
                    {
                      id: "sign",
                      label: "placeholder",
                      description: "placeholder",
                      label_key: "be.msg.youthRecruitment.option.sign.label",
                      description_key: "be.msg.youthRecruitment.option.sign.description",
                    },
                    {
                      id: "shortlist",
                      label: "placeholder",
                      description: "placeholder",
                      label_key: "be.msg.youthRecruitment.option.shortlist.label",
                      description_key: "be.msg.youthRecruitment.option.shortlist.description",
                    },
                    {
                      id: "discard",
                      label: "placeholder",
                      description: "placeholder",
                      label_key: "be.msg.youthRecruitment.option.discard.label",
                      description_key: "be.msg.youthRecruitment.option.discard.description",
                    },
                  ],
                },
              },
              resolved: false,
            },
          ] as MessageAction[],
        }),
      ]),
      initialMessageId: "youth-scout-2",
    });

    expect(screen.getAllByText("Scout Report — Youth Recruitment")).toHaveLength(2);
    expect(screen.getByText("Domestic")).toBeInTheDocument();
    expect(screen.getByText("Balanced")).toBeInTheDocument();
    expect(screen.getAllByText("Signed to academy").length).toBeGreaterThan(0);
    expect(screen.getByRole("button", { name: "View profile" })).toBeInTheDocument();
    expect(screen.getAllByText(/Wage\/wk:/).length).toBeGreaterThan(0);
    expect(await screen.findAllByText(/Market Value:/)).toHaveLength(2);
    expect(screen.getByRole("button", { name: "Sign to academy" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Shortlist" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Discard" })).toBeInTheDocument();
  });

  /**
   * Given a player-event message with two responses, and the first answer still on its way
   * When the manager clicks a response and then clicks again (the same or the other one)
   * Then the backend is asked once and the response buttons are disabled until it answers: a
   *      second click would apply the morale hit a second time.
   */
  it("asks the backend once while a response is in flight", async (): Promise<void> => {
    const action: MessageAction = {
      id: "respond",
      label: "Respond",
      action_type: {
        ChooseOption: {
          options: [
            {
              id: "no_renewal",
              label: "Tell them you won't renew",
              description: "Honest but brutal. Morale will tank.",
            },
            {
              id: "reassure",
              label: "Reassure them about renewal",
              description: "Tell them you want them to stay. Big morale boost.",
            },
          ],
        },
      },
      resolved: false,
    };
    const open = createGameState([
      createMessage({ id: "contract_concern_p1", read: true, actions: [action] }),
    ]);
    let answer: (value: unknown) => void = () => {};
    mockedInvoke.mockImplementation((command: string) => {
      if (command === "resolve_message_action") {
        return new Promise((resolve) => {
          answer = resolve;
        });
      }
      return Promise.resolve(command === "get_messages_page" ? open.messages : open);
    });
    await renderInboxTab({ gameState: open, initialMessageId: "contract_concern_p1" });
    const resolveCalls = () =>
      mockedInvoke.mock.calls.filter(([command]) => command === "resolve_message_action");

    fireEvent.click(screen.getByText("Tell them you won't renew"));
    fireEvent.click(screen.getByText("Tell them you won't renew"));
    fireEvent.click(screen.getByText("Reassure them about renewal"));

    expect(resolveCalls()).toHaveLength(1);
    expect(screen.getByRole("button", { name: /won't renew/ })).toBeDisabled();
    expect(screen.getByRole("button", { name: /Reassure them/ })).toBeDisabled();

    await act(async () => {
      answer({ game: open, effect: "", effect_i18n_key: null, effect_i18n_params: null });
    });
  });

  /**
   * Given a player-event message with two responses and the backend refusing the first
   * When the manager clicks a response
   * Then the refusal is shown as an alert in the player's language (no raw key), and the response
   *      buttons are enabled again so the manager can answer.
   */
  it("shows a refused response and enables the buttons again", async (): Promise<void> => {
    await i18nReady;
    const action: MessageAction = {
      id: "respond",
      label: "Respond",
      action_type: {
        ChooseOption: {
          options: [
            {
              id: "no_renewal",
              label: "Tell them you won't renew",
              description: "Honest but brutal. Morale will tank.",
            },
            {
              id: "reassure",
              label: "Reassure them about renewal",
              description: "Tell them you want them to stay. Big morale boost.",
            },
          ],
        },
      },
      resolved: false,
    };
    const open = createGameState([
      createMessage({ id: "contract_concern_p1", read: true, actions: [action] }),
    ]);
    mockedInvoke.mockImplementation((command: string) => {
      if (command === "resolve_message_action") {
        return Promise.reject("be.error.careerChanged");
      }
      return Promise.resolve(command === "get_messages_page" ? open.messages : open);
    });
    await renderInboxTab({ gameState: open, initialMessageId: "contract_concern_p1" });

    fireEvent.click(screen.getByText("Tell them you won't renew"));

    const alert = await screen.findByRole("alert");
    expect(alert).not.toHaveTextContent(/be\.error\./);
    expect(alert).toHaveTextContent("The career changed before this could be saved.");
    expect(screen.getByRole("button", { name: /won't renew/ })).toBeEnabled();
    expect(screen.getByRole("button", { name: /Reassure them/ })).toBeEnabled();
  });

  /**
   * Given a refusal shown for one message
   * When the manager opens another message
   * Then the refusal is gone: it belonged to the first message's buttons.
   */
  it("clears a refusal when another message is opened", async (): Promise<void> => {
    await i18nReady;
    const action: MessageAction = {
      id: "respond",
      label: "Respond",
      action_type: {
        ChooseOption: {
          options: [
            {
              id: "no_renewal",
              label: "Tell them you won't renew",
              description: "Honest but brutal. Morale will tank.",
            },
          ],
        },
      },
      resolved: false,
    };
    const open = createGameState([
      createMessage({ id: "contract_concern_p1", read: true, subject: "First", actions: [action] }),
      createMessage({ id: "other", read: true, subject: "Second" }),
    ]);
    mockedInvoke.mockImplementation((command: string) => {
      if (command === "resolve_message_action") return Promise.reject("be.error.careerChanged");
      return Promise.resolve(command === "get_messages_page" ? open.messages : open);
    });
    await renderInboxTab({ gameState: open, initialMessageId: "contract_concern_p1" });
    fireEvent.click(screen.getByText("Tell them you won't renew"));
    await screen.findByRole("alert");

    fireEvent.click(screen.getByText("Second"));

    await waitFor(() => expect(screen.queryByRole("alert")).toBeNull());
  });

  /**
   * Given a response that was answered
   * When the answer lands
   * Then the other response buttons are enabled again (the next message's responses are not stuck).
   */
  it("enables the response buttons again once the answer lands", async (): Promise<void> => {
    const options = [
      {
        id: "no_renewal",
        label: "Tell them you won't renew",
        description: "Honest but brutal. Morale will tank.",
      },
      {
        id: "reassure",
        label: "Reassure them about renewal",
        description: "Tell them you want them to stay. Big morale boost.",
      },
    ];
    const action: MessageAction = {
      id: "respond",
      label: "Respond",
      action_type: { ChooseOption: { options } },
      resolved: false,
    };
    const open = createGameState([
      createMessage({ id: "contract_concern_p1", read: true, actions: [action] }),
    ]);
    // The answer leaves the action open (as when the backend keeps the conversation going).
    mockedInvoke.mockImplementation((command: string) => {
      if (command === "resolve_message_action") {
        return Promise.resolve({
          game: open,
          effect: "",
          effect_i18n_key: null,
          effect_i18n_params: null,
        });
      }
      return Promise.resolve(command === "get_messages_page" ? open.messages : open);
    });
    await renderInboxTab({ gameState: open, initialMessageId: "contract_concern_p1" });

    fireEvent.click(screen.getByText("Tell them you won't renew"));

    await waitFor(() =>
      expect(screen.getByRole("button", { name: /Reassure them/ })).toBeEnabled(),
    );
  });
});
