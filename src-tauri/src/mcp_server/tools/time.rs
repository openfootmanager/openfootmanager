use super::params::optional_flag_param;
use super::schema::build_schema;
use super::{err_result, CatalogEntry, Registrar};
use crate::mcp_server::result::success;
use crate::mcp_server::tools_impl;
use std::sync::Arc;

/// The parameter with which an agent goes past the warnings that stop `time_advance`.
const CONTINUE_ANYWAY: &str = "continue_anyway";

fn time_advance_schema() -> Arc<serde_json::Map<String, serde_json::Value>> {
    build_schema(
        &[(
            CONTINUE_ANYWAY,
            "boolean",
            "Optional, default false. True goes past the warnings time_advance refuses on; read them first",
        )],
        &[],
    )
}

pub(super) fn register_advance(routes: &mut Registrar) {
    routes.custom(
        "time_advance",
        "Advance one day (match forced to delegate mode). Includes round summary on match days. Refuses while a warning stands and lists the warnings: resolve them, or set continue_anyway to go past them",
        time_advance_schema(),
        |ctx, args| {
            let continue_anyway = match optional_flag_param(args, CONTINUE_ANYWAY) {
                Ok(v) => v,
                Err(e) => return Ok(e),
            };
            match tools_impl::time::time_advance(ctx, continue_anyway) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        }
    );
}

pub(super) fn register_match_day(routes: &mut Registrar) {
    routes.simple(
        "time_skip_to_match_day",
        "Fast-forward to next fixture",
        tools_impl::time::time_skip_to_match_day,
    );
    routes.simple(
        "time_check_blockers",
        "Check if anything blocks time advancement",
        tools_impl::time::time_check_blockers,
    );
}

pub(super) const CATALOG: &[CatalogEntry] = &[
    (
        "time_advance",
        "Advance one day; refuses on a standing warning unless continue_anyway is true",
        "Time",
    ),
    (
        "time_skip_to_match_day",
        "Fast-forward to next match day",
        "Time",
    ),
    (
        "time_check_blockers",
        "Check if anything blocks time advancement",
        "Time",
    ),
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mcp_server::tools::tool_catalog;

    /// Given an agent reading what `time_advance` offers
    /// When it reads the schema and the catalog entry
    /// Then both name `continue_anyway`, and the schema does not require it.
    #[test]
    fn time_advance_tells_agents_they_may_continue_anyway() {
        let schema = time_advance_schema();
        let (_, description, _) = tool_catalog()
            .into_iter()
            .find(|(name, _, _)| *name == "time_advance")
            .expect("the catalog lists time_advance");

        assert_eq!(schema["properties"][CONTINUE_ANYWAY]["type"], "boolean");
        assert_eq!(schema.get("required"), None);
        assert!(description.contains(CONTINUE_ANYWAY), "{description}");
    }
}
