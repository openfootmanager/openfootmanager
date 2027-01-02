import { choiceContrast } from "../ui/contrast";
import { CheckCheck, Trash2 } from "lucide-react";
import { useRef, type JSX } from "react";
import { useTranslation } from "react-i18next";

import { Badge, Button, Checkbox, Select } from "../ui";
import {
  getCategoryIcon,
  getFilterButtonClassName,
  type MessageSortOrder,
  UNREAD_FILTER,
} from "./inboxHelpers";
import { PAGE_FOCUS_RING } from "../ui/focusRing";

interface InboxToolbarProps {
  allMessagesCount: number;
  allVisibleSelected: boolean;
  someVisibleSelected: boolean;
  visibleMessageCount: number;
  bulkSelectionEnabled: boolean;
  categories: string[];
  categoryCounts: Map<string, number>;
  categoryFilter: string | null;
  selectedMessageCount: number;
  sortOrder: MessageSortOrder;
  unreadCount: number;
  onClearOld: () => void;
  onDeleteSelected: () => void;
  onMarkAllRead: () => void;
  onShowAll: () => void;
  onToggleSelectAll: () => void;
  onSortOrderChange: (sortOrder: MessageSortOrder) => void;
  onToggleBulkSelectionMode: () => void;
  /** Turns a category or the unread filter on, or off when it is on. */
  onToggleFilter: (filter: string) => void;
}

export default function InboxToolbar({
  allMessagesCount,
  allVisibleSelected,
  someVisibleSelected,
  visibleMessageCount,
  bulkSelectionEnabled,
  categories,
  categoryCounts,
  categoryFilter,
  selectedMessageCount,
  sortOrder,
  unreadCount,
  onClearOld,
  onDeleteSelected,
  onMarkAllRead,
  onShowAll,
  onToggleSelectAll,
  onSortOrderChange,
  onToggleBulkSelectionMode,
  onToggleFilter,
}: InboxToolbarProps): JSX.Element {
  const { t } = useTranslation();
  const allButtonRef = useRef<HTMLButtonElement>(null);
  const isUnreadFilterOn = categoryFilter === UNREAD_FILTER;

  function handleToggleUnread(): void {
    // With nothing unread, this button goes away once the filter is off; the focus must not go too.
    if (isUnreadFilterOn && unreadCount === 0) allButtonRef.current?.focus();
    onToggleFilter(UNREAD_FILTER);
  }

  return (
    <div className="flex gap-2 mb-4 flex-wrap shrink-0">
      <button
        type="button"
        ref={allButtonRef}
        aria-pressed={!categoryFilter}
        onClick={onShowAll}
        className={getFilterButtonClassName(!categoryFilter)}
      >
        {t("common.all")} ({allMessagesCount})
      </button>
      {unreadCount > 0 || isUnreadFilterOn ? (
        <button
          type="button"
          aria-pressed={isUnreadFilterOn}
          onClick={handleToggleUnread}
          className={getFilterButtonClassName(isUnreadFilterOn)}
        >
          {t("inbox.unread", { count: unreadCount })}
        </button>
      ) : null}
      {categories.map((category) => {
        const categoryIcon = getCategoryIcon(category);
        const count = categoryCounts.get(category) ?? 0;

        return (
          <button
            type="button"
            key={category}
            aria-pressed={categoryFilter === category}
            onClick={() => onToggleFilter(category)}
            className={getFilterButtonClassName(
              categoryFilter === category,
              "flex items-center gap-1.5",
            )}
          >
            {categoryIcon} {t(`inbox.categories.${category}`)} ({count})
          </button>
        );
      })}

      <div className="ml-auto flex flex-wrap items-center justify-end gap-2">
        <div className="flex items-center gap-2">
          <label
            htmlFor="inbox-sort-order"
            className="text-xs font-heading font-bold uppercase tracking-wider text-gray-500 dark:text-gray-400"
          >
            {t("inbox.sortLabel")}
          </label>
          <Select
            id="inbox-sort-order"
            value={sortOrder}
            onChange={(event) => onSortOrderChange(event.target.value as MessageSortOrder)}
            selectSize="sm"
            wrapperClassName="min-w-[170px]"
            aria-label={t("inbox.sortByDate")}
          >
            <option value="newest">{t("inbox.sortNewest")}</option>
            <option value="oldest">{t("inbox.sortOldest")}</option>
          </Select>
        </div>
        <Button
          type="button"
          aria-pressed={bulkSelectionEnabled}
          className={choiceContrast(bulkSelectionEnabled)}
          variant={bulkSelectionEnabled ? "primary" : "outline"}
          size="sm"
          onClick={onToggleBulkSelectionMode}
          data-testid="inbox-toggle-selection-mode"
        >
          {bulkSelectionEnabled ? t("inbox.cancelSelection") : t("inbox.selectMessages")}
        </Button>
        {bulkSelectionEnabled ? (
          <>
            <div className="flex items-center gap-2">
              <Checkbox
                id="inbox-select-all"
                checked={allVisibleSelected}
                indeterminate={someVisibleSelected && !allVisibleSelected}
                onChange={onToggleSelectAll}
                disabled={visibleMessageCount === 0}
                data-testid="inbox-select-all"
              />
              <label
                htmlFor="inbox-select-all"
                className="text-xs font-heading font-bold uppercase tracking-wider text-gray-500 dark:text-gray-400"
              >
                {t("inbox.selectAll")}
              </label>
            </div>
            <Badge variant="neutral" size="sm">
              {t("inbox.selectedCount", {
                count: selectedMessageCount,
              })}
            </Badge>
            <Button
              type="button"
              size="sm"
              onClick={onDeleteSelected}
              disabled={selectedMessageCount === 0}
              icon={<Trash2 className="w-4 h-4" />}
              className="bg-red-500 hover:bg-red-600 active:bg-red-700 focus:ring-red-500"
              data-testid="inbox-delete-selected"
            >
              {t("inbox.deleteSelected")}
            </Button>
          </>
        ) : null}
        {unreadCount > 0 ? (
          <button
            type="button"
            onClick={onMarkAllRead}
            className={`flex items-center gap-1.5 px-3 py-1.5 rounded-lg text-xs font-heading font-bold uppercase tracking-wider bg-white dark:bg-navy-800 text-fg-muted border border-gray-200 dark:border-navy-600 hover:text-selected hover:border-primary-300 transition-all ${PAGE_FOCUS_RING}`}
          >
            <CheckCheck className="w-3.5 h-3.5" />
            {t("inbox.markAllRead")}
          </button>
        ) : null}
        <button
          type="button"
          onClick={onClearOld}
          className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg text-xs font-heading font-bold uppercase tracking-wider bg-white dark:bg-navy-800 text-gray-500 dark:text-gray-400 border border-gray-200 dark:border-navy-600 hover:text-red-500 hover:border-red-300 transition-all"
        >
          <Trash2 className="w-3.5 h-3.5" />
          {t("inbox.clearOld")}
        </button>
      </div>
    </div>
  );
}
