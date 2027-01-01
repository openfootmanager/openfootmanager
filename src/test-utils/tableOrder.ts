import type { StandingData } from "../store/gameStore";

/** Beta arrives first so an exact tie distinguishes input order from name or ID order. */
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
  const alpha = { ...beta, team_id: "team-1" };
  return [
    {
      rule: "points before goal difference",
      standings: [beta, { ...alpha, won: 2, drawn: 0, points: 6, goals_for: 5 }],
      order: ["Alpha FC", "Beta FC"],
    },
    {
      rule: "goal difference before goals scored",
      standings: [beta, { ...alpha, goals_for: 4, goals_against: 2 }],
      order: ["Alpha FC", "Beta FC"],
    },
    {
      rule: "goals scored at equal points and goal difference",
      standings: [beta, { ...alpha, goals_for: 7, goals_against: 6 }],
      order: ["Alpha FC", "Beta FC"],
    },
    {
      rule: "arrival order for an exact tie",
      standings: [beta, alpha],
      order: ["Beta FC", "Alpha FC"],
    },
  ];
}
