import { useState, useRef } from "react";

import { type GameStateData, useGameStore } from "../store/gameStore";
import type { TimeBlocker } from "../store/generated/TimeBlocker";
import { advanceOneDay } from "../services/advanceTimeService";
import { buildAdvanceRecap, detectAttentionEvents } from "../components/dashboard/advanceRecap";
import type { AttentionEventKind, DigestEntry } from "../components/dashboard/advanceRecap";

export type { DigestEntry } from "../components/dashboard/advanceRecap";

export type DigestStopReason =
  | { kind: "match_day" }
  /** A skip to the match day went as far as one goes and met no match in `days` days. */
  | { kind: "no_match"; days: number }
  | { kind: "blocked"; blockers: TimeBlocker[] }
  | { kind: "event"; events: AttentionEventKind[] }
  | { kind: "fired" }
  | { kind: "stopped" }
  | { kind: "error" };

const MAX_DIGEST_DAYS = 60;
const NO_ENTRIES: DigestEntry[] = [];

export function useDigestAdvance(
  setGameState: (state: GameStateData) => void,
  onFired: (game: GameStateData) => void,
  onAutoSaveFailed?: (error: string) => void,
  /**
   * Asked first when a day fails: whether the caller took the failure over (it knows a way on,
   * such as the match screen for a match in progress), so the digest does not stop on an error.
   */
  onDayFailed?: (error: unknown) => boolean,
) {
  const [isRunning, setIsRunning] = useState(false);
  const [isAborting, setIsAborting] = useState(false);
  const [entries, setEntries] = useState<DigestEntry[]>([]);
  const [stopReason, setStopReason] = useState<DigestStopReason | null>(null);
  // The career the days shown belong to. Another one can be installed while the digest is open (a
  // save loaded by an agent), and its manager must neither read them nor carry on from them.
  const careerEpoch = useGameStore((state) => state.careerEpoch);
  const [digestCareer, setDigestCareer] = useState(careerEpoch);
  const isOfOpenCareer = digestCareer === careerEpoch;
  // Abort flag so an in-flight loop can be cancelled (e.g. on unmount).
  const abortRef = useRef(false);
  const inFlightRef = useRef(false);

  const startDigest = async (options?: { resume?: boolean }) => {
    if (inFlightRef.current) return;
    inFlightRef.current = true;
    abortRef.current = false;
    setIsRunning(true);
    setIsAborting(false);
    // Resuming (e.g. after an attention-event pause) keeps the feed so the
    // digest reads as one continuous run.
    if (!options?.resume) setEntries([]);
    setStopReason(null);

    const startedIn = useGameStore.getState().careerEpoch;
    setDigestCareer(startedIn);
    let daysProcessed = 0;

    try {
      while (daysProcessed < MAX_DIGEST_DAYS) {
        if (abortRef.current) {
          setStopReason({ kind: "stopped" });
          return;
        }

        const result = await advanceOneDay();
        // The next day would be the new career's.
        if (useGameStore.getState().careerEpoch !== startedIn) return;
        // The weekly auto-save runs inside the advance; a failure must reach the screen.
        if (result.auto_save_error) onAutoSaveFailed?.(result.auto_save_error);

        if (abortRef.current) {
          setStopReason({ kind: "stopped" });
          return;
        }

        if (result.action === "fired") {
          setGameState(result.game);
          setStopReason({ kind: "fired" });
          onFired(result.game);
          return;
        }

        if (result.action === "match_day") {
          setStopReason({ kind: "match_day" });
          return;
        }

        if (result.action === "blocked") {
          setStopReason({ kind: "blocked", blockers: result.blockers });
          return;
        }

        // action === "advanced"
        setGameState(result.game);
        const recap = buildAdvanceRecap(result.game, result.date, result.results);
        setEntries((prev) => [...prev, { date: result.date, recap }]);
        daysProcessed++;
        const events = detectAttentionEvents(result.game, recap);
        if (events.length > 0) {
          setStopReason({ kind: "event", events });
          return;
        }
      }
    } catch (err) {
      if (onDayFailed?.(err)) return;
      console.error("[useDigestAdvance] error during digest loop:", err);
      setStopReason({ kind: "error" });
    } finally {
      inFlightRef.current = false;
      setIsRunning(false);
      setIsAborting(false);
    }
  };

  // Present an already-completed batch advance (Skip to Match Day, plain
  // Continue) in the same digest feed the streaming loop fills, so every
  // advance flow shares one UI.
  const showStaticDigest = (staticEntries: DigestEntry[], reason: DigestStopReason | null) => {
    if (inFlightRef.current) return;
    setDigestCareer(useGameStore.getState().careerEpoch);
    setEntries(staticEntries);
    setStopReason(reason);
  };

  const abortDigest = () => {
    abortRef.current = true;
    setIsAborting(true);
  };

  const dismissDigest = () => {
    setEntries([]);
    setStopReason(null);
  };

  const shownEntries = isOfOpenCareer ? entries : NO_ENTRIES;
  const shownStopReason = isOfOpenCareer ? stopReason : null;
  const isVisible = isRunning || shownEntries.length > 0 || shownStopReason !== null;

  return {
    isRunning,
    isAborting,
    entries: shownEntries,
    stopReason: shownStopReason,
    isVisible,
    startDigest,
    showStaticDigest,
    abortDigest,
    dismissDigest,
  };
}
