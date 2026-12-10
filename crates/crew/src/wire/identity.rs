//! Crew's signing key, as an Issuer shows it to the Tools that trust it.
use super::Operation;
use serde::{Deserialize, Serialize};

/// Asks for the public half of crew's signing key.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct Key {}

/// A public key and its key id, both PASERK.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct PublicKey {
    /// `k4.public.…`
    pub(crate) public_key: String,
    /// `k4.pid.…`
    pub(crate) key_id: String,
}

impl Operation for Key {
    const PATH: &'static str = "/identity/key";
    type Answer = PublicKey;
}

/// Replaces crew's signing key with a new one, with no grace period. Only the CLI checks that the
/// Operator asks: the socket admits only the daemon's own user.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct Rotate {}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct Rotated {
    pub(crate) old: PublicKey,
    pub(crate) new: PublicKey,
}

impl Operation for Rotate {
    const PATH: &'static str = "/identity/rotate";
    type Answer = Rotated;
}
