interface PlayerProfileNameProps {
  name: string;
  playerId: string;
  onSelectPlayer?: (id: string) => void;
}

/** A keyboard route to the profile inside a clickable table row. */
export default function PlayerProfileName({
  name,
  playerId,
  onSelectPlayer,
}: PlayerProfileNameProps) {
  const style = "block min-w-0 max-w-full truncate text-left font-semibold text-body text-fg";
  if (!onSelectPlayer) return <span className={style}>{name}</span>;

  return (
    <button
      type="button"
      onClick={(event) => {
        event.stopPropagation();
        onSelectPlayer(playerId);
      }}
      className={`${style} rounded-sm group-hover:text-selected transition-colors focus:outline-none focus-visible:ring-2 focus-visible:ring-focus focus-visible:ring-offset-2 focus-visible:ring-offset-panel`}
    >
      {name}
    </button>
  );
}
