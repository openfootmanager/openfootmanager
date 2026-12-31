import {
  attributeGroup,
  type AttributeGroupKey,
  type PlayerAttribute,
} from "../../../lib/playerAttributes";
import type { PlayerData } from "../../../store/gameStore";

export interface AttributeRow {
  key: PlayerAttribute;
  name: string;
  value: number;
}

export interface AttributeColumn {
  label: string;
  attrs: AttributeRow[];
  average: number;
}

/** The columns' order: Technical, Mental, Physical, and Goalkeeping in place of Technical for a keeper. */
const OUTFIELD_COLUMNS: readonly AttributeGroupKey[] = ["technical", "mental", "physical"];
const GOALKEEPER_COLUMNS: readonly AttributeGroupKey[] = ["goalkeeper", "mental", "physical"];

/** His attributes in the profile's columns, each attribute once, with each column's average. */
export function attributeColumns(
  attributes: PlayerData["attributes"],
  isGoalkeeper: boolean,
  translate: (key: string) => string,
): AttributeColumn[] {
  const order = isGoalkeeper ? GOALKEEPER_COLUMNS : OUTFIELD_COLUMNS;
  return order.map((group) => {
    const { labelKey, attrs: keys } = attributeGroup(group);
    const attrs = keys.map((key) => ({
      key,
      name: translate(`common.attributes.${key}`),
      value: attributes[key],
    }));
    const mean = attrs.reduce((sum, attr) => sum + attr.value, 0) / Math.max(1, attrs.length);
    return { label: translate(labelKey), attrs, average: Math.round(mean) };
  });
}
