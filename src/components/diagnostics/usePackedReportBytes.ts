import { useEffect, useState } from "react";

import { logError } from "../../lib/logger";
import { redactReportFields } from "../../services/reportService";

/**
 * The size of `report.md` as the bundle packs it: the player's text after the backend's redaction,
 * in UTF-8 bytes (#569). Asked of the backend because the redactor lives there; counting the raw
 * text here would show a home folder's worth of bytes that never leave.
 *
 * Null until the answer arrives, and while `active` is false, so the preview never shows a stale
 * size for text the player has since changed.
 */
export function usePackedReportBytes(text: string, active: boolean): number | null {
  const [bytes, setBytes] = useState<number | null>(null);

  useEffect(() => {
    setBytes(null);
    if (!active) return;
    let cancelled = false;
    void redactReportFields([text])
      .then(([packed = ""]) => {
        if (!cancelled) setBytes(new TextEncoder().encode(packed).length);
      })
      .catch((error: unknown) => {
        // Not fatal: the row goes without a size, as the others do until the backend answers.
        logError(`[report] could not size the report text: ${String(error)}`);
      });
    return () => {
      cancelled = true;
    };
  }, [text, active]);

  return bytes;
}
