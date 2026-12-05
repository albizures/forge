//! Forge Home: where it is, which paths are safe to write, and its layout (forgeup ADR 0002).

use crate::profile::ProfileName;
use forge_tool_contract::{SOCKET_PATH_MAX_BYTES, ToolName};
use std::{
    fs::{self, DirBuilder},
    io::{self, ErrorKind},
    os::unix::fs::{DirBuilderExt, PermissionsExt},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

/// The prefix of every temp file and directory forgeup makes inside Forge Home. A mutating run
/// removes the ones a crashed run left.
pub(crate) const TEMP_PREFIX: &str = ".forgeup-tmp-";

/// The Forge Home a command works on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForgeHome {
    root: PathBuf,
}

impl ForgeHome {
    /// `FORGE_HOME` if it is set and nonempty, else `$HOME/.local/share/forge`. `XDG_DATA_HOME`
    /// is ignored.
    ///
    /// # Errors
    ///
    /// Refuses a relative path, and the case where neither variable gives one.
    pub fn resolve(forge_home: Option<&Path>, home: Option<&Path>) -> Result<Self, String> {
        fn set(path: Option<&Path>) -> Option<&Path> {
            path.filter(|path| !path.as_os_str().is_empty())
        }
        let root = if let Some(root) = set(forge_home) {
            if !root.is_absolute() {
                return Err(format!(
                    "FORGE_HOME is {}, a relative path; it must be absolute",
                    root.display()
                ));
            }
            root.to_owned()
        } else {
            let home = set(home).ok_or("neither FORGE_HOME nor HOME is set")?;
            if !home.is_absolute() {
                return Err(format!(
                    "HOME is {}, a relative path; it must be absolute",
                    home.display()
                ));
            }
            home.join(".local/share/forge")
        };
        Ok(Self { root })
    }

    /// A Forge Home at `root`, which must be absolute. For seam implementations and tests.
    #[must_use]
    pub fn at(root: PathBuf) -> Self {
        Self { root }
    }

    /// Refuses a Forge Home that can't be written safely into a unit or shim: one that isn't
    /// UTF-8 or holds `%`, `$`, `"`, `\`, `'`, whitespace or control characters. Every command
    /// that writes calls this before it writes anything.
    ///
    /// # Errors
    ///
    /// Names the path and the first character it refuses.
    pub fn check_writable(&self) -> Result<(), String> {
        let Some(text) = self.root.to_str() else {
            return Err(format!(
                "Forge Home {} is not UTF-8; it can't be written into a unit or shim",
                self.root.display()
            ));
        };
        if let Some(bad) = text.chars().find(|&c| {
            matches!(c, '%' | '$' | '"' | '\\' | '\'') || c.is_whitespace() || c.is_control()
        }) {
            return Err(format!(
                "Forge Home {text:?} holds {bad:?}, which can't be written safely into a unit or shim; \
                 choose a FORGE_HOME without %, $, \", \\, ', whitespace or control characters"
            ));
        }
        Ok(())
    }

    /// The root directory.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// `forgeup.lock`.
    #[must_use]
    pub fn lock_file(&self) -> PathBuf {
        self.root.join("forgeup.lock")
    }

    /// `bin/`, the Tool Shims' directory.
    #[must_use]
    pub fn bin_dir(&self) -> PathBuf {
        self.root.join("bin")
    }

    /// `bin/forge-<tool>`, a Tool Shim.
    #[must_use]
    pub fn shim(&self, tool: &ToolName) -> PathBuf {
        self.bin_dir().join(tool.program_name())
    }

    /// `tools/`.
    #[must_use]
    pub fn tools_dir(&self) -> PathBuf {
        self.root.join("tools")
    }

    /// `tools/<tool>/`, holding a Tool's installed builds.
    #[must_use]
    pub fn tool_dir(&self, tool: &ToolName) -> PathBuf {
        self.tools_dir().join(tool.as_str())
    }

    /// `tools/<tool>/<key>/`, one installed build.
    #[must_use]
    pub fn build_dir(&self, tool: &ToolName, key: &str) -> PathBuf {
        self.tool_dir(tool).join(key)
    }

    /// `tools/<tool>/<key>/forge-<tool>`, an installed build's immutable binary.
    #[must_use]
    pub fn binary(&self, tool: &ToolName, key: &str) -> PathBuf {
        self.build_dir(tool, key).join(tool.program_name())
    }

    /// `tools/<tool>/<key>/identity.json`, the identity captured at install.
    #[must_use]
    pub fn identity_file(&self, tool: &ToolName, key: &str) -> PathBuf {
        self.build_dir(tool, key).join("identity.json")
    }

    /// `profiles/`.
    #[must_use]
    pub fn profiles_dir(&self) -> PathBuf {
        self.root.join("profiles")
    }

    /// `profiles/<profile>/`.
    #[must_use]
    pub fn profile_dir(&self, profile: &ProfileName) -> PathBuf {
        self.profiles_dir().join(profile.as_str())
    }

    /// Refuses a Profile without a directory, other than the Default Profile, which always
    /// exists.
    ///
    /// # Errors
    ///
    /// The refusal, naming the command that creates the Profile.
    pub fn check_profile_exists(&self, profile: &ProfileName) -> Result<(), String> {
        if *profile == ProfileName::default_profile() || self.profile_dir(profile).is_dir() {
            Ok(())
        } else {
            Err(format!(
                "Profile {profile} does not exist; run: forgeup profile create {profile}"
            ))
        }
    }

    /// `profiles/<profile>/forge-<tool>`, the stable link that is the pin.
    #[must_use]
    pub fn pin_link(&self, profile: &ProfileName, tool: &ToolName) -> PathBuf {
        self.profile_dir(profile).join(tool.program_name())
    }

    /// `profiles/<profile>/forge-<tool>.previous`, the previous pin.
    #[must_use]
    pub fn previous_link(&self, profile: &ProfileName, tool: &ToolName) -> PathBuf {
        self.profile_dir(profile)
            .join(format!("{}.previous", tool.program_name()))
    }

    /// What a pin link to `key` points at, relative to the Profile's directory.
    #[must_use]
    pub fn pin_target(tool: &ToolName, key: &str) -> PathBuf {
        Path::new("../../tools")
            .join(tool.as_str())
            .join(key)
            .join(tool.program_name())
    }

    /// `profiles/<profile>/<tool>/`, the Tool's own `FORGE_<NAME>_DIR`.
    #[must_use]
    pub fn data_dir(&self, profile: &ProfileName, tool: &ToolName) -> PathBuf {
        self.profile_dir(profile).join(tool.as_str())
    }

    /// `profiles/<profile>/<tool>/<tool>.sock`, the Tool's socket in a Profile.
    #[must_use]
    pub fn socket(&self, profile: &ProfileName, tool: &ToolName) -> PathBuf {
        self.data_dir(profile, tool).join(tool.socket_file_name())
    }

    /// Refuses a socket path over the platform limit, naming it and its length.
    ///
    /// # Errors
    ///
    /// The refusal message.
    pub fn check_socket(&self, profile: &ProfileName, tool: &ToolName) -> Result<(), String> {
        let socket = self.socket(profile, tool);
        let bytes = socket.as_os_str().len();
        if bytes > SOCKET_PATH_MAX_BYTES {
            return Err(format!(
                "the socket path {} is {bytes} bytes, over the limit of {SOCKET_PATH_MAX_BYTES}; \
                 choose a shorter FORGE_HOME or Profile name",
                socket.display()
            ));
        }
        Ok(())
    }

    /// The Profiles that exist, in name order. A directory whose name isn't a Profile name is
    /// not a Profile.
    ///
    /// # Errors
    ///
    /// A failure to read `profiles/`, other than its absence.
    pub fn profiles(&self) -> io::Result<Vec<ProfileName>> {
        let mut found = sorted_entries(&self.profiles_dir(), |name| ProfileName::new(name).ok())?;
        found.retain(|profile| self.profile_dir(profile).is_dir());
        Ok(found)
    }

    /// The Tools with a directory under `tools/`, in name order.
    ///
    /// # Errors
    ///
    /// A failure to read `tools/`, other than its absence.
    pub fn tools(&self) -> io::Result<Vec<ToolName>> {
        let mut found = sorted_entries(&self.tools_dir(), |name| ToolName::new(name).ok())?;
        found.retain(|tool| self.tool_dir(tool).is_dir());
        Ok(found)
    }

    /// A Tool's installed keys, in order.
    ///
    /// # Errors
    ///
    /// A failure to read `tools/<tool>/`, other than its absence.
    pub fn keys(&self, tool: &ToolName) -> io::Result<Vec<String>> {
        let mut found = sorted_entries(&self.tool_dir(tool), |name| {
            (!name.starts_with('.')).then(|| name.to_owned())
        })?;
        found.retain(|key| self.build_dir(tool, key).is_dir());
        Ok(found)
    }

    /// The Tools a Profile contains, its pin links, in name order.
    ///
    /// # Errors
    ///
    /// A failure to read the Profile's directory, other than its absence.
    pub fn pinned_tools(&self, profile: &ProfileName) -> io::Result<Vec<ToolName>> {
        let mut found = sorted_entries(&self.profile_dir(profile), |name| {
            ToolName::new(name.strip_prefix("forge-")?).ok()
        })?;
        found.retain(|tool| is_symlink(&self.pin_link(profile, tool)));
        Ok(found)
    }

    /// The Tools a Profile holds a `forge-<tool>.previous` link for, in name order.
    ///
    /// # Errors
    ///
    /// A failure to read the Profile's directory, other than its absence.
    pub fn previous_tools(&self, profile: &ProfileName) -> io::Result<Vec<ToolName>> {
        let mut found = sorted_entries(&self.profile_dir(profile), |name| {
            ToolName::new(name.strip_prefix("forge-")?.strip_suffix(".previous")?).ok()
        })?;
        found.retain(|tool| is_symlink(&self.previous_link(profile, tool)));
        Ok(found)
    }

    /// The Tools with something named `forge-<tool>` in `bin/`, in name order.
    ///
    /// # Errors
    ///
    /// A failure to read `bin/`, other than its absence.
    pub fn shim_tools(&self) -> io::Result<Vec<ToolName>> {
        sorted_entries(&self.bin_dir(), |name| {
            ToolName::new(name.strip_prefix("forge-")?).ok()
        })
    }

    /// The Tools with a data directory in a Profile but no pin link there ("data without a
    /// pin"), in name order.
    ///
    /// # Errors
    ///
    /// A failure to read the Profile's directory, other than its absence.
    pub fn unpinned_data(&self, profile: &ProfileName) -> io::Result<Vec<ToolName>> {
        let mut found = Vec::new();
        for tool in sorted_entries(&self.profile_dir(profile), |name| ToolName::new(name).ok())? {
            let data =
                fs::symlink_metadata(self.data_dir(profile, &tool)).is_ok_and(|meta| meta.is_dir());
            if data && !is_present(&self.pin_link(profile, &tool))? {
                found.push(tool);
            }
        }
        Ok(found)
    }

    /// Resolves `given` to one installed key of `tool`: the key itself, or a prefix of exactly
    /// one key.
    ///
    /// # Errors
    ///
    /// No build installed, an ambiguous prefix (listing its matches), or no match (listing the
    /// installed keys).
    pub fn resolve_key(&self, tool: &ToolName, given: &str) -> Result<String, String> {
        let program = tool.program_name();
        let keys = self
            .keys(tool)
            .map_err(|error| format!("could not read the builds of {program}: {error}"))?;
        if keys.is_empty() {
            return Err(format!(
                "no build of {program} is installed; run: forgeup install <path>"
            ));
        }
        if keys.iter().any(|key| key == given) {
            return Ok(given.to_owned());
        }
        let matches: Vec<&String> = keys.iter().filter(|key| key.starts_with(given)).collect();
        match matches.as_slice() {
            [key] => Ok((*key).clone()),
            [] => Err(format!(
                "no build of {program} matches {given:?}; installed: {}",
                keys.join(", ")
            )),
            several => Err(format!(
                "{given:?} matches several builds of {program}: {}; give more of the key",
                several
                    .iter()
                    .map(|key| key.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            )),
        }
    }

    /// The key a pin or previous link points at, if it is a link of the shape forgeup writes.
    #[must_use]
    pub fn linked_key(link: &Path, tool: &ToolName) -> Option<String> {
        let target = fs::read_link(link).ok()?;
        let key = target.parent()?.file_name()?.to_str()?.to_owned();
        (target == Self::pin_target(tool, &key)).then_some(key)
    }

    /// Creates `dir` at mode 0700 if it is missing, with its parents inside Forge Home.
    /// Parents outside Forge Home get the default mode.
    ///
    /// # Errors
    ///
    /// The failure to create it.
    pub fn ensure_dir(&self, dir: &Path) -> io::Result<()> {
        if let Some(parent) = self.root.parent() {
            fs::create_dir_all(parent)?;
        }
        DirBuilder::new().recursive(true).mode(0o700).create(dir)
    }

    /// A fresh temp path inside `dir`, for something to be renamed into place as `name`.
    #[must_use]
    pub fn temp_path(dir: &Path, name: &str) -> PathBuf {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        dir.join(format!("{TEMP_PREFIX}{}-{n}-{name}", std::process::id()))
    }

    /// Builds something at a fresh temp path beside `target` with `build`, then renames it
    /// over `target`. On failure the temp is removed; if that fails too, the error says so
    /// (the next mutating run removes it).
    ///
    /// # Errors
    ///
    /// `build`'s error, or the failure to rename, each with any failure to clean up.
    pub(crate) fn put_in_place(
        target: &Path,
        build: impl FnOnce(&Path) -> Result<(), String>,
    ) -> Result<(), String> {
        let (dir, name) = beside(target)?;
        let temp = Self::temp_path(dir, name);
        let put = build(&temp).and_then(|()| {
            fs::rename(&temp, target)
                .map_err(|error| format!("could not put {} in place: {error}", target.display()))
        });
        put.map_err(|error| match remove_any(&temp) {
            Err(cleanup) if cleanup.kind() != ErrorKind::NotFound => format!(
                "{error}; and could not remove {} ({cleanup}), which the next mutating run removes",
                temp.display()
            ),
            _ => error,
        })
    }

    /// Removes directory `dir`: renamed to a temp name beside it first, so it is gone at once,
    /// then removed with [`remove_tree`]. A crash in between leaves only a temp directory, which
    /// the next mutating run removes.
    ///
    /// # Errors
    ///
    /// The failure to rename or to remove.
    pub(crate) fn discard(dir: &Path) -> Result<(), String> {
        let (parent, name) = beside(dir)?;
        let temp = Self::temp_path(parent, name);
        fs::rename(dir, &temp)
            .map_err(|error| format!("could not remove {}: {error}", dir.display()))?;
        remove_tree(&temp).map_err(|error| format!("could not remove {}: {error}", temp.display()))
    }

    /// Removes a link (or file); one already missing is fine.
    ///
    /// # Errors
    ///
    /// Any other failure to remove it.
    pub(crate) fn remove_link(link: &Path) -> Result<(), String> {
        match fs::remove_file(link) {
            Err(error) if error.kind() != ErrorKind::NotFound => {
                Err(format!("could not remove {}: {error}", link.display()))
            }
            _ => Ok(()),
        }
    }

    /// Removes the temp files and directories a crashed run left. Only call it under the lock.
    ///
    /// # Errors
    ///
    /// The first failure to read a directory or remove a leftover.
    pub fn remove_stale_temps(&self) -> io::Result<Vec<PathBuf>> {
        let stale = self.stale_temps()?;
        for path in &stale {
            remove_any(path)?;
        }
        Ok(stale)
    }

    /// The temp files and directories in the places forgeup makes them, in path order. Without
    /// the lock, some may belong to a run still going.
    ///
    /// # Errors
    ///
    /// The first failure to read a directory.
    pub fn stale_temps(&self) -> io::Result<Vec<PathBuf>> {
        let mut dirs = vec![
            self.root.clone(),
            self.bin_dir(),
            self.tools_dir(),
            self.profiles_dir(),
        ];
        for parent in [self.tools_dir(), self.profiles_dir()] {
            for name in entry_names(&parent)? {
                if !name.starts_with(TEMP_PREFIX) {
                    dirs.push(parent.join(name));
                }
            }
        }
        let mut found = Vec::new();
        for dir in dirs {
            for name in entry_names(&dir)? {
                if name.starts_with(TEMP_PREFIX) {
                    found.push(dir.join(name));
                }
            }
        }
        found.sort();
        Ok(found)
    }
}

/// The directory `path` is in, and its name, for a temp path beside it.
fn beside(path: &Path) -> Result<(&Path, &str), String> {
    let dir = path
        .parent()
        .ok_or_else(|| format!("{} has no parent directory", path.display()))?;
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("temp");
    Ok((dir, name))
}

/// What `parse` makes of each UTF-8 name in `dir`, sorted; names it rejects are skipped, and
/// a missing directory has none.
fn sorted_entries<T: Ord>(dir: &Path, parse: impl Fn(&str) -> Option<T>) -> io::Result<Vec<T>> {
    let mut found: Vec<T> = entry_names(dir)?
        .iter()
        .filter_map(|name| parse(name))
        .collect();
    found.sort();
    Ok(found)
}

/// Whether `path` is a symlink. Not being able to look counts as not one; a caller that must
/// tell absence from failure uses [`is_present`].
fn is_symlink(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_symlink())
}

/// The UTF-8 names in `dir`; none if it is missing or not a directory.
fn entry_names(dir: &Path) -> io::Result<Vec<String>> {
    let entries = match fs::read_dir(dir) {
        Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
            return Ok(Vec::new());
        }
        result => result?,
    };
    let mut names = Vec::new();
    for entry in entries {
        if let Ok(name) = entry?.file_name().into_string() {
            names.push(name);
        }
    }
    Ok(names)
}

/// Whether something is at `path`, without following a link. Only its absence is `false`.
///
/// # Errors
///
/// Any other failure to look, such as a directory that can't be searched.
pub(crate) fn is_present(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

/// Removes a file, a link or a whole directory, without following links.
fn remove_any(path: &Path) -> io::Result<()> {
    if fs::symlink_metadata(path)?.is_dir() {
        remove_tree(path)
    } else {
        fs::remove_file(path)
    }
}

/// Removes directory `path` and everything in it, even directories a Tool made read-only
/// (a backup directory at 0500, say). Links are removed, never followed.
pub(crate) fn remove_tree(path: &Path) -> io::Result<()> {
    make_writable(path)?;
    fs::remove_dir_all(path)
}

fn make_writable(path: &Path) -> io::Result<()> {
    if fs::symlink_metadata(path)?.is_dir() {
        fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
        for entry in fs::read_dir(path)? {
            make_writable(&entry?.path())?;
        }
    }
    Ok(())
}
