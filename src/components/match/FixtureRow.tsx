import { useTranslation } from "react-i18next";
import type { FixtureResult } from "../../services/scheduleService";
import ContextMenu, { type ContextMenuItem } from "../ContextMenu";
import { buildViewTeamMenuItem } from "../playerActions/playerContextMenuItems";
import MovedFromNote from "../schedule/MovedFromNote";
import { Badge } from "../ui";
import { INSET_FOCUS_RING } from "../ui/focusRing";
import { useReportScore } from "./MatchReportWindow";

interface FixtureRowProps {
  fixtureId: string;
  homeId: string;
  awayId: string;
  homeName: string;
  awayName: string;
  result: FixtureResult | null;
  userTeamId: string | null;
  onSelectTeam?: (id: string) => void;
  isClubTeam?: (id: string) => boolean;
  movedFrom?: string | null;
  testId: string;
}

export default function FixtureRow({
  fixtureId,
  homeId,
  awayId,
  homeName,
  awayName,
  result,
  userTeamId,
  onSelectTeam,
  isClubTeam,
  movedFrom,
  testId,
}: FixtureRowProps) {
  const { t } = useTranslation();
  const report = useReportScore(
    result ? { fixtureId, homeId, awayId, homeName, awayName, result } : null,
  );
  const isUserMatch = homeId === userTeamId || awayId === userTeamId;
  const menuItems: ContextMenuItem[] = [];
  const team = (id: string, name: string, align: "text-right" | "text-left") => {
    const tone = id === userTeamId ? "text-selected" : "text-fg";
    const style = `min-w-0 flex-1 truncate font-semibold text-body ${align} ${tone}`;
    if (!onSelectTeam || (isClubTeam && !isClubTeam(id))) {
      return (
        <span className={style} title={name}>
          {name}
        </span>
      );
    }
    const select = () => onSelectTeam(id);
    menuItems.push({
      ...buildViewTeamMenuItem(t, select),
      label: `${t("common.viewTeam")}: ${name}`,
      truncateLabel: true,
    });
    return (
      <button
        type="button"
        title={name}
        onClick={select}
        className={`${style} rounded hover:underline ${INSET_FOCUS_RING}`}
      >
        {name}
      </button>
    );
  };

  const home = team(homeId, homeName, "text-right");
  const away = team(awayId, awayName, "text-left");
  if (report) menuItems.push(report.menuItem);
  const row = (
    <div
      className={`flex min-w-0 items-center gap-3 px-5 py-3 ${isUserMatch ? "bg-selected-tint" : ""}`}
      data-testid={testId}
    >
      {home}
      <div className="w-24 shrink-0 text-center wrap-anywhere">
        {report ? (
          <button
            {...report.buttonProps}
            className={`${report.buttonProps.className} min-h-row px-2 text-heading text-fg whitespace-nowrap`}
          >
            {report.score}
          </button>
        ) : (
          <Badge variant="neutral" size="sm">
            {t("common.vs")}
          </Badge>
        )}
        {movedFrom && <MovedFromNote originalDate={movedFrom} testId={`moved-from-${fixtureId}`} />}
      </div>
      {away}
    </div>
  );
  return menuItems.length ? <ContextMenu items={menuItems}>{row}</ContextMenu> : row;
}
