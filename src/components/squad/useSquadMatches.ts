// Who of the squad passes the shared player filters, as the backend's one players query answers.
import { useEffect, useState } from "react";

import { fetchPlayersPage, type PlayersPageQuery } from "../../services/playersService";
import { getErrorMessage, resolveTranslatedErrorMessage } from "../../utils/errorMessage";
import { isSquadQueryActive, type SquadListQuery } from "./SquadRosterView.state";

/** More than any squad holds: the answer is one page of ids, never a paged list. */
const WHOLE_SQUAD = 1000;

/** The players query for the squad: the user's own club, everyone on one page. */
export function squadPageQuery(query: SquadListQuery): PlayersPageQuery {
  return {
    ...query,
    position: null,
    value_min: null,
    value_max: null,
    in_budget: false,
    scope: "own",
    team_id: null,
    status: "all",
    sort_key: "name",
    sort_asc: true,
    page: 1,
    page_size: WHOLE_SQUAD,
  };
}

/**
 * `ids`: the club's players the query lets through, or `null` when nothing narrows the squad or the
 * answer to this question has not come (the roster shows everyone). It is asked again when the query
 * or `revision` changes; an answer, or a failure, counts only for the question it was asked for.
 */
export function useSquadMatches(
  query: SquadListQuery,
  revision: string,
): { ids: ReadonlySet<string> | null; error: string | null } {
  const active = isSquadQueryActive(query);
  // What is being asked now: the query and the state of the game it is asked about.
  const question = JSON.stringify([query, revision]);
  const [answer, setAnswer] = useState<{
    question: string;
    ids: ReadonlySet<string> | null;
    error: string | null;
  } | null>(null);

  // `question` is the trigger: the query is read as it is when it changes.
  useEffect(() => {
    if (!active) return;
    let current = true;
    fetchPlayersPage(squadPageQuery(query))
      .then((page) => {
        if (!current) return;
        setAnswer({ question, ids: new Set(page.items.map((item) => item.id)), error: null });
      })
      .catch((failure) => {
        if (!current) return;
        const error = resolveTranslatedErrorMessage(getErrorMessage(failure));
        setAnswer({ question, ids: null, error });
      });
    return () => {
      current = false;
    };
  }, [question, active]);

  const current = active && answer?.question === question ? answer : null;
  return { ids: current?.ids ?? null, error: current?.error ?? null };
}
