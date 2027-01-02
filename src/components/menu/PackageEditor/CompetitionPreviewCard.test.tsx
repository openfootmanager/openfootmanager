import { act, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { previewParticipantCount } from "../../../services/packageEditorService";
import { CompetitionPreviewCard } from "./CompetitionPreviewCard";
import { emptyCompetition } from "./helpers";
import type { CompetitionDef } from "./types";

vi.mock("../../../services/packageEditorService", () => ({ previewParticipantCount: vi.fn() }));
vi.mock("react-i18next", () => ({ useTranslation: () => ({ t: (key: string) => key }) }));

const request = vi.mocked(previewParticipantCount);
beforeEach(() => {
  vi.useFakeTimers();
  request.mockReset().mockResolvedValue(5);
});
afterEach(() => {
  vi.useRealTimers();
});

function card(
  count: number,
  id = "cup",
  edits: Partial<CompetitionDef> = {},
  index: number | null = 0,
  pending = false,
) {
  const competition: CompetitionDef = {
    ...emptyCompetition(),
    id,
    priority: 3,
    participants: { selector: { kind: "topByReputation", country: "ENG", count } },
    ...edits,
  };
  const field = {
    packageType: "database",
    teams: [],
    competitions:
      index === null
        ? []
        : index === 0
          ? [competition]
          : [{ ...competition, id: "cup" }, competition],
    countries: [],
    confederations: [],
  };
  return (
    <CompetitionPreviewCard
      competition={competition}
      editingIndex={index}
      idPending={pending}
      field={field}
      logoDataUrl={null}
    />
  );
}

async function pause(ms = 300) {
  await act(async () => {
    await vi.advanceTimersByTimeAsync(ms);
  });
}

/** Given rapid edits, when typing pauses, then only the latest draft is requested. */
it("waits until the author pauses before resolving the field", async () => {
  const { rerender } = render(card(1));
  await pause(100);
  rerender(card(12));
  await pause(100);
  expect(request).not.toHaveBeenCalled();
  await pause();
  expect(request).toHaveBeenCalledTimes(1);
  expect(request.mock.calls[0][1].participants.selector?.count).toBe(12);
});

/** Given a resolved draft, when the name and logo change, then no new count is requested. */
it("ignores changes to the competition presentation", async () => {
  const { rerender } = render(card(12));
  await pause();
  rerender(card(12, "cup", { name: "Edited", logo: "logo.png" }));
  await pause();
  expect(request).toHaveBeenCalledTimes(1);
});

/** Given a resolved count, when a new selector gives the same number,
 * then the status remains mounted and its contents never change. */
it("keeps the count visible without announcing the same answer again", async () => {
  const { rerender } = render(card(12));
  await pause();
  const status = screen.getByRole("status");
  const changed = vi.fn();
  const observer = new MutationObserver(changed);
  observer.observe(status, { childList: true, characterData: true, subtree: true });
  rerender(card(16));
  expect(status).toHaveTextContent("5");
  await pause();
  observer.disconnect();
  expect(request).toHaveBeenCalledTimes(2);
  expect(screen.getByRole("status")).toBe(status);
  expect(changed).not.toHaveBeenCalled();
});

/** Given a new draft, when its name triggers an id suggestion, then the count
 * stays visible until the replacement id is checked for ambiguity. */
it("keeps the same status during automatic id changes", async () => {
  const { rerender } = render(card(12, "cup", {}, null));
  await pause();
  const status = screen.getByRole("status");
  rerender(card(12, "", { name: "Edited" }, null, true));
  await pause();
  expect(request).toHaveBeenCalledTimes(1);
  expect(screen.getByRole("status")).toBe(status);
  expect(status).toHaveTextContent("5");
  request.mockResolvedValueOnce(null);
  rerender(card(12, "edited", { name: "Edited" }, null));
  expect(screen.getByRole("status")).toBe(status);
  await pause();
  expect(request).toHaveBeenCalledTimes(2);
  expect(status).toBeEmptyDOMElement();
});

/** Given a renamed draft, when the generated id is unchanged after punctuation
 * is removed, then the previous answer still applies. */
it("does not repeat a lookup for the same suggested id", async () => {
  const { rerender } = render(card(12, "cup", { name: "Cup" }, null));
  await pause();
  rerender(card(12, "", { name: "Cup!" }, null, true));
  rerender(card(12, "cup", { name: "Cup!" }, null));
  await pause();
  expect(request).toHaveBeenCalledTimes(1);
});

/** Given an existing count, when switching competitions, then the new draft starts empty. */
it("never shows a previous competition's count", async () => {
  const { rerender } = render(card(12));
  await pause();
  expect(screen.getByRole("status")).toHaveTextContent("5");
  rerender(card(12, "other", {}, 1));
  expect(screen.getByRole("status")).toBeEmptyDOMElement();
});

/** Given overlapping edits, when the old count arrives last, then the latest answer wins. */
it("displays only the latest resolved participant count", async () => {
  let release!: (count: number) => void;
  request
    .mockReturnValueOnce(
      new Promise<number>((resolve) => {
        release = resolve;
      }),
    )
    .mockResolvedValueOnce(0);
  const { rerender } = render(card(12));
  await pause();
  rerender(card(16));
  await pause();
  await act(async () => release(7));
  expect(screen.getByRole("status")).toHaveTextContent("0");
});
