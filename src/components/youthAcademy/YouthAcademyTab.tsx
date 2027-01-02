import { useEffect, useState } from "react";
import { resolveTranslatedErrorMessage } from "../../utils/errorMessage";
import type { GameStateData } from "../../store/gameStore";
import { useGameStore } from "../../store/gameStore";
import { useFetchedSquad } from "../../hooks/useFetchedSquad";
import { knownPlayers } from "../../lib/playerKnowledge";
import { getStaff, type StaffSlice } from "../../services/staffService";
import { Card, CardHeader, CardBody, Badge, Button, PlayerAvatar } from "../ui";
import { shownAge } from "../../lib/helpers";
import { canDelegateToYouthAcademy, isYouthAcademyPlayer } from "../../lib/playerSquad";
import { useTranslation } from "react-i18next";
import { translatePositionAbbreviation } from "../squad/SquadTab.helpers";
import { setPlayerSquadRole } from "../../services/squadService";
import {
  cancelYouthScouting,
  reassignYouthScouting,
  startYouthScouting,
} from "../../services/scoutingService";
import { GraduationCap, ScanSearch, Star, Users } from "lucide-react";
import type { DashboardNavigateContext } from "../dashboard/dashboardProfileNavigation";
import type { PlayerSquadRole } from "../../store/types";
import { calculateAvailableScouts } from "../scouting/ScoutingTab.helpers";
import ScoutingYouthRecruitmentCard from "../scouting/ScoutingYouthRecruitmentCard";
import { naturalPositionOf } from "../../lib/positions";
import YouthShortlist from "./YouthShortlist";
import YouthProspects from "./YouthProspects";
import { SUNKEN_FOCUS_RING } from "../ui/focusRing";

interface YouthAcademyTabProps {
  gameState: GameStateData | null;
  onSelectPlayer?: (id: string) => void;
  onGameUpdate?: (game: GameStateData) => void;
  onNavigate?: (tab: string, context?: DashboardNavigateContext) => void;
}

export default function YouthAcademyTab({
  gameState,
  onSelectPlayer,
  onGameUpdate,
  onNavigate,
}: YouthAcademyTabProps) {
  const { t } = useTranslation();
  const { sessionState } = useGameStore();
  const [fetchedStaff, setFetchedStaff] = useState<StaffSlice | null>(null);
  const [selectedYouthScoutId, setSelectedYouthScoutId] = useState("");
  const [youthRegion, setYouthRegion] = useState("Domestic");
  const [youthObjective, setYouthObjective] = useState("Balanced");
  const [youthTargetPosition, setYouthTargetPosition] = useState("");
  const [startingYouthSearch, setStartingYouthSearch] = useState(false);
  const [youthSearchError, setYouthSearchError] = useState<string | null>(null);

  const teamId = sessionState?.manager?.team_id ?? gameState?.manager?.team_id ?? null;
  const clockDate = sessionState?.clock.current_date ?? gameState?.clock.current_date ?? "";
  const [fetchedSquad, setFetchedSquad] = useFetchedSquad(teamId, clockDate);

  useEffect(() => {
    if (!teamId) return;
    let cancelled = false;
    void getStaff(teamId)
      .then((staff) => {
        if (!cancelled) setFetchedStaff(staff);
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [teamId, clockDate]);

  const team = sessionState?.team ?? gameState?.teams.find((tm) => tm.id === teamId) ?? null;
  const scouts =
    fetchedStaff?.team_staff.filter((s) => s.role === "Scout") ??
    gameState?.staff.filter((s) => s.role === "Scout" && s.team_id === teamId) ??
    [];
  const youthAssignments =
    fetchedStaff?.youth_scouting_assignments ?? gameState?.youth_scouting_assignments ?? [];
  const allAssignments = [
    ...(fetchedStaff?.scouting_assignments ?? gameState?.scouting_assignments ?? []),
    ...youthAssignments,
  ];
  const availableScouts = calculateAvailableScouts(scouts, allAssignments);

  useEffect(() => {
    if (
      selectedYouthScoutId &&
      availableScouts.some((scout) => scout.id === selectedYouthScoutId)
    ) {
      return;
    }

    setSelectedYouthScoutId(availableScouts[0]?.id ?? "");
  }, [availableScouts, selectedYouthScoutId]);

  const roster = fetchedSquad ?? gameState?.players.filter((p) => p.team_id === teamId) ?? [];
  const youthPlayers = roster
    .filter((player) => isYouthAcademyPlayer(player))
    .map((p) => ({
      ...p,
      age: shownAge(p),
      ovr: p.ovr ?? 0,
    }))
    // Best-rated first: an order by potential would tell what only an opinion may (21 Oct).
    .sort((a, b) => b.ovr - a.ovr || a.full_name.localeCompare(b.full_name));
  const eligibleSeniorPlayers = roster
    .filter((player) => canDelegateToYouthAcademy(player))
    .map((player) => ({
      ...player,
      age: shownAge(player),
    }))
    .sort((left, right) => left.age - right.age || left.full_name.localeCompare(right.full_name));

  const avgOvr =
    youthPlayers.length > 0
      ? Math.round(youthPlayers.reduce((s, p) => s + p.ovr, 0) / youthPlayers.length)
      : 0;

  // Youth development staff
  const youthCoach =
    fetchedStaff?.team_staff.filter((s) => s.specialization === "Youth") ??
    gameState?.staff.filter((s) => s.team_id === team?.id && s.specialization === "Youth") ??
    [];

  const applyScoutingUpdate = (updated: GameStateData) => {
    onGameUpdate?.(updated);
    setFetchedStaff((prev) =>
      prev
        ? {
            ...prev,
            scouting_assignments: updated.scouting_assignments,
            youth_scouting_assignments: updated.youth_scouting_assignments ?? [],
          }
        : null,
    );
  };

  // Both squad-role moves must also patch the cached squad: the prospects and
  // recovery lists render from `fetchedSquad`, which only refetches on remount
  // or when the game clock advances (issue #250).
  const handleSetSquadRole = async (playerId: string, squadRole: PlayerSquadRole) => {
    try {
      const updated = await setPlayerSquadRole(playerId, squadRole);
      onGameUpdate?.(updated);
      setFetchedSquad(knownPlayers(updated.players.filter((p) => p.team_id === teamId)));
    } catch {
      return;
    }
  };

  const handleStartYouthScouting = async () => {
    if (!selectedYouthScoutId || !onGameUpdate) return;

    setStartingYouthSearch(true);
    setYouthSearchError(null);
    try {
      const updated = await startYouthScouting({
        scoutId: selectedYouthScoutId,
        region: youthRegion,
        objective: youthObjective,
        targetPosition: youthTargetPosition || null,
      });
      applyScoutingUpdate(updated);
      setSelectedYouthScoutId("");
    } catch (err) {
      setYouthSearchError(resolveTranslatedErrorMessage(err));
    } finally {
      setStartingYouthSearch(false);
    }
  };

  const handleCancelYouthScouting = async (assignmentId: string) => {
    setYouthSearchError(null);
    try {
      applyScoutingUpdate(await cancelYouthScouting(assignmentId));
    } catch (err) {
      setYouthSearchError(resolveTranslatedErrorMessage(err));
    }
  };

  const handleReassignYouthScouting = async (assignmentId: string, scoutId: string) => {
    setYouthSearchError(null);
    try {
      applyScoutingUpdate(await reassignYouthScouting(assignmentId, scoutId));
    } catch (err) {
      setYouthSearchError(resolveTranslatedErrorMessage(err));
    }
  };

  return (
    <div className="flex flex-col gap-5">
      {/* Header */}
      <div className="flex items-center gap-3">
        <GraduationCap className="w-5 h-5 text-primary-500" />
        <h2 className="text-lg font-heading font-bold text-gray-800 dark:text-gray-100 uppercase tracking-wider">
          {t("youthAcademy.title")}
        </h2>
        <Badge variant="neutral" size="sm">
          {t("youthAcademy.playersUnder21", { count: youthPlayers.length })}
        </Badge>
      </div>

      {/* Overview Cards */}
      <div className="grid grid-cols-2 gap-4">
        <Card>
          <CardBody>
            <div className="text-center">
              <Users className="w-5 h-5 text-gray-400 dark:text-gray-500 mx-auto mb-1" />
              <p className="font-heading font-bold text-2xl text-gray-800 dark:text-gray-100">
                {youthPlayers.length}
              </p>
              <p className="text-[10px] text-gray-400 dark:text-gray-500 font-heading uppercase tracking-wider">
                {t("youthAcademy.youthPlayers")}
              </p>
            </div>
          </CardBody>
        </Card>
        <Card>
          <CardBody>
            <div className="text-center">
              <Star className="w-5 h-5 text-accent-400 mx-auto mb-1" />
              <p className="font-heading font-bold text-2xl text-gray-800 dark:text-gray-100">
                {avgOvr}
              </p>
              <p className="text-[10px] text-gray-400 dark:text-gray-500 font-heading uppercase tracking-wider">
                {t("youthAcademy.avgOvr")}
              </p>
            </div>
          </CardBody>
        </Card>
      </div>

      <Card accent="primary">
        <CardHeader
          action={
            onNavigate ? (
              <Button
                size="sm"
                variant="outline"
                icon={<ScanSearch />}
                onClick={() => onNavigate("Scouting")}
              >
                {t("youthAcademy.openScouting")}
              </Button>
            ) : undefined
          }
        >
          {t("youthAcademy.recoveryTitle")}
        </CardHeader>
        <CardBody className="flex flex-col gap-4">
          <p className="text-sm text-gray-500 dark:text-gray-400">
            {t("youthAcademy.recoveryDescription")}
          </p>

          {eligibleSeniorPlayers.length > 0 ? (
            <div className="flex flex-col gap-3">
              <Badge variant="primary" size="sm" className="w-fit">
                {t("youthAcademy.eligibleSeniorPlayers", {
                  count: eligibleSeniorPlayers.length,
                })}
              </Badge>

              <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
                {eligibleSeniorPlayers.slice(0, 4).map((player) => (
                  <div
                    key={player.id}
                    className="flex items-center justify-between gap-3 rounded-xl border border-gray-200 dark:border-navy-600 bg-gray-50 dark:bg-navy-800/60 px-4 py-3"
                  >
                    <div className="min-w-0 flex items-center gap-3">
                      <PlayerAvatar player={player} />
                      <div className="min-w-0">
                        <button
                          type="button"
                          onClick={() => onSelectPlayer?.(player.id)}
                          className={`text-left font-heading font-bold text-sm text-gray-800 dark:text-gray-100 hover:text-selected transition-colors truncate block rounded-sm ${SUNKEN_FOCUS_RING}`}
                        >
                          {player.full_name}
                        </button>
                        <p className="text-xs text-gray-500 dark:text-gray-400 mt-0.5">
                          {translatePositionAbbreviation(t, naturalPositionOf(player))} ·{" "}
                          {t("youthAcademy.age")} {player.age}
                        </p>
                      </div>
                    </div>

                    <Button
                      size="sm"
                      onClick={() => {
                        void handleSetSquadRole(player.id, "Youth");
                      }}
                    >
                      {t("youthAcademy.delegateToYouthAcademy")}
                    </Button>
                  </div>
                ))}
              </div>
            </div>
          ) : fetchedSquad ? (
            // Only the backend's squad says who is young enough: before it answers, claim nothing.
            <p className="text-sm text-gray-500 dark:text-gray-400">
              {t("youthAcademy.noEligibleSeniorPlayers")}
            </p>
          ) : null}
        </CardBody>
      </Card>

      {scouts.length > 0 ? (
        <ScoutingYouthRecruitmentCard
          title={t("youthAcademy.recruitmentWorkflowTitle")}
          hint={t("youthAcademy.recruitmentWorkflowHint")}
          youthAssignments={youthAssignments}
          scouts={scouts}
          availableScouts={availableScouts}
          isStarting={startingYouthSearch}
          selectedScoutId={selectedYouthScoutId}
          region={youthRegion}
          objective={youthObjective}
          targetPosition={youthTargetPosition}
          errorMessage={youthSearchError}
          onScoutChange={setSelectedYouthScoutId}
          onRegionChange={setYouthRegion}
          onObjectiveChange={setYouthObjective}
          onTargetPositionChange={setYouthTargetPosition}
          onStartSearch={() => {
            void handleStartYouthScouting();
          }}
          onCancelSearch={(assignmentId) => {
            void handleCancelYouthScouting(assignmentId);
          }}
          onReassignSearch={(assignmentId, scoutId) => {
            void handleReassignYouthScouting(assignmentId, scoutId);
          }}
        />
      ) : null}

      {gameState && onGameUpdate ? (
        <YouthShortlist
          gameState={gameState}
          onGameUpdate={(updated) => {
            onGameUpdate(updated);
            setFetchedSquad(knownPlayers(updated.players.filter((p) => p.team_id === teamId)));
          }}
        />
      ) : null}

      {/* Youth Staff */}
      {youthCoach.length > 0 && (
        <Card>
          <CardBody>
            <div className="flex items-center gap-2 text-xs">
              <GraduationCap className="w-3.5 h-3.5 text-primary-500" />
              <span className="text-gray-500 dark:text-gray-400">
                {t("youthAcademy.youthCoach")}
              </span>
              {youthCoach.map((s) => (
                <Badge key={s.id} variant="primary" size="sm">
                  {s.display_name} ({s.attributes.coaching})
                </Badge>
              ))}
            </div>
          </CardBody>
        </Card>
      )}

      <YouthProspects
        gameState={gameState}
        team={team}
        prospects={youthPlayers}
        onSelectPlayer={onSelectPlayer}
        onPromote={(playerId) => {
          void handleSetSquadRole(playerId, "Senior");
        }}
      />
    </div>
  );
}
