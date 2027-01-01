import { useState, useEffect, useRef } from "react";
import { useNavigate } from "react-router-dom";
import type { GameStateData } from "../store/gameStore";
import { useGameStore } from "../store/gameStore";
import type { TimeBlocker } from "../store/generated/TimeBlocker";
import type { BlockerModal } from "./useAdvanceTime.helpers";
import {
  advanceTimeWithMode,
  checkBlockingActions,
  skipToMatchDay,
  type SkipToMatchDayResponse,
} from "../services/advanceTimeService";
import { buildDigestEntries, toDatePart } from "../components/dashboard/advanceRecap";
import { useDigestAdvance } from "./useDigestAdvance";
import type { DigestEntry, DigestStopReason } from "./useDigestAdvance";

export type MatchModeType = "live" | "spectator" | "delegate";

/** The backend's refusal to save, advance or start a match while it still holds a live one. */
const MATCH_IN_PROGRESS_ERROR = "be.error.liveMatch.inProgress";

/**
 * Whether another career has been installed since this was called. An agent can load a save while the
 * backend is still answering, and the answer, or what would follow from it, is then not this career's.
 */
function careerChangeCheck(): () => boolean {
  const askedIn = useGameStore.getState().careerEpoch;
  return () => useGameStore.getState().careerEpoch !== askedIn;
}

export interface AdvanceTimeState {
  isAdvancing: boolean;
  showContinueMenu: boolean;
  setShowContinueMenu: (v: boolean) => void;
  showMatchConfirm: boolean;
  setShowMatchConfirm: (v: boolean) => void;
  matchMode: MatchModeType;
  setMatchMode: (v: MatchModeType) => void;
  blockerModal: BlockerModal | null;
  setBlockerModal: (v: BlockerModal | null) => void;
  handleContinue: (mode?: string) => Promise<void>;
  handleConfirmMatch: () => void;
  handleSkipToMatchDay: () => Promise<void>;
  // Digest feed state — every advance flow presents through this feed.
  digestEntries: DigestEntry[];
  digestStopReason: DigestStopReason | null;
  isDigestVisible: boolean;
  isDigestRunning: boolean;
  isDigestAborting: boolean;
  abortDigest: () => void;
  dismissDigest: () => void;
  /** Resume the streaming digest after an attention-event pause. */
  resumeDigest: () => void;
  /** Re-run the flow that hit a mid-advance blocker ("Continue Anyway"). */
  resumeAfterBlocker: () => void;
  /** Skip on towards the match day, from where a skip ended without one. */
  skipOn: () => void;
}

export function useAdvanceTime(
  setGameState: (state: GameStateData) => void,
  hasMatchToday: boolean,
  defaultMatchMode: MatchModeType | undefined,
  settingsLoaded: boolean,
  isUnemployed: boolean,
  continueToNextEvent: boolean = false,
  onAutoSaveFailed?: (error: string) => void,
): AdvanceTimeState {
  const navigate = useNavigate();
  const announceSacking = useGameStore((s) => s.announceSacking);
  const [isAdvancing, setIsAdvancing] = useState(false);
  const [showContinueMenu, setShowContinueMenu] = useState(false);
  const [showMatchConfirm, setShowMatchConfirm] = useState(false);
  const [matchMode, setMatchMode] = useState<MatchModeType>("live");
  const [blockerModal, setBlockerModal] = useState<BlockerModal | null>(null);
  // How to carry on when the digest stops on a mid-advance blocker — depends
  // on which flow (streaming Continue vs batch Skip) hit it.
  const resumeAfterBlockerRef = useRef<() => void>(() => {});
  // Snapshot of the current feed for appends after a blocked batch resume;
  // a ref because runMultiDayAdvance closes over a stale `digestEntries`.
  const digestEntriesRef = useRef<DigestEntry[]>([]);
  // Re-entrancy guard for the backend advances (mirrors useDigestAdvance's
  // inFlightRef). A ref, not `isAdvancing`: a double-click on "Continue
  // Anyway" lands before the state commit re-renders, so both clicks would
  // read the stale false and fire two concurrent backend calls.
  const advanceInFlightRef = useRef(false);
  // The same for the check before an advance. The backend can answer a second click's check after the
  // first click's days have passed, and those days would then be followed by more.
  const isCheckingBlockersRef = useRef(false);

  // Nothing advances while the backend holds a live match, and the dashboard has no other way back
  // to one: the match screen asks for the match it holds and opens where it stands. Returns whether
  // the failure was that refusal. Every way to advance asks it: the single day, the skip and the
  // day-by-day digest.
  const rejoinMatchInProgress = (error: unknown): boolean => {
    if (error !== MATCH_IN_PROGRESS_ERROR) return false;
    navigate("/match");
    return true;
  };

  const {
    isRunning: isDigestRunning,
    isAborting: isDigestAborting,
    entries: digestEntries,
    stopReason: digestStopReason,
    isVisible: isDigestVisible,
    startDigest,
    showStaticDigest,
    abortDigest,
    dismissDigest,
  } = useDigestAdvance(setGameState, announceSacking, onAutoSaveFailed, rejoinMatchInProgress);

  // Sync matchMode with settings when loaded
  useEffect(() => {
    if (settingsLoaded && defaultMatchMode) {
      setMatchMode(defaultMatchMode);
    }
  }, [settingsLoaded, defaultMatchMode]);

  // Synced post-commit: writing the ref during render could capture entries
  // from a render React discarded.
  useEffect(() => {
    digestEntriesRef.current = digestEntries;
  }, [digestEntries]);

  function resetTransientUi(options?: {
    showContinueMenu?: boolean;
    showMatchConfirm?: boolean;
    blockerModal?: BlockerModal | null;
  }): void {
    setShowContinueMenu(options?.showContinueMenu ?? false);
    setShowMatchConfirm(options?.showMatchConfirm ?? false);
    setBlockerModal(options?.blockerModal ?? null);
  }

  const runStreamingDigest = (options?: { resume?: boolean }) => {
    resumeAfterBlockerRef.current = () => void startDigest({ resume: true });
    void startDigest(options);
  };

  const doAdvance = async (effectiveMode: string) => {
    if (advanceInFlightRef.current) return;
    advanceInFlightRef.current = true;
    console.info("[useAdvanceTime] doAdvance:start", {
      effectiveMode,
      hasMatchToday,
      matchMode,
    });
    setIsAdvancing(true);
    resetTransientUi();
    // Any lingering feed belongs to a previous advance.
    dismissDigest();
    // Clock date before advancing — the cursor for "what happened" in the digest.
    const sinceDate = toDatePart(useGameStore.getState().gameState?.clock?.current_date);
    const isAnotherCareer = careerChangeCheck();
    try {
      const result = await advanceTimeWithMode(effectiveMode);
      if (isAnotherCareer()) return;
      if (result.auto_save_error) onAutoSaveFailed?.(result.auto_save_error);
      console.info("[useAdvanceTime] doAdvance:result", {
        action: result.action,
        fixtureIndex: result.fixture_index,
        mode: result.mode ?? effectiveMode,
      });
      if (result.action === "live_match") {
        navigate("/match", {
          state: {
            fixtureIndex: result.fixture_index,
            competitionId: result.competition_id,
            fixtureId: result.fixture_id,
            mode: result.mode,
            snapshot: result.snapshot,
          },
        });
      } else {
        setGameState(result.game);
        const isSacked = result.action === "fired";
        if (isSacked) announceSacking(result.game);
        showStaticDigest(
          buildDigestEntries(result.game, sinceDate, result.results),
          isSacked ? { kind: "fired" } : null,
        );
      }
    } catch (err) {
      if (!rejoinMatchInProgress(err)) console.error("Failed to advance time:", err);
    } finally {
      console.info("[useAdvanceTime] doAdvance:complete", { effectiveMode });
      advanceInFlightRef.current = false;
      setIsAdvancing(false);
    }
  };

  /** Asks the backend for blockers, then advances if there are none and hands them on if there are. */
  const advanceUnlessBlocked = async (
    label: string,
    advance: () => void,
    onBlocked: (blockers: TimeBlocker[]) => void,
  ) => {
    if (isCheckingBlockersRef.current) return;
    isCheckingBlockersRef.current = true;
    const isAnotherCareer = careerChangeCheck();
    try {
      const blockers = await checkBlockingActions(label);
      if (isAnotherCareer()) return;
      if (blockers.length > 0) onBlocked(blockers);
      else advance();
    } finally {
      isCheckingBlockersRef.current = false;
    }
  };

  const handleContinue = async (mode?: string) => {
    const effectiveMode = mode || matchMode;
    const resolvedMode = isUnemployed ? "delegate" : effectiveMode;
    console.info("[useAdvanceTime] handleContinue", {
      effectiveMode: resolvedMode,
      hasMatchToday,
      isAdvancing,
      matchMode,
      showMatchConfirm,
    });
    // If there's a match today, show confirmation modal first
    if (hasMatchToday && !showMatchConfirm) {
      console.info("[useAdvanceTime] handleContinue:showMatchConfirm", {
        effectiveMode: resolvedMode,
      });
      if (mode) setMatchMode(mode as MatchModeType);
      resetTransientUi({ showMatchConfirm: true });
      return;
    }
    if (isAdvancing) return;
    // With the opt-in setting, Continue runs the day-by-day digest loop (which
    // pauses on attention events) instead of the single-day advance.
    const runContinue = continueToNextEvent
      ? () => runStreamingDigest()
      : () => doAdvance(resolvedMode);
    await advanceUnlessBlocked("handleContinue", runContinue, (blockers) =>
      setBlockerModal({ blockers, pendingAction: runContinue }),
    );
  };

  const handleConfirmMatch = () => {
    console.info("[useAdvanceTime] handleConfirmMatch", { matchMode });
    doAdvance(matchMode);
  };

  const handleSkipToMatchDay = async () => {
    if (isAdvancing) return;
    console.info("[useAdvanceTime] handleSkipToMatchDay:start");
    const skip = () => void doSkipToMatchDay();
    await advanceUnlessBlocked("handleSkipToMatchDay", skip, (blockers) =>
      setBlockerModal({ blockers, pendingAction: skip }),
    );
  };

  // Shared driver for the batch multi-day advances: roll forward in one
  // backend call, then present the processed days through the same digest
  // feed the streaming loop fills. `append` keeps the existing feed when the
  // run is a continuation after a mid-advance blocker.
  const runMultiDayAdvance = async (
    run: () => Promise<SkipToMatchDayResponse>,
    label: string,
    options?: { append?: boolean },
  ) => {
    // Guards the direct resumeAfterBlocker path too, which skips the
    // isAdvancing check in handleSkipToMatchDay.
    if (advanceInFlightRef.current) return;
    advanceInFlightRef.current = true;
    setIsAdvancing(true);
    resetTransientUi();
    // Drop the stop footer while the batch crunches: a resumed run keeps its
    // feed (the new days append to it), a fresh run starts from the spinner.
    if (options?.append) {
      showStaticDigest(digestEntriesRef.current, null);
    } else {
      dismissDigest();
    }
    const sinceDate = toDatePart(useGameStore.getState().gameState?.clock?.current_date);
    const isAnotherCareer = careerChangeCheck();
    try {
      const result = await run();
      if (isAnotherCareer()) return;
      if (result.auto_save_error) onAutoSaveFailed?.(result.auto_save_error);
      console.info(`[useAdvanceTime] ${label}:result`, {
        action: result.action,
        daysSkipped: result.days_skipped,
        blockerCount: result.action === "blocked" ? result.blockers.length : 0,
      });
      setGameState(result.game);

      const entries = buildDigestEntries(result.game, sinceDate, result.results);
      const merged = options?.append ? [...digestEntriesRef.current, ...entries] : entries;
      let stopReason: DigestStopReason | null = null;
      if (result.action === "fired") {
        stopReason = { kind: "fired" };
        announceSacking(result.game);
      } else if (result.action === "blocked") {
        stopReason = { kind: "blocked", blockers: result.blockers };
      } else {
        stopReason =
          result.reached_match_day === false
            ? { kind: "no_match", days: result.days_skipped }
            : { kind: "match_day" };
      }
      showStaticDigest(merged, stopReason);
    } catch (err) {
      if (!rejoinMatchInProgress(err)) console.error(`Failed to ${label}:`, err);
    } finally {
      console.info(`[useAdvanceTime] ${label}:complete`);
      advanceInFlightRef.current = false;
      setIsAdvancing(false);
    }
  };

  const doSkipToMatchDay = (options?: { append?: boolean }) => {
    resumeAfterBlockerRef.current = () => void doSkipToMatchDay({ append: true });
    return runMultiDayAdvance(skipToMatchDay, "doSkipToMatchDay", options);
  };

  // The backend takes a skip's first day as confirmed, so a blocker that came up on the last day of
  // the one before is asked about here, in the digest that is already open.
  const skipOn = () =>
    advanceUnlessBlocked(
      "skipOn",
      () => void doSkipToMatchDay({ append: true }),
      (blockers) => showStaticDigest(digestEntriesRef.current, { kind: "blocked", blockers }),
    );

  return {
    isAdvancing,
    showContinueMenu,
    setShowContinueMenu,
    showMatchConfirm,
    setShowMatchConfirm,
    matchMode,
    setMatchMode,
    blockerModal,
    setBlockerModal,
    handleContinue,
    handleConfirmMatch,
    handleSkipToMatchDay,
    digestEntries,
    digestStopReason,
    isDigestVisible,
    isDigestRunning,
    isDigestAborting,
    abortDigest,
    dismissDigest,
    resumeDigest: () => runStreamingDigest({ resume: true }),
    resumeAfterBlocker: () => resumeAfterBlockerRef.current(),
    skipOn: () => void skipOn(),
  };
}
