import { useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { AlertCircle, ChevronDown } from "lucide-react";
import type { CountryFlag } from "../ui/CountryFlag";
import { PANEL_FOCUS_RING } from "../ui/focusRing";
import { Spinner } from "../ui/Spinner";
import type { CreateManagerFormData } from "./CreateManagerForm";
import { NationalityListbox, type NationalityOption } from "./NationalityListbox";

const FIELD_ID = "create-manager-field-nationality";
const LABEL_ID = `${FIELD_ID}-label`;
const TRIGGER_ID = `${FIELD_ID}-trigger`;
const LISTBOX_ID = `${FIELD_ID}-listbox`;
const ERROR_ID = `${FIELD_ID}-error`;
const VALUE_ID = `${FIELD_ID}-value`;

type CountryResources = {
  allNationalities: (locale?: string) => NationalityOption[];
  countryName: (countryCode: string, locale?: string) => string;
  CountryFlag: typeof CountryFlag;
};

interface CreateManagerNationalityFieldProps {
  nationality: CreateManagerFormData["nationality"];
  error?: string;
  locale: string;
  onChange: (value: CreateManagerFormData["nationality"]) => void;
  onClearError: () => void;
}

let countryResourcesPromise: Promise<CountryResources> | null = null;

export function resetCountryResourcesCache(): void {
  countryResourcesPromise = null;
}

function normaliseSearchText(value: string): string {
  return value
    .normalize("NFD")
    .replace(/[\u0300-\u036f]/g, "")
    .toLowerCase();
}

async function loadCountryResources(): Promise<CountryResources> {
  countryResourcesPromise ??= Promise.all([
    import("../../lib/countries"),
    import("../ui/CountryFlag"),
    // The backend catalog is the source of truth for selectable
    // nationalities (#270). If it can't be fetched, fall back to full ISO.
    import("../../services/nationsService").then((m) => m.getNationCodes()).catch(() => null),
  ]).then(([countriesModule, flagModule, nationCodes]) => ({
    allNationalities: (locale?: string) => countriesModule.allNationalities(locale, nationCodes),
    countryName: countriesModule.countryName,
    CountryFlag: flagModule.CountryFlag,
  }));

  return countryResourcesPromise;
}

/** Closes the open list when the player presses, or moves the focus, outside the field. */
function useCloseOnLeave(
  fieldRef: React.RefObject<HTMLDivElement | null>,
  isOpen: boolean,
  setIsOpen: (isOpen: boolean) => void,
): void {
  useEffect(() => {
    const field = fieldRef.current;
    if (!isOpen || !field) {
      return;
    }

    const handleOutside = (event: Event) => {
      const targetNode = event.target instanceof Node ? event.target : null;
      const eventPath = typeof event.composedPath === "function" ? event.composedPath() : [];
      const isInside =
        eventPath.includes(field) || (targetNode ? field.contains(targetNode) : false);

      if (!isInside) {
        setIsOpen(false);
      }
    };

    document.addEventListener("mousedown", handleOutside);
    document.addEventListener("focusin", handleOutside);
    return () => {
      document.removeEventListener("mousedown", handleOutside);
      document.removeEventListener("focusin", handleOutside);
    };
  }, [fieldRef, isOpen, setIsOpen]);
}

export default function CreateManagerNationalityField({
  nationality,
  error,
  locale,
  onChange,
  onClearError,
}: CreateManagerNationalityFieldProps) {
  const { t } = useTranslation();
  const nationalityRef = useRef<HTMLDivElement>(null);
  const triggerRef = useRef<HTMLButtonElement>(null);
  const [isOpen, setIsOpen] = useState(false);
  const [searchValue, setSearchValue] = useState("");
  const [resources, setResources] = useState<CountryResources | null>(null);
  const [isLoadingResources, setIsLoadingResources] = useState(false);

  useCloseOnLeave(nationalityRef, isOpen, setIsOpen);

  useEffect(() => {
    if (!resources && (isOpen || nationality)) {
      void ensureCountryResources();
    }
  }, [isOpen, nationality, resources]);

  const ensureCountryResources = async () => {
    if (resources || isLoadingResources) {
      return;
    }

    setIsLoadingResources(true);

    try {
      setResources(await loadCountryResources());
    } finally {
      setIsLoadingResources(false);
    }
  };

  const normalisedSearchValue = normaliseSearchText(searchValue);
  const nationalities = useMemo(
    () => (resources ? resources.allNationalities(locale) : []),
    [locale, resources],
  );
  const filteredNationalities = useMemo(
    () =>
      nationalities.filter((entry) => {
        const normalisedName = normaliseSearchText(entry.name);
        const normalisedCode = normaliseSearchText(entry.code);

        return (
          normalisedName.includes(normalisedSearchValue) ||
          normalisedCode.includes(normalisedSearchValue)
        );
      }),
    [nationalities, normalisedSearchValue],
  );

  const selectedNationalityLabel = nationality
    ? resources?.countryName(nationality, locale) || nationality
    : null;
  const Flag = resources?.CountryFlag;
  const triggerBorderClassName = error
    ? "border-red-400 dark:border-red-500"
    : isOpen
      ? "border-primary-500 ring-2 ring-primary-500/20"
      : "border-gray-300 dark:border-navy-600";
  const triggerClassName = `w-full rounded-lg border bg-gray-50 p-3 text-left transition-all dark:bg-navy-900 ${PANEL_FOCUS_RING} ${triggerBorderClassName}`;

  // The open list holds the focus, so closing it without this would drop the focus to the page.
  // A press or a Tab out of the field closes it directly: the focus belongs where the player went.
  const closeDropdown = () => {
    setIsOpen(false);
    setSearchValue("");
    triggerRef.current?.focus();
  };

  const toggleDropdown = () => {
    if (isOpen) {
      closeDropdown();
      return;
    }

    if (!resources) {
      void ensureCountryResources();
    }

    setIsOpen(true);
    setSearchValue("");
  };

  return (
    <div id={FIELD_ID} ref={nationalityRef} className={isOpen ? "relative z-50" : undefined}>
      <label
        id={LABEL_ID}
        htmlFor={TRIGGER_ID}
        className="mb-1.5 block text-xs font-heading font-bold uppercase tracking-wider text-gray-500 dark:text-gray-400"
      >
        {t("createManager.countryOfOrigin")}
      </label>
      <div className="relative">
        <button
          type="button"
          id={TRIGGER_ID}
          ref={triggerRef}
          // The label and the chosen country: "Country of origin, Spain".
          aria-labelledby={`${LABEL_ID} ${VALUE_ID}`}
          aria-describedby={error ? ERROR_ID : undefined}
          aria-haspopup="listbox"
          aria-expanded={isOpen}
          // While the countries load there is a spinner and no listbox to point at.
          aria-controls={isOpen && resources ? LISTBOX_ID : undefined}
          onMouseDown={(event) => {
            event.preventDefault();
            event.stopPropagation();
            toggleDropdown();
          }}
          // The focus stays here while the countries load, before there is a search field.
          onKeyDown={(event) => {
            if (isOpen && event.key === "Escape") {
              event.preventDefault();
              closeDropdown();
            }
          }}
          onClick={(event) => {
            if (event.detail === 0) {
              toggleDropdown();
            }
          }}
          className={triggerClassName}
        >
          <span
            id={VALUE_ID}
            className={
              nationality ? "text-gray-900 dark:text-white" : "text-gray-400 dark:text-gray-500"
            }
          >
            {selectedNationalityLabel ? (
              <span className="flex items-center gap-2">
                {Flag ? (
                  <Flag
                    code={nationality}
                    locale={locale}
                    decorative
                    className="text-lg leading-none"
                  />
                ) : null}
                <span>{selectedNationalityLabel}</span>
              </span>
            ) : (
              t("createManager.selectCountry")
            )}
          </span>
          <ChevronDown
            className={`absolute right-3 top-1/2 h-4 w-4 -translate-y-1/2 text-gray-400 transition-transform ${isOpen ? "rotate-180" : ""}`}
          />
        </button>

        {isOpen ? (
          <div className="absolute bottom-full left-0 right-0 z-50 mb-1 overflow-hidden rounded-lg border border-gray-200 bg-white shadow-xl dark:border-navy-600 dark:bg-navy-700">
            {resources ? (
              <NationalityListbox
                id={LISTBOX_ID}
                label={t("createManager.countryOfOrigin")}
                options={filteredNationalities}
                nationality={nationality}
                locale={locale}
                Flag={resources.CountryFlag}
                searchValue={searchValue}
                onSearch={setSearchValue}
                onPick={(code) => {
                  onChange(code);
                  onClearError();
                  closeDropdown();
                }}
                onClose={closeDropdown}
              />
            ) : (
              <div className="flex min-h-24 items-center justify-center p-3">
                <Spinner className="h-6 w-6 border-2 border-primary-500" />
              </div>
            )}
          </div>
        ) : null}
      </div>

      {error ? (
        <p id={ERROR_ID} className="mt-1 flex items-center gap-1 text-xs text-red-500">
          <AlertCircle className="h-3 w-3" />
          {error}
        </p>
      ) : null}
    </div>
  );
}
