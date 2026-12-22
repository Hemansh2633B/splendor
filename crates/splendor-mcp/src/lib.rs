//! Native MCP over stdio; no diagnostic output is written to stdout.
use rmcp::transport::async_rw::AsyncRwTransport;
use rmcp::{model::*, service::RequestContext, ErrorData, RoleServer, ServerHandler, ServiceExt};
use splendor_operations::Engine;
use std::sync::Arc;
pub const TOOLS: &[&str] = &[
    "system.capabilities",
    "export.create",
    "export.verify",
    "jobs.list",
    "jobs.get",
    "jobs.cancel",
    "qa.submit",
    "scene.create",
    "scene.list",
    "scene.inspect",
    "scene.bounds",
    "scene.snapshot",
    "scene.diff",
    "geometry.primitive.create",
    "geometry.loft",
    "geometry.brep.feature.rebuild",
    "geometry.brep.primitive.create",
    "geometry.brep.extrude",
    "geometry.brep.revolve",
    "geometry.brep.boolean",
    "geometry.brep.inspect",
    "geometry.brep.validate",
    "geometry.brep.mass_properties",
    "geometry.brep.topology.query",
    "geometry.brep.topology.resolve",
    "geometry.brep.topology.lineage",
    "geometry.brep.face.inspect",
    "geometry.brep.edge.inspect",
    "geometry.brep.tessellate",
    "geometry.brep.export.step",
    "geometry.transform",
    "geometry.boolean",
    "geometry.inspect",
    "material.assign",
    "qa.run",
    "viewer.bundle.create",
    "viewer.bundle.list",
    "viewer.annotation.create",
    "viewer.annotation.list",
];
#[derive(Clone)]
pub struct McpServer(pub Arc<Engine>);
impl ServerHandler for McpServer {
    fn get_info(&self) -> ServerConfig {
        {
            let mut info = ServerConfig::default();
            info.capabilities = ServerCapabilities::builder().enable_tools().build();
            info
        }
    }
    async fn list_tools(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        Ok(ListToolsResult { tools: TOOLS.iter().map(|name| Tool::new(*name, format!("Splendor {name}. Scene mutations require expected_scene_version; supports canonical operation envelopes or flat arguments."), splendor_operations::tool_schema(name).as_object().unwrap().clone())).collect(), ..Default::default() })
    }
    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let engine = self.0.clone();
        let name = request.name.into_owned();
        let args = serde_json::Value::Object(request.arguments.unwrap_or_default());
        let result = tokio::task::spawn_blocking(move || engine.invoke(&name, args))
            .await
            .map_err(|_| ErrorData::internal_error("Worker panicked", None))?;
        let text = serde_json::to_string(&result)
            .map_err(|e| ErrorData::internal_error(e.to_string(), None))?;
        let content = vec![ContentBlock::text(text)];
        Ok(if result.error.is_some() {
            CallToolResult::error(content)
        } else {
            CallToolResult::success(content)
        }
        .into())
    }
}
pub async fn serve_stdio(
    engine: Arc<Engine>,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    // The engine refuses requests over `max_request_bytes`. Cap what the transport buffers for
    // one line too, with room for the JSON-RPC wrapper, spacing and string escapes.
    let max_line = 4 * engine.limits.max_request_bytes + 64 * 1024;
    let (stdin, stdout) = rmcp::transport::stdio();
    McpServer(engine.clone())
        .serve(AsyncRwTransport::new(stdin, stdout).with_max_line_length(max_line))
        .await?
        .waiting()
        .await?;
    // Finish jobs the client submitted before the process exits.
    engine.jobs.wait_idle().await;
    Ok(())
}
