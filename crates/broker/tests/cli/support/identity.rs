//! Identity Tokens for tests: an Issuer made with the identity crate, and the tokens it signs.
use forge_identity::{Claims, Principal, SecretKey, sign};
use std::{
    fmt::Write,
    time::{Duration, SystemTime},
};

/// An Issuer of the test's own, whose key the Operator can trust.
pub struct TestIssuer {
    key: SecretKey,
}

impl TestIssuer {
    pub fn new() -> Self {
        Self {
            key: SecretKey::generate().unwrap(),
        }
    }

    /// Its public key, as `trust add` takes it.
    pub fn public(&self) -> String {
        self.key.public_key().to_string()
    }

    /// Its key id, which every token it signs carries.
    pub fn key_id(&self) -> String {
        self.key.public_key().key_id().to_string()
    }

    /// A token naming this Principal.
    pub fn token(&self, principal: &str) -> String {
        self.sign(principal, None)
    }

    /// One that expired a minute ago.
    pub fn expired(&self, principal: &str) -> String {
        self.sign(principal, Some(SystemTime::now() - Duration::from_secs(60)))
    }

    fn sign(&self, principal: &str, expires: Option<SystemTime>) -> String {
        let claims = Claims {
            principal: principal.parse::<Principal>().unwrap(),
            start: None,
            expires,
        };
        sign(&self.key, &claims, SystemTime::now()).unwrap()
    }
}

/// A new Principal, as an Issuer would make one.
pub fn principal() -> String {
    let mut bytes = [0_u8; 16];
    getrandom::fill(&mut bytes).unwrap();
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex = bytes.iter().fold(String::new(), |mut hex, byte| {
        write!(hex, "{byte:02x}").unwrap();
        hex
    });
    format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    )
}
