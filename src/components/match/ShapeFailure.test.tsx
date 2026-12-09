import { render, screen } from "@testing-library/react";
import { beforeAll, describe, expect, it, vi } from "vitest";

import { i18nReady } from "../../i18n";
import { ShapeFailure } from "./ShapeFailure";

vi.mock("react-i18next", () => ({
  initReactI18next: { type: "3rdParty", init: () => undefined },
  useTranslation: () => ({
    t: (key: string, options?: Record<string, unknown>) =>
      options ? `${key} ${JSON.stringify(options)}` : key,
  }),
}));

beforeAll(async () => {
  await i18nReady;
});

describe("ShapeFailure", () => {
  /**
   * Given the engine refused a change with a translation key
   * When the failure is drawn
   * Then an alert says the change was not made and gives the reason in words.
   */
  it("says the change was not made, and why", () => {
    render(<ShapeFailure failure="be.error.noActiveLiveMatch" />);

    const alert = screen.getByRole("alert");
    expect(alert).toHaveTextContent("match.shapeNotChanged");
    expect(alert).toHaveTextContent(/reason/);
    expect(alert).not.toHaveTextContent("be.error.noActiveLiveMatch");
  });

  /**
   * Given no failure
   * When it is drawn
   * Then nothing is drawn.
   */
  it("draws nothing when nothing failed", () => {
    const { container } = render(<ShapeFailure failure={null} />);

    expect(container).toBeEmptyDOMElement();
  });
});
