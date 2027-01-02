import { render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { NOTHING_VISIBLE } from "../../lib/playerKnowledge";
import { useSettingsStore } from "../../store/settingsStore";
import { createPlayer, createTeam } from "../../test-utils/factories";
import { ActiveDealWorkspace } from "./TransfersDealDialogs";

vi.mock("react-i18next", () => ({
  initReactI18next: { type: "3rdParty", init: () => undefined },
  useTranslation: () => ({
    t: (key: string) => key,
    i18n: { language: "en" },
  }),
}));

vi.mock("../../services/positionService", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../../services/positionService")>()),
  getPositionGroups: vi.fn().mockResolvedValue([]),
}));

const CURRENCIES = {
  EUR: { code: "EUR", symbol: "€", exchange_rate: 1 },
  GBP: { code: "GBP", symbol: "£", exchange_rate: 0.86 },
} as const;

function speak(currency: "EUR" | "GBP"): void {
  useSettingsStore.setState((state) => ({
    settings: { ...state.settings, currency },
    currency: CURRENCIES[currency],
    supportedCurrencies: CURRENCIES,
  }));
}

afterEach(() => speak("EUR"));

type WorkspaceState = Parameters<typeof ActiveDealWorkspace>[0]["state"];

/** The state the deal workspace needs to show a free agent's contract tab. */
function contractWorkspaceState(wage: string, offeredBaseWage: number | null): WorkspaceState {
  const player = createPlayer({ id: "player-1", team_id: null, wage: 0 });
  const team = createTeam({ id: "team-1" });

  return {
    dealWorkspaceTarget: player,
    visibleOf: () => NOTHING_VISIBLE,
    gameState: { teams: [team] },
    myTeam: team,
    transferWindowBlocksRegistration: false,
    transferWindowSummary: "Window open",
    loanWindowNoticeDetail: null,
    dealWorkspaceKind: "contract",
    offeredBaseWage,
    selectDealWorkspaceKind: vi.fn(),
    closeDealWorkspace: vi.fn(),
    freeAgentTarget: player,
    contractWage: wage,
    setContractWage: vi.fn(),
    contractLength: "2",
    setContractLength: vi.fn(),
    contractProjection: null,
    contractFeedback: null,
    contractStatusMessage: () => null,
    contractStatusClassName: "",
    contractSubmitting: false,
    contractSubmitDisabled: false,
    submitFreeAgentContract: vi.fn(),
    t: (key: string) => key,
    i18n: { language: "en" },
  } as unknown as WorkspaceState;
}

describe("the deal workspace's offered wage", () => {
  /**
   * Given a manager who chose pounds, a free agent whose opening offer is €3,004 and a field that
   *       therefore reads 2583
   * When the contract tab shows the offered wage
   * Then the summary converts the stored €3,004 once (£2,583/wk), not the field's display text a
   *      second time (which would read £2,221/wk).
   */
  it("shows the stored wage converted once, matching the field", () => {
    speak("GBP");

    render(<ActiveDealWorkspace state={contractWorkspaceState("2583", 3_004)} />);

    expect(screen.getByLabelText("playerProfile.renewalWage")).toHaveValue(2583);
    expect(screen.getByText("£2,583/wk")).toBeInTheDocument();
  });
});
