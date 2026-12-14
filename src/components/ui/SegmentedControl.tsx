import { type KeyboardEvent, type ReactNode, useRef } from "react";

import { rovingTarget } from "./roving";
import { SEGMENTED } from "./segmented";

export interface SegmentedOption<V extends string> {
  value: V;
  label: string;
  icon?: ReactNode;
}

interface SegmentedControlProps<V extends string> {
  /** The id of the visible label that names the group. */
  labelledBy: string;
  options: readonly SegmentedOption<V>[];
  value: V;
  onChange: (value: V) => void;
  /**
   * `strong` fills the chosen option, for a setting the player watches; `outlined` rings it, for one
   * chosen but not running (a paused match's speed); `quiet` raises it.
   */
  emphasis?: "quiet" | "strong" | "outlined";
  /** `stacked` puts each icon over its label in a 52px target; `inline` is one compact line. */
  layout?: "inline" | "stacked";
  /** Stretch across the container, the options sharing its width. */
  fill?: boolean;
  /** Whether the arrows wrap from one end to the other; off where an end is a one-way step. */
  wrap?: boolean;
  /** Every option is out of reach, as while the setting cannot change; the chosen one stays shown. */
  disabled?: boolean;
}

/**
 * A choice of one value from a few, as a WAI-ARIA radio group: one tab stop on the chosen option,
 * and the arrow keys (all four), Home and End move the choice and the focus together. It draws
 * Tabs' segmented look; a segmented switch that changes what a panel shows is Tabs instead.
 */
export function SegmentedControl<V extends string>({
  labelledBy,
  options,
  value,
  onChange,
  emphasis = "quiet",
  wrap = true,
  layout = "inline",
  fill = false,
  disabled = false,
}: SegmentedControlProps<V>) {
  const radios = useRef(new Map<V, HTMLButtonElement>());
  // A value no option has must not leave the group with no tab stop at all.
  const tabStop = options.some((option) => option.value === value) ? value : options[0]?.value;

  function handleKeyDown(event: KeyboardEvent<HTMLButtonElement>, index: number) {
    const target = rovingTarget(event.key, index, options.length, { upDown: true, wrap });
    if (target === null) return;
    event.preventDefault();
    // At an end of a group that doesn't wrap, the key goes nowhere: no change to report.
    if (target === index) return;
    const option = options[target];
    onChange(option.value);
    radios.current.get(option.value)?.focus();
  }

  return (
    <div
      role="radiogroup"
      aria-labelledby={labelledBy}
      className={`${SEGMENTED.track} ${fill ? SEGMENTED.wrap : SEGMENTED.scroll}`}
    >
      {options.map((option, index) => {
        const checked = option.value === value;
        return (
          <button
            key={option.value}
            ref={(node) => {
              if (node) radios.current.set(option.value, node);
              else radios.current.delete(option.value);
            }}
            type="button"
            role="radio"
            aria-checked={checked}
            disabled={disabled}
            tabIndex={!disabled && option.value === tabStop ? 0 : -1}
            onClick={() => onChange(option.value)}
            onKeyDown={(event) => handleKeyDown(event, index)}
            className={`${SEGMENTED.item} ${SEGMENTED[layout]} ${fill ? "flex-auto justify-center" : "shrink-0"} ${disabled ? "cursor-not-allowed opacity-60" : ""} ${
              checked ? SEGMENTED.selected[emphasis] : SEGMENTED.idle
            }`}
          >
            {option.icon ? (
              <span aria-hidden="true" className="[&>svg]:h-5 [&>svg]:w-5">
                {option.icon}
              </span>
            ) : null}
            {option.label}
          </button>
        );
      })}
    </div>
  );
}
