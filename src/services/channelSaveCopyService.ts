import { invoke } from "@tauri-apps/api/core";

import type { SaveCopyPlan } from "../store/generated/SaveCopyPlan";
import type { SaveCopyReport } from "../store/generated/SaveCopyReport";

/**
 * The stable build's saves a fresh nightly can copy, or `null` when there is no offer to make:
 * not the nightly, already answered, the nightly has saves, or nothing it could open (#583).
 */
export function channelSaveCopyOffer(): Promise<SaveCopyPlan | null> {
  return invoke<SaveCopyPlan | null>("channel_save_copy_offer");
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
 * What Settings can offer to copy from the stable build, whatever the first-launch answer was, or
 * `null` on any build but the nightly, which shows no entry (#1482).
 */
export function channelSaveCopyPlan(): Promise<SaveCopyPlan | null> {
  return invoke<SaveCopyPlan | null>("channel_save_copy_plan");
}

/** Copy the stable saves this build can open, from Settings. Answers nothing (#1482). */
export function copyOtherChannelSaves(): Promise<SaveCopyReport> {
  return invoke<SaveCopyReport>("copy_other_channel_saves");
}
