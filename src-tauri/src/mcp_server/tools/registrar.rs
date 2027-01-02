use std::sync::Arc;

use mcp_results::ToolResult;
use rmcp::handler::server::tool::ToolRoute;
use rmcp::model::{CallToolResult, JsonObject, Tool};

use super::err_result;
use super::params::require_string_param;
use super::schema::empty_input_schema;
use crate::mcp_server::context::McpContext;
use crate::mcp_server::result::success;

#[derive(Default)]
pub(super) struct Registrar {
    routes: Vec<ToolRoute<Arc<McpContext>>>,
}

impl Registrar {
    pub(super) fn into_routes(self) -> Vec<ToolRoute<Arc<McpContext>>> {
        self.routes
    }

    pub(super) fn simple<T: ToolResult + 'static>(
        &mut self,
        name: &'static str,
        description: &'static str,
        run: fn(Arc<McpContext>) -> Result<T, String>,
    ) {
        self.add(simple_tool(name, description), move |ctx, _| {
            match run(ctx) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        });
    }

    pub(super) fn id<T: ToolResult + 'static>(
        &mut self,
        name: &'static str,
        description: &'static str,
        schema: Arc<JsonObject>,
        key: &'static str,
        run: fn(Arc<McpContext>, String) -> Result<T, String>,
    ) {
        self.add(Tool::new(name, description, schema), move |ctx, args| {
            let id = parameter!(require_string_param(args, key));
            match run(ctx, id) {
                Ok(value) => Ok(success(value)),
                Err(e) => Ok(err_result(&e)),
            }
        });
    }

    pub(super) fn custom(
        &mut self,
        name: &'static str,
        description: &'static str,
        schema: Arc<JsonObject>,
        run: impl FnOnce(Arc<McpContext>, &Option<JsonObject>) -> Result<CallToolResult, rmcp::ErrorData>
            + Clone
            + Send
            + Sync
            + 'static,
    ) {
        self.add(Tool::new(name, description, schema), run);
    }

    fn add(
        &mut self,
        tool: Tool,
        run: impl FnOnce(Arc<McpContext>, &Option<JsonObject>) -> Result<CallToolResult, rmcp::ErrorData>
            + Clone
            + Send
            + Sync
            + 'static,
    ) {
        self.routes.push(ToolRoute::new_dyn(tool, move |call| {
            // The server supplies its shared context with each call. Listing routes needs no app.
            let ctx = Arc::clone(call.service);
            let run = run.clone();
            let args = call.arguments;
            Box::pin(complete(async move { run(ctx, &args) }))
        }));
    }
}

fn simple_tool(name: &'static str, description: &'static str) -> Tool {
    Tool::new(name, description, empty_input_schema())
}

/// A tool answers in one go, never with a task to poll for later.
async fn complete(
    call: impl std::future::Future<Output = Result<rmcp::model::CallToolResult, rmcp::ErrorData>>,
) -> Result<rmcp::model::CallToolResponse, rmcp::ErrorData> {
    call.await.map(Into::into)
}
