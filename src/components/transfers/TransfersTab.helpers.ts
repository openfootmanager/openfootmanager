import type { LoanOfferData, TransferOfferData } from "../../store/gameStore";
import type { TransferNegotiationFeedbackData } from "../../services/transfersService";
import { formatExactMoney } from "../../lib/helpers";
import { formatWholeMoneyInput } from "../../lib/valueFormatting";
import { resolveBackendError } from "../../utils/backendI18n";

type Translate = (key: string, options?: Record<string, string | number>) => string;

export type LoanPeriodPresetId =
  | "three_months"
  | "january_window"
  | "end_of_season"
  | "twelve_months";

export type LoanPeriodOptionId = LoanPeriodPresetId | "current_offer";

export interface LoanPeriodOption {
  id: LoanPeriodOptionId;
  labelKey: string;
  endDate: string;
  disabled: boolean;
  disabledReasonKey: string | null;
}

const MS_PER_DAY = 24 * 60 * 60 * 1000;
const MIN_LOAN_DAYS = 30;
const MAX_LOAN_DAYS = 370;

/** A fee in the player's chosen currency, as a whole number for the input: the caller converts. */
export function formatTransferFeeInput(fee: number | null | undefined): string {
  if (fee === null || fee === undefined || !Number.isFinite(fee)) {
    return "";
  }

  return formatWholeMoneyInput(fee);
}
/**
 * The bid input's text for an amount already in the player's chosen currency: it counts in
 * millions, and every unit is in the text (794,000 is "0.794", 30,000 is "0.03"). Rounding to a
 * tenth of a million opened a 794,000 player's bid at 800,000 and a 30,000 one at "0.0", which no
 * bid can be made from. The caller converts the stored euros first (`baseMoneyToDisplay`).
 */
export function formatMillionsInput(displayAmount: number | null | undefined): string {
  if (displayAmount === null || displayAmount === undefined || !Number.isFinite(displayAmount)) {
    return "";
  }

  // Six places are the unit; `Number` drops the zeros after them and the float noise.
  return String(Number((displayAmount / 1_000_000).toFixed(6)));
}

/** No bid is anywhere near this: a million million. Past it a typed amount is no amount. */
const MOST_A_BID_CAN_BE = 1_000_000_000_000;

/**
 * The amount in the player's chosen currency that the bid input's text stands for, or null when it
 * is no amount. The amount is checked, not the millions: "1e303" is a finite number of millions
 * and Infinity units. The caller converts it to stored euros (`displayMoneyToBase`).
 */
export function parseMillionsInput(text: string): number | null {
  const amount = Math.round(Number.parseFloat(text) * 1_000_000);
  return Number.isFinite(amount) && Math.abs(amount) <= MOST_A_BID_CAN_BE ? amount : null;
}

/** What one arrow-key press moves the bid by, in the currency the player types: a tenth of a million. */
const BID_ARROW_STEP = 100_000;

/**
 * One arrow-key press on the bid input: the exact amount typed moves by a tenth of a million, never
 * below nothing, and no amount counts as nothing. The input's own step is `any` (it has to accept
 * 0.03 and 0.794), and a browser then steps by 1 (2 becomes 3, 0.03 becomes 1.03).
 */
export function stepMillionsInput(text: string, direction: 1 | -1): string {
  const amount = parseMillionsInput(text) ?? 0;
  return formatMillionsInput(Math.max(0, amount + direction * BID_ARROW_STEP));
}

function parseUtcDate(value: string | null | undefined): Date | null {
  if (!value) {
    return null;
  }

  const parsed = new Date(value);
  if (Number.isNaN(parsed.getTime())) {
    return null;
  }

  return new Date(Date.UTC(parsed.getUTCFullYear(), parsed.getUTCMonth(), parsed.getUTCDate()));
}

function addUtcDays(date: Date, days: number): Date {
  const next = new Date(date);
  next.setUTCDate(next.getUTCDate() + days);
  return next;
}

function formatUtcDate(date: Date): string {
  return date.toISOString().slice(0, 10);
}

function daysBetween(start: Date, end: Date): number {
  return Math.round((end.getTime() - start.getTime()) / MS_PER_DAY);
}

function nextJanuaryWindow(currentDate: Date): Date {
  return new Date(Date.UTC(currentDate.getUTCFullYear() + 1, 0, 1));
}

function nextSeasonEnd(currentDate: Date): Date {
  const seasonEnd = new Date(Date.UTC(currentDate.getUTCFullYear(), 5, 30));
  return seasonEnd > currentDate
    ? seasonEnd
    : new Date(Date.UTC(currentDate.getUTCFullYear() + 1, 5, 30));
}

function buildLoanPeriodOption(
  id: LoanPeriodOptionId,
  labelKey: string,
  currentDate: Date,
  endDate: Date,
  contractEnd: Date | null,
): LoanPeriodOption {
  const loanDays = daysBetween(currentDate, endDate);
  const outsideLoanRules = loanDays < MIN_LOAN_DAYS || loanDays > MAX_LOAN_DAYS;
  const afterContractEnd = contractEnd !== null && endDate.getTime() > contractEnd.getTime();

  return {
    id,
    labelKey,
    endDate: formatUtcDate(endDate),
    disabled: outsideLoanRules || afterContractEnd,
    disabledReasonKey: outsideLoanRules
      ? "transfers.loanPeriodUnavailableRules"
      : afterContractEnd
        ? "transfers.loanPeriodUnavailableContract"
        : null,
  };
}

export function buildLoanPeriodOptions(
  currentDateValue: string,
  contractEndValue: string | null | undefined,
  currentOfferEndDateValue?: string | null,
): LoanPeriodOption[] {
  const currentDate = parseUtcDate(currentDateValue);
  if (!currentDate) {
    return [];
  }

  const contractEnd = parseUtcDate(contractEndValue);
  const presets: { id: LoanPeriodPresetId; labelKey: string; date: Date }[] = [
    {
      id: "three_months",
      labelKey: "transfers.loanPeriodThreeMonths",
      date: addUtcDays(currentDate, 90),
    },
    {
      id: "january_window",
      labelKey: "transfers.loanPeriodJanuaryWindow",
      date: nextJanuaryWindow(currentDate),
    },
    {
      id: "end_of_season",
      labelKey: "transfers.loanPeriodEndOfSeason",
      date: nextSeasonEnd(currentDate),
    },
    {
      id: "twelve_months",
      labelKey: "transfers.loanPeriodTwelveMonths",
      date: addUtcDays(currentDate, 365),
    },
  ];

  const presetOptions = presets.map((preset) =>
    buildLoanPeriodOption(preset.id, preset.labelKey, currentDate, preset.date, contractEnd),
  );
  const currentOfferEndDate = parseUtcDate(currentOfferEndDateValue);
  if (!currentOfferEndDate) {
    return presetOptions;
  }

  const currentOfferEndDateText = formatUtcDate(currentOfferEndDate);
  if (presetOptions.some((option) => option.endDate === currentOfferEndDateText)) {
    return presetOptions;
  }

  return [
    buildLoanPeriodOption(
      "current_offer",
      "transfers.loanPeriodCurrentOffer",
      currentDate,
      currentOfferEndDate,
      contractEnd,
    ),
    ...presetOptions,
  ];
}

export function getDefaultLoanPeriodId(
  currentDateValue: string,
  contractEndValue: string | null | undefined,
  currentOfferEndDateValue?: string | null,
): LoanPeriodOptionId | "" {
  const loanStartDate = parseUtcDate(currentDateValue);
  const options = buildLoanPeriodOptions(
    currentDateValue,
    contractEndValue,
    currentOfferEndDateValue,
  );
  const currentOfferOption = options.find(
    (option) => option.id === "current_offer" && !option.disabled,
  );
  const priority: LoanPeriodPresetId[] =
    loanStartDate?.getUTCMonth() === 0
      ? ["end_of_season", "three_months", "twelve_months", "january_window"]
      : ["january_window", "end_of_season", "three_months", "twelve_months"];

  return (
    currentOfferOption?.id ??
    priority.find((id) => options.some((option) => option.id === id && !option.disabled)) ??
    options.find((option) => !option.disabled)?.id ??
    ""
  );
}

export function getLoanPeriodIdForEndDate(
  currentDateValue: string,
  contractEndValue: string | null | undefined,
  endDateValue: string | null | undefined,
): LoanPeriodOptionId | "" {
  const normalizedEndDate = parseUtcDate(endDateValue);
  const normalizedEndDateValue = normalizedEndDate
    ? formatUtcDate(normalizedEndDate)
    : endDateValue;
  const options = buildLoanPeriodOptions(
    currentDateValue,
    contractEndValue,
    normalizedEndDateValue,
  );
  const matchingOption = options.find(
    (option) => !option.disabled && option.endDate === normalizedEndDateValue,
  );

  return matchingOption?.id ?? getDefaultLoanPeriodId(currentDateValue, contractEndValue);
}

export function parseTransferFeeInput(value: string): number | null {
  const digits = value.replace(/\D/g, "");

  if (!digits) {
    return null;
  }

  const parsed = Number.parseInt(digits, 10);
  return Number.isFinite(parsed) ? parsed : null;
}

export function normalizeTransferNegotiationFeedback(
  feedback: TransferNegotiationFeedbackData | null,
): TransferNegotiationFeedbackData | null {
  if (!feedback?.params?.fee) {
    return feedback;
  }

  const parsedFee = Number.parseInt(feedback.params.fee, 10);
  if (!Number.isFinite(parsedFee)) {
    return feedback;
  }

  return {
    ...feedback,
    params: {
      ...feedback.params,
      fee: formatExactMoney(parsedFee),
    },
  };
}

export function getOfferNegotiationRound(round: number | null | undefined): number {
  return Math.max(round || 1, 1);
}

export function buildResumedBidFeedback(
  offer: TransferOfferData | null,
): TransferNegotiationFeedbackData | null {
  if (!offer) {
    return null;
  }

  const round = getOfferNegotiationRound(offer.negotiation_round);
  const tension = Math.min(36 + (round - 1) * 16, 84);
  const patience = Math.max(82 - (round - 1) * 16, 30);

  // A refused negotiation is not one "waiting for your next move": the club said no, and a new bid
  // continues from there.
  const refused = offer.status === "Rejected";
  return normalizeTransferNegotiationFeedback({
    mood: round >= 3 ? "tense" : "firm",
    headline_key: refused
      ? "transfers.resumeRefusedHeadline"
      : "transfers.resumeNegotiationHeadline",
    detail_key: refused ? "transfers.resumeRefusedDetail" : "transfers.resumeNegotiationDetail",
    tension,
    patience,
    round,
    params: {
      fee: String(offer.suggested_counter_fee ?? offer.fee),
    },
  });
}

export function buildResumedCounterFeedback(
  offer: TransferOfferData | null,
): TransferNegotiationFeedbackData | null {
  if (!offer) {
    return null;
  }

  const round = getOfferNegotiationRound(offer.negotiation_round);
  const tension = Math.min(40 + (round - 1) * 14, 86);
  const patience = Math.max(78 - (round - 1) * 14, 28);

  return normalizeTransferNegotiationFeedback({
    mood: round >= 3 ? "tense" : "firm",
    headline_key: "transfers.resumeNegotiationHeadline",
    detail_key: "transfers.resumeNegotiationDetail",
    tension,
    patience,
    round,
    params: {
      fee: String(offer.suggested_counter_fee ?? offer.fee),
    },
  });
}

export function getTransferOfferStatusLabel(
  t: Translate,
  status: TransferOfferData["status"] | LoanOfferData["status"],
  registrationFailureReason?: TransferOfferData["registration_failure_reason"],
): string {
  switch (status) {
    case "Pending":
      return t("transfers.offerStatusPending");
    case "PendingRegistration":
      return t("transfers.offerStatusPendingRegistration");
    case "Accepted":
      return t("transfers.offerStatusAccepted");
    case "Rejected":
      return t("transfers.offerStatusRejected");
    case "Withdrawn":
      if (registrationFailureReason) {
        const key = `transfers.registrationFailure${registrationFailureReason}`;
        const label = t(key);
        return label === key ? t("transfers.registrationFailureRegistrationBlocked") : label;
      }
      return t("transfers.offerStatusWithdrawn");
    default:
      return status;
  }
}

export function getTransferOfferBadgeVariant(
  status: TransferOfferData["status"] | LoanOfferData["status"],
) {
  switch (status) {
    case "Pending":
      return "accent" as const;
    case "PendingRegistration":
      return "accent" as const;
    case "Accepted":
      return "success" as const;
    case "Withdrawn":
      return "neutral" as const;
    default:
      return "danger" as const;
  }
}

/** The backend's refusal of a counter to an offer that is no longer pending: the club moved on. */
const OFFER_NOT_PENDING_KEY = "be.error.transfers.offerNotPending";

/**
 * What the counter dialog shows when the backend refuses a counter. The refusal is a translation
 * key (as Tauri hands it over: a string, or an Error that carries it); the shared backend-error
 * resolver turns every one into text in the player's language. An offer that is gone gets the
 * negotiation's own wording instead of the bare "not found or not pending".
 */
export function mapTransferNegotiationError(t: Translate, error: unknown): string {
  if (String(error).includes(OFFER_NOT_PENDING_KEY)) {
    return t("transfers.negotiationExpiredError");
  }

  return resolveBackendError(error);
}
