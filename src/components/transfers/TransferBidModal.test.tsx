import { fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { describe, expect, it, vi } from "vitest";

import type { PlayerData, TeamData, TransferOfferData } from "../../store/gameStore";
import type { TransferBidProjectionData } from "../../services/transfersService";
import { formatExactMoney, formatWeeklyWage } from "../../lib/helpers";
import { useSettingsStore } from "../../store/settingsStore";
import TransferBidModal, { type TransferBidFormProps } from "./TransferBidModal";
import { parseMillionsInput } from "./TransfersTab.helpers";

// The language the mocked translation reports; a test sets it to read a date in another one.
const testLanguage = vi.hoisted(() => ({ current: "en" }));

vi.mock("react-i18next", () => ({
  initReactI18next: { type: "3rdParty", init: () => undefined },
  useTranslation: () => ({
    t: (key: string, params?: Record<string, string | number>) => {
      if (key === "transfers.makeBid") return "Make Transfer Bid";
      if (key === "transfers.playerValue") return `Value ${params?.value}`;
      if (key === "transfers.resumeNegotiationHint") return "Talks are still live with this club.";
      if (key === "transfers.bidAmount") return `Bid Amount (${params?.symbol})`;
      if (key === "transfers.bidAmountExact") return `That is ${params?.amount}`;
      if (key === "transfers.bidImpactTitle") return "Projected impact";
      if (key === "transfers.bidImpactTransferBudget") {
        return `Transfer budget ${params?.before} -> ${params?.after}`;
      }
      if (key === "transfers.bidImpactBalance") {
        return `Club balance ${params?.before} -> ${params?.after}`;
      }
      if (key === "transfers.bidImpactWagePressure") {
        return `Projected wage budget usage ${params?.percent}%`;
      }
      if (key === "transfers.bidImpactWageBill") {
        return `Weekly wage bill ${params?.before} -> ${params?.after}`;
      }
      if (key === "transfers.bidImpactWeeklyWageBudget") {
        return `Weekly wage budget ${params?.budget}`;
      }
      if (key === "transfers.bidImpactIncomingWage") {
        return `Incoming wage ${params?.wage}`;
      }
      if (key === "transfers.bidImpactOverTransferBudget") {
        return "This bid exceeds your transfer budget";
      }
      if (key === "transfers.talksResumeOn") {
        return `Talks can resume on ${params?.date}`;
      }
      if (key === "transfers.bidImpactOverWagePolicy") {
        return "The board would refuse his wage";
      }
      if (key === "transfers.bidImpactMayBreakWagePolicy") {
        return "The board would refuse the top of that range";
      }
      if (key === "transfers.bidImpactOverBalance") {
        return "This bid would push the club into debt";
      }
      if (key === "transfers.negotiationPulse") return "Negotiation pulse";
      if (key === "transfers.negotiationRound") return `Round ${params?.count}`;
      if (key === "transfers.negotiationPatience") return "Patience";
      if (key === "transfers.negotiationTension") return "Tension";
      if (key === "transfers.negotiationHistory") return "Recent exchange";
      if (key === "transfers.lastBidLabel") return "Your last bid";
      if (key === "transfers.lastClubSignalLabel") return "Their last signal";
      if (key === "transfers.bidAccepted") return "Bid accepted";
      if (key === "transfers.bidRejected") return "Bid rejected";
      if (key === "transfers.bidCountered") return "Bid countered";
      if (key === "transfers.submitBid") return "Submit Bid";
      if (key === "transfers.submitting") return "Submitting";
      if (key === "transfers.close") return "Close";
      if (key === "transfers.bidBlockedPendingRegistration") {
        return "Already agreed — awaiting registration";
      }
      return key;
    },
    i18n: { language: testLanguage.current },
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
    colors: {
      primary: "#111111",
      secondary: "#ffffff",
    },
    facilities: {
      training: 1,
      medical: 1,
      scouting: 1,
    },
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
    match_name: "J. Smith",
    full_name: "John Smith",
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
    team_id: "team-2",
    retired: false,
    contract_end: "2028-06-30",
    wage: 1000,
    market_value: 1000000,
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
    transfer_listed: true,
    loan_listed: false,
    transfer_offers: [],
    traits: [],
    ...overrides,
  };
}

function createOffer(overrides: Partial<TransferOfferData> = {}): TransferOfferData {
  return {
    id: "offer-1",
    from_team_id: "team-1",
    fee: 1200000,
    wage_offered: 0,
    last_manager_fee: 1000000,
    negotiation_round: 2,
    suggested_counter_fee: 1500000,
    status: "Pending",
    date: "2026-08-01",
    ...overrides,
  };
}

function createProjection(
  overrides: Partial<TransferBidProjectionData["projection"]> = {},
): TransferBidProjectionData["projection"] {
  return {
    transfer_budget_before: 2000000,
    transfer_budget_after: 800000,
    finance_before: 5000000,
    finance_after: 3800000,
    annual_wage_bill_before: 1000,
    annual_wage_bill_after: 2000,
    annual_wage_budget: 50000,
    current_weekly_wage_spend: 1000,
    projected_weekly_wage_spend: 2000,
    weekly_wage_budget: 5000,
    incoming_player_weekly_wage: 1000,
    projected_wage_budget_usage_pct: 4,
    exceeds_transfer_budget: false,
    exceeds_finance: false,
    blocked_by_wage_policy: false,
    ...overrides,
  };
}

describe("TransferBidModal", () => {
  // Regression: `bidResult` is a *decision* the UI switches on, and the reason a bid failed used
  // to be stuffed into the same variable — which only type-checked because the hook's catch was
  // `any`. Typing the catch properly made the screen show the literal word "error" instead of
  // what went wrong. This asserts the message reaches the user, so the two cannot be merged back.
  it("shows why a bid failed, not the word error", () => {
    render(
      <TransferBidModal
        bidTarget={createPlayer()}
        teams={[createTeam(), createTeam({ id: "team-2", name: "Seller FC" })]}
        bidAmount="1.5"
        onBidAmountChange={vi.fn()}
        myTeam={createTeam()}
        bidFee={1500000}
        bidProjection={createProjection()}
        bidFeedback={null}
        activeBidOffer={null}
        hasExistingOffer={false}
        bidResult={"error"}
        bidError="Your club cannot afford this fee."
        bidLoading={false}
        bidSubmitDisabled={false}
        onSubmit={vi.fn()}
        onClose={vi.fn()}
      />,
    );

    expect(screen.getByText("Your club cannot afford this fee.")).toBeInTheDocument();
    expect(screen.queryByText("error")).not.toBeInTheDocument();
  });

  /**
   * Given a player the club does not know, whose value arrives as a range
   * When the bid dialog is shown
   * Then both ends are shown, never one figure as if it were his value.
   */
  it("shows the range of a stranger's value", () => {
    render(
      <TransferBidModal
        bidTarget={createPlayer({ market_value: 2_000_000, market_value_to: 3_000_000 })}
        teams={[createTeam(), createTeam({ id: "team-2", name: "Seller FC" })]}
        bidAmount="2"
        onBidAmountChange={vi.fn()}
        myTeam={createTeam()}
        bidFee={2000000}
        bidProjection={createProjection()}
        bidFeedback={null}
        activeBidOffer={null}
        hasExistingOffer={false}
        bidResult={null}
        bidError={null}
        bidLoading={false}
        bidSubmitDisabled={false}
        onSubmit={vi.fn()}
        onClose={vi.fn()}
      />,
    );

    const range = `${formatExactMoney(2_000_000)}–${formatExactMoney(3_000_000)}`;
    expect(screen.getByText(range, { exact: false })).toBeInTheDocument();
  });

  /** The dialog for a bid whose preview is `overrides` on the usual one. */
  function renderPreview(overrides: Partial<TransferBidProjectionData["projection"]>) {
    render(
      <TransferBidModal
        bidTarget={createPlayer()}
        teams={[createTeam(), createTeam({ id: "team-2", name: "Seller FC" })]}
        bidAmount="1.5"
        onBidAmountChange={vi.fn()}
        myTeam={createTeam()}
        bidFee={1500000}
        bidProjection={createProjection(overrides)}
        bidFeedback={null}
        activeBidOffer={null}
        hasExistingOffer={false}
        bidResult={null}
        bidLoading={false}
        bidSubmitDisabled={false}
        onSubmit={vi.fn()}
        onClose={vi.fn()}
      />,
    );
  }

  /**
   * Given a stranger who would ask between 10,500 and 15,500, at a club that pays 50,000 a week
   * When his bid's impact is shown
   * Then his wage, the bill after and its share of the budget are ranges, so none gives his ask away
   */
  it("shows a stranger's wage and every figure it moves as ranges", () => {
    renderPreview({
      current_weekly_wage_spend: 50_000,
      projected_weekly_wage_spend: 60_500,
      projected_weekly_wage_spend_to: 65_500,
      incoming_player_weekly_wage: 10_500,
      incoming_player_weekly_wage_to: 15_500,
      projected_wage_budget_usage_pct: 76,
      projected_wage_budget_usage_pct_to: 82,
    });

    const range = (from: number, to: number) => `${formatExactMoney(from)}–${formatWeeklyWage(to)}`;
    expect(screen.getByText(`Incoming wage ${range(10_500, 15_500)}`)).toBeInTheDocument();
    expect(
      screen.getByText(`Weekly wage bill ${formatWeeklyWage(50_000)} -> ${range(60_500, 65_500)}`),
    ).toBeInTheDocument();
    expect(screen.getByText("Projected wage budget usage 76–82%")).toBeInTheDocument();
  });

  /**
   * Given a stranger whose wage the board would refuse only at the top of the range
   * When his bid's impact is shown
   * Then the panel warns of that, and does not say the board would refuse him
   */
  it("warns when only the top of the range breaks the wage policy", () => {
    renderPreview({ incoming_player_weekly_wage_to: 2_000, may_be_blocked_by_wage_policy: true });

    expect(screen.getByText("The board would refuse the top of that range")).toBeInTheDocument();
    expect(screen.queryByText("The board would refuse his wage")).not.toBeInTheDocument();
  });

  it("renders the active negotiation state for an existing offer", () => {
    render(
      <TransferBidModal
        bidTarget={createPlayer()}
        teams={[createTeam(), createTeam({ id: "team-2", name: "Seller FC" })]}
        bidAmount="1.5"
        onBidAmountChange={vi.fn()}
        myTeam={createTeam()}
        bidFee={1500000}
        bidProjection={createProjection()}
        bidFeedback={{
          mood: "firm",
          headline_key: "headline",
          detail_key: "detail",
          tension: 40,
          patience: 70,
          round: 2,
          params: { fee: "1500000" },
        }}
        activeBidOffer={createOffer()}
        hasExistingOffer={true}
        bidResult={"counter_offer"}
        bidLoading={false}
        bidSubmitDisabled={false}
        onSubmit={vi.fn()}
        onClose={vi.fn()}
      />,
    );

    expect(screen.getByText("John Smith")).toBeInTheDocument();
    expect(screen.getByRole("dialog", { name: "Make Transfer Bid" })).toBeInTheDocument();
    expect(screen.getByText("Talks are still live with this club.")).toBeInTheDocument();
    expect(screen.getByText("Recent exchange")).toBeInTheDocument();
    expect(screen.getByText("Bid countered")).toBeInTheDocument();
    expect(screen.getByText(/Transfer budget/)).toBeInTheDocument();
    // Wage impact now shows the weekly before → after breakdown with exact money
    // (not just a % and not abbreviated) (#300). Expected values are computed with
    // the same formatter the component uses, so the assertion stays locale-robust
    // while still catching abbreviation / interpolation / wrong-value regressions.
    expect(
      screen.getByText(`Weekly wage bill ${formatWeeklyWage(1000)} -> ${formatWeeklyWage(2000)}`),
    ).toBeInTheDocument();
    expect(screen.getByText(`Weekly wage budget ${formatWeeklyWage(5000)}`)).toBeInTheDocument();
    expect(screen.getByText(`Incoming wage ${formatWeeklyWage(1000)}`)).toBeInTheDocument();
  });

  /** Given nearby bid amounts formatVal would collapse, when the impact line renders, then both figures stay exact. */
  it("keeps nearby bid amounts distinct on the impact line", () => {
    render(
      <TransferBidModal
        bidTarget={createPlayer()}
        teams={[createTeam(), createTeam({ id: "team-2", name: "Seller FC" })]}
        bidAmount="6.127"
        onBidAmountChange={vi.fn()}
        myTeam={createTeam()}
        bidFee={6127}
        bidProjection={createProjection({
          transfer_budget_before: 6300,
          transfer_budget_after: 6127,
        })}
        bidFeedback={null}
        activeBidOffer={null}
        hasExistingOffer={false}
        bidResult={null}
        bidLoading={false}
        bidSubmitDisabled={false}
        onSubmit={vi.fn()}
        onClose={vi.fn()}
      />,
    );

    expect(
      screen.getByText(`Transfer budget ${formatExactMoney(6300)} -> ${formatExactMoney(6127)}`),
    ).toBeInTheDocument();
    expect(formatExactMoney(6127)).not.toBe(formatExactMoney(6300));
    expect(screen.queryByText(/€6K/)).not.toBeInTheDocument();
  });

  /**
   * Given the backend says the board would refuse the player's wage
   * When the bid panel shows the projection
   * Then the warning is there before anything is sent, and not when the wage is fine.
   */
  it("warns before sending when the board would refuse the wage", () => {
    const props = {
      bidTarget: createPlayer(),
      teams: [createTeam(), createTeam({ id: "team-2", name: "Seller FC" })],
      bidAmount: "1.5",
      onBidAmountChange: vi.fn(),
      myTeam: createTeam(),
      bidFee: 1500000,
      bidFeedback: null,
      activeBidOffer: null,
      hasExistingOffer: false,
      bidResult: null,
      bidLoading: false,
      bidSubmitDisabled: false,
      onSubmit: vi.fn(),
      onClose: vi.fn(),
    };
    const { rerender } = render(<TransferBidModal {...props} bidProjection={createProjection()} />);
    expect(screen.queryByText("The board would refuse his wage")).not.toBeInTheDocument();

    rerender(
      <TransferBidModal
        {...props}
        bidProjection={createProjection({ blocked_by_wage_policy: true })}
      />,
    );

    expect(screen.getByText("The board would refuse his wage")).toBeInTheDocument();
  });

  /**
   * Given the backend says talks are broken off until 28 August
   * When the bid panel shows
   * Then it says when talks can resume and offers no amount to bid and no submit.
   */
  /**
   * Given the player reads the game in German
   * When the bid panel names the day talks can resume
   * Then the date is in German ("Freitag, 28. August 2026"), not the English default.
   */
  it("writes the day talks can resume in the player's language", () => {
    testLanguage.current = "de";
    try {
      render(
        <TransferBidModal
          bidTarget={createPlayer()}
          teams={[createTeam(), createTeam({ id: "team-2", name: "Seller FC" })]}
          bidAmount="1.5"
          onBidAmountChange={vi.fn()}
          myTeam={createTeam()}
          bidFee={1500000}
          bidProjection={createProjection()}
          bidFeedback={null}
          activeBidOffer={null}
          hasExistingOffer={false}
          talksResumeOn="2026-08-28"
          bidResult={null}
          bidLoading={false}
          bidSubmitDisabled={true}
          onSubmit={vi.fn()}
          onClose={vi.fn()}
        />,
      );

      expect(screen.getByRole("status")).toHaveTextContent("Freitag, 28. August 2026");
    } finally {
      testLanguage.current = "en";
    }
  });

  it("replaces the form with the day talks can resume when they are broken off", () => {
    render(
      <TransferBidModal
        bidTarget={createPlayer()}
        teams={[createTeam(), createTeam({ id: "team-2", name: "Seller FC" })]}
        bidAmount="1.5"
        onBidAmountChange={vi.fn()}
        myTeam={createTeam()}
        bidFee={1500000}
        bidProjection={createProjection()}
        bidFeedback={null}
        activeBidOffer={null}
        hasExistingOffer={false}
        talksResumeOn="2026-08-28"
        bidResult={null}
        bidLoading={false}
        bidSubmitDisabled={true}
        onSubmit={vi.fn()}
        onClose={vi.fn()}
      />,
    );

    expect(screen.getByRole("status")).toHaveTextContent(/Talks can resume on .*2026/);
    expect(screen.queryByLabelText(/bid amount/i)).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /submit/i })).not.toBeInTheDocument();
  });

  /**
   * Given a manager who chose pounds and a £1,000,000 bid typed into the field, with the flow's
   *       stored fee deliberately different from that figure
   * When the dialog shows the amount
   * Then the label names the pound and the echo is the figure typed, £1,000,000: echoing the
   *      stored fee instead (which plain conversion would show as £1,032,000) is the #1489
   *      symptom this guards.
   */
  it("names the chosen currency and echoes the typed amount", () => {
    const currencies = {
      EUR: { code: "EUR", symbol: "€", exchange_rate: 1 },
      GBP: { code: "GBP", symbol: "£", exchange_rate: 0.86 },
    } as const;
    useSettingsStore.setState((state) => ({
      settings: { ...state.settings, currency: "GBP" },
      currency: currencies.GBP,
      supportedCurrencies: currencies,
    }));

    try {
      render(
        <TransferBidModal
          bidTarget={createPlayer()}
          teams={[createTeam(), createTeam({ id: "team-2", name: "Seller FC" })]}
          bidAmount="1"
          onBidAmountChange={vi.fn()}
          myTeam={createTeam()}
          bidFee={1200000}
          bidProjection={createProjection()}
          bidFeedback={null}
          activeBidOffer={null}
          hasExistingOffer={false}
          bidResult={null}
          bidLoading={false}
          bidSubmitDisabled={false}
          onSubmit={vi.fn()}
          onClose={vi.fn()}
        />,
      );

      expect(screen.getByLabelText("Bid Amount (£)")).toBeInTheDocument();
      expect(screen.getByText("That is £1,000,000")).toBeInTheDocument();
    } finally {
      useSettingsStore.setState((state) => ({
        settings: { ...state.settings, currency: "EUR" },
        currency: currencies.EUR,
        supportedCurrencies: currencies,
      }));
    }
  });

  it("wires input, submit, and close interactions through props", () => {
    const onBidAmountChange = vi.fn();
    const onSubmit = vi.fn();
    const onClose = vi.fn();

    render(
      <TransferBidModal
        bidTarget={createPlayer()}
        teams={[createTeam(), createTeam({ id: "team-2", name: "Seller FC" })]}
        bidAmount="1.0"
        onBidAmountChange={onBidAmountChange}
        myTeam={createTeam()}
        bidFee={1000000}
        bidProjection={createProjection()}
        bidFeedback={null}
        activeBidOffer={null}
        hasExistingOffer={false}
        bidResult={null}
        bidLoading={false}
        bidSubmitDisabled={false}
        onSubmit={onSubmit}
        onClose={onClose}
      />,
    );

    fireEvent.change(screen.getByLabelText(/Bid Amount/), {
      target: { value: "2.0" },
    });
    const submitButton = screen.getByRole("button", { name: "Submit Bid" });
    const closeButton = screen.getByRole("button", { name: "Close" });

    fireEvent.click(submitButton);
    fireEvent.click(closeButton);

    expect(onBidAmountChange).toHaveBeenCalledWith("2.0");
    expect(onSubmit).toHaveBeenCalledTimes(1);
    expect(onClose).toHaveBeenCalledTimes(1);
    expect(submitButton).toHaveAttribute("type", "button");
    expect(closeButton).toHaveAttribute("type", "button");
    expect(submitButton).not.toBeDisabled();
  });

  it("blocks and explains when the player already has a pending registration", () => {
    // Reachable from a profile / squad / scouting action even though the market
    // list hides such players. The form must self-block regardless of what the
    // parent passes for bidSubmitDisabled.
    const target = createPlayer({
      transfer_offers: [createOffer({ status: "PendingRegistration" })],
    });

    render(
      <TransferBidModal
        bidTarget={target}
        teams={[createTeam(), createTeam({ id: "team-2", name: "Seller FC" })]}
        bidAmount="1.0"
        onBidAmountChange={vi.fn()}
        myTeam={createTeam()}
        bidFee={1000000}
        bidProjection={createProjection()}
        bidFeedback={null}
        activeBidOffer={null}
        hasExistingOffer={false}
        bidResult={null}
        bidLoading={false}
        bidSubmitDisabled={false}
        onSubmit={vi.fn()}
        onClose={vi.fn()}
      />,
    );

    expect(screen.getByText("Already agreed — awaiting registration")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Submit Bid" })).toBeDisabled();
  });

  it("also blocks when the pending registration is a loan offer", () => {
    const target = createPlayer({
      transfer_offers: [],
      loan_offers: [
        {
          id: "loan-offer-1",
          from_team_id: "team-1",
          parent_team_id: "team-2",
          start_date: "2026-08-01",
          end_date: "2027-01-01",
          wage_contribution_pct: 75,
          status: "PendingRegistration",
          date: "2026-08-01",
        },
      ],
    });

    render(
      <TransferBidModal
        bidTarget={target}
        teams={[createTeam(), createTeam({ id: "team-2", name: "Seller FC" })]}
        bidAmount="1.0"
        onBidAmountChange={vi.fn()}
        myTeam={createTeam()}
        bidFee={1000000}
        bidProjection={createProjection()}
        bidFeedback={null}
        activeBidOffer={null}
        hasExistingOffer={false}
        bidResult={null}
        bidLoading={false}
        bidSubmitDisabled={false}
        onSubmit={vi.fn()}
        onClose={vi.fn()}
      />,
    );

    expect(screen.getByText("Already agreed — awaiting registration")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Submit Bid" })).toBeDisabled();
  });

  /**
   * Given a bid target whose `position` is the legacy bucket and whose natural position is granular
   * When the bid modal opens
   * Then the badge reads the granular position.
   */
  it("badges the player by their granular natural position", () => {
    render(
      <TransferBidModal
        bidTarget={createPlayer({ position: "Defender", natural_position: "LeftBack" })}
        teams={[createTeam(), createTeam({ id: "team-2", name: "Seller FC" })]}
        bidAmount="1.5"
        onBidAmountChange={vi.fn()}
        myTeam={createTeam()}
        bidFee={1500000}
        bidProjection={createProjection()}
        bidFeedback={null}
        activeBidOffer={null}
        hasExistingOffer={false}
        bidResult={null}
        bidError={null}
        bidLoading={false}
        bidSubmitDisabled={false}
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
      <TransferBidModal
        bidTarget={createPlayer()}
        teams={[createTeam()]}
        bidAmount="1.0"
        onBidAmountChange={vi.fn()}
        myTeam={createTeam()}
        bidFee={1000000}
        bidProjection={createProjection()}
        bidFeedback={null}
        activeBidOffer={null}
        hasExistingOffer={false}
        bidResult={null}
        bidLoading={false}
        bidSubmitDisabled={false}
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

  /**
   * Given a player the club values at €794,000
   * When the bid panel names his value
   * Then it is the exact amount, like every figure the bid is decided on, and not "€794K".
   */
  it("names the market value exactly", () => {
    render(
      <TransferBidModal
        bidTarget={createPlayer({ market_value: 794000 })}
        teams={[createTeam(), createTeam({ id: "team-2", name: "Seller FC" })]}
        bidAmount="0.794"
        onBidAmountChange={vi.fn()}
        myTeam={createTeam()}
        bidFee={794000}
        bidProjection={createProjection()}
        bidFeedback={null}
        activeBidOffer={null}
        hasExistingOffer={false}
        bidResult={null}
        bidLoading={false}
        bidSubmitDisabled={false}
        onSubmit={vi.fn()}
        onClose={vi.fn()}
      />,
    );

    expect(screen.getByText(new RegExp(`Value ${formatExactMoney(794000)}`))).toBeInTheDocument();
  });

  /**
   * Given a bid typed as 1.234567 in a field that counts in millions
   * When the panel is open
   * Then it says what that is in full figures, so the unit of the field cannot be mistaken; with no
   *      amount it says nothing.
   */
  it("says what the typed amount is in full figures", () => {
    const props: Omit<TransferBidFormProps, "bidAmount" | "bidFee"> = {
      bidTarget: createPlayer(),
      teams: [createTeam(), createTeam({ id: "team-2", name: "Seller FC" })],
      onBidAmountChange: vi.fn(),
      myTeam: createTeam(),
      bidProjection: createProjection(),
      bidFeedback: null,
      activeBidOffer: null,
      hasExistingOffer: false,
      bidResult: null,
      bidLoading: false,
      bidSubmitDisabled: false,
      onSubmit: vi.fn(),
      onClose: vi.fn(),
    };
    const { rerender } = render(
      <TransferBidModal {...props} bidAmount="1.234567" bidFee={1234567} />,
    );

    expect(screen.getByText(`That is ${formatExactMoney(1234567)}`)).toBeInTheDocument();

    rerender(<TransferBidModal {...props} bidAmount="" bidFee={null} />);

    expect(screen.queryByText(/^That is /)).toBeNull();
  });

  /**
   * Given an exact amount the field now opens at (30,000 euros is 0.03 million, 794,000 is 0.794)
   * When the field is checked against its own constraints
   * Then it is valid: a step of a tenth of a million would call both off-step and snap them to the
   *      grid when an arrow key is pressed.
   */
  it.each(["0.03", "0.794", "1.234567"])("accepts the exact amount %s in the field", (amount) => {
    render(
      <TransferBidModal
        bidTarget={createPlayer()}
        teams={[createTeam(), createTeam({ id: "team-2", name: "Seller FC" })]}
        bidAmount={amount}
        onBidAmountChange={vi.fn()}
        myTeam={createTeam()}
        bidFee={Math.round(Number(amount) * 1_000_000)}
        bidProjection={createProjection()}
        bidFeedback={null}
        activeBidOffer={null}
        hasExistingOffer={false}
        bidResult={null}
        bidLoading={false}
        bidSubmitDisabled={false}
        onSubmit={vi.fn()}
        onClose={vi.fn()}
      />,
    );
    const field = screen.getByLabelText(/Bid Amount/) as HTMLInputElement;

    expect(field).toHaveAttribute("step", "any");
    expect(field.validity.stepMismatch).toBe(false);
  });

  /**
   * Given the bid field showing 2 (million) or 0.03, with the amount and fee held by a parent
   * When ArrowUp is pressed
   * Then the amount moves by a tenth of a million (2.1, 0.13) and the fee follows it exactly
   *      (2,100,000 and 130,000 euros); ArrowDown moves it back, and below nothing it stops at 0.
   */
  it.each([
    ["2", "2.1", 2100000],
    ["0.03", "0.13", 130000],
  ])("steps %s by a tenth of a million with the arrow keys", (start, stepped, fee) => {
    function Parent(): React.JSX.Element {
      const [amount, setAmount] = useState(start);
      return (
        <TransferBidModal
          bidTarget={createPlayer()}
          teams={[createTeam(), createTeam({ id: "team-2", name: "Seller FC" })]}
          bidAmount={amount}
          onBidAmountChange={setAmount}
          myTeam={createTeam()}
          bidFee={parseMillionsInput(amount)}
          bidProjection={createProjection()}
          bidFeedback={null}
          activeBidOffer={null}
          hasExistingOffer={false}
          bidResult={null}
          bidLoading={false}
          bidSubmitDisabled={false}
          onSubmit={vi.fn()}
          onClose={vi.fn()}
        />
      );
    }
    render(<Parent />);
    const field = screen.getByLabelText(/Bid Amount/);

    fireEvent.keyDown(field, { key: "ArrowUp" });

    expect(field).toHaveValue(Number(stepped));
    expect(screen.getByText(`That is ${formatExactMoney(fee)}`)).toBeInTheDocument();

    fireEvent.keyDown(field, { key: "ArrowDown" });

    expect(field).toHaveValue(Number(start));
  });
});
