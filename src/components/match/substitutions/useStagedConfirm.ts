// The staged plan of the substitutions screen and what is done with it: stage, take back, confirm
// in order, and leave. The one place that decides when the screen may close.
import { useEffect, useRef, useState } from "react";

import type { PlayerRole } from "../../../store/types";
import type { MatchSnapshot } from "../types";
import { type ConfirmOutcome, confirmChanges } from "./confirmChanges";
import {
  EMPTY_PLAN,
  hasUnconfirmed,
  stageRole,
  stageSwap,
  type StagedChange,
  type StagedPlan,
  unstage,
} from "./stagedChanges";

interface Args {
  side: "Home" | "Away";
  onSnapshot: (snapshot: MatchSnapshot) => void;
  onClose: () => void;
  /** Called when a confirmation has been answered, whether or not every change went through. */
  onSettled: () => void;
}

export function useStagedConfirm({ side, onSnapshot, onClose, onSettled }: Args) {
  const [plan, setPlan] = useState<StagedPlan>(EMPTY_PLAN);
  const [outcome, setOutcome] = useState<ConfirmOutcome | null>(null);
  const [busy, setBusy] = useState(false);
  const [leaving, setLeaving] = useState(false);

  async function confirm() {
    if (busy) return;
    if (plan.length === 0) {
      // "Confirm and close" on a prompt whose last change was taken back: there is nothing to
      // send, and leaving was what was asked. The Ctrl+Enter shortcut with nothing staged is a
      // no-op, since the manager did not ask to leave.
      if (leaving) {
        setLeaving(false);
        onClose();
      }
      return;
    }
    setBusy(true);
    const result = await confirmChanges(side, plan, onSnapshot);
    setBusy(false);
    setLeaving(false);
    onSettled();
    if (result.remaining.length === 0) {
      setPlan(EMPTY_PLAN);
      setOutcome(null);
      onClose();
      return;
    }
    setPlan(result.remaining);
    setOutcome(result);
  }

  // Ctrl+Enter confirms from anywhere in the dialog; the latest closure is kept in a ref so the
  // listener binds once.
  const confirmRef = useRef(confirm);
  confirmRef.current = confirm;
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Enter" && (event.ctrlKey || event.metaKey)) {
        event.preventDefault();
        void confirmRef.current();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  // The plan a confirmation is sending is the plan the answer will be matched against: a change
  // made while it is in flight would be shown, then lost when the answer replaces the plan.
  const edit = (next: StagedPlan) => {
    if (busy) return;
    setPlan(next);
    setOutcome(null);
  };

  return {
    plan,
    outcome,
    busy,
    leaving,
    stageSwap: (offId: string, onId: string, substitutionsLeft: number) =>
      edit(stageSwap(plan, offId, onId, substitutionsLeft)),
    stageRole: (playerId: string, role: PlayerRole, currentRole: PlayerRole) =>
      edit(stageRole(plan, playerId, role, currentRole)),
    unstage: (change: StagedChange) => edit(unstage(plan, change)),
    discardAll: () => edit(EMPTY_PLAN),
    confirm: () => void confirm(),
    /** Close, or ask what to do with what is staged. Not while a confirmation is in flight. */
    requestClose: () => {
      if (busy) return;
      if (hasUnconfirmed(plan)) setLeaving(true);
      else onClose();
    },
    keepEditing: () => {
      if (!busy) setLeaving(false);
    },
    /** Leave and drop what is staged. Not while a confirmation is in flight: it would not stop. */
    discardAndClose: () => {
      if (!busy) onClose();
    },
  };
}
