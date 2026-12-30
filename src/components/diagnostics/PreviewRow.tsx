import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";

import type { LogFileSummary } from "../../services/reportService";
import { formatBytes } from "./ReportBugModal.helpers";

/** A value that leaves with this row, named: a folder, a screen size, a count. */
export interface PreviewFact {
  label: string;
  value: string;
}

interface PreviewRowProps {
  icon: ReactNode;
  name: string;
  detail: string;
  size?: string;
  files?: LogFileSummary[];
  facts?: PreviewFact[];
  /** Anything else this row carries, listed under the files. */
  children?: ReactNode;
}

export function PreviewRow({ icon, name, detail, size, files, facts, children }: PreviewRowProps) {
  const { t, i18n } = useTranslation();
  return (
    <div
      data-preview-row
      className="flex items-start gap-2.5 px-3 py-2.5 rounded-lg bg-gray-50 dark:bg-navy-700 border border-gray-200 dark:border-navy-600"
    >
      <span className="text-primary-600 dark:text-primary-400 shrink-0 mt-0.5">{icon}</span>
      <div className="flex-1 min-w-0">
        <p className="text-[13px] font-medium text-gray-800 dark:text-gray-200">{name}</p>
        <p className="text-[11px] text-gray-600 dark:text-gray-400 mt-0.5">{detail}</p>
        {facts && facts.length > 0 && (
          // Each label sits above its value: a translated label can be long, and beside its value
          // it would squeeze the value to a few characters a line.
          <dl className="mt-1.5 flex flex-col gap-1 text-caption">
            {facts.map((fact) => (
              <div key={fact.label} className="flex flex-col">
                <dt className="text-fg-subtle">{fact.label}</dt>
                <dd className="font-mono text-fg-muted break-all">{fact.value}</dd>
              </div>
            ))}
          </dl>
        )}
        {files && files.length > 0 && (
          <ul className="mt-1.5 flex flex-col gap-0.5">
            {files.map((file) => (
              <li
                key={file.name}
                className="flex items-baseline justify-between gap-3 text-[11px] font-mono text-gray-500 dark:text-gray-400"
              >
                <span className="truncate">{file.name}</span>
                <span className="shrink-0">{formatBytes(file.bytes, i18n.language)}</span>
              </li>
            ))}
          </ul>
        )}
        {children}
      </div>
      {size && (
        <span
          data-preview-size
          className="text-[11px] font-mono text-gray-600 dark:text-gray-400 shrink-0"
        >
          <span className="sr-only">{t("reportBug.sizeLabel")} </span>
          <span data-preview-size-value>{size}</span>
        </span>
      )}
    </div>
  );
}
