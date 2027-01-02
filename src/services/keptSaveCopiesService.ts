import { invoke } from "@tauri-apps/api/core";

/**
 * How many bytes are kept of a career from before it was upgraded, or `null` when nothing is.
 * Deleting the career deletes that too (#1704).
 */
export function bytesKeptFromBeforeUpgrades(saveId: string): Promise<number | null> {
  return invoke<number | null>("get_bytes_kept_from_before_upgrades", { saveId });
}
