// The youngsters the manager has put on the shortlist: each lives in the inbox message the backend
// opened for him, so the list is read from there and answers through it.
import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";

import { useListView } from "../../hooks/useListView";
import { useShortlistFigures } from "../../hooks/useShortlistFigures";
import { formatDate } from "../../lib/dateFormatting";
import { formatMarketValue, formatWeeklyWageOrRange, shownAge } from "../../lib/helpers";
import { gameKnowledgeRevision } from "../../lib/playerKnowledge";
import { naturalPositionOf } from "../../lib/positions";
import { ratingTierClass } from "../../lib/ratingTier";
import { resolveMessageAction } from "../../services/inboxService";
import type { GameStateData } from "../../store/gameStore";
import type { PotentialOpinion } from "../../store/generated/PotentialOpinion";
import { resolveTranslatedErrorMessage } from "../../utils/errorMessage";
import PlayerPositionBadge from "../PlayerPositionBadge";
import { bandWords } from "../playerProfile/PlayerProfilePotentialOpinion";
import { Badge, Button, Card, CardBody, CardHeader, CountryFlag, DataTable } from "../ui";
import { type ShortlistedYouth, shortlistedYouths } from "./youthShortlist.model";
import YouthShortlistCards from "./YouthShortlistCards";

interface YouthShortlistProps {
  gameState: GameStateData;
  onGameUpdate: (game: GameStateData) => void;
}

export default function YouthShortlist({ gameState, onGameUpdate }: YouthShortlistProps) {
  const { t, i18n } = useTranslation();
  const [deciding, setDeciding] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const youths = useMemo(() => shortlistedYouths(gameState.messages ?? []), [gameState.messages]);
  // The switch is on the prospects' list below: one choice for every list.
  const [view] = useListView();
  const { opinions, wages, values } = useShortlistFigures(
    youths.map(({ messageId }) => messageId),
    gameKnowledgeRevision(gameState),
  );

  const decide = async (youth: ShortlistedYouth, option: "sign" | "discard") => {
    setDeciding(true);
    setError(null);
    try {
      const { game } = await resolveMessageAction(youth.messageId, youth.actionId, option);
      onGameUpdate(game);
    } catch (failure) {
      setError(resolveTranslatedErrorMessage(failure));
    } finally {
      setDeciding(false);
    }
  };

  const decisions = (youth: ShortlistedYouth) => (
    <div className="flex justify-end gap-2">
      {(["sign", "discard"] as const).map((option) => {
        const label = t(`be.msg.youthRecruitment.option.${option}.label`);
        return (
          <Button
            key={option}
            type="button"
            size="sm"
            variant={option === "sign" ? "outline" : "ghost"}
            disabled={deciding}
            aria-label={`${label}: ${youth.player.full_name}`}
            onClick={() => {
              void decide(youth, option);
            }}
          >
            {label}
          </Button>
        );
      })}
    </div>
  );

  const opinionOf = ({ player }: ShortlistedYouth) => <Opinion opinion={opinions[player.id]} />;
  const reportOf = ({ scout, date }: ShortlistedYouth) =>
    `${scout} · ${formatDate(date, i18n.language)}`;
  const wageOf = ({ player }: ShortlistedYouth) => {
    const wage = wages[player.id];
    return wage ? formatWeeklyWageOrRange(wage.from, wage.to) : "–";
  };
  const worthOf = ({ player }: ShortlistedYouth) => {
    const value = values[player.id];
    return value ? formatMarketValue(value.from, value.to) : "–";
  };

  const table = (
    <DataTable
      label={t("youthAcademy.shortlistTitle")}
      rows={youths}
      rowKey={(youth) => youth.player.id}
      rowName={(youth) => youth.player.full_name}
      empty={t("youthAcademy.shortlistNone")}
      primaryAside={({ player }) => (
        <CountryFlag code={player.nationality} locale={i18n.language} />
      )}
      columns={[
        {
          key: "name",
          header: t("youthAcademy.player"),
          primary: true,
          cell: ({ player }) => player.full_name,
        },
        {
          key: "position",
          header: t("youthAcademy.pos"),
          cell: ({ player }) => <PlayerPositionBadge position={naturalPositionOf(player)} />,
        },
        {
          key: "age",
          header: t("youthAcademy.age"),
          numeric: true,
          cell: ({ age }) => shownAge({ age }),
        },
        {
          key: "opinion",
          header: t("playerProfile.potentialOpinion.scoutsOpinion"),
          wrap: true,
          cell: opinionOf,
        },
        {
          key: "report",
          header: t("youthAcademy.shortlistReport"),
          drawer: "always",
          cell: reportOf,
        },
        {
          key: "wage",
          header: t("finances.wagePerWeek"),
          numeric: true,
          drawer: true,
          cell: wageOf,
        },
        {
          key: "value",
          header: t("finances.marketValue"),
          numeric: true,
          drawer: "always",
          cell: worthOf,
        },
      ]}
      rowAction={{ header: t("common.actions"), cell: decisions }}
    />
  );

  return (
    <Card>
      <CardHeader>{t("youthAcademy.shortlistTitle")}</CardHeader>
      <CardBody className="p-0">
        <p className="px-4 pt-4 text-body text-fg-muted">{t("youthAcademy.shortlistHint")}</p>
        {error ? (
          <p role="alert" className="px-4 pt-2 text-body text-danger">
            {error}
          </p>
        ) : null}
        {view === "cards" ? (
          <YouthShortlistCards
            youths={youths}
            opinionOf={opinionOf}
            reportOf={reportOf}
            wageOf={wageOf}
            worthOf={worthOf}
            decisionsFor={decisions}
          />
        ) : (
          table
        )}
      </CardBody>
    </Card>
  );
}

/** What the scout thinks he could become, in words and as a range, and whether that is old news. */
function Opinion({ opinion }: { opinion: PotentialOpinion | undefined }) {
  const { t } = useTranslation();
  if (!opinion) return <span className="text-fg-muted">–</span>;
  const { source } = opinion;
  return (
    <>
      <span className={`font-semibold ${ratingTierClass(opinion.band, "text")}`}>
        {bandWords(opinion.band, t)}
      </span>
      <span className="ml-2 text-caption tabular-nums text-fg-muted">
        {t("playerProfile.potentialOpinion.range", { low: opinion.low, high: opinion.high })}
      </span>
      {source.kind === "scout" && !source.current ? (
        <Badge variant="accent" className="ml-2">
          {t("playerProfile.scoutReportOutOfDate")}
        </Badge>
      ) : null}
    </>
  );
}
