import type { PlayerData } from "../store/gameStore";

export type PlayerAttribute = keyof PlayerData["attributes"];

/** A player's attributes as the screens group and order them. */
export const ATTRIBUTE_GROUPS: {
  labelKey: string;
  attrs: PlayerAttribute[];
}[] = [
  {
    labelKey: "common.attrGroups.physical",
    attrs: ["pace", "stamina", "strength", "agility"],
  },
  {
    labelKey: "common.attrGroups.technical",
    attrs: ["passing", "shooting", "tackling", "dribbling", "defending"],
  },
  {
    labelKey: "common.attrGroups.mental",
    attrs: [
      "positioning",
      "vision",
      "decisions",
      "composure",
      "aggression",
      "teamwork",
      "leadership",
    ],
  },
  {
    labelKey: "common.attrGroups.goalkeeper",
    attrs: ["handling", "reflexes", "aerial"],
  },
];

const ATTRIBUTES: readonly PlayerAttribute[] = ATTRIBUTE_GROUPS.flatMap(({ attrs }) => attrs);

/** The attributes among `names`, once each and in the screens' order; an unknown one is left out. */
export function knownAttributes(names: readonly string[]): PlayerAttribute[] {
  return ATTRIBUTES.filter((attribute) => names.includes(attribute));
}
