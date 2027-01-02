import { invoke } from "@tauri-apps/api/core";

import type { ChannelSwitchPlan } from "../store/generated/ChannelSwitchPlan";
import type { SwitchOutcome } from "../store/generated/SwitchOutcome";

/**
 * Where a channel switch goes from this build, how this build gets the other one, and that
 * channel's download page (#583). The backend decides it from how the game was installed; reads
 * nothing online.
 */
export function channelSwitchPlan(): Promise<ChannelSwitchPlan> {
  return invoke<ChannelSwitchPlan>("channel_switch_plan");
}

/**
 * Switch to the other channel's build: download it and put it beside this one (Windows: start its
 * installer; macOS: unpack its app next to this one). This build is never closed or replaced.
 * Rejects with a translation key: offline, or a download, signature or placement that failed.
 */
export function switchChannel(): Promise<SwitchOutcome> {
  return invoke<SwitchOutcome>("switch_channel");
}
