import { act, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect } from "vitest";

const button = (row: HTMLElement, name: string) => within(row).getByRole("button", { name });

/** Deletes an editor row with key presses alone: Delete, then back from Cancel to the confirmation. */
async function deleteWithKeyboard(name: string, deleteLabel: string) {
  const user = userEvent.setup();
  const row = screen.getByRole("group", { name });
  act(() => button(row, deleteLabel).focus());

  await user.keyboard("{Enter}");
  expect(button(row, "common.cancel")).toHaveFocus();
  await user.tab({ shift: true });
  expect(button(row, "common.confirmDelete")).toHaveFocus();
  await user.keyboard("{Enter}");
}

/** Deletes an editor row with two clicks: Delete, then the confirmation. */
async function deleteWithMouse(name: string, deleteLabel: string) {
  const user = userEvent.setup();
  const row = screen.getByRole("group", { name });
  await user.click(button(row, deleteLabel));
  await user.click(button(row, "common.confirmDelete"));
}

/** The ways to delete a row of an editor list, for `it.each`: the focus afterwards is the same. */
export const WAYS_TO_DELETE = [
  ["keyboard", deleteWithKeyboard],
  ["mouse", deleteWithMouse],
] as const;
