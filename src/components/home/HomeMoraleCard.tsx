import { useTranslation } from "react-i18next";

import type { PlayerData } from "../../store/gameStore";
import { naturalPositionOf } from "../../lib/positions";
import { MoraleValue, Badge, Card, CardBody, CardHeader, PlayerAvatar } from "../ui";
import { translatePositionAbbreviation } from "../squad/SquadTab.helpers";

interface HomeMoraleCardProps {
  hotPlayers: PlayerData[];
  coldPlayers: PlayerData[];
  onNavigate?: (tab: string) => void;
}

export default function HomeMoraleCard({
  hotPlayers,
  coldPlayers,
  onNavigate,
}: HomeMoraleCardProps) {
  const { t } = useTranslation();

  if (hotPlayers.length === 0 && coldPlayers.length === 0) {
    return null;
  }

  return (
    <Card>
      <CardHeader
        action={
          <button
            type="button"
            onClick={() => onNavigate?.("Squad")}
            className="text-primary-500 dark:text-primary-400 text-caption font-heading font-bold uppercase tracking-label hover:text-primary-600 dark:hover:text-primary-300 transition-colors rounded-sm focus:outline-none focus-visible:ring-2 focus-visible:ring-focus focus-visible:ring-offset-2 focus-visible:ring-offset-panel"
          >
            {t("dashboard.squad")}
          </button>
        }
      >
        {t("common.morale")}
      </CardHeader>
      <CardBody>
        <div className="flex flex-col gap-3">
          {[hotPlayers, coldPlayers]
            .filter((group) => group.length)
            .map((group) => (
              <div key={group[0].id} className="flex flex-col gap-1.5">
                {group.map((player) => (
                  <div
                    key={player.id}
                    className="@container/morale flex items-center gap-2 px-2 py-1.5 rounded-lg bg-sunken text-caption"
                  >
                    <PlayerAvatar
                      player={player}
                      className="flex h-7 w-7 shrink-0 items-center justify-center overflow-hidden rounded bg-panel font-heading font-bold text-fg-muted"
                    />
                    <span className="flex-1 truncate font-medium text-fg">{player.full_name}</span>
                    <Badge size="sm">
                      {translatePositionAbbreviation(t, naturalPositionOf(player))}
                    </Badge>
                    <MoraleValue value={player.morale} showWord />
                  </div>
                ))}
              </div>
            ))}
        </div>
      </CardBody>
    </Card>
  );
}
