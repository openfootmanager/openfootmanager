import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { formatExactMoney, formatWeeklyWage } from "../../lib/helpers";
import type { PlayerData, TeamData } from "../../store/gameStore";
import type { FreeAgentContractProjection } from "../../services/freeAgentService";
import type { VisibleExpectedWage } from "../../store/generated/VisibleExpectedWage";
import FreeAgentContractModal from "./FreeAgentContractModal";

vi.mock("react-i18next", () => ({
  initReactI18next: { type: "3rdParty", init: () => undefined },
  useTranslation: () => ({
    t: (key: string, params?: Record<string, string | number>) => {
      if (key === "transfers.offerContract") return "Offer Contract";
      if (key === "common.freeAgent") return "Free Agent";
      if (key === "transfers.playerValue") return `Value ${params?.value}`;
      if (key === "transfers.expectedWage") return `Expected wage: ${params?.wage}`;
      if (key === "playerProfile.renewalWage") return "Offered Wage";
      if (key === "playerProfile.renewalLength") return "Contract Length";
      if (key === "playerProfile.renewalProjectionTitle") return "Projected financial impact";
      if (key === "playerProfile.renewalProjectionWageBill") {
        return `Weekly wage bill ${params?.before} -> ${params?.after}`;
      }
      if (key === "playerProfile.renewalProjectionBudgetUsage") {
        return `Wage budget use ${params?.before}% -> ${params?.after}%`;
      }
      if (key === "playerProfile.renewalProjectionRunway") {
        return `Cash runway ${params?.before} -> ${params?.after}`;
      }
      if (key === "finances.runwayWeeks") return `${params?.count} weeks`;
      if (key === "finances.runwayYears") return `${params?.years} yr ${params?.months} mo`;
      if (key === "finances.runwayStable") return "Stable";
      if (key === "playerProfile.renewalBudgetWarning") return "Budget warning";
      if (key === "playerProfile.renewalConversationTitle") return "Negotiation pulse";
      if (key === "playerProfile.renewalRound") return `Round ${params?.count}`;
      if (key === "playerProfile.renewalPatience") return "Patience";
      if (key === "playerProfile.renewalTension") return "Tension";
      if (key === "playerProfile.renewalSubmit") return "Submit Offer";
      if (key === "transfers.submitting") return "Submitting";
      if (key === "transfers.close") return "Close";
      return key;
    },
  }),
}));

function createTeam(overrides: Partial<TeamData> = {}): TeamData {
  return {
    id: "team-1",
    name: "User FC",
    short_name: "USR",
    country: "England",
    city: "London",
    stadium_name: "User Ground",
    stadium_capacity: 25000,
    finance: 5000000,
    manager_id: "manager-1",
    reputation: 50,
    wage_budget: 50000,
    transfer_budget: 2000000,
    season_income: 0,
    season_expenses: 0,
    formation: "4-4-2",
    play_style: "Balanced",
    training_focus: "Physical",
    training_intensity: "Medium",
    training_schedule: "Balanced",
    founded_year: 1900,
    colors: { primary: "#111111", secondary: "#ffffff" },
    facilities: { training: 1, medical: 1, scouting: 1 },
    starting_xi_ids: [],
    match_roles: {
      captain: null,
      vice_captain: null,
      penalty_taker: null,
      free_kick_taker: null,
      corner_taker: null,
    },
    form: [],
    history: [],
    ...overrides,
  };
}

function createPlayer(overrides: Partial<PlayerData> = {}): PlayerData {
  return {
    id: "player-1",
    match_name: "F. Agent",
    full_name: "Free Agent",
    date_of_birth: "2000-01-01",
    nationality: "England",
    position: "Forward",
    natural_position: "Forward",
    alternate_positions: [],
    training_focus: null,
    attributes: {
      pace: 60,
      stamina: 60,
      strength: 60,
      agility: 60,
      passing: 60,
      shooting: 60,
      tackling: 60,
      dribbling: 60,
      defending: 60,
      positioning: 60,
      vision: 60,
      decisions: 60,
      composure: 60,
      aggression: 60,
      teamwork: 60,
      leadership: 60,
      handling: 30,
      reflexes: 30,
      aerial: 60,
    },
    condition: 90,
    morale: 70,
    injury: null,
    team_id: null,
    retired: false,
    contract_end: null,
    wage: 0,
    market_value: 600000,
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
    transfer_listed: false,
    loan_listed: false,
    transfer_offers: [],
    traits: [],
    ...overrides,
  };
}

function createProjection(
  overrides: Partial<FreeAgentContractProjection> = {},
): FreeAgentContractProjection {
  return {
    current_annual_wage_bill: 12000,
    projected_annual_wage_bill: 16000,
    annual_wage_budget: 50000,
    annual_soft_cap: 55000,
    current_weekly_wage_spend: 12000,
    projected_weekly_wage_spend: 16000,
    current_cash_runway_weeks: 42,
    projected_cash_runway_weeks: 31,
    currently_over_budget: false,
    policy_allows: true,
    ...overrides,
  };
}

describe("FreeAgentContractModal", () => {
  it("renders the contract offer state", () => {
    render(
      <FreeAgentContractModal
        player={createPlayer()}
        teams={[createTeam()]}
        wage="4000"
        onWageChange={vi.fn()}
        expectedWage={null}
        contractLength="3"
        onContractLengthChange={vi.fn()}
        projection={createProjection()}
        feedback={{
          mood: "firm",
          headline_key: "headline",
          detail_key: "detail",
          tension: 50,
          patience: 65,
          round: 1,
          params: {},
        }}
        statusMessage="Offer accepted"
        statusClassName="text-primary-500"
        submitting={false}
        submitDisabled={false}
        onSubmit={vi.fn()}
        onClose={vi.fn()}
      />,
    );

    expect(screen.getByRole("dialog", { name: "Offer Contract" })).toBeInTheDocument();
    expect(screen.getByText("Free Agent")).toBeInTheDocument();
    expect(screen.getByText("Projected financial impact")).toBeInTheDocument();
    expect(screen.getByText("Offer accepted")).toBeInTheDocument();
    expect(screen.getByLabelText("Contract Length")).toHaveAttribute("max", "5");
    // Cash runway now carries a unit instead of a bare number (#300).
    expect(screen.getByText("Cash runway 42 weeks -> 31 weeks")).toBeInTheDocument();
  });

  it("wires input, submit, and close interactions", () => {
    const onWageChange = vi.fn();
    const onContractLengthChange = vi.fn();
    const onSubmit = vi.fn();
    const onClose = vi.fn();

    render(
      <FreeAgentContractModal
        player={createPlayer()}
        teams={[createTeam()]}
        wage="4000"
        onWageChange={onWageChange}
        expectedWage={null}
        contractLength="3"
        onContractLengthChange={onContractLengthChange}
        projection={createProjection()}
        feedback={null}
        statusMessage={null}
        statusClassName="text-gray-500"
        submitting={false}
        submitDisabled={false}
        onSubmit={onSubmit}
        onClose={onClose}
      />,
    );

    fireEvent.change(screen.getByLabelText("Offered Wage"), {
      target: { value: "5000" },
    });
    fireEvent.change(screen.getByLabelText("Contract Length"), {
      target: { value: "2" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Submit Offer" }));
    fireEvent.click(screen.getByRole("button", { name: "Close" }));

    expect(onWageChange).toHaveBeenCalledWith("5000");
    expect(onContractLengthChange).toHaveBeenCalledWith("2");
    expect(onSubmit).toHaveBeenCalledTimes(1);
    expect(onClose).toHaveBeenCalled();
  });

  /**
   * Given a free agent whose `position` is the legacy bucket and whose natural position is granular
   * When the contract modal opens
   * Then the badge reads the granular position.
   */
  it("badges the player by their granular natural position", () => {
    render(
      <FreeAgentContractModal
        player={createPlayer({ position: "Defender", natural_position: "LeftBack" })}
        teams={[createTeam()]}
        wage="4000"
        onWageChange={vi.fn()}
        expectedWage={null}
        contractLength="3"
        onContractLengthChange={vi.fn()}
        projection={createProjection()}
        feedback={null}
        statusMessage=""
        statusClassName=""
        submitting={false}
        submitDisabled={false}
        onSubmit={vi.fn()}
        onClose={vi.fn()}
      />,
    );

    expect(screen.getByText("common.posAbbr.LeftBack")).toBeInTheDocument();
  });

  /**
   * Given the dialog is open over a button that had focus
   * When it opens, Tab is pressed on its last control, and then Escape
   * Then focus starts inside it, Tab wraps instead of leaving it, and Escape asks to close.
   */
  it("takes focus, traps Tab and closes on Escape", () => {
    const onClose = vi.fn();
    const opener = document.createElement("button");
    document.body.appendChild(opener);
    opener.focus();

    render(
      <FreeAgentContractModal
        player={createPlayer()}
        teams={[createTeam()]}
        wage="4000"
        onWageChange={vi.fn()}
        expectedWage={null}
        contractLength="3"
        onContractLengthChange={vi.fn()}
        projection={createProjection()}
        feedback={null}
        statusMessage={null}
        statusClassName="text-gray-500"
        submitting={false}
        submitDisabled={false}
        onSubmit={vi.fn()}
        onClose={onClose}
      />,
    );

    const dialog = screen.getByRole("dialog");
    expect(dialog).toHaveFocus();
    const controls = dialog.querySelectorAll<HTMLElement>(
      "button:not([disabled]), input:not([disabled]), select:not([disabled])",
    );
    const last = controls[controls.length - 1];
    last.focus();
    fireEvent.keyDown(last, { key: "Tab" });
    expect(dialog.contains(document.activeElement)).toBe(true);
    expect(document.activeElement).toBe(controls[0]);

    fireEvent.keyDown(window, { key: "Escape" });

    expect(onClose).toHaveBeenCalledTimes(1);
    opener.remove();
  });

  /** Renders the panel for a free agent valued at €794,000 whose runway of 923 weeks becomes 40. */
  function renderLongRunway() {
    render(
      <FreeAgentContractModal
        player={createPlayer({ market_value: 794000 })}
        teams={[createTeam()]}
        wage="4000"
        onWageChange={vi.fn()}
        expectedWage={null}
        contractLength="3"
        onContractLengthChange={vi.fn()}
        projection={createProjection({
          current_cash_runway_weeks: 923,
          projected_cash_runway_weeks: 40,
        })}
        feedback={null}
        statusMessage={null}
        statusClassName="text-gray-500"
        submitting={false}
        submitDisabled={false}
        onSubmit={vi.fn()}
        onClose={vi.fn()}
      />,
    );
  }

  /**
   * Given a free agent the club values at €794,000
   * When the contract panel is open
   * Then the value is the exact amount, not "€794K".
   */
  it("names the market value exactly", () => {
    renderLongRunway();

    expect(screen.getByText(new RegExp(`Value ${formatExactMoney(794000)}`))).toBeInTheDocument();
  });

  /**
   * Given a cash runway of 923 weeks that becomes 40
   * When the contract panel is open
   * Then the long one reads in years and months (17 yr 9 mo) and the short one stays in weeks.
   */
  it("words a long cash runway in years and months", () => {
    renderLongRunway();

    expect(screen.getByText("Cash runway 17 yr 9 mo -> 40 weeks")).toBeInTheDocument();
  });

  /** The panel for a free agent the club expects to ask `expectedWage`. */
  function renderExpecting(expectedWage: VisibleExpectedWage) {
    render(
      <FreeAgentContractModal
        player={createPlayer()}
        teams={[createTeam()]}
        wage="6750"
        onWageChange={vi.fn()}
        expectedWage={expectedWage}
        contractLength="3"
        onContractLengthChange={vi.fn()}
        projection={createProjection()}
        feedback={null}
        statusMessage={null}
        statusClassName=""
        submitting={false}
        submitDisabled={false}
        onSubmit={vi.fn()}
        onClose={vi.fn()}
      />,
    );
  }

  /**
   * Given a free agent the club has no current report on, who would ask between 5,500 and 8,000
   * When the contract panel is open
   * Then both ends show beside the offer, with the weekly unit once, and describe its field
   */
  it("shows the range a stranger would ask in", () => {
    renderExpecting({ from: 5_500, to: 8_000 });

    const range = `Expected wage: ${formatExactMoney(5_500)}–${formatWeeklyWage(8_000)}`;
    expect(screen.getByText(range)).toBeInTheDocument();
    expect(screen.getByLabelText("Offered Wage")).toHaveAccessibleDescription(range);
  });

  /**
   * Given a free agent with a current report, who asks 6,500
   * When the contract panel is open
   * Then the one figure shows
   */
  it("shows the one figure a scouted free agent asks", () => {
    renderExpecting({ from: 6_500, to: null });

    expect(screen.getByText(`Expected wage: ${formatWeeklyWage(6_500)}`)).toBeInTheDocument();
  });
});
