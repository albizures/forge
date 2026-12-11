//! The Forge family's Identity Token: a signed statement naming one Principal, valid for every
//! Tool (root ADR-0006).
//!
//! A token is PASETO `v4.public`, signed and checked with the implicit assertion
//! `forge-identity-v1`, so no other token signed by the same key passes as one. Its footer names the
//! signing key by its PASERK `k4.pid`, so a Tool picks the right Issuer without trying each.
mod keys;
mod principal;
mod time;
mod token;

pub use keys::{KeyError, KeyId, PublicKey, SecretKey};
pub use principal::{Principal, PrincipalError};
pub use token::{Checked, Claims, Refusal, SignError, check, sign, untrusted_key_id};
