use std::future::Future;
use std::sync::Arc;

use rmcp::handler::server::tool::ToolCallContext;
use rmcp::model::{Implementation, ServerCapabilities};
use rmcp::service::{MaybeSendFuture, RequestContext};
use rmcp::{ErrorData as McpError, RoleServer, ServerHandler};

use crate::mcp_server::config::McpConfig;
use crate::mcp_server::context::McpContext;
use crate::mcp_server::tools::OfmToolRouter;

/// The MCP server handler for OpenFoot Manager.
///
/// Implements `rmcp::ServerHandler` which routes incoming `tools/call` requests
/// to the appropriate tool function via the `ToolRouter`.
#[derive(Clone)]
pub struct OfmMcpHandler {
    context: Arc<McpContext>,
    tool_router: OfmToolRouter,
}

impl OfmMcpHandler {
    pub fn new(
        config: McpConfig,
        state_manager: Arc<ofm_core::state::StateManager>,
        save_manager_state: Arc<crate::SaveManagerState>,
        app_handle: tauri::AppHandle,
    ) -> Self {
        // Build tool router, respecting disabled tools from config
        let disabled = config.hidden_tools();
        let context = Arc::new(McpContext {
            state_manager,
            save_manager_state,
            app_handle,
            config,
        });

        let tool_router = crate::mcp_server::tools::build_tool_router(&context.config, &disabled);

        Self {
            context,
            tool_router,
        }
    }
}

/// The package version, with the sources the binary was built from as semver build metadata
/// (`0.3.0+<revision>`), so a client can tell a stale binary from a current one.
fn server_version() -> String {
    crate::build_info::build_version()
}

impl ServerHandler for OfmMcpHandler {
    fn get_info(&self) -> rmcp::model::ServerConfig {
        let capabilities = ServerCapabilities::builder().enable_tools().build();
        rmcp::model::ServerConfig::new(capabilities).with_server_info(Implementation::new(
            "OpenFoot Manager MCP Server",
            server_version(),
        ))
    }

    fn list_tools(
        &self,
        _request: Option<rmcp::model::PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> impl Future<Output = Result<rmcp::model::ListToolsResult, McpError>> + MaybeSendFuture + '_
    {
        let tools = self.tool_router.list_all();
        std::future::ready(Ok(rmcp::model::ListToolsResult {
            tools,
            ..Default::default()
        }))
    }

    fn call_tool(
        &self,
        request: rmcp::model::CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> impl Future<Output = Result<rmcp::model::CallToolResponse, McpError>> + MaybeSendFuture + '_
    {
        // ToolCallContext borrows the service, so we need to pass &Arc<McpContext>
        // which our context field is. The borrow lives as long as self.
        let tool_call_context = ToolCallContext::new(&self.context, request, context);
        async move { self.tool_router.call(tool_call_context).await }
    }

    fn get_tool(&self, name: &str) -> Option<rmcp::model::Tool> {
        self.tool_router.get(name).cloned()
    }
}
