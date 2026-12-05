//! Builds of the fixture Tool, `forge-fixture`, steered by a trailer.
//!
//! [`fixture_build`] copies the compiled fixture into a fresh directory and appends a JSON
//! trailer, then the trailer's length as 8 little-endian bytes, then the magic marker
//! [`TRAILER_MAGIC`]. The fixture reads the trailer from its own executable
//! (`fixture/trailer.rs` holds the reading side of this format).

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::json;

/// The marker that ends a fixture build's trailer.
pub const TRAILER_MAGIC: &[u8; 8] = b"FIXTRAIL";

/// The compiled fixture, without a trailer: it reports [`Build::default`].
pub const FIXTURE: &str = env!("CARGO_BIN_EXE_forge-fixture");

/// What a fixture build reports and how it behaves. [`Build::default`] is what the fixture
/// uses without a trailer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Build {
    /// The identity's `version`.
    pub version: String,
    /// The identity's `commit`.
    pub commit: String,
    /// The identity's `dirty`.
    pub dirty: bool,
    /// The store schema this build opens and creates.
    pub schema: u32,
    /// Fail the migration of an older store, exiting 8 after its backup.
    pub fail_migration: bool,
    /// Wait this long after opening the store, before binding the socket.
    pub start_delay_ms: u64,
    /// Exit `daemon run` with this code right after taking the lock.
    pub exit_code_on_start: Option<i32>,
    /// Keep running on SIGTERM.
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

/// A fixture build in its own directory, removed on drop.
#[derive(Debug)]
pub struct FixtureBuild {
    dir: tempfile::TempDir,
    path: PathBuf,
}

impl FixtureBuild {
    /// The build's executable, `<fresh dir>/forge-fixture`.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The fresh directory holding the build.
    pub fn dir(&self) -> &Path {
        self.dir.path()
    }
}

/// Copies the compiled fixture into a fresh directory as `forge-fixture`, with `build` in its
/// trailer.
pub fn fixture_build(build: &Build) -> FixtureBuild {
    let dir = tempfile::tempdir().expect("make a directory for a fixture build");
    let trailer = serde_json::to_vec(&json!({
        "version": build.version,
        "commit": build.commit,
        "dirty": build.dirty,
        "schema": build.schema,
        "fail_migration": build.fail_migration,
        "start_delay_ms": build.start_delay_ms,
        "exit_code_on_start": build.exit_code_on_start,
        "ignore_sigterm": build.ignore_sigterm,
    }))
    .expect("serialize a fixture trailer");
    let mut bytes = fs::read(FIXTURE).expect("read the compiled fixture");
    bytes.extend_from_slice(&trailer);
    bytes.extend_from_slice(&(trailer.len() as u64).to_le_bytes());
    bytes.extend_from_slice(TRAILER_MAGIC);
    let path = dir.path().join("forge-fixture");
    install_executable(&bytes, &path);
    FixtureBuild { dir, path }
}

/// Writes `bytes` to the executable `path`.
///
/// A child process writes the executable, and has exited when this returns. Writing it from the
/// test process would let a parallel test's fork inherit the write descriptor for a moment, and
/// running the build meanwhile would fail with "text file busy".
pub fn install_executable(bytes: &[u8], path: &Path) {
    let source = path.with_extension("source");
    fs::write(&source, bytes).expect("write the build's bytes");
    let copied = Command::new("cp")
        .arg(&source)
        .arg(path)
        .status()
        .expect("run cp");
    assert!(copied.success(), "cp exited with {copied}");
    fs::remove_file(&source).expect("remove the build's bytes");
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).expect("chmod the build");
}

/// The fixture's store file in a data directory: it holds the store's schema as text.
pub fn store_path(dir: &Path) -> PathBuf {
    dir.join("store")
}

/// Writes a store of `schema` into the data directory `dir`, which must exist.
pub fn write_store(dir: &Path, schema: u32) {
    fs::write(store_path(dir), schema.to_string()).expect("write the fixture store");
}

/// The schema of the store in the data directory `dir`, or `None` when it has none.
pub fn read_store(dir: &Path) -> Option<u32> {
    let text = fs::read_to_string(store_path(dir)).ok()?;
    Some(
        text.trim()
            .parse()
            .expect("a fixture store holds its schema"),
    )
}

/// Writes backup number `number`, a store of `schema`, into the data directory `dir`. The
/// highest number is the newest backup.
pub fn write_backup(dir: &Path, number: u64, schema: u32) {
    let backups = dir.join("backups");
    fs::create_dir_all(&backups).expect("make the backups directory");
    fs::write(backups.join(number.to_string()), schema.to_string()).expect("write a backup");
}

/// The backups in the data directory `dir`: each one's number and schema, oldest first.
pub fn read_backups(dir: &Path) -> Vec<(u64, u32)> {
    let Ok(entries) = fs::read_dir(dir.join("backups")) else {
        return Vec::new();
    };
    let mut backups: Vec<(u64, u32)> = entries
        .map(|entry| {
            let entry = entry.expect("read the backups directory");
            let number = entry.file_name().to_str().expect("a UTF-8 name").parse();
            let schema = fs::read_to_string(entry.path()).expect("read a backup");
            (
                number.expect("a backup is named by its number"),
                schema.trim().parse().expect("a backup holds its schema"),
            )
        })
        .collect();
    backups.sort_unstable();
    backups
}
