import type { JSX, ReactNode } from "react";
import { useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { useWidthAtLeast } from "../../hooks/useWidthAtLeast";
import { Button } from "../ui";

/** The width at which the pitch sits beside the table: room for the table's compact columns and the pitch (20rem). */
const PITCH_BESIDE_REM = 60;

interface TacticsLineupFrameProps {
  /** The player table: it scrolls inside itself. */
  table: ReactNode;
  /** The pitch. */
  pitch: ReactNode;
}

/**
 * The lineup region of the Tactics workbench: the player table, and the pitch. It fills the height it
 * is given and never scrolls as a whole; the table and the pitch scroll inside themselves. Where
 * there is room for both (60rem or wider) the pitch sits beside the table; where there is not, the
 * pitch is the view that opens first, with a Table view toggle to reach the table.
 */
export default function TacticsLineupFrame({ table, pitch }: TacticsLineupFrameProps): JSX.Element {
  const { t } = useTranslation();
  const frameRef = useRef<HTMLDivElement>(null);
  const beside = useWidthAtLeast(frameRef, PITCH_BESIDE_REM);
  const [narrowView, setNarrowView] = useState<"pitch" | "table">("pitch");

  return (
    <div ref={frameRef} className="flex h-full min-h-0 flex-col gap-2">
      {beside ? null : (
        <div className="flex shrink-0 justify-end gap-1">
          <Button
            type="button"
            variant={narrowView === "pitch" ? "primary" : "outline"}
            size="sm"
            aria-pressed={narrowView === "pitch"}
            onClick={() => setNarrowView("pitch")}
          >
            {t("tactics.pitch")}
          </Button>
          <Button
            type="button"
            variant={narrowView === "table" ? "primary" : "outline"}
            size="sm"
            aria-pressed={narrowView === "table"}
            onClick={() => setNarrowView("table")}
          >
            {t("tactics.tableView")}
          </Button>
        </div>
      )}
      <div className="flex min-h-0 flex-1 gap-4">
        {beside || narrowView === "table" ? (
          <div className="min-h-0 min-w-0 flex-1 overflow-hidden rounded-lg border border-line bg-panel">
            {table}
          </div>
        ) : null}
        {beside ? (
          <div className="min-h-0 w-80 shrink-0 overflow-y-auto">{pitch}</div>
        ) : narrowView === "pitch" ? (
          <div className="min-h-0 min-w-0 flex-1 overflow-y-auto">{pitch}</div>
        ) : null}
      </div>
    </div>
  );
}
