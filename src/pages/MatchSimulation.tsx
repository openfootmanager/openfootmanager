import { useEffect, useRef, useState, useCallback } from "react";
import { useNavigate, useLocation } from "react-router-dom";
import { invoke } from "@tauri-apps/api/core";
import { useTranslation } from "react-i18next";
import { useGameStore, type GameStateData } from "../store/gameStore";
import { useSettingsStore } from "../store/settingsStore";
import type { MatchOutcome } from "../store/generated/MatchOutcome";
import type {
  MatchSnapshot,
  MatchEvent,
  MatchDayStage,
  CupRoundSummary,
  RoundSummary,
} from "../components/match/types";
import { getEventDisplay, resolveMatchFixture } from "../components/match/helpers";
import { resetMatchCommands } from "../components/match/matchCommands";
import PreMatchSetup from "../components/match/PreMatchSetup";
import MatchLive from "../components/match/MatchLive";
import HalfTimeBreak from "../components/match/HalfTimeBreak";
import PostMatchScreen from "../components/match/PostMatchScreen";
import RoundDigestScreen from "../components/match/RoundDigestScreen";
import PressConference from "../components/match/PressConference";
import PenaltyShootoutScreen from "../components/match/PenaltyShootoutScreen";
import { invokeForCareer } from "../services/careerInvoke";
import { getLiveMatchUserSide } from "../services/liveMatchService";
import { Spinner } from "../components/ui";
import { sideOfClub, stageForPhase } from "./MatchSimulation.helpers";

// ---------------------------------------------------------------------------
// Multi-stage Match Day Orchestrator
// ---------------------------------------------------------------------------

interface MatchRouteState {
  fixtureIndex?: number;
  competitionId?: string;
  fixtureId?: string;
  mode?: string;
  snapshot?: MatchSnapshot;
}

interface FinishLiveMatchResponse {
  game: GameStateData;
  round_summary?: RoundSummary | null;
  cup_round_summaries?: CupRoundSummary[];
  user_result?: MatchOutcome | null;
  /** Whether the board sacked the manager on the day this match ended. */
  fired: boolean;
}

export default function MatchSimulation() {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const location = useLocation();
  const routeState = (location.state as MatchRouteState | null) ?? null;
  const matchMode = routeState?.mode || "live";
  const { gameState, setGameState, announceSacking } = useGameStore();
  const { settings } = useSettingsStore();
  const [snapshot, setSnapshot] = useState<MatchSnapshot | null>(routeState?.snapshot ?? null);
  // Whether the backend has said where the match stands. Until then `snapshot` may be the copy the
  // route kept from when the match was started, which a history entry can outlive.
  const [hasBackendSnapshot, setHasBackendSnapshot] = useState(false);
  const [stage, setStage] = useState<MatchDayStage>("prematch");
  const [importantEvents, setImportantEvents] = useState<MatchEvent[]>([]);
  // Whether the match was started to be watched. The route says so for a match this screen was sent
  // to with its mode; a match joined from the dashboard comes with none, and the backend is asked.
  const [isWatchedMatch, setIsWatchedMatch] = useState(matchMode === "spectator");
  const [isModeKnown, setIsModeKnown] = useState(Boolean(routeState?.mode));
  const [roundSummary, setRoundSummary] = useState<RoundSummary | null>(null);
  const [cupRoundSummaries, setCupRoundSummaries] = useState<CupRoundSummary[]>([]);
  const [userResult, setUserResult] = useState<MatchOutcome | null>(null);
  const [hasFinalizedMatch, setHasFinalizedMatch] = useState(false);
  const [preferredSpeed, setPreferredSpeed] = useState<"slow" | "normal" | "fast">("normal");
  const [hasUserOverriddenSpeed, setHasUserOverriddenSpeed] = useState(false);

  // Each match screen is a new live session; commands from an earlier one must not hold it up.
  useEffect(() => {
    resetMatchCommands();
  }, []);

  // A reloaded page has an empty store and this screen cannot fill it. The main menu asks the
  // backend for the career it still holds and routes on from there.
  useEffect(() => {
    if (!gameState) navigate("/");
  }, [gameState, navigate]);

  useEffect(() => {
    console.info("[MatchSimulation] mount", {
      fixtureIndex: routeState?.fixtureIndex,
      hasGameState: !!gameState,
      hasRouteSnapshot: !!routeState?.snapshot,
      matchMode,
    });
  }, [gameState, matchMode, routeState?.fixtureIndex, routeState?.snapshot]);

  useEffect(() => {
    if (hasUserOverriddenSpeed) return;
    setPreferredSpeed(
      settings.match_speed === "slow" || settings.match_speed === "fast"
        ? settings.match_speed
        : "normal",
    );
  }, [settings.match_speed, hasUserOverriddenSpeed]);

  // The side of the match the user's club plays on. Read from the match itself, not kept: a stage
  // drawn before a kept copy caught up would take a managed match for one with no side.
  const managerTeamId = gameState?.manager.team_id;
  const userSide = snapshot ? sideOfClub(snapshot, managerTeamId) : null;
  // Nobody manages a match started to be watched, nor one the user's club is not in.
  const isSpectator = isWatchedMatch || (snapshot !== null && userSide === null);

  useEffect(() => {
    if (!snapshot || !managerTeamId) return;
    console.info("[MatchSimulation] resolveSide", {
      awayTeamId: snapshot.away_team.id,
      homeTeamId: snapshot.home_team.id,
      matchMode,
      managerTeamId,
      resolvedUserSide: sideOfClub(snapshot, managerTeamId),
    });
  }, [managerTeamId, snapshot?.home_team.id, snapshot?.away_team.id, matchMode]);

  // A match this screen did not start arrives with no mode, and its snapshot does not say whether
  // anyone manages it. A session started to be watched manages no side and refuses every command,
  // so the manager's controls must not be offered for it.
  const hasSnapshot = snapshot !== null;
  useEffect(() => {
    if (isModeKnown || !hasSnapshot) return;
    let isCancelled = false;
    getLiveMatchUserSide()
      .then((managedSide) => {
        if (!isCancelled && managedSide === null) setIsWatchedMatch(true);
      })
      .catch((error: unknown) => {
        // The match opens as a managed one, as it did before the backend was asked.
        console.warn("[MatchSimulation] could not read the side the user manages", error);
      })
      .finally(() => {
        if (!isCancelled) setIsModeKnown(true);
      });
    return () => {
      isCancelled = true;
    };
  }, [isModeKnown, hasSnapshot]);

  // Fetch initial snapshot
  useEffect(() => {
    // Don't refetch after finalize — finish_live_match has cleared the backend
    // session, so get_match_snapshot would fail and the catch path would
    // start_live_match a fresh 0-0 session, clobbering the final score.
    if (hasFinalizedMatch) return;
    // With no game there is no career token: the restore below would ask to start a match for
    // career 0. The screen is on its way to the main menu instead.
    if (!gameState) return;
    let isCancelled = false;

    const fetchSnapshot = async () => {
      console.info("[MatchSimulation] fetchSnapshot:start", {
        fixtureIndex: routeState?.fixtureIndex,
        hasRouteSnapshot: !!routeState?.snapshot,
        matchMode,
      });
      try {
        const snap = await invoke<MatchSnapshot | null>("get_match_snapshot");
        if (!snap) throw new Error("No active match snapshot");
        console.info("[MatchSimulation] fetchSnapshot:success", {
          awayPlayers: snap.away_team.players.length,
          awayTeam: snap.away_team.name,
          homePlayers: snap.home_team.players.length,
          homeTeam: snap.home_team.name,
          phase: snap.phase,
        });
        if (!isCancelled) {
          setSnapshot(snap);
          setHasBackendSnapshot(true);
        }
        return;
      } catch (snapshotError) {
        console.warn("[MatchSimulation] fetchSnapshot:failed", snapshotError);
        if (
          typeof routeState?.fixtureIndex !== "number" ||
          !routeState.competitionId ||
          !routeState.fixtureId
        ) {
          console.error("Failed to get match snapshot:", snapshotError);
          navigate("/dashboard");
          return;
        }

        try {
          console.info("[MatchSimulation] restoreLiveMatch:start", {
            fixtureIndex: routeState.fixtureIndex,
            matchMode,
          });
          // The raw index may point into a cup while game.league mirrors the
          // domestic league after a restart. Use stable fixture identity.
          // The backend derives extra-time eligibility from the fixture; the
          // argument is still required by the command signature.
          const restoredSnapshot = await invokeForCareer<MatchSnapshot>("start_live_match", {
            allowsExtraTime: false,
            fixtureIndex: routeState.fixtureIndex,
            competitionId: routeState.competitionId,
            fixtureId: routeState.fixtureId,
            mode: matchMode,
          });

          console.info("[MatchSimulation] restoreLiveMatch:success", {
            awayPlayers: restoredSnapshot.away_team.players.length,
            awayTeam: restoredSnapshot.away_team.name,
            homePlayers: restoredSnapshot.home_team.players.length,
            homeTeam: restoredSnapshot.home_team.name,
            phase: restoredSnapshot.phase,
          });

          if (!isCancelled) {
            setSnapshot(restoredSnapshot);
            setHasBackendSnapshot(true);
          }
        } catch (restoreError) {
          console.error("Failed to restore live match session:", restoreError);
          navigate("/dashboard");
        }
      }
    };

    fetchSnapshot();

    return () => {
      isCancelled = true;
    };
  }, [
    hasFinalizedMatch,
    gameState,
    matchMode,
    navigate,
    routeState?.fixtureIndex,
    routeState?.snapshot,
  ]);

  // Skip pre-match for spectators
  useEffect(() => {
    if (isSpectator && stage === "prematch") {
      setStage("first_half");
    }
  }, [isSpectator, stage]);

  // Callbacks for stage transitions
  const handleStartMatch = useCallback(() => {
    console.info("[MatchSimulation] handleStartMatch");
    setStage("first_half");
  }, []);

  const handleHalfTime = useCallback((phase: "HalfTime" | "ExtraTimeHalfTime") => {
    console.info("[MatchSimulation] handleHalfTime", { phase });
    if (phase === "ExtraTimeHalfTime") {
      setStage("extra_time_halftime");
    } else {
      setStage("halftime");
    }
  }, []);

  const handleResumeFromHalfTime = useCallback(() => {
    console.info("[MatchSimulation] handleResumeFromHalfTime", { stage });
    setStage(stage === "extra_time_halftime" ? "extra_time_second_half" : "second_half");
  }, [stage]);

  const handlePenaltyShootout = useCallback(() => {
    console.info("[MatchSimulation] handlePenaltyShootout");
    setStage("penalty_shootout");
  }, []);

  // The match this screen shows, as its snapshot names it. The finish names it too, so that it
  // cannot end another match that took this one's place between the read and the finish.
  const homeTeamId = snapshot?.home_team.id;
  const awayTeamId = snapshot?.away_team.id;
  const finalizeMatch = useCallback(async (): Promise<boolean> => {
    if (hasFinalizedMatch) {
      return true;
    }

    try {
      console.info("[MatchSimulation] finalizeMatch:start");
      const response = await invokeForCareer<FinishLiveMatchResponse>("finish_live_match", {
        homeTeamId,
        awayTeamId,
      });
      console.info("[MatchSimulation] finalizeMatch:success", {
        hasRoundSummary: !!response.round_summary,
        hasUpdatedGame: !!response.game,
      });
      setGameState(response.game);
      // The letter is the dashboard's to show: the store holds it until the manager is back there.
      if (response.fired) announceSacking(response.game);
      setRoundSummary(response.round_summary ?? null);
      setCupRoundSummaries(response.cup_round_summaries ?? []);
      setUserResult(response.user_result ?? null);
      setHasFinalizedMatch(true);
      return true;
    } catch (err) {
      console.error("Failed to finish match:", err);
      return false;
    }
  }, [hasFinalizedMatch, setGameState, announceSacking, homeTeamId, awayTeamId]);

  // The match is finished and its report shown. A finish that is refused leaves this screen with
  // nothing to show and no way on: the live screen stops stepping before it hands over, and a
  // match joined after its whistle has no step left at all. The dashboard is the way out: its
  // Continue goes to whichever match the backend then holds, where the finish is tried again.
  const handleFullTime = useCallback(() => {
    console.info("[MatchSimulation] handleFullTime");
    void (async () => {
      const finalized = await finalizeMatch();
      if (finalized) {
        setStage("postmatch");
      } else {
        navigate("/dashboard");
      }
    })();
  }, [finalizeMatch, navigate]);

  // A match already under way when the screen opens (the dashboard sent the manager back to one the
  // backend still holds) is joined where it stands: where the backend says, not where a copy the
  // route kept says. Once only: from then on the stages follow the screens' own hand-overs, which
  // hold the last event on screen before they move.
  const hasJoinedMatchRef = useRef(false);
  useEffect(() => {
    if (!snapshot || !hasBackendSnapshot || hasJoinedMatchRef.current) return;
    hasJoinedMatchRef.current = true;
    const openingStage = stageForPhase(snapshot.phase);
    if (openingStage === "prematch") return;
    // The live screen collects these as it plays; a match joined late has them only in the snapshot.
    setImportantEvents(snapshot.events.filter((event) => getEventDisplay(event).important));
    if (openingStage === "postmatch") {
      // Played to the whistle but never finalized: there is no step left to trigger it.
      handleFullTime();
      return;
    }
    setStage(openingStage);
  }, [snapshot, hasBackendSnapshot, handleFullTime]);

  const handleFinishMatch = useCallback(async () => {
    console.info("[MatchSimulation] handleFinishMatch:start");
    const finalized = await finalizeMatch();
    if (finalized) {
      navigate("/dashboard");
    }
  }, [finalizeMatch, navigate]);

  const handlePostMatchContinue = useCallback(() => {
    if (isSpectator) {
      void handleFinishMatch();
      return;
    }
    console.info("[MatchSimulation] handlePostMatchContinue");
    setStage("digest");
  }, [isSpectator, handleFinishMatch]);

  const handlePressConference = useCallback(() => {
    console.info("[MatchSimulation] handlePressConference");
    setStage("press");
  }, []);

  // Deliberately unlogged: this fires once per simulated minute, and the effect that used to log
  // here ran on every tick for the whole match. The remaining logs are the low-frequency ones —
  // stage transitions and match lifecycle — not the per-minute path.
  const handleSnapshotUpdate = useCallback((snap: MatchSnapshot) => {
    setSnapshot(snap);
  }, []);

  const handleImportantEvent = useCallback((evt: MatchEvent) => {
    console.info("[MatchSimulation] handleImportantEvent", {
      eventType: evt.event_type,
      minute: evt.minute,
      side: evt.side,
    });
    setImportantEvents((prev) => [...prev, evt]);
  }, []);

  const handlePreferredSpeedChange = useCallback((speed: "slow" | "normal" | "fast") => {
    setHasUserOverriddenSpeed(true);
    setPreferredSpeed(speed);
  }, []);

  // A match joined after its final whistle is being finished (or was refused, and the screen is
  // leaving): its pre-match setup is never the thing to show meanwhile.
  const isFinishedMatchOpening = stage === "prematch" && snapshot?.phase === "Finished";

  // Loading state: also until the backend has said where the match stands (a copy the route kept
  // may be stale, and nothing may be pressed on it), and while a joined match has not said whether
  // the user manages it.
  if (!snapshot || !gameState || !hasBackendSnapshot || !isModeKnown || isFinishedMatchOpening) {
    return (
      <div className="min-h-screen bg-gray-100 dark:bg-navy-900 flex items-center justify-center transition-colors duration-300">
        <div role="status" className="flex flex-col items-center gap-3">
          <Spinner decorative className="w-8 h-8 border-4 border-primary-500" />
          <span className="text-gray-500 dark:text-gray-400 font-heading uppercase tracking-wider text-sm">
            {t("dashboard.loading")}
          </span>
        </div>
      </div>
    );
  }

  const currentFixture = resolveMatchFixture(gameState, snapshot, routeState ?? undefined);

  const liveScreen = (
    <MatchLive
      key={stage}
      snapshot={snapshot}
      gameState={gameState}
      userSide={userSide}
      isSpectator={isSpectator}
      importantEvents={importantEvents}
      preferredSpeed={preferredSpeed}
      onPreferredSpeedChange={handlePreferredSpeedChange}
      onSnapshotUpdate={handleSnapshotUpdate}
      onImportantEvent={handleImportantEvent}
      onHalfTime={handleHalfTime}
      onFullTime={handleFullTime}
      onPenaltyShootout={handlePenaltyShootout}
    />
  );

  // Render the current stage
  switch (stage) {
    case "prematch":
      if (!userSide) return null;
      return (
        <PreMatchSetup
          snapshot={snapshot}
          gameState={gameState}
          currentFixture={currentFixture}
          userSide={userSide}
          onStart={handleStartMatch}
          onUpdateSnapshot={handleSnapshotUpdate}
        />
      );

    case "first_half":
    case "second_half":
    case "extra_time_second_half":
      return liveScreen;

    case "halftime":
    case "extra_time_halftime":
      // The break is the user's dugout. A match their club is not in has none: it is watched
      // through the interval on the live screen, whose next step plays on.
      if (!userSide) return liveScreen;
      return (
        <HalfTimeBreak
          key={stage}
          snapshot={snapshot}
          gameState={gameState}
          userSide={userSide}
          isSpectator={isSpectator}
          importantEvents={importantEvents}
          onResume={handleResumeFromHalfTime}
          onUpdateSnapshot={handleSnapshotUpdate}
        />
      );

    case "penalty_shootout":
      return (
        <PenaltyShootoutScreen
          snapshot={snapshot}
          gameState={gameState}
          userSide={userSide}
          isSpectator={isSpectator}
          importantEvents={importantEvents}
          onSnapshotUpdate={handleSnapshotUpdate}
          onImportantEvent={handleImportantEvent}
          onFullTime={handleFullTime}
        />
      );

    case "postmatch":
      return (
        <PostMatchScreen
          snapshot={snapshot}
          gameState={gameState}
          userSide={userSide}
          userResult={userResult}
          isSpectator={isSpectator}
          importantEvents={importantEvents}
          onContinue={handlePostMatchContinue}
          onFinish={handleFinishMatch}
        />
      );

    case "digest": {
      return (
        <RoundDigestScreen
          snapshot={snapshot}
          gameState={gameState}
          currentFixture={currentFixture}
          userResult={userResult}
          roundSummary={roundSummary}
          cupRoundSummaries={cupRoundSummaries}
          onPressConference={handlePressConference}
          onFinish={handleFinishMatch}
        />
      );
    }

    case "press":
      if (!userSide) return null;
      return (
        <PressConference
          snapshot={snapshot}
          gameState={gameState}
          userSide={userSide}
          userResult={userResult}
          onFinish={handleFinishMatch}
          onGameUpdate={setGameState}
        />
      );

    default:
      return null;
  }
}
