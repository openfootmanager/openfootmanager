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

const SHORT_NAME_LETTERS = 3;

/**
 * An attribute's name cut for a narrow column header: its first three letters, or as many as tell
 * it from the other attributes, and from the headers beside it (`taken`), in the language on screen.
 */
export function shortAttributeName(
  attribute: PlayerAttribute,
  t: (key: string) => string,
  taken: readonly string[] = [],
): string {
  const nameOf = (one: PlayerAttribute) => t(`common.attributes.${one}`);
  const name = nameOf(attribute);
  const others = [...ATTRIBUTES.filter((other) => other !== attribute).map(nameOf), ...taken];
  const letters = Array.from(name);
  for (let length = SHORT_NAME_LETTERS; length < letters.length; length += 1) {
    const short = letters.slice(0, length).join("");
    if (!others.some((other) => other.startsWith(short))) return short;
  }
  return name;
}
