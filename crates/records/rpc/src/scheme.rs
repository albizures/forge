//! The Board's Scheme Versions: registering a Scheme file's text, checking it, listing the
//! versions and showing one (ADR-0018).
use crate::SchemeVersionResponse;
pub use forge_records_app::scheme::SCHEME_NAME;
use forge_records_app::{
    scheme::{Problems, SchemeDefinition, SchemeVersionId},
    scheme_versions::{SchemeVersionListing, StoredSchemeVersion},
};
use jsonrpsee::{core::RpcResult, proc_macros::rpc};
use serde::{Deserialize, Serialize};

/// Scheme Versions. Served as `scheme_register`, `scheme_check`, `scheme_list` and
/// `scheme_show`.
#[rpc(client, server, namespace = "scheme")]
pub trait SchemeApi {
    /// Registers a Scheme file's text as the next Scheme Version, and answers which it became.
    #[method(name = "register")]
    async fn register(&self, request: SchemeTextRequest) -> RpcResult<SchemeVersionResponse>;
    /// Runs every check `register` runs, then rolls back: the version it would become.
    #[method(name = "check")]
    async fn check(&self, request: SchemeTextRequest) -> RpcResult<SchemeVersionResponse>;
    /// Every Scheme Version, oldest first.
    #[method(name = "list")]
    async fn list(&self) -> RpcResult<SchemeListResponse>;
    /// One Scheme Version, the Current Scheme Version when no version is named.
    #[method(name = "show")]
    async fn show(&self, request: SchemeShowRequest) -> RpcResult<SchemeShowResponse>;
}

/// A Scheme file's text, as the CLI read it.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SchemeTextRequest {
    pub text: String,
}

/// Names a Scheme Version; without `version`, the current one.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SchemeShowRequest {
    pub name: String,
    #[serde(default)]
    pub version: Option<u32>,
}

impl From<SchemeVersionId> for SchemeVersionResponse {
    fn from(id: SchemeVersionId) -> Self {
        Self {
            name: id.name,
            version: id.version,
        }
    }
}

/// Every Scheme Version, oldest first.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SchemeListResponse {
    pub versions: Vec<SchemeListingResponse>,
}

/// One line of `scheme list`.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SchemeListingResponse {
    pub name: String,
    pub version: u32,
    /// UTC, as ISO 8601.
    pub registered_at: String,
    pub built_in: bool,
    pub current: bool,
    /// Records pinned to it that are not Done.
    pub open_records: u64,
}
impl SchemeListingResponse {
    /// The version it lists.
    #[must_use]
    pub fn id(&self) -> SchemeVersionResponse {
        SchemeVersionResponse {
            name: self.name.clone(),
            version: self.version,
        }
    }
}
impl From<SchemeVersionListing> for SchemeListingResponse {
    fn from(listed: SchemeVersionListing) -> Self {
        Self {
            name: listed.id.name,
            version: listed.id.version,
            registered_at: listed.registered_at,
            built_in: listed.built_in,
            current: listed.current,
            open_records: listed.open_records,
        }
    }
}

/// One Scheme Version: its canonical definition as JSON and as a Scheme file, and the text it
/// was registered from.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SchemeShowResponse {
    pub name: String,
    pub version: u32,
    /// UTC, as ISO 8601.
    pub registered_at: String,
    pub built_in: bool,
    pub current: bool,
    /// The stored canonical definition, with every default written out.
    pub definition: SchemeDefinition,
    /// The same as a Scheme file.
    pub canonical: String,
    /// The registered text word for word; `null` for a built-in version.
    pub source: Option<String>,
}
impl SchemeShowResponse {
    /// The version it shows.
    #[must_use]
    pub fn id(&self) -> SchemeVersionResponse {
        SchemeVersionResponse {
            name: self.name.clone(),
            version: self.version,
        }
    }
}
impl From<StoredSchemeVersion> for SchemeShowResponse {
    fn from(stored: StoredSchemeVersion) -> Self {
        let canonical = stored.definition.to_canonical_toml();
        let built_in = stored.built_in();
        Self {
            name: stored.id.name,
            version: stored.id.version,
            registered_at: stored.registered_at,
            built_in,
            current: stored.current,
            definition: stored.definition,
            canonical,
            source: stored.source,
        }
    }
}

/// The JSON-RPC error `data` of a `scheme-refused` refusal. Every other refusal's data is its
/// word alone, as a string.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SchemeRefusedData {
    pub word: String,
    pub problems: Vec<ProblemData>,
}

/// One Problem of a refused Scheme file.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ProblemData {
    pub word: String,
    /// A key path such as `kinds.child-of.pairs[2].to`, or `line:column`.
    pub location: String,
    pub message: String,
}
impl SchemeRefusedData {
    #[must_use]
    pub fn new(word: &str, problems: &Problems) -> Self {
        Self {
            word: word.to_owned(),
            problems: problems
                .iter()
                .map(|problem| ProblemData {
                    word: problem.word.as_str().to_owned(),
                    location: problem.location.clone(),
                    message: problem.message.clone(),
                })
                .collect(),
        }
    }
}
