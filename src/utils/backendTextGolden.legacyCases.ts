import type { GoldenCase } from "./backendTextGolden.types";

/**
 * The golden cases for old saved messages and articles the backend wrote before it carried keys
 * (#1388): a weekly digest that stored only an English week label, and the delegated-renewal and
 * takeover contract review messages whose plain English has to be re-worded from the text alone.
 * They run after the basic cases and before the structured news and names cases.
 */
export const LEGACY_CASES: GoldenCase[] = [
  {
    name: "a legacy delegated renewals message is worded from its plain text and params",
    kind: "message",
    input: {
      id: "delegated_renewals_2026-07-01_0",
      subject: "Assistant Report — Contract Renewals",
      body: "Boss, I went through our renewal list at Lisbon Sporting. 4 completed, 2 still pending, 2 failed.\n\nCompleted: Claes agreed to 1 year(s) on €5000/wk.\nStill difficult: Vieira — Their camp want around €25000/wk for 3 years, which is beyond the delegation limits.\nStill difficult: Costa — They would listen, but they still want about €18000/wk for 2 years and prefer to hear from you directly.\nFailed: Fernandes — You told me not to reopen contract talks yet.\nFailed: Silva — They are not willing to commit through me under the current relationship and contract situation.",
      sender: "Assistant Manager",
      sender_role: "Assistant Manager",
    },
  },
  {
    name: "a legacy delegated renewals message with a stored report shows its summary sentence",
    kind: "message",
    input: {
      id: "delegated_renewals_report_1",
      subject: "Assistant Report — Contract Renewals",
      body: "Boss, I went through our renewal list at Porto. 2 completed, 1 still pending, 1 failed.\nCompleted: Jo agreed to 2 year(s) on €10000/wk.",
      sender: "Assistant Manager",
      sender_role: "Assistant Manager",
      context: {
        delegated_renewal_report: {
          success_count: 2,
          failure_count: 1,
          stalled_count: 1,
          cases: [{ player_id: "p1", player_name: "Jo", status: "Completed" }],
        },
      },
    },
  },
  {
    name: "a legacy takeover contract review with no urgent contracts words its actions",
    kind: "message",
    input: {
      id: "contract_review_takeover_team-1",
      subject: "Assistant Manager - Contract Review",
      body: "Your assistant has reviewed the squad contracts after your arrival. 2 player(s) are due to come up for renewal this season, but none require an immediate decision today.\n\nStart mapping out who you want to keep so the situation stays under control.",
      sender: "Assistant Manager",
      sender_role: "Assistant Manager",
      actions: [
        {
          id: "view_squad",
          label: "Review Squad Contracts",
          action_type: { NavigateTo: { route: "/dashboard?tab=Squad" } },
          resolved: false,
        },
        { id: "ack", label: "Acknowledge", action_type: "Acknowledge", resolved: false },
      ],
    },
  },
  {
    name: "a legacy takeover contract review with urgent contracts numbers them from the text",
    kind: "message",
    input: {
      id: "legacy_contract_review_urgent",
      subject: "Assistant Manager - Contract Review",
      body: "Your assistant has reviewed the squad contracts after your arrival. 5 player(s) are due to come up for renewal this season, and 3 already need attention inside the next six months.\n\nYou do not need to solve everything at once, but these cases should be near the top of your early workload.",
      sender: "Assistant Manager",
      sender_role: "Assistant Manager",
      actions: [
        {
          id: "review_squad",
          label: "Review contracts",
          action_type: { NavigateTo: { route: "/dashboard?tab=Squad" } },
          resolved: false,
        },
        {
          id: "ack",
          label: "Acknowledge",
          label_key: "be.msg.takeoverContractReview.actionReview",
          action_type: "Acknowledge",
          resolved: false,
        },
      ],
    },
  },
  {
    name: "a legacy takeover contract review counts its final-month contracts from the text",
    kind: "message",
    input: {
      id: "contract_review_takeover_team-2",
      subject: "Assistant Manager - Contract Review",
      body: "Your assistant has reviewed the squad contracts after your arrival. 7 player(s) are due to come up for renewal this season, 4 need attention inside the next six months, and 2 are already in the final month.\r\n\r\nStabilize the urgent cases first, then work through the wider renewal list in stages.",
      sender: "Assistant Manager",
      sender_role: "Assistant Manager",
      actions: [{ id: "ack", label: "Acknowledge", action_type: "Acknowledge", resolved: false }],
    },
  },
  {
    name: "a legacy weekly digest headline reads its week from the old weekLabel param",
    kind: "article",
    input: {
      id: "weekly_legacy_1",
      headline: "Weekly Digest — Week of 2026-08-03",
      headline_key: "be.news.weeklyDigest.headline",
      i18n_params: { weekLabel: "Week of 2026-07-27" },
    },
  },
  {
    name: "a legacy weekly digest with no params reads its week from the stored headline",
    kind: "article",
    input: {
      id: "weekly_legacy_2",
      headline: "Weekly Digest — Week of 2026-07-27",
      headline_key: "be.news.weeklyDigest.headline",
    },
  },
  {
    name: "a legacy money figure in pounds is shown in the base currency",
    kind: "message",
    input: {
      id: "transfer_offer_gbp",
      subject_key: "be.msg.transferOffer.subject",
      body_key: "be.msg.transferOffer.body",
      i18n_params: { player: "A", team: "B", fee: "£1.25M" },
    },
  },
  {
    name: "a legacy money figure in dollars is shown in the base currency",
    kind: "message",
    input: {
      id: "transfer_offer_usd",
      subject_key: "be.msg.transferOffer.subject",
      body_key: "be.msg.transferOffer.body",
      i18n_params: { player: "A", team: "B", fee: "$2M" },
    },
  },
];
