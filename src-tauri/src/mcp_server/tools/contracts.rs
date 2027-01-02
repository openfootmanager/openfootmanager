use super::params::{
    optional_player_ids, optional_text_param, require_string_param, require_u32_param,
};
use super::schema::{build_schema, player_id_schema};
use super::{err_result, CatalogEntry, Registrar};
use crate::mcp_server::result::success;
use crate::mcp_server::tools_impl;

pub(super) fn register_termination(routes: &mut Registrar) {
    routes.id(
        "contract_clear_exit_intent",
        "Remove exit intent from contract",
        player_id_schema(),
        "player_id",
        tools_impl::contracts::contract_clear_exit_intent,
    );
    routes.id(
        "contract_preview_termination",
        "Preview cost of terminating contract",
        player_id_schema(),
        "player_id",
        tools_impl::contracts::contract_preview_termination,
    );
    routes.id(
        "contract_terminate",
        "Terminate contract immediately",
        player_id_schema(),
        "player_id",
        tools_impl::contracts::contract_terminate,
    );
}

pub(super) fn register_renewals(routes: &mut Registrar) {
    routes.custom(
        "contract_propose_renewal",
        "Propose contract renewal; includes negotiation feedback",
        build_schema(
            &[
                ("player_id", "string", "Player entity ID"),
                ("weekly_wage", "integer", "Proposed weekly wage"),
                (
                    "contract_years",
                    "integer",
                    "Proposed contract length in years",
                ),
            ],
            &["player_id", "weekly_wage", "contract_years"],
        ),
        |ctx, args| {
            let pid = match require_string_param(args, "player_id") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            let wage = match require_u32_param(args, "weekly_wage") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            let years = match require_u32_param(args, "contract_years") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            match tools_impl::contracts::contract_propose_renewal(ctx, pid, wage, years) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        },
    );

    routes.custom(
        "contract_delegate_renewals",
        "Delegate contract renewals to assistant",
        build_schema(
            &[
                (
                    "player_ids",
                    "array",
                    "Player IDs to renew (omit for all expiring)",
                ),
                (
                    "max_wage_increase_pct",
                    "integer",
                    "Max wage increase percentage",
                ),
                ("max_contract_years", "integer", "Max contract years"),
            ],
            &["max_wage_increase_pct", "max_contract_years"],
        ),
        |ctx, args| {
            let pids = parameter!(optional_player_ids(args));
            let max_pct = match require_u32_param(args, "max_wage_increase_pct") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            let max_years = match require_u32_param(args, "max_contract_years") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            match tools_impl::contracts::contract_delegate_renewals(ctx, pids, max_pct, max_years) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        },
    );
}

pub(super) fn register_preview_and_exit(routes: &mut Registrar) {
    routes.custom(
        "contract_preview_renewal",
        "Preview renewal financial impact",
        build_schema(
            &[
                ("player_id", "string", "Player entity ID"),
                ("weekly_wage", "integer", "Proposed weekly wage"),
            ],
            &["player_id", "weekly_wage"],
        ),
        |ctx, args| {
            let pid = match require_string_param(args, "player_id") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            let wage = match require_u32_param(args, "weekly_wage") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            match tools_impl::contracts::contract_preview_renewal(ctx, pid, wage) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        },
    );

    routes.custom(
        "contract_set_exit_intent",
        "Mark contract to let expire",
        build_schema(
            &[
                ("player_id", "string", "Player entity ID"),
                ("reason", "string", "Optional reason for exit intent"),
            ],
            &["player_id"],
        ),
        |ctx, args| {
            let pid = match require_string_param(args, "player_id") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            let reason = parameter!(optional_text_param(args, "reason"));
            match tools_impl::contracts::contract_set_exit_intent(ctx, pid, reason) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        },
    );
}

pub(super) const CATALOG: &[CatalogEntry] = &[
    (
        "contract_propose_renewal",
        "Propose contract renewal",
        "Contracts",
    ),
    (
        "contract_delegate_renewals",
        "Delegate contract renewals to staff",
        "Contracts",
    ),
    (
        "contract_set_exit_intent",
        "Set exit intent on a player contract",
        "Contracts",
    ),
    (
        "contract_clear_exit_intent",
        "Clear exit intent on a player contract",
        "Contracts",
    ),
    (
        "contract_terminate",
        "Terminate a player contract",
        "Contracts",
    ),
    (
        "contract_preview_renewal",
        "Preview financial impact of contract renewal",
        "Contracts",
    ),
    (
        "contract_preview_termination",
        "Preview cost of terminating contract",
        "Contracts",
    ),
];
