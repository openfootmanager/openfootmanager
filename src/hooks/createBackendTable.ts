import { useEffect, useState } from "react";

import { createSharedLoader } from "./sharedLoader";

const EMPTY: never[] = [];
// The table is the same for the whole session, so it has one key.
const TABLE_KEY = "table";

/**
 * A table the backend answers once for the session and every screen shares. Loading, sharing
 * between mounts and retrying are [`createSharedLoader`]'s; this adds only that the answer must be
 * a table.
 */
export function createBackendTable<T>(request: () => Promise<T[]>, what: string) {
  const loader = createSharedLoader<T[]>(async () => {
    const table = await request();
    // Anything but a table is a failed load: a screen indexes into what is shown.
    if (!Array.isArray(table)) throw new Error("the answer is not a table");
    return table;
  }, what);

  /** The table; empty until it arrives. */
  function useTable(): T[] {
    const [table, setTable] = useState<T[]>(loader.cached(TABLE_KEY) ?? EMPTY);
    useEffect(() => loader.subscribe(TABLE_KEY, setTable), []);
    return table;
  }

  return { useTable, reset: loader.reset };
}
