import { useEffect, useState } from "react";

const EMPTY: never[] = [];

/**
 * A table the backend answers once for the session and every screen shares. A screen mounts the
 * hook once per row, so one request serves every mount. A failed request is dropped so the next
 * mount asks again; whichever request finally succeeds hands the table to every mount, including
 * one whose own request failed.
 */
export function createBackendTable<T>(request: () => Promise<T[]>, what: string) {
  let pending: Promise<T[]> | null = null;
  let resolved: T[] | null = null;
  const mounted = new Set<(table: T[]) => void>();

  function load(): Promise<T[]> {
    // Through a promise, so that a request that throws outright is a failed load like any other.
    pending ??= new Promise<T[]>((resolve) => resolve(request()))
      .then((table) => {
        // Anything but a table is a failed load: a screen indexes into what is shown.
        if (!Array.isArray(table)) throw new Error("the answer is not a table");
        resolved = table;
        for (const show of mounted) show(table);
        return table;
      })
      .catch((error: unknown) => {
        pending = null;
        throw error;
      });
    return pending;
  }

  /** The table; empty until it arrives. */
  function useTable(): T[] {
    const [table, setTable] = useState<T[]>(resolved ?? EMPTY);

    useEffect(() => {
      mounted.add(setTable);
      // The table can land between this mount's render and its effect; nothing would tell it then.
      if (resolved) setTable(resolved);
      load().catch((error: unknown) => {
        console.error(`Failed to load the ${what}:`, error);
      });
      return () => {
        mounted.delete(setTable);
      };
    }, []);

    return table;
  }

  /** Forget the loaded table, so a test can start from the first request again. */
  function reset(): void {
    pending = null;
    resolved = null;
    mounted.clear();
  }

  return { useTable, reset };
}
