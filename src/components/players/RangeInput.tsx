interface RangeInputProps {
  label: string;
  value: number | null;
  onChange: (value: number | null) => void;
  /** A bound typed beyond it is held there; without one, any whole number from zero up is taken. */
  max?: number;
  /** What the number counts (a currency's symbol), shown in the box and said with its name. */
  unit?: string;
  /** Takes the width it is given, rather than the usual one of a row of boxes. */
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
  return (
    <span
      className={`inline-flex items-center gap-1 rounded-lg border border-line bg-sunken px-2 text-caption has-focus-visible:ring-2 has-focus-visible:ring-focus has-focus-visible:ring-offset-2 has-focus-visible:ring-offset-page ${fill ? "w-full" : "w-24"}`}
    >
      {unit && (
        <span aria-hidden="true" className="text-fg-muted">
          {unit}
        </span>
      )}
      <input
        type="number"
        inputMode="numeric"
        min={0}
        max={max}
        step={1}
        aria-label={unit ? `${label} (${unit})` : label}
        placeholder={label}
        value={value ?? ""}
        onChange={(event) => onChange(toRangeBound(event.target.value, max ?? Infinity))}
        className="w-full min-w-0 bg-transparent py-1.5 text-fg focus:outline-hidden placeholder:text-fg-subtle"
      />
    </span>
  );
}
