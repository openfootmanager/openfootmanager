import type { PlayerData } from "../store/gameStore";

export type PlayerAttribute = keyof PlayerData["attributes"];

/** A player's attributes as the screens group and order them. */
export const ATTRIBUTE_GROUPS: {
  labelKey: string;
  attrs: PlayerAttribute[];
}[] = [
  {
    labelKey: "common.attrGroups.physical",
    attrs: ["pace", "stamina", "strength", "agility", "aerial"],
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
    attrs: ["handling", "reflexes"],
  },
];

const ATTRIBUTES: readonly PlayerAttribute[] = ATTRIBUTE_GROUPS.flatMap(({ attrs }) => attrs);

/** The attributes among `names`, once each and in the screens' order; an unknown one is left out. */
export function knownAttributes(names: readonly string[]): PlayerAttribute[] {
  return ATTRIBUTES.filter((attribute) => names.includes(attribute));
}

const SHORT_NAME_LETTERS = 3;

/**
 * An attribute's name cut for a narrow column header: its first three letters. Where another
 * attribute, or a header beside it (`taken`), starts with the same ones, its last word is cut
 * instead ("Gioco aereo", beside "Gioco di squadra"), and then as many letters as tell them apart.
 */
export function shortAttributeName(
  attribute: PlayerAttribute,
  t: (key: string) => string,
  taken: readonly string[] = [],
): string {
  const nameOf = (one: PlayerAttribute) => t(`common.attributes.${one}`);
  const lastWordOf = (name: string) => name.slice(name.lastIndexOf(" ") + 1);
  const name = nameOf(attribute);
  const others = [...ATTRIBUTES.filter((other) => other !== attribute).map(nameOf), ...taken]
    .flatMap((other) => [other, lastWordOf(other)])
    .map((other) => other.toLowerCase());
  const isFree = (short: string) => !others.some((other) => other.startsWith(short.toLowerCase()));

  const letters = Array.from(name);
  const first = letters.slice(0, SHORT_NAME_LETTERS).join("");
  const [initial = "", ...rest] = Array.from(lastWordOf(name)).slice(0, SHORT_NAME_LETTERS);
  const last = initial.toUpperCase() + rest.join("");
  const longer = letters.map((_, index) => letters.slice(0, index + 1).join(""));
  return [first, last, ...longer.slice(SHORT_NAME_LETTERS)].find((short) => isFree(short)) ?? name;
}
