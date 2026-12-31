import type { ReactNode } from "react";

/** The board's objectives side by side, each in a card of its own (an `ObjectiveCard`). */
export function ObjectiveCards({ children }: { children: ReactNode }) {
  return (
    <ul
      // biome-ignore lint/a11y/noRedundantRoles: WebKit drops a list's semantics under list-style: none, so the role is restated.
      role="list"
      className="grid list-none grid-cols-[repeat(auto-fit,minmax(min(16rem,100%),1fr))] gap-3 p-0"
    >
      {children}
    </ul>
  );
}

/** One objective the player can follow, in a card of its own inside the board's card. */
export function ObjectiveCard({
  title,
  status,
  headingLevel = 4,
  children,
}: {
  title: string;
  status?: ReactNode;
  /** One below the heading the cards sit under. */
  headingLevel?: 4 | 5;
  children?: ReactNode;
}) {
  const Heading = `h${headingLevel}` as const;
  return (
    <li className="flex flex-col gap-2 rounded-lg border border-line bg-sunken p-4">
      <div className="flex items-start justify-between gap-2">
        <Heading className="text-body font-heading font-bold text-fg">{title}</Heading>
        {status}
      </div>
      {children}
    </li>
  );
}
