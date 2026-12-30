import type { JSX } from "react";
import { useTranslation } from "react-i18next";

import { Button } from "../ui";
import type { InjuredStartersCover } from "./TacticsTab.helpers";
import type { useTacticsLineup } from "./useTacticsLineup";

interface InjuredStartersNoticeProps {
  state: Pick<ReturnType<typeof useTacticsLineup>, "injuredCover" | "handleKeepLineup">;
}

/**
 * Tells the manager that the eleven shown is not the one saved: a starter is injured, the match
 * fields somebody else for him, and Continue goes on warning until the manager saves an eleven
 * without him. Keeping it is the manager's choice, since the injured man otherwise gets his place
 * back once he is fit.
 */
export default function InjuredStartersNotice({
  state: { injuredCover, handleKeepLineup },
}: InjuredStartersNoticeProps): JSX.Element | null {
  const { t } = useTranslation();
  if (!injuredCover) return null;
  const names = (players: InjuredStartersCover["injured"]) =>
    players.map((player) => player.match_name).join(", ");

  return (
    <div className="flex flex-wrap items-center justify-between gap-3 rounded-lg border border-line bg-warning-tint px-4 py-2">
      <p role="status" className="text-body text-fg">
        {t("tactics.injuredStarters.notice", {
          injured: names(injuredCover.injured),
          replacements: names(injuredCover.replacements),
        })}
      </p>
      <Button type="button" variant="outline" size="sm" onClick={() => void handleKeepLineup()}>
        {t("tactics.injuredStarters.keepLineup")}
      </Button>
    </div>
  );
}
