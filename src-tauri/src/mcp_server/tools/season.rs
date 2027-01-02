use super::params::{require_string_param, require_u32_param};
use super::schema::{build_schema, team_id_schema};
use super::{err_result, CatalogEntry, Registrar};
use crate::mcp_server::result::success;
use crate::mcp_server::tools_impl;

const JOBS_APPLY_DESCRIPTION: &str =
    "Apply for a job. Employed managers can only move to better clubs. If a match is open, call match_finish first.";

pub(super) fn register_status(routes: &mut Registrar) {
    routes.simple(
        "season_check_complete",
        "Check if season is finished",
        tools_impl::season::season_check_complete,
    );
}

pub(super) fn register_advance(routes: &mut Registrar) {
    routes.simple(
        "season_advance",
        "Roll over a completed season, returning its summary and any dismissal. Refuses incomplete seasons; use time_advance for one day",
        tools_impl::season::season_advance
    );
}

pub(super) fn register_awards_and_jobs(routes: &mut Registrar) {
    routes.simple(
        "season_board_expectation",
        "The board's target for your league season and where you stand against it",
        tools_impl::season::season_board_expectation,
    );
    routes.simple(
        "season_get_awards",
        "Get end-of-season awards",
        tools_impl::season::season_get_awards,
    );
    routes.custom(
        "season_get_league_awards",
        "Get the award winners recorded for one league's finished season",
        build_schema(
            &[
                (
                    "competition_id",
                    "string",
                    "The league's id. An id with no awards that season is answered with the ids that have some"
                ),
                (
                    "season",
                    "integer",
                    "The league's own season, as recorded when it finished"
                )
            ],
            &["competition_id", "season"]
        ),
        |ctx, args| {
            let competition_id = match require_string_param(args, "competition_id") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            let season = match require_u32_param(args, "season") {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            match tools_impl::season::season_get_league_awards(ctx, competition_id, season) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        }
    );
    routes.simple("jobs_available", "List available job openings, each with what its board would ask of you. Employed managers see only clubs that are a step up in reputation.", tools_impl::season::jobs_available);
}

pub(super) fn register_application(routes: &mut Registrar) {
    routes.id(
        "jobs_apply",
        JOBS_APPLY_DESCRIPTION,
        team_id_schema(),
        "team_id",
        tools_impl::season::jobs_apply,
    );
}

pub(super) const CATALOG: &[CatalogEntry] = &[
    (
        "season_check_complete",
        "Check if season is complete and ready to advance",
        "Season",
    ),
    (
        "season_advance",
        "Roll over a completed season (may be fired); use time_advance for one day",
        "Season",
    ),
    ("season_get_awards", "Get end-of-season awards", "Season"),
    (
        "season_get_league_awards",
        "Get the award winners recorded for one league's finished season",
        "Season",
    ),
    (
        "season_board_expectation",
        "The board's target for your league season (place or points), your progress, whether \
             you are on course, and what the board blames for any fall; check it before the board \
             warns you",
        "Season",
    ),
];

pub(super) const JOBS: &[CatalogEntry] = &[
    ("jobs_available", "List current job openings", "Jobs"),
    ("jobs_apply", JOBS_APPLY_DESCRIPTION, "Jobs"),
];
