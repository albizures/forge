//! Signing and checking Identity Tokens.
use crate::{KeyId, Principal, PublicKey, SecretKey, time};
use pasetors::{
    token::{Public, UntrustedToken},
    version4::{PublicToken, V4},
};
use serde_json::{Map, Value, json};
use std::{fmt, time::SystemTime};

/// Binds a token to its purpose: a PASETO token signed with the same key for anything else fails.
const IMPLICIT_ASSERTION: &[u8] = b"forge-identity-v1";

/// What an Issuer states in a token. The time it was signed is given to [`sign`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Claims {
    /// Whom the token names.
    pub principal: Principal,
    /// The Issuer's own id for what the token was made for, such as forge-crew's Start id. It
    /// grants nothing and Tools may ignore it.
    pub start: Option<String>,
    /// When the token stops being accepted. None in v1, but honoured when present.
    pub expires: Option<SystemTime>,
}

/// What a Tool learns from a token it accepted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checked {
    pub principal: Principal,
    pub start: Option<String>,
    /// When it was signed, to the second; informational.
    pub issued_at: Option<SystemTime>,
    pub expires: Option<SystemTime>,
    /// The key id of the Issuer whose key signed it.
    pub key_id: KeyId,
}

/// Why a token could not be signed.
#[derive(Debug, PartialEq, Eq)]
pub enum SignError {
    /// A time is before 1970 or after the year 9999.
    TimeOutOfRange,
}

impl fmt::Display for SignError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::TimeOutOfRange => "a time is before 1970 or after the year 9999",
        })
    }
}

impl std::error::Error for SignError {}

/// Why a token was refused. Exactly one reason is given, the first check that failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// It is not a PASETO `v4.public` token.
    NotV4Public,
    /// Its footer names no key id.
    KeyIdMissing,
    /// Its footer names a key id of no trusted Issuer.
    KeyIdUnknown,
    /// Its signature fails for the key its footer names. A token signed for another purpose (a
    /// different implicit assertion) fails here too: the assertion is part of what is signed.
    SignatureFails,
    /// Its claims name no Principal, or not as a lowercase `UUIDv4`.
    PrincipalMalformed,
    /// A claim it knows (`iat`, `exp`, `start`) is not of its form.
    ClaimMalformed,
    /// Its `exp` has come.
    Expired,
}

impl fmt::Display for Refusal {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::NotV4Public => "not a PASETO v4.public token",
            Self::KeyIdMissing => "its footer names no key id",
            Self::KeyIdUnknown => "it was signed by a key that is not trusted",
            Self::SignatureFails => "its signature fails",
            Self::PrincipalMalformed => "it names no Principal, or not as a lowercase UUIDv4",
            Self::ClaimMalformed => "one of its claims iat, exp or start is not of its form",
            Self::Expired => "it has expired",
        })
    }
}

impl std::error::Error for Refusal {}

/// Signs `claims` as an Identity Token, stating it was issued at `issued_at`.
///
/// # Errors
///
/// [`SignError::TimeOutOfRange`] if a time cannot be written.
///
/// # Panics
///
/// Never: PASETO refuses only an empty message or a key of another version, and the claims are
/// never empty and the key is always v4.
pub fn sign(key: &SecretKey, claims: &Claims, issued_at: SystemTime) -> Result<String, SignError> {
    let mut payload = Map::new();
    payload.insert("sub".into(), claims.principal.to_string().into());
    let written = time::format(issued_at).ok_or(SignError::TimeOutOfRange)?;
    payload.insert("iat".into(), written.into());
    if let Some(expires) = claims.expires {
        let written = time::format(expires).ok_or(SignError::TimeOutOfRange)?;
        payload.insert("exp".into(), written.into());
    }
    if let Some(start) = &claims.start {
        payload.insert("start".into(), start.clone().into());
    }
    let footer = json!({"kid": key.public_key().key_id().to_string()}).to_string();
    let message = Value::Object(payload).to_string();
    // Fails only for an empty message or a key that is not v4, and neither can happen here.
    Ok(PublicToken::sign(
        &key.secret,
        message.as_bytes(),
        Some(footer.as_bytes()),
        Some(IMPLICIT_ASSERTION),
    )
    .expect("a v4 key signs any non-empty message"))
}

/// Checks a token against the Issuers a Tool trusts, at the time `now`. Whether its Principal is
/// Blocked is left to the Tool.
///
/// # Errors
///
/// The [`Refusal`] of the first check that failed.
pub fn check(token: &str, trusted: &[PublicKey], now: SystemTime) -> Result<Checked, Refusal> {
    let untrusted =
        UntrustedToken::<Public, V4>::try_from(token).map_err(|_| Refusal::NotV4Public)?;
    let kid = footer_key_id(&untrusted).ok_or(Refusal::KeyIdMissing)?;
    let issuer = trusted
        .iter()
        .find(|key| key.key_id().to_string() == *kid)
        .ok_or(Refusal::KeyIdUnknown)?;
    let verified = PublicToken::verify(&issuer.0, &untrusted, None, Some(IMPLICIT_ASSERTION))
        .map_err(|_| Refusal::SignatureFails)?;
    // Claims that are not a JSON object name no Principal either.
    let claims: Map<String, Value> =
        serde_json::from_str(verified.payload()).map_err(|_| Refusal::PrincipalMalformed)?;
    let principal = claims
        .get("sub")
        .and_then(Value::as_str)
        .and_then(|sub| sub.parse().ok())
        .ok_or(Refusal::PrincipalMalformed)?;
    let issued_at = optional(&claims, "iat", time_of)?;
    let expires = optional(&claims, "exp", time_of)?;
    let start = optional(&claims, "start", |value| value.as_str().map(str::to_owned))?;
    if expires.is_some_and(|expires| now >= expires) {
        return Err(Refusal::Expired);
    }
    Ok(Checked {
        principal,
        start,
        issued_at,
        expires,
        key_id: issuer.key_id(),
    })
}

/// The key id a token's footer names, read without checking anything, for a Tool to log beside a
/// [`Refusal`]. Never trust it: anyone can write any footer.
#[must_use]
pub fn untrusted_key_id(token: &str) -> Option<String> {
    let untrusted = UntrustedToken::<Public, V4>::try_from(token).ok()?;
    footer_key_id(&untrusted)
}

fn footer_key_id(token: &UntrustedToken<Public, V4>) -> Option<String> {
    let footer: Map<String, Value> = serde_json::from_slice(token.untrusted_footer()).ok()?;
    footer.get("kid").and_then(Value::as_str).map(str::to_owned)
}

/// A claim that may be absent, but is refused when present in another form.
fn optional<T>(
    claims: &Map<String, Value>,
    name: &str,
    read: impl FnOnce(&Value) -> Option<T>,
) -> Result<Option<T>, Refusal> {
    claims
        .get(name)
        .map(|value| read(value).ok_or(Refusal::ClaimMalformed))
        .transpose()
}

fn time_of(value: &Value) -> Option<SystemTime> {
    value.as_str().and_then(time::parse)
}
