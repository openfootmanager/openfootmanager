import type { MoraleStatus } from "../store/generated/MoraleStatus";

/** Test-only reply to get_morale_bands. The page fixture checks every entry against ofm_core::morale. */
export const cannedMoraleBands = Array.from({ length: 101 }, (_, score): MoraleStatus => {
  if (score < 30) {
    return { label_key: "tactics.moraleLevels.veryPoor", tone: "bad", low: true, high: false };
  }
  if (score < 40) {
    return { label_key: "tactics.moraleLevels.poor", tone: "low", low: true, high: false };
  }
  if (score < 61) {
    return { label_key: "tactics.moraleLevels.okay", tone: "fair", low: false, high: false };
  }
  if (score < 80) {
    return { label_key: "tactics.moraleLevels.good", tone: "good", low: false, high: false };
  }
  return { label_key: "tactics.moraleLevels.veryGood", tone: "top", low: false, high: true };
});
