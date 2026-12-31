import { MoreVertical } from "lucide-react";
import { type ReactNode, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import ContextMenu, { type ContextMenuHandle, type ContextMenuItem } from "./ContextMenu";
import { INSET_FOCUS_RING } from "./ui/focusRing";

/**
 * A player card's menu, opened by a right-click anywhere on the card or by its actions button,
 * the keyboard's and a touch screen's way in, as a list row's ⋮ button is.
 */
export default function PlayerCardMenu({
  playerName,
  items,
  children,
}: {
  playerName: string;
  items: ContextMenuItem[];
  children: (actions: ReactNode) => ReactNode;
}) {
  const { t } = useTranslation();
  const menu = useRef<ContextMenuHandle>(null);
  const [menuOpen, setMenuOpen] = useState(false);
  const actions = (
    <button
      type="button"
      onClick={(event) => {
        const rect = event.currentTarget.getBoundingClientRect();
        menu.current?.open(rect.left, rect.bottom + 4);
      }}
      aria-label={t("common.playerActions", { name: playerName })}
      aria-haspopup="menu"
      aria-expanded={menuOpen}
      className={`ml-auto rounded-md p-1.5 text-fg-subtle transition-colors hover:text-fg ${INSET_FOCUS_RING}`}
    >
      <MoreVertical aria-hidden="true" className="h-4 w-4" />
    </button>
  );
  return (
    <ContextMenu ref={menu} items={items} onOpenChange={setMenuOpen}>
      <div className="contents">{children(actions)}</div>
    </ContextMenu>
  );
}
