import { useId, useState } from "react";
import type { JSX } from "react";
import { useTranslation } from "react-i18next";

import { buildPitchRows, buildPitchSlotRows } from "../squad/SquadTab.helpers";
import { Button } from "../ui";
import { FORMATIONS, buildTacticsPitchSlots } from "./TacticsTab.helpers";

interface TacticsFormationPickerProps {
  value: string;
  onChange: (formation: string) => void;
  disabled: boolean;
}

/** 某阵型的迷你点位图：复用槽位几何，缩小渲染。 */
function FormationDiagram({ formation }: { formation: string }): JSX.Element {
  const rows = buildPitchRows(formation);
  const slots = buildTacticsPitchSlots(buildPitchSlotRows(rows, [], new Map()));
  return (
    <div
      aria-hidden="true"
      className="relative h-16 w-12 overflow-hidden rounded border border-primary-500/30 bg-linear-to-b from-primary-500/40 to-primary-700/40"
    >
      {slots.map((slot) => (
        <span
          key={slot.index}
          className="absolute h-1.5 w-1.5 -translate-x-1/2 -translate-y-1/2 rounded-full bg-white/90"
          style={{ left: `${slot.x}%`, top: `${slot.y}%` }}
        />
      ))}
    </div>
  );
}

/**
 * 可视化阵型选择器：弹层里每个阵型画一个迷你点位图 + 阵型字符串，点击切换。
 */
export default function TacticsFormationPicker({
  value,
  onChange,
  disabled,
}: TacticsFormationPickerProps): JSX.Element {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const listId = useId();

  return (
    <div className="relative">
      <Button
        type="button"
        variant="outline"
        size="sm"
        disabled={disabled}
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-controls={listId}
        aria-label={t("tactics.formation")}
        onClick={() => setOpen((current) => !current)}
      >
        {value}
      </Button>
      {open ? (
        <ul
          id={listId}
          role="listbox"
          aria-label={t("tactics.formation")}
          className="absolute z-30 mt-1 max-h-80 w-48 overflow-y-auto rounded-lg border border-line bg-panel p-1 shadow-lg"
        >
          {FORMATIONS.map((formation) => (
            <li key={formation} role="option" aria-selected={formation === value}>
              <button
                type="button"
                onClick={() => {
                  onChange(formation);
                  setOpen(false);
                }}
                className={`flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-left ${
                  formation === value ? "bg-accent-500/15" : "hover:bg-panel-2"
                }`}
              >
                <FormationDiagram formation={formation} />
                <span className="font-heading font-bold">{formation}</span>
              </button>
            </li>
          ))}
        </ul>
      ) : null}
    </div>
  );
}
