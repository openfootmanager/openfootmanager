import type { TFunction } from "i18next";

import type { TimeBlocker } from "../store/generated/TimeBlocker";
import { resolveBackendText } from "./backendI18n";

/** Translates a backend-supplied tab name (e.g. "Squad") to a localized label. */
export function getBlockerTabLabel(t: TFunction, tab: string): string {
  const key = `dashboard.${tab.charAt(0).toLowerCase()}${tab.slice(1)}`;
  const resolved = t(key);
  return resolved === key ? tab : resolved;
}

/** What a blocker says, in the player's language. */
export function getBlockerText(blocker: TimeBlocker): string {
  return resolveBackendText(blocker.text_key, "", blocker.text_params);
}
