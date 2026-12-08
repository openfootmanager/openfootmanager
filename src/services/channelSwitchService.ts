import { invoke } from "@tauri-apps/api/core";

import type { ChannelSwitchPlan } from "../store/generated/ChannelSwitchPlan";

/**
 * Where a channel switch goes from this build, how this build gets the other one, and that
 * channel's download page (#583). The backend decides it from how the game was installed; reads
 * nothing online.
 */
export function channelSwitchPlan(): Promise<ChannelSwitchPlan> {
  return invoke<ChannelSwitchPlan>("channel_switch_plan");
}
