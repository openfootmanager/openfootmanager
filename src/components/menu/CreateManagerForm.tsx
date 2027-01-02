import { Suspense, lazy, useId } from "react";
import { useTranslation } from "react-i18next";
import { Button, DatePicker, Select, Spinner } from "../ui";
import { ChevronRight, X } from "lucide-react";
import { ManagerFieldError } from "./ManagerFieldError";
import ManagerProfileList from "./ManagerProfileList";
import type { ManagerProfile } from "./types";

const CreateManagerNationalityField = lazy(() => import("./CreateManagerNationalityField"));

export interface CreateManagerFormData {
  firstName: string;
  lastName: string;
  dob: string;
  startYear: string;
  startPhase: CareerStartPhase;
  nationality: string;
}

export type CareerStartPhase = "seasonStart" | "midSeason";

type CreateManagerField = keyof CreateManagerFormData;

interface CreateManagerFormProps {
  formData: CreateManagerFormData;
  formErrors: Partial<Record<CreateManagerField, string>>;
  dobError: string | null;
  profiles: ManagerProfile[];
  selectedProfileId?: string;
  onChange: (field: CreateManagerField, value: string) => void;
  onClearError: (field: CreateManagerField) => void;
  onClose: () => void;
  onSelectProfile: (profile: ManagerProfile) => void;
  onDeleteProfile: (id: string) => void;
  onSubmit: (event: React.FormEvent<HTMLFormElement>) => void;
}

function ManagerNameField({
  field,
  label,
  placeholder,
  value,
  error,
  onChange,
}: {
  field: "firstName" | "lastName";
  label: string;
  placeholder: string;
  value: string;
  error?: string;
  onChange: (value: string) => void;
}) {
  const inputId = useId();
  const errorId = useId();

  return (
    <div className="flex-1" id={`create-manager-field-${field}`}>
      <label
        htmlFor={inputId}
        className="mb-1.5 block text-xs font-heading font-bold uppercase tracking-wider text-gray-500 dark:text-gray-400"
      >
        {label}
      </label>
      <input
        id={inputId}
        aria-invalid={error ? true : undefined}
        aria-describedby={error ? errorId : undefined}
        className={`w-full rounded-lg border bg-gray-50 p-3 text-gray-900 focus:outline-hidden transition-all placeholder:text-gray-400 focus:ring-2 dark:bg-navy-900 dark:text-white dark:placeholder:text-gray-500 ${
          error
            ? "border-red-400 focus:border-red-500 focus:ring-red-500/20 dark:border-red-500"
            : "border-gray-300 focus:border-primary-500 focus:ring-primary-500/20 dark:border-navy-600"
        }`}
        placeholder={placeholder}
        value={value}
        onChange={(event) => onChange(event.target.value)}
      />
      <ManagerFieldError id={errorId} message={error} />
    </div>
  );
}

function NationalityFieldFallback({ error }: { error?: string }) {
  const { t } = useTranslation();
  const triggerId = useId();
  const errorId = useId();

  return (
    <div id="create-manager-field-nationality">
      <label
        htmlFor={triggerId}
        className="mb-1.5 block text-xs font-heading font-bold uppercase tracking-wider text-gray-500 dark:text-gray-400"
      >
        {t("createManager.countryOfOrigin")}
      </label>
      <div className="relative">
        <button
          type="button"
          id={triggerId}
          aria-invalid={error ? true : undefined}
          aria-describedby={error ? errorId : undefined}
          disabled
          className={`w-full rounded-lg border bg-gray-50 p-3 text-left transition-all dark:bg-navy-900 ${
            error ? "border-red-400 dark:border-red-500" : "border-gray-300 dark:border-navy-600"
          }`}
        >
          <span className="text-gray-400 dark:text-gray-500">
            {t("createManager.selectCountry")}
          </span>
        </button>
        <div className="pointer-events-none absolute inset-y-0 right-3 flex items-center">
          <Spinner className="h-4 w-4 border-2 border-primary-500" />
        </div>
      </div>
      <ManagerFieldError id={errorId} message={error} />
    </div>
  );
}

export default function CreateManagerForm({
  formData,
  formErrors,
  dobError,
  profiles,
  selectedProfileId,
  onChange,
  onClearError,
  onClose,
  onSelectProfile,
  onDeleteProfile,
  onSubmit,
}: CreateManagerFormProps) {
  const { t, i18n } = useTranslation();
  const dobLabelId = useId();
  const dobErrorId = useId();
  const startYearErrorId = useId();
  const startPhaseErrorId = useId();

  return (
    <form onSubmit={onSubmit} className="flex flex-col gap-4">
      <div className="mb-2 flex items-center justify-between">
        <h2 className="text-xl font-heading font-bold uppercase tracking-wide text-gray-900 transition-colors dark:text-white">
          {t("createManager.title")}
        </h2>
        <button
          type="button"
          onClick={onClose}
          className="rounded-lg p-1 text-gray-400 transition-colors hover:bg-gray-100 hover:text-gray-700 dark:hover:bg-navy-600 dark:hover:text-white focus:outline-hidden focus-visible:ring-2 focus-visible:ring-focus focus-visible:ring-offset-2 focus-visible:ring-offset-panel"
          aria-label={t("common.close")}
        >
          <X className="h-5 w-5" aria-hidden="true" />
        </button>
      </div>

      <div className="mb-1 flex items-center gap-2">
        <div className="flex h-6 w-6 items-center justify-center rounded-full bg-selected-fill text-xs font-bold text-on-brand">
          1
        </div>
        <div className="h-0.5 flex-1 bg-gray-200 dark:bg-navy-600" />
        <div className="flex h-6 w-6 items-center justify-center rounded-full bg-gray-200 text-xs font-bold text-gray-400 dark:bg-navy-600 dark:text-gray-500">
          2
        </div>
      </div>

      <ManagerProfileList
        profiles={profiles}
        selectedProfileId={selectedProfileId}
        onSelect={onSelectProfile}
        onDelete={onDeleteProfile}
      />

      <div className="flex gap-3">
        <ManagerNameField
          field="firstName"
          label={t("createManager.firstName")}
          placeholder={t("createManager.placeholderFirst")}
          value={formData.firstName}
          error={formErrors.firstName}
          onChange={(value) => {
            onChange("firstName", value);
            onClearError("firstName");
          }}
        />
        <ManagerNameField
          field="lastName"
          label={t("createManager.lastName")}
          placeholder={t("createManager.placeholderLast")}
          value={formData.lastName}
          error={formErrors.lastName}
          onChange={(value) => {
            onChange("lastName", value);
            onClearError("lastName");
          }}
        />
      </div>

      <div id="create-manager-field-dob">
        <label
          id={dobLabelId}
          className="mb-1.5 block text-xs font-heading font-bold uppercase tracking-wider text-gray-500 dark:text-gray-400"
        >
          {t("createManager.dob")}
        </label>
        <DatePicker
          labelledBy={dobLabelId}
          value={formData.dob}
          onChange={(value) => {
            onChange("dob", value);
            onClearError("dob");
          }}
          error={Boolean(dobError)}
          errorId={dobErrorId}
        />
        <ManagerFieldError id={dobErrorId} message={dobError} />
      </div>

      <div className="flex gap-3">
        <div className="flex-1" id="create-manager-field-startYear">
          <label
            htmlFor="create-manager-start-year"
            className="mb-1.5 block text-xs font-heading font-bold uppercase tracking-wider text-gray-500 dark:text-gray-400"
          >
            {t("createManager.startYear")}
          </label>
          <input
            id="create-manager-start-year"
            aria-invalid={formErrors.startYear ? true : undefined}
            aria-describedby={formErrors.startYear ? startYearErrorId : undefined}
            type="text"
            pattern="[0-9]*"
            inputMode="numeric"
            className={`w-full rounded-lg border bg-gray-50 p-3 text-gray-900 focus:outline-hidden transition-all placeholder:text-gray-400 focus:ring-2 dark:bg-navy-900 dark:text-white dark:placeholder:text-gray-500 ${
              formErrors.startYear
                ? "border-red-400 focus:border-red-500 focus:ring-red-500/20 dark:border-red-500"
                : "border-gray-300 focus:border-primary-500 focus:ring-primary-500/20 dark:border-navy-600"
            }`}
            value={formData.startYear}
            onChange={(event) => {
              onChange("startYear", event.target.value);
              onClearError("startYear");
            }}
          />
          <ManagerFieldError id={startYearErrorId} message={formErrors.startYear} />
        </div>

        <div className="flex-1" id="create-manager-field-startPhase">
          <label
            htmlFor="create-manager-start-phase"
            className="mb-1.5 block text-xs font-heading font-bold uppercase tracking-wider text-gray-500 dark:text-gray-400"
          >
            {t("createManager.startPhase")}
          </label>
          <Select
            id="create-manager-start-phase"
            aria-label={t("createManager.startPhase")}
            aria-invalid={formErrors.startPhase ? true : undefined}
            aria-describedby={formErrors.startPhase ? startPhaseErrorId : undefined}
            fullWidth
            value={formData.startPhase}
            className={
              formErrors.startPhase
                ? "border-red-400 focus:border-red-500 focus:ring-red-500/20 dark:border-red-500"
                : ""
            }
            onChange={(event) => {
              onChange("startPhase", event.target.value as CareerStartPhase);
              onClearError("startPhase");
            }}
          >
            <option value="seasonStart">{t("createManager.phaseSeasonStart")}</option>
            <option value="midSeason">{t("createManager.phaseMidSeason")}</option>
          </Select>
          <ManagerFieldError id={startPhaseErrorId} message={formErrors.startPhase} />
        </div>
      </div>

      <Suspense fallback={<NationalityFieldFallback error={formErrors.nationality} />}>
        <CreateManagerNationalityField
          nationality={formData.nationality}
          error={formErrors.nationality}
          locale={i18n.language}
          onChange={(value) => onChange("nationality", value)}
          onClearError={() => onClearError("nationality")}
        />
      </Suspense>

      <Button
        type="submit"
        variant="primary"
        size="lg"
        className="mt-2 w-full"
        iconRight={<ChevronRight />}
      >
        {t("createManager.chooseWorld")}
      </Button>
    </form>
  );
}
