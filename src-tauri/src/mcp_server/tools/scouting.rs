use super::params::{require_string_param, youth_search_params};
use super::schema::{assignment_id_schema, build_schema};
use super::{err_result, CatalogEntry, Registrar};
use crate::mcp_server::result::success;
use crate::mcp_server::tools_impl;

pub(super) fn register_reports(routes: &mut Registrar) {
    routes.simple(
        "scout_get_reports",
        "Get completed scout reports",
        tools_impl::scouting::scout_get_reports,
    );
}

pub(super) fn register_cancellation(routes: &mut Registrar) {
    routes.id(
        "scout_youth_cancel",
        "Cancel youth scouting",
        assignment_id_schema(),
        "assignment_id",
        tools_impl::scouting::scout_youth_cancel,
    );
}

pub(super) fn register_assignments(routes: &mut Registrar) {
    routes.custom(
        "scout_send",
        "Send scout to report on a player",
        build_schema(
            &[
                ("scout_id", "string", "Staff member ID to send"),
                ("player_id", "string", "Player ID to scout"),
            ],
            &["scout_id", "player_id"],
        ),
        |ctx, args| {
            let sid = match require_string_param(args, "scout_id") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            let pid = match require_string_param(args, "player_id") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            match tools_impl::scouting::scout_send(ctx, sid, pid) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        },
    );

    routes.custom(
        "scout_youth_start",
        "Start youth scouting assignment",
        build_schema(
            &[
                ("scout_id", "string", "Staff member ID"),
                (
                    "region",
                    "string",
                    "Scouting region: Domestic or International",
                ),
                (
                    "objective",
                    "string",
                    "Scouting objective: Balanced, HighPotential, ReadySoon",
                ),
                (
                    "target_position",
                    "string",
                    "Target position (GK, DF, MF, FW)",
                ),
            ],
            &["scout_id"],
        ),
        |ctx, args| {
            let sid = match require_string_param(args, "scout_id") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            let [region, objective, target_position] = parameter!(youth_search_params(args));
            match tools_impl::scouting::scout_youth_start(
                ctx,
                sid,
                region,
                objective,
                target_position,
            ) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        },
    );
}

pub(super) fn register_reassignment(routes: &mut Registrar) {
    routes.custom(
        "scout_youth_reassign",
        "Reassign youth scouting parameters",
        build_schema(
            &[
                ("assignment_id", "string", "Assignment ID"),
                ("scout_id", "string", "New staff member ID"),
            ],
            &["assignment_id", "scout_id"],
        ),
        |ctx, args| {
            let aid = match require_string_param(args, "assignment_id") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            let sid = match require_string_param(args, "scout_id") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            match tools_impl::scouting::scout_youth_reassign(ctx, aid, sid) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        },
    );
}

pub(super) const CATALOG: &[CatalogEntry] = &[
    (
        "scout_youth_start",
        "Start youth scouting assignment",
        "Scouting",
    ),
    (
        "scout_youth_cancel",
        "Cancel youth scouting assignment",
        "Scouting",
    ),
    (
        "scout_youth_reassign",
        "Reassign youth scouting parameters",
        "Scouting",
    ),
    (
        "scout_get_reports",
        "Get completed scout reports",
        "Scouting",
    ),
    ("scout_send", "Send scout to report on a player", "Scouting"),
];
