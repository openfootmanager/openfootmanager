import { useEffect, useState } from "react";

import { logError } from "../../lib/logger";
import { bytesKeptFromBeforeUpgrades } from "../../services/keptSaveCopiesService";

/** How many bytes the copies of a career take, `null` for no copies, or that nobody can tell. */
export type KeptCopies = number | null | "looking" | "unknown";

/**
 * The copies kept of a career from before it was upgraded, for the confirmation of its delete, which
 * takes them too (#1704). While it is `"looking"` the delete has to wait: the lookup can stand behind
 * a career being loaded, and the player would confirm before being told.
 */
export function useKeptCopies(saveId: string): KeptCopies {
  const [copies, setCopies] = useState<KeptCopies>("looking");

  useEffect(() => {
    let isShown = true;
    setCopies("looking");
    bytesKeptFromBeforeUpgrades(saveId)
      .then((bytes) => {
        if (isShown) setCopies(bytes ?? null);
      })
      .catch((error: unknown) => {
        logError(`[saves] could not read what is kept of ${saveId}: ${String(error)}`);
        if (isShown) setCopies("unknown");
      });
    return () => {
      isShown = false;
    };
  }, [saveId]);

  return copies;
}
