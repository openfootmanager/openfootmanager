import { Users } from "lucide-react";
import { useTranslation } from "react-i18next";

import { findTacticsPresetBySetup } from "../tactics/TacticsTab.helpers";
import { Badge } from "../ui";
import { type SquadRoleCoverage, translatePositionAbbreviation } from "./SquadTab.helpers";

interface SquadCoverageProps {
  teamName: string;
  formation: string;
  activePlayStyle: string;
  shown: number;
  total: number;
  roleCoverage: readonly SquadRoleCoverage[] | null;
  thinCoverageCount: number;
}

export function SquadCoverage({
  teamName,
  formation,
  activePlayStyle,
  shown,
  total,
  roleCoverage,
  thinCoverageCount,
}: SquadCoverageProps) {
  const { t } = useTranslation();
  const currentPreset = findTacticsPresetBySetup(formation, activePlayStyle);
  return (
    <div className="p-4 border-b border-gray-100 dark:border-navy-600 bg-linear-to-r from-navy-700 to-navy-800 rounded-t-xl">
      <h3 className="text-sm font-heading font-bold text-white uppercase tracking-wide flex items-center gap-2">
        <Users className="w-4 h-4 text-accent-400" />
        {t("squad.title", { team: teamName })}
      </h3>
      <p className="text-xs text-gray-400 mt-0.5">
        {shown} / {total} {t("squad.playersLabel")}
      </p>
      <p className="text-xs text-gray-400 mt-1">
        {t("squad.currentPlan")}: {formation} /{" "}
        {currentPreset
          ? t(`tactics.presetNames.${currentPreset.id}`, currentPreset.id)
          : t(`common.playStyles.${activePlayStyle}`, activePlayStyle)}
      </p>
      {roleCoverage ? (
        <div className="mt-3 flex flex-col gap-2">
          <div className="flex flex-wrap items-center gap-2">
            <span className="text-xs font-heading font-bold uppercase tracking-wider text-gray-300">
              {t("squad.coverageTitle")}
            </span>
            <Badge variant={thinCoverageCount > 0 ? "danger" : "success"} size="sm">
              {thinCoverageCount > 0
                ? t("squad.coverageNeedsAttention", {
                    count: thinCoverageCount,
                  })
                : t("squad.coverageStable")}
            </Badge>
          </div>
          <div className="flex flex-wrap gap-2">
            {roleCoverage.map((coverage) => (
              <Badge
                key={coverage.role}
                variant={
                  coverage.status === "covered"
                    ? "success"
                    : coverage.status === "thin"
                      ? "accent"
                      : "danger"
                }
                size="sm"
                className="gap-1"
              >
                <span>{translatePositionAbbreviation(t, coverage.role)}</span>
                <span>
                  {t("squad.coverageBadge", {
                    starters: coverage.naturalStarters,
                    required: coverage.requiredSlots,
                    bench: coverage.benchOptions,
                  })}
                </span>
              </Badge>
            ))}
          </div>
        </div>
      ) : null}
    </div>
  );
}
