import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";

import { logError } from "../../lib/logger";
import { bytesKeptFromBeforeUpgrades } from "../../services/keptSaveCopiesService";
import { formatBytes } from "../diagnostics/ReportBugModal.helpers";

/**
 * For the confirmation of a career's delete: says that the copies kept from before it was upgraded
 * go too (#1704). Nothing when it has none.
 */
export function KeptCopiesNotice({ saveId }: { saveId: string }) {
  const { t, i18n } = useTranslation();
  const [bytes, setBytes] = useState<number | null>(null);

  useEffect(() => {
    let isShown = true;
    bytesKeptFromBeforeUpgrades(saveId)
      .then((kept) => {
        if (isShown) setBytes(kept ?? null);
      })
      .catch((error: unknown) => {
        logError(`[saves] could not read what is kept of ${saveId}: ${String(error)}`);
      });
    return () => {
      isShown = false;
    };
  }, [saveId]);

  // Mounted empty, so that the text is announced when it arrives.
  return (
    <p role="status" className="text-body text-fg-muted">
      {bytes === null ? "" : t("menu.deleteKeptToo", { size: formatBytes(bytes, i18n.language) })}
    </p>
  );
}
