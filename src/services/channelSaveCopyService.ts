import { invoke } from "@tauri-apps/api/core";

import type { ChannelSaveCopyOffer } from "../store/generated/ChannelSaveCopyOffer";
import type { SaveCopyReport } from "../store/generated/SaveCopyReport";

/**
 * The other build's saves this build can copy, and which build that is, or `null` when there is
 * no offer to make: already answered, nothing this build could open, or, on the nightly, saves of
 * its own already (#583).
 */
export function channelSaveCopyOffer(): Promise<ChannelSaveCopyOffer | null> {
  return invoke<ChannelSaveCopyOffer | null>("channel_save_copy_offer");
}

/**
 * Answer the offer, copying first when `copy` is true. A decline, or a copy that brought at least
 * one save over, closes the offer for good; a copy that brought nothing over leaves it open, so
 * the next launch offers again.
 */
export function answerChannelSaveCopyOffer(copy: boolean): Promise<SaveCopyReport> {
  return invoke<SaveCopyReport>("answer_channel_save_copy_offer", { copy });
}

/**
 * What Settings can offer to copy from the other build, whatever the first-launch answer was, or
 * `null` when there is no entry: the stable build before any nightly has run here (#1482).
 */
export function channelSaveCopyPlan(): Promise<ChannelSaveCopyOffer | null> {
  return invoke<ChannelSaveCopyOffer | null>("channel_save_copy_plan");
}

/** Copy the other build's saves this build can open, from Settings. Answers nothing (#1482). */
export function copyOtherChannelSaves(): Promise<SaveCopyReport> {
  return invoke<SaveCopyReport>("copy_other_channel_saves");
}
