//! The short labels Participants go by.
use crate::{failure::Failure, identity::SessionKind};
use std::fmt;

/// A Name a Participant may have.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Name(String);

impl Name {
    pub(crate) fn parse(text: &str) -> Result<Self, Failure> {
        let allowed = |byte: u8| matches!(byte, b'a'..=b'z' | b'0'..=b'9' | b'-');
        let starts_with_letter = text.starts_with(|first: char| first.is_ascii_lowercase());
        if text.len() > 40 || !starts_with_letter || !text.bytes().all(allowed) {
            return Err(Failure::refused(
                "a Name is 1 to 40 lowercase letters, digits and hyphens, starting with a letter.",
            ));
        }
        if let Some(number) = text.strip_prefix('c')
            && !number.is_empty()
            && number.bytes().all(|byte| byte.is_ascii_digit())
        {
            return Err(Failure::refused(format!(
                "{text} reads as a Conversation reference."
            )));
        }
        Ok(Self(text.to_owned()))
    }

    /// Makes up a Name such as `claude-k4f2`, with no letters or digits that look alike.
    pub(crate) fn generate(kind: SessionKind) -> Result<Self, getrandom::Error> {
        const ALPHABET: &[u8; 27] = b"bcdfghjkmnpqrstvwxz23456789";
        let mut bytes = [0_u8; 4];
        getrandom::fill(&mut bytes)?;
        let suffix: String = bytes
            .iter()
            .map(|byte| char::from(ALPHABET[usize::from(*byte) % ALPHABET.len()]))
            .collect();
        Ok(Self(format!("{}-{suffix}", kind.name_prefix())))
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Name {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}
