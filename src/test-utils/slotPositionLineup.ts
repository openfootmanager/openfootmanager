import type { SlotPlacement } from "../store/generated/SlotPlacement";

/** A 4-4-2's slots, as the backend lists them: the only positions its lineup can name for one. */
export const FOUR_FOUR_TWO = [
  "Goalkeeper",
  "LeftBack",
  "CenterBack",
  "CenterBack",
  "RightBack",
  "LeftMidfielder",
  "CentralMidfielder",
  "CentralMidfielder",
  "RightMidfielder",
  "Striker",
  "Striker",
];

/** The positions of a line, as the backend's lineup lists them for every slot of that line. */
const DEFENCE = ["LeftBack", "CenterBack", "RightBack", "LeftWingBack", "RightWingBack"];
const MIDFIELD = [
  "DefensiveMidfielder",
  "CentralMidfielder",
  "AttackingMidfielder",
  "RightMidfielder",
  "LeftMidfielder",
];
const ATTACK = ["Striker", "LeftWinger", "RightWinger"];

/** What a slot of each own position may become (its whole line), as the backend's lineup lists it. */
const LINES: Record<string, string[]> = {
  Goalkeeper: ["Goalkeeper"],
  LeftBack: DEFENCE,
  CenterBack: DEFENCE,
  RightBack: DEFENCE,
  LeftMidfielder: MIDFIELD,
  CentralMidfielder: MIDFIELD,
  RightMidfielder: MIDFIELD,
  Striker: ATTACK,
};

/**
 * The backend's lineup for the club's saved eleven in a 4-4-2, with the slots as the manager has
 * them (the formation's own until one is moved): each slot lists what its OWN position's line may
 * become, a moved slot included, and a slot's position is the moved one.
 */
export const lineupOf = (
  ids: string[],
  slots: readonly string[] = FOUR_FOUR_TWO,
  placements: readonly (SlotPlacement | null)[] = slots.map(() => null),
) => ({
  formation: "4-4-2",
  eleven: ids.map((player_id, slot) => ({
    position: slots[slot],
    player_id,
    role: "Standard",
    familiarity: "natural",
    can_become: LINES[FOUR_FOUR_TWO[slot]],
  })),
  slot_positions: [...slots],
  slot_placements: [...placements],
  substitutes: [],
  reserves: [],
});
