import { act, fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useState } from "react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { getNationCodes } from "../../services/nationsService";
import CreateManagerNationalityField, {
  resetCountryResourcesCache,
} from "./CreateManagerNationalityField";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key, i18n: { language: "en" } }),
}));
vi.mock("../../services/nationsService", () => ({ getNationCodes: vi.fn() }));

const LABEL = "createManager.countryOfOrigin";
const clearError = vi.fn();
const submit = vi.fn();

/** The field as the career form holds it: the form keeps the country and follows it with a button. */
function CareerForm({ initial, error }: { initial: string; error?: string }) {
  const [nationality, setNationality] = useState(initial);
  return (
    <form
      onSubmit={(event) => {
        event.preventDefault();
        submit();
      }}
    >
      <CreateManagerNationalityField
        nationality={nationality}
        error={error}
        locale="en"
        onChange={setNationality}
        onClearError={clearError}
      />
      <button type="submit">Next step</button>
    </form>
  );
}

const field = () => screen.getByRole("button", { name: new RegExp(`^${LABEL}`) });
const search = () => screen.findByRole("combobox", { name: LABEL });
const list = () => screen.queryByRole("listbox", { name: LABEL });

/** Opens the list with the keyboard alone and waits for its countries. */
async function openWithKeyboard(initial = "", error?: string) {
  const user = userEvent.setup();
  render(<CareerForm initial={initial} error={error} />);
  await user.tab();
  expect(field()).toHaveFocus();
  await user.keyboard("{Enter}");
  expect(await search()).toHaveFocus();
  return user;
}

beforeEach(() => {
  clearError.mockReset();
  submit.mockReset();
  resetCountryResourcesCache();
  vi.mocked(getNationCodes).mockReset();
  vi.mocked(getNationCodes).mockResolvedValue(["AR", "AT", "BR", "ES"]);
});

describe("the nationality list with the keyboard", () => {
  /**
   * Given the open nationality list
   * When the player moves to a country and presses Enter
   * Then that country is chosen, the list closes, the field has the focus again and the form stays
   */
  it("chooses the country the arrows are on with Enter", async () => {
    const user = await openWithKeyboard();

    await user.keyboard("{ArrowDown}{ArrowDown}");
    expect(await search()).toHaveAttribute(
      "aria-activedescendant",
      screen.getByRole("option", { name: "Brazil" }).id,
    );
    await user.keyboard("{Enter}");

    expect(field()).toHaveAccessibleName(/Brazil$/);
    expect(list()).not.toBeInTheDocument();
    expect(field()).toHaveFocus();
    expect(clearError).toHaveBeenCalledTimes(1);
    expect(submit).not.toHaveBeenCalled();
  });

  /**
   * Given the open list with Spain chosen and another country active
   * When the player presses Escape
   * Then the list closes, Spain stays chosen and the field has the focus again
   */
  it("leaves the list with Escape and changes nothing", async () => {
    const user = await openWithKeyboard("ES");

    await user.keyboard("{ArrowDown}{Escape}");

    expect(list()).not.toBeInTheDocument();
    expect(field()).toHaveAccessibleName(/Spain$/);
    expect(field()).toHaveFocus();
    expect(clearError).not.toHaveBeenCalled();
  });

  /**
   * Given an active country further down the list
   * When the player types a name
   * Then the first country that matches is the active one, and Enter chooses it
   */
  it("starts again from the first match when the player types", async () => {
    const user = await openWithKeyboard();

    await user.keyboard("{ArrowDown}{ArrowDown}{ArrowDown}");
    await user.keyboard("a");
    await user.keyboard("{Enter}");

    expect(field()).toHaveAccessibleName(/Argentina$/);
  });

  /**
   * Given a search that no country matches
   * When the player presses Enter
   * Then the career form isn't sent and the list stays open
   */
  it("does not send the form with Enter when no country matches", async () => {
    const user = await openWithKeyboard();

    await user.keyboard("zzz{Enter}");

    expect(screen.getByText("menu.noResults")).toBeInTheDocument();
    expect(submit).not.toHaveBeenCalled();
    expect(await search()).toHaveFocus();
  });

  /**
   * Given text being composed in the search field, as in Chinese
   * When Enter confirms it, marked by isComposing or by the older keyCode 229
   * Then the key is left to the input method and no country is chosen
   */
  it("leaves Enter to the input method while text is composed", async () => {
    await openWithKeyboard();
    const searchField = await search();

    // fireEvent answers false when a handler prevented the key's default.
    expect(fireEvent.keyDown(searchField, { key: "Enter", isComposing: true })).toBe(true);
    expect(fireEvent.keyDown(searchField, { key: "Enter", keyCode: 229 })).toBe(true);

    expect(list()).toBeInTheDocument();
  });

  /**
   * Given the open list
   * When the player presses Tab
   * Then the focus goes to the next control and the list doesn't stay over the form
   */
  it("closes the list when Tab leaves it", async () => {
    const user = await openWithKeyboard();

    await user.tab();

    expect(screen.getByRole("button", { name: "Next step" })).toHaveFocus();
    expect(list()).not.toBeInTheDocument();
  });

  /**
   * Given a list that is still waiting for its countries
   * When the player presses Escape
   * Then it closes, and the countries that arrive later don't open it again
   */
  it("closes with Escape while the countries load", async () => {
    let answer: (codes: string[]) => void = () => {};
    vi.mocked(getNationCodes).mockReturnValue(
      new Promise((resolve) => {
        answer = resolve;
      }),
    );
    const user = userEvent.setup();
    render(<CareerForm initial="" />);
    await user.tab();
    await user.keyboard("{Enter}");
    expect(field()).toHaveAttribute("aria-expanded", "true");

    await user.keyboard("{Escape}");
    await act(async () => answer(["BR"]));

    expect(field()).toHaveAttribute("aria-expanded", "false");
    expect(field()).toHaveFocus();
    expect(list()).not.toBeInTheDocument();
  });
});

describe("the nationality field", () => {
  /**
   * Given a career form sent without a country
   * When a screen reader reads the field
   * Then it says the field's label, and the error as its description
   */
  it("is named by its label and described by its error", () => {
    render(<CareerForm initial="" error="Choose a country" />);

    expect(field()).toHaveAccessibleName(`${LABEL} createManager.selectCountry`);
    expect(field()).toHaveAccessibleDescription("Choose a country");
  });

  /**
   * Given the field
   * When the player opens it and presses a country with the mouse
   * Then that country is chosen and the list closes
   */
  it("still chooses a country with the mouse", async () => {
    const user = userEvent.setup();
    render(<CareerForm initial="" />);

    await user.click(field());
    await user.click(await screen.findByRole("option", { name: "Austria" }));

    expect(field()).toHaveAccessibleName(/Austria$/);
    expect(list()).not.toBeInTheDocument();
  });
});
