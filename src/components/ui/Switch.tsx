interface NamedBy {
  /** Id of the visible label that names the setting (a settings row's label). */
  labelledBy: string;
  label?: never;
}

interface Labelled {
  /** A translated name, for a switch with no visible label beside it. */
  label: string;
  labelledBy?: never;
}

type SwitchProps = (NamedBy | Labelled) & {
  /** Id of the text that says why the switch is as it is (a lock's reason), read after its name. */
  describedBy?: string;
  checked: boolean;
  onChange: (checked: boolean) => void;
  disabled?: boolean;
};

/**
 * An on/off setting that takes effect at once, as a WAI-ARIA switch: a button that says whether it
 * is on, and asks for the other state when pressed (a click, Space or Enter). A choice that is
 * submitted later is a Checkbox instead.
 *
 * The thumb is white on the selected fill when on, and the panel's colour on a muted track when
 * off: at least 4.9:1 against its track in both themes, so the state reads by more than position.
 */
export function Switch({
  labelledBy,
  label,
  describedBy,
  checked,
  onChange,
  disabled = false,
}: SwitchProps) {
  const border = disabled ? "forced-colors:border-[GrayText]" : "forced-colors:border-[ButtonText]";
  const trackOn = disabled ? "forced-colors:bg-[GrayText]" : "forced-colors:bg-[Highlight]";
  const thumbOn = disabled ? "forced-colors:bg-[ButtonFace]" : "forced-colors:bg-[HighlightText]";
  const thumbOff = disabled ? "forced-colors:bg-[GrayText]" : "forced-colors:bg-[ButtonText]";

  // Keeping the system fills also preserves outline-hidden's transparent ink and the theme ring.
  const contrastFocus =
    "forced-colors:focus-visible:outline-[ButtonText] forced-colors:focus-visible:outline-offset-2 forced-colors:focus-visible:ring-0 forced-colors:focus-visible:ring-offset-0";

  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-labelledby={labelledBy}
      aria-label={label}
      aria-describedby={describedBy}
      disabled={disabled}
      onClick={() => onChange(!checked)}
      className={`relative inline-flex h-6 w-11 shrink-0 items-center rounded-full transition-colors duration-200 motion-reduce:transition-none focus:outline-hidden focus-visible:ring-2 focus-visible:ring-focus focus-visible:ring-offset-2 focus-visible:ring-offset-page disabled:cursor-not-allowed disabled:opacity-50 forced-colors:forced-color-adjust-none forced-colors:disabled:opacity-100 forced-colors:transition-none forced-colors:border ${border} ${contrastFocus} ${
        checked ? `bg-selected-fill ${trackOn}` : "bg-fg-subtle forced-colors:bg-[ButtonFace]"
      }`}
    >
      {/* Cancel the track border's inset so the same translations centre the thumb at both ends. */}
      <span
        aria-hidden="true"
        className={`h-5 w-5 rounded-full shadow-sm transition-transform duration-200 motion-reduce:transition-none forced-colors:shadow-none forced-colors:-ml-px ${
          checked
            ? `translate-x-5.5 bg-on-brand ${thumbOn}`
            : `translate-x-0.5 bg-panel ${thumbOff}`
        }`}
      />
    </button>
  );
}
