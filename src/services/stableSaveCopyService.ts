import type { SaveCopyPlan } from "../store/generated/SaveCopyPlan";
import type { SaveCopyReport } from "../store/generated/SaveCopyReport";

export function stableSaveCopyOffer(): Promise<SaveCopyPlan | null> {
  return Promise.reject(new Error("not wired yet"));
}

export function answerStableSaveCopyOffer(_copy: boolean): Promise<SaveCopyReport> {
  return Promise.reject(new Error("not wired yet"));
}
