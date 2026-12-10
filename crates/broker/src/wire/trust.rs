//! The Issuers whose Identity Tokens broker accepts. Only the Operator manages them.
use super::Operation;
use serde::{Deserialize, Serialize};

/// Trusts an Issuer.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct TrustAdd {
    /// Its public key, as PASERK `k4.public`.
    pub(crate) key: String,
    pub(crate) nickname: Option<String>,
}

impl Operation for TrustAdd {
    const PATH: &'static str = "/trust/add";
    type Answer = Issuer;

    fn check_if_lost(&self) -> Option<String> {
        Some("forge-broker trust list --operator; it shows the Issuer if it was added.".into())
    }
}

/// Stops trusting an Issuer.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct TrustRemove {
    /// Its public key (`k4.public`), its key id (`k4.pid`) or its nickname.
    pub(crate) issuer: String,
}

impl Operation for TrustRemove {
    const PATH: &'static str = "/trust/remove";
    type Answer = Issuer;

    fn check_if_lost(&self) -> Option<String> {
        Some(
            "forge-broker trust list --operator; it no longer shows the Issuer if it was removed."
                .into(),
        )
    }
}

/// Lists the trusted Issuers, oldest first.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct TrustList {}

impl Operation for TrustList {
    const PATH: &'static str = "/trust/list";
    type Answer = Vec<Issuer>;
}

/// A trusted Issuer.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct Issuer {
    /// Its key id, as PASERK `k4.pid`.
    pub(crate) key_id: String,
    pub(crate) nickname: Option<String>,
    pub(crate) added_at: i64,
}
