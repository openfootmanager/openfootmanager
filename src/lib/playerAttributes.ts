import type { PlayerData } from "../store/gameStore";

export type PlayerAttribute = keyof PlayerData["attributes"];

const GROUP_LABEL_KEY = {
  physical: "common.attrGroups.physical",
  technical: "common.attrGroups.technical",
  mental: "common.attrGroups.mental",
  goalkeeper: "common.attrGroups.goalkeeper",
};

export type AttributeGroupKey = keyof typeof GROUP_LABEL_KEY;

// Each attribute must have one group. Insertion order sets its place within the group.
const ATTRIBUTE_META = {
  pace: "physical",
  stamina: "physical",
  strength: "physical",
  agility: "physical",
  // Aerial applies to outfield header duels as well as goalkeeper claims.
  aerial: "physical",

  passing: "technical",
  shooting: "technical",
  tackling: "technical",
  dribbling: "technical",
  defending: "technical",

  positioning: "mental",
  vision: "mental",
  decisions: "mental",
  composure: "mental",
  aggression: "mental",
  teamwork: "mental",
  leadership: "mental",

  handling: "goalkeeper",
  reflexes: "goalkeeper",
} as const satisfies Record<PlayerAttribute, AttributeGroupKey>;

const keys = Object.keys(ATTRIBUTE_META) as PlayerAttribute[];

export function attributeGroup(group: AttributeGroupKey) {
  return {
    labelKey: GROUP_LABEL_KEY[group],
    attrs: keys.filter((key) => ATTRIBUTE_META[key] === group),
  };
}

export const ATTRIBUTE_GROUPS = (Object.keys(GROUP_LABEL_KEY) as AttributeGroupKey[]).map(
  attributeGroup,
);

const ATTRIBUTES: readonly PlayerAttribute[] = ATTRIBUTE_GROUPS.flatMap(({ attrs }) => attrs);

/** The attributes among `names`, once each and in the screens' order; an unknown one is left out. */
export function knownAttributes(names: readonly string[]): PlayerAttribute[] {
  return ATTRIBUTES.filter((attribute) => names.includes(attribute));
}

const SHORT_NAME_LETTERS = 3;

/**
 * An attribute's name cut for a narrow column header: its first three letters. Where another
 * attribute, or a header beside it, starts with the same ones, its last word is cut
 * instead ("Gioco aereo", beside "Gioco di squadra"), and then as many letters as tell them apart.
 */
function shortAttributeName(name: string, otherNames: string[]): string {
  const lastWordOf = (name: string) => name.slice(name.lastIndexOf(" ") + 1);
  const others = otherNames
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

/** Include unselected attributes so adding a column never renames another one. */
export function attributeHeaders(t: (key: string) => string, taken: readonly string[] = []) {
  const names = ATTRIBUTES.map((key) => t(`common.attributes.${key}`));
  return Object.fromEntries(
    ATTRIBUTES.map((key, index) => {
      const others = names.filter((_, other) => other !== index);
      const header = shortAttributeName(names[index], [...others, ...taken]);
      return [key, { header, headerLabel: names[index] }];
    }),
  ) as Record<PlayerAttribute, { header: string; headerLabel: string }>;
}
