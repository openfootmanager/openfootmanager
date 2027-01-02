use super::params::{
    optional_bool_param, optional_text_param, optional_u64_param, require_string_param,
};
use super::schema::{build_schema, message_id_schema};
use super::{err_result, CatalogEntry, Registrar};
use crate::mcp_server::result::success;
use crate::mcp_server::tools_impl;

const INBOX_RESOLVE_ACTION_DESCRIPTION: &str =
    "Answer a message using message_id, action_id and, for a choice, option_id from inbox_get_messages. During a match you can decline a job or answer other messages. Call match_finish before accepting a job.";

pub(super) fn register_bulk_actions(routes: &mut Registrar) {
    routes.simple(
        "inbox_mark_all_read",
        "Mark all messages as read",
        tools_impl::inbox::inbox_mark_all_read,
    );
    routes.simple(
        "inbox_clear_old",
        "Clear old messages",
        tools_impl::inbox::inbox_clear_old,
    );
}

pub(super) fn register_message_actions(routes: &mut Registrar) {
    routes.id(
        "inbox_mark_read",
        "Mark a message as read",
        message_id_schema(),
        "message_id",
        tools_impl::inbox::inbox_mark_read,
    );
    routes.id(
        "inbox_delete",
        "Delete a message",
        message_id_schema(),
        "message_id",
        tools_impl::inbox::inbox_delete,
    );
}

pub(super) fn register_messages(routes: &mut Registrar) {
    routes.custom(
        "inbox_get_messages",
        "Get messages in words (subject, body, sender), filterable by category and read status. Each message lists its actions with the action and option ids inbox_resolve_action takes",
        build_schema(
            &[
                ("category", "string", "Filter by message category"),
                ("unread_only", "boolean", "Show only unread messages")
            ],
            &[]
        ),
        |ctx, args| {
            let category = parameter!(optional_text_param(args, "category"));
            let unread_only = parameter!(optional_bool_param(args, "unread_only"));
            match tools_impl::inbox::inbox_get_messages(ctx, category, unread_only) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        }
    );

    routes.custom(
        "inbox_get_archived",
        "Get archived messages (read mail older than 180 days), newest first, one page at a time",
        build_schema(
            &[
                (
                    "before_date",
                    "string",
                    "Continue after this date (from the previous page)",
                ),
                (
                    "before_id",
                    "string",
                    "Continue after this message id (from the previous page)",
                ),
                (
                    "limit",
                    "integer",
                    "Messages per page (default 50, at most 200)",
                ),
            ],
            &[],
        ),
        |ctx, args| {
            let before_date = parameter!(optional_text_param(args, "before_date"));
            let before_id = parameter!(optional_text_param(args, "before_id"));
            let limit = parameter!(optional_u64_param(args, "limit"));
            match tools_impl::inbox::inbox_get_archived(ctx, before_date, before_id, limit) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        },
    );
}

pub(super) fn register_reply(routes: &mut Registrar) {
    routes.custom(
        "inbox_resolve_action",
        INBOX_RESOLVE_ACTION_DESCRIPTION,
        build_schema(
            &[
                ("message_id", "string", "Message ID"),
                ("action_id", "string", "Action ID within the message"),
                ("option_id", "string", "Option ID (if action has choices)"),
            ],
            &["message_id", "action_id"],
        ),
        |ctx, args| {
            let mid = match require_string_param(args, "message_id") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            let aid = match require_string_param(args, "action_id") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            let oid = parameter!(optional_text_param(args, "option_id"));
            match tools_impl::inbox::inbox_resolve_action(ctx, mid, aid, oid) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        },
    );
}

pub(super) const CATALOG: &[CatalogEntry] = &[
    (
        "inbox_get_messages",
        "Get inbox messages with their text and the action and option ids to resolve them",
        "Inbox",
    ),
    (
        "inbox_get_archived",
        "Get archived (older, read) inbox messages",
        "Inbox",
    ),
    ("inbox_mark_read", "Mark message as read", "Inbox"),
    ("inbox_mark_all_read", "Mark all messages as read", "Inbox"),
    ("inbox_delete", "Delete a message", "Inbox"),
    ("inbox_clear_old", "Clear old messages", "Inbox"),
    (
        "inbox_resolve_action",
        INBOX_RESOLVE_ACTION_DESCRIPTION,
        "Inbox",
    ),
];
