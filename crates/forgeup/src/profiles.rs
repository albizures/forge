//! `forgeup profile`: create (empty or cloned), delete and list Profiles.

use crate::{
    Context, ProfileName,
    home::{ForgeHome, remove_tree},
    lock::Lock,
    service::UnitState,
};
use forge_tool_contract::ToolName;
use serde_json::{Value, json};
use std::{
    fs::{self, DirBuilder},
    io::{self, ErrorKind},
    os::unix::fs::{DirBuilderExt, PermissionsExt, symlink},
    path::Path,
};

pub(crate) fn create(
    context: &mut Context<'_>,
    name: &str,
    from: Option<&str>,
) -> Result<(), String> {
    let home = context.writable_home()?;
    let profile = ProfileName::new(name)?;
    if profile == ProfileName::default_profile() {
        return Err("the Default Profile always exists; it can't be created by name".to_owned());
    }
    let source = from.map(ProfileName::new).transpose()?;
    let _lock = Lock::take(&home)?;
    let dir = home.profile_dir(&profile);
    if fs::symlink_metadata(&dir).is_ok() {
        return Err(format!("Profile {profile} already exists"));
    }
    let mut tools = home
        .tools()
        .map_err(|error| format!("could not read the installed Tools: {error}"))?;
    let contents = match &source {
        None => Contents::default(),
        Some(source) => {
            let contents = Contents::of(&home, source)?;
            refuse_running_source(context, &home, source)?;
            tools.extend(contents.links.iter().chain(&contents.data).cloned());
            contents
        }
    };
    for tool in &tools {
        home.check_socket(&profile, tool)?;
    }

    let profiles_dir = home.profiles_dir();
    home.ensure_dir(&profiles_dir)
        .map_err(|error| format!("could not create {}: {error}", profiles_dir.display()))?;
    let temp = ForgeHome::temp_path(&profiles_dir, profile.as_str());
    let built =
        build(&home, &temp, source.as_ref(), &contents).and_then(|()| fs::rename(&temp, &dir));
    if let Err(error) = built {
        // Best effort: a temp directory left here is removed by the next mutating run.
        let _ = remove_tree(&temp);
        return Err(format!("could not create Profile {profile}: {error}"));
    }
    match source {
        None => context.say(&format!("created Profile {profile}")),
        Some(source) => context.say(&format!("created Profile {profile} from {source}")),
    }
}

/// A clone never copies a store mid-write, and never stops a daemon itself.
fn refuse_running_source(
    context: &Context<'_>,
    home: &ForgeHome,
    source: &ProfileName,
) -> Result<(), String> {
    let instances = context
        .service
        .instances(home, Some(source))
        .map_err(|error| format!("could not tell whether Profile {source} runs: {error}"))?;
    let running: Vec<String> = instances
        .iter()
        .filter(|instance| runs(instance.state.state))
        .map(|instance| instance.tool.program_name())
        .collect();
    if running.is_empty() {
        return Ok(());
    }
    Err(format!(
        "{} run in Profile {source}; stop them first: forgeup stop --profile {source}",
        running.join(", ")
    ))
}

/// Whether an instance in `state` runs: Running, or waiting to restart.
fn runs(state: UnitState) -> bool {
    matches!(state, UnitState::Running | UnitState::Restarting { .. })
}

/// What a clone copies from its source: the Tools it pins and the Tools with a data directory.
#[derive(Default)]
struct Contents {
    links: Vec<ToolName>,
    data: Vec<ToolName>,
}

impl Contents {
    fn of(home: &ForgeHome, source: &ProfileName) -> Result<Self, String> {
        let dir = home.profile_dir(source);
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            // The Default Profile exists before its directory does.
            Err(error)
                if error.kind() == ErrorKind::NotFound
                    && *source == ProfileName::default_profile() =>
            {
                return Ok(Self::default());
            }
            Err(error) if error.kind() == ErrorKind::NotFound => {
                return Err(format!("Profile {source} does not exist"));
            }
            Err(error) => return Err(format!("could not read {}: {error}", dir.display())),
        };
        let mut contents = Self::default();
        for entry in entries {
            let entry =
                entry.map_err(|error| format!("could not read {}: {error}", dir.display()))?;
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            let kind = entry
                .file_type()
                .map_err(|error| format!("could not read {}: {error}", entry.path().display()))?;
            if kind.is_symlink() {
                // `forge-<tool>` only: a `.previous` link is never a valid Tool Name.
                if let Some(tool) = name
                    .strip_prefix("forge-")
                    .and_then(|n| ToolName::new(n).ok())
                {
                    contents.links.push(tool);
                }
            } else if kind.is_dir()
                && let Ok(tool) = ToolName::new(&name)
            {
                contents.data.push(tool);
            }
        }
        contents.links.sort();
        contents.data.sort();
        Ok(contents)
    }
}

/// Builds the new Profile's directory at `temp`.
fn build(
    home: &ForgeHome,
    temp: &Path,
    source: Option<&ProfileName>,
    contents: &Contents,
) -> io::Result<()> {
    DirBuilder::new().mode(0o700).create(temp)?;
    let Some(source) = source else {
        return Ok(());
    };
    for tool in &contents.links {
        let link = home.pin_link(source, tool);
        symlink(fs::read_link(&link)?, temp.join(tool.program_name()))?;
    }
    for tool in &contents.data {
        copy_tree(&home.data_dir(source, tool), &temp.join(tool.as_str()))?;
    }
    Ok(())
}

/// Copies directory `from` to `to` with every file, directory and symlink, keeping modes.
/// Sockets, and anything else that is not one of those three, are skipped.
fn copy_tree(from: &Path, to: &Path) -> io::Result<()> {
    DirBuilder::new().mode(0o700).create(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let (source, target) = (entry.path(), to.join(entry.file_name()));
        let kind = entry.file_type()?;
        if kind.is_symlink() {
            symlink(fs::read_link(&source)?, &target)?;
        } else if kind.is_dir() {
            copy_tree(&source, &target)?;
        } else if kind.is_file() {
            fs::copy(&source, &target)?;
            fs::set_permissions(&target, fs::metadata(&source)?.permissions())?;
        }
    }
    // Last, so a read-only directory could still be filled.
    let mode = fs::metadata(from)?.permissions().mode();
    fs::set_permissions(to, fs::Permissions::from_mode(mode))
}

pub(crate) fn delete(context: &mut Context<'_>, name: &str) -> Result<(), String> {
    let home = context.writable_home()?;
    let profile = ProfileName::new(name)?;
    if profile == ProfileName::default_profile() {
        return Err("the Default Profile can't be deleted".to_owned());
    }
    let _lock = Lock::take(&home)?;
    let dir = home.profile_dir(&profile);
    if !dir.is_dir() {
        return Err(format!("Profile {profile} does not exist"));
    }
    let instances = context
        .service
        .instances(&home, Some(&profile))
        .map_err(|error| format!("could not tell whether Profile {profile} runs: {error}"))?;
    let live: Vec<String> = instances
        .iter()
        .filter_map(|instance| {
            let how = if runs(instance.state.state) {
                "running"
            } else if instance.state.enabled {
                "enabled"
            } else {
                return None;
            };
            Some(format!("{} ({how})", instance.tool.program_name()))
        })
        .collect();
    if !live.is_empty() {
        return Err(format!(
            "{} in Profile {profile}; stop them first: forgeup stop --profile {profile}",
            live.join(", ")
        ));
    }
    for instance in &instances {
        if let UnitState::Failed { .. } = instance.state.state {
            context
                .service
                .stop(&home, &instance.tool, &profile)
                .map_err(|error| {
                    format!(
                        "could not stop the failed {} in Profile {profile}: {error}",
                        instance.tool.program_name()
                    )
                })?;
        }
    }
    // Renamed away first, so the Profile is gone at once; a crashed run's leftover is a temp
    // directory the next mutating run removes.
    let temp = ForgeHome::temp_path(&home.profiles_dir(), profile.as_str());
    fs::rename(&dir, &temp)
        .map_err(|error| format!("could not delete {}: {error}", dir.display()))?;
    remove_tree(&temp).map_err(|error| format!("could not remove {}: {error}", temp.display()))?;
    context.say(&format!("deleted Profile {profile}"))
}

/// One `profile list` row.
struct Row {
    profile: ProfileName,
    selected: bool,
    /// Each pinned Tool and its key, or the link's target when it isn't a link forgeup wrote.
    tools: Vec<(ToolName, String)>,
    /// How many instances run; `None` when the service manager couldn't tell.
    running: Option<usize>,
}

/// Read-only, so it takes no lock.
pub(crate) fn list(
    context: &mut Context<'_>,
    json: bool,
    flag: Option<&str>,
) -> Result<(), String> {
    let home = context.home()?;
    let selected = context.selected_profile(flag)?;
    let mut profiles = home
        .profiles()
        .map_err(|error| format!("could not read the Profiles: {error}"))?;
    // The Default Profile exists before its directory does.
    if !profiles.contains(&ProfileName::default_profile()) {
        profiles.push(ProfileName::default_profile());
        profiles.sort();
    }
    let instances = match context.service.instances(&home, None) {
        Ok(instances) => Some(instances),
        Err(error) => {
            context.warn(&format!("could not tell which instances run: {error}"));
            None
        }
    };
    let mut rows = Vec::new();
    for profile in profiles {
        let tools = Contents::of(&home, &profile)?
            .links
            .into_iter()
            .map(|tool| {
                let link = home.pin_link(&profile, &tool);
                let pinned = ForgeHome::linked_key(&link, &tool).unwrap_or_else(|| {
                    fs::read_link(&link).map_or_else(
                        |error| format!("unreadable: {error}"),
                        |target| target.display().to_string(),
                    )
                });
                (tool, pinned)
            })
            .collect();
        let running = instances.as_ref().map(|instances| {
            instances
                .iter()
                .filter(|instance| instance.profile == profile && runs(instance.state.state))
                .count()
        });
        rows.push(Row {
            selected: profile == selected,
            profile,
            tools,
            running,
        });
    }

    if json {
        let rows: Vec<Value> = rows
            .into_iter()
            .map(|row| {
                let tools: Vec<Value> = row
                    .tools
                    .iter()
                    .map(|(tool, pinned)| json!({"tool": tool.as_str(), "pinned": pinned}))
                    .collect();
                json!({
                    "profile": row.profile.as_str(),
                    "selected": row.selected,
                    "tools": tools,
                    "running": row.running,
                })
            })
            .collect();
        return context.say(&Value::Array(rows).to_string());
    }
    for row in rows {
        let marker = if row.selected { '*' } else { ' ' };
        let tools = if row.tools.is_empty() {
            "no Tools".to_owned()
        } else {
            row.tools
                .iter()
                .map(|(tool, pinned)| format!("{tool} {pinned}"))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let running = row
            .running
            .map_or_else(|| "?".to_owned(), |count| count.to_string());
        context.say(&format!(
            "{marker} {}  {tools}  {running} running",
            row.profile
        ))?;
    }
    Ok(())
}
