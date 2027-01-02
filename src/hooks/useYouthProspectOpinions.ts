import { getYouthProspectOpinions } from "../services/scoutingService";
import type { PotentialOpinion } from "../store/generated/PotentialOpinion";
import { useYouthReportAnswer } from "./useYouthReportAnswer";

/**
 * The reporting scout's opinion of each prospect in one youth scouting report, by prospect id,
 * from the backend's one rule. It asks and forgets as `useYouthReportAnswer` says.
 */
export function useYouthProspectOpinions(
  messageId: string | null,
  revision: string,
): Readonly<Record<string, PotentialOpinion>> {
  return useYouthReportAnswer(getYouthProspectOpinions, messageId, revision);
}
