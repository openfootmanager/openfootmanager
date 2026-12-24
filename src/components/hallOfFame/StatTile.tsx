interface StatTileProps {
  label: string;
  value: string;
}

/** One labelled figure on a Hall of Fame card. */
export default function StatTile({ label, value }: StatTileProps) {
  return (
    <div className="rounded-lg bg-gray-50 p-3 dark:bg-navy-800/70">
      <p className="text-[11px] font-heading font-bold uppercase tracking-[0.18em] text-gray-400 dark:text-gray-500">
        {label}
      </p>
      <p className="mt-2 text-lg font-heading font-bold text-gray-800 dark:text-gray-100">
        {value}
      </p>
    </div>
  );
}
