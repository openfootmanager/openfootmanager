import {
  Children,
  isValidElement,
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type ChangeEvent,
  type FocusEventHandler,
  type KeyboardEvent,
  type ReactElement,
  type ReactNode,
} from "react";
import { createPortal } from "react-dom";
import { Check, ChevronDown } from "lucide-react";
import { listboxOptionContrast } from "./contrast";

interface SelectProps {
  selectSize?: "2xs" | "xs" | "sm" | "md";
  variant?: "default" | "subtle" | "muted" | "highlighted" | "placeholder" | "ghost";
  icon?: ReactNode;
  fullWidth?: boolean;
  wrapperClassName?: string;
  className?: string;
  children: ReactNode;
  style?: CSSProperties;
  value?: string | number | readonly string[];
  defaultValue?: string | number | readonly string[];
  onChange?: (event: ChangeEvent<HTMLSelectElement>) => void;
  disabled?: boolean;
  name?: string;
  id?: string;
  required?: boolean;
  title?: string;
  tabIndex?: number;
  onBlur?: FocusEventHandler<HTMLButtonElement>;
  onFocus?: FocusEventHandler<HTMLButtonElement>;
  "aria-label"?: string;
  "aria-labelledby"?: string;
  "aria-describedby"?: string;
  "aria-invalid"?: boolean;
}

interface SelectOption {
  value: string;
  label: ReactNode;
  disabled?: boolean;
  /**
   * Label of the `<optgroup>` this option came from, if any.
   *
   * Options stay in one flat list so selection and keyboard movement are
   * unaffected by grouping; the label only changes how they are rendered.
   */
  group?: string;
}

interface NativeOptgroupProps {
  label?: string;
  children?: ReactNode;
}

interface NativeOptionProps {
  value?: string | number | readonly string[];
  disabled?: boolean;
  children?: ReactNode;
}

/** What the user highlighted: where, and which value sat there. */
interface Highlight {
  index: number;
  value: string;
}

/**
 * The highlight's index, or -1 when it no longer points at what the user
 * highlighted: the option was removed, disabled, or the list was reordered so
 * another option now sits at that index. Deliberately not a fallback to some
 * other option: Enter would then commit something the user never highlighted.
 */
function resolveActiveIndex(options: SelectOption[], wanted: Highlight | null): number {
  if (!wanted) {
    return -1;
  }
  const option = options[wanted.index];
  return option && !option.disabled && option.value === wanted.value ? wanted.index : -1;
}

export function Select({
  selectSize = "md",
  variant = "default",
  icon,
  fullWidth = false,
  wrapperClassName = "",
  className = "",
  children,
  style,
  value,
  defaultValue,
  onChange,
  disabled,
  name,
  id,
  required,
  title,
  tabIndex,
  onBlur,
  onFocus,
  "aria-label": ariaLabel,
  "aria-labelledby": ariaLabelledBy,
  "aria-describedby": ariaDescribedBy,
  "aria-invalid": ariaInvalid,
}: SelectProps) {
  const listboxId = useId();
  const wrapperRef = useRef<HTMLDivElement>(null);
  const menuRef = useRef<HTMLDivElement>(null);
  const controlledValue = value !== undefined ? String(value) : undefined;

  const options = useMemo<SelectOption[]>(() => {
    const read = (child: ReactNode, group?: string): SelectOption[] => {
      if (!isValidElement(child)) {
        return [];
      }

      if (child.type === "optgroup") {
        const optgroup = child as ReactElement<NativeOptgroupProps>;
        const label = optgroup.props.label;
        return Children.toArray(optgroup.props.children).flatMap((nested) => read(nested, label));
      }

      if (child.type !== "option") {
        return [];
      }

      const option = child as ReactElement<NativeOptionProps>;

      return [
        {
          value: String(option.props.value ?? ""),
          label: option.props.children,
          disabled: option.props.disabled,
          group,
        },
      ];
    };

    return Children.toArray(children).flatMap((child) => read(child));
  }, [children]);

  /**
   * The same options, split into runs that share an `optgroup` label.
   *
   * Derived rather than parsed separately so the flat `options` list stays the
   * single source of truth for selection and keyboard movement — grouping is
   * presentation, and must not be able to disagree about what is selectable.
   */
  const groupedOptions = useMemo(() => {
    const sections: { label: string | undefined; options: SelectOption[] }[] = [];
    for (const option of options) {
      const last = sections[sections.length - 1];
      if (last && last.label === option.group) {
        last.options.push(option);
      } else {
        sections.push({ label: option.group, options: [option] });
      }
    }
    return sections;
  }, [options]);

  const [uncontrolledValue, setUncontrolledValue] = useState(() => {
    if (controlledValue !== undefined) {
      return controlledValue;
    }

    if (defaultValue !== undefined) {
      return String(defaultValue);
    }

    return options[0]?.value ?? "";
  });
  const [isOpen, setIsOpen] = useState(false);
  // The highlighted option while the list is open. Separate from the committed
  // value: arrow keys move this, only Enter/Space/click commit.
  const [highlight, setHighlight] = useState<Highlight | null>(null);

  const currentValue = controlledValue ?? uncontrolledValue;
  const selectedOption =
    options.find((option) => option.value === currentValue) ?? options[0] ?? null;
  const selectedValue = selectedOption?.value ?? "";
  const enabledOptions = options.filter((option) => !option.disabled);
  // Revalidated on every render rather than trusted: `children` can change
  // while the list is open, and a removed or newly disabled highlight must not
  // stay active. Index, not value, so options sharing a value stay distinct.
  const activeIndex = isOpen ? resolveActiveIndex(options, highlight) : -1;

  useEffect(() => {
    if (controlledValue !== undefined || options.length === 0) {
      return;
    }

    if (!options.some((option) => option.value === uncontrolledValue)) {
      setUncontrolledValue(options[0].value);
    }
  }, [controlledValue, options, uncontrolledValue]);

  useEffect(() => {
    const handlePointerDown = (event: MouseEvent) => {
      const target = event.target as Node;
      // The menu is portaled to <body>, so a press inside it is "outside" the
      // wrapper — it must not dismiss the menu before the option click lands.
      if (!wrapperRef.current?.contains(target) && !menuRef.current?.contains(target)) {
        setIsOpen(false);
      }
    };

    document.addEventListener("mousedown", handlePointerDown);

    return () => document.removeEventListener("mousedown", handlePointerDown);
  }, []);

  // Place the portaled menu against the trigger: below by default, flipped
  // above when the viewport bottom would clip it (e.g. the GK slot at the foot
  // of the tactics pitch, issue #282). Re-derived on scroll/resize so the menu
  // tracks a trigger inside scrollable panels.
  useLayoutEffect(() => {
    if (!isOpen) {
      return;
    }

    const place = () => {
      const trigger = wrapperRef.current;
      const menu = menuRef.current;
      if (!trigger || !menu) {
        return;
      }

      const rect = trigger.getBoundingClientRect();
      const margin = 8;
      const gap = 4;
      // The menu may grow past the trigger (long option labels) but never
      // narrower than it, so short-option dropdowns keep their current look.
      menu.style.minWidth = `${rect.width}px`;
      menu.style.maxWidth = `min(18rem, calc(100vw - ${margin * 2}px))`;

      // Measure at the list's default cap, then take the roomier side when
      // neither fully fits, shrinking the scrollable list so the chosen side
      // never clips.
      const list = menu.querySelector<HTMLElement>('[role="listbox"]');
      if (list) {
        list.style.maxHeight = "";
      }
      const availableBelow = window.innerHeight - margin - rect.bottom - gap;
      const availableAbove = rect.top - gap - margin;
      const naturalHeight = menu.offsetHeight;
      const openUp = naturalHeight > availableBelow && availableAbove > availableBelow;
      const available = openUp ? availableAbove : availableBelow;
      if (list && naturalHeight > available) {
        const chrome = naturalHeight - list.offsetHeight;
        list.style.maxHeight = `${Math.max(80, available - chrome)}px`;
      }

      const menuHeight = menu.offsetHeight;
      const menuWidth = menu.offsetWidth;
      menu.style.top = openUp ? `${rect.top - gap - menuHeight}px` : `${rect.bottom + gap}px`;
      menu.style.left = `${Math.max(
        margin,
        Math.min(rect.left, window.innerWidth - menuWidth - margin),
      )}px`;
    };

    let frame = 0;
    const schedulePlace = () => {
      if (frame) {
        return;
      }
      frame = requestAnimationFrame(() => {
        frame = 0;
        place();
      });
    };
    const handleScroll = (event: Event) => {
      // Scrolling the options list itself doesn't move the trigger.
      if (menuRef.current?.contains(event.target as Node)) {
        return;
      }
      schedulePlace();
    };

    place();
    window.addEventListener("resize", schedulePlace);
    window.addEventListener("scroll", handleScroll, true);

    return () => {
      if (frame) {
        cancelAnimationFrame(frame);
      }
      window.removeEventListener("resize", schedulePlace);
      window.removeEventListener("scroll", handleScroll, true);
    };
  }, [isOpen, options]);

  // A list left open when the control becomes disabled (a confirmation started under it) is
  // closed, and a commit that still arrives is refused: the value is not the player's to change.
  useEffect(() => {
    if (disabled) setIsOpen(false);
  }, [disabled]);

  const handleSelect = (nextValue: string) => {
    if (disabled) {
      setIsOpen(false);
      return;
    }
    if (controlledValue === undefined) {
      setUncontrolledValue(nextValue);
    }

    onChange?.({
      target: { value: nextValue },
      currentTarget: { value: nextValue },
    } as ChangeEvent<HTMLSelectElement>);

    setIsOpen(false);
  };

  const setActiveIndex = (index: number) =>
    setHighlight(index >= 0 ? { index, value: options[index].value } : null);

  const optionId = (index: number) => `${listboxId}-option-${index}`;

  // Opening highlights the committed option (or the first enabled one when the
  // committed option is disabled), as a native select does.
  const openList = () => {
    if (disabled || options.length === 0) {
      return;
    }

    const committedIndex = options.findIndex(
      (option) => option.value === selectedValue && !option.disabled,
    );
    setActiveIndex(committedIndex >= 0 ? committedIndex : options.findIndex((o) => !o.disabled));
    setIsOpen(true);
  };

  const toggleOpen = () => {
    if (isOpen) {
      setIsOpen(false);
      return;
    }

    openList();
  };

  /**
   * Moves the highlight only — committing is Enter, Space or a click. A screen
   * reader follows it through `aria-activedescendant`, so browsing the list
   * must not write the value (#568): each commit fires `onChange`, and callers
   * like the formation picker persist on every change.
   */
  const moveActive = (target: "next" | "previous" | "first" | "last") => {
    if (enabledOptions.length === 0) {
      return;
    }

    const enabledIndexes = options.flatMap((option, index) => (option.disabled ? [] : [index]));
    const lastPosition = enabledIndexes.length - 1;
    const position = enabledIndexes.indexOf(activeIndex);
    const nextPosition = {
      first: 0,
      last: lastPosition,
      next: Math.min(position + 1, lastPosition),
      previous: Math.max(position - 1, 0),
    }[target];
    setActiveIndex(enabledIndexes[nextPosition]);
  };

  const handleTriggerKeyDown = (event: KeyboardEvent<HTMLButtonElement>) => {
    if (!isOpen) {
      if (["ArrowDown", "ArrowUp", "Enter", " "].includes(event.key)) {
        event.preventDefault();
        openList();
      }
      return;
    }

    switch (event.key) {
      case "ArrowDown":
        event.preventDefault();
        moveActive("next");
        break;
      case "ArrowUp":
        event.preventDefault();
        moveActive("previous");
        break;
      case "Home":
        event.preventDefault();
        moveActive("first");
        break;
      case "End":
        event.preventDefault();
        moveActive("last");
        break;
      case "Enter":
      case " ":
        event.preventDefault();
        if (activeIndex >= 0) {
          handleSelect(options[activeIndex].value);
        } else {
          setIsOpen(false);
        }
        break;
      case "Escape":
        event.preventDefault();
        setIsOpen(false);
        break;
      case "Tab":
        setIsOpen(false);
        break;
    }
  };

  useEffect(() => {
    if (activeIndex >= 0) {
      document.getElementById(optionId(activeIndex))?.scrollIntoView?.({ block: "nearest" });
    }
  }, [activeIndex]);

  const base =
    "rounded-lg border transition-all focus:outline-hidden focus-visible:ring-2 focus-visible:ring-focus focus-visible:ring-offset-2 focus-visible:ring-offset-page disabled:opacity-50 disabled:cursor-not-allowed";

  const variants = {
    default: "bg-panel border-line text-fg",
    subtle: "bg-sunken border-line text-fg-muted",
    muted: "bg-sunken border-line text-fg",
    highlighted: "bg-selected-tint border-selected text-selected font-bold",
    placeholder: "bg-sunken border-line text-fg-subtle",
    // On chrome or the turf only: on-brand text is white, so on a light panel it can't be read.
    ghost: "bg-on-brand/10 border-on-brand/10 text-on-brand hover:bg-on-brand/20",
  };

  const sizes = {
    "2xs": "py-0.5 text-caption",
    xs: "py-0.5 text-caption",
    sm: "py-1.5 text-caption",
    md: "py-2 text-body",
  };

  const leftPadding = icon
    ? { "2xs": "pl-6", xs: "pl-7", sm: "pl-8", md: "pl-9" }[selectSize]
    : { "2xs": "pl-1.5", xs: "pl-3", sm: "pl-3", md: "pl-3" }[selectSize];

  const rightPadding = { "2xs": "pr-4", xs: "pr-6", sm: "pr-8", md: "pr-9" }[selectSize];
  const iconInset = { "2xs": "left-1.5", xs: "left-2", sm: "left-2.5", md: "left-3" }[selectSize];
  const chevronInset = { "2xs": "right-1", xs: "right-2", sm: "right-2.5", md: "right-3" }[
    selectSize
  ];
  const chevronSize = { "2xs": "w-2.5 h-2.5", xs: "w-3 h-3", sm: "w-4 h-4", md: "w-4 h-4" }[
    selectSize
  ];
  const optionTextSize = {
    "2xs": "text-caption",
    xs: "text-caption",
    sm: "text-caption",
    md: "text-body",
  }[selectSize];

  return (
    <div ref={wrapperRef} className={`relative ${fullWidth ? "w-full" : ""} ${wrapperClassName}`}>
      {name ? <input type="hidden" name={name} value={selectedValue} disabled={disabled} /> : null}
      {icon ? (
        <span
          className={`pointer-events-none absolute inset-y-0 ${iconInset} flex items-center text-fg-subtle`}
          aria-hidden="true"
        >
          <span className="[&>svg]:w-4 [&>svg]:h-4">{icon}</span>
        </span>
      ) : null}
      <button
        type="button"
        id={id}
        title={title}
        disabled={disabled}
        aria-label={ariaLabel}
        aria-labelledby={ariaLabelledBy}
        aria-describedby={ariaDescribedBy}
        aria-invalid={ariaInvalid}
        role="combobox"
        aria-expanded={isOpen}
        aria-haspopup="listbox"
        aria-controls={listboxId}
        aria-activedescendant={activeIndex >= 0 ? optionId(activeIndex) : undefined}
        tabIndex={tabIndex}
        className={`${base} ${variants[variant]} ${sizes[selectSize]} ${leftPadding} ${rightPadding} ${fullWidth ? "w-full" : ""} ${className} flex items-center justify-between text-left`}
        style={style}
        onClick={(event) => {
          event.stopPropagation();
          toggleOpen();
        }}
        onKeyDown={handleTriggerKeyDown}
        onBlur={onBlur}
        onFocus={onFocus}
      >
        <span className="truncate">{selectedOption?.label ?? ""}</span>
      </button>
      <span
        className={`pointer-events-none absolute inset-y-0 ${chevronInset} flex items-center text-fg-subtle transition-transform ${isOpen ? "rotate-180" : ""}`}
        aria-hidden="true"
      >
        <ChevronDown className={chevronSize} />
      </span>

      {isOpen
        ? createPortal(
            <div
              ref={menuRef}
              className="fixed z-50 w-max overflow-hidden rounded-lg border border-line bg-panel shadow-xl"
            >
              <div
                id={listboxId}
                role="listbox"
                aria-required={required}
                className="max-h-60 overflow-y-auto p-1"
              >
                {groupedOptions.map((section, sectionIndex) => {
                  const rendered = section.options.map((option) => {
                    const isSelected = option.value === currentValue;
                    const optionIndex = options.indexOf(option);
                    const isActive = optionIndex === activeIndex;

                    return (
                      <button
                        key={optionIndex}
                        id={optionId(optionIndex)}
                        type="button"
                        role="option"
                        // DOM focus stays on the trigger; the highlight is
                        // announced through its aria-activedescendant.
                        tabIndex={-1}
                        aria-selected={isSelected}
                        disabled={option.disabled}
                        className={`${optionTextSize} flex w-full items-center justify-between rounded-lg px-3 py-2 text-left transition-colors ${isSelected ? "bg-selected-tint text-selected" : "text-fg hover:bg-hover"} ${isActive && !isSelected ? "bg-hover" : ""} ${isActive ? "ring-2 ring-inset ring-focus" : ""} ${option.disabled ? "cursor-not-allowed opacity-50" : ""} ${listboxOptionContrast(isActive)}`}
                        onMouseDown={(event) => event.preventDefault()}
                        onMouseEnter={() => {
                          if (!option.disabled) {
                            setActiveIndex(optionIndex);
                          }
                        }}
                        onClick={(event) => {
                          event.stopPropagation();
                          if (!option.disabled) {
                            handleSelect(option.value);
                          }
                        }}
                      >
                        <span className="truncate">{option.label}</span>
                        {isSelected ? <Check className="ml-2 h-4 w-4 shrink-0" /> : null}
                      </button>
                    );
                  });

                  // Ungrouped options sit directly in the listbox, exactly as
                  // before — only a named `<optgroup>` adds a wrapper.
                  if (section.label === undefined) {
                    return rendered;
                  }

                  return (
                    // Keyed by position, not by label: two `optgroup`s may carry the
                    // same label without being adjacent, and keying on the label
                    // would give them the same key.
                    <div key={`group-${sectionIndex}`} role="group" aria-label={section.label}>
                      <div
                        aria-hidden="true"
                        className="px-3 pb-1 pt-2 text-caption font-semibold text-fg-subtle"
                      >
                        {section.label}
                      </div>
                      {rendered}
                    </div>
                  );
                })}
              </div>
            </div>,
            // Inside the dialog the select is in, if it is in one: a list drawn outside an
            // aria-modal dialog is out of reach of its Tab trap and hidden from a screen reader.
            wrapperRef.current?.closest<HTMLElement>('[role="dialog"]') ?? document.body,
          )
        : null}
    </div>
  );
}
