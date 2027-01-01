import { useCallback, useEffect, useRef, useState } from "react";

import { getMatchSnapshot, stepLiveMatch } from "../../services/liveMatchService";
import { abandonmentOf } from "./abandonment";
import { getEventDisplay } from "./helpers";
import {
  type MatchEvent,
  type MatchIncident,
  type MatchSnapshot,
  type MinuteResult,
  MINUTES_PER_TICK,
  SPEED_MS,
} from "./types";
import type { MatchPace } from "./MatchSpeedControl";
import { rereadMatch } from "./rereadMatch";

interface UseMatchSteppingArgs {
  isRunning: boolean;
  pace: MatchPace;
  currentMinute: number;
  phase: MatchSnapshot["phase"];
  isFinished: boolean;
  /** A dialog waits for the manager: the match neither steps nor hands over until it is answered. */
  held: boolean;
  pause: () => void;
  onSnapshotUpdate: (snap: MatchSnapshot) => void;
  onIncidents: (incidents: readonly MatchIncident[]) => void;
  onImportantEvent: (evt: MatchEvent) => void;
  onHalfTime: (phase: "HalfTime" | "ExtraTimeHalfTime") => void;
  onFullTime: () => void;
  onPenaltyShootout?: () => void;
}

/** The phases another screen takes over from this one. */
const HAND_OVER_PHASES = ["HalfTime", "ExtraTimeHalfTime", "PenaltyShootout", "Finished"] as const;
type HandOverPhase = (typeof HAND_OVER_PHASES)[number];

/** Long enough for the last event to be drawn before the screen changes. */
const HAND_OVER_MS = 600;

function handOverPhaseOf(result: MinuteResult): HandOverPhase | undefined {
  if (result.is_finished) return "Finished";
  return HAND_OVER_PHASES.find((phase) => phase === result.phase);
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
  held,
  pause,
  onSnapshotUpdate,
  onIncidents,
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
  const [handOver, setHandOver] = useState<HandOverPhase | null>(null);
  const heldRef = useRef(held);
  heldRef.current = held;
  const handlersRef = useRef({ onHalfTime, onFullTime, onPenaltyShootout });
  handlersRef.current = { onHalfTime, onFullTime, onPenaltyShootout };
  // Set while a step is awaiting the engine. A second one then (two quick presses of Step) would be
  // sent before the screen has heard what the first did, and play past a minute that stops the match.
  const stepInFlightRef = useRef(false);
  // The timer's own step, when it came due during another: counted once that one is answered, which
  // starts the timer again even if the answer left the minute as it was.
  const missedTickRef = useRef(false);
  const [missedTicks, setMissedTicks] = useState(0);
  const beginTransition = useCallback(() => {
    transitioningRef.current = true;
    setTransitioning(true);
    pause();
  }, [pause]);

  // Reads only `lastResult` for phase transitions and incidents, which is sound because step_many
  // stops on entering any phase that needs the manager and on any minute that costs his side a
  // player, so neither is ever buried in the middle of a batch. See `phase_needs_manager` in
  // ofm_core/live_match_manager.rs; MINUTES_PER_TICK on this side is what makes batches possible.
  const stepMatch = useCallback(
    async (minutes: number) => {
      if (transitioningRef.current || heldRef.current || stepInFlightRef.current) return;
      stepInFlightRef.current = true;
      try {
        const results = await stepLiveMatch(minutes);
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

          // Before the snapshot, so the match that shows the player gone already has the prompt.
          if (lastResult.incidents?.length) onIncidents(lastResult.incidents);

          // Fetch full snapshot
          const snap = await getMatchSnapshot();
          onSnapshotUpdate(snap);

          // Check for phase transitions that should pause
          const next = handOverPhaseOf(lastResult);
          if (next && !signaledRef.current.has(next)) {
            signaledRef.current.add(next);
            beginTransition();
            // An abandoned match waits for the manager to read why: its notice moves on.
            if (!abandonmentOf(lastResult.events)) setHandOver(next);
          }
        }
      } catch (err) {
        console.error("Failed to step match:", err);
        pause();
        // The engine plays nothing while a goal is empty, and the match itself says that it is.
        await rereadMatch(onSnapshotUpdate, () => handlersRef.current.onFullTime());
      } finally {
        stepInFlightRef.current = false;
        if (missedTickRef.current) {
          missedTickRef.current = false;
          setMissedTicks((missed) => missed + 1);
        }
      }
    },
    [pause, beginTransition, onIncidents, onSnapshotUpdate, onImportantEvent],
  );

  useEffect(() => {
    if (!handOver || held) return;
    const timer = setTimeout(() => {
      setHandOver(null);
      const handlers = handlersRef.current;
      if (handOver === "Finished") handlers.onFullTime();
      else if (handOver === "PenaltyShootout") handlers.onPenaltyShootout?.();
      else handlers.onHalfTime(handOver);
    }, HAND_OVER_MS);
    return () => clearTimeout(timer);
  }, [handOver, held]);

  // Auto-step timer
  useEffect(() => {
    if (timerRef.current) {
      clearTimeout(timerRef.current);
      timerRef.current = null;
    }

    if (isRunning && !isFinished && !held) {
      timerRef.current = setTimeout(async () => {
        if (stepInFlightRef.current) missedTickRef.current = true;
        else await stepMatch(MINUTES_PER_TICK[pace]);
      }, SPEED_MS[pace]);
    }

    return () => {
      if (timerRef.current) clearTimeout(timerRef.current);
    };
  }, [isRunning, pace, currentMinute, phase, stepMatch, isFinished, held, missedTicks]);

  return { stepMatch, transitioning };
}
