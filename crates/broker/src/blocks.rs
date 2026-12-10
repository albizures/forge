//! How the Operator names a Principal to block.
use crate::failure::Failure;
use forge_identity::Principal;

/// Reads a Principal: a canonical lowercase `UUIDv4`, as an Issuer writes it.
pub(crate) fn principal(text: &str) -> Result<Principal, Failure> {
    text.parse()
        .map_err(|_| Failure::refused("a Principal is a UUIDv4, in lowercase."))
}
