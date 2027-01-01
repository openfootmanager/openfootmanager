import { useCallback, useEffect, useState } from "react";

import { logError } from "../../lib/logger";
import { redactReportFields } from "../../services/reportService";

export interface PackedReportBytes {
  /** Null until the answer arrives, while inactive, and after a failure. */
  bytes: number | null;
  /** The backend could not size the text; `retry` asks again. */
  failed: boolean;
  retry: () => void;
}

/**
 * The size of `report.md` as the bundle packs it: the player's text after the backend's redaction,
 * in UTF-8 bytes (#569). Asked of the backend because the redactor lives there; counting the raw
 * text here would show a home folder's worth of bytes that never leave.
 *
 * Null while `active` is false, so the preview never shows a stale size for text the player has
 * since changed. The preview takes consent only once this has a size, which is why a failure says
 * so and can be retried rather than leaving the row blank for good.
 */
export function usePackedReportBytes(text: string, active: boolean): PackedReportBytes {
  const [bytes, setBytes] = useState<number | null>(null);
  const [failed, setFailed] = useState(false);
  const [attempt, setAttempt] = useState(0);
  const retry = useCallback(() => setAttempt((previous) => previous + 1), []);

  // `attempt` is in the dependencies only to run the request again on a retry.
  useEffect(() => {
    setBytes(null);
    setFailed(false);
    if (!active) return;
    let cancelled = false;
    void redactReportFields([text])
      .then(([packed = ""]) => {
        if (!cancelled) setBytes(new TextEncoder().encode(packed).length);
      })
      .catch((error: unknown) => {
        logError(`[report] could not size the report text: ${String(error)}`);
        if (!cancelled) setFailed(true);
      });
    return () => {
      cancelled = true;
    };
  }, [text, active, attempt]);

  return { bytes, failed, retry };
}
