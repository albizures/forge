//! `forgeup install`: copies a verified local build into Forge Home. It never pins.

use crate::{Context, ProfileName, home::ForgeHome, lock::Lock};
use forge_tool_contract::{
    Identity, ToolName,
    client::{self, IdentityError, IdentityOutput},
};
use sha2::{Digest, Sha256};
use std::{
    fmt::Write as _,
    fs::{self, OpenOptions},
    io::{self, Write},
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::Path,
    thread,
    time::Duration,
};

pub(crate) fn install(context: &mut Context<'_>, path: &Path) -> Result<(), String> {
    let home = context.writable_home()?;
    let _lock = Lock::take(&home)?;
    let shown = path.display();
    let refused = |reason: &dyn std::fmt::Display| format!("cannot install {shown}: {reason}");

    let mode = fs::metadata(path)
        .map_err(|error| refused(&error))?
        .permissions()
        .mode();
    if !path.is_file() || mode & 0o111 == 0 {
        return Err(refused(&"it is not an executable file"));
    }
    let timeout = context.timing.identity_timeout;
    let output = client::identity_output(path, timeout).map_err(|error| refused(&error))?;
    let tool = ToolName::new(&output.identity.name).map_err(|error| refused(&error))?;
    let program = tool.program_name();
    if path.file_name().and_then(|name| name.to_str()) != Some(program.as_str()) {
        return Err(refused(&format!(
            "its identity names the Tool {tool}, so its file must be named {program}"
        )));
    }
    let key = build_key(&output.identity, path).map_err(|error| refused(&error))?;
    if home.build_dir(&tool, &key).exists() {
        return context.say(&format!("{program} {key} is already installed"));
    }
    // The Default Profile always exists, even before its directory does.
    let mut profiles = home
        .profiles()
        .map_err(|error| format!("could not read the Profiles: {error}"))?;
    profiles.push(ProfileName::default_profile());
    for profile in &profiles {
        home.check_socket(profile, &tool)?;
    }

    copy_in(&home, &tool, &key, path, &output, timeout)?;

    let installed = context
        .service
        .install_tool(&home, &tool)
        .map_err(|error| {
            format!(
                "installed {program} {key}, but could not install its shim and service: {error}"
            )
        })?;
    for left in &installed.left_alone {
        context.warn(&left.to_string());
    }
    context.say(&format!("installed {program} {key}"))
}

/// `<version>+<commit12>`, with `.dirty-<sha256 12>` of the binary for a dirty build.
fn build_key(identity: &Identity, binary: &Path) -> Result<String, String> {
    let commit = identity
        .commit
        .get(..12)
        .filter(|commit| commit.chars().all(|c| c.is_ascii_hexdigit()))
        .ok_or_else(|| {
            format!(
                "its identity's commit {:?} is not a full git hash",
                identity.commit
            )
        })?;
    let version = &identity.version;
    let names_a_directory = !version.is_empty()
        && !version.starts_with('.')
        && version
            .chars()
            .all(|c| c.is_ascii_graphic() && c != '/' && c != '\\');
    if !names_a_directory {
        return Err(format!(
            "its identity's version {version:?} can't name a directory"
        ));
    }
    let mut key = format!("{version}+{commit}");
    if identity.dirty {
        let bytes = fs::read(binary).map_err(|error| error.to_string())?;
        key.push_str(".dirty-");
        for byte in &Sha256::digest(&bytes)[..6] {
            write!(key, "{byte:02x}").map_err(|error| error.to_string())?;
        }
    }
    Ok(key)
}

/// Builds the build's directory under a temp name inside `tools/<tool>/`, verifies the copy
/// gives the same identity, and renames it into place. Removes the temp directory on failure.
fn copy_in(
    home: &ForgeHome,
    tool: &ToolName,
    key: &str,
    source: &Path,
    output: &IdentityOutput,
    timeout: Duration,
) -> Result<(), String> {
    let tool_dir = home.tool_dir(tool);
    home.ensure_dir(&tool_dir)
        .map_err(|error| format!("could not create {}: {error}", tool_dir.display()))?;
    let temp = ForgeHome::temp_path(&tool_dir, key);
    let built = (|| {
        home.ensure_dir(&temp)
            .map_err(|error| format!("could not create {}: {error}", temp.display()))?;
        let binary = temp.join(tool.program_name());
        copy_file(source, &binary)
            .map_err(|error| format!("could not copy {}: {error}", source.display()))?;
        let copied = identity_of_copy(&binary, timeout).map_err(|error| {
            format!(
                "cannot install {}: its copy failed: {error}",
                source.display()
            )
        })?;
        if copied.stdout != output.stdout {
            return Err(format!(
                "cannot install {}: its copy reports another identity than it did",
                source.display()
            ));
        }
        let identity_file = temp.join("identity.json");
        write_new(&identity_file, output.stdout.as_bytes(), 0o444)
            .map_err(|error| format!("could not write {}: {error}", identity_file.display()))?;
        fs::set_permissions(&binary, fs::Permissions::from_mode(0o555))
            .map_err(|error| format!("could not seal {}: {error}", binary.display()))?;
        let build = home.build_dir(tool, key);
        fs::rename(&temp, &build)
            .map_err(|error| format!("could not put {} in place: {error}", build.display()))
    })();
    if built.is_err() {
        // Best effort: a temp directory left here is removed by the next mutating run.
        let _ = fs::remove_dir_all(&temp);
    }
    built
}

/// Runs identity on a file just written. Another thread of this process that forks while the
/// file is still open for writing holds it open in its child until that child execs, which
/// makes running it fail with "text file busy" for a moment; that is waited out.
fn identity_of_copy(binary: &Path, timeout: Duration) -> Result<IdentityOutput, IdentityError> {
    let mut tries = 0;
    loop {
        match client::identity_output(binary, timeout) {
            Err(IdentityError::Spawn(error))
                if error.kind() == io::ErrorKind::ExecutableFileBusy && tries < 100 =>
            {
                tries += 1;
                thread::sleep(Duration::from_millis(10));
            }
            result => return result,
        }
    }
}

/// Copies `source` to a new file `target`, at mode 0700 until it is sealed.
fn copy_file(source: &Path, target: &Path) -> io::Result<()> {
    let mut from = fs::File::open(source)?;
    let mut to = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o700)
        .open(target)?;
    io::copy(&mut from, &mut to)?;
    to.sync_all()
}

fn write_new(target: &Path, bytes: &[u8], mode: u32) -> io::Result<()> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(mode)
        .open(target)?;
    file.write_all(bytes)?;
    file.sync_all()
}
