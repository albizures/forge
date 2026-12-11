//! An Issuer's keys, written as PASERK: `k4.secret` (kept by the Issuer), `k4.public` (what a Tool
//! trusts) and `k4.pid` (the key id a token's footer carries).
use pasetors::{
    keys::{AsymmetricKeyPair, AsymmetricPublicKey, AsymmetricSecretKey, Generate},
    paserk::{FormatAsPaserk, Id},
    version4::V4,
};
use std::{fmt, str::FromStr};

/// Why a key could not be made or read.
#[derive(Debug, PartialEq, Eq)]
pub enum KeyError {
    /// The system gave no randomness to make a key with.
    NoRandomness,
    /// The text is not a PASERK of the expected kind.
    Malformed,
}

impl fmt::Display for KeyError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::NoRandomness => "the system gave no randomness to make a key",
            Self::Malformed => "not a PASERK key of the expected kind",
        })
    }
}

impl std::error::Error for KeyError {}

/// An Issuer's signing key, with its public half. Its `Debug` shows nothing of it.
pub struct SecretKey {
    pub(crate) secret: AsymmetricSecretKey<V4>,
    public: PublicKey,
}

impl SecretKey {
    /// Makes a new Ed25519 key from the system's randomness.
    ///
    /// # Errors
    ///
    /// [`KeyError::NoRandomness`] if the system gives none.
    pub fn generate() -> Result<Self, KeyError> {
        let pair = AsymmetricKeyPair::<V4>::generate().map_err(|_| KeyError::NoRandomness)?;
        Ok(Self {
            secret: pair.secret,
            public: PublicKey(pair.public),
        })
    }

    /// The public key a Tool trusts for this Issuer.
    #[must_use]
    pub fn public_key(&self) -> PublicKey {
        self.public.clone()
    }

    /// The key as PASERK `k4.secret.…`, to be kept where only its owner can read it.
    #[must_use]
    pub fn to_paserk(&self) -> String {
        paserk(&self.secret)
    }
}

impl FromStr for SecretKey {
    type Err = KeyError;

    /// Reads a PASERK `k4.secret.…`.
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let secret = AsymmetricSecretKey::<V4>::try_from(text).map_err(|_| KeyError::Malformed)?;
        // Its public half is checked against its seed as it is read.
        let public =
            AsymmetricPublicKey::<V4>::try_from(&secret).map_err(|_| KeyError::Malformed)?;
        Ok(Self {
            secret,
            public: PublicKey(public),
        })
    }
}

impl fmt::Debug for SecretKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("SecretKey(…)")
    }
}

/// An Issuer, as a Tool knows it: its public key.
#[derive(Clone, Debug, PartialEq)]
pub struct PublicKey(pub(crate) AsymmetricPublicKey<V4>);

impl PublicKey {
    /// The key id (`k4.pid.…`) that tokens signed by this Issuer carry in their footer.
    #[must_use]
    pub fn key_id(&self) -> KeyId {
        KeyId(paserk(&Id::from(&self.0)))
    }
}

impl FromStr for PublicKey {
    type Err = KeyError;

    /// Reads a PASERK `k4.public.…`.
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        AsymmetricPublicKey::<V4>::try_from(text)
            .map(Self)
            .map_err(|_| KeyError::Malformed)
    }
}

impl fmt::Display for PublicKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&paserk(&self.0))
    }
}

/// An Issuer's key id, PASERK `k4.pid.…`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct KeyId(String);

impl FromStr for KeyId {
    type Err = KeyError;

    /// Reads a PASERK `k4.pid.…`; the other kinds of id are refused.
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        if text.starts_with("k4.pid.") && Id::try_from(text).is_ok() {
            Ok(Self(text.to_owned()))
        } else {
            Err(KeyError::Malformed)
        }
    }
}

impl fmt::Display for KeyId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

fn paserk(key: &impl FormatAsPaserk) -> String {
    let mut text = String::new();
    // Writing to a String cannot fail.
    key.fmt(&mut text).expect("a String takes any text");
    text
}
