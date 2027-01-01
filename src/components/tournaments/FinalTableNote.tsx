import { useTranslation } from "react-i18next";

import { formatMatchDate } from "../../lib/helpers";
import { Badge } from "../ui";

interface FinalTableNoteProps {
  newSeasonStartsOn: string | null;
}

/** Says that the table below is last season's, and when the new season starts. */
export default function FinalTableNote({ newSeasonStartsOn }: FinalTableNoteProps) {
  const { t } = useTranslation();

  return (
    <div
      role="note"
      className="mb-5 flex flex-wrap items-center gap-2 rounded-xl border border-line bg-panel px-4 py-3"
    >
      <Badge variant="accent">{t("season.lastSeasonsFinalTable")}</Badge>
      {newSeasonStartsOn && (
        <span className="text-body text-fg">
          {t("season.newSeasonStartsOn", { date: formatMatchDate(newSeasonStartsOn) })}
        </span>
      )}
    </div>
  );
}
