import { useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";
import { Check } from "lucide-react";
import type { CountryFlag } from "../ui/CountryFlag";
import { listboxOptionContrast } from "../ui/contrast";
import { PANEL_FOCUS_RING } from "../ui/focusRing";
import { useListboxKeys } from "../ui/useListboxKeys";

export type NationalityOption = { code: string; name: string };

interface NationalityListboxProps {
  id: string;
  label: string;
  /** The countries that match the search. */
  options: NationalityOption[];
  nationality: string;
  locale: string;
  Flag: typeof CountryFlag;
  searchValue: string;
  onSearch: (value: string) => void;
  onPick: (code: string) => void;
  onClose: () => void;
}

/**
 * The open nationality list: a search field that keeps the focus, over the countries it matches.
 * The keys act on the search field, which names the active country with `aria-activedescendant`.
 */
export function NationalityListbox({
  id,
  label,
  options,
  nationality,
  locale,
  Flag,
  searchValue,
  onSearch,
  onPick,
  onClose,
}: NationalityListboxProps) {
  const { t } = useTranslation();
  const listRef = useRef<HTMLDivElement>(null);
  const { active, setActive, onKeyDown } = useListboxKeys({
    count: options.length,
    onPick: (index) => onPick(options[index].code),
    onEscape: onClose,
  });
  const optionId = (index: number) => `${id}-option-${index}`;

  useEffect(() => {
    const option = listRef.current?.querySelector<HTMLElement>('[data-active="true"]');
    // jsdom has no layout and no scrollIntoView.
    option?.scrollIntoView?.({ block: "nearest" });
  }, [active, searchValue]);

  return (
    <>
      <div className="border-b border-gray-100 p-2 dark:border-navy-600">
        <input
          type="text"
          // biome-ignore lint/a11y/noAutofocus: the search field only exists while the nationality dropdown is open.
          autoFocus
          role="combobox"
          aria-expanded="true"
          aria-controls={id}
          aria-activedescendant={options.length > 0 ? optionId(active) : undefined}
          aria-autocomplete="list"
          aria-label={label}
          placeholder={t("createManager.searchNationalities")}
          value={searchValue}
          onChange={(event) => {
            onSearch(event.target.value);
            setActive(0);
          }}
          onKeyDown={(event) => {
            // The field sits in the career form, which Enter would submit when no country matches.
            if (event.key === "Enter") event.preventDefault();
            onKeyDown(event);
          }}
          className={`w-full rounded-md border border-gray-200 bg-gray-50 px-3 py-2 text-sm text-gray-900 transition-colors placeholder:text-gray-400 focus:border-primary-500 dark:border-navy-600 dark:bg-navy-800 dark:text-white dark:placeholder:text-gray-500 ${PANEL_FOCUS_RING}`}
        />
      </div>

      <div className="max-h-[min(20rem,calc(100vh-9rem))] overflow-y-auto overscroll-contain">
        {options.length === 0 ? (
          <p role="status" className="px-3 py-2 text-xs text-gray-400 dark:text-gray-500">
            {t("menu.noResults")}
          </p>
        ) : null}
        <div role="listbox" id={id} aria-label={label} ref={listRef}>
          {options.map((entry, index) => {
            const isChosen = nationality === entry.code;
            const isActive = index === active;

            return (
              <button
                key={entry.code}
                id={optionId(index)}
                type="button"
                role="option"
                aria-selected={isChosen}
                data-active={isActive}
                tabIndex={-1}
                // On mousedown, with the default prevented, so the search field is not blurred
                // before the choice lands.
                onMouseDown={(event) => {
                  event.preventDefault();
                  event.stopPropagation();
                  onPick(entry.code);
                }}
                // A screen reader activates an option with a click alone, whose detail is 0.
                onClick={(event) => {
                  if (event.detail === 0) onPick(entry.code);
                }}
                className={`flex w-full items-center justify-between px-3 py-2 text-left text-sm transition-colors ${
                  isChosen
                    ? "bg-primary-50 text-selected dark:bg-primary-500/10"
                    : "text-gray-700 hover:bg-gray-50 dark:text-gray-200 dark:hover:bg-navy-600"
                } ${isActive ? "ring-2 ring-inset ring-focus" : ""} ${listboxOptionContrast(isActive)}`}
              >
                <span className="flex items-center gap-2">
                  <Flag
                    code={entry.code}
                    locale={locale}
                    decorative
                    className="text-lg leading-none"
                  />
                  <span>{entry.name}</span>
                </span>
                {isChosen ? <Check className="h-4 w-4" /> : null}
              </button>
            );
          })}
        </div>
      </div>
    </>
  );
}
