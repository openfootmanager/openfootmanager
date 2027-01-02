// The shortlist as cards, for a manager who keeps every list so.
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";

import { shownAge } from "../../lib/helpers";
import { naturalPositionOf } from "../../lib/positions";
import PlayerCard from "../PlayerCard";
import { CardGrid } from "../ui";
import type { ShortlistedYouth } from "./youthShortlist.model";

interface YouthShortlistCardsProps {
  youths: readonly ShortlistedYouth[];
  opinionOf: (youth: ShortlistedYouth) => ReactNode;
  reportOf: (youth: ShortlistedYouth) => string;
  wageOf: (youth: ShortlistedYouth) => string;
  worthOf: (youth: ShortlistedYouth) => string;
  decisionsFor: (youth: ShortlistedYouth) => ReactNode;
}

export default function YouthShortlistCards({
  youths,
  opinionOf,
  reportOf,
  wageOf,
  worthOf,
  decisionsFor,
}: YouthShortlistCardsProps) {
  const { t } = useTranslation();
  if (youths.length === 0) {
    return (
      <p className="p-8 text-center text-body text-fg-muted">{t("youthAcademy.shortlistNone")}</p>
    );
  }
  return (
    <div className="p-4">
      <CardGrid>
        {youths.map((youth) => (
          <li key={youth.player.id} className="min-w-0">
            <PlayerCard
              portrait={youth.player}
              name={youth.player.full_name}
              position={naturalPositionOf(youth.player)}
              nationality={youth.player.nationality}
              age={shownAge({ age: youth.age })}
              teamName={null}
              status={
                <>
                  <div>{opinionOf(youth)}</div>
                  <p className="text-caption text-fg-muted">{reportOf(youth)}</p>
                  {decisionsFor(youth)}
                </>
              }
              facts={[
                { label: t("finances.wagePerWeek"), value: wageOf(youth) },
                { label: t("finances.marketValue"), value: worthOf(youth) },
              ]}
            />
          </li>
        ))}
      </CardGrid>
    </div>
  );
}
