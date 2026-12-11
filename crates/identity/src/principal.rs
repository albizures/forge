//! Whom an Identity Token names: an opaque `UUIDv4`, written in its canonical lowercase form.
use std::{fmt, str::FromStr};

/// A Principal: always a canonical lowercase `UUIDv4`, so two equal Principals are equal strings.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Principal(String);

/// Why a text is not a Principal.
#[derive(Debug, PartialEq, Eq)]
pub struct PrincipalError;

impl fmt::Display for PrincipalError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("not a lowercase UUIDv4")
    }
}

impl std::error::Error for PrincipalError {}

impl FromStr for Principal {
    type Err = PrincipalError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let bytes = text.as_bytes();
        let shaped = bytes.len() == 36
            && bytes.iter().enumerate().all(|(at, byte)| match at {
                8 | 13 | 18 | 23 => *byte == b'-',
                _ => byte.is_ascii_digit() || (b'a'..=b'f').contains(byte),
            });
        // Version 4, and the RFC 9562 variant (8, 9, a or b).
        if shaped && bytes[14] == b'4' && matches!(bytes[19], b'8' | b'9' | b'a' | b'b') {
            Ok(Self(text.to_owned()))
        } else {
            Err(PrincipalError)
        }
    }
}

impl fmt::Display for Principal {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}
