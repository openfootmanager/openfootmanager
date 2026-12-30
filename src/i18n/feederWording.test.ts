import { expect, it } from "vitest";

import cs from "./locales/cs.json";
import de from "./locales/de.json";
import id from "./locales/id.json";
import tr from "./locales/tr.json";
import zhCN from "./locales/zh-CN.json";

/** Given a place leading down a division, when the overlap error is shown,
 * then it must also make sense for a relegated club. */
it.each([
  ["cs", cs.be.error.competitionDef.overlappingFeeders, /postupem/i],
  ["de", de.be.error.competitionDef.overlappingFeeders, /Aufstieg/i],
  ["id", id.be.error.competitionDef.overlappingFeeders, /promosi/i],
  ["tr", tr.be.error.competitionDef.overlappingFeeders, /yükselme/i],
  ["zh-CN", zhCN.be.error.competitionDef.overlappingFeeders, /升入/],
] as const)("%s describes feeder overlap in either direction", (_, copy, promotion) => {
  expect(copy).not.toMatch(promotion);
});
