//! Persisted launch policy that Assignments and pinned Checks keep from their Agent Profile.
//! Forge no longer authors, registers or selects Agent Profiles; these are stored snapshots.
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Pi reasoning effort recorded on a historical Agent Profile revision.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThinkingLevel {
    Off,
    Minimal,
    Low,
    Medium,
    High,
    Xhigh,
}

/// Canonical selected file and its narrow SHA-256 coverage.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DirectResource {
    pub name: String,
    pub path: PathBuf,
    pub sha256: String,
}

/// A selected MCP entry. Configuration is persisted, not reread from ambient settings.
/// Debug intentionally omits launch configuration, which may contain credentials.
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct McpResource {
    pub name: String,
    pub path: PathBuf,
    pub configuration: serde_json::Value,
    pub sha256: String,
}
impl std::fmt::Debug for McpResource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("McpResource")
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

/// Shared immutable boundary for preview, registration, preflight and runtime loading.
/// It freezes policy, not dependencies, services, credentials or runtime versions.
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ResolvedLaunchPolicy {
    pub version: u32,
    pub runtime: String,
    pub model: String,
    /// Absent only on historical registered revisions; never infer a default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking_level: Option<ThinkingLevel>,
    pub tools: Vec<String>,
    pub behavior: String,
    pub skills: Vec<DirectResource>,
    pub extensions: Vec<DirectResource>,
    pub mcp_servers: Vec<McpResource>,
}
impl std::fmt::Debug for ResolvedLaunchPolicy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ResolvedLaunchPolicy")
            .field("version", &self.version)
            .field("runtime", &self.runtime)
            .field("thinking_level", &self.thinking_level)
            .field("skills", &self.skills)
            .field("extensions", &self.extensions)
            .field("mcp_servers", &self.mcp_servers)
            .finish_non_exhaustive()
    }
}
