//! Showing and replacing crew's signing key.
use super::Shared;
use crate::{
    failure::Failure,
    wire::identity::{Key, PublicKey, Rotate, Rotated},
};

#[expect(
    clippy::unnecessary_wraps,
    reason = "every operation has the signature the router serves"
)]
pub(super) fn key(shared: &Shared, Key {}: &Key) -> Result<PublicKey, Failure> {
    Ok(shared.signing.public_key())
}

pub(super) fn rotate(shared: &Shared, Rotate {}: &Rotate) -> Result<Rotated, Failure> {
    let (old, new) = shared.signing.rotate()?;
    Ok(Rotated { old, new })
}
