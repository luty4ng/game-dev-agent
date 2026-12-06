//! MCP client manager based on `rmcp` supporting stdio and Streamable HTTP/SSE transports.

pub mod manager;
pub mod presets;

pub use manager::{DiscoveredMcpTool, McpManager, McpServerRuntime};
pub use presets::{McpPresetTemplate, builtin_mcp_presets, parse_external_mcp_json};
