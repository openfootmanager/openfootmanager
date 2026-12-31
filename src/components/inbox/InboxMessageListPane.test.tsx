import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, it, vi } from "vitest";
import InboxMessageListPane from "./InboxMessageListPane";

vi.mock("react-i18next", () => ({
  initReactI18next: { type: "3rdParty", init: () => undefined },
  useTranslation: () => ({ t: (key: string) => key, i18n: { language: "en" } }),
}));

/** The list with two read messages, the injury one open. */
function renderList(onSelectMessage = vi.fn()) {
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
      onSelectMessage={onSelectMessage}
      onToggleMessageSelection={vi.fn()}
      onRequestDeleteMessage={vi.fn()}
      onRequestMarkMessageRead={vi.fn()}
    />,
  );
  return onSelectMessage;
}

/** Given two read messages, when one is open, then only its subject and row say so. */
it("marks the open message independently of its read state", () => {
  renderList();
  const open = screen.getByRole("button", { name: "Injury", current: true });
  const other = screen.getByRole("button", { name: "Contract", current: false });
  expect(open.closest("article")).toHaveClass("forced-colors:outline-2");
  expect(other.closest("article")).not.toHaveClass("forced-colors:outline-2");
});

/**
 * Given the keyboard focus on a message's subject, inside a row that opens it on a click too
 * When the player presses Enter or Space
 * Then the message opens once, not twice
 */
it.each(["{Enter}", " "])("opens a message once from the keyboard with %j", async (key) => {
  const user = userEvent.setup();
  const onSelectMessage = renderList();
  screen.getByRole("button", { name: "Contract" }).focus();

  await user.keyboard(key);

  expect(onSelectMessage).toHaveBeenCalledExactlyOnceWith("Contract");
});
