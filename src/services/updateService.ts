import { invoke } from "@tauri-apps/api/core";

import type { UpdateOffer } from "../store/generated/UpdateOffer";

/**
 * The update this build's own channel offers, or `null`: when the player has not turned on online
 * features and the automatic check, a career is open, this launch already looked, or there is
 * nothing newer (#583). The backend decides all of it; the main menu only shows the answer.
 */
export function checkForUpdate(): Promise<UpdateOffer | null> {
  return invoke<UpdateOffer | null>("check_for_update");
}

/**
 * Install the update the player was shown, `version` being the one they confirmed, then relaunch.
 * On success the game restarts, so the promise only settles when the install did not finish: it
 * failed, or a career opened and the restart was held (`be.error.update.restartHeld`).
 */
export function installUpdate(version: string): Promise<void> {
  return invoke<void>("install_update", { version });
}

/**
 * The player answered the offer without installing ("Later", or closing it): no main menu offers
 * this launch's update again. A menu that merely went away answers nothing.
 */
export function dismissUpdate(): Promise<void> {
  return invoke<void>("dismiss_update");
}
