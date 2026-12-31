import { useTranslation } from "react-i18next";

import { formatBytes } from "../diagnostics/ReportBugModal.helpers";
import type { KeptCopies } from "./useKeptCopies";

/**
 * For the confirmation of a career's delete: says that the copies kept from before it was upgraded
 * go too (#1704). Nothing when it has none.
 */
export function KeptCopiesNotice({ copies }: { copies: KeptCopies }) {
  const { t, i18n } = useTranslation();

  // Mounted empty, so that the text is announced when it arrives.
  return (
    <p role="status" className="text-body text-fg-muted">
      {copies === "unknown" && t("menu.deleteKeptTooUnknown")}
      {typeof copies === "number" &&
        t("menu.deleteKeptToo", { size: formatBytes(copies, i18n.language) })}
    </p>
  );
}
