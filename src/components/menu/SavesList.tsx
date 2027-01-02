import type { Ref } from "react";
import { useTranslation } from "react-i18next";
import { formatDate } from "../../lib/helpers";
import { saveDisplayName } from "../../utils/backendI18n";
import { AlertTriangle, CalendarDays, Play, Clock, Trash2, X } from "lucide-react";
import { Spinner } from "../ui";
import MissedDaysBar, { type ShowMissedDays } from "../MissedDaysBar";
import { SaveFileNotices } from "./SaveFileNotices";
import { KeptCopiesNotice } from "./KeptCopiesNotice";
import { useKeptCopies } from "./useKeptCopies";

interface SaveEntry {
  id: string;
  name: string;
  manager_name: string;
  team_name: string;
  db_filename: string;
  checksum: string;
  created_at: string;
  last_played_at: string;
  /** In-game time progress from the save's database; absent when it could not be read. */
  game_date?: string | null;
  days_elapsed?: number | null;
}

interface SavesListProps {
  saves: SaveEntry[];
  /** Save files the listing could not read just now, named rather than left out (#1640). */
  unreadFiles?: string[];
  uncomparedFiles?: string[];
  isLoading: boolean;
  loadingSaveId?: string | null;
  /** Told how far the missed matches of the save being loaded have got; its row shows it. */
  showMissedDays?: Ref<ShowMissedDays>;
  confirmDeleteId: string | null;
  onLoad: (saveId: string) => void;
  onDelete: (saveId: string) => void;
  onConfirmDelete: (saveId: string | null) => void;
  onClose: () => void;
}

/** Only while a row can be clicked: in the dark theme it is also the colour of a progress bar's track. */
const ROW_HOVER =
  "hover:bg-primary-50 dark:hover:bg-navy-600 hover:border-primary-400 dark:hover:border-primary-500";

export default function SavesList({
  saves,
  unreadFiles = [],
  uncomparedFiles = [],
  isLoading,
  loadingSaveId,
  showMissedDays,
  confirmDeleteId,
  onLoad,
  onDelete,
  onConfirmDelete,
  onClose,
}: SavesListProps) {
  const { t, i18n } = useTranslation();
  const hasNotices = unreadFiles.length > 0 || uncomparedFiles.length > 0;

  return (
    <div className="flex flex-col gap-4">
      <div className="flex justify-between items-center mb-2">
        <h2 className="text-xl font-heading font-bold uppercase tracking-wide text-gray-900 dark:text-white transition-colors">
          {t("menu.loadGame")}
        </h2>
        <button
          type="button"
          onClick={onClose}
          className="text-gray-400 hover:text-gray-700 dark:hover:text-white transition-colors p-1 rounded-lg hover:bg-gray-100 dark:hover:bg-navy-600 focus:outline-hidden focus-visible:ring-2 focus-visible:ring-focus focus-visible:ring-offset-2 focus-visible:ring-offset-panel"
          aria-label={t("common.close")}
        >
          <X className="w-5 h-5" aria-hidden="true" />
        </button>
      </div>

      <div className="flex flex-col gap-3 max-h-[60vh] overflow-y-auto pr-1">
        {/* Mounted before loading starts, so the changed text is announced (ARIA22). The list
            load is announced by MainMenu's persistent region; this one covers a save being
            loaded from the list. */}
        <div role="status" className="sr-only">
          {loadingSaveId ? t("common.loading") : ""}
        </div>
        {!isLoading && hasNotices && (
          <div className="flex items-start gap-3 rounded-lg border border-line bg-warning-tint px-4 py-3">
            <AlertTriangle className="mt-0.5 h-5 w-5 shrink-0 text-warning" aria-hidden="true" />
            <div className="min-w-0 space-y-2 text-body text-warning">
              <SaveFileNotices unread={unreadFiles} uncompared={uncomparedFiles} />
            </div>
          </div>
        )}
        {isLoading ? (
          <div className="flex flex-col items-center gap-3 py-8 text-gray-500 dark:text-gray-400">
            <Spinner decorative className="w-8 h-8 border-4 border-primary-500" />
            <span className="text-sm font-heading uppercase tracking-wider">
              {t("menu.loadingSaves")}
            </span>
          </div>
        ) : saves.length === 0 && !hasNotices ? (
          <div className="text-gray-500 dark:text-gray-400 text-center py-8">
            {t("menu.noSaves")}
          </div>
        ) : (
          saves.map((save) => (
            <div
              key={save.id}
              className={`group relative flex flex-col gap-2 w-full p-4 bg-white dark:bg-navy-700 text-left rounded-xl transition-all duration-200 border border-gray-200 dark:border-navy-600 shadow-sm ${loadingSaveId ? "" : ROW_HOVER}`}
            >
              {confirmDeleteId === save.id ? (
                <DeleteQuestion
                  save={save}
                  isBusy={Boolean(loadingSaveId)}
                  onDelete={() => onDelete(save.id)}
                  onCancel={() => onConfirmDelete(null)}
                />
              ) : (
                <div className="flex items-center gap-3 w-full">
                  <button
                    type="button"
                    onClick={() => {
                      if (!loadingSaveId) onLoad(save.id);
                    }}
                    // The row being loaded keeps the focus, which `disabled` would drop.
                    aria-disabled={loadingSaveId === save.id}
                    disabled={Boolean(loadingSaveId) && loadingSaveId !== save.id}
                    className="flex flex-col gap-2 flex-1 text-left min-w-0 disabled:opacity-50"
                  >
                    <div className="flex justify-between items-center gap-3 w-full">
                      <span className="font-heading font-bold text-gray-900 dark:text-white text-lg uppercase tracking-wide min-w-0 break-words">
                        {saveDisplayName(save.name)}
                      </span>
                      {loadingSaveId === save.id ? (
                        // An old save is converted the first time it is opened, which can take ten
                        // seconds: a spinner this small does not say so on its own.
                        <span className="flex items-center gap-2 flex-shrink-0 text-body text-fg-muted">
                          {t("common.loading")}
                          <Spinner decorative className="w-4 h-4 border-2 border-primary-500" />
                        </span>
                      ) : (
                        <Play className="w-4 h-4 text-primary-500 opacity-0 group-hover:opacity-100 transition-all flex-shrink-0" />
                      )}
                    </div>
                    <div className="flex justify-between items-center w-full text-sm text-gray-500 dark:text-gray-400">
                      <span>{save.team_name.trim() || t("managersWorld.unemployed")}</span>
                      <div className="flex items-center gap-1">
                        <Clock className="w-3 h-3" />
                        <span>{formatDate(save.last_played_at, i18n.language)}</span>
                      </div>
                    </div>
                    {save.game_date ? (
                      <div className="flex items-center gap-1 w-full text-sm text-fg-muted">
                        <CalendarDays className="w-3 h-3" aria-hidden="true" />
                        <span>{formatDate(save.game_date, i18n.language)}</span>
                        <span aria-hidden="true">·</span>
                        {/* Day 1 on the opening day: days_elapsed is 0-based, so add one. */}
                        <span>
                          {t("menu.saveProgress", { days: (save.days_elapsed ?? 0) + 1 })}
                        </span>
                      </div>
                    ) : null}
                  </button>
                  <button
                    type="button"
                    onClick={(e) => {
                      e.stopPropagation();
                      onConfirmDelete(save.id);
                    }}
                    disabled={Boolean(loadingSaveId)}
                    className="p-1.5 rounded-lg text-gray-400 dark:text-gray-500 hover:text-red-500 dark:hover:text-red-400 hover:bg-red-50 dark:hover:bg-red-500/10 opacity-0 enabled:group-hover:opacity-100 disabled:group-hover:opacity-50 transition-all flex-shrink-0"
                    title={t("menu.deleteSave")}
                  >
                    <Trash2 className="w-4 h-4" />
                  </button>
                </div>
              )}
              {loadingSaveId === save.id && (
                <MissedDaysBar ref={showMissedDays} label={t("menu.playingMissedMatches")} />
              )}
            </div>
          ))
        )}
      </div>
    </div>
  );
}

function DeleteQuestion({
  save,
  isBusy,
  onDelete,
  onCancel,
}: {
  save: SaveEntry;
  isBusy: boolean;
  onDelete: () => void;
  onCancel: () => void;
}) {
  const { t } = useTranslation();
  const keptCopies = useKeptCopies(save.id);
  return (
    <div className="flex flex-col gap-2">
      {/* The string carries its own <strong> markup, so it has to go through
          the HTML parser — but the save name is player text and must not.
          `escapeValue` is globally false (src/i18n/index.ts), so it is
          re-enabled for this one interpolation. */}
      <p
        className="text-sm text-gray-700 dark:text-gray-300"
        dangerouslySetInnerHTML={{
          __html: t("menu.deleteConfirm", {
            name: saveDisplayName(save.name),
            interpolation: { escapeValue: true },
          }),
        }}
      />
      <KeptCopiesNotice copies={keptCopies} />
      <div className="flex gap-2">
        <button
          type="button"
          onClick={onDelete}
          disabled={isBusy || keptCopies === "looking"}
          className="flex-1 py-2 bg-red-500 enabled:hover:bg-red-600 disabled:opacity-50 text-white text-sm font-heading font-bold uppercase tracking-wider rounded-lg transition-colors"
        >
          {t("menu.delete")}
        </button>
        <button
          type="button"
          onClick={onCancel}
          className="flex-1 py-2 bg-gray-200 dark:bg-navy-600 hover:bg-gray-300 dark:hover:bg-navy-500 text-gray-700 dark:text-gray-300 text-sm font-heading font-bold uppercase tracking-wider rounded-lg transition-colors"
        >
          {t("menu.cancel")}
        </button>
      </div>
    </div>
  );
}
