import { render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import type { PlayerData } from "../../store/gameStore";
import HomePlayerMomentumCard from "./HomePlayerMomentumCard";

vi.mock("react-i18next", () => ({
  initReactI18next: { type: "3rdParty", init: () => undefined },
  useTranslation: () => ({
    t: (key: string) => {
      if (key === "dashboard.squad") return "Squad";
      if (key === "common.morale") return "Morale";
      return key;
    },
  }),
}));

vi.mock("../../hooks/useMoraleBands", () => ({
  useMoraleBands: () => ({
    88: { label_key: "tactics.moraleLevels.veryGood", tone: "top" },
    30: { label_key: "tactics.moraleLevels.poor", tone: "low" },
  }),
}));

function createPlayer(overrides: Partial<PlayerData> = {}): PlayerData {
  return {
    id: "player-1",
    match_name: "J. Smith",
    full_name: "John Smith",
    date_of_birth: "2000-01-01",
    nationality: "BR",
    position: "Forward",
    natural_position: "Forward",
    alternate_positions: [],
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
    condition: 80,
    morale: 88,
    injury: null,
    team_id: "team-1",
    retired: false,
    contract_end: null,
    wage: 0,
    market_value: 0,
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

describe("HomePlayerMomentumCard", () => {
  /** Given two groups, when Home shows morale, then it names both levels without claiming a trend. */
  it("shows both morale levels", () => {
    render(
      <HomePlayerMomentumCard
        hotPlayers={[createPlayer()]}
        coldPlayers={[createPlayer({ id: "player-2", full_name: "Cold Player", morale: 30 })]}
      />,
    );

    expect(screen.getByText("Morale")).toBeInTheDocument();
    expect(
      screen.getByText("tactics.moraleLevels.veryGood").closest('[class~="@container/morale"]'),
    ).toBeInTheDocument();
    expect(screen.getByText("tactics.moraleLevels.veryGood")).toBeInTheDocument();
    expect(screen.getByText("tactics.moraleLevels.poor")).toBeInTheDocument();
    expect(screen.getByText("John Smith")).toBeInTheDocument();
    expect(screen.getByText("Cold Player")).toBeInTheDocument();
  });

  /**
   * Given players whose `position` is the legacy bucket and whose natural position is granular
   * When the card lists the high and low morale players
   * Then both badges read the granular position.
   */
  it("badges players by their granular natural position", () => {
    const granular = { position: "Defender", natural_position: "LeftBack" };

    render(
      <HomePlayerMomentumCard
        hotPlayers={[createPlayer(granular)]}
        coldPlayers={[createPlayer({ id: "player-2", morale: 30, ...granular })]}
      />,
    );

    expect(screen.getAllByText("common.posAbbr.LeftBack")).toHaveLength(2);
    expect(screen.queryByText("common.posAbbr.Defender")).not.toBeInTheDocument();
  });
});
