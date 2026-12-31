import { getYouthProspectValues } from "../services/scoutingService";
import type { VisibleValue } from "../store/generated/VisibleValue";
import { useYouthReportAnswer } from "./useYouthReportAnswer";

/**
 * The value of each prospect in one youth scouting report as the club may see it, by prospect id,
 * from the backend's one rule. It asks and forgets as `useYouthReportAnswer` says.
 */
export function useYouthProspectValues(
  messageId: string | null,
  revision: string,
): Readonly<Record<string, VisibleValue>> {
  return useYouthReportAnswer(getYouthProspectValues, messageId, revision);
}
