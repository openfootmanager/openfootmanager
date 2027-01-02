import { act, fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { ConfederationForm } from "./ConfederationForm";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("react-i18next", () => ({ useTranslation: () => ({ t: (key: string) => key }) }));

function Host({ existing = false, visible = true }) {
  const [editing, setEditing] = useState({ id: existing ? "kept" : "", name: "" });
  if (!visible) return null;
  return (
    <ConfederationForm
      editing={editing}
      editingIndex={existing ? 0 : null}
      isBusy={false}
      onBack={vi.fn()}
      onSave={vi.fn()}
      updateField={(key, value) => setEditing((current) => ({ ...current, [key]: value }))}
    />
  );
}

function change(label: string, value: string) {
  fireEvent.change(screen.getByRole("textbox", { name: label }), { target: { value } });
}

/** Given overlapping requests, when a late response arrives, then the newer id wins. */
it("ignores a suggestion for an earlier name", async () => {
  render(<Host />);
  let release!: (id: string) => void;
  const pending = new Promise<string>((resolve) => {
    release = resolve;
  });
  vi.mocked(invoke).mockReturnValueOnce(pending);
  change("worldEditor.confederationName", "Old");
  vi.mocked(invoke).mockResolvedValueOnce("new-name");
  change("worldEditor.confederationName", "New.Name");
  await screen.findByDisplayValue("new-name");
  await act(async () => release("old"));
  expect(screen.getByLabelText("worldEditor.confederationId")).toHaveValue("new-name");
});

/** Given a pending id, when the author types one, then the reply cannot overwrite it. */
it("keeps a manual id after a late suggestion", async () => {
  render(<Host />);
  vi.mocked(invoke).mockResolvedValueOnce("north");
  change("worldEditor.confederationName", "North");
  expect(invoke).toHaveBeenCalledWith("suggest_package_id", { name: "North" });
  change("worldEditor.confederationId", "manual");
  await act(async () => Promise.resolve());
  expect(screen.getByLabelText("worldEditor.confederationId")).toHaveValue("manual");
});

/** Given an existing record, when renamed, then its id stays stable. */
it("preserves an existing id", () => {
  vi.mocked(invoke).mockClear();
  render(<Host existing />);
  change("worldEditor.confederationName", "Another");
  expect(invoke).not.toHaveBeenCalled();
  expect(screen.getByLabelText("worldEditor.confederationId")).toHaveValue("kept");
});

/** Given a lookup in flight, when the author leaves and returns to the draft,
 * then the form recovers its id and ignores the abandoned reply. */
it("resumes a pending suggestion when a draft reopens", async () => {
  let release!: (id: string) => void;
  const pending = new Promise<string>((resolve) => {
    release = resolve;
  });
  vi.mocked(invoke).mockReturnValueOnce(pending).mockResolvedValueOnce("draft");
  const { rerender } = render(<Host />);
  change("worldEditor.confederationName", "Draft");
  rerender(<Host visible={false} />);
  rerender(<Host />);
  await screen.findByDisplayValue("draft");
  await act(async () => release("abandoned"));
  expect(screen.getByLabelText("worldEditor.confederationId")).toHaveValue("draft");
});

/** Given an empty suggestion, when another name is pending, then the same
 * alert stays mounted until a usable answer arrives or the name is cleared. */
it("keeps a single alert across empty suggestions", async () => {
  render(<Host />);
  const name = "worldEditor.confederationName";
  vi.mocked(invoke).mockResolvedValueOnce("").mockResolvedValueOnce("").mockResolvedValueOnce("a");
  change(name, "東");
  const alert = await screen.findByRole("alert");
  change(name, "東京");
  expect(screen.getByRole("alert")).toBe(alert);
  await act(async () => Promise.resolve());
  expect(screen.getByRole("alert")).toBe(alert);
  change(name, "東京 A");
  await screen.findByDisplayValue("a");
  expect(screen.queryByRole("alert")).toBeNull();
  vi.mocked(invoke).mockResolvedValueOnce("");
  change(name, "東京");
  await screen.findByRole("alert");
  change(name, "");
  expect(screen.queryByRole("alert")).toBeNull();
});

/** Given a failed lookup, when the author enters an id manually, then the alert clears. */
it("reports a failed suggestion until the author supplies an id", async () => {
  render(<Host />);
  vi.mocked(invoke).mockRejectedValueOnce(new Error("Connection closed"));
  change("worldEditor.confederationName", "Example");
  expect(await screen.findByRole("alert")).toHaveTextContent("worldEditor.idSuggestionFailed");
  change("worldEditor.confederationId", "example");
  expect(screen.queryByRole("alert")).not.toBeInTheDocument();
});
