import { getYouthProspectWages } from "../services/scoutingService";
import type { VisibleExpectedWage } from "../store/generated/VisibleExpectedWage";
import { useYouthReportAnswer } from "./useYouthReportAnswer";

/**
 * The weekly wage of each prospect in one youth scouting report as a range, by prospect id, from
 * the backend's one rule. It asks and forgets as `useYouthReportAnswer` says.
 */
export function useYouthProspectWages(
  messageId: string | null,
  revision: string,
): Readonly<Record<string, VisibleExpectedWage>> {
  return useYouthReportAnswer(getYouthProspectWages, messageId, revision);
}
