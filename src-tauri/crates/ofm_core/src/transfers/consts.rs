//! Tuning constants and error keys for the transfer market.
//!
//! Kept together so the numbers that shape AI behaviour, and the translation
//! keys the UI resolves, can be read and adjusted without scrolling the logic.

pub(super) const TRANSFER_NEGOTIATION_STALE_DAYS: i64 = 14;
pub(super) const MAX_COMPLETED_AI_TRANSFERS_PER_DAY: usize = 2;
pub(super) const AWARD_LEADERBOARD_INTEREST_BONUS: i32 = 25;
/// Only one new club may open talks for a given user player on a single day,
/// so stars draw steady interest over the window instead of a same-day flood.
pub(super) const MAX_NEW_INCOMING_OFFERS_PER_USER_PLAYER_PER_DAY: usize = 1;
/// Ceiling on brand-new incoming offers across the whole user squad per day.
pub(super) const MAX_NEW_INCOMING_USER_OFFERS_PER_DAY: usize = 3;
/// Ceiling on offers a user player may face *at once*, counting transfer and loan talks
/// together.
///
/// The per-day limits above only throttle arrivals. With a fourteen-day expiry and one new
/// club a day, thirteen offers survive alongside each new one, so a listed player ended up
/// fielding fourteen simultaneous proposals. Counting both deal types in one budget also stops
/// a club dropping a loan approach and returning as a permanent bid to claim a second slot.
pub(super) const MAX_PENDING_INCOMING_OFFERS_PER_USER_PLAYER: usize = 3;
/// How long a club that was turned away waits before it may approach the same player again.
///
/// Applies to a refusal and to talks that expired, and across both deal types, so a club cannot
/// come back the next morning — or come back as a loan approach after a permanent bid was refused.
pub(super) const REBID_COOLDOWN_DAYS: i64 = 30;
/// The round at which an owner who has not been met breaks talks off. Three rounds of counters
/// or refusals are patience; a fourth bid that still falls short is the club walking away, and
/// it will not talk to that buyer again until [`REBID_COOLDOWN_DAYS`] have passed.
pub(super) const NEGOTIATION_BREAK_OFF_ROUND: u8 = 4;
/// How long a rejected or withdrawn offer is kept before being dropped.
///
/// Long enough for the UI to show recent history and for later work to tell how recently a club
/// was turned away; short enough that a save does not carry every approach ever made.
pub(super) const CLOSED_OFFER_RETENTION_DAYS: i64 = 120;
/// The cooldown is read off the closed offers themselves, so retention has to outlast it. Were
/// these ever reordered, pruning would erase the memory of a refusal while it was still meant to
/// hold and the rejected club could come straight back.
const _: () = assert!(CLOSED_OFFER_RETENTION_DAYS > REBID_COOLDOWN_DAYS);
/// A club won't pursue a player whose current club out-reputes it by more than
/// this margin — the player wouldn't realistically drop to a much smaller side.
pub(super) const MAX_BUYER_REPUTATION_DEFICIT: i32 = 150;
/// A club already this deep in a position group has no need to sign another
/// there, so it looks elsewhere.
pub(super) const POSITION_GROUP_SURPLUS_THRESHOLD: usize = 8;
pub(super) const ERR_TRANSFER_WINDOW_CLOSED: &str = "be.error.transfers.transferWindowClosed";
pub(super) const ERR_CANNOT_BID_ON_OWN_PLAYER: &str = "be.error.transfers.cannotBidOnOwnPlayer";
pub(super) const ERR_PLAYER_HAS_NO_TEAM: &str = "be.error.transfers.playerHasNoTeam";
pub(super) const ERR_INSUFFICIENT_FUNDS: &str = "be.error.transfers.insufficientFunds";
pub(super) const ERR_TRANSFER_BUDGET_TOO_LOW: &str = "be.error.transfers.transferBudgetTooLow";
pub(super) const ERR_PLAYER_NOT_OWNED_BY_USER: &str = "be.error.transfers.playerNotOwnedByUser";
pub(super) const ERR_OFFER_NOT_PENDING: &str = "be.error.transfers.offerNotPending";
pub(super) const ERR_TALKS_BROKEN_OFF: &str = "be.error.transfers.talksBrokenOff";
pub(super) const ERR_COUNTER_OFFER_MUST_EXCEED_CURRENT: &str =
    "be.error.transfers.counterOfferMustExceedCurrentOffer";
pub(super) const ERR_LOAN_COUNTER_MUST_IMPROVE_TERMS: &str =
    "be.error.transfers.loanCounterMustImproveTerms";
pub(super) const ERR_PLAYER_NOT_LOAN_LISTED: &str = "be.error.transfers.playerNotLoanListed";
pub(super) const ERR_PLAYER_ALREADY_LOANED: &str = "be.error.transfers.playerAlreadyLoaned";
/// A loan refused because the player's sale is already agreed and waiting for the window: "out on
/// loan" would tell the user something untrue (#1205).
pub(super) const ERR_PLAYER_ALREADY_SOLD: &str = "be.error.transfers.playerAlreadySold";
pub(super) const ERR_INVALID_LOAN_END_DATE: &str = "be.error.transfers.invalidLoanEndDate";
pub(super) const ERR_INVALID_LOAN_WAGE_CONTRIBUTION: &str =
    "be.error.transfers.invalidLoanWageContribution";
pub(super) const ERR_INVALID_LOAN_BUY_OPTION: &str = "be.error.transfers.invalidLoanBuyOption";
pub(super) const ERR_NO_LOAN_BUY_OPTION: &str = "be.error.transfers.noLoanBuyOption";
pub(super) const ERR_LOAN_BUY_OPTION_NOT_AVAILABLE: &str =
    "be.error.transfers.loanBuyOptionNotAvailable";
/// The shortest and the longest loan, in days, both allowed.
pub const MIN_LOAN_DAYS: i64 = 30;
pub const MAX_LOAN_DAYS: i64 = 370;
pub(super) const LOAN_DEVELOPMENT_REPORT_INTERVAL_DAYS: i64 = 30;
pub(super) const OPENING_LOAN_LISTINGS_PER_AI_TEAM: usize = 2;
pub(super) const MIN_OPENING_LOAN_CONTRACT_RUNWAY_DAYS: i64 = 90;
