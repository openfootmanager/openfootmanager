import type { TimeBlocker } from "../store/generated/TimeBlocker";

export interface BlockerModal {
  blockers: TimeBlocker[];
  pendingAction?: () => void;
}
