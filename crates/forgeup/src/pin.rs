//! `forgeup pin`: points a Profile at an installed build. It never touches shims, units or the
//! daemon.

use crate::{
    Context, ProfileName,
    home::ForgeHome,
    lock::Lock,
    service::{InstanceState, UnitState},
};
use forge_tool_contract::ToolName;
use std::{fs, io::ErrorKind, os::unix::fs::symlink, path::Path};

pub(crate) fn pin(
    context: &mut Context<'_>,
    tool: &str,
    key: &str,
    profile: Option<&str>,
) -> Result<(), String> {
    let home = context.writable_home()?;
    let tool = ToolName::new(tool).map_err(|error| error.to_string())?;
    let profile = context.selected_profile(profile)?;
    let _lock = Lock::take(&home)?;
    let program = tool.program_name();
    let key = home.resolve_key(&tool, key)?;
    home.check_socket(&profile, &tool)?;

    let profile_dir = home.profile_dir(&profile);
    if profile == ProfileName::default_profile() {
        home.ensure_dir(&profile_dir)
            .map_err(|error| format!("could not create {}: {error}", profile_dir.display()))?;
    } else if !profile_dir.is_dir() {
        return Err(format!(
            "Profile {profile} does not exist; run: forgeup profile create {profile}"
        ));
    }
    let link = home.pin_link(&profile, &tool);
    let current = match fs::read_link(&link) {
        Ok(target) => Some(target),
        Err(error) if error.kind() == ErrorKind::NotFound => None,
        Err(error) => return Err(format!("could not read {}: {error}", link.display())),
    };
    let old_key = ForgeHome::linked_key(&link, &tool);
    if old_key.as_deref() == Some(key.as_str()) {
        return context.say(&format!("{program} {key} is already pinned in {profile}"));
    }
    // The pin link is replaced, never removed, so the shim always finds a build.
    if let Some(current) = &current {
        replace_link(&home.previous_link(&profile, &tool), current)?;
    }
    replace_link(&link, &ForgeHome::pin_target(&tool, &key))?;
    context.say(&format!("pinned {program} {key} in {profile}"))?;

    if let Some(current) = current {
        let old = old_key.unwrap_or_else(|| current.display().to_string());
        warn_if_running(context, &home, &tool, &profile, &old);
    }
    Ok(())
}

/// Warns that a running instance still runs the build pinned before. The daemon is left alone.
fn warn_if_running(
    context: &mut Context<'_>,
    home: &ForgeHome,
    tool: &ToolName,
    profile: &ProfileName,
    old: &str,
) {
    let program = tool.program_name();
    let restart = if *profile == ProfileName::default_profile() {
        format!("forgeup restart {tool}")
    } else {
        format!("forgeup restart {tool} --profile {profile}")
    };
    match context.service.state(home, tool, profile) {
        Ok(InstanceState {
            state: UnitState::Running | UnitState::Restarting { .. },
            ..
        }) => context.warn(&format!(
            "`{program}` in `{profile}` still runs `{old}`; run `{restart}`"
        )),
        Ok(_) => {}
        Err(error) => context.warn(&format!(
            "could not tell whether `{program}` in `{profile}` runs ({error}); \
             if it does, it still runs `{old}`; run `{restart}`"
        )),
    }
}

/// Points `link` at `target` through a temp link renamed into place.
pub(crate) fn replace_link(link: &Path, target: &Path) -> Result<(), String> {
    let dir = link.parent().ok_or("a link without a directory")?;
    let name = link
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("link");
    let temp = ForgeHome::temp_path(dir, name);
    let written = symlink(target, &temp).and_then(|()| fs::rename(&temp, link));
    if written.is_err() {
        // Best effort: a temp link left here is removed by the next mutating run.
        let _ = fs::remove_file(&temp);
    }
    written.map_err(|error| format!("could not write {}: {error}", link.display()))
}
