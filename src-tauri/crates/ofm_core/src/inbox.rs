//! The sent-ledger: the single way to put a message in the player's inbox.
//!
//! Generators used to guard themselves with `game.messages.iter().any(|m| m.id
//! == msg_id)`. That reads the mailbox, and the mailbox is the player's — they
//! delete from it, bulk-delete from it, and clear it. So the guard answered "is
//! this still in the inbox", never "did we already send this", and every
//! generator re-fired as soon as its message was removed. The World Cup
//! champion announcement made it visible because it re-evaluates its condition
//! every simulated day for the eleven months the tournament stays in
//! `competitions` (issue #520).
//!
//! [`emit_once`] answers the real question against [`Game::emitted_events`],
//! which the player cannot touch and which is persisted with the save.

use crate::game::Game;
use domain::date::Day;
use domain::message::InboxMessage;

/// Send `build()` to the inbox unless `key` has already been sent, and return
/// whether it was sent.
///
/// The key is also the message id, so a message and its ledger entry always
/// agree. Callers that carry a side effect — the contract-concern morale hit is
/// the one that bit us — must gate that effect on the returned `bool`, never on
/// the message's presence in the inbox.
///
/// Choosing a key is choosing how often the event may recur. A key that names
/// only an entity (`morale_talk_{player_id}`) means *once per save, ever*; if
/// the event should be able to happen again, the key needs the scope it recurs
/// on (a season, a contract, a day).
pub fn emit_once(game: &mut Game, key: &str, build: impl FnOnce() -> InboxMessage) -> bool {
    if game.emitted_events.contains(key) {
        return false;
    }
    let message = build();
    debug_assert_eq!(
        message.id, key,
        "emit_once key must be the message id, or the ledger and the inbox disagree"
    );
    emit(game, message)
}

/// Send `message` unless its id has been sent before, and return whether it was
/// sent.
///
/// The id is the ledger key. Use this where the message is already built;
/// [`emit_once`] where building it is the expensive part.
pub fn emit(game: &mut Game, message: InboxMessage) -> bool {
    if game.emitted_events.contains(&message.id) {
        return false;
    }
    game.emitted_events.insert(message.id.clone());
    game.messages.push(message);
    true
}

/// Send each of `messages` whose id has not been sent before, and return how
/// many were sent.
///
/// For generators that build a batch and extend the inbox in one go. Ids
/// repeated inside `messages` are sent once.
pub fn emit_all(game: &mut Game, messages: Vec<InboxMessage>) -> usize {
    let mut sent = 0;
    for message in messages {
        if emit(game, message) {
            sent += 1;
        }
    }
    sent
}

/// The season to scope a recurring event's key by.
///
/// Some events are conditions rather than moments — a player is unhappy, a
/// squad member is not getting minutes. Keyed on the player alone they would
/// enter the ledger once and never be raised again; keyed on the day they would
/// arrive as often as the dice allow. The season is the unit a manager thinks
/// in, so `morale_talk_{player}_{season}` means "he'll raise it once a season",
/// which is roughly what the old accidental throttle delivered.
///
/// It is the *user's* season, not the world's first competition: in a
/// multi-competition save those differ, and a hemisphere apart they roll over
/// months apart. Falls back to the calendar year when the manager has no club.
pub fn recurrence_season(game: &Game) -> u32 {
    game.user_competition()
        .map(|competition| competition.season)
        .unwrap_or_else(|| u32::try_from(game.clock.today().year()).unwrap_or(0))
}

/// Whether `key` has already been announced.
///
/// For callers that need to skip expensive work before they can build the
/// message. Prefer [`emit_once`] where the message is cheap to build.
pub fn already_emitted(game: &Game, key: &str) -> bool {
    game.emitted_events.contains(key)
}

/// Populate the ledger of a save written before it existed.
///
/// Without this, the first advance after upgrading would find an empty ledger
/// and re-announce everything still sitting in the inbox. Message ids are the
/// ledger's keys, so seeding is mostly a straight copy.
///
/// World Cup champions get an extra pass: that message may already have been
/// purged from the mailbox, and the archive remembers what the inbox forgot.
///
/// **Call this only for a genuinely pre-v5 save.** `SaveManager::load_game`
/// decides that from the save-format version, and it is the only caller. An
/// empty ledger is *not* the same question: a career started from an existing
/// save has an empty ledger and inherits the world's `world_history`, so seeding
/// it would suppress every World Cup announcement the previous career had seen.
pub fn seed_ledger_from_save(game: &mut Game) {
    adopt_the_inbox(game);
    let champions: Vec<u32> = game
        .world_history
        .world_cup_champions
        .iter()
        .map(|record| record.year)
        .collect();
    for year in champions {
        game.emitted_events
            .insert(format!("world_cup_champion_{year}"));
    }
}

/// Rebuild the ledger of a current save that had one and lost it (its save cell did not read).
///
/// From this career's mail only: the inbox and the mail archive (old read messages moved out of
/// the inbox), every message of which was sent. The World Cup archive (`world_history`) is not
/// read, unlike [`seed_ledger_from_save`]: a career started from an existing world inherits it,
/// and taking its champions as announced would silence a World Cup this career was never told
/// about. A champion whose message this career already deleted may be announced once more, the
/// smaller loss.
pub fn rebuild_lost_ledger(game: &mut Game) {
    adopt_the_inbox(game);
}

/// Every message in the inbox and the mail archive, and the current key of a legacy one, as sent.
/// The mail archive is this career's own (a new career from a save starts without it).
fn adopt_the_inbox(game: &mut Game) {
    let mail = || game.messages.iter().chain(game.archived_messages.iter());
    let ids: Vec<String> = mail().map(|m| m.id.clone()).collect();
    let upgraded: Vec<String> = mail().filter_map(upgraded_legacy_key).collect();
    game.emitted_events.extend(ids);
    game.emitted_events.extend(upgraded);
}

pub(crate) fn sent_day(date: &str) -> Option<Day> {
    Day::parse_lenient(crate::slices::news::article_day(date))
}

/// Whether `segment` is shaped like a `YYYY-MM-DD` day.
fn looks_like_day(segment: &str) -> bool {
    let bytes = segment.as_bytes();
    bytes.len() == 10
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes
            .iter()
            .enumerate()
            .all(|(index, byte)| index == 4 || index == 7 || byte.is_ascii_digit())
}

/// The modern key for a message id written under a pre-ledger key shape, if the
/// shape changed.
///
/// Seeding copies ids verbatim, which is right for every family whose shape held
/// still. Four were rescoped here, and for those a verbatim copy does not match
/// what the generator now looks up — so the first tick after upgrading re-sends
/// the message, and a contract warning re-charges its morale hit. No deletion is
/// needed for that; the original is still sitting in the inbox.
///
/// A message in the inbox is proof the event was announced, which is what makes
/// this safe: it translates evidence that exists rather than inferring from
/// world state that a message *might* once have been sent.
///
/// Only the contract warning is translated, and only from data the message
/// itself carries. Its body is written around a horizon — "his deal expires in
/// N days" — so the contract it refers to is recoverable exactly: the day it was
/// sent, plus that many days. Nothing is inferred from the player's *current*
/// contract, which is what makes a renewal safe. If he re-signed since, the
/// reconstructed end is the old deal's, the new deal's key is untouched, and the
/// new warning still arrives with its morale effect.
///
/// The three player-mood families are deliberately **not** translated, even
/// though their keys were rescoped too. A legacy mood id names the player and
/// nothing else, and the season it belonged to is not recoverable — assuming the
/// current one would let a talk from two seasons ago silence this season's. They
/// carry no side effect, so the cost of not translating is one duplicate message
/// on the upgrade tick, against permanently losing a valid event. Same trade as
/// everywhere else here: a bounded duplicate beats a silent suppression.
///
/// The takeover briefing (`contract_review_takeover_{team}` → `…_{date}`) needs
/// no translation — it only fires when a manager takes a club over, which after
/// an upgrade is a new event that should brief them again. Nor does the
/// delegated-renewal report (`delegated_renewals_{date}_{len}` →
/// `…_{team}_{date}_{attempt}`), which counts its own modern keys to number
/// attempts, so a legacy entry cannot collide with one.
fn upgraded_legacy_key(message: &InboxMessage) -> Option<String> {
    let rest = message.id.strip_prefix("contract_concern_")?;
    let (player_id, stage) = rest.rsplit_once('_')?;
    if !matches!(stage, "12m" | "6m" | "3m" | "final") {
        return None;
    }
    // A modern id already carries the contract end date ahead of the stage.
    if looks_like_day(player_id.rsplit_once('_').map_or("", |(_, tail)| tail)) {
        return None;
    }

    let days: i64 = message.i18n_params.get("days")?.parse().ok()?;
    let sent_on = sent_day(&message.date)?;
    let contract_end = sent_on.checked_add_days(days)?.to_iso();
    Some(format!(
        "contract_concern_{player_id}_{contract_end}_{stage}"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::GameClock;
    use domain::world_history::WorldCupChampionRecord;

    fn game() -> Game {
        let start = Day::from_ymd(2026, 6, 1).unwrap().midnight();
        Game::new(
            GameClock::new(start),
            domain::manager::Manager::new(
                "mgr".to_string(),
                "Test".to_string(),
                "Manager".to_string(),
                "1980-01-01".to_string(),
                "BRA".to_string(),
            ),
            vec![],
            vec![],
            vec![],
            vec![],
        )
    }

    fn message(id: &str) -> InboxMessage {
        InboxMessage::new(
            id.to_string(),
            String::new(),
            String::new(),
            String::new(),
            "2026-06-01".to_string(),
        )
    }

    /// Given an unpadded date in old mail, when rebuilding its key, then leap day counts and the end is padded.
    #[test]
    fn a_legacy_warning_counts_leap_day_from_an_unpadded_date() {
        let mut warning = message("contract_concern_p_1_final");
        warning.date = "2024-2-28".into();
        warning.i18n_params.insert("days".into(), "2".into());
        assert_eq!(
            upgraded_legacy_key(&warning).as_deref(),
            Some("contract_concern_p_1_2024-03-01_final")
        );
    }

    /// Given a warning with an impossible day, when rebuilding its key, then it has no replacement.
    #[test]
    fn a_bad_warning_date_does_not_invent_a_contract_end() {
        let mut warning = message("contract_concern_p_final");
        warning.date = "2025-02-29".into();
        warning.i18n_params.insert("days".into(), "1".into());
        assert_eq!(upgraded_legacy_key(&warning), None);
    }

    /// Given a damaged warning whose days lead past the calendar, when rebuilding its key, then it
    /// has no replacement and the save still opens.
    #[test]
    fn a_warning_with_impossible_days_has_no_contract_end() {
        let mut warning = message("contract_concern_p_final");
        warning.date = "2026-07-01".into();
        warning.i18n_params.insert("days".into(), "3000000".into());
        assert_eq!(upgraded_legacy_key(&warning), None);
    }

    #[test]
    fn emit_once_sends_the_first_time_only() {
        let mut game = game();
        assert!(emit_once(&mut game, "evt", || message("evt")));
        assert!(!emit_once(&mut game, "evt", || message("evt")));
        assert_eq!(game.messages.len(), 1);
    }

    #[test]
    fn deleting_the_message_does_not_resurrect_the_event() {
        // The whole point: the mailbox is the player's, the ledger is ours.
        let mut game = game();
        emit_once(&mut game, "evt", || message("evt"));
        game.messages.clear();
        assert!(!emit_once(&mut game, "evt", || message("evt")));
        assert!(game.messages.is_empty());
    }

    #[test]
    fn seeding_adopts_the_inbox_of_a_save_written_before_the_ledger() {
        let mut game = game();
        game.messages.push(message("old_event"));
        seed_ledger_from_save(&mut game);
        assert!(!emit_once(&mut game, "old_event", || message("old_event")));
        assert_eq!(game.messages.len(), 1);
    }

    #[test]
    fn the_recurrence_season_is_the_users_competition_not_the_first_one() {
        // `primary_competition()` is just `competitions.first()`. In a world with
        // more than one competition that is rarely the user's, and scoping a
        // morale talk by someone else's season means it recurs at the wrong time
        // — or not at all.
        let mut game = game();
        game.manager.team_id = Some("team-user".to_string());
        game.competitions = vec![
            domain::league::League::new(
                "other-league".to_string(),
                "Other".to_string(),
                2030,
                &["team-other".to_string()],
            ),
            domain::league::League::new(
                "user-league".to_string(),
                "User".to_string(),
                2026,
                &["team-user".to_string()],
            ),
        ];

        assert_eq!(recurrence_season(&game), 2026);
    }

    #[test]
    fn the_recurrence_season_falls_back_to_the_year_when_between_jobs() {
        let mut game = game();
        assert_eq!(recurrence_season(&game), 2026);
        game.clock.current_date = "2027-01-01T00:00:00Z".parse().unwrap();
        assert_eq!(recurrence_season(&game), 2027);
    }

    #[test]
    fn seeding_recovers_a_champion_whose_message_was_already_purged() {
        let mut game = game();
        game.world_history
            .record_world_cup_champion(WorldCupChampionRecord {
                year: 2026,
                nation_code: "BRA".to_string(),
                nation_name: "Brazil".to_string(),
            });
        seed_ledger_from_save(&mut game);
        assert!(already_emitted(&game, "world_cup_champion_2026"));
    }

    /// Given a lost ledger, an inbox holding one announcement, and an archived World Cup champion
    ///       that may be inherited from the world the career started in
    /// When the ledger is rebuilt
    /// Then the announcement counts as sent and the champion does not: an inherited World Cup is
    ///      never silenced
    #[test]
    fn a_lost_ledger_is_rebuilt_from_the_mail_and_not_the_world_cup_archive() {
        let mut game = game();
        game.messages.push(message("promotion_2032"));
        game.world_history
            .record_world_cup_champion(WorldCupChampionRecord {
                year: 2030,
                nation_code: "BRA".to_string(),
                nation_name: "Brazil".to_string(),
            });

        rebuild_lost_ledger(&mut game);

        assert!(already_emitted(&game, "promotion_2032"));
        assert!(!already_emitted(&game, "world_cup_champion_2030"));
    }

    /// Given a lost ledger, and a message read long ago and moved out of the inbox into the mail
    ///       archive
    /// When the ledger is rebuilt
    /// Then its key counts as sent: old mail is still mail this career received
    #[test]
    fn an_archived_messages_key_survives_a_lost_ledger() {
        let mut game = game();
        game.archived_messages
            .push(message("world_cup_champion_2026"));

        rebuild_lost_ledger(&mut game);

        assert!(already_emitted(&game, "world_cup_champion_2026"));
    }

    /// No generator may dedupe against the mailbox again.
    ///
    /// This is a source check because the mistake is invisible at runtime: code
    /// that asks the inbox "have I sent this?" behaves correctly until the day a
    /// player deletes the message, and no ordinary test constructs that state.
    /// Nine generators carried the pattern before #520, in two spellings, and
    /// each looked perfectly reasonable in isolation.
    ///
    /// Deliberately narrow: it bans comparing a message *id*, not reading the
    /// inbox. `has_pending_sponsor_offer` scans for unresolved actions and
    /// `job_offers` matches an id prefix to resolve one — both are questions
    /// about the mailbox's present contents, which is what the mailbox is for.
    #[test]
    fn no_generator_dedupes_against_the_mailbox() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut offenders = Vec::new();
        let mut stack = vec![root.clone()];
        while let Some(dir) = stack.pop() {
            for entry in std::fs::read_dir(&dir).expect("readable source directory") {
                let path = entry.expect("readable entry").path();
                if path.is_dir() {
                    stack.push(path);
                    continue;
                }
                if path.extension().and_then(|e| e.to_str()) != Some("rs") {
                    continue;
                }
                // This module documents the banned pattern, so it is exempt.
                if path == root.join("inbox.rs") {
                    continue;
                }
                let source = std::fs::read_to_string(&path).expect("readable source file");
                for (number, line) in source.lines().enumerate() {
                    let squashed: String = line
                        .chars()
                        .filter(|c| !c.is_whitespace())
                        .collect::<String>();
                    let scans_mailbox = squashed.contains("messages.iter()")
                        || squashed.contains("messages.iter().map(");
                    if scans_mailbox
                        && (squashed.contains(".id==") || squashed.contains("id.clone()"))
                    {
                        offenders.push(format!(
                            "{}:{}",
                            path.strip_prefix(&root).unwrap_or(&path).display(),
                            number + 1
                        ));
                    }
                }
            }
        }
        assert!(
            offenders.is_empty(),
            "these dedupe against the inbox instead of the sent-ledger, so deleting \
             the message re-sends the event (#520). Use inbox::emit / emit_once / \
             already_emitted:\n  {}",
            offenders.join("\n  ")
        );
    }

    #[test]
    fn seeding_twice_changes_nothing_the_second_time() {
        // Seeding is unconditional by design — whether a save needs it is a
        // save-format question, and `SaveManager::load_game` owns that. What this
        // has to promise is that running it is not destructive: it only ever adds
        // keys for messages that are actually present.
        let mut game = game();
        game.messages.push(message("old_event"));

        seed_ledger_from_save(&mut game);
        let after_first = game.emitted_events.clone();
        seed_ledger_from_save(&mut game);

        assert_eq!(game.emitted_events, after_first);
    }
}
