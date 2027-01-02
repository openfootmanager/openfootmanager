import { CONTRAST_ROW_EDGE } from "../../ui/contrast";
import { createContext, useContext, useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Spinner } from "../../ui/Spinner";
import { Plus, Copy, Download, Edit2, Trash2, ArrowLeft, CheckCircle, X } from "lucide-react";
import { useRootFontPx } from "../../../hooks/useRootFontPx";
import { VirtualList } from "../../ui/VirtualList";
import { PANEL_FOCUS_RING } from "../../ui/focusRing";

// ---------------------------------------------------------------------------
// EntityListShell
// ---------------------------------------------------------------------------

/** The shell's Add button: where its rows send the focus when the last of them is deleted. */
const AddButton = createContext<React.RefObject<HTMLButtonElement | null> | null>(null);

interface EntityListShellProps {
  addLabel: string;
  onAdd: () => void;
  emptyLabel: string;
  isEmpty: boolean;
  children: React.ReactNode;
  searchSlot?: React.ReactNode;
  /** Sits under the rows: the match count, and the button that reveals more. */
  footerSlot?: React.ReactNode;
}

export function EntityListShell({
  addLabel,
  onAdd,
  emptyLabel,
  isEmpty,
  children,
  searchSlot,
  footerSlot,
}: EntityListShellProps) {
  const addButton = useRef<HTMLButtonElement>(null);

  return (
    <div className="flex flex-col gap-2">
      <button
        type="button"
        ref={addButton}
        onClick={onAdd}
        className={`flex items-center justify-center gap-2 w-full py-2.5 border border-dashed border-gray-300 dark:border-navy-500 rounded-xl text-sm text-fg-muted hover:text-selected hover:border-primary-400 dark:hover:border-primary-500 transition-colors ${PANEL_FOCUS_RING}`}
      >
        <Plus className="w-4 h-4" />
        <span className="font-heading font-bold uppercase tracking-wider">{addLabel}</span>
      </button>

      {searchSlot && <div>{searchSlot}</div>}

      {isEmpty && (
        <p className="text-xs text-gray-400 dark:text-gray-500 text-center py-4">{emptyLabel}</p>
      )}

      <AddButton.Provider value={addButton}>
        <div className="flex flex-col gap-2">{children}</div>
      </AddButton.Provider>

      {footerSlot}
    </div>
  );
}

// ---------------------------------------------------------------------------
// EntityListFooter
// ---------------------------------------------------------------------------

interface EntityListFooterProps {
  /** Rows the search and filters left. */
  matches: number;
  /** Whether this section holds any records at all. */
  hasRecords: boolean;
  /** Rows a range left out because the game decides the figure it asks about. */
  leftOut?: number;
}

/**
 * The line under an entity list: how many rows it holds, and the place a fruitless search is
 * reported: without it the panel just went blank, since the shell's empty message only covers a
 * section with no records in it at all. A live region, so a search into nothing is announced.
 */
export function EntityListFooter({ matches, hasRecords, leftOut = 0 }: EntityListFooterProps) {
  const { t } = useTranslation();

  if (!hasRecords) {
    return null;
  }

  return (
    <div
      role="status"
      className={`text-xs text-gray-500 dark:text-gray-400 ${matches === 0 ? "text-center py-4" : "text-right"}`}
    >
      <p>{matches === 0 ? t("common.noResults") : t("common.nResults", { count: matches })}</p>
      {leftOut > 0 && <p>{t("players.hiddenByGame", { count: leftOut })}</p>}
    </div>
  );
}

// ---------------------------------------------------------------------------
// EntityRowList
// ---------------------------------------------------------------------------

/**
 * One entity row's height and the gap below it, in rem so the UI text scale moves them with the text
 * inside (see [`VirtualList`], which positions rows by arithmetic and needs every row to have it).
 */
const ENTITY_ROW_HEIGHT_REM = 4;
const ENTITY_ROW_GAP_REM = 0.5;

interface EntityRowListProps<R extends { i: number }> {
  /** The rows the search and filters left, each carrying its index in the whole list. */
  rows: readonly R[];
  itemKey: (row: R) => string | number;
  renderRow: (row: R) => React.ReactNode;
  /** Names the list for assistive technology. */
  label: string;
  /** The selected record's index in the whole list: the list scrolls it into view when it changes. */
  selectedIndex?: number | null;
  /** What the rows are filtered by: the list goes back to its first row when it changes. */
  resetKey?: unknown;
  /** Enter or Space on a focused row: select that record. */
  onSelect?: (index: number) => void;
  /** One row's height and the space under it, for a list whose rows are not cards. */
  rowHeightRem?: number;
  gapRem?: number;
}

/**
 * The rows of an entity list, rendered a window at a time however long the list is. The editor
 * appended fifty rows per "Load more" and never removed any, which put 394,000 elements and a 5 GB
 * web view behind the full 17,098-player list.
 */
export function EntityRowList<R extends { i: number }>({
  rows,
  itemKey,
  renderRow,
  label,
  selectedIndex,
  resetKey,
  onSelect,
  rowHeightRem = ENTITY_ROW_HEIGHT_REM,
  gapRem = ENTITY_ROW_GAP_REM,
}: EntityRowListProps<R>) {
  const revealIndex = useMemo(() => {
    if (selectedIndex === null || selectedIndex === undefined) return null;
    const at = rows.findIndex((row) => row.i === selectedIndex);
    return at < 0 ? null : at;
  }, [rows, selectedIndex]);

  const rootPx = useRootFontPx();
  const addButton = useContext(AddButton);

  return (
    <VirtualList
      items={rows}
      rowHeight={rowHeightRem * rootPx}
      gap={gapRem * rootPx}
      itemKey={itemKey}
      renderItem={renderRow}
      aria-label={label}
      revealIndex={revealIndex}
      currentIndex={revealIndex}
      resetKey={resetKey}
      onActivate={onSelect ? (at) => onSelect(rows[at].i) : undefined}
      onEmptied={() => addButton?.current?.focus()}
    />
  );
}

// ---------------------------------------------------------------------------
// ExportCsvButton
// ---------------------------------------------------------------------------

/** Sits beside a list's search box and writes that entity type out as CSV. */
export function ExportCsvButton({ onClick }: { onClick: () => void }) {
  const { t } = useTranslation();
  return (
    <button
      type="button"
      onClick={onClick}
      title={t("worldEditor.exportCsv")}
      aria-label={t("worldEditor.exportCsv")}
      className={`flex items-center justify-center p-1.5 rounded-lg border border-gray-200 dark:border-navy-600 bg-white dark:bg-navy-700 text-fg-subtle hover:text-selected hover:border-primary-400 dark:hover:border-primary-500 transition-colors flex-shrink-0 ${PANEL_FOCUS_RING}`}
    >
      <Download className="w-3.5 h-3.5" />
    </button>
  );
}

// ---------------------------------------------------------------------------
// EntityRow
// ---------------------------------------------------------------------------

interface EntityRowProps {
  title: string;
  subtitle?: string;
  badge?: React.ReactNode;
  onEdit: () => void;
  onDelete: () => void;
  /** Omit to hide the duplicate action for entity types that don't support it. */
  onDuplicate?: () => void;
  editLabel: string;
  deleteLabel: string;
  duplicateLabel?: string;
  isSelected?: boolean;
  /** The virtual list item already announces the current record. */
  inVirtualList?: boolean;
  onClick?: () => void;
}

/**
 * Shows a truncated line in full while its row, or a control in it, has keyboard focus: a panel
 * drawn from `data-full`. It is a pseudo-element so the text is in the page once, and a screen
 * reader reads the line itself. It lies over the rows below, so it never takes their clicks, and
 * a row focused by a click does not open it.
 */
export const FOCUS_PANEL =
  "after:hidden group-focus-visible:after:block group-has-focus-visible:after:block after:pointer-events-none after:content-[attr(data-full)] after:absolute after:left-3 after:right-3 after:top-full after:z-20 after:mt-1 after:rounded-lg after:border after:border-gray-200 dark:after:border-navy-600 after:bg-white dark:after:bg-navy-700 after:px-3 after:py-2 after:text-caption after:text-gray-700 dark:after:text-gray-200 after:shadow-lg";

/** A row's icon button: 24px at least, in px because the smallest interface scale shrinks a rem. */
const ROW_ACTION =
  "inline-flex min-h-[24px] min-w-[24px] flex-shrink-0 items-center justify-center rounded-md p-1 transition-colors motion-reduce:transition-none focus-visible:outline-hidden focus-visible:ring-2 focus-visible:ring-focus";

interface EntityRowActionsProps
  extends Pick<
    EntityRowProps,
    "onEdit" | "onDelete" | "onDuplicate" | "editLabel" | "deleteLabel" | "duplicateLabel"
  > {
  confirming: boolean;
  onConfirmingChange: (confirming: boolean) => void;
}

/** A row's edit, duplicate and delete buttons; delete asks to be confirmed in their place. */
export function EntityRowActions({
  confirming,
  onConfirmingChange,
  onEdit,
  onDelete,
  onDuplicate,
  editLabel,
  deleteLabel,
  duplicateLabel,
}: EntityRowActionsProps) {
  const { t } = useTranslation();
  const deleteButton = useRef<HTMLButtonElement>(null);
  const cancelButton = useRef<HTMLButtonElement>(null);
  const asked = useRef(false);

  // The pressed button leaves the page: focus goes to Cancel, and back to Delete afterwards.
  useEffect(() => {
    if (confirming) {
      asked.current = true;
      cancelButton.current?.focus();
    } else if (asked.current) {
      asked.current = false;
      deleteButton.current?.focus();
    }
  }, [confirming]);

  function handleDeleteClick(e: React.MouseEvent) {
    e.stopPropagation();
    onConfirmingChange(true);
  }

  function handleConfirmDelete(e: React.MouseEvent) {
    e.stopPropagation();
    onConfirmingChange(false);
    onDelete();
  }

  function handleCancelDelete(e: React.MouseEvent) {
    e.stopPropagation();
    onConfirmingChange(false);
  }

  if (confirming) {
    return (
      <div className="flex items-center gap-1 flex-shrink-0">
        <button
          type="button"
          onClick={handleConfirmDelete}
          className={`${ROW_ACTION} border border-danger bg-danger-tint text-danger hover:bg-panel`}
          title={t("common.confirmDelete")}
        >
          <Trash2 className="w-3.5 h-3.5" />
        </button>
        <button
          type="button"
          ref={cancelButton}
          onClick={handleCancelDelete}
          className={`${ROW_ACTION} text-fg-muted hover:text-fg`}
          title={t("common.cancel")}
        >
          <X className="w-3.5 h-3.5" />
        </button>
      </div>
    );
  }
  return (
    // The buttons touch: each is wider than its icon, which spaces them.
    <div className="flex flex-shrink-0 items-center">
      <button
        type="button"
        onClick={(e) => {
          e.stopPropagation();
          onEdit();
        }}
        className={`${ROW_ACTION} text-fg-muted hover:text-fg`}
        title={editLabel}
      >
        <Edit2 className="w-4 h-4" />
      </button>
      {onDuplicate && (
        <button
          type="button"
          onClick={(e) => {
            e.stopPropagation();
            onDuplicate();
          }}
          className={`${ROW_ACTION} text-fg-muted hover:text-fg`}
          title={duplicateLabel}
          aria-label={duplicateLabel}
        >
          <Copy className="w-4 h-4" />
        </button>
      )}
      <button
        type="button"
        ref={deleteButton}
        onClick={handleDeleteClick}
        className={`${ROW_ACTION} text-fg-muted hover:text-danger`}
        title={deleteLabel}
      >
        <Trash2 className="w-4 h-4" />
      </button>
    </div>
  );
}

export function EntityRow({
  title,
  subtitle,
  badge,
  onEdit,
  onDelete,
  onDuplicate,
  editLabel,
  deleteLabel,
  duplicateLabel,
  isSelected,
  inVirtualList,
  onClick,
}: EntityRowProps) {
  const [confirming, setConfirming] = useState(false);

  return (
    <div
      role="group"
      aria-label={title}
      aria-current={(!inVirtualList && isSelected) || undefined}
      className={`group relative flex items-center gap-3 p-3 rounded-xl border transition-colors ${
        isSelected
          ? `border-primary-400 dark:border-primary-500 bg-primary-50 dark:bg-primary-500/10 ${CONTRAST_ROW_EDGE}`
          : "border-gray-200 dark:border-navy-600 bg-white dark:bg-navy-700 hover:border-gray-300 dark:hover:border-navy-500"
      } ${onClick ? "cursor-pointer" : ""}`}
      onClick={confirming ? undefined : onClick}
    >
      {badge}
      <div className="flex-1 min-w-0">
        <p className="font-heading font-bold text-sm uppercase tracking-wide text-gray-800 dark:text-gray-200 truncate">
          {title}
        </p>
        {subtitle && (
          // One line at every text scale: a wrapped subtitle would be taller than the row a virtual
          // list gives it (4rem = 1.5rem padding + 1.25rem title + 1rem caption + borders, so it fits
          // at any scale). The whole text is the title for a pointer, and a panel drawn from
          // `data-full` shows it while the row or a control in it has keyboard focus. The panel is a
          // pseudo-element so the text is in the page once: a screen reader reads the paragraph.
          <div data-full={subtitle} className={FOCUS_PANEL}>
            <p className="text-caption text-gray-400 dark:text-gray-500 truncate" title={subtitle}>
              {subtitle}
            </p>
          </div>
        )}
      </div>
      <EntityRowActions
        confirming={confirming}
        onConfirmingChange={setConfirming}
        onEdit={onEdit}
        onDelete={onDelete}
        onDuplicate={onDuplicate}
        editLabel={editLabel}
        deleteLabel={deleteLabel}
        duplicateLabel={duplicateLabel}
      />
    </div>
  );
}

// ---------------------------------------------------------------------------
// EntityFormShell
// ---------------------------------------------------------------------------

interface EntityFormShellProps {
  title: string;
  onBack: () => void;
  onSave: () => void;
  isBusy: boolean;
  saveDisabled?: boolean;
  saveLabel: string;
  children: React.ReactNode;
}

export function EntityFormShell({
  title,
  onBack,
  onSave,
  isBusy,
  saveDisabled,
  saveLabel,
  children,
}: EntityFormShellProps) {
  return (
    <div className="flex flex-col gap-4">
      <div className="flex items-center gap-2 mb-2">
        <button
          type="button"
          onClick={onBack}
          className="text-gray-400 hover:text-gray-700 dark:hover:text-white transition-colors p-1 rounded-lg hover:bg-gray-100 dark:hover:bg-navy-600"
        >
          <ArrowLeft className="w-5 h-5" />
        </button>
        <h2 className="text-xl font-heading font-bold uppercase tracking-wide text-gray-900 dark:text-white">
          {title}
        </h2>
      </div>

      <div className="flex flex-col gap-3">{children}</div>

      <button
        type="button"
        onClick={onSave}
        disabled={isBusy || saveDisabled}
        className="w-full py-3 bg-primary-700 hover:bg-primary-800 text-on-brand rounded-xl font-heading font-bold uppercase tracking-wide transition-all disabled:opacity-60 disabled:cursor-not-allowed flex items-center justify-center gap-2"
      >
        {isBusy ? (
          <Spinner decorative className="w-4 h-4 border-2 border-current" />
        ) : (
          <CheckCircle className="w-4 h-4" />
        )}
        {saveLabel}
      </button>
    </div>
  );
}
