import { act, render, screen } from "@testing-library/react";
import { afterEach, beforeAll, beforeEach, expect, it, vi } from "vitest";
import { changeAppLanguage, i18nReady } from "../../i18n";
import { getMoraleBands } from "../../services/squadService";
import { resetMoraleBandsCache } from "../../hooks/useMoraleBands";
import { MoraleValue, MoraleBar } from "./MoraleValue";

vi.mock("../../services/squadService", () => ({ getMoraleBands: vi.fn() }));

beforeAll(async () => {
  await i18nReady;
});

const request = vi.mocked(getMoraleBands);
const unusual = {
  label_key: "tactics.moraleLevels.veryGood",
  tone: "top",
  high: true,
  low: false,
} as const;
beforeEach(() => {
  resetMoraleBandsCache();
  request.mockReset().mockResolvedValue([unusual]);
});
afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
});

/** Given the server calls zero very good, when a narrow cell renders, then it keeps the number and names its level. */
it("uses the supplied word and tone at zero", async () => {
  const { container } = render(
    <>
      <MoraleValue value={0} />
      <MoraleBar value={0} />
    </>,
  );
  const name = "Morale · 0 · Very Good";
  const cell = await screen.findByRole("img", { name });
  expect(cell).toHaveAttribute("title", name);
  expect(cell.textContent).toBe("0");
  expect(cell).toHaveClass("text-tone-top");
  expect(container.querySelector(".bg-tone-top-solid")).toBeInTheDocument();
  expect(request).toHaveBeenCalledTimes(1);
});

/** Given a loaded level, when the language changes, then its name and word update without another request. */
it("translates the cached level when the language changes", async () => {
  render(<MoraleValue value={0} showWord />);
  const cell = await screen.findByTitle("Morale · 0 · Very Good");
  try {
    await act(async () => {
      await changeAppLanguage("es");
    });
    expect(cell).toHaveAccessibleName("Moral · 0 · Muy buena");
    expect(cell).toHaveAttribute("title", "Moral · 0 · Muy buena");
    expect(cell).toHaveTextContent("Muy buena");
    expect(request).toHaveBeenCalledTimes(1);
  } finally {
    await act(async () => {
      await changeAppLanguage("en");
    });
  }
});

/** Given a requested word, when its row has room, then the row's scaled width controls visibility. */
it("uses the morale container instead of a viewport breakpoint", async () => {
  render(
    <div className="@container/morale">
      <MoraleValue value={0} showWord />
    </div>,
  );
  const word = await screen.findByText("Very Good");
  expect(word).toHaveClass("hidden", "@[12rem]/morale:inline");
  expect(word).not.toHaveClass("lg:inline");
});

/** Given an adjacent label, when reading the score, then the name and tooltip give only the value and level. */
it("leaves the label to the surrounding row", async () => {
  render(<MoraleValue value={0} suffix="%" showWord hasVisibleLabel />);
  const name = "0% · Very Good";
  expect(await screen.findByRole("img", { name })).toHaveAttribute("title", name);
});

/** Given missing morale, when a cell renders, then no level or zero is claimed. */
it("leaves missing morale ungraded", () => {
  const { container } = render(
    <>
      <MoraleValue value={null} />
      <MoraleBar value={null} />
    </>,
  );
  expect(container.textContent).toBe("–");
  expect(screen.queryByRole("img")).toBeNull();
});

/** Given an unavailable table, when it comes back, then a muted value acquires its word without remounting. */
it("keeps a plain number and retries a failed load", async () => {
  vi.useFakeTimers();
  vi.spyOn(console, "error").mockImplementation(() => {});
  request.mockRejectedValueOnce(new Error("offline"));
  const { container } = render(
    <>
      <MoraleValue value={0} showWord />
      <MoraleBar value={0} />
    </>,
  );
  await act(async () => {
    await vi.advanceTimersByTimeAsync(999);
  });
  expect(screen.getByRole("img")).toHaveAccessibleName("Morale · 0");
  expect(container.querySelector(".bg-fg-subtle")).toBeInTheDocument();
  await act(async () => {
    await vi.advanceTimersByTimeAsync(1);
  });
  expect(screen.getByText("Very Good")).toBeInTheDocument();
  expect(request).toHaveBeenCalledTimes(2);
});
