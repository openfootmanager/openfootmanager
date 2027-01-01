import { useId } from "react";

interface RangeInputProps {
  label: string;
  value: number | null;
  onChange: (value: number | null) => void;
  /** A bound typed beyond it is held there. */
  max: number;
  /** What the number counts (a currency's symbol), shown with the box's name. */
  unit?: string;
  /** Takes the width it is given, its name inside the box: for a panel too narrow for both. */
  fill?: boolean;
}

/** A typed bound as a whole number in range, or null when it is empty or not a number. */
function toRangeBound(raw: string, max: number): number | null {
  if (raw === "") return null;
  const typed = Number(raw);
  if (!Number.isFinite(typed)) return null;
  return Math.min(max, Math.max(0, Math.trunc(typed)));
}

/** One end of a range a list of players is filtered by. */
export function RangeInput({ label, value, onChange, max, unit, fill }: RangeInputProps) {
  const inputId = useId();
  const name = unit ? `${label} (${unit})` : label;
  // An amount of money has far more digits than an age or a rating.
  const typedWidth = unit ? "w-28" : "w-12";

  return (
    <span
      className={`inline-flex items-center gap-1 rounded-lg border border-line bg-sunken px-2 text-caption has-focus-visible:ring-2 has-focus-visible:ring-focus has-focus-visible:ring-offset-2 has-focus-visible:ring-offset-page ${fill ? "w-full" : "max-w-full"}`}
    >
      {!fill && (
        <label htmlFor={inputId} className="text-fg-muted">
          {name}
        </label>
      )}
      {fill && unit && (
        <span aria-hidden="true" className="text-fg-muted">
          {unit}
        </span>
      )}
      <input
        id={inputId}
        type="number"
        inputMode="numeric"
        min={0}
        max={max}
        step={1}
        aria-label={fill ? name : undefined}
        placeholder={fill ? label : undefined}
        value={value ?? ""}
        onChange={(event) => onChange(toRangeBound(event.target.value, max))}
        className={`${fill ? "w-full" : typedWidth} min-w-0 bg-transparent py-1.5 text-fg focus:outline-hidden placeholder:text-fg-subtle`}
      />
    </span>
  );
}
