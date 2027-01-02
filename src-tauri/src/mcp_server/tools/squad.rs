use super::params::{match_role_params, require_string_array_param, require_string_param};
use super::schema::build_schema;
use super::{err_result, CatalogEntry, Registrar};
use crate::mcp_server::result::success;
use crate::mcp_server::tools_impl;

pub(super) fn register_overview(routes: &mut Registrar) {
    routes.simple(
        "squad_get",
        "Squad overview with player IDs, stats, and formation",
        tools_impl::squad::squad_get,
    );
}

pub(super) fn register_set_pieces(routes: &mut Registrar) {
    routes.simple(
        "squad_auto_set_pieces",
        "Auto-assign best set-piece takers",
        tools_impl::squad::squad_auto_set_pieces,
    );
}

pub(super) fn register_lineup(routes: &mut Registrar) {
    routes.custom(
        "squad_set_formation",
        "Change formation (also reassigns outfield positions by defending ability)",
        build_schema(
            &[(
                "formation",
                "string",
                "Formation string (e.g. 4-4-2, 4-3-3, 3-5-2)",
            )],
            &["formation"],
        ),
        |ctx, args| {
            let formation = match require_string_param(args, "formation") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            match tools_impl::squad::squad_set_formation(ctx, formation) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        },
    );

    routes.custom(
        "squad_set_starting_xi",
        "Set starting eleven by player IDs (11 different eligible players of your club; refused otherwise, nothing saved)",
        build_schema(
            &[(
                "player_ids",
                "array",
                "Ordered list of 11 different player IDs of your club who are match-day eligible (all of them if the club has fewer than 11 to field)"
            )],
            &["player_ids"]
        ),
        |ctx, args| {
            let pids = parameter!(require_string_array_param(args, "player_ids"));
            match tools_impl::squad::squad_set_starting_xi(ctx, pids) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        }
    );

    routes.custom(
        "squad_set_play_style",
        "Change play style",
        build_schema(
            &[(
                "play_style",
                "string",
                "Play style: Attacking, Defensive, Possession, Counter, HighPress, Balanced",
            )],
            &["play_style"],
        ),
        |ctx, args| {
            let style = match require_string_param(args, "play_style") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            match tools_impl::squad::squad_set_play_style(ctx, style) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        },
    );
}

pub(super) fn register_roles(routes: &mut Registrar) {
    routes.custom(
        "squad_set_match_roles",
        "Set captain and set-piece takers by player ID",
        build_schema(
            &[
                ("captain", "string", "Player ID for captain"),
                ("vice_captain", "string", "Player ID for vice captain"),
                ("penalty_taker", "string", "Player ID for penalty taker"),
                ("free_kick_taker", "string", "Player ID for free kick taker"),
                ("corner_taker", "string", "Player ID for corner taker"),
            ],
            &[],
        ),
        |ctx, args| {
            let roles = parameter!(match_role_params(args));
            match tools_impl::squad::squad_set_match_roles(ctx, roles) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        },
    );

    routes.custom(
        "squad_set_player_role",
        "Set player squad role (Senior/Youth)",
        build_schema(
            &[
                ("player_id", "string", "Player entity ID"),
                ("squad_role", "string", "Squad role: Senior or Youth"),
            ],
            &["player_id", "squad_role"],
        ),
        |ctx, args| {
            let pid = match require_string_param(args, "player_id") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            let role = match require_string_param(args, "squad_role") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            match tools_impl::squad::squad_set_player_role(ctx, pid, role) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        },
    );
}

pub(super) const CATALOG: &[CatalogEntry] = &[
    (
        "squad_get",
        "Squad overview with starting XI and bench",
        "Squad",
    ),
    ("squad_set_formation", "Change formation", "Squad"),
    ("squad_set_starting_xi", "Set starting eleven", "Squad"),
    ("squad_set_play_style", "Change play style", "Squad"),
    (
        "squad_set_match_roles",
        "Set captain and set-piece takers",
        "Squad",
    ),
    (
        "squad_auto_set_pieces",
        "Auto-assign set-piece takers based on attributes",
        "Squad",
    ),
    (
        "squad_set_player_role",
        "Set player squad role (starter/substitute/reserve)",
        "Squad",
    ),
];
