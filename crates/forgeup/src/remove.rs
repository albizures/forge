//! `forgeup remove`: deletes an installed build that no Profile pins.

use crate::{
    Context, ProfileName,
    home::ForgeHome,
    lock::Lock,
    refusal::{Live, and_list, stop_first},
};
use forge_tool_contract::ToolName;

pub(crate) fn remove(context: &mut Context<'_>, tool: &str, key: &str) -> Result<(), String> {
    let home = context.writable_home()?;
    let tool = ToolName::new(tool).map_err(|error| error.to_string())?;
    let _lock = Lock::take(&home)?;
    let program = tool.program_name();
    let key = home.resolve_key(&tool, key)?;
    let profiles = home
        .profiles()
        .map_err(|error| format!("could not read the Profiles: {error}"))?;
    let naming = |link: &dyn Fn(&ProfileName) -> std::path::PathBuf| -> Vec<String> {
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
    ForgeHome::discard(&home.build_dir(&tool, &key))?;
    for profile in &profiles {
        let link = home.previous_link(profile, &tool);
        if ForgeHome::linked_key(&link, &tool).as_deref() == Some(&key) {
            ForgeHome::remove_link(&link)?;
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
        ForgeHome::discard(&home.tool_dir(&tool))?;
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
    let mut enabled: Vec<ProfileName> = instances
        .into_iter()
        .filter(|instance| instance.tool == *tool && instance.state.enabled)
        .map(|instance| instance.profile)
        .collect();
    enabled.sort();
    let (place, flag) = match enabled.as_slice() {
        [] => return Ok(()),
        [one] => (format!("in Profile {one}"), one.flag()),
        several => {
            let names: Vec<String> = several.iter().map(ToString::to_string).collect();
            (
                format!("in Profiles {}", and_list(&names)),
                " --profile <p>".to_owned(),
            )
        }
    };
    Err(format!(
        "can't remove the last build of {program}: {}",
        stop_first(
            &[(program.clone(), Live::Enabled)],
            &place,
            &format!("forgeup stop {tool}{flag}"),
        )
    ))
}
