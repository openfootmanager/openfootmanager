import { useCallback, useEffect, useRef, useState } from "react";

import { invoke } from "@tauri-apps/api/core";
import { invokeForCareer } from "../../services/careerInvoke";
import { abandonmentOf } from "./abandonment";
import { getEventDisplay } from "./helpers";
import {
  type MatchEvent,
  type MatchSnapshot,
  type MinuteResult,
  MINUTES_PER_TICK,
  SPEED_MS,
} from "./types";
import type { MatchPace } from "./MatchSpeedControl";

interface UseMatchSteppingArgs {
  isRunning: boolean;
  pace: MatchPace;
  currentMinute: number;
  phase: MatchSnapshot["phase"];
  isFinished: boolean;
  showSubPanel: boolean;
  pause: () => void;
  onSnapshotUpdate: (snap: MatchSnapshot) => void;
  onImportantEvent: (evt: MatchEvent) => void;
  onHalfTime: (phase: "HalfTime" | "ExtraTimeHalfTime") => void;
  onFullTime: () => void;
  onPenaltyShootout?: () => void;
}

/**
 * Steps the live match on the chosen pace, stopping on every phase that needs the manager.
 *
 * The transition flag is returned for the controls: while the screen hands over to half time, the
 * shootout or the finish, nothing may step the match on (a Space or a Step there started the
 * second half before the break).
 */
export function useMatchStepping({
  isRunning,
  pace,
  currentMinute,
  phase,
  isFinished,
  showSubPanel,
  pause,
  onSnapshotUpdate,
  onImportantEvent,
  onHalfTime,
  onFullTime,
  onPenaltyShootout,
}: UseMatchSteppingArgs) {
  const timerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  // Track phases we've already signaled to avoid double-firing
  const signaledRef = useRef<Set<string>>(new Set());
  const transitioningRef = useRef(false);
  const [transitioning, setTransitioning] = useState(false);
  const beginTransition = useCallback(() => {
    transitioningRef.current = true;
    setTransitioning(true);
    pause();
  }, [pause]);

  // Reads only `lastResult` for phase transitions, which is sound because step_many stops on
  // entering any phase that needs the manager — so a half time, shootout or finish is always the
  // last entry of a batch, never buried in the middle. See `phase_needs_manager` in
  // ofm_core/live_match_manager.rs; MINUTES_PER_TICK on this side is what makes batches possible.
  const stepMatch = useCallback(
    async (minutes: number) => {
      if (transitioningRef.current) return;
      try {
        const results = await invokeForCareer<MinuteResult[]>("step_live_match", { minutes });
        if (results.length > 0) {
          const lastResult = results[results.length - 1];

          // Collect important events
          for (const r of results) {
            for (const evt of r.events) {
              const display = getEventDisplay(evt);
              if (display.important) {
                onImportantEvent(evt);
              }
            }
          }

          // Fetch full snapshot
          const snap = await invoke<MatchSnapshot>("get_match_snapshot");
          onSnapshotUpdate(snap);

          // Check for phase transitions that should pause
          const resultPhase = lastResult.phase;
          if (resultPhase === "HalfTime" && !signaledRef.current.has("HalfTime")) {
            signaledRef.current.add("HalfTime");
            beginTransition();
            // Small delay so the last event renders before transitioning
            setTimeout(() => onHalfTime("HalfTime"), 600);
            return;
          }

          if (
            resultPhase === "ExtraTimeHalfTime" &&
            !signaledRef.current.has("ExtraTimeHalfTime")
          ) {
            signaledRef.current.add("ExtraTimeHalfTime");
            beginTransition();
            setTimeout(() => onHalfTime("ExtraTimeHalfTime"), 600);
            return;
          }

          if (resultPhase === "PenaltyShootout" && !signaledRef.current.has("PenaltyShootout")) {
            signaledRef.current.add("PenaltyShootout");
            beginTransition();
            setTimeout(() => onPenaltyShootout?.(), 600);
            return;
          }

          if (lastResult.is_finished && !signaledRef.current.has("Finished")) {
            signaledRef.current.add("Finished");
            beginTransition();
            // An abandoned match waits for the manager to read why: its notice moves on.
            if (!abandonmentOf(lastResult.events)) setTimeout(() => onFullTime(), 600);
            return;
          }
        }
      } catch (err) {
        console.error("Failed to step match:", err);
        pause();
      }
    },
    [
      pause,
      beginTransition,
      onSnapshotUpdate,
      onImportantEvent,
      onHalfTime,
      onFullTime,
      onPenaltyShootout,
    ],
  );

  // Auto-step timer
  useEffect(() => {
    if (timerRef.current) {
      clearTimeout(timerRef.current);
      timerRef.current = null;
    }

    if (isRunning && !isFinished && !showSubPanel) {
      timerRef.current = setTimeout(async () => {
        await stepMatch(MINUTES_PER_TICK[pace]);
      }, SPEED_MS[pace]);
    }

    return () => {
      if (timerRef.current) clearTimeout(timerRef.current);
    };
  }, [isRunning, pace, currentMinute, phase, stepMatch, isFinished, showSubPanel]);

  return { stepMatch, transitioning };
}
