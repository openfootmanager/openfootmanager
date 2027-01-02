import { ArrowDown, ArrowUp } from "lucide-react";
import { useTranslation } from "react-i18next";
import type { TableZones } from "../../store/generated/TableZones";

interface StandingsPositionProps {
  place: number;
  zones?: TableZones;
  teamId: string;
  testIdPrefix: string;
  className: string;
}

export function StandingsPosition({
  place,
  zones,
  teamId,
  testIdPrefix,
  className,
}: StandingsPositionProps) {
  const { t } = useTranslation();
  const up = zones?.promotion.includes(place);
  const down = zones?.relegation.includes(place);
  const direction = up ? "promotion" : down ? "relegation" : undefined;
  const label = up ? t("schedule.promotionZone") : down ? t("schedule.relegationZone") : undefined;
  const tone = up
    ? "border-l-2 border-positive text-positive"
    : down
      ? "border-l-2 border-danger text-danger"
      : "text-fg-muted";
  const Arrow = up ? ArrowUp : ArrowDown;
  return (
    <td
      className={`${className} whitespace-nowrap font-heading text-body font-bold ${tone}`}
      aria-label={label ? `${place} ${label}` : undefined}
      data-testid={direction ? `${testIdPrefix}-${direction}-${teamId}` : undefined}
    >
      {place}
      {direction && <Arrow aria-hidden="true" className="ml-1 inline size-3.5" />}
    </td>
  );
}

export function StandingsLegend({ zones }: { zones?: TableZones }) {
  const { t } = useTranslation();
  if (!zones || (!zones.promotion.length && !zones.relegation.length)) return null;
  return (
    <div className="flex flex-wrap gap-5 border-t border-line px-4 py-2.5 text-caption text-fg-muted">
      {zones.promotion.length > 0 && (
        <span className="flex items-center gap-1.5">
          <ArrowUp aria-hidden="true" className="size-3.5 text-positive" />
          {t("schedule.promotionZone")}
        </span>
      )}
      {zones.relegation.length > 0 && (
        <span className="flex items-center gap-1.5">
          <ArrowDown aria-hidden="true" className="size-3.5 text-danger" />
          {t("schedule.relegationZone")}
        </span>
      )}
    </div>
  );
}
