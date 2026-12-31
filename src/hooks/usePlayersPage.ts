import { useCallback, useEffect, useState } from "react";

import {
  fetchPlayersPage,
  type PlayersPage,
  type PlayersPageQuery,
} from "../services/playersService";
import { getErrorMessage, resolveTranslatedErrorMessage } from "../utils/errorMessage";

/**
 * One filtered, sorted, paged list of players, answered by the backend for every screen that
 * lists them. The query is state; `patchQuery` changes it and goes back to page 1 unless the
 * change is the page itself; `refetch` asks again for the same query after the game changed.
 * An answer to an older query is dropped, so a slow response never overwrites a newer page.
 *
 * `revision` names the state of the game the page is asked about (see `knowledgeRevision`): the
 * hook asks again when it moves, and `answeredRevision` says which one the page it holds answers,
 * so a screen can refuse an answer about another club or career while the next is on its way.
 *
 * `onQueryChange` is told the query on screen, for an owner that hands it back as `initialQuery`
 * when the list is opened again.
 */
export function usePlayersPage(
  initialQuery: PlayersPageQuery,
  revision = "",
  onQueryChange?: (query: PlayersPageQuery) => void,
) {
  const [query, setQuery] = useState<PlayersPageQuery>(initialQuery);
  const [answer, setAnswer] = useState<{
    query: PlayersPageQuery;
    revision: string;
    page: PlayersPage;
  } | null>(null);
  // Transfers switches between lists in place. A failed market request is no error on Offers.
  const [failure, setFailure] = useState<{
    scope: PlayersPageQuery["scope"];
    message: string;
  } | null>(null);
  const [refetchKey, setRefetchKey] = useState(0);

  const patchQuery = useCallback((patch: Partial<PlayersPageQuery>) => {
    setQuery((current) => ({ ...current, ...patch, ...("page" in patch ? {} : { page: 1 }) }));
  }, []);

  const refetch = useCallback(() => setRefetchKey((key) => key + 1), []);

  useEffect(() => {
    onQueryChange?.(query);
  }, [query, onQueryChange]);

  useEffect(() => {
    let cancelled = false;
    fetchPlayersPage(query)
      .then((result) => {
        if (cancelled) return;
        // The revision the request was made under, not the one current when it lands.
        setAnswer({ query, revision, page: result });
        setFailure(null);
      })
      .catch((error) => {
        if (cancelled) return;
        setFailure({
          scope: query.scope,
          message: resolveTranslatedErrorMessage(getErrorMessage(error)),
        });
      });
    return () => {
      cancelled = true;
    };
  }, [query, refetchKey, revision]);

  // A game update can leave fewer players than the page the user is on (a day passes, a scout is
  // sent): the backend then answers that page empty, and pagination hides once one page is left.
  // Move the query back to the last page that has rows.
  useEffect(() => {
    if (answer === null || answer.query !== query) return;
    const lastPage = Math.max(1, Math.ceil(answer.page.total / query.page_size));
    if (query.page > lastPage) {
      setQuery((current) => (current.page > lastPage ? { ...current, page: lastPage } : current));
    }
  }, [answer, query]);

  // `answeredQuery` is the query the slice answers: a screen that swaps the kind of list can tell
  // the old list from the new one while the new one is still on its way.
  return {
    query,
    patchQuery,
    slice: answer?.page ?? null,
    answeredQuery: answer?.query ?? null,
    answeredRevision: answer?.revision ?? null,
    error: failure?.scope === query.scope ? failure.message : null,
    refetch,
  };
}
