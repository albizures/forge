//! `forgeup remove`: deletes an installed build that no Profile pins.

use crate::{
    Context,
    home::{ForgeHome, remove_tree},
    lock::Lock,
};
use forge_tool_contract::ToolName;
use std::{fs, io::ErrorKind, path::Path};

pub(crate) fn remove(context: &mut Context<'_>, tool: &str, key: &str) -> Result<(), String> {
    let home = context.writable_home()?;
    let tool = ToolName::new(tool).map_err(|error| error.to_string())?;
    let _lock = Lock::take(&home)?;
    let program = tool.program_name();
    let key = home.resolve_key(&tool, key)?;
    let profiles = home
        .profiles()
        .map_err(|error| format!("could not read the Profiles: {error}"))?;
    let naming = |link: &dyn Fn(&crate::ProfileName) -> std::path::PathBuf| -> Vec<String> {
        profiles
            .iter()
            .filter(|profile| ForgeHome::linked_key(&link(profile), &tool).as_deref() == Some(&key))
            .map(ToString::to_string)
            .collect()
    };
    let pinned_by = naming(&|profile| home.pin_link(profile, &tool));
    if !pinned_by.is_empty() {
        return Err(format!(
            "{program} {key} is pinned in {}; pin another build there first",
            pinned_by.join(", ")
        ));
    }
    let lost_rollback = naming(&|profile| home.previous_link(profile, &tool));
    let keys = home
        .keys(&tool)
        .map_err(|error| format!("could not read the builds of {program}: {error}"))?;
    let last = keys == [key.as_str()];
    if last {
        refuse_enabled(context, &home, &tool)?;
        let removed = context
            .service
            .remove_tool(&home, &tool)
            .map_err(|error| error.to_string())?;
        for left in removed.left_alone {
            context.warn(&left.to_string());
        }
    }

    // The build goes first, under a temp name: from here on it is gone, and a crash leaves
    // only a temp directory the next mutating run removes.
    discard(&home.build_dir(&tool, &key))?;
    for profile in &profiles {
        let link = home.previous_link(profile, &tool);
        if ForgeHome::linked_key(&link, &tool).as_deref() == Some(&key) {
            remove_link(&link)?;
        }
    }
    context.say(&format!("removed {program} {key}"))?;
    if !lost_rollback.is_empty() {
        context.say(&format!(
            "{} lost Rollback of {program}",
            lost_rollback.join(", ")
        ))?;
    }
    if last {
        discard(&home.tool_dir(&tool))?;
        context.say(&format!(
            "removed {program}'s shim and service template: no build of it is left"
        ))?;
    }
    Ok(())
}

/// Refuses while any instance of the Tool's template is enabled, in any Profile.
fn refuse_enabled(context: &Context<'_>, home: &ForgeHome, tool: &ToolName) -> Result<(), String> {
    let program = tool.program_name();
    let instances = context.service.instances(home, None).map_err(|error| {
        format!("could not tell whether {program} is enabled anywhere: {error}")
    })?;
    let mut enabled: Vec<String> = instances
        .into_iter()
        .filter(|instance| instance.tool == *tool && instance.state.enabled)
        .map(|instance| instance.profile.to_string())
        .collect();
    enabled.sort();
    if enabled.is_empty() {
        return Ok(());
    }
    Err(format!(
        "{program} is enabled in {}; stop it there before removing its last build: \
         forgeup stop {tool} --profile <p>",
        enabled.join(", ")
    ))
}

/// Renames directory `dir` to a temp name beside it, then removes it.
fn discard(dir: &Path) -> Result<(), String> {
    let parent = dir.parent().ok_or("a directory without a parent")?;
    let name = dir
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("dir");
    let temp = ForgeHome::temp_path(parent, name);
    fs::rename(dir, &temp)
        .map_err(|error| format!("could not remove {}: {error}", dir.display()))?;
    remove_tree(&temp).map_err(|error| format!("could not remove {}: {error}", temp.display()))
}

fn remove_link(link: &Path) -> Result<(), String> {
    match fs::remove_file(link) {
        Err(error) if error.kind() != ErrorKind::NotFound => {
            Err(format!("could not remove {}: {error}", link.display()))
        }
        _ => Ok(()),
    }
}
