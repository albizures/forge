//! The text a Message carries.
use crate::failure::Failure;
use serde::{Deserialize, Serialize};
use std::io::{self, Read};

/// The longest Body, in bytes.
const LONGEST: usize = 16 * 1024;

/// Text that a Message may carry, exactly as its sender gave it. Not `Debug`, so that it stays
/// out of logs.
#[derive(Deserialize, Serialize)]
#[serde(try_from = "String")]
pub(crate) struct Body(String);

impl Body {
    /// Reads all there is, but no more than it takes to see that it is too long.
    pub(crate) fn read(source: impl Read) -> io::Result<Result<Self, Failure>> {
        let mut bytes = Vec::new();
        source.take(LONGEST as u64 + 1).read_to_end(&mut bytes)?;
        if bytes.len() > LONGEST {
            return Ok(Err(too_long()));
        }
        Ok(String::from_utf8(bytes)
            .map_err(|_| Failure::refused("the Body is not UTF-8 text."))
            .and_then(Self::try_from))
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for Body {
    type Error = Failure;

    fn try_from(text: String) -> Result<Self, Failure> {
        if text.len() > LONGEST {
            Err(too_long())
        } else if text.trim().is_empty() {
            Err(Failure::refused(
                "the Body is empty. Give it on stdin with a quoted heredoc (<<'EOF'), or with --file <path>.",
            ))
        } else {
            Ok(Self(text))
        }
    }
}

fn too_long() -> Failure {
    Failure::refused(format!(
        "the Body is over the limit of {LONGEST} bytes. Write it to a file and send its absolute path."
    ))
}
