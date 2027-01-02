use super::params::{require_i64_param, require_string_param};
use super::schema::{build_schema, staff_id_schema};
use super::{err_result, CatalogEntry, Registrar};
use crate::mcp_server::result::success;
use crate::mcp_server::tools_impl;

pub(super) fn register_staff_list(routes: &mut Registrar) {
    routes.simple(
        "staff_get",
        "List all staff (your team + available)",
        tools_impl::club::staff_get,
    );
}

pub(super) fn register_board(routes: &mut Registrar) {
    routes.simple(
        "club_request_board_support",
        "Request board financial support",
        tools_impl::club::club_request_board_support,
    );
    routes.simple(
        "club_request_marketing",
        "Request marketing campaign",
        tools_impl::club::club_request_marketing,
    );
    routes.simple(
        "club_request_sponsor_pitch",
        "Request sponsor pitch",
        tools_impl::club::club_request_sponsor_pitch,
    );
    routes.custom(
        "club_reallocate_board_envelopes",
        "Move weekly wage permission against the transfer limit without posting cash. Positive wage_delta_weekly raises the wage cap and cuts the transfer limit by 52× that amount.",
        build_schema(
            &[(
                "wage_delta_weekly",
                "integer",
                "Weekly wage-cap change in euros (negative returns permission to transfers)"
            )],
            &["wage_delta_weekly"]
        ),
        |ctx, args| {
            let wage_delta_weekly = match require_i64_param(args, "wage_delta_weekly") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            match tools_impl::club::club_reallocate_board_envelopes(ctx, wage_delta_weekly) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        }
    );
}

pub(super) fn register_staff_changes(routes: &mut Registrar) {
    routes.id(
        "staff_hire",
        "Hire an unattached staff member",
        staff_id_schema(),
        "staff_id",
        tools_impl::club::staff_hire,
    );
    routes.id(
        "staff_release",
        "Release a staff member",
        staff_id_schema(),
        "staff_id",
        tools_impl::club::staff_release,
    );
}

pub(super) fn register_facility(routes: &mut Registrar) {
    routes.custom(
        "club_upgrade_facility",
        "Upgrade a facility level",
        build_schema(
            &[("facility", "string", "Facility name to upgrade")],
            &["facility"],
        ),
        |ctx, args| {
            let facility = match require_string_param(args, "facility") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            match tools_impl::club::club_upgrade_facility(ctx, facility) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        },
    );
}

pub(super) const CATALOG: &[CatalogEntry] = &[
    ("club_upgrade_facility", "Upgrade a club facility", "Club"),
    (
        "club_reallocate_board_envelopes",
        "Reallocate weekly wage permission against the transfer limit without moving cash",
        "Club",
    ),
    (
        "club_request_board_support",
        "Request board support for transfer budget or wage bill",
        "Club",
    ),
    (
        "club_request_marketing",
        "Request marketing campaign",
        "Club",
    ),
    (
        "club_request_sponsor_pitch",
        "Request sponsor pitch",
        "Club",
    ),
    ("staff_hire", "Hire staff member", "Club"),
    ("staff_release", "Release staff member", "Club"),
    (
        "staff_get",
        "List all staff (your team + available)",
        "Club",
    ),
];
