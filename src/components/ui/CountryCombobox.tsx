import { useEffect, useId, useMemo, useRef, useState, type KeyboardEvent } from "react";
import { useTranslation } from "react-i18next";
import { Check, ChevronDown } from "lucide-react";
import type { CountryFlag as CountryFlagType } from "./CountryFlag";
import { Spinner } from "./Spinner";
import { listboxOptionContrast } from "./contrast";

type NationalityOption = { code: string; name: string };

type CountryResources = {
  allNationalities: (locale?: string) => NationalityOption[];
  countryName: (countryCode: string, locale?: string) => string;
  CountryFlag: typeof CountryFlagType;
};

let cachedResources: Promise<CountryResources> | null = null;

function loadCountryResources(): Promise<CountryResources> {
  cachedResources ??= Promise.all([
    import("../../lib/countries"),
    import("./CountryFlag"),
    // The backend catalog is the source of truth for selectable nationalities
    // (#270). If it can't be fetched, fall back to the full ISO list.
    import("../../services/nationsService").then((m) => m.getNationCodes()).catch(() => null),
  ]).then(([countriesModule, flagModule, nationCodes]) => ({
    allNationalities: (locale?: string) => countriesModule.allNationalities(locale, nationCodes),
    countryName: countriesModule.countryName,
    CountryFlag: flagModule.CountryFlag,
  }));
  return cachedResources;
}

function normaliseSearch(value: string): string {
  return value.normalize("NFD").replace(/[̀-ͯ]/g, "").toLowerCase();
}

interface CountryComboboxProps {
  label: string;
  value: string;
  onChange: (code: string) => void;
  placeholder?: string;
  /** A package may also refer to codes defined by a base outside the catalog. */
  customCodes?: readonly string[];
}

export function CountryCombobox({
  label,
  value,
  onChange,
  placeholder,
  customCodes,
}: CountryComboboxProps) {
  const { t, i18n } = useTranslation();
  const locale = i18n.language;
  const labelId = useId();
  const buttonId = useId();
  const listboxId = useId();
  const optionId = (index: number) => `${listboxId}-option-${index}`;
  const ref = useRef<HTMLDivElement>(null);
  const triggerRef = useRef<HTMLButtonElement>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const [isOpen, setIsOpen] = useState(false);
  const [search, setSearch] = useState("");
  // Which option the keyboard is on. Focus stays in the search field — moving it
  // onto the options would take the typing away — so the active option is
  // pointed at with `aria-activedescendant` rather than focused.
  const [activeIndex, setActiveIndex] = useState(0);
  const [resources, setResources] = useState<CountryResources | null>(null);
  const [loading, setLoading] = useState(false);

  useEffect(() => {
    if (!isOpen) return;
    function handleClick(e: MouseEvent) {
      if (ref.current && !ref.current.contains(e.target as Node)) setIsOpen(false);
    }
    document.addEventListener("mousedown", handleClick);
    return () => document.removeEventListener("mousedown", handleClick);
  }, [isOpen]);

  useEffect(() => {
    if (!resources && value) void ensureResources();
  }, [value, resources]);

  // Follow the active option with the scroll, or arrowing past the visible few
  // moves a selection the author cannot see.
  useEffect(() => {
    if (!isOpen) return;
    const option = listRef.current?.querySelector<HTMLElement>('[data-active="true"]');
    // Guarded: jsdom has no layout and does not implement this, and keeping the
    // active option in view is a nicety the keyboard model must not depend on.
    option?.scrollIntoView?.({ block: "nearest" });
  }, [isOpen, activeIndex, search]);

  async function ensureResources() {
    if (resources || loading) return;
    setLoading(true);
    try {
      setResources(await loadCountryResources());
    } finally {
      setLoading(false);
    }
  }

  function open() {
    if (!resources) void ensureResources();
    setIsOpen(true);
    setSearch("");
    setActiveIndex(0);
  }

  /**
   * Close and hand focus back to the trigger.
   *
   * Every close that the author drove from inside the picker goes through here.
   * The popup holds the focused search field, so unmounting it without this
   * drops focus to `<body>` and the next Tab starts from the top of the
   * document rather than from the field they were on.
   *
   * A press *outside* the picker is the exception and closes directly: focus
   * belongs to whatever they pressed, and pulling it back to the trigger would
   * fight them.
   */
  function close() {
    setIsOpen(false);
    triggerRef.current?.focus();
  }

  function select(code: string) {
    onChange(code);
    close();
  }

  const normSearch = normaliseSearch(search);
  const options = useMemo(() => resources?.allNationalities(locale) ?? [], [resources, locale]);
  const filtered = useMemo(() => {
    const matches = options.filter(
      (e) =>
        normaliseSearch(e.name).includes(normSearch) ||
        normaliseSearch(e.code).includes(normSearch),
    );
    if (customCodes) {
      const known = new Set(options.map((entry) => entry.code));
      for (const code of new Set([...customCodes, value])) {
        if (code && !known.has(code) && normaliseSearch(code).includes(normSearch)) {
          matches.push({ code, name: code });
        }
      }
      const typed = search.trim();
      if (typed && !matches.some((entry) => entry.code === typed || entry.name === typed)) {
        matches.push({ code: typed, name: typed });
      }
    }
    return matches;
  }, [options, normSearch, customCodes, value, search]);

  const selectedLabel = value ? (resources?.countryName(value, locale) ?? value) : null;

  // Typing narrows the list under the cursor, so an index that pointed at the
  // tenth match can be past the end of the next keystroke's three.
  const active = Math.min(activeIndex, Math.max(filtered.length - 1, 0));

  /**
   * The listbox keyboard model. Declaring `role="listbox"` and `role="option"`
   * promises this: a screen reader announces "3 of 211" and expects the arrows
   * to move through them, and a keyboard user who can open the list but not
   * walk it has no way to choose.
   */
  function handleSearchKeyDown(event: KeyboardEvent<HTMLInputElement>) {
    if (filtered.length === 0 && event.key !== "Escape") {
      return;
    }
    const moveTo = (index: number) => {
      event.preventDefault();
      setActiveIndex(index);
    };

    switch (event.key) {
      case "ArrowDown":
        return moveTo((active + 1) % filtered.length);
      case "ArrowUp":
        return moveTo((active - 1 + filtered.length) % filtered.length);
      case "Home":
        return moveTo(0);
      case "End":
        return moveTo(filtered.length - 1);
      case "Enter":
        event.preventDefault();
        return select(filtered[active].code);
      case "Escape":
        event.preventDefault();
        return close();
      default:
    }
  }

  return (
    <div className="flex flex-col gap-1" ref={ref}>
      {/*
        `htmlFor` as well as the id: a button *is* a labelable element, so this
        makes clicking the caption open the picker the way clicking the caption
        of a native select does. `aria-labelledby` alone only supplied a name.
      */}
      <label id={labelId} htmlFor={buttonId} className="text-caption font-medium text-fg-muted">
        {label}
      </label>
      <div className="relative">
        <button
          type="button"
          id={buttonId}
          ref={triggerRef}
          // Named after the caption *and* itself, so it reads "<field>,
          // <current value>" the way a native select does, instead of
          // announcing a bare country name with nothing to say what it is.
          aria-labelledby={`${labelId} ${buttonId}`}
          aria-haspopup="listbox"
          aria-expanded={isOpen}
          // Only once the listbox is actually on the page. The popup opens
          // before the country data loads and shows a spinner in the meantime,
          // so pointing at the listbox from the moment it opens would name an
          // element that is not there yet — which assistive tech is told to
          // treat as if the attribute were absent.
          aria-controls={isOpen && resources ? listboxId : undefined}
          onMouseDown={(e) => {
            e.preventDefault();
            isOpen ? close() : open();
          }}
          onClick={(e) => {
            if (e.detail === 0) isOpen ? close() : open();
          }}
          className="w-full rounded-lg border border-line bg-panel px-3 py-2 text-body text-left transition focus:outline-hidden focus-visible:ring-2 focus-visible:ring-focus focus-visible:ring-offset-2 focus-visible:ring-offset-page min-h-[38px]"
        >
          {selectedLabel ? (
            <span className="flex items-center gap-2 text-fg">
              {resources && (
                <resources.CountryFlag
                  code={value}
                  locale={locale}
                  decorative
                  className="text-lead leading-none"
                />
              )}
              <span>{selectedLabel}</span>
            </span>
          ) : (
            <span className="text-fg-subtle">{placeholder ?? "—"}</span>
          )}
          <ChevronDown
            className={`absolute right-3 top-1/2 h-4 w-4 -translate-y-1/2 text-fg-subtle transition-transform ${isOpen ? "rotate-180" : ""}`}
          />
        </button>

        {isOpen && (
          <div className="absolute top-full left-0 right-0 z-50 mt-1 overflow-hidden rounded-lg border border-line bg-panel shadow-xl">
            {resources ? (
              <>
                <div className="border-b border-line p-2">
                  <input
                    type="text"
                    // biome-ignore lint/a11y/noAutofocus: the search field only exists while the combobox is open.
                    autoFocus
                    role="combobox"
                    aria-expanded="true"
                    aria-controls={listboxId}
                    aria-activedescendant={filtered.length > 0 ? optionId(active) : undefined}
                    aria-autocomplete="list"
                    aria-label={label}
                    placeholder={t("worldEditor.searchCountries")}
                    value={search}
                    onChange={(e) => {
                      setSearch(e.target.value);
                      setActiveIndex(0);
                    }}
                    onKeyDown={handleSearchKeyDown}
                    className="w-full rounded-md border border-line bg-sunken px-3 py-1.5 text-body text-fg focus:outline-hidden placeholder:text-fg-subtle focus-visible:ring-2 focus-visible:ring-focus focus-visible:ring-offset-2 focus-visible:ring-offset-page"
                  />
                </div>
                <div className="max-h-48 overflow-y-auto overscroll-contain">
                  {filtered.length === 0 && (
                    <p className="px-3 py-2 text-caption text-fg-subtle">{t("menu.noResults")}</p>
                  )}
                  {/*
                    A real listbox, because the trigger promises one with
                    `aria-haspopup="listbox"`. A screen reader told to expect
                    options and handed plain buttons announces the wrong thing —
                    no position, no count, no selected state. The "no matches"
                    line sits outside it: a listbox holds options, not prose.
                  */}
                  <div role="listbox" id={listboxId} aria-label={label} ref={listRef}>
                    {filtered.map((entry, index) => (
                      <button
                        key={entry.code}
                        id={optionId(index)}
                        type="button"
                        role="option"
                        aria-selected={value === entry.code}
                        // Not focused — focus stays in the search field — so the
                        // active option has to be visible on its own.
                        data-active={index === active}
                        tabIndex={-1}
                        // Pressing while the search field still has focus must
                        // not blur it before the choice lands, hence mousedown
                        // with the default prevented.
                        onMouseDown={(e) => {
                          e.preventDefault();
                          select(entry.code);
                        }}
                        // Enter and Space on a focused button fire a click and
                        // no mousedown at all, so without this the list could be
                        // reached by keyboard and never chosen from. `detail`
                        // is 0 only for activation that did not come from a
                        // pointer, which the mousedown above has already taken.
                        onClick={(e) => {
                          if (e.detail === 0) select(entry.code);
                        }}
                        className={`flex w-full items-center justify-between px-3 py-2 text-body transition-colors ${
                          value === entry.code
                            ? "bg-selected-tint text-selected"
                            : "text-fg hover:bg-hover"
                        } ${index === active ? "ring-2 ring-inset ring-focus" : ""} ${listboxOptionContrast(index === active)}`}
                      >
                        <span className="flex items-center gap-2">
                          <resources.CountryFlag
                            code={entry.code}
                            locale={locale}
                            decorative
                            className="text-lead leading-none"
                          />
                          <span>{entry.name}</span>
                        </span>
                        {value === entry.code && (
                          <Check className="h-4 w-4 flex-shrink-0 text-selected" />
                        )}
                      </button>
                    ))}
                  </div>
                </div>
              </>
            ) : (
              <div className="flex min-h-16 items-center justify-center p-3">
                <Spinner className="h-5 w-5 border-2 border-fg-subtle" />
              </div>
            )}
          </div>
        )}
      </div>
    </div>
  );
}
