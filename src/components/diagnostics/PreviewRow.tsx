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
}

export function PreviewRow({ icon, name, detail, size, files, facts }: PreviewRowProps) {
  const { i18n } = useTranslation();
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
          <dl className="mt-1.5 grid grid-cols-[auto_1fr] gap-x-3 gap-y-0.5 text-[11px]">
            {facts.map((fact) => (
              <div key={fact.label} className="contents">
                <dt className="text-gray-500 dark:text-gray-400">{fact.label}</dt>
                <dd className="font-mono text-gray-600 dark:text-gray-400 break-all">
                  {fact.value}
                </dd>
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
      </div>
      {size && (
        <span
          data-preview-size
          className="text-[11px] font-mono text-gray-600 dark:text-gray-400 shrink-0"
        >
          {size}
        </span>
      )}
    </div>
  );
}
