import { useTranslation } from "react-i18next";

import type { GamePlayerData, ScoutingAssignment, StaffData } from "../../store/gameStore";
import { countryName } from "../../lib/countries";
import { Badge, Card, CardBody, CardHeader, CountryFlag, ProgressBar } from "../ui";
import { Eye } from "lucide-react";
import { MAX_ASSIGNMENTS_PER_SCOUT } from "../../store/generated/GameRules";
import { scoutAssignmentCount } from "./ScoutingTab.helpers";

interface ScoutingScoutDetailsCardProps {
  scouts: StaffData[];
  assignments: ScoutingAssignment[];
  players: GamePlayerData[];
}

function JudgingScore({ label, value }: { label: string; value: number }) {
  return (
    <div>
      <p className="text-[10px] text-gray-400 dark:text-gray-500 font-heading uppercase">{label}</p>
      <div className="forced-colors:flex forced-colors:items-center forced-colors:gap-2">
        <ProgressBar value={value} label={label} className="forced-colors:flex-1" />
        <span aria-hidden="true" className="hidden text-caption tabular-nums forced-colors:inline">
          {value}
        </span>
      </div>
    </div>
  );
}

export default function ScoutingScoutDetailsCard({
  scouts,
  assignments,
  players,
}: ScoutingScoutDetailsCardProps) {
  const { t, i18n } = useTranslation();

  if (scouts.length === 0) {
    return null;
  }

  return (
    <Card>
      <CardHeader>{t("scouting.yourScouts")}</CardHeader>
      <CardBody>
        <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
          {scouts.map((scout) => {
            const count = scoutAssignmentCount(assignments, scout.id);
            const isFull = count >= MAX_ASSIGNMENTS_PER_SCOUT;
            const scoutAssignments = assignments.filter(
              (assignment) => assignment.scout_id === scout.id,
            );

            return (
              <div
                key={scout.id}
                className="p-3 rounded-lg border border-gray-200 dark:border-navy-600"
              >
                <div className="flex items-center gap-3">
                  <div className="w-9 h-9 rounded-lg bg-accent-500/10 flex items-center justify-center">
                    <Eye className="w-4 h-4 text-accent-500" />
                  </div>
                  <div className="flex-1">
                    <p className="font-heading font-bold text-sm text-gray-800 dark:text-gray-100">
                      {scout.display_name}
                    </p>
                    <div className="text-[10px] text-gray-400 dark:text-gray-500 mt-0.5 flex items-center gap-1">
                      <CountryFlag
                        code={scout.nationality}
                        locale={i18n.language}
                        className="text-xs leading-none"
                      />
                      <span>{countryName(scout.nationality, i18n.language)}</span>
                    </div>
                  </div>
                  <Badge variant={isFull ? "accent" : "success"} size="sm">
                    {count}/{MAX_ASSIGNMENTS_PER_SCOUT} {t("scouting.slots")}
                  </Badge>
                </div>
                <div className="mt-2 grid grid-cols-2 gap-2">
                  <JudgingScore
                    label={t("scouting.judgingAbility")}
                    value={scout.attributes.judgingAbility}
                  />
                  <JudgingScore
                    label={t("scouting.judgingPotential")}
                    value={scout.attributes.judgingPotential}
                  />
                </div>
                {scoutAssignments.length > 0 && (
                  <div className="mt-2 flex flex-col gap-1">
                    {scoutAssignments.map((assignment) => {
                      const player = players.find(
                        (currentPlayer) => currentPlayer.id === assignment.player_id,
                      );

                      return player ? (
                        <p key={assignment.id} className="text-xs text-gray-500 dark:text-gray-400">
                          {t("scouting.scoutLabel", { name: "" })}
                          <span className="font-heading font-bold text-gray-700 dark:text-gray-300">
                            {player.full_name}
                          </span>{" "}
                          - {assignment.days_remaining}d
                        </p>
                      ) : null;
                    })}
                  </div>
                )}
              </div>
            );
          })}
        </div>
      </CardBody>
    </Card>
  );
}
