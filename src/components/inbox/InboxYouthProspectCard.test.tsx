import type { ComponentProps } from "react";
import type { MessageData } from "../../store/gameStore";
import { render, screen, within } from "@testing-library/react";
import { createInstance } from "i18next";
import { describe, expect, it, vi } from "vitest";

import en from "../../i18n/locales/en.json";
import { formatVal } from "../../lib/helpers";
import type { PotentialOpinion } from "../../store/generated/PotentialOpinion";
import { createPlayer } from "../../test-utils/factories";
import InboxYouthProspectCard from "./InboxYouthProspectCard";

const translations = createInstance();
await translations.init({
  lng: "en",
  resources: { en: { translation: en } },
  interpolation: { escapeValue: false },
});
const t = translations.t.bind(translations);
// The trait badges translate through react-i18next themselves: route them to the same English.
vi.mock("react-i18next", async (importOriginal) => ({
  ...(await importOriginal<typeof import("react-i18next")>()),
  useTranslation: () => ({ t, i18n: translations }),
}));

// Rated 63, truly potential 91 and worth 350K: the true numbers no report shows. On 2K a week, the
// wage the club would sign him on.
const prospect = createPlayer({
  id: "prospect-1",
  full_name: "Leo Builder",
  team_id: null,
  ovr: 63,
  potential: 91,
  wage: 2_000,
  market_value: 350_000,
  traits: [],
});

const scoutsOpinion = (wonderkid: boolean): PotentialOpinion => ({
  low: 76,
  high: 84,
  band: "A",
  certainty: "fairly_sure",
  source: { kind: "scout", scout_name: "Ann Scout", scouted_on: "2026-09-01", current: true },
  wonderkid,
});

const renderCard = (
  opinion: PotentialOpinion | null,
  traits: string[] = [],
  extra: Partial<ComponentProps<typeof InboxYouthProspectCard>> = {},
) =>
  render(
    <InboxYouthProspectCard
      prospect={{ ...prospect, traits }}
      age={16}
      opinion={opinion}
      value={{ from: 300_000, to: 500_000 }}
      action={undefined}
      messageId="youth-scout-1"
      currentTeamId="team-1"
      language="en"
      t={t}
      onAction={vi.fn()}
      isActionInFlight={false}
      onScoutPlayerClick={vi.fn()}
      {...extra}
    />,
  );

describe("InboxYouthProspectCard", () => {
  /** Given no proposed wage, when the report opens, then it quotes no price for his services. */
  it("omits a missing wage from the proposed terms", () => {
    renderCard(null, [], { prospect: { ...prospect, wage: null } });

    expect(screen.queryByText(/Wage\/wk/)).not.toBeInTheDocument();
    expect(screen.getByText(/Market Value/)).toBeInTheDocument();
  });

  /** Given no club, when an unsigned prospect appears, then he is not in our academy. */
  it("keeps an unsigned prospect unsigned while unemployed", () => {
    renderCard(null, [], { currentTeamId: null });

    expect(screen.queryByRole("button", { name: t("squad.viewProfile") })).not.toBeInTheDocument();
  });

  /**
   * Given a prospect whose scout, Ann Scout, judged his potential 76-84
   * When his card shows
   * Then it gives her opinion: the range, how sure she is, and her name
   */
  it("shows the scout's opinion of the prospect", () => {
    renderCard(scoutsOpinion(false));

    const opinion = within(screen.getByRole("region", { name: "Scout's opinion" }));
    expect(opinion.getByText("Potential 76–84")).toBeInTheDocument();
    expect(opinion.getByText("Fairly sure")).toBeInTheDocument();
    expect(opinion.getByText(/Scouted by Ann Scout/)).toBeInTheDocument();
  });

  /**
   * Given a prospect rated 63 with a true potential of 91
   * When his card shows
   * Then neither number shows, nor an OVR label: the club has only the scout's opinion
   */
  it("never shows the prospect's rating or true potential", () => {
    renderCard(scoutsOpinion(false));

    expect(screen.queryByText(/\b63\b/)).not.toBeInTheDocument();
    expect(screen.queryByText(/\b91\b/)).not.toBeInTheDocument();
    expect(screen.queryByText(/OVR/)).not.toBeInTheDocument();
  });

  /**
   * Given a prospect on 2K a week, worth 350K, whose value the club may see as 300K to 500K
   * When his card shows
   * Then his wage is the offer's, and his value the range and never the 350K, which with his age
   *      would tell his rating
   */
  it("shows the wage the club would sign him on and his value as a range", () => {
    renderCard(scoutsOpinion(false));

    expect(screen.getByText(/Wage\/wk/)).toBeInTheDocument();
    expect(
      screen.getByText(`Market Value: ${formatVal(300_000)}–${formatVal(500_000)}`),
    ).toBeInTheDocument();
    expect(screen.queryByText(/350/)).not.toBeInTheDocument();
  });

  /**
   * Given a prospect worth 350K, and a backend that has not said what the club may see of it
   * When his card shows
   * Then no value shows at all
   */
  it("shows no value until the backend says what the club may see", () => {
    renderCard(null, [], { value: null });

    expect(screen.queryByText(/Market Value/)).not.toBeInTheDocument();
    expect(screen.queryByText(/350/)).not.toBeInTheDocument();
  });

  /**
   * Given a prospect in a report written before reports carried an opinion
   * When his card shows
   * Then no opinion shows, and the card still names him
   */
  it("shows no opinion for a prospect the report gave none of", () => {
    renderCard(null);

    expect(screen.getByText("Leo Builder")).toBeInTheDocument();
    expect(screen.queryByRole("region", { name: "Scout's opinion" })).not.toBeInTheDocument();
    expect(screen.queryByText(/^Potential /)).not.toBeInTheDocument();
  });

  /**
   * Given a prospect whose own traits hold no Wonderkid tag, and a scout's opinion that calls him
   *       one
   * When his card shows
   * Then the Wonderkid tag shows: it is the club's verdict
   */
  it("tags the prospect a wonderkid when the scout's opinion calls him one", () => {
    renderCard(scoutsOpinion(true));

    expect(screen.getByText("Wonderkid")).toBeInTheDocument();
  });

  /**
   * Given a prospect who carries the Wonderkid tag, and a scout's opinion that does not call him
   *       one
   * When his card shows
   * Then the tag does not show: his own tells his true potential
   */
  it("hides the prospect's own Wonderkid tag when the scout's opinion does not call him one", () => {
    renderCard(scoutsOpinion(false), ["Wonderkid"]);

    expect(screen.queryByText("Wonderkid")).not.toBeInTheDocument();
  });

  /**
   * Given a report's open choice about the prospect (sign, shortlist, discard)
   * When a response is already on its way to the backend
   * Then the choices are disabled, so a second click cannot reach it; they are enabled otherwise.
   */
  it.each([
    [true, false],
    [false, true],
  ])("with a response in flight %s its choices are enabled: %s", (inFlight, enabled) => {
    const action = {
      id: `prospect:${prospect.id}`,
      label: "Choose",
      action_type: {
        ChooseOption: {
          options: [
            { id: "sign", label: "Sign to academy", description: "" },
            { id: "discard", label: "Discard", description: "" },
          ],
        },
      },
      resolved: false,
    } as MessageData["actions"][number];
    renderCard(null, [], { action, isActionInFlight: inFlight });

    const sign = screen.getByRole("button", { name: "Sign to academy" });
    if (enabled) expect(sign).toBeEnabled();
    else expect(sign).toBeDisabled();
    expect(screen.getByRole("button", { name: "Discard" }).hasAttribute("disabled")).toBe(!enabled);
  });
});
