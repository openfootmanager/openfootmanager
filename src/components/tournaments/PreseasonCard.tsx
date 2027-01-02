import { useTranslation } from "react-i18next";

import { formatMatchDate } from "../../lib/helpers";
import type { SeasonContextData } from "../../store/types";
import { Badge, Card, CardBody } from "../ui";

interface PreseasonCardProps {
  seasonContext: SeasonContextData;
  /** What the page can't show yet; null when last season's table fills the gap. */
  hint: string | null;
}

/** The player's own preseason, above whichever competition is open. */
export default function PreseasonCard({ seasonContext, hint }: PreseasonCardProps) {
  const { t } = useTranslation();

  return (
    <Card accent="accent" className="mb-5">
      <CardBody>
        <div className="flex flex-col gap-1.5">
          <div className="flex flex-wrap items-center gap-2">
            <Badge variant="accent" size="sm">
              {t(`season.phases.${seasonContext.phase}`)}
            </Badge>
            <span className="font-heading text-body font-bold text-fg">
              {seasonContext.season_start
                ? t("season.startsOn", { date: formatMatchDate(seasonContext.season_start) })
                : t("season.noOpener")}
            </span>
          </div>
          {hint && <p className="text-caption text-fg-muted">{hint}</p>}
        </div>
      </CardBody>
    </Card>
  );
}
