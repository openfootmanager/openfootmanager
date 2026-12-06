import type { JSX } from "react";
import { useTranslation } from "react-i18next";

import { useRatingTiers } from "../../hooks/useRatingTiers";
import { usePositionTable } from "../../hooks/usePositionGroups";
import { ratingTierClass } from "../../lib/ratingTier";
import { naturalPositionOf } from "../../lib/positions";
import type { PlayerData } from "../../store/gameStore";

const ATTRIBUTE_GROUPS: {
  labelKey: string;
  attrs: Array<keyof PlayerData["attributes"]>;
}[] = [
  {
    labelKey: "common.attrGroups.physical",
    attrs: ["pace", "stamina", "strength", "agility"],
  },
  {
    labelKey: "common.attrGroups.technical",
    attrs: ["passing", "shooting", "tackling", "dribbling", "defending"],
  },
  {
    labelKey: "common.attrGroups.mental",
    attrs: [
      "positioning",
      "vision",
      "decisions",
      "composure",
      "aggression",
      "teamwork",
      "leadership",
    ],
  },
  {
    labelKey: "common.attrGroups.goalkeeper",
    attrs: ["handling", "reflexes", "aerial"],
  },
] as const;

/**
 * 球员属性一览：按组（物理/技术/精神/门将）显示属性条与数值。
 * 非门将不显示门将组。供详情抽屉与对比面板共享。
 */
export default function PlayerAttributes({ player }: { player: PlayerData }): JSX.Element {
  const tierOf = useRatingTiers();
  const { t } = useTranslation();
  const positions = usePositionTable();
  const keeper = positions.groupOf(naturalPositionOf(player)) === "Goalkeeper";

  return (
    <div className="space-y-4">
      {ATTRIBUTE_GROUPS.filter(
        (group) => group.labelKey !== "common.attrGroups.goalkeeper" || keeper,
      ).map((group) => (
        <div key={group.labelKey}>
          <h4 className="text-sm font-heading font-bold uppercase tracking-widest text-fg-muted mb-2">
            {t(group.labelKey)}
          </h4>
          <div className="space-y-2">
            {group.attrs.map((attr) => {
              const value = player.attributes[attr];
              return (
                <div
                  key={attr}
                  className="grid grid-cols-[minmax(0,1fr)_40px] gap-3 items-center"
                >
                  <div>
                    <div className="text-xs text-fg-muted mb-1">
                      {t(`common.attributes.${attr}`)}
                    </div>
                    <div className="h-2 rounded-full bg-panel-2 overflow-hidden">
                      <div
                        className={`h-full rounded-full ${ratingTierClass(tierOf(value), "bar")}`}
                        style={{ width: `${value}%` }}
                      />
                    </div>
                  </div>
                  <span
                    className={`text-sm font-heading font-bold tabular-nums ${ratingTierClass(
                      tierOf(value),
                      "text",
                    )}`}
                  >
                    {value}
                  </span>
                </div>
              );
            })}
          </div>
        </div>
      ))}
    </div>
  );
}
