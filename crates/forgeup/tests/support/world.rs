//! A temp Forge Home driven through the command entry point with the in-memory fake.

use forgeup::{
    Environment, Timing, run,
    service::{ServiceManager, fake::FakeServiceManager},
};
use std::{
    fs,
    io::ErrorKind,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};
use tempfile::TempDir;

/// A full commit hash for stand-ins.
pub const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";

/// What one run printed and returned.
#[derive(Debug)]
pub struct Out {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

/// A temp directory holding a Forge Home (`<dir>/home`) and stand-in binaries (`<dir>/build`),
/// driven with the service manager `fake`: the in-memory fake unless a test picks another.
pub struct World<S = FakeServiceManager> {
    dir: TempDir,
    pub forge_home: PathBuf,
    pub fake: S,
    pub timing: Timing,
}

impl World {
    pub fn new() -> Self {
        Self::with_service(FakeServiceManager::new())
    }
}

impl<S: ServiceManager> World<S> {
    /// A World driven with `service`.
    pub fn with_service(service: S) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let forge_home = dir.path().join("home");
        fs::create_dir(dir.path().join("build")).unwrap();
        Self {
            dir,
            forge_home,
            fake: service,
            timing: Timing {
                identity_timeout: Duration::from_secs(10),
                ..Timing::default()
            },
        }
    }

    /// The temp directory itself.
    pub fn dir(&self) -> &Path {
        self.dir.path()
    }

    /// A Forge Home somewhere else inside the temp directory, relative to it.
    pub fn with_forge_home(mut self, relative: &str) -> Self {
        self.forge_home = self.dir.path().join(relative);
        self
    }

    pub fn environment(&self) -> Environment {
        Environment {
            home: Some(self.dir.path().join("user")),
            forge_home: Some(self.forge_home.clone()),
            ..Environment::default()
        }
    }

    pub fn forgeup(&self, args: &[&str]) -> Out {
        self.forgeup_in(&self.environment(), args)
    }

    /// Runs forgeup. A lock "held" by this test process itself is a child another test thread
    /// forked while an earlier run held the lock: the child keeps the lock until it execs. That
    /// is waited out, so only a lock held by someone else reaches the test.
    pub fn forgeup_in(&self, environment: &Environment, args: &[&str]) -> Out {
        let own = format!(
            "forgeup: another forgeup is running (pid {})\n",
            std::process::id()
        );
        for _ in 0..100 {
            let out = self.forgeup_once(environment, args);
            if out.stderr != own {
                return out;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("forgeup.lock stayed held by this process");
    }

    fn forgeup_once(&self, environment: &Environment, args: &[&str]) -> Out {
        let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
        let code = run(
            std::iter::once("forgeup").chain(args.iter().copied()),
            environment,
            &self.fake,
            &self.timing,
            &mut stdout,
            &mut stderr,
        );
        Out {
            code,
            stdout: String::from_utf8(stdout).unwrap(),
            stderr: String::from_utf8(stderr).unwrap(),
        }
    }

    /// Installs `binary`, asserting success.
    pub fn install(&self, binary: &Path) -> Out {
        let out = self.forgeup(&["install", binary.to_str().unwrap()]);
        assert_eq!(out.code, 0, "{out:?}");
        out
    }

    /// A shell-script stand-in at `build/<sub>/<file_name>` whose `contract identity` prints
    /// `identity`.
    pub fn stand_in(&self, sub: &str, file_name: &str, identity: &str) -> PathBuf {
        self.script(
            sub,
            file_name,
            &format!(
                "if [ \"$1 $2\" = \"contract identity\" ]; then\n\
                 cat <<'JSON'\n{identity}\nJSON\nexit 0\nfi\nexit 2\n"
            ),
        )
    }

    /// A stand-in for a valid Tool.
    pub fn tool(&self, sub: &str, name: &str, version: &str, dirty: bool) -> PathBuf {
        self.stand_in(
            sub,
            &format!("forge-{name}"),
            &identity(name, version, dirty),
        )
    }

    /// An executable `sh` script at `build/<sub>/<file_name>` with `body`.
    pub fn script(&self, sub: &str, file_name: &str, body: &str) -> PathBuf {
        let dir = self.dir.path().join("build").join(sub);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join(file_name);
        fs::write(&path, format!("#!/bin/sh\n{body}")).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        wait_until_executable(&path);
        path
    }
}

/// An identity as a Tool prints it.
pub fn identity(name: &str, version: &str, dirty: bool) -> String {
    format!(
        r#"{{"name":"{name}","version":"{version}","commit":"{COMMIT}","dirty":{dirty},"contract":1}}"#
    )
}

/// A script just written may be briefly "text file busy" while another test's thread forks
/// with its write descriptor open; wait that out so forgeup never sees it.
fn wait_until_executable(path: &Path) {
    for _ in 0..100 {
        match Command::new(path).arg("probe").output() {
            Err(error) if error.kind() == ErrorKind::ExecutableFileBusy => {
                std::thread::sleep(Duration::from_millis(10));
            }
            _ => return,
        }
    }
    panic!("{} stayed busy", path.display());
}

/// The mode bits of `path`.
pub fn mode(path: &Path) -> u32 {
    fs::metadata(path).unwrap().permissions().mode() & 0o7777
}

/// Every path under `dir` with its kind, size and link target, to show nothing changed.
pub fn snapshot(dir: &Path) -> Vec<String> {
    let mut found = Vec::new();
    let mut stack = vec![dir.to_owned()];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            let meta = fs::symlink_metadata(&path).unwrap();
            let link = fs::read_link(&path).ok();
            found.push(format!(
                "{} {:?} {} {link:?}",
                path.display(),
                meta.file_type(),
                meta.len()
            ));
            if meta.is_dir() {
                stack.push(path);
            }
        }
    }
    found.sort();
    found
}
