import { expect, it } from "vitest";

import { LOCALE_FILES, localeValue } from "./i18nTestHelpers";
import type { SupportedLanguageCode } from "./index";

// Key and placeholder parity cannot catch a translation that loses an alternative.
function expectRule(key: string, rules: Record<SupportedLanguageCode, RegExp>) {
  for (const [code, rule] of Object.entries(rules)) {
    expect(localeValue(LOCALE_FILES[code], key), code).toMatch(rule);
  }
}

/** Given partial overlap, when the author reads the error,
 * then both permitted club lists are explained. */
it("requires exactly the same clubs or none in common", () => {
  expectRule("be.error.competitionDef.overlappingFeeders", {
    en: /exactly the same clubs or no club in common/,
    de: /genau dieselben Vereine umfassen oder dürfen keinen Verein gemeinsam haben/,
    cs: /přesně stejné kluby.*nebo.*žádný společný klub/,
    es: /exactamente los mismos clubes o ningún club en común/,
    fr: /exactement les mêmes clubs ou n’avoir aucun club en commun/,
    id: /persis sama atau tidak memiliki satu pun klub yang sama/,
    it: /esattamente gli stessi club o nessun club in comune/,
    pt: /exatamente os mesmos clubes ou nenhum clube em comum/,
    "pt-BR": /exatamente os mesmos clubes ou nenhum clube em comum/,
    ru: /полностью совпадать или не иметь ни одного общего клуба/,
    tr: /tamamen aynı olmalı ya da hiçbir ortak kulüp/,
    "zh-CN": /完全相同.*或.*没有任何共同的俱乐部/,
  });
});

/** Given a blocked return, when the warning is shown,
 * then it covers all clubs, both directions and the affected season. */
it("explains the seasonal halt to promotion and relegation", () => {
  expectRule("be.warning.package.blockedReturn", {
    en: /no club will go up or down between these leagues that season/,
    de: /in dieser Saison kein Verein zwischen diesen Ligen auf oder ab/,
    cs: /v této sezóně mezi těmito ligami žádný klub nepostoupí ani nesestoupí/,
    es: /ningún club ascenderá ni descenderá entre estas ligas esa temporada/,
    fr: /aucun club ne montera ni ne descendra entre ces championnats cette saison-là/,
    id: /tidak ada klub yang akan naik atau turun.*musim itu/,
    it: /nessun club sarà promosso o retrocesso.*quella stagione/,
    pt: /nenhum clube subirá ou descerá.*nessa época/,
    "pt-BR": /nenhum clube subirá ou cairá.*nessa temporada/,
    ru: /в этом сезоне ни один клуб не перейдёт.*с повышением или понижением в классе/,
    tr: /o sezon.*hiçbir kulüp.*yükselemeyecek.*düşmeyecek/,
    "zh-CN": /该赛季.*不会有任何俱乐部升降级/,
  });
});

/** Given a club qualifies through both leagues, when an author reads the warning,
 * then it explains both the higher offer and the registration the club keeps. */
it("explains which place the club takes and where it stays registered", () => {
  expectRule("be.warning.package.sharedClub", {
    en: /higher division.*stays registered in the other league/,
    de: /höheren Spielklasse.*bleibt in der anderen Liga gemeldet/,
    cs: /vyšší soutěži.*zůstane přihlášen v té druhé lize/,
    es: /división superior.*seguirá inscrito en la otra liga/,
    fr: /division supérieure.*restera inscrit dans l’autre championnat/,
    id: /divisi yang lebih tinggi.*tetap terdaftar di liga lainnya/,
    it: /divisione superiore.*resterà iscritto all’altro campionato/,
    pt: /divisão superior.*continuará inscrito na outra liga/,
    "pt-BR": /divisão mais alta.*continuará inscrito na outra liga/,
    ru: /более высоком дивизионе.*останется заявленным в другой лиге/,
    tr: /üst ligdeki.*diğer ligdeki kaydı devam eder/,
    "zh-CN": /级别较高的联赛.*保留在另一项联赛的注册资格/,
  });
});
