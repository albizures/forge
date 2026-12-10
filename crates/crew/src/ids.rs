//! Identifiers crew makes: `UUIDv4` Principals and request keys, and Start ids.
use crate::failure::{Failure, Word};
use std::{fmt, str::FromStr};

/// A new random `UUIDv4`, written in its canonical lowercase form.
pub(crate) fn uuid() -> Result<String, Failure> {
    let mut bytes = [0_u8; 16];
    getrandom::fill(&mut bytes).map_err(|error| {
        Failure::new(
            Word::Unknown,
            format!("no identifier could be made ({error})."),
        )
    })?;
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex = format!("{:032x}", u128::from_be_bytes(bytes));
    Ok(format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    ))
}

/// A Start id, `s<n>` with `n` from 1, written without leading zeros.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct StartId(pub(crate) i64);

impl fmt::Display for StartId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "s{}", self.0)
    }
}

impl FromStr for StartId {
    type Err = ();

    fn from_str(text: &str) -> Result<Self, ()> {
        let digits = text.strip_prefix('s').ok_or(())?;
        if digits.is_empty()
            || digits.starts_with('0')
            || !digits.bytes().all(|byte| byte.is_ascii_digit())
        {
            return Err(());
        }
        digits.parse().map(Self).map_err(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::{StartId, uuid};

    #[test]
    fn a_start_id_is_s_and_a_number_from_1() {
        assert_eq!("s1".parse(), Ok(StartId(1)));
        assert_eq!("s120".parse(), Ok(StartId(120)));
        for text in ["s0", "s01", "s", "1", "S1", "s1a", "s-1", "s+1", "reviewer"] {
            assert_eq!(text.parse::<StartId>(), Err(()), "{text}");
        }
        assert_eq!(StartId(12).to_string(), "s12");
    }

    #[test]
    fn a_uuid_is_a_principal() {
        let made = uuid().unwrap();
        assert!(made.parse::<forge_identity::Principal>().is_ok(), "{made}");
        assert_ne!(made, uuid().unwrap());
    }
}
