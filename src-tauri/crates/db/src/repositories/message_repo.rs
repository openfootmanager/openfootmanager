use crate::json_column::{self, Cell};
use crate::stored_enum::{StoredEnum, stored_enum};
use domain::message::{InboxMessage, MessageCategory, MessagePriority};
use rusqlite::{Connection, params};

const GAME_PERSISTENCE_LOAD_ERROR: &str = "be.error.gamePersistence.loadFailed";
const GAME_PERSISTENCE_WRITE_ERROR: &str = "be.error.gamePersistence.writeFailed";

/// Insert or replace a message row.
pub fn upsert_message(conn: &Connection, msg: &InboxMessage) -> Result<(), String> {
    let actions_json = serde_json::to_string(&msg.actions)
        .map_err(|_| GAME_PERSISTENCE_WRITE_ERROR.to_string())?;
    let context_json = serde_json::to_string(&msg.context)
        .map_err(|_| GAME_PERSISTENCE_WRITE_ERROR.to_string())?;

    // Pack all i18n fields into a single JSON object
    let i18n = serde_json::json!({
        "subject_key": msg.subject_key,
        "body_key": msg.body_key,
        "sender_key": msg.sender_key,
        "sender_role_key": msg.sender_role_key,
        "i18n_params": msg.i18n_params,
    });
    let i18n_json =
        serde_json::to_string(&i18n).map_err(|_| GAME_PERSISTENCE_WRITE_ERROR.to_string())?;

    let category_str = msg.category.stored().to_string();
    let priority_str = msg.priority.stored().to_string();

    conn.execute(
        "INSERT OR REPLACE INTO messages
         (id, subject, body, sender, sender_role, date, read, category, priority, actions, context, i18n)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
        params![
            msg.id,
            msg.subject,
            msg.body,
            msg.sender,
            msg.sender_role,
            msg.date,
            msg.read as i32,
            category_str,
            priority_str,
            actions_json,
            context_json,
            i18n_json,
        ],
    )
    .map_err(|_| GAME_PERSISTENCE_WRITE_ERROR.to_string())?;
    Ok(())
}

/// Insert or replace multiple messages.
pub fn upsert_messages(conn: &Connection, messages: &[InboxMessage]) -> Result<(), String> {
    for msg in messages {
        upsert_message(conn, msg)?;
    }
    Ok(())
}

/// Replace the whole inbox with `messages`.
///
/// Upserting alone cannot express a deletion: a save re-writes an existing database, so a message
/// the player deleted would simply be left behind and reappear on the next load. Callers holding
/// the authoritative message list want this; `upsert_messages` remains for partial writes.
///
/// Both statements run on the caller's connection, which `save_game` wraps in a transaction, so an
/// interrupted save cannot leave the inbox empty.
pub fn replace_messages(conn: &Connection, messages: &[InboxMessage]) -> Result<(), String> {
    conn.execute("DELETE FROM messages", [])
        .map_err(|_| GAME_PERSISTENCE_WRITE_ERROR.to_string())?;
    upsert_messages(conn, messages)
}

stored_enum!(MessageCategory {
    Welcome => "Welcome",
    LeagueInfo => "LeagueInfo",
    MatchPreview => "MatchPreview",
    MatchResult => "MatchResult",
    Transfer => "Transfer",
    BoardDirective => "BoardDirective",
    PlayerMorale => "PlayerMorale",
    Injury => "Injury",
    Training => "Training",
    Finance => "Finance",
    Contract => "Contract",
    ScoutReport => "ScoutReport",
    Media => "Media",
    JobOffer => "JobOffer",
    System => "System",
});

/// A name no variant has loads as a system message.
fn parse_category(s: &str) -> MessageCategory {
    MessageCategory::from_stored(s).unwrap_or(MessageCategory::System)
}

stored_enum!(MessagePriority {
    Low => "Low",
    Normal => "Normal",
    High => "High",
    Urgent => "Urgent",
});

/// A name no variant has loads as normal priority.
fn parse_priority(s: &str) -> MessagePriority {
    MessagePriority::from_stored(s).unwrap_or(MessagePriority::Normal)
}

/// Load all messages ordered by date descending.
pub fn load_all_messages(conn: &Connection) -> Result<Vec<InboxMessage>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, subject, body, sender, sender_role, date, read, category, priority, actions, context, i18n
             FROM messages ORDER BY date DESC",
        )
        .map_err(|_| GAME_PERSISTENCE_LOAD_ERROR.to_string())?;

    let rows = stmt
        .query_map([], |row| row_to_message(conn, row))
        .map_err(|_| GAME_PERSISTENCE_LOAD_ERROR.to_string())?;

    let mut messages = Vec::new();
    for row in rows {
        messages.push(row.map_err(|_| GAME_PERSISTENCE_LOAD_ERROR.to_string())?);
    }
    Ok(messages)
}

fn row_to_message(conn: &Connection, row: &rusqlite::Row) -> rusqlite::Result<InboxMessage> {
    let id: String = row.get(0)?;
    // A JSON column that does not parse reads as its default and is kept in unreadable_records,
    // never silently lost (`json_column`).
    let cell = |column: &'static str| Cell::new("messages", &id, column);
    let read_int: i32 = row.get(6)?;
    let category_str: String = row.get(7)?;
    let priority_str: String = row.get(8)?;
    let actions_json: String = row.get(9)?;
    let context_json: String = row.get(10)?;
    let i18n_json: String = row.get(11)?;

    let i18n: serde_json::Value = json_column::read(conn, cell("i18n"), &i18n_json);

    Ok(InboxMessage {
        id: id.clone(),
        subject: row.get(1)?,
        body: row.get(2)?,
        sender: row.get(3)?,
        sender_role: row.get(4)?,
        date: row.get(5)?,
        read: read_int != 0,
        category: parse_category(&category_str),
        priority: parse_priority(&priority_str),
        actions: json_column::read(conn, cell("actions"), &actions_json),
        context: json_column::read(conn, cell("context"), &context_json),
        subject_key: i18n
            .get("subject_key")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
        body_key: i18n
            .get("body_key")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
        sender_key: i18n
            .get("sender_key")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
        sender_role_key: i18n
            .get("sender_role_key")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
        i18n_params: json_column::read_member(conn, cell("i18n"), &i18n_json, &i18n, "i18n_params"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Given a stored name no variant has (a newer save's, or damaged)
    /// When it is read
    /// Then it loads as the default this repository names, so the save still opens.
    #[test]
    fn a_message_name_no_variant_has_loads_as_the_default() {
        assert_eq!(parse_category("NoSuchCategory"), MessageCategory::System);
        assert_eq!(parse_priority("NoSuchPriority"), MessagePriority::Normal);
    }
    use crate::game_database::GameDatabase;
    use std::collections::HashMap;

    /// Pins the stored name of every message category.
    /// The case list also generates an exhaustive match for new variants.
    #[test]
    fn message_categories_are_stored_by_name() {
        use MessageCategory as C;
        crate::stored_text::assert_stored_as(
            &crate::stored_text::stored_text_cases!(
                C::Welcome; [
                    ("Welcome", C::Welcome),
                    ("LeagueInfo", C::LeagueInfo),
                    ("MatchPreview", C::MatchPreview),
                    ("MatchResult", C::MatchResult),
                    ("Transfer", C::Transfer),
                    ("BoardDirective", C::BoardDirective),
                    ("PlayerMorale", C::PlayerMorale),
                    ("Injury", C::Injury),
                    ("Training", C::Training),
                    ("Finance", C::Finance),
                    ("Contract", C::Contract),
                    ("ScoutReport", C::ScoutReport),
                    ("Media", C::Media),
                    ("System", C::System),
                    ("JobOffer", C::JobOffer),
                ]
            ),
            |value| value.stored().to_string(),
            parse_category,
        );
    }

    /// Pins the stored name of every message priority.
    /// The case list also generates an exhaustive match for new variants.
    #[test]
    fn message_priorities_are_stored_by_name() {
        use MessagePriority as P;
        crate::stored_text::assert_stored_as(
            &crate::stored_text::stored_text_cases!(
                P::Low; [
                    ("Low", P::Low),
                    ("Normal", P::Normal),
                    ("High", P::High),
                    ("Urgent", P::Urgent),
                ]
            ),
            |value| value.stored().to_string(),
            parse_priority,
        );
    }

    fn test_db() -> GameDatabase {
        GameDatabase::open_in_memory().unwrap()
    }

    fn sample_message(id: &str) -> InboxMessage {
        InboxMessage::new(
            id.to_string(),
            "Welcome".to_string(),
            "Welcome to the club!".to_string(),
            "Board".to_string(),
            "2026-07-01".to_string(),
        )
        .with_category(MessageCategory::Welcome)
        .with_priority(MessagePriority::High)
    }

    #[test]
    fn test_upsert_and_load_message() {
        let db = test_db();
        let msg = sample_message("msg-001");

        upsert_message(db.conn(), &msg).unwrap();
        let all = load_all_messages(db.conn()).unwrap();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].id, "msg-001");
        assert_eq!(all[0].subject, "Welcome");
        assert_eq!(all[0].category, MessageCategory::Welcome);
        assert_eq!(all[0].priority, MessagePriority::High);
        assert!(!all[0].read);
    }

    #[test]
    fn test_upsert_messages_batch() {
        let db = test_db();
        let msgs = vec![
            sample_message("msg-001"),
            sample_message("msg-002"),
            sample_message("msg-003"),
        ];

        upsert_messages(db.conn(), &msgs).unwrap();
        let all = load_all_messages(db.conn()).unwrap();
        assert_eq!(all.len(), 3);
    }

    #[test]
    fn test_replace_messages_drops_rows_that_are_no_longer_present() {
        let db = test_db();
        upsert_messages(
            db.conn(),
            &[
                sample_message("msg-001"),
                sample_message("msg-002"),
                sample_message("msg-003"),
            ],
        )
        .unwrap();

        replace_messages(db.conn(), &[sample_message("msg-002")]).unwrap();

        let all = load_all_messages(db.conn()).unwrap();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].id, "msg-002");
    }

    #[test]
    fn test_replace_messages_with_empty_list_clears_the_inbox() {
        let db = test_db();
        upsert_messages(db.conn(), &[sample_message("msg-001")]).unwrap();

        replace_messages(db.conn(), &[]).unwrap();

        assert!(load_all_messages(db.conn()).unwrap().is_empty());
    }

    #[test]
    fn test_message_read_flag_roundtrip() {
        let db = test_db();
        let mut msg = sample_message("msg-001");
        msg.read = true;

        upsert_message(db.conn(), &msg).unwrap();
        let all = load_all_messages(db.conn()).unwrap();
        assert!(all[0].read);
    }

    /// Given a youth scouting report giving its scout's opinion of a prospect (74-82, by Ann Scout
    ///       on 3 Aug)
    /// When it is saved and loaded
    /// Then the opinion reads back as written
    #[test]
    fn a_youth_reports_opinions_survive_a_round_trip() {
        let db = test_db();
        let opinion = domain::message::ProspectOpinion {
            prospect_id: "prospect-1".to_string(),
            low: 74,
            high: 82,
            scout_name: "Ann Scout".to_string(),
            scouted_on: "2026-08-03".to_string(),
        };
        let mut msg = sample_message("msg-001");
        msg.context.youth_prospect_opinions = Some(vec![opinion.clone()]);

        upsert_message(db.conn(), &msg).unwrap();
        let all = load_all_messages(db.conn()).unwrap();

        assert_eq!(all[0].context.youth_prospect_opinions, Some(vec![opinion]));
    }

    /// Given a youth report naming a prospect whose true potential is 91
    /// When it is saved and loaded
    /// Then he still has it: only a reader's copy of the game leaves potential out, never the save
    #[test]
    fn a_youth_reports_prospect_keeps_his_true_potential_in_the_save() {
        let db = test_db();
        let attributes: domain::player::PlayerAttributes =
            serde_json::from_value(serde_json::json!({
                "pace": 50, "stamina": 50, "strength": 50, "agility": 50, "passing": 50,
                "shooting": 50, "tackling": 50, "dribbling": 50, "defending": 50,
                "positioning": 50, "vision": 50, "decisions": 50, "composure": 50,
                "aggression": 50, "teamwork": 50, "leadership": 50,
                "handling": 50, "reflexes": 50, "aerial": 50
            }))
            .unwrap();
        let mut prospect = domain::player::Player::new(
            "prospect-1".to_string(),
            "P".to_string(),
            "P".to_string(),
            "2010-01-01".to_string(),
            "GB".to_string(),
            domain::player::Position::Midfielder,
            attributes,
        );
        prospect.potential = 91;
        let mut msg = sample_message("msg-001");
        msg.context.youth_prospects = Some(vec![prospect]);

        upsert_message(db.conn(), &msg).unwrap();
        let all = load_all_messages(db.conn()).unwrap();

        let loaded = &all[0].context.youth_prospects.as_ref().unwrap()[0];
        assert_eq!(loaded.potential, 91);
    }

    #[test]
    fn test_message_i18n_roundtrip() {
        let db = test_db();
        let mut params = HashMap::new();
        params.insert("team".to_string(), "London FC".to_string());
        let msg =
            sample_message("msg-001").with_i18n("msg.welcome.subject", "msg.welcome.body", params);

        upsert_message(db.conn(), &msg).unwrap();
        let all = load_all_messages(db.conn()).unwrap();
        assert_eq!(all[0].subject_key.as_deref(), Some("msg.welcome.subject"));
        assert_eq!(all[0].body_key.as_deref(), Some("msg.welcome.body"));
        assert_eq!(
            all[0].i18n_params.get("team").map(|s| s.as_str()),
            Some("London FC")
        );
    }

    /// Every category and priority survives a round trip.
    ///
    /// Categories are stored as `format!("{:?}", …)` and read back through a
    /// hand-written match with a `_ => System` arm, so a variant nobody adds to
    /// the match is not a compile error — it silently loads as `System`, taking
    /// the wrong icon and the wrong filter bucket with it. `JobOffer` had been
    /// missing since it was introduced. Listing the variants here means the next
    /// one fails a test instead of shipping.
    #[test]
    fn every_category_and_priority_survives_a_round_trip() {
        let categories = [
            MessageCategory::Welcome,
            MessageCategory::LeagueInfo,
            MessageCategory::MatchPreview,
            MessageCategory::MatchResult,
            MessageCategory::Transfer,
            MessageCategory::BoardDirective,
            MessageCategory::PlayerMorale,
            MessageCategory::Injury,
            MessageCategory::Training,
            MessageCategory::Finance,
            MessageCategory::Contract,
            MessageCategory::ScoutReport,
            MessageCategory::Media,
            MessageCategory::System,
            MessageCategory::JobOffer,
        ];
        let priorities = [
            MessagePriority::Low,
            MessagePriority::Normal,
            MessagePriority::High,
            MessagePriority::Urgent,
        ];
        let db = test_db();

        for (index, category) in categories.iter().enumerate() {
            let priority = priorities[index % priorities.len()].clone();
            let message = sample_message(&format!("msg-{index}"))
                .with_category(category.clone())
                .with_priority(priority.clone());
            upsert_message(db.conn(), &message).unwrap();

            let loaded = load_all_messages(db.conn()).unwrap();
            let stored = loaded
                .iter()
                .find(|m| m.id == format!("msg-{index}"))
                .expect("the message was stored");
            assert_eq!(stored.category, *category, "category {category:?}");
            assert_eq!(stored.priority, priority, "priority {priority:?}");
        }
    }

    #[test]
    fn test_upsert_message_returns_backend_key_when_schema_is_missing() {
        let conn = Connection::open_in_memory().unwrap();
        let message = sample_message("msg-001");

        let result = upsert_message(&conn, &message);

        assert_eq!(result.unwrap_err(), GAME_PERSISTENCE_WRITE_ERROR);
    }

    #[test]
    fn test_load_messages_returns_backend_key_when_schema_is_missing() {
        let conn = Connection::open_in_memory().unwrap();

        let result = load_all_messages(&conn);

        assert_eq!(result.unwrap_err(), GAME_PERSISTENCE_LOAD_ERROR);
    }
}
