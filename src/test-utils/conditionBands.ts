import type { ConditionStatus } from "../store/types";

/**
 * Stands in for the backend's condition bands in component tests, which mock `invoke` and so never
 * reach Rust. It cuts where `ofm_core::training` does (25, 40, 75); the rule itself is tested in
 * Rust, and the hook that reads the real table in `useConditionBands.test.ts`.
 */
export function cannedConditionStatus(condition: number): ConditionStatus {
  if (condition < 25) {
    return { band: "Critical", label_key: "be.condition.critical", tone: "bad" };
  }
  if (condition < 40) {
    return { band: "Exhausted", label_key: "be.condition.exhausted", tone: "low" };
  }
  if (condition < 75) {
    return { band: "Tiring", label_key: "be.condition.tiring", tone: "fair" };
  }
  return { band: "Fresh", label_key: "be.condition.fresh", tone: "good" };
}

/** The module a test passes to `vi.mock("…/hooks/useConditionBands", …)`. */
export function cannedConditionBandsModule(): {
  useConditionBands: () => (condition: number) => ConditionStatus | undefined;
  resetConditionBandsCache: () => void;
} {
  return { useConditionBands: () => cannedConditionStatus, resetConditionBandsCache: () => {} };
}
