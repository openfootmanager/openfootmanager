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
 * `ids`: the club's players the query lets through, or `null` when nothing narrows the squad or no
 * answer has come yet (the roster shows everyone). It is asked again when the query or `revision`
 * changes, and a late answer to an older question is dropped.
 */
export function useSquadMatches(
  query: SquadListQuery,
  revision: string,
): { ids: ReadonlySet<string> | null; error: string | null } {
  const active = isSquadQueryActive(query);
  const key = JSON.stringify(query);
  const [answer, setAnswer] = useState<ReadonlySet<string> | null>(null);
  const [error, setError] = useState<string | null>(null);

  // `key` and `revision` are the triggers: the query is read as it is when they change.
  useEffect(() => {
    if (!active) {
      setAnswer(null);
      setError(null);
      return;
    }
    let current = true;
    fetchPlayersPage(squadPageQuery(query))
      .then((page) => {
        if (!current) return;
        setAnswer(new Set(page.items.map((item) => item.id)));
        setError(null);
      })
      .catch((failure) => {
        if (!current) return;
        setError(resolveTranslatedErrorMessage(getErrorMessage(failure)));
      });
    return () => {
      current = false;
    };
  }, [key, revision, active]);

  return { ids: active ? answer : null, error: active ? error : null };
}
