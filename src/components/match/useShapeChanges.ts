// Formation and play style changes a manager makes in a live match, and the engine's refusal of one.
//
// Scaffold for the red tests: it sends nothing and keeps nothing.
import type { MatchSnapshot } from "./types";

export function useShapeChanges(
  _side: "Home" | "Away" | null,
  _onSnapshot: (snapshot: MatchSnapshot) => void,
) {
  return {
    failure: null as string | null,
    changeFormation: async (_formation: string) => {},
    changePlayStyle: async (_playStyle: string) => {},
  };
}
