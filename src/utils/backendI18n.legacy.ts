import type { MessageAction, MessageData, NewsArticle } from "../store/gameStore";
import RULES_JSON from "./backendI18n.legacyRules.json";

type CaptureKind = "text" | "digits" | "date";
type PatternSegment = { text: string } | { capture: string; kind: CaptureKind };
type PatternRule = {
  pattern: PatternSegment[];
  captures: string[];
  fixed?: Record<string, string>;
};
type ResolveRule = PatternRule & { key: string };

type LegacyRules = {
  delegated_renewals: {
    id_prefix: string;
    subject_key: string;
    body_key: string;
    sender_key: string;
    sender_role_key: string;
    summary: ResolveRule;
    successful: ResolveRule;
    stalled: ResolveRule;
    failed: ResolveRule;
    notes: ResolveRule[];
  };
  takeover_contract_review: {
    id_prefix: string;
    subject: string;
    subject_key: string;
    sender_key: string;
    sender_role_key: string;
    review_action_ids: string[];
    review_action_route: string;
    review_action_key: string;
    ack_action_ids: string[];
    ack_action_key: string;
    variants: ResolveRule[];
  };
  weekly_digest: {
    headline_key: string;
    week_label_param: string;
    week_start_param: string;
    week_label: PatternRule;
    headline: PatternRule;
  };
};

/**
 * Old saved messages and articles the backend wrote before it carried keys (#1388), in one
 * declarative table shared with the Rust MCP resolver (`backend_text/legacy.rs`): the historical
 * English patterns and capture names, and the translation keys they resolve to. Changing a
 * legacy form means changing this file, not two grammars. The wording itself stays in the locale
 * files.
 */
const RULES = RULES_JSON as unknown as LegacyRules;

export type BackendTextResolver = (
  key: string | undefined,
  fallback: string,
  params?: Record<string, string>,
) => string;

type Groups = Record<string, string>;

const REGEX_CACHE = new WeakMap<readonly PatternSegment[], RegExp>();

function escapeRegex(text: string): string {
  return text.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

function segmentRegex(segment: PatternSegment): string {
  if ("text" in segment) {
    return escapeRegex(segment.text);
  }
  const capture =
    segment.kind === "text" ? ".+" : segment.kind === "digits" ? "\\d+" : "\\d{4}-\\d{2}-\\d{2}";
  return `(?<${segment.capture}>${capture})`;
}

function regexFor(pattern: readonly PatternSegment[]): RegExp {
  let regex = REGEX_CACHE.get(pattern);
  if (!regex) {
    regex = new RegExp(`^${pattern.map(segmentRegex).join("")}$`);
    REGEX_CACHE.set(pattern, regex);
  }
  return regex;
}

/** The named captures of `rule` (and its fixed params) when `value` matches its pattern. */
function matchRule(rule: PatternRule, value: string): Groups | undefined {
  const match = regexFor(rule.pattern).exec(value);
  if (!match) {
    return undefined;
  }
  const groups: Groups = { ...rule.fixed };
  for (const name of rule.captures) {
    const captured = match.groups?.[name];
    if (captured !== undefined) {
      groups[name] = captured;
    }
  }
  return groups;
}

function ruleParams(rule: PatternRule, groups: Groups, overrides?: Record<string, string>): Groups {
  const params: Groups = { ...rule.fixed };
  for (const name of rule.captures) {
    const value = overrides?.[name] ?? groups[name];
    if (value !== undefined) {
      params[name] = value;
    }
  }
  return params;
}

function resolveRule(
  rule: ResolveRule,
  fallback: string,
  resolve: BackendTextResolver,
  groups: Groups,
  overrides?: Record<string, string>,
): string {
  return resolve(rule.key, fallback, ruleParams(rule, groups, overrides));
}

export function inferLegacyDelegatedRenewalsParams(
  message: MessageData,
): Record<string, string> | undefined {
  const rules = RULES.delegated_renewals;
  if (!message.id.startsWith(rules.id_prefix)) {
    return undefined;
  }

  const summaryLine = message.body
    .split("\n")
    .map((line) => line.trim())
    .find((line) => line.length > 0);

  if (!summaryLine) {
    return undefined;
  }
  const groups = matchRule(rules.summary, summaryLine);
  return groups ? ruleParams(rules.summary, groups) : undefined;
}

function resolveLegacyDelegatedRenewalsDetail(
  detail: string,
  resolve: BackendTextResolver,
): string {
  for (const rule of RULES.delegated_renewals.notes) {
    const groups = matchRule(rule, detail);
    if (groups) {
      return resolveRule(rule, detail, resolve, groups);
    }
  }
  return detail;
}

function resolveLegacyDelegatedRenewalsBody(body: string, resolve: BackendTextResolver): string {
  const rules = RULES.delegated_renewals;
  return body
    .split("\n")
    .map((line) => {
      const trimmed = line.trim();
      if (trimmed.length === 0) {
        return line;
      }

      const summary = matchRule(rules.summary, trimmed);
      if (summary) {
        return resolveRule(rules.summary, trimmed, resolve, summary);
      }

      const success = matchRule(rules.successful, trimmed);
      if (success) {
        return resolveRule(rules.successful, trimmed, resolve, success);
      }

      for (const rule of [rules.stalled, rules.failed]) {
        const groups = matchRule(rule, trimmed);
        if (groups) {
          const detail = resolveLegacyDelegatedRenewalsDetail(groups.detail, resolve);
          return resolveRule(rule, trimmed, resolve, groups, { detail });
        }
      }

      return line;
    })
    .join("\n");
}

export function resolveLegacyDelegatedRenewalsMessage(
  message: MessageData,
  resolve: BackendTextResolver,
  params?: Record<string, string>,
): MessageData {
  const rules = RULES.delegated_renewals;
  if (!message.id.startsWith(rules.id_prefix)) {
    return message;
  }

  if (message.subject_key || message.body_key || message.sender_key || message.sender_role_key) {
    return message;
  }

  const sender = resolve(rules.sender_key, message.sender);
  const senderRole = resolve(rules.sender_role_key, message.sender_role);
  if (message.context?.delegated_renewal_report?.cases?.length) {
    return {
      ...message,
      subject: resolve(rules.subject_key, message.subject, params),
      body: resolve(rules.body_key, message.body, params),
      sender,
      sender_role: senderRole,
    };
  }

  return {
    ...message,
    subject: resolve(rules.subject_key, message.subject, params),
    body: resolveLegacyDelegatedRenewalsBody(message.body, resolve),
    sender,
    sender_role: senderRole,
  };
}

function inferLegacyTakeoverContractReviewVariant(
  message: MessageData,
): { rule: ResolveRule; groups: Groups } | undefined {
  const rules = RULES.takeover_contract_review;
  if (!message.id.startsWith(rules.id_prefix) && message.subject !== rules.subject) {
    return undefined;
  }

  const body = message.body.replace(/\r\n/g, "\n");
  for (const rule of rules.variants) {
    const groups = matchRule(rule, body);
    if (groups) {
      return { rule, groups };
    }
  }
  return undefined;
}

function isLegacyTakeoverReviewAction(action: MessageAction): boolean {
  const rules = RULES.takeover_contract_review;
  if (rules.review_action_ids.includes(action.id)) {
    return true;
  }
  if (typeof action.action_type !== "object" || !("NavigateTo" in action.action_type)) {
    return false;
  }
  return action.action_type.NavigateTo.route === rules.review_action_route;
}

function isLegacyTakeoverAcknowledgeAction(action: MessageAction): boolean {
  const rules = RULES.takeover_contract_review;
  return rules.ack_action_ids.includes(action.id) || action.action_type === "Acknowledge";
}

export function resolveLegacyTakeoverContractReviewMessage(
  message: MessageData,
  resolve: BackendTextResolver,
): MessageData {
  if (message.subject_key || message.body_key || message.sender_key || message.sender_role_key) {
    return message;
  }

  const variant = inferLegacyTakeoverContractReviewVariant(message);
  if (!variant) {
    return message;
  }

  const rules = RULES.takeover_contract_review;
  const params = ruleParams(variant.rule, variant.groups);
  return {
    ...message,
    subject: resolve(rules.subject_key, message.subject, params),
    body: resolve(variant.rule.key, message.body, params),
    sender: resolve(rules.sender_key, message.sender),
    sender_role: resolve(rules.sender_role_key, message.sender_role),
    actions: message.actions.map((action) => {
      if (action.label_key) {
        return action;
      }
      if (isLegacyTakeoverReviewAction(action)) {
        return {
          ...action,
          label: resolve(rules.review_action_key, action.label, params),
        };
      }
      if (isLegacyTakeoverAcknowledgeAction(action)) {
        return {
          ...action,
          label: resolve(rules.ack_action_key, action.label, params),
        };
      }
      return action;
    }),
  };
}

export function normalizeNewsParams(article: NewsArticle): Record<string, string> | undefined {
  const params = article.i18n_params ? { ...article.i18n_params } : {};
  const rules = RULES.weekly_digest;

  if (article.headline_key !== rules.headline_key) {
    return Object.keys(params).length > 0 ? params : article.i18n_params;
  }

  if (!params[rules.week_start_param] && params[rules.week_label_param]) {
    const label = matchRule(rules.week_label, params[rules.week_label_param]);
    if (label?.[rules.week_start_param]) {
      params[rules.week_start_param] = label[rules.week_start_param];
    }
  }

  if (!params[rules.week_start_param]) {
    const headline = matchRule(rules.headline, article.headline);
    if (headline?.[rules.week_start_param]) {
      params[rules.week_start_param] = headline[rules.week_start_param];
    }
  }

  delete params[rules.week_label_param];

  return Object.keys(params).length > 0 ? params : undefined;
}
