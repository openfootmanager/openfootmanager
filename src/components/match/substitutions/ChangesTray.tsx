// The tray at the foot of the substitutions screen: what is staged, and what to do with it.
//
// This file is a scaffold for the red tests: it draws nothing yet.
import type { ConfirmOutcome } from "./confirmChanges";
import type { StagedChange } from "./stagedChanges";

export interface TrayLine {
  change: StagedChange;
  /** The change in words: who comes off and on, or whose role becomes what. */
  text: string;
  /** The facts that go with it (condition, line); empty when there are none. */
  facts: string;
}

export interface ChangesTrayProps {
  lines: TrayLine[];
  /** Substitutions the match still has once the staged ones are made. */
  substitutionsLeft: number;
  /** How the last confirmation went, when it stopped short. */
  outcome: ConfirmOutcome | null;
  busy: boolean;
  leaving: boolean;
  onUnstage: (change: StagedChange) => void;
  onConfirm: () => void;
  onDiscardAll: () => void;
  onLeaveConfirm: () => void;
  onLeaveDiscard: () => void;
  onLeaveKeep: () => void;
}

export function ChangesTray(_props: ChangesTrayProps) {
  return null;
}
