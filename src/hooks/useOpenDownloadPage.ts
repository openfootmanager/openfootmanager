import { openUrl } from "@tauri-apps/plugin-opener";
import { useState } from "react";

import { logError } from "../lib/logger";

/**
 * Open a download page in the browser (#583). `unopened` turns true when the browser would not
 * open, so the caller shows the page's address instead; `onOpened` runs once it did open.
 */
export function useOpenDownloadPage(
  url: string,
  onOpened?: () => void,
): { open: () => void; unopened: boolean } {
  const [unopened, setUnopened] = useState(false);
  const open = () => {
    openUrl(url)
      .then(() => onOpened?.())
      .catch((error: unknown) => {
        logError(`[updater] could not open ${url}: ${String(error)}`);
        setUnopened(true);
      });
  };
  return { open, unopened };
}
