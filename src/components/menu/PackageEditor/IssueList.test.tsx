import { render, screen } from "@testing-library/react";
import { createInstance } from "i18next";
import { describe, expect, it, vi } from "vitest";

import en from "../../../i18n/locales/en.json";
import tr from "../../../i18n/locales/tr.json";
import { IssueList } from "./IssueList";
import type { PackageIssue } from "./types";

const translations = createInstance();
await translations.init({
  lng: "en",
  resources: { en: { translation: en }, tr: { translation: tr } },
  interpolation: { escapeValue: false },
});

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: translations.t.bind(translations) }),
}));

const countryWarning = {
  code: "be.warning.package.countryWithoutRegion",
  file: "countries/qq.json",
  params: { name: "Qland", code: "QQ" },
};

describe("IssueList", () => {
  /** Given a Turkish suggestion ending in o, when translated, then the question uses a fixed verb. */
  it("keeps the Turkish question particle independent of the suggested field", () => {
    const hint = translations.t("be.warning.package.unknownFieldSuggestion", {
      lng: "tr",
      field: "ot",
      suggestion: "to",
      entities: "1",
    });
    expect(hint).toContain('Demek istediğiniz "to" olabilir mi?');
  });

  /** Given repeated fields, when warnings render, then each shows its own entry count. */
  it("shows affected entries with and without a spelling hint", () => {
    const issues: PackageIssue[] = [
      {
        code: "be.warning.package.unknownField",
        file: "c.json",
        params: { field: "anthem", entities: "300" },
      },
      {
        code: "be.warning.package.unknownFieldSuggestion",
        file: "c.json",
        params: { field: "nmae", suggestion: "name", entities: "1" },
      },
    ];
    render(<IssueList issues={issues} severity="warning" />);

    expect(screen.getByText("2 warning(s)")).toBeInTheDocument();
    expect(screen.getByText(/anthem.*Entries affected: 300/)).toBeInTheDocument();
    expect(screen.getByText(/nmae.*name.*Entries affected: 1/)).toBeInTheDocument();
  });

  /** Given values the game does not know in a club, in many players and in the manifest, when the
   * warnings render, then each shows what was written, what is used and what is accepted. */
  it("shows an unknown value with what is used instead and the accepted values", () => {
    const foot = { field: "footedness", value: "R", used: "Right", accepted: "Left, Right, Both" };
    const issues: PackageIssue[] = [
      {
        code: "be.warning.package.unknownValue",
        file: "teams.json",
        params: {
          field: "kitPattern",
          value: "Checks",
          used: "Solid",
          accepted: "Solid, Stripes",
          id: "alpha-fc",
        },
      },
      {
        code: "be.warning.package.unknownValueGroup",
        file: "players.json",
        params: { ...foot, entities: "11" },
      },
      {
        code: "be.warning.package.unknownPackageType",
        file: "package.json",
        params: { field: "packageType", value: "Patch", accepted: "database, patch, assets" },
      },
    ];
    render(<IssueList issues={issues} severity="warning" />);

    expect(
      screen.getByText(/"Checks".*"kitPattern".*"alpha-fc".*"Solid".*: Solid, Stripes\./),
    ).toBeInTheDocument();
    expect(
      screen.getByText(/"R".*"footedness".*"Right".*: Left, Right, Both\..*: 11\./),
    ).toBeInTheDocument();
    expect(screen.getByText(/"Patch".*: database, patch, assets\./)).toBeInTheDocument();
  });

  /** Given a count on a selector that takes every club of a country, when the warning renders, then
   * it names the competition, the rule and the field that changes nothing. */
  it("shows a selector field its kind ignores", () => {
    const ignored: PackageIssue = {
      code: "be.warning.package.selectorFieldIgnored",
      file: "cup.json",
      params: { id: "cup-a", field: "count", kind: "allInCountry" },
    };
    render(<IssueList issues={[ignored]} severity="warning" />);

    expect(screen.getByText(/"cup-a".*"allInCountry".*"count"/)).toBeInTheDocument();
  });

  /** Given a minimum game version of two numbers, when the issue renders, then it repeats what was
   * written and shows a version that would do. */
  it("shows a game version that cannot be read with one that can", () => {
    const unreadable: PackageIssue = {
      code: "be.error.package.unreadableGameVersion",
      file: "package.json",
      params: { value: "0.3" },
    };
    render(<IssueList issues={[unreadable]} />);

    expect(screen.getByText(/"0\.3".*0\.3\.0/)).toBeInTheDocument();
  });

  // Given a warning from the package (#830)
  // When the list renders it as a warning
  // Then it shows the file and the translated message with its params, under the warnings heading.
  it("shows a warning with its file, message and parameters", () => {
    render(<IssueList issues={[countryWarning]} severity="warning" />);

    expect(screen.getByText(/countries\/qq\.json/)).toBeInTheDocument();
    expect(screen.getByText(/country "Qland" \(QQ\)/)).toBeInTheDocument();
    expect(screen.getByText("1 warning(s)")).toBeInTheDocument();
    expect(screen.queryByText("1 issue(s)")).not.toBeInTheDocument();
  });

  // Given errors
  // When the list renders them (the default)
  // Then the errors heading is used, as before.
  it("keeps the errors heading for errors", () => {
    render(<IssueList issues={[{ ...countryWarning, code: "be.error.package.invalid" }]} />);

    expect(screen.getByText("1 issue(s)")).toBeInTheDocument();
  });

  // Given nothing to report
  // When it renders
  // Then nothing is drawn.
  it("draws nothing for an empty list", () => {
    const { container } = render(<IssueList issues={[]} severity="warning" />);
    expect(container).toBeEmptyDOMElement();
  });
});
