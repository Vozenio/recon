mod catalog;
pub(crate) use catalog::BuiltinToolSet;
#[cfg(test)]
pub use catalog::count;
#[cfg(test)]
use catalog::group_counts;
#[cfg(test)]
use catalog::*;
use catalog::{SPECS, check, describe};
pub use catalog::{builtin_tools, is_builtin};

use super::bridge::Bridge;
use super::failure::ToolFailure;
use crate::{diff, format, inspect};
use rmcp::model::{
    CacheScope, CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock,
    GetPromptRequestParams, GetPromptResponse, GetPromptResult, Implementation, ListPromptsResult,
    ListResourceTemplatesResult, ListResourcesResult, ListToolsResult, PaginatedRequestParams,
    Prompt, PromptArgument, PromptMessage, ReadResourceRequestParams, ReadResourceResponse,
    ReadResourceResult, Resource, ResourceContents, ResourceTemplate, Role, ServerCapabilities,
    ServerConfig, Tool, ToolAnnotations,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData, RoleServer, ServerHandler};
use serde_json::{Map, Value, json};
use std::borrow::Cow;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
static NEXT_CALL: AtomicU64 = AtomicU64::new(1);
#[derive(Clone)]
pub struct Tools {
    bridge: Bridge,
    client: Arc<std::sync::Mutex<String>>,
}
impl Tools {
    pub fn new(bridge: Bridge) -> Self {
        Self {
            bridge,
            client: Arc::new(std::sync::Mutex::new("agent".to_string())),
        }
    }
    fn client_name(&self) -> String {
        self.client
            .lock()
            .map(|name| name.clone())
            .unwrap_or_default()
    }
}

mod arguments;
mod findings;
mod observations;
mod projects;
mod protocol;
mod proxy;
mod resources;
mod results;
mod traffic;
mod transforms;
use arguments::*;
use resources::*;
use results::*;

#[cfg(test)]
mod tests;
