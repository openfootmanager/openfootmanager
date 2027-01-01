use crate::game::Game;
use domain::date::Day;
use domain::message::{InboxMessage, MessagePriority};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, Deserialize)]
pub struct MessagesQuery {}

/// Whether a message dated `date` is visible at game-date `today` (formatted
/// `%Y-%m-%d`).
///
/// The mirror of [`crate::slices::news::article_is_visible`], which the news
/// feed has had since a future-dated article sat permanently atop it. Nothing
/// currently dates a message ahead of the clock, so this is a guard rather than
/// a fix — but the inbox had no such rule at all, and a message dated at a
/// fixture or a deadline would have pinned itself to the top of the list and
/// inflated the unread badge from the day it was created until the day it
/// referred to.
///
/// Compare on the day prefix: message dates come as both a bare `YYYY-MM-DD`
/// and an RFC3339 timestamp, and comparing whole strings would sort a
/// timestamped message after the bare day and hide same-day mail.
pub fn message_is_visible(date: &str, today: &str) -> bool {
    crate::slices::news::article_day(date) <= today
}

/// How much of the mail in the inbox is unread. A message dated ahead of the clock is not in it yet.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, TS)]
pub struct UnreadMail {
    /// Every unread message, the urgent ones among them.
    pub unread: usize,
    /// The unread messages of urgent priority.
    pub urgent: usize,
}

/// The one count of unread mail, for the badge, the dashboard's alert and whoever else asks.
pub fn unread_mail(messages: &[InboxMessage], today: Day) -> UnreadMail {
    let today = today.to_iso();
    messages
        .iter()
        .filter(|message| !message.read && message_is_visible(&message.date, &today))
        .fold(UnreadMail::default(), |mail, message| UnreadMail {
            unread: mail.unread + 1,
            urgent: mail.urgent + usize::from(message.priority == MessagePriority::Urgent),
        })
}

pub fn query_messages(game: &Game, _query: &MessagesQuery) -> Vec<InboxMessage> {
    let today = game.clock.today();
    let today_iso = today.to_iso();
    game.messages
        .iter()
        .filter(|message| message_is_visible(&message.date, &today_iso))
        // A copy for the screens: a youth report's prospects without potential (`crate::wire`).
        .map(|message| crate::wire::message_for_readers(message, today))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_dated_after_the_clock_is_not_visible() {
        assert!(!message_is_visible("2026-08-21", "2026-08-20"));
        for suffix in ["Z", "+00:00"] {
            assert!(!message_is_visible(
                &format!("2026-08-21T00:00:00{suffix}"),
                "2026-08-20"
            ));
        }
    }

    #[test]
    fn a_message_dated_today_is_visible_in_either_date_shape() {
        assert!(message_is_visible("2026-08-20", "2026-08-20"));
        assert!(message_is_visible("2026-08-20T18:30:00Z", "2026-08-20"));
        assert!(message_is_visible(
            "2026-08-20T18:30:00+00:00",
            "2026-08-20"
        ));
    }

    #[test]
    fn a_message_dated_in_the_past_is_visible() {
        assert!(message_is_visible(
            "2026-07-01T09:00:00+00:00",
            "2026-08-20"
        ));
    }

    /// The day the inbox below is looked at.
    fn today() -> Day {
        Day::from_ymd(2026, 8, 20).unwrap()
    }

    fn message(date: &str, priority: MessagePriority, read: bool) -> InboxMessage {
        let mut message = InboxMessage::new(
            format!("{date}-{priority:?}-{read}"),
            String::new(),
            String::new(),
            String::new(),
            date.to_string(),
        )
        .with_priority(priority);
        message.read = read;
        message
    }

    /// Given a read message, two unread ones, and an unread one dated tomorrow
    /// When the unread messages are counted
    /// Then there are two: tomorrow's is not in the inbox yet
    #[test]
    fn only_unread_messages_already_in_the_inbox_are_counted() {
        let inbox = [
            message("2026-08-18", MessagePriority::Normal, true),
            message("2026-08-19", MessagePriority::Normal, false),
            message("2026-08-20", MessagePriority::Normal, false),
            message("2026-08-21", MessagePriority::Normal, false),
        ];

        assert_eq!(unread_mail(&inbox, today()).unread, 2);
    }

    /// Given unread urgent mail from yesterday, and beside it a read urgent message, an unread one
    ///       of high priority and an unread urgent one dated tomorrow
    /// When the unread messages are counted
    /// Then one is urgent, and it is among the two unread
    #[test]
    fn only_unread_urgent_messages_already_in_the_inbox_are_urgent() {
        let inbox = [
            message("2026-08-19", MessagePriority::Urgent, false),
            message("2026-08-19", MessagePriority::Urgent, true),
            message("2026-08-19", MessagePriority::High, false),
            message("2026-08-21", MessagePriority::Urgent, false),
        ];

        assert_eq!(
            unread_mail(&inbox, today()),
            UnreadMail {
                unread: 2,
                urgent: 1
            }
        );
    }
}
