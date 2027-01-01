import type { StandingData } from "../store/gameStore";

/**
 * The backend sends a table in order. The second case breaks its rule on purpose: a screen that
 * sorts again would put Alpha first there.
 */
export function tableOrderCases() {
  const beta: StandingData = {
    team_id: "team-2",
    played: 3,
    won: 1,
    drawn: 1,
    lost: 1,
    goals_for: 6,
    goals_against: 5,
    points: 4,
  };
  const alpha = { ...beta, team_id: "team-1", won: 2, drawn: 0, points: 6 };
  return [
    { arrival: "the leader first", standings: [alpha, beta], order: ["Alpha FC", "Beta FC"] },
    { arrival: "the leader last", standings: [beta, alpha], order: ["Beta FC", "Alpha FC"] },
  ];
}
