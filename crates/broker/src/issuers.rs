//! How the Operator names the Issuers broker trusts: by key, key id or nickname.
use crate::failure::Failure;
use forge_identity::PublicKey;

/// Reads an Issuer's key, PASERK `k4.public`. The text is never repeated, since a secret key may
/// have been given by mistake.
pub(crate) fn key(text: &str) -> Result<PublicKey, Failure> {
    text.parse()
        .map_err(|_| Failure::refused("an Issuer's key is a PASERK k4.public."))
}

/// Checks a nickname: like a Name, it cannot be taken for a key or key id, which have dots.
pub(crate) fn nickname(text: &str) -> Result<&str, Failure> {
    let allowed = |byte: u8| matches!(byte, b'a'..=b'z' | b'0'..=b'9' | b'-');
    let starts_with_letter = text.starts_with(|first: char| first.is_ascii_lowercase());
    if text.len() > 40 || !starts_with_letter || !text.bytes().all(allowed) {
        return Err(Failure::refused(
            "a nickname is 1 to 40 lowercase letters, digits and hyphens, starting with a letter.",
        ));
    }
    Ok(text)
}

/// What an Issuer may be named by, as it is stored: its key in the one form it is stored in, or
/// its key id or nickname as given. The three never look alike.
pub(crate) fn stored_form(text: &str) -> String {
    key(text).map_or_else(|_| text.to_owned(), |key| key.to_string())
}
