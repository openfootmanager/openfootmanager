import type { JSX } from "react";

import type { BidNegotiationStatusData } from "../../services/transfersService";
import type { GameStateData, PlayerData, TeamData } from "../../store/gameStore";
import { createSeasonContext } from "../../test-utils/factories";
import { useTransferBidFlow } from "./useTransferBidFlow";

export function pendingAnswer() {
  let release!: () => void;
  const ready = new Promise<void>((resolve) => {
    release = resolve;
  });
  return { ready, release };
}

export const resumedFeedback = {
  mood: "guarded" as const,
  headline_key: "transfers.resumeNegotiationHeadline",
  detail_key: "transfers.resumeNegotiationDetail",
  tension: 7,
  patience: 93,
  round: 2,
  params: { fee: "1150000" },
};

export const noNegotiation: BidNegotiationStatusData = {
  offer_id: null,
  continues_talks: false,
  talks_resume_on: null,
};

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

export function createPlayer(overrides: Partial<PlayerData> = {}): PlayerData {
  return {
    id: "player-market-1",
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
    market_value: 1500000,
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

export function createGameState(players: PlayerData[] = [createPlayer()]): GameStateData {
  return {
    season_context: createSeasonContext(),
    clock: {
      current_date: "2026-08-01T12:00:00Z",
      start_date: "2026-07-01T12:00:00Z",
    },
    manager: {
      display_name: "Jane Doe",
      id: "manager-1",
      first_name: "Jane",
      last_name: "Doe",
      date_of_birth: "1980-01-01",
      nationality: "England",
      reputation: 50,
      satisfaction: 50,
      fan_approval: 50,
      team_id: "team-1",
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
    teams: [
      createTeam(),
      createTeam({
        id: "team-2",
        name: "Seller FC",
        short_name: "SEL",
        manager_id: "manager-2",
      }),
    ],
    players,
    staff: [],
    messages: [],
    news: [],
    league: {
      id: "league-1",
      name: "Premier Division",
      season: 1,
      fixtures: [],
      standings: [],
    },
    scouting_assignments: [],
    board_objectives: [],
  };
}

export function HookHarness({
  gameState,
  target,
}: {
  gameState: GameStateData;
  target: PlayerData;
}): JSX.Element {
  const {
    bidAmount,
    bidResult,
    bidSubmitDisabled,
    setBidAmount,
    openBidNegotiation,
    handleMakeBid,
    activeBidOffer,
    hasExistingOffer,
    talksResumeOn,
    bidFeedback,
  } = useTransferBidFlow({ gameState });

  return (
    <div>
      <button type="button" onClick={() => openBidNegotiation(target)}>
        Open
      </button>
      <label htmlFor="bid-amount">Bid amount</label>
      <input
        id="bid-amount"
        value={bidAmount}
        onChange={(event) => setBidAmount(event.target.value)}
      />
      <button type="button" onClick={() => void handleMakeBid()}>
        Submit
      </button>
      <output aria-label="live-round">{activeBidOffer?.negotiation_round ?? "none"}</output>
      <output aria-label="feedback">{bidFeedback?.headline_key ?? "none"}</output>
      <output aria-label="tension">{bidFeedback?.tension ?? "none"}</output>
      <output aria-label="has-existing">{String(hasExistingOffer)}</output>
      <output aria-label="resume-on">{talksResumeOn ?? "none"}</output>
      <output aria-label="submit-disabled">{String(bidSubmitDisabled)}</output>
      <output aria-label="bid-result">{bidResult ?? "idle"}</output>
    </div>
  );
}

export function previewAnswer(
  overrides: { blocked_by_wage_policy?: boolean; may_be_blocked_by_wage_policy?: boolean } = {},
) {
  return {
    projection: {
      transfer_budget_before: 2000000,
      transfer_budget_after: 500000,
      finance_before: 5000000,
      finance_after: 3500000,
      annual_wage_bill_before: 1000,
      annual_wage_bill_after: 2000,
      annual_wage_budget: 50000,
      current_weekly_wage_spend: 20,
      projected_weekly_wage_spend: 40,
      weekly_wage_budget: 960,
      incoming_player_weekly_wage: 20,
      projected_wage_budget_usage_pct: 4,
      exceeds_transfer_budget: false,
      exceeds_finance: false,
      blocked_by_wage_policy: false,
      ...overrides,
    },
  };
}
