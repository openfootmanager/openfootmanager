import { Clock } from "lucide-react";
import { useTranslation } from "react-i18next";

import type {
  GamePlayerData,
  ScoutingAssignment,
  StaffData,
  TeamData,
} from "../../store/gameStore";
import { getTeamName } from "../../lib/helpers";
import ContextMenu from "../ContextMenu";
import {
  buildViewProfileMenuItem,
  buildViewTeamMenuItem,
} from "../playerActions/playerContextMenuItems";
import { translatePositionLabel } from "../squad/SquadTab.helpers";
import { Card, CardBody, CardHeader } from "../ui";
import { naturalPositionOf } from "../../lib/positions";
import { SUNKEN_FOCUS_RING } from "../ui/focusRing";

interface ScoutingAssignmentsListProps {
  assignments: ScoutingAssignment[];
  scouts: StaffData[];
  players: GamePlayerData[];
  teams: TeamData[];
  onSelectPlayer?: (id: string) => void;
  onSelectTeam?: (id: string) => void;
}

export default function ScoutingAssignmentsList({
  assignments,
  scouts,
  players,
  teams,
  onSelectPlayer,
  onSelectTeam,
}: ScoutingAssignmentsListProps) {
  const { t } = useTranslation();

  if (assignments.length === 0) {
    return null;
  }

  return (
    <Card>
      <CardHeader>{t("scouting.activeScoutingAssignments")}</CardHeader>
      <CardBody>
        <div className="flex flex-col gap-2">
          {assignments.map((assignment) => {
            const scout = scouts.find((staffMember) => staffMember.id === assignment.scout_id);
            const player = players.find((squadPlayer) => squadPlayer.id === assignment.player_id);

            if (!scout || !player) {
              return null;
            }

            const team = getTeamName(teams, player.team_id, t);
            const contextItems = [];

            if (onSelectPlayer) {
              contextItems.push(buildViewProfileMenuItem(t, () => onSelectPlayer(player.id)));
            }

            if (player.team_id && onSelectTeam) {
              contextItems.push(buildViewTeamMenuItem(t, () => onSelectTeam(player.team_id!)));
            }

            const row = (
              <div
                className="flex items-center gap-4 p-3 rounded-lg bg-gray-50 dark:bg-navy-700/50"
                data-testid={`scouting-assignment-${assignment.id}`}
                key={assignment.id}
              >
                <div className="flex-1 min-w-0">
                  <button
                    type="button"
                    onClick={() => onSelectPlayer?.(player.id)}
                    className={`font-heading font-bold text-sm text-gray-800 dark:text-gray-100 hover:text-selected transition-colors truncate block rounded-sm ${SUNKEN_FOCUS_RING}`}
                  >
                    {player.full_name}
                  </button>
                  <p className="text-xs text-gray-500 dark:text-gray-400">
                    {translatePositionLabel(t, naturalPositionOf(player))} · {team}
                  </p>
                </div>
                <div className="text-right">
                  <p className="text-xs text-gray-500 dark:text-gray-400">
                    {t("scouting.scoutLabel", {
                      name: scout.display_name,
                    })}
                  </p>
                  <div className="flex items-center gap-1.5 justify-end mt-0.5">
                    <Clock className="w-3 h-3 text-accent-500" />
                    <span className="text-xs font-heading font-bold text-accent-500">
                      {t("scouting.daysLeft", { days: assignment.days_remaining })}
                    </span>
                  </div>
                </div>
              </div>
            );

            if (contextItems.length === 0) {
              return row;
            }

            return (
              <ContextMenu items={contextItems} key={assignment.id}>
                {row}
              </ContextMenu>
            );
          })}
        </div>
      </CardBody>
    </Card>
  );
}
