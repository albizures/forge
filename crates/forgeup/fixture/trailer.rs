//! The build a fixture executable describes: read from the trailer a test appended to it, or
//! the fixed defaults when it has none.
//!
//! The trailer is JSON, then its length as 8 little-endian bytes, then [`MAGIC`]. The writing
//! side is `fixture_build` in forgeup's test support.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

use serde::Deserialize;

/// The marker that ends a trailer.
const MAGIC: &[u8; 8] = b"FIXTRAIL";

/// What this build reports and how it behaves.
#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Build {
    pub version: String,
    pub commit: String,
    pub dirty: bool,
    /// The store schema this build opens and creates.
    pub schema: u32,
    /// Fail the migration of an older store, after backing it up.
    pub fail_migration: bool,
    /// How long `daemon run` waits after opening its store, before it binds its socket.
    pub start_delay_ms: u64,
    /// The code `daemon run` exits with right after taking its lock.
    pub exit_code_on_start: Option<i32>,
    /// Whether `daemon run` keeps running on SIGTERM.
    pub ignore_sigterm: bool,
}

impl Default for Build {
    fn default() -> Self {
        Self {
            version: "0.1.0".to_owned(),
            commit: "1111111111111111111111111111111111111111".to_owned(),
            dirty: false,
            schema: 1,
            fail_migration: false,
            start_delay_ms: 0,
            exit_code_on_start: None,
            ignore_sigterm: false,
        }
    }
}

impl Build {
    /// Reads the build from the trailer of `executable`, or the defaults when it has none.
    pub fn of(executable: &Path) -> io::Result<Self> {
        let mut file = File::open(executable)?;
        let size = file.metadata()?.len();
        let footer_len = 16;
        if size < footer_len {
            return Ok(Self::default());
        }
        file.seek(SeekFrom::End(-16))?;
        let mut footer = [0; 16];
        file.read_exact(&mut footer)?;
        let (length, magic) = footer.split_at(8);
        if magic != MAGIC {
            return Ok(Self::default());
        }
        let length = u64::from_le_bytes(length.try_into().expect("an 8-byte half of 16 bytes"));
        if length > size - footer_len {
            return Err(invalid("the trailer is longer than the executable"));
        }
        file.seek(SeekFrom::End(-16 - i64::try_from(length).map_err(invalid)?))?;
        let mut json = Vec::new();
        file.take(length).read_to_end(&mut json)?;
        serde_json::from_slice(&json).map_err(invalid)
    }
}

fn invalid(error: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, error)
}
