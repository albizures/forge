//! A fake `systemctl`, first on the PATH of a World's callers. Without one they find none at all.

use super::World;
use std::{
    fs,
    os::unix::fs::symlink,
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};

const CALL: Duration = Duration::from_secs(30);

pub struct Systemctl {
    directory: PathBuf,
}

impl Systemctl {
    pub fn in_world(world: &World) -> Self {
        let directory = world.root().join("bin");
        symlink(
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/cli/support/fake-systemctl"
            ),
            directory.join("systemctl"),
        )
        .unwrap();
        Self { directory }
    }

    /// Shell lines that it runs from now on, after writing down its arguments.
    pub fn answer(&self, lines: &str) {
        fs::write(self.directory.join("answer"), lines).unwrap();
    }

    /// Its runs so far, with each argument in brackets.
    pub fn calls(&self) -> Vec<String> {
        fs::read_to_string(self.directory.join("calls"))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    /// Returns once it was run this often.
    pub fn wait_for_calls(&self, count: usize) {
        let deadline = Instant::now() + CALL;
        while self.calls().len() < count {
            assert!(Instant::now() < deadline, "only {:?}", self.calls());
            thread::sleep(Duration::from_millis(5));
        }
    }
}
