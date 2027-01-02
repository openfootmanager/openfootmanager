import { ChevronDown, ChevronUp } from "lucide-react";
import { Fragment, type MouseEvent, type ReactNode, useId, useState } from "react";
import { useTranslation } from "react-i18next";
import type { SortDirection } from "../../lib/sortRows";
import { CONTRAST_ROW } from "./contrast";
import { isOnControl } from "./clickTarget";
import { INSET_FOCUS_RING } from "./focusRing";

export type { SortDirection };

/** A row's left accent: `selected` for a starter, `danger` for a player who can't play. */
type RowAccent = "selected" | "danger";

export interface DataTableColumn<Row> {
  key: string;
  /** The visible header, translated. Sentence case: table headers aren't uppercase. */
  header: string;
  /** The header's accessible name, when the visible header is a symbol (`#`). */
  headerLabel?: string;
  cell: (row: Row) => ReactNode;
  /** Right-aligned, with tabular figures. */
  numeric?: boolean;
  /** Its header asks to sort by it (the table never sorts the rows itself). */
  sortable?: boolean;
  /**
   * The cell that names the row: it holds the row's open button and its details toggle. With none
   * marked (or the marked one folding away), the first column that never folds does.
   */
  primary?: boolean;
  /**
   * Folded away in a narrow table (under 48rem), and shown in the row's details instead. Never on
   * the first column, which carries the row's accent: there it is ignored. `always` folds it at any
   * width, for a screen that works out itself which of its columns fit.
   */
  drawer?: boolean | "always";
  /**
   * The cell's text wraps onto further lines and is never cut off or truncated (a club's name); the
   * row then grows past the row height. Every other cell stays on one line.
   */
  wrap?: boolean;
}

interface DataTableProps<Row> {
  /** Names the table for a screen reader: what the list is. */
  label: string;
  columns: readonly DataTableColumn<Row>[];
  rows: readonly Row[];
  rowKey: (row: Row) => string;
  /** The row's name: its open button's, and the subject of its details toggle. */
  rowName: (row: Row) => string;
  sort?: { key: string; direction: SortDirection };
  onSortChange?: (key: string) => void;
  /** Opens the row (its profile): from the name's button, Enter on it, or a click on the row. */
  onOpen?: (row: Row) => void;
  /** A last column of controls (a menu); its header is for screen readers only. */
  rowAction?: { header: string; cell: (row: Row) => ReactNode };
  /**
   * What sits beside the row's name, outside its open button (a flag, an injury badge, a word for
   * a screen reader): a button's contents are not read out, so anything to be read goes here.
   */
  primaryAside?: (row: Row) => ReactNode;
  rowAccent?: (row: Row) => RowAccent | null;
  /**
   * Whether the row is the one chosen, for a table that is a list to choose from: its open button
   * then says so (`aria-pressed`), so a screen reader hears the choice and not only a colour.
   */
  rowPressed?: (row: Row) => boolean;
  /**
   * A right-click on the row, for its menu: the row and the pointer's place. The browser's own menu
   * stays shut. The keyboard reaches the same menu through `rowAction`.
   */
  onRowContextMenu?: (row: Row, event: MouseEvent<HTMLTableRowElement>) => void;
  loading?: boolean;
  /** Shown in place of the rows when there are none; the default says there are no results. */
  empty?: ReactNode;
  /**
   * The group a row belongs to (the starting eleven, the bench). The rows come in group order, and
   * a header row naming the group opens each one.
   */
  groupOf?: (row: Row) => { key: string; title: string };
  /**
   * The table scrolls inside itself, filling the height it is given, with its header kept in view.
   * For a screen that never scrolls the page (the Tactics workbench).
   */
  scrollsItself?: boolean;
  /** A test hook on each row. */
  rowTestId?: (row: Row) => string;
}

/** The cell's and the header's own controls are inset-ringed: the table scrolls inside a box. */
const CONTROL_FOCUS = `rounded ${INSET_FOCUS_RING}`;

/** Hidden under the narrow breakpoint (the drawer column) and above it (the drawer itself). */
const FOLDED = "@max-3xl:hidden";
const UNFOLDED_ONLY = "@3xl:hidden";

/** The classes of a cell that folds away, and of what stands for it in the row's details. */
const foldedCellClass = (drawer: boolean | "always" | undefined) =>
  drawer === "always" ? "hidden" : drawer ? FOLDED : "";
const inDetailsClass = (drawer: boolean | "always" | undefined) =>
  drawer === "always" ? "" : UNFOLDED_ONLY;

/** Every first cell has the accent's width, transparent unless accented, so names line up. */
const ACCENT_EDGE = "border-l-3";
// Move the missing edge into padding so that every column still lines up.
const IDLE_PADDING = "forced-colors:first:pl-[calc(var(--spacing)*3.5+3px)]";
const ACCENT: Record<RowAccent | "none", string> = {
  none: `border-l-transparent forced-colors:border-l-0 ${IDLE_PADDING}`,
  // A row the user has chosen (a starter in the XI): the selected role, never "positive", which
  // is a good outcome. Text-strength, 5.5:1 on a panel, so the 3px edge reads.
  selected: "border-l-selected",
  danger: "border-l-danger-solid",
};

const cellClass = "h-row whitespace-nowrap border-b border-line px-2 align-middle first:pl-3.5";
// A wrapping cell keeps the row height as its least, and breaks a long unbroken word rather than
// push the table wider.
const wrappingCellClass = `${cellClass.replace("whitespace-nowrap", "whitespace-normal")} py-1 [overflow-wrap:anywhere]`;

/**
 * The button inside a sortable column header: reachable by Tab, pressed by Enter or Space, with
 * the sort arrow shown on the sorted column. The `<th>` around it carries `aria-sort`. Every
 * table that sorts by its headers uses this one, so they all behave and look alike.
 *
 * It fills its cell and carries the cell's padding (`className`), so a click anywhere in the
 * header sorts; the `<th>` then has no padding of its own, or it would be doubled.
 */
export function SortHeaderButton({
  header,
  headerLabel,
  numeric = false,
  direction,
  onSort,
  className = "",
}: {
  header: ReactNode;
  /** The header's spoken name, when its visible content is not enough (an icon, say). */
  headerLabel?: string;
  numeric?: boolean;
  direction: SortDirection | null;
  onSort: () => void;
  /** The cell's padding (and height), since the button is the whole cell. */
  className?: string;
}) {
  const Arrow = direction === "asc" ? ChevronUp : ChevronDown;
  return (
    <button
      type="button"
      onClick={onSort}
      aria-label={headerLabel}
      className={`inline-flex w-full items-center gap-1 ${numeric ? "flex-row-reverse" : ""} ${CONTROL_FOCUS} ${className}`}
    >
      {header}
      {direction ? <Arrow aria-hidden="true" className="h-3 w-3" /> : null}
    </button>
  );
}

function SortableHeader({
  column,
  direction,
  onSortChange,
  first,
}: {
  column: DataTableColumn<unknown>;
  direction: SortDirection | null;
  onSortChange: (key: string) => void;
  /** The first column's cells are padded wider, so the names line up. */
  first: boolean;
}) {
  return (
    <SortHeaderButton
      header={column.header}
      headerLabel={column.headerLabel}
      numeric={column.numeric}
      direction={direction}
      onSort={() => onSortChange(column.key)}
      className={`h-8 px-2 ${first ? `pl-3.5 ${IDLE_PADDING}` : ""}`}
    />
  );
}

/**
 * The table view of every list (table C): column definitions, one sortable header, rows the
 * height of a row token, and a row that opens its profile. In a narrow table the `drawer` columns
 * fold into the row's details, opened from the name cell. It draws no panel of its own. Its
 * scrolling box is positioned, so text in a cell that only a screen reader reads (`sr-only`, which
 * places it absolutely) stays inside the table instead of stretching the page.
 */
export function DataTable<Row>({
  label,
  columns: requestedColumns,
  rows,
  rowKey,
  rowName,
  sort,
  onSortChange,
  onOpen,
  rowAction,
  rowAccent,
  rowPressed,
  onRowContextMenu,
  primaryAside,
  loading = false,
  empty,
  groupOf,
  scrollsItself = false,
  rowTestId,
}: DataTableProps<Row>) {
  const { t } = useTranslation();
  const idBase = useId();
  const [openDetails, setOpenDetails] = useState<ReadonlySet<string>>(new Set());
  // The first column never folds: its edge carries the accent, and with every column folding it
  // is the one left to hold the row's name, so a narrow row is never out of reach.
  const columns = requestedColumns.map((column, index) =>
    index === 0 && column.drawer ? { ...column, drawer: false } : column,
  );
  const folded = columns.filter((column) => column.drawer);
  // The column holding the row's open button and details toggle: the primary one, or the first
  // that never folds, so a keyboard can always open a row and reach what folded away.
  const nameColumnKey = (
    columns.find((column) => column.primary && !column.drawer) ??
    columns.find((column) => !column.drawer)
  )?.key;
  const span = columns.length + (rowAction ? 1 : 0);
  // The rows in the order given, split where the group changes: each section is a `tbody` of its own
  // (a row group a screen reader can announce), opened by a header row naming it. With no `groupOf`
  // the rows are one section with no header.
  const sections: { key: string; title?: string; rows: Row[] }[] = [];
  for (const row of rows) {
    const group = groupOf?.(row);
    const last = sections[sections.length - 1];
    if (last && last.key === (group?.key ?? "rows")) last.rows.push(row);
    else sections.push({ key: group?.key ?? "rows", title: group?.title, rows: [row] });
  }

  function toggleDetails(key: string) {
    setOpenDetails((current) => {
      const next = new Set(current);
      if (next.has(key)) next.delete(key);
      else next.add(key);
      return next;
    });
  }

  return (
    <div
      className={`@container relative w-full ${scrollsItself ? "h-full overflow-auto" : "overflow-x-auto"}`}
    >
      <table
        aria-label={label}
        aria-busy={loading || undefined}
        className="w-full border-separate border-spacing-0 text-body text-fg"
      >
        <thead>
          <tr>
            {columns.map((column, columnIndex) => {
              const direction = sort?.key === column.key ? sort.direction : null;
              const sortableHere = Boolean(column.sortable && onSortChange);
              return (
                <th
                  key={column.key}
                  scope="col"
                  aria-label={column.headerLabel}
                  title={column.headerLabel}
                  aria-sort={
                    direction ? (direction === "asc" ? "ascending" : "descending") : undefined
                  }
                  className={`h-8 whitespace-nowrap border-b border-line-strong bg-panel text-caption first:border-l-3 first:border-l-transparent forced-colors:first:border-l-0 ${
                    scrollsItself ? "sticky top-0 z-10" : ""
                  } ${sortableHere ? "" : `px-2 first:pl-3.5 ${IDLE_PADDING}`} ${
                    column.numeric ? "text-right" : "text-left"
                  } ${direction ? "font-semibold text-fg" : "font-medium text-fg-subtle"} ${foldedCellClass(
                    column.drawer,
                  )}`}
                >
                  {column.sortable && onSortChange ? (
                    <SortableHeader
                      column={column as DataTableColumn<unknown>}
                      direction={direction}
                      onSortChange={onSortChange}
                      first={columnIndex === 0}
                    />
                  ) : (
                    column.header
                  )}
                </th>
              );
            })}
            {rowAction ? (
              <th
                scope="col"
                className={`h-8 border-b border-line-strong bg-panel px-2 ${scrollsItself ? "sticky top-0 z-10" : ""}`}
              >
                <span className="sr-only">{rowAction.header}</span>
              </th>
            ) : null}
          </tr>
        </thead>
        {rows.length === 0 ? (
          <tbody>
            <tr>
              <td colSpan={span} className="px-3.5 py-6 text-center text-body text-fg-muted">
                {loading ? t("common.loading") : (empty ?? t("common.noResults"))}
              </td>
            </tr>
          </tbody>
        ) : null}
        {sections.map((section, index) => (
          <tbody key={`${index}:${section.key}`}>
            {section.title !== undefined ? (
              <tr>
                <th
                  colSpan={span}
                  scope="rowgroup"
                  className="h-8 border-b border-line bg-sunken px-3.5 text-left font-heading text-caption font-bold uppercase tracking-label text-fg-muted"
                >
                  {section.title}
                </th>
              </tr>
            ) : null}
            {section.rows.map((row) => {
              const key = rowKey(row);
              return (
                <DataTableRow
                  key={key}
                  row={row}
                  name={rowName(row)}
                  accent={rowAccent?.(row) ?? null}
                  columns={columns}
                  folded={folded}
                  nameColumnKey={nameColumnKey}
                  span={span}
                  detailsId={`${idBase}-${key}-details`}
                  detailsOpen={openDetails.has(key)}
                  onToggleDetails={() => toggleDetails(key)}
                  onOpen={onOpen}
                  rowPressed={rowPressed}
                  onRowContextMenu={onRowContextMenu}
                  primaryAside={primaryAside}
                  rowAction={rowAction}
                  rowTestId={rowTestId}
                />
              );
            })}
          </tbody>
        ))}
      </table>
    </div>
  );
}

interface DataTableRowProps<Row> {
  row: Row;
  name: string;
  accent: RowAccent | null;
  columns: readonly DataTableColumn<Row>[];
  /** The columns that fold into the row's details in a narrow table. */
  folded: readonly DataTableColumn<Row>[];
  nameColumnKey: string | undefined;
  span: number;
  detailsId: string;
  detailsOpen: boolean;
  onToggleDetails: () => void;
  onOpen: DataTableProps<Row>["onOpen"];
  rowPressed: DataTableProps<Row>["rowPressed"];
  onRowContextMenu: DataTableProps<Row>["onRowContextMenu"];
  primaryAside: DataTableProps<Row>["primaryAside"];
  rowAction: DataTableProps<Row>["rowAction"];
  rowTestId: DataTableProps<Row>["rowTestId"];
}

/** One row of the table, and the details row under it that holds what folded away. */
function DataTableRow<Row>({
  row,
  name,
  accent,
  columns,
  folded,
  nameColumnKey,
  span,
  detailsId,
  detailsOpen,
  onToggleDetails,
  onOpen,
  rowPressed,
  onRowContextMenu,
  primaryAside,
  rowAction,
  rowTestId,
}: DataTableRowProps<Row>) {
  const { t } = useTranslation();
  // The details, and the button that opens them, are there at every width once a column always folds.
  const detailsClass = inDetailsClass(folded.some(({ drawer }) => drawer === "always") && "always");
  return (
    <Fragment>
      {/* A pointer convenience only: the keyboard opens the row from the name's button. */}
      <tr
        data-testid={rowTestId?.(row)}
        data-accent={accent ?? undefined}
        onClick={
          onOpen
            ? (event) => {
                if (!isOnControl(event)) onOpen(row);
              }
            : undefined
        }
        onContextMenu={
          onRowContextMenu
            ? (event) => {
                event.preventDefault();
                onRowContextMenu(row, event);
              }
            : undefined
        }
        className={`hover:bg-hover ${onOpen ? "cursor-pointer" : ""} ${accent === "selected" ? CONTRAST_ROW : ""}`}
      >
        {columns.map((column, index) => (
          <td
            key={column.key}
            className={`${column.wrap ? wrappingCellClass : cellClass} ${column.numeric ? "text-right tabular-nums" : ""} ${foldedCellClass(
              column.drawer,
            )} ${index === 0 ? `${ACCENT_EDGE} ${ACCENT[accent ?? "none"]}` : ""}`}
          >
            {column.key === nameColumnKey ? (
              <span className="inline-flex min-w-0 items-center gap-1">
                {onOpen ? (
                  <button
                    type="button"
                    aria-label={name}
                    aria-pressed={rowPressed ? rowPressed(row) : undefined}
                    onClick={() => onOpen(row)}
                    className={`min-w-0 text-left ${CONTROL_FOCUS}`}
                  >
                    {column.cell(row)}
                  </button>
                ) : (
                  column.cell(row)
                )}
                {primaryAside?.(row)}
                {folded.length > 0 ? (
                  <button
                    type="button"
                    aria-expanded={detailsOpen}
                    aria-controls={detailsId}
                    aria-label={t("common.detailsFor", { name })}
                    onClick={() => onToggleDetails()}
                    className={`${detailsClass} grid h-7 w-7 shrink-0 place-items-center text-fg-muted hover:bg-sunken hover:text-fg ${CONTROL_FOCUS}`}
                  >
                    <ChevronDown
                      aria-hidden="true"
                      className={`h-4 w-4 transition-transform motion-reduce:transition-none ${
                        detailsOpen ? "rotate-180" : ""
                      }`}
                    />
                  </button>
                ) : null}
              </span>
            ) : (
              column.cell(row)
            )}
          </td>
        ))}
        {rowAction ? (
          // The action cell is its control's, padding and all: whatever it renders (a
          // menu item, a portal), a click in it never opens the row.
          <td
            onClick={(event) => event.stopPropagation()}
            className={`${cellClass} w-0 text-right`}
          >
            {rowAction.cell(row)}
          </td>
        ) : null}
      </tr>
      {/* Rendered while closed too, hidden, so the toggle's aria-controls always resolves. */}
      {folded.length > 0 ? (
        <tr id={detailsId} hidden={!detailsOpen} className={detailsClass}>
          <td colSpan={span} className="border-b border-line bg-sunken px-3.5 py-2.5">
            <dl className="flex flex-wrap gap-x-7 gap-y-2 text-caption">
              {folded.map((column) => (
                <div
                  key={column.key}
                  className={`flex flex-col gap-1 ${inDetailsClass(column.drawer)}`}
                >
                  <dt className="text-fg-subtle">{column.headerLabel ?? column.header}</dt>
                  <dd>{column.cell(row)}</dd>
                </div>
              ))}
            </dl>
          </td>
        </tr>
      ) : null}
    </Fragment>
  );
}
