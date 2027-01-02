use super::params::{
    optional_bool_param, optional_text_param, optional_u64_param, require_bool_param,
    require_string_param, require_u32_param, require_u64_param,
};
use super::schema::{build_schema, player_id_schema};
use super::{err_result, CatalogEntry, Registrar};
use crate::mcp_server::result::success;
use crate::mcp_server::tools_impl;

pub(super) fn register_listings(routes: &mut Registrar) {
    routes.id(
        "transfer_toggle_listed",
        "Toggle player transfer-listed status",
        player_id_schema(),
        "player_id",
        tools_impl::transfers::transfer_toggle_listed,
    );
    routes.id(
        "transfer_toggle_loan",
        "Toggle player loan-listed status",
        player_id_schema(),
        "player_id",
        tools_impl::transfers::transfer_toggle_loan,
    );
}

pub(super) fn register_bids(routes: &mut Registrar) {
    routes.custom(
        "transfer_make_bid",
        "Make a transfer bid; includes negotiation feedback",
        build_schema(
            &[
                ("player_id", "string", "Player entity ID to bid on"),
                ("fee", "integer", "Transfer fee amount"),
            ],
            &["player_id", "fee"],
        ),
        |ctx, args| {
            let pid = match require_string_param(args, "player_id") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            let fee = match require_u64_param(args, "fee") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            match tools_impl::transfers::transfer_make_bid(ctx, pid, fee) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        },
    );

    routes.custom(
        "transfer_preview_bid",
        "Preview financial impact of a transfer bid",
        build_schema(
            &[
                ("player_id", "string", "Player entity ID"),
                ("fee", "integer", "Proposed transfer fee"),
            ],
            &["player_id", "fee"],
        ),
        |ctx, args| {
            let pid = match require_string_param(args, "player_id") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            let fee = match require_u64_param(args, "fee") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            match tools_impl::transfers::transfer_preview_bid(ctx, pid, fee) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        },
    );
}

pub(super) fn register_responses(routes: &mut Registrar) {
    routes.custom(
        "transfer_respond_to_offer",
        "Accept/reject an incoming offer",
        build_schema(
            &[
                ("player_id", "string", "Player entity ID"),
                ("offer_id", "string", "Offer ID to respond to"),
                ("accept", "boolean", "True to accept, false to reject"),
            ],
            &["player_id", "offer_id", "accept"],
        ),
        |ctx, args| {
            let pid = match require_string_param(args, "player_id") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            let oid = match require_string_param(args, "offer_id") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            let accept = match require_bool_param(args, "accept") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            match tools_impl::transfers::transfer_respond_to_offer(ctx, pid, oid, accept) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        },
    );

    routes.custom(
        "transfer_counter_offer",
        "Counter an incoming transfer offer",
        build_schema(
            &[
                ("player_id", "string", "Player entity ID"),
                ("offer_id", "string", "Offer ID to counter"),
                ("requested_fee", "integer", "Counter-offer fee amount"),
            ],
            &["player_id", "offer_id", "requested_fee"],
        ),
        |ctx, args| {
            let pid = match require_string_param(args, "player_id") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            let oid = match require_string_param(args, "offer_id") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            let fee = match require_u64_param(args, "requested_fee") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            match tools_impl::transfers::transfer_counter_offer(ctx, pid, oid, fee) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        },
    );
}

pub(super) fn register_market(routes: &mut Registrar) {
    routes.custom(
        "transfer_market_browse",
        "Browse the transfer/loan market with optional filters; a player shows only the rating and wage your club may see",
        build_schema(
            &[
                ("position", "string", "Filter by position (e.g. GK, CB, ST)"),
                ("max_price", "integer", "Max annual wage (52 x the weekly wage your club may see; a player whose wage is hidden never matches)"),
                (
                    "listed_only",
                    "boolean",
                    "Only show transfer/loan listed players"
                ),
            ],
            &[]
        ),
        |ctx, args| {
            let pos = parameter!(optional_text_param(args, "position"));
            let max_price = parameter!(optional_u64_param(args, "max_price"));
            let listed_only = parameter!(optional_bool_param(args, "listed_only"));
            match tools_impl::transfers::transfer_market_browse(ctx, pos, max_price, listed_only) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        }
    );
}

pub(super) fn register_free_agents(routes: &mut Registrar) {
    routes.custom(
        "transfer_free_agent_offer",
        "Offer contract to a free agent",
        build_schema(
            &[
                ("player_id", "string", "Player entity ID"),
                ("weekly_wage", "integer", "Offered weekly wage"),
                ("contract_years", "integer", "Contract length in years"),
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
            match tools_impl::transfers::transfer_free_agent_offer(ctx, pid, wage, years) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        },
    );

    routes.custom(
        "transfer_free_agent_preview",
        "Preview free agent contract financial impact",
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
            match tools_impl::transfers::transfer_free_agent_preview(ctx, pid, wage) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        },
    );
}

pub(super) const CATALOG: &[CatalogEntry] = &[
    (
        "transfer_market_browse",
        "Browse transfer market",
        "Transfers",
    ),
    ("transfer_make_bid", "Make a transfer bid", "Transfers"),
    (
        "transfer_preview_bid",
        "Preview financial impact of a transfer bid",
        "Transfers",
    ),
    (
        "transfer_respond_to_offer",
        "Accept or reject a transfer offer",
        "Transfers",
    ),
    (
        "transfer_counter_offer",
        "Counter a transfer offer",
        "Transfers",
    ),
    (
        "transfer_toggle_listed",
        "Toggle transfer-listed status",
        "Transfers",
    ),
    (
        "transfer_toggle_loan",
        "Toggle loan-listed status",
        "Transfers",
    ),
    (
        "transfer_free_agent_offer",
        "Sign a free agent",
        "Transfers",
    ),
    (
        "transfer_free_agent_preview",
        "Preview financial impact of signing a free agent",
        "Transfers",
    ),
];
