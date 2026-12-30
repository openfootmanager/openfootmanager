import { useEffect, useEffectEvent, useMemo, useRef, useState } from "react";
import {
  type CompetitionField,
  previewParticipantCount,
} from "../../../services/packageEditorService";
import { useTranslation } from "react-i18next";
import { Trophy } from "lucide-react";
import type { CompetitionDef } from "./types";

interface CompetitionPreviewCardProps {
  field: CompetitionField;
  editingIndex?: number | null;
  idPending?: boolean;
  competition: CompetitionDef;
  logoDataUrl: string | null;
}

const MONTH_NAMES = [
  "Jan",
  "Feb",
  "Mar",
  "Apr",
  "May",
  "Jun",
  "Jul",
  "Aug",
  "Sep",
  "Oct",
  "Nov",
  "Dec",
];

function ParticipantCount({
  field,
  competition,
  editingIndex = null,
  idPending,
}: Omit<CompetitionPreviewCardProps, "logoDataUrl">) {
  const { t } = useTranslation();
  const [participantCount, setParticipantCount] = useState<number | null>(null);
  // Logo saves can replace the project arrays without changing any selector inputs.
  const fieldKey = useMemo(
    () =>
      JSON.stringify([
        field.teams.map(({ id, country, reputationRange }) => [id, country, reputationRange]),
        field.countries.map(({ id, confederation }) => [id, confederation]),
        field.confederations.map(({ id }) => id),
        field.competitions.map(({ id, participants }, index) =>
          index === editingIndex ? null : [id, participants],
        ),
      ]),
    [field, editingIndex],
  );
  const draftKey = JSON.stringify([competition.id, competition.participants]);
  const answered = useRef<{ fieldKey: string; draftKey: string } | null>(null);
  const request = useEffectEvent(() => previewParticipantCount(field, competition, editingIndex));
  useEffect(() => {
    if (idPending) return;
    if (answered.current?.fieldKey === fieldKey && answered.current.draftKey === draftKey) return;
    let cancelled = false;
    const timer = setTimeout(async () => {
      try {
        const count = await request();
        if (cancelled) return;
        answered.current = { fieldKey, draftKey };
        setParticipantCount(count);
      } catch {
        // Incomplete drafts may not deserialize yet.
        if (cancelled) return;
        answered.current = null;
        setParticipantCount(null);
      }
    }, 250);
    return () => {
      cancelled = true;
      clearTimeout(timer);
    };
  }, [fieldKey, draftKey, idPending]);

  return (
    <output className="text-caption text-fg-muted empty:sr-only">
      {participantCount !== null && (
        <>
          <span className="uppercase tracking-wide">
            {t("worldEditor.competitionExplicitTeams")}{" "}
          </span>
          <span className="text-fg font-mono">{participantCount}</span>
        </>
      )}
    </output>
  );
}

export function CompetitionPreviewCard({
  competition,
  logoDataUrl,
  field,
  editingIndex,
  idPending,
}: CompetitionPreviewCardProps) {
  const { t } = useTranslation();

  return (
    <div className="rounded-2xl border border-gray-200 dark:border-navy-600 overflow-hidden bg-white dark:bg-navy-700 shadow-sm select-none">
      {/* Header banner */}
      <div className="h-20 bg-gradient-to-br from-primary-600 to-primary-800 flex items-center justify-center">
        {logoDataUrl ? (
          <img src={logoDataUrl} alt="" className="w-14 h-14 object-contain drop-shadow-md" />
        ) : (
          <div className="w-14 h-14 rounded-xl bg-white/10 border border-white/20 flex items-center justify-center">
            <Trophy className="w-7 h-7 text-white/70" />
          </div>
        )}
      </div>

      <div className="p-3 flex flex-col gap-2.5">
        {/* Name */}
        <div>
          <p className="font-heading font-bold text-sm uppercase tracking-wide text-gray-900 dark:text-white leading-tight">
            {competition.name || (
              <span className="text-gray-400 italic">
                {t("worldEditor.previewPlaceholder.competition")}
              </span>
            )}
          </p>
          {competition.id && (
            <p className="text-[10px] text-gray-400 dark:text-gray-500 font-mono mt-0.5">
              {competition.id}
            </p>
          )}
        </div>

        {/* Type + Scope */}
        <div className="flex gap-1.5 flex-wrap">
          <span className="text-[10px] font-heading font-bold uppercase tracking-wide px-1.5 py-0.5 rounded bg-primary-50 dark:bg-primary-500/10 text-primary-600 dark:text-primary-400">
            {t(`teamSelect.kinds.${competition.type}`, { defaultValue: competition.type })}
          </span>
          <span className="text-[10px] font-heading font-bold uppercase tracking-wide px-1.5 py-0.5 rounded bg-gray-100 dark:bg-navy-600 text-gray-500 dark:text-gray-400">
            {t(`teamSelect.scopes.${competition.scope}`, { defaultValue: competition.scope })}
          </span>
        </div>

        {/* Format */}
        <div className="text-[11px] text-gray-500 dark:text-gray-400">
          <span className="uppercase tracking-wide">{t("worldEditor.competitionFormat")} </span>
          <span className="text-gray-700 dark:text-gray-200">
            {t(`worldEditor.competitionFormats.${competition.format.kind}`, {
              defaultValue: competition.format.kind,
            })}
          </span>
        </div>

        {/* The form remounts on a new edit session. An id suggestion belongs to the same draft. */}
        <ParticipantCount
          key={JSON.stringify([
            editingIndex === undefined ? competition.id : editingIndex,
            field.packageType,
          ])}
          competition={competition}
          field={field}
          editingIndex={editingIndex}
          idPending={idPending}
        />

        {/* Region / Country */}
        {(competition.regionId || competition.countryId) && (
          <div className="text-[11px] text-gray-500 dark:text-gray-400">
            <span className="uppercase tracking-wide">
              {competition.regionId
                ? t("worldEditor.competitionRegionId")
                : t("worldEditor.competitionCountryId")}{" "}
            </span>
            <span className="text-gray-700 dark:text-gray-200 font-mono">
              {competition.regionId ?? competition.countryId}
            </span>
          </div>
        )}

        {/* Season start */}
        {competition.seasonStartMonth && (
          <div className="text-[11px] text-gray-500 dark:text-gray-400">
            <span className="uppercase tracking-wide">
              {t("worldEditor.competitionSeasonMonth")}{" "}
            </span>
            <span className="text-gray-700 dark:text-gray-200">
              {MONTH_NAMES[(competition.seasonStartMonth - 1) % 12]}
              {competition.seasonStartDay ? ` ${competition.seasonStartDay}` : ""}
            </span>
          </div>
        )}

        {/* Priority */}
        <div className="text-[11px] text-gray-500 dark:text-gray-400">
          <span className="uppercase tracking-wide">{t("worldEditor.competitionPriority")} </span>
          <span className="text-gray-700 dark:text-gray-200 font-mono">{competition.priority}</span>
        </div>
      </div>
    </div>
  );
}
