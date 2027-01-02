import { fireEvent, render, screen } from "@testing-library/react";
import { expect, it, vi } from "vitest";

import { FALLBACK_LEAGUE_LEGS } from "../../../store/generated/PackageRules";
import { emptyMeta } from "./helpers";
import { MetadataForm } from "./MetadataForm";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key }),
}));

/** Given the legs the game accepts for the league it makes for a package with no competitions
 * When an author opens that choice and takes the last one
 * Then it offers the default and each of them, and the manifest gets the number. */
it("offers every number of legs the fallback league can have", () => {
  const onChange = vi.fn();
  render(<MetadataForm meta={emptyMeta()} onChange={onChange} onAssetError={vi.fn()} />);

  fireEvent.click(screen.getByRole("combobox", { name: "worldEditor.fallbackLeagueLegs" }));
  const options = screen.getAllByRole("option");
  expect(options).toHaveLength(FALLBACK_LEAGUE_LEGS.length + 1);
  fireEvent.click(options[options.length - 1]);

  expect(onChange).toHaveBeenCalledWith(
    expect.objectContaining({
      fallbackLeague: expect.objectContaining({
        legs: FALLBACK_LEAGUE_LEGS[FALLBACK_LEAGUE_LEGS.length - 1],
      }),
    }),
  );
});
