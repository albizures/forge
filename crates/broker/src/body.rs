//! The text a Message carries.
use crate::failure::Failure;
use serde::{Deserialize, Serialize};
use std::io::{self, Read};

/// The longest Body, in bytes.
const LONGEST: usize = 16 * 1024;

/// How a refusal of text begins, by what its giver calls it.
pub(crate) const BODY: &str = "the Body is";
pub(crate) const INSTRUCTIONS: &str = "the Instructions are";

/// Text that a Message may carry, exactly as its sender gave it. Not `Debug`, so that it stays
/// out of logs.
#[derive(Deserialize, Serialize)]
#[serde(try_from = "String")]
pub(crate) struct Body(String);

impl Body {
    /// Reads all there is, but no more than it takes to see that it is too long.
    pub(crate) fn read(source: impl Read, what: &str) -> io::Result<Result<Self, Failure>> {
        let mut bytes = Vec::new();
        source.take(LONGEST as u64 + 1).read_to_end(&mut bytes)?;
        if bytes.len() > LONGEST {
            return Ok(Err(too_long(what)));
        }
        Ok(String::from_utf8(bytes)
            .map_err(|_| Failure::refused(format!("{what} not UTF-8 text.")))
            .and_then(|text| Self::new(text, what)))
    }

    fn new(text: String, what: &str) -> Result<Self, Failure> {
        if text.len() > LONGEST {
            Err(too_long(what))
        } else if text.trim().is_empty() {
            Err(Failure::refused(format!(
                "{what} empty. Give it on stdin with a quoted heredoc (<<'EOF'), or with --file <path>."
            )))
        } else {
            Ok(Self(text))
        }
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for Body {
    type Error = Failure;

    fn try_from(text: String) -> Result<Self, Failure> {
        Self::new(text, BODY)
    }
}

fn too_long(what: &str) -> Failure {
    Failure::refused(format!(
        "{what} over the limit of {LONGEST} bytes. Write it to a file and send its absolute path."
    ))
}
