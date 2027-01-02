import {
  getYouthProspectOpinions,
  getYouthProspectValues,
  getYouthProspectWages,
} from "../services/scoutingService";
import type { PotentialOpinion } from "../store/generated/PotentialOpinion";
import type { VisibleExpectedWage } from "../store/generated/VisibleExpectedWage";
import type { VisibleValue } from "../store/generated/VisibleValue";
import { useYouthReportAnswer } from "./useYouthReportAnswer";

/** What the club may know of the youngsters on the shortlist, each by prospect id. */
export interface ShortlistFigures {
  opinions: Readonly<Record<string, PotentialOpinion>>;
  wages: Readonly<Record<string, VisibleExpectedWage>>;
  values: Readonly<Record<string, VisibleValue>>;
}

const SEPARATOR = "\n";

/** Asks `ask` about every letter in `letters`, and puts the answers together. */
function ofEveryLetter<T>(ask: (messageId: string) => Promise<Readonly<Record<string, T>>>) {
  return async (letters: string): Promise<Readonly<Record<string, T>>> =>
    Object.assign({}, ...(await Promise.all(letters.split(SEPARATOR).map(ask))));
}

const askOpinions = ofEveryLetter(getYouthProspectOpinions);
const askWages = ofEveryLetter(getYouthProspectWages);
const askValues = ofEveryLetter(getYouthProspectValues);

/**
 * The scout's opinion, the wage and the value of every youngster in the shortlist's letters, asked
 * once a letter however often the list draws them. It forgets as `useYouthReportAnswer` says.
 */
export function useShortlistFigures(
  messageIds: readonly string[],
  revision: string,
): ShortlistFigures {
  const letters = messageIds.length > 0 ? messageIds.join(SEPARATOR) : null;
  return {
    opinions: useYouthReportAnswer(askOpinions, letters, revision),
    wages: useYouthReportAnswer(askWages, letters, revision),
    values: useYouthReportAnswer(askValues, letters, revision),
  };
}
