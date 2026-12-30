import { act, render, screen } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import { previewParticipantCount } from "../../../services/packageEditorService";
import { CompetitionPreviewCard } from "./CompetitionPreviewCard";
import { emptyCompetition } from "./helpers";
import type { CompetitionDef } from "./types";

vi.mock("../../../services/packageEditorService", () => ({ previewParticipantCount: vi.fn() }));
vi.mock("react-i18next", () => ({ useTranslation: () => ({ t: (key: string) => key }) }));

/** Given overlapping edits, when the old count arrives last, then the preview
 * keeps the current resolved count, even when the selector asks for more. */
it("displays only the latest resolved participant count", async () => {
  let release!: (count: number) => void;
  vi.mocked(previewParticipantCount)
    .mockReturnValueOnce(
      new Promise<number>((resolve) => {
        release = resolve;
      }),
    )
    .mockResolvedValueOnce(0);
  const field = {
    packageType: "database",
    teams: [],
    competitions: [],
    countries: [],
    confederations: [],
  };
  function card(count: number) {
    const competition: CompetitionDef = {
      ...emptyCompetition(),
      priority: 3,
      participants: { selector: { kind: "topByReputation", country: "ENG", count } },
    };
    return <CompetitionPreviewCard competition={competition} field={field} logoDataUrl={null} />;
  }
  const { rerender } = render(card(12));
  const status = screen.getByRole("status");
  expect(status).toBeEmptyDOMElement();
  rerender(card(16));
  await screen.findByText("0");
  await act(async () => release(7));
  expect(status).toHaveTextContent("0");
  expect(screen.queryByText("16")).toBeNull();
});
