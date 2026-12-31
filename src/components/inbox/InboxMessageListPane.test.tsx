import { render, screen } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import InboxMessageListPane from "./InboxMessageListPane";

vi.mock("react-i18next", () => ({
  initReactI18next: { type: "3rdParty", init: () => undefined },
  useTranslation: () => ({ t: (key: string) => key, i18n: { language: "en" } }),
}));

/** Given two read messages, when one is open, then only its subject and row say so. */
it("marks the open message independently of its read state", () => {
  render(
    <InboxMessageListPane
      bulkSelectionEnabled={false}
      filteredMessages={["Contract", "Injury"].map((subject) => ({
        id: subject,
        subject,
        body: "",
        date: "2025-01-01",
        sender: "Manager",
        sender_role: "Manager",
        read: true,
        category: "System",
        priority: "Normal",
        actions: [],
        context: { team_id: null, player_id: null, fixture_id: null, match_result: null },
      }))}
      hasSelectedMessage
      language="en"
      selectedMessageId="Injury"
      selectedMessageIds={[]}
      onSelectMessage={vi.fn()}
      onToggleMessageSelection={vi.fn()}
      onRequestDeleteMessage={vi.fn()}
      onRequestMarkMessageRead={vi.fn()}
    />,
  );
  const open = screen.getByRole("button", { name: "Injury", current: true });
  const other = screen.getByRole("button", { name: "Contract", current: false });
  expect(open.closest("article")).toHaveClass("forced-colors:outline-2");
  expect(other.closest("article")).not.toHaveClass("forced-colors:outline-2");
});
