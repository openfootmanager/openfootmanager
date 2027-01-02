import { useEffect, useRef, useState } from "react";
import type { GameStateData } from "../../store/gameStore";
import type { MatchSnapshot, MatchEvent } from "./types";
import { AbandonedMatchNotice } from "./AbandonedMatchNotice";
import { abandonmentOf } from "./abandonment";
import { makeTeamFallback } from "./helpers";
import { IncidentPrompt } from "./IncidentPrompt";
import { useSettingsStore } from "../../store/settingsStore";
import MatchScreenLayout from "./MatchScreenLayout";
import { LiveSubstitutionsDialog } from "./substitutions/LiveSubstitutionsDialog";
import type { OpensOn } from "./substitutions/SubstitutionsDialog";
import { useMatchPace } from "./useMatchPace";
import type { MatchPace } from "./MatchSpeedControl";
import { useCommentaryFollowing } from "./useCommentaryFollowing";
import { useIncidents } from "./useIncidents";
import { useJerseyNumbers } from "./useJerseyNumbers";
import { useMatchCommands } from "./useMatchCommands";
import { MatchScoreboard } from "./MatchScoreboard";
import { MatchSidebar } from "./MatchSidebar";
import { type ActivePanel, MatchLivePanels } from "./MatchLivePanels";
import { useMatchStepping } from "./useMatchStepping";

interface MatchLiveProps {
  snapshot: MatchSnapshot;
  gameState: GameStateData;
  userSide: "Home" | "Away" | null;
  isSpectator: boolean;
  importantEvents: MatchEvent[];
  preferredSpeed?: "slow" | "normal" | "fast";
  onPreferredSpeedChange?: (speed: "slow" | "normal" | "fast") => void;
  onSnapshotUpdate: (snap: MatchSnapshot) => void;
  onImportantEvent: (evt: MatchEvent) => void;
  onHalfTime: (phase: "HalfTime" | "ExtraTimeHalfTime") => void;
  onFullTime: () => void;
  onPenaltyShootout?: () => void;
}

export default function MatchLive({
  snapshot,
  gameState,
  userSide,
  isSpectator,
  importantEvents,
  preferredSpeed,
  onPreferredSpeedChange,
  onSnapshotUpdate,
  onImportantEvent,
  onHalfTime,
  onFullTime,
  onPenaltyShootout,
}: MatchLiveProps) {
  const { settings } = useSettingsStore();
  const initialPace: MatchPace =
    preferredSpeed ??
    (settings.match_speed === "slow" || settings.match_speed === "fast"
      ? settings.match_speed
      : "normal");
  const [activePanel, setActivePanel] = useState<ActivePanel>("events");
  const { pace, isRunning, pause, togglePause, selectPace } = useMatchPace(
    initialPace,
    onPreferredSpeedChange,
  );
  const {
    panelRef: matchPanelRef,
    isFollowing: isFollowingCommentary,
    backToLive,
    onScroll: onMatchPanelScroll,
  } = useCommentaryFollowing(activePanel, importantEvents.length);
  const incidents = useIncidents({
    snapshot,
    side: isSpectator ? null : userSide,
    onSnapshotUpdate,
    // Full time asks for the finish, which is refused too, and that leaves for the dashboard.
    onMatchGone: onFullTime,
  });
  const {
    showSubPanel,
    setShowSubPanel,
    handleFormationChange,
    handlePlayStyleChange,
    shapeFailure,
    formationPending,
  } = useMatchCommands({ userSide, isSpectator, onSnapshotUpdate: incidents.takeChange });
  const [subsOpenOn, setSubsOpenOn] = useState<OpensOn>();
  const openSubs = (opensOn?: OpensOn) => {
    setSubsOpenOn(opensOn);
    setShowSubPanel(true);
  };

  const homeFullTeam = gameState.teams.find((t) => t.id === snapshot.home_team.id);
  const awayFullTeam = gameState.teams.find((t) => t.id === snapshot.away_team.id);
  const homeTeam = homeFullTeam ?? makeTeamFallback(snapshot.home_team.name);
  const awayTeam = awayFullTeam ?? makeTeamFallback(snapshot.away_team.name);
  const homeTeamColor = homeFullTeam?.colors?.primary || "#10b981";
  const awayTeamColor = awayFullTeam?.colors?.primary || "#6366f1";

  const playerJerseyMap = useJerseyNumbers(gameState.players);

  const isFinished = snapshot.phase === "Finished";
  const abandonment = isFinished ? abandonmentOf(snapshot.events) : null;
  // The engine refuses substitutions from the final whistle of extra time on (#1043) and once the
  // match is over, so the control closes with it rather than opening a panel whose every change
  // comes back refused. One that is already open closes too: it would hold up the hand-over.
  const subsClosed =
    isFinished || snapshot.phase === "ExtraTimeEnd" || snapshot.phase === "PenaltyShootout";

  const subsOpen = showSubPanel && userSide !== null && !subsClosed;
  const held = subsOpen || incidents.pending !== null;

  const { stepMatch, transitioning } = useMatchStepping({
    isRunning,
    pace,
    currentMinute: snapshot.current_minute,
    phase: snapshot.phase,
    isFinished,
    held,
    pause,
    onSnapshotUpdate,
    onIncidents: incidents.report,
    onImportantEvent,
    onHalfTime,
    onFullTime,
    onPenaltyShootout,
  });

  // A dialog gives the focus back to what opened it. One that the match itself opened, or that
  // another dialog did, has nothing to give it back to, so the next thing to press takes it: the
  // way on from an abandoned match, or else the speed control.
  const pauseRef = useRef<HTMLButtonElement>(null);
  const continueRef = useRef<HTMLButtonElement>(null);
  const wasHeld = useRef(held);
  useEffect(() => {
    const released = wasHeld.current && !held;
    wasHeld.current = held;
    if (released && document.activeElement === document.body) {
      (continueRef.current ?? pauseRef.current)?.focus();
    }
  }, [held]);

  return (
    <MatchScreenLayout
      headerClassName="bg-linear-to-r from-gray-200 via-white to-gray-200 dark:from-navy-800 dark:via-navy-900 dark:to-navy-800"
      headerContentClassName="max-w-7xl py-3"
      contentClassName="overflow-hidden"
      header={
        <MatchScoreboard
          snapshot={snapshot}
          homeTeam={homeTeam}
          awayTeam={awayTeam}
          homeTeamColor={homeTeamColor}
          awayTeamColor={awayTeamColor}
          isRunning={isRunning}
        />
      }
    >
      {abandonment && (
        <div className="shrink-0 p-4">
          <AbandonedMatchNotice
            abandonment={abandonment}
            homeName={snapshot.home_team.name}
            awayName={snapshot.away_team.name}
            onContinue={onFullTime}
            continueRef={continueRef}
          />
        </div>
      )}
      <div className="min-h-0 flex-1 flex overflow-hidden">
        <MatchLivePanels
          activePanel={activePanel}
          onSelectPanel={setActivePanel}
          panelRef={matchPanelRef}
          onScroll={onMatchPanelScroll}
          snapshot={snapshot}
          importantEvents={importantEvents}
          playerJerseyMap={playerJerseyMap}
          isFollowingCommentary={isFollowingCommentary}
          onBackToLive={backToLive}
        />
        <MatchSidebar
          snapshot={snapshot}
          userSide={userSide}
          isSpectator={isSpectator}
          importantEvents={importantEvents}
          homeTeam={homeTeam}
          awayTeam={awayTeam}
          pace={pace}
          isRunning={isRunning}
          transitioning={transitioning}
          isFinished={isFinished}
          held={held}
          subsClosed={subsClosed}
          pauseRef={pauseRef}
          onTogglePause={togglePause}
          onSelectPace={selectPace}
          onStep={() => stepMatch(1)}
          onToggleSubPanel={() => (subsOpen ? setShowSubPanel(false) : openSubs())}
          onFormationChange={handleFormationChange}
          onPlayStyleChange={handlePlayStyleChange}
          shapeFailure={shapeFailure}
        />
      </div>

      {incidents.pending && !subsOpen && (
        <IncidentPrompt
          incident={incidents.pending}
          subsClosed={subsClosed}
          numberOf={(playerId) => playerJerseyMap.get(playerId)}
          onOpenSubstitutions={openSubs}
          onPutInGoal={incidents.putInGoal}
          onPlayOn={incidents.playOn}
        />
      )}
      {subsOpen && userSide && (
        <LiveSubstitutionsDialog
          snapshot={snapshot}
          side={userSide}
          jerseyNumbers={playerJerseyMap}
          onSnapshot={incidents.takeChange}
          onFormationChange={handleFormationChange}
          onPlayStyleChange={handlePlayStyleChange}
          shapeFailure={shapeFailure}
          formationPending={formationPending}
          opensOn={subsOpenOn}
          onClose={() => setShowSubPanel(false)}
        />
      )}
    </MatchScreenLayout>
  );
}
