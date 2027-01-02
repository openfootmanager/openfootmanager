import { describe, expect, it } from "vitest";

import { collectMissingKeys, LOCALE_FILES, localeValue } from "../i18n/i18nTestHelpers";

// Derived, not listed. This file used to import eleven locales by hand and was
// missing Indonesian, so it silently checked one locale fewer than it claimed.
const LOCALES = LOCALE_FILES;
const en = LOCALE_FILES.en;

const REQUIRED_KEYS = [
  "be.sender.assistantManager",
  "be.role.assistantManager",
  "be.msg.delegatedRenewals.subject",
  "be.msg.delegatedRenewals.body",
  "be.msg.delegatedRenewals.case.successful",
  "be.msg.delegatedRenewals.case.stalled",
  "be.msg.delegatedRenewals.case.failed",
  "be.msg.delegatedRenewals.notes.beyondLimits",
  "be.msg.delegatedRenewals.notes.prefersManager",
  "be.msg.delegatedRenewals.notes.managerBlocked",
  "be.msg.delegatedRenewals.notes.relationshipBlocked",
  "be.msg.playerEvent.respond",
  "be.msg.playerEvent.options.happyPlayer.praiseBack.label",
  "be.msg.playerEvent.options.happyPlayer.praiseBack.description",
  "be.news.weeklyDigest.headline",
  "be.msg.boardWarning.subject",
  "be.msg.boardWarning.body",
  "be.msg.boardFinalWarning.subject",
  "be.msg.boardFinalWarning.body",
  "be.msg.matchForfeited.subject.us",
  "be.msg.matchForfeited.body.us",
  "be.msg.matchForfeited.subject.opponent",
  "be.msg.matchForfeited.body.opponent",
  "be.msg.matchForfeited.subject.neither",
  "be.msg.matchForfeited.body.neither",
  "be.msg.matchAbandoned.subject",
  "be.msg.matchAbandoned.body.us",
  "be.msg.matchAbandoned.body.opponent",
  "be.msg.matchAbandoned.body.both",
  "be.news.matchReport.headline.abandoned",
  "be.news.matchReport.bodyAbandoned.oneShort",
  "be.news.matchReport.bodyAbandoned.bothShort",
  "be.msg.financeBoardPressure.subject",
  "be.msg.financeBoardPressure.bodyWarning",
  "be.msg.financeBoardPressure.bodyCritical",
  "be.msg.marketingCampaign.subject",
  "be.msg.marketingCampaign.body",
  "be.msg.seasonPayout.ledgerDescription",
  "be.msg.sponsor.effects.accepted",
  "be.msg.sponsor.effects.declined",
  "be.msg.boardConfidence.effects.reassureBoard",
  "be.msg.boardConfidence.effects.acceptPressure",
  "be.msg.boardConfidence.effects.blameCircumstances",
  "be.msg.fanPetition.effects.listenFans",
  "be.msg.fanPetition.effects.ignoreFans",
  "be.msg.fanPetition.effects.addressPublicly",
  "be.msg.rivalInterest.effects.notForSale",
  "be.msg.rivalInterest.effects.openToOffers",
  "be.msg.rivalInterest.effects.noComment",
  "be.msg.boardFired.subject",
  "be.msg.boardFired.body",
  "be.msg.jobOffer.subject",
  "be.msg.jobOffer.body",
  "be.msg.jobOffer.accept",
  "be.msg.jobOffer.acceptDescription",
  "be.msg.jobOffer.decline",
  "be.msg.jobOffer.declineDescription",
  "be.msg.jobOffer.effects.accepted",
  "be.msg.jobOffer.effects.declined",
  "be.msg.jobOffer.effects.alreadyEmployed",
  "be.msg.jobOffer.effects.unavailable",
  "be.msg.jobOffer.effects.failed",
  "be.msg.jobOfferExpired.subject",
  "be.msg.jobOfferExpired.body",
  "be.msg.jobHired.subject",
  "be.msg.jobHired.body",
  "be.msg.jobRejection.subject",
  "be.msg.jobRejection.body",
  "be.news.managerialChange.headline",
  "be.news.managerialChange.body",
  "be.news.managerialAppointment.headline",
  "be.news.managerialAppointment.body",
  "be.news.seasonAwards.headline",
  "be.news.seasonAwards.bodyBoth",
  "be.news.seasonAwards.bodyGoldenBootOnly",
  "be.news.seasonAwards.bodyPotyOnly",
  "be.news.majorTransfer.headline",
  "be.news.majorTransfer.body",
  "be.news.loanMove.headline",
  "be.news.loanMove.body",
  "be.error.noActiveGameSession",
  "be.error.noActiveSaveSession",
  "be.error.saveDeleteFailed",
  "be.error.teamNotFound",
  "be.error.noTeamAssigned",
  "be.error.playerNotFound",
  "be.error.invalidSquadRole",
  "be.error.staffMemberNotFound",
  "be.error.staffMemberAlreadyEmployed",
  "be.error.noActiveLiveMatch",
  "be.error.liveMatch.inProgress",
  "be.error.seasonNotComplete",
  "be.error.managedTeamNotFound",
  "be.error.unknownFacilityType",
  "be.error.teamTalk.unknownTone",
  "be.error.liveMatch.unknownPressAnswer",
  "be.error.transfers.invalidYouthScoutingRegion",
  "be.error.transfers.invalidYouthScoutingObjective",
  "be.error.transfers.invalidYouthScoutingTargetPosition",
  "be.error.unknownTrainingFocus",
  "be.error.unknownTrainingIntensity",
  "be.error.unknownTrainingSchedule",
  "be.error.tooManyTrainingGroups",
  "be.error.unknownMatchMode",
  "be.error.unknownTacticsValue",
  "be.error.customTactic.invalidFormation",
  "be.error.customTactic.invalidPlayStyle",
  "be.error.competitionNotFound",
  "be.error.finance.boardSupportUnavailable",
  "be.error.finance.boardSupportAlreadyUsed",
  "be.error.finance.reallocationInvalid",
  "be.error.finance.reallocationBreachesReservations",
  "be.error.finance.sponsorPitchUnavailable",
  "be.error.finance.sponsorPitchPendingOffer",
  "be.error.finance.sponsorPitchAlreadyAttemptedToday",
  "be.error.finance.sponsorPitchActiveSponsor",
  "be.error.finance.marketingCampaignUnavailable",
  "be.error.finance.marketingCampaignCoolingDown",
  "be.error.finance.facilityUpgradeInsufficientFunds",
  "be.error.finance.facilityUpgradeOverBudget",
  "be.error.finance.facilityUpgradeCritical",
  "be.error.finance.amountOverflow",
  "be.error.finance.openingBalanceReserved",
  "be.error.createManager.nameRequired",
  "be.error.createManager.nameMaxLength",
  "be.error.createManager.nationalityRequired",
  "be.error.createManager.invalidDobFormat",
  "be.error.createManager.minAge",
  "be.error.createManager.invalidDob",
  "be.error.createManager.invalidStartYear",
  "be.error.createManager.startYearMin",
  "be.error.createManager.invalidStartPhase",
  "be.error.createManager.historyDepthMax",
  "boardObjectives.objective.LeaguePosition",
  "boardObjectives.objective.LeaguePoints",
  "boardObjectives.objective.Wins",
  "boardObjectives.objective.WinsMilestone",
  "boardObjectives.objective.GoalsScored",
  "boardObjectives.objective.FinancialStability",
] as const;

describe("backend i18n locale coverage", () => {
  it("keeps required backend-facing translation keys in every supported locale", () => {
    const missingKeysByLocale = Object.entries(LOCALES).reduce<Record<string, string[]>>(
      (accumulator, [localeCode, translations]) => {
        const missingKeys = REQUIRED_KEYS.filter((keyPath) => {
          return localeValue(translations, keyPath) === undefined;
        });

        if (missingKeys.length > 0) {
          accumulator[localeCode] = missingKeys;
        }

        return accumulator;
      },
      {},
    );

    expect(missingKeysByLocale).toEqual({});
  });

  it("keeps zh-CN aligned with the English translation key set", () => {
    expect(collectMissingKeys(en, LOCALE_FILES["zh-CN"])).toEqual([]);
  });

  it("keeps ru aligned with the English translation key set", () => {
    expect(collectMissingKeys(en, LOCALE_FILES.ru)).toEqual([]);
  });
});
