import { render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { TraitBadge } from "./TraitBadge";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, params?: Record<string, string>) => {
      if (key === "common.potentialTier") return `Potencial de categoría ${params?.tier}`;
      const translations: Record<string, string> = {
        "traits.Speedster.label": "Velocista",
        "traits.Speedster.desc": "Explosivo",
        "traits.HotHead.label": "Temperamental",
        "traits.HotHead.desc": "Juega al límite",
        "traits.Wonderkid.label": "Joya",
        "traits.Wonderkid.desc": "Talento especial",
        "common.attributes.pace": "Ritmo",
        "common.attributes.aggression": "Agresividad",
        "common.attributes.composure": "Compostura",
        "youthAcademy.age": "Edad",
        "youthAcademy.growth": "Crecimiento",
      };

      return translations[key] ?? key;
    },
  }),
}));

describe("TraitBadge", () => {
  it("uses translated labels for minimum-threshold requirements in the tooltip", () => {
    render(<TraitBadge trait="Speedster" />);

    expect(screen.getByLabelText("Explosivo | Ritmo 85+")).toBeInTheDocument();
  });

  it("uses numeric operators instead of embedded English phrases", () => {
    render(<TraitBadge trait="HotHead" />);

    expect(
      screen.getByLabelText("Juega al límite | Agresividad 85+, Compostura < 50"),
    ).toBeInTheDocument();
  });

  /**
   * Given the backend's wonderkid rule: 20 or younger, a potential in tier S, and 14 or more above
   *       the rating the player has now
   * When the badge explains itself
   * Then it names those three, the potential as a tier and not as a number nobody has to reach
   */
  it("states what really makes a wonderkid", () => {
    render(<TraitBadge trait="Wonderkid" />);

    expect(
      screen.getByLabelText(
        "Talento especial | Edad <= 20, Potencial de categoría S, Crecimiento 14+",
      ),
    ).toBeInTheDocument();
  });
});
