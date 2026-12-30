import i18n from "../i18n";
import { reportIfKeyShaped } from "../i18n/missingKeys";
import { extractErrorMessage } from "./errorText";
import { formatExactMoney, formatPreciseCompact } from "../lib/helpers";
import { formatDate, formatDateTime } from "../lib/dateFormatting";
import { formatOrdinal } from "../lib/ordinal";
import { countryName } from "../lib/countries";
import { storedTeamLabel } from "../lib/team";
import { competitionDisplayName } from "../lib/competitionName";
import type { CompetitionSeasonPhase } from "../store/generated/CompetitionSeasonPhase";
import { useSettingsStore } from "../store/settingsStore";
import type {
  MessageActionOption,
  MessageData,
  MessageAction,
  NewsArticle,
  BoardObjective,
} from "../store/gameStore";
import {
  inferLegacyDelegatedRenewalsParams,
  normalizeNewsParams,
  resolveLegacyTakeoverContractReviewMessage,
  resolveLegacyDelegatedRenewalsMessage,
} from "./backendI18n.legacy";
import {
  inferPlayerEventActionLabelKey,
  inferPlayerEventOptionBaseKey,
} from "./backendI18nPlayerEvents.ts";

/**
 * Resolve a backend i18n key with params, falling back to the raw string.
 */
function resolve(
  key: string | undefined,
  fallback: string,
  params?: Record<string, string>,
): string {
  if (!key) return fallback;
  const resolved = i18n.t(key, params ?? {});
  // i18next returns the key itself if not found — fall back to raw string
  if (resolved === key) return fallback;
  return resolved;
}

/**
 * Whether a string the backend sent is a translation key we have text for. It may as well be plain
 * text (a name, a money figure), so `exists` is asked rather than `t`; a key-shaped string that has
 * no text is a missing key shown raw, and is reported for the dev log and the test gate.
 */
function isTranslationKey(value: string): boolean {
  if (!value.includes(".")) return false;
  if (i18n.exists(value)) return true;
  reportIfKeyShaped(i18n.language, value);
  return false;
}

function parseBackendMessage(message: string): {
  key?: string;
  fallback: string;
  params?: Record<string, string>;
} {
  const trimmed = message.trim();
  const separatorIndex = trimmed.indexOf("?");

  if (separatorIndex === -1) {
    return {
      key: isTranslationKey(trimmed) ? trimmed : undefined,
      fallback: trimmed,
    };
  }

  const key = trimmed.slice(0, separatorIndex);
  const rawParams = trimmed.slice(separatorIndex + 1);

  if (!isTranslationKey(key)) {
    return { fallback: trimmed };
  }

  return {
    key,
    fallback: trimmed,
    params: Object.fromEntries(new URLSearchParams(rawParams).entries()),
  };
}

export function resolveBackendText(
  key: string | undefined,
  fallback: string,
  params?: Record<string, string>,
  mode: "message" | "template" = "message",
): string {
  if (!key) return fallback;
  // A named template can be a single package key. Its values (such as a country) are
  // already localized, so parsing them as backend messages could change their meaning.
  if (mode === "template") return resolve(key, fallback, { ...params, defaultValue: fallback });
  const parsed = parseBackendMessage(key);
  const mergedParams = {
    ...(parsed.params ?? {}),
    ...(params ?? {}),
  };

  const resolvedParams = resolveParamValues(
    Object.keys(mergedParams).length > 0 ? mergedParams : undefined,
  );

  return resolve(parsed.key, fallback, resolvedParams);
}

/**
 * A save's name as the player reads it. A save created by the game stores its name as a
 * translation key plus the manager's name, so it follows the player's language; one the player
 * renamed is plain text and resolves to itself, as does every save written before the key existed.
 */
export function saveDisplayName(name: string): string {
  const parsed = parseBackendMessage(name);
  if (parsed.key !== undefined && SECOND_CAREER_KEYS.has(parsed.key)) {
    return secondCareerName(parsed.key, name, parsed.params ?? {});
  }
  return resolveBackendText(name, name);
}

/** A career copied from the other build as a second career (#583): one key per build. */
const SECOND_CAREER_KEYS = new Set(["be.save.copiedFromNightly", "be.save.copiedFromStable"]);

/**
 * A second career's name: its name in the other build, itself perhaps a key, and when it was last
 * played there, to the second, which tells two copies of a career apart even within one minute.
 */
function secondCareerName(key: string, raw: string, params: Record<string, string>): string {
  return resolve(key, raw, {
    name: saveDisplayName(params.name ?? ""),
    played: formatDateTime(params.played ?? "", i18n.language, true),
  });
}

export function resolveBackendError(error: unknown): string {
  const message = extractErrorMessage(error).trim();
  if (!message) return "";
  const parsed = parseBackendMessage(message);
  if (parsed.key === "be.error.package.invalidEntity" && parsed.params?.suggestion) {
    const issue = i18n.t(parsed.key, parsed.params);
    const hint = i18n.t("be.warning.package.unknownFieldSuggestion", parsed.params);
    return `[${parsed.params.file}] ${issue} ${hint}`;
  }
  return resolve(parsed.key, parsed.fallback, resolveParamValues(parsed.params, "exact"));
}

/** Argument decoding can fail before a command runs. Keep those diagnostics out of player alerts. */
export function resolveCommandError(error: unknown, fallback?: string): string {
  const message = extractErrorMessage(error).trim();
  if (message.startsWith("be.error.")) {
    const translated = resolveBackendError(message);
    if (translated !== message) return translated;
  }
  return fallback ?? i18n.t("errors.title");
}

const BOARD_OBJECTIVE_KEY_PREFIX = "boardObjectives.objective.";

function boardObjectiveFallback(objective: BoardObjective): string {
  if (objective.description === `${BOARD_OBJECTIVE_KEY_PREFIX}WinsMilestone`) {
    return `Milestone: ${objective.target} league wins`;
  }
  switch (objective.objective_type) {
    case "LeaguePosition":
      return `Finish in the top ${objective.target}`;
    case "LeaguePoints":
      return `Reach at least ${objective.target} league points`;
    case "Wins":
      return `Win at least ${objective.target} matches`;
    case "GoalsScored":
      return `Score at least ${objective.target} goals`;
    case "FinancialStability":
      return `Keep wage spending at or below ${objective.target}% of budget`;
    default:
      return objective.description;
  }
}

/**
 * Pre-resolve any param values that are themselves i18n keys (e.g. "common.moods.excellent").
 * A value is treated as a key if it contains a dot and i18next resolves it to something different.
 */
const MONEY_PARAM_KEYS = new Set([
  "amount",
  "budget",
  "buyOption",
  "campaignCost",
  "cost",
  "fee",
  "grossRevenue",
  "incomeSupports",
  "netIncome",
  "previousWageBudget",
  "transferBudgetReduction",
  "wage",
  "wageBudget",
  "weeklyWageBill",
  "weeklyWages",
]);

const COUNTRY_PARAM_KEYS = new Set(["country", "nationality"]);

/**
 * Params the backend sends as a locale-neutral ISO day (`2026-08-01`), for us
 * to render in the player's own locale. The backend cannot do this itself —
 * a month name formatted there would be English whatever language they picked.
 */
const DATE_PARAM_KEYS = new Set(["start", "end"]);

function parseMoneyValue(value: string): { amount: number; compact: boolean } | null {
  const trimmed = value.trim();
  const match = trimmed.match(
    /^(?<sign>-)?(?<symbol>[€£$])?(?<amount>\d[\d,]*(?:\.\d+)?)(?<suffix>[KM])?$/i,
  );

  if (!match?.groups) {
    return null;
  }

  const symbol = match.groups.symbol;
  const sourceExchangeRate = symbol
    ? Object.values(useSettingsStore.getState().supportedCurrencies).find(
        (currency) => currency.symbol === symbol,
      )?.exchange_rate
    : 1;

  if (!sourceExchangeRate) {
    return null;
  }

  const numeric = Number(match.groups.amount.replace(/,/g, ""));
  if (!Number.isFinite(numeric)) {
    return null;
  }

  const scaled =
    match.groups.suffix?.toUpperCase() === "M"
      ? numeric * 1_000_000
      : match.groups.suffix?.toUpperCase() === "K"
        ? numeric * 1_000
        : numeric;
  const signed = match.groups.sign === "-" ? -scaled : scaled;
  const normalizedAmount = Math.round(signed / sourceExchangeRate);

  return {
    amount: normalizedAmount,
    compact: Boolean(match.groups.suffix),
  };
}

/**
 * How a whole-number money param is shown. The lines of the inbox and the news read it in passing,
 * so they get it compact but precise; an error has to say exactly what is short, so it is exact.
 */
type MoneyStyle = "compact" | "exact";

function resolveMoneyParamValue(key: string, value: string, style: MoneyStyle): string {
  if (!MONEY_PARAM_KEYS.has(key)) {
    return value;
  }

  const parsed = parseMoneyValue(value);
  if (!parsed) {
    return value;
  }

  // A string the backend shortened itself (an old saved message: "€1.25M") is read back as the
  // number it says and shown compact to three digits, so it keeps the digits it carries (and is
  // not made to look exact, which it never was).
  if (parsed.compact) {
    return formatPreciseCompact(parsed.amount, "round");
  }
  return style === "exact" ? formatExactMoney(parsed.amount) : formatPreciseCompact(parsed.amount);
}

function resolveCountryParamValue(key: string, value: string): string {
  if (!COUNTRY_PARAM_KEYS.has(key)) {
    return value;
  }

  const locale = i18n.resolvedLanguage || i18n.language || "en";
  const localizedCountry = countryName(value, locale);

  return localizedCountry || value;
}

function resolveDateParamValue(key: string, value: string): string {
  if (!DATE_PARAM_KEYS.has(key)) {
    return value;
  }

  // `formatDate` returns its input unchanged when it cannot parse it, so a
  // param that is not actually a date passes through untouched.
  return formatDate(value, i18n.resolvedLanguage || i18n.language || "en");
}

/**
 * Param names the backend used to send under another name. Messages already saved carry the old
 * name, and the translated text now names the new one, so a saved message is read under both.
 * `annualWages` held the WEEKLY wage bill all along.
 */
const LEGACY_PARAM_NAMES: Record<string, string> = { annualWages: "weeklyWageBill" };

function resolveParamValues(
  params?: Record<string, string>,
  moneyStyle: MoneyStyle = "compact",
): Record<string, string> | undefined {
  if (!params) return params;
  const resolved = { ...params };
  // A finishing place travels as a bare number; the ordinal ("21st", "5.º", "5.") is the
  // language's own form of it, written by the one formatter (`formatOrdinal`), never an English
  // suffix from the backend. Templates that want it say `{{ordinal}}`.
  if (resolved.ordinal === undefined && /^\d+$/.test(resolved.position ?? "")) {
    resolved.ordinal = formatOrdinal(Number(resolved.position), i18n.language, (key, options) =>
      i18n.t(key, options),
    );
  }
  for (const [legacy, current] of Object.entries(LEGACY_PARAM_NAMES)) {
    if (legacy in resolved && !(current in resolved)) {
      resolved[current] = resolved[legacy];
    }
  }
  for (const [key, value] of Object.entries(resolved)) {
    // Keep the competition and template identifiers intact after resolving the display name.
    if (key === "competitionId" || key === "competitionKey") continue;
    // A param may be a key (a position group) or a plain value (a name, a money figure).
    if (isTranslationKey(value)) {
      resolved[key] = i18n.t(value);
      continue;
    }

    resolved[key] = resolveDateParamValue(
      key,
      resolveCountryParamValue(key, resolveMoneyParamValue(key, resolved[key], moneyStyle)),
    );
  }
  return resolved;
}

type TransferRoundupDealParam = {
  player: string;
  fromTeam: string;
  toTeam: string;
  fee: string;
};

type MatchReportScorerParam = {
  player: string;
  minute: string | number;
  team: string;
};

type PressConferenceQuoteParam = {
  key?: string;
  fallback?: string;
  params?: Record<string, string>;
};

type StandingsEntryParam = {
  rank: number;
  team: string;
  points: string | number;
  goal_difference?: string;
  goalDifference?: string;
};

type RoundupResultParam = {
  home: string;
  home_goals?: string | number;
  homeGoals?: string | number;
  away: string;
  away_goals?: string | number;
  awayGoals?: string | number;
};

// Shared by normalizePreseasonDigestParams and normalizeRoundupParams — both parse
// the same resultsData shape but emit a different i18n key per article type.
function resolveResultsData(data: string, resolveKey: string): string | null {
  try {
    const results = JSON.parse(data) as RoundupResultParam[];
    return results
      .map((result) =>
        resolve(
          resolveKey,
          `  ${result.home} ${result.home_goals ?? result.homeGoals ?? ""} - ${result.away_goals ?? result.awayGoals ?? ""} ${result.away}`,
          {
            home: result.home,
            homeGoals: String(result.home_goals ?? result.homeGoals ?? ""),
            away: result.away,
            awayGoals: String(result.away_goals ?? result.awayGoals ?? ""),
          },
        ),
      )
      .join("\n");
  } catch {
    return null;
  }
}

function normalizePreseasonDigestParams(
  article: NewsArticle,
  params?: Record<string, string>,
): Record<string, string> | undefined {
  if (
    article.body_key !== "be.news.preseasonDigest.bodyNoResults" &&
    article.body_key !== "be.news.preseasonDigest.bodyWithResults"
  ) {
    return params;
  }

  if (!params) {
    return params;
  }

  const normalized = { ...params };

  type ListFormatConstructor = new (
    locales?: string | string[],
    options?: {
      style?: "long" | "short" | "narrow";
      type?: "conjunction" | "disjunction" | "unit";
    },
  ) => { format(items: string[]): string };

  const formatTeamList = (teams: string[]): string => {
    const listFormat = (Intl as typeof Intl & { ListFormat?: ListFormatConstructor }).ListFormat;

    if (typeof Intl !== "undefined" && typeof listFormat === "function") {
      return new listFormat(i18n.resolvedLanguage || i18n.language || undefined, {
        style: "long",
        type: "conjunction",
      }).format(teams);
    }

    if (teams.length <= 1) {
      return teams[0] ?? "";
    }

    return `${teams.slice(0, -1).join(", ")} and ${teams[teams.length - 1]}`;
  };

  if (params.resultsData) {
    const resolved = resolveResultsData(params.resultsData, "be.news.preseasonDigest.resultLine");
    if (resolved === null) return params;
    normalized.results = resolved;
  }

  if (params.unbeatenTeamsData) {
    try {
      const teams = JSON.parse(params.unbeatenTeamsData) as string[];
      const teamList = formatTeamList(teams);
      normalized.unbeatenLine =
        teams.length === 0
          ? ""
          : teams.length === 1
            ? resolve(
                "be.news.preseasonDigest.unbeatenLine.one",
                `\n\n${teams[0]} remain unbeaten in preseason.`,
                { team: teams[0] },
              )
            : teams.length === 2
              ? resolve(
                  "be.news.preseasonDigest.unbeatenLine.two",
                  `\n\n${teams[0]} and ${teams[1]} remain unbeaten in preseason.`,
                  { first: teams[0], second: teams[1] },
                )
              : resolve(
                  "be.news.preseasonDigest.unbeatenLine.multiple",
                  `\n\n${teamList} remain unbeaten in preseason.`,
                  { teams: teamList, count: String(teams.length) },
                );
    } catch {
      return params;
    }
  }

  return normalized;
}

function normalizeRoundupParams(
  article: NewsArticle,
  params?: Record<string, string>,
): Record<string, string> | undefined {
  if (article.body_key !== "be.news.roundup.body" || !params) {
    return params;
  }

  const normalized = { ...params };

  if (params.resultsData) {
    const resolved = resolveResultsData(params.resultsData, "be.news.roundup.resultLine");
    if (resolved === null) return params;
    normalized.results = resolved;
  }

  normalized.biggestWinnerLine = params.biggestWinner?.trim()
    ? resolve(
        "be.news.roundup.biggestWinnerLine",
        ` ${params.biggestWinner} recorded the biggest win of the day.`,
        { biggestWinner: params.biggestWinner },
      )
    : "";

  return normalized;
}

function normalizeStandingsParams(
  article: NewsArticle,
  params?: Record<string, string>,
): Record<string, string> | undefined {
  if (article.body_key !== "be.news.standings.body" || !params?.standingsData) {
    return params;
  }

  try {
    const entries = JSON.parse(params.standingsData) as StandingsEntryParam[];
    return {
      ...params,
      standings: entries
        .map((entry) =>
          resolve(
            "be.news.standings.entry",
            `  ${entry.rank}. ${entry.team} — ${entry.points} pts (GD: ${entry.goal_difference ?? entry.goalDifference ?? ""})`,
            {
              rank: String(entry.rank),
              team: entry.team,
              points: String(entry.points),
              goalDifference: String(entry.goal_difference ?? entry.goalDifference ?? ""),
            },
          ),
        )
        .join("\n"),
    };
  } catch {
    return params;
  }
}

/**
 * The name of a generated division as every other screen names it, from the parts a notice or an
 * article carries: its stored English template name, name key, country, edition, tier (a third tier
 * or lower is named by it: "tierDivision" has nothing to say without one) and phase (a split season
 * adds its Apertura / Clausura suffix). Without a key the stored name stands.
 */
function generatedDivisionName(parts: {
  name: string | undefined;
  key: string;
  country: string | undefined;
  season: string | undefined;
  tier: string | undefined;
  phase: string | undefined;
}): string {
  const season = Number(parts.season);
  const tier = Number(parts.tier);
  const phase = parseDivisionPhase(parts.phase);
  return competitionDisplayName(
    {
      name: parts.name,
      name_key: parts.key,
      country_id: parts.country ?? null,
      season: Number.isFinite(season) ? season : undefined,
      division_tier: Number.isInteger(tier) && tier > 0 ? tier : undefined,
      calendar: phase ? { season: { division: { phase } } } : undefined,
    },
    (key, options) => {
      if (key !== parts.key) return i18n.t(key, options);
      return resolveBackendText(
        key,
        parts.name ?? "",
        {
          country: String(options?.country ?? ""),
          year: String(options?.year ?? ""),
          tier: String(options?.tier ?? ""),
        },
        "template",
      );
    },
  );
}

/**
 * A generated competition is stored under an English template name ("Germany Cup"); its
 * report carries the name key, country and season so it reads as every other screen names it.
 */
function normalizeReportCompetitionName(
  article: NewsArticle,
  params?: Record<string, string>,
): Record<string, string> | undefined {
  if (
    (article.body_key !== "be.news.matchReport.reportCompetition.body" &&
      article.body_key !== "be.news.seasonPreview.body" &&
      !article.body_key?.startsWith("be.news.seasonAwards.")) ||
    !params?.competitionKey
  ) {
    return params;
  }

  return {
    ...params,
    competition: generatedDivisionName({
      name: params.competition,
      key: params.competitionKey,
      country: params.competitionCountry,
      season: params.competitionSeason,
      tier: params.competitionTier,
      phase: params.competitionPhase,
    }),
  };
}

/**
 * A season preview names its division. One from a save written before it carried one has no
 * `competition`, and would show the placeholder: it says "The league" instead.
 */
function normalizeSeasonPreviewDivision(
  article: NewsArticle,
  params?: Record<string, string>,
): Record<string, string> | undefined {
  if (article.body_key !== "be.news.seasonPreview.body" || params?.competition) {
    return params;
  }
  return {
    ...params,
    competition: resolve("be.news.seasonPreview.leagueFallback", "The league"),
  };
}

function parseDivisionPhase(value: string | undefined): CompetitionSeasonPhase | undefined {
  return value === "annual" || value === "opening" || value === "closing" ? value : undefined;
}

function normalizeMatchReportParams(
  article: NewsArticle,
  params?: Record<string, string>,
): Record<string, string> | undefined {
  if (
    !article.body_key?.startsWith("be.news.matchReport.body") &&
    article.body_key !== "be.news.matchReport.reportFriendly.body" &&
    article.body_key !== "be.news.matchReport.reportPreseason.body" &&
    article.body_key !== "be.news.matchReport.reportCompetition.body"
  ) {
    return params;
  }

  if (!params?.scorersData) {
    return params;
  }

  try {
    const scorers = JSON.parse(params.scorersData) as MatchReportScorerParam[];

    if (scorers.length === 0) {
      return {
        ...params,
        scorers: "",
        scorersSection: "",
      };
    }

    const scorersText = scorers
      .map((scorer) =>
        resolve(
          "be.news.matchReport.scorer",
          `${scorer.player} (${scorer.minute}', ${scorer.team})`,
          {
            player: scorer.player,
            minute: String(scorer.minute),
            team: scorer.team,
          },
        ),
      )
      .join(", ");

    return {
      ...params,
      scorers: scorersText,
      scorersSection: resolve("be.news.matchReport.scorersSection", `\n\nGoals: ${scorersText}`, {
        scorers: scorersText,
      }),
    };
  } catch {
    return params;
  }
}

function normalizePressConferenceParams(
  article: NewsArticle,
  params?: Record<string, string>,
): Record<string, string> | undefined {
  const isPressConferenceArticle =
    article.headline_key?.startsWith("be.news.pressConference.") ||
    article.body_key?.startsWith("be.news.pressConference.");

  if (!isPressConferenceArticle || !params?.quotesData) {
    return params;
  }

  try {
    const quotes = JSON.parse(params.quotesData) as PressConferenceQuoteParam[];
    const resolvedQuotes = quotes
      .map((quote) => resolve(quote.key, quote.fallback ?? "", resolveParamValues(quote.params)))
      .filter((quote) => quote.length > 0);

    if (resolvedQuotes.length === 0) {
      return params;
    }

    return {
      ...params,
      quote: resolvedQuotes[0],
      quotes: resolvedQuotes.map((quote) => `• "${quote}"`).join("\n"),
    };
  } catch {
    return params;
  }
}

function normalizeTransferRoundupParams(
  article: NewsArticle,
  params?: Record<string, string>,
): Record<string, string> | undefined {
  if (article.body_key !== "be.news.transferRoundup.body" || !params?.dealsData) {
    return params;
  }

  try {
    const deals = JSON.parse(params.dealsData) as TransferRoundupDealParam[];
    return {
      ...params,
      deals: deals
        .map((deal) => {
          const resolvedDeal = {
            ...deal,
            fee: resolveMoneyParamValue("fee", deal.fee, "compact"),
          };

          return resolve(
            "be.news.transferRoundup.dealLine",
            `  ${resolvedDeal.player}: ${resolvedDeal.fromTeam} -> ${resolvedDeal.toTeam} (${resolvedDeal.fee})`,
            resolvedDeal,
          );
        })
        .join("\n"),
    };
  } catch {
    return params;
  }
}

/**
 * A promotion or relegation names the division the club moved to. A generated division is stored
 * under an English template name ("Germany Second Division"); the notice also carries its name key,
 * country and season, so it reads as every other screen names it. Without a key the stored name
 * stands.
 */
function normalizeDivisionName(
  msg: MessageData,
  params?: Record<string, string>,
): Record<string, string> | undefined {
  const isDivisionChange =
    msg.subject_key === "be.msg.promotion.subject" ||
    msg.subject_key === "be.msg.relegation.subject";
  if (!isDivisionChange || !params?.divisionKey) return params;

  return {
    ...params,
    division: generatedDivisionName({
      name: params.division,
      key: params.divisionKey,
      country: params.divisionCountry,
      season: params.divisionSeason,
      tier: params.divisionTier,
      phase: params.divisionPhase,
    }),
  };
}

/**
 * Resolve all translatable fields on a message, returning a copy with resolved strings.
 */
export function resolveMessage(msg: MessageData): MessageData {
  const inferredParams = msg.i18n_params ?? inferLegacyDelegatedRenewalsParams(msg);
  const p = resolveParamValues(normalizeDivisionName(msg, inferredParams));
  const resolved = {
    ...msg,
    i18n_params: inferredParams,
    subject: resolve(msg.subject_key, msg.subject, p),
    body: resolve(msg.body_key, msg.body, p),
    sender: resolve(msg.sender_key, msg.sender, p),
    sender_role: resolve(msg.sender_role_key, msg.sender_role, p),
    actions: msg.actions.map((action) => resolveActionWithResolvedParams(action, msg.id, p)),
  };

  return resolveLegacyTakeoverContractReviewMessage(
    resolveLegacyDelegatedRenewalsMessage(resolved, resolveBackendText, p),
    resolveBackendText,
  );
}

/**
 * Resolve the label on a message action.
 */
export function resolveAction(
  action: MessageAction,
  messageId?: string,
  params?: Record<string, string>,
): MessageAction {
  const resolvedParams = resolveParamValues(params);

  return resolveActionWithResolvedParams(action, messageId, resolvedParams);
}

function resolveActionWithResolvedParams(
  action: MessageAction,
  messageId?: string,
  params?: Record<string, string>,
): MessageAction {
  const labelKey = action.label_key ?? inferPlayerEventActionLabelKey(messageId ?? "", action.id);

  if (typeof action.action_type === "object" && "ChooseOption" in action.action_type) {
    return {
      ...action,
      label: resolve(labelKey, action.label, params),
      action_type: {
        ChooseOption: {
          options: action.action_type.ChooseOption.options.map((option) =>
            resolveActionOption(option, messageId, params),
          ),
        },
      },
    };
  }

  return {
    ...action,
    label: resolve(labelKey, action.label, params),
  };
}

function resolveActionOption(
  option: MessageActionOption,
  messageId?: string,
  params?: Record<string, string>,
): MessageActionOption {
  const baseKey = inferPlayerEventOptionBaseKey(messageId ?? "", option.id);
  const labelKey = option.label_key ?? (baseKey ? `${baseKey}.label` : undefined);
  const descriptionKey = option.description_key ?? (baseKey ? `${baseKey}.description` : undefined);

  return {
    ...option,
    label: resolve(labelKey, option.label, params),
    description: resolve(descriptionKey, option.description, params),
  };
}

/**
 * Resolve all translatable fields on a news article, returning a copy with resolved strings.
 */
type ArticleParamNormalizer = (
  article: NewsArticle,
  params?: Record<string, string>,
) => Record<string, string> | undefined;

// Each normalizer reads only from the original i18n_params keys — none consumes
// output written by another normalizer — so array order is currently inconsequential.
/**
 * A season-awards article names its winners' clubs by param. A winner at no club carries the
 * free-agent key (resolved with the other params); an older article carries the English literal, or
 * nothing, so those become the key too.
 */
function normalizeSeasonAwardsParams(
  article: NewsArticle,
  params?: Record<string, string>,
): Record<string, string> | undefined {
  if (!article.body_key?.startsWith("be.news.seasonAwards.") || !params) {
    return params;
  }
  const normalized = { ...params };
  for (const key of ["goldenBootTeam", "potyTeam"]) {
    if (key in normalized) {
      normalized[key] = storedTeamLabel(normalized[key], (teamKey) => teamKey);
    }
  }
  return normalized;
}

const ARTICLE_PARAM_NORMALIZERS: ArticleParamNormalizer[] = [
  normalizeSeasonAwardsParams,
  normalizePreseasonDigestParams,
  normalizeRoundupParams,
  normalizeStandingsParams,
  normalizeMatchReportParams,
  normalizeReportCompetitionName,
  normalizeSeasonPreviewDivision,
  normalizePressConferenceParams,
  normalizeTransferRoundupParams,
];

export function resolveNewsArticle(article: NewsArticle): NewsArticle {
  const p = resolveParamValues(
    ARTICLE_PARAM_NORMALIZERS.reduce<Record<string, string> | undefined>(
      (acc, fn) => fn(article, acc),
      normalizeNewsParams(article),
    ),
  );
  return {
    ...article,
    i18n_params: p,
    headline: resolve(article.headline_key, article.headline, p),
    body: resolve(article.body_key, article.body, p),
    source: resolve(article.source_key, article.source, p),
  };
}

/**
 * Resolve a board objective description from its structured type and target.
 */
export function resolveBoardObjective(objective: BoardObjective): BoardObjective {
  // The backend names the wording when one type reads two ways (a mandate's wins are a
  // milestone, an older save's a demand); otherwise the type picks it.
  const descriptionKey = objective.description.startsWith(BOARD_OBJECTIVE_KEY_PREFIX)
    ? objective.description
    : `${BOARD_OBJECTIVE_KEY_PREFIX}${objective.objective_type}`;
  const params = { target: String(objective.target) };

  return {
    ...objective,
    description: resolve(descriptionKey, boardObjectiveFallback(objective), params),
  };
}
