//! `forgeup rollback`: puts back the build a Profile pinned before, with a store it can open
//! (forgeup ADR 0003).

use crate::{
    Context, ProfileName,
    home::{ForgeHome, is_present},
    lock::Lock,
    readiness::{now_ms, pinned_identity, wait_ready},
    service::UnitState,
};
use forge_tool_contract::{ToolName, client};
use std::{fs, time::Duration};

/// How long `contract restore` may run: putting back a large store can take a while.
const RESTORE_TIMEOUT: Duration = Duration::from_secs(600);

pub(crate) fn rollback(
    context: &mut Context<'_>,
    tool: &str,
    profile: Option<&str>,
) -> Result<(), String> {
    let home = context.writable_home()?;
    let tool = ToolName::new(tool).map_err(|error| error.to_string())?;
    let profile = context.selected_profile(profile)?;
    let _lock = Lock::take(&home)?;
    let previous = previous_key(&home, &tool, &profile)?;
    let program = tool.program_name();
    let instance = format!("{program} in {profile}");
    let service = context.service;

    let state = service
        .state(&home, &tool, &profile)
        .map_err(|error| format!("could not read the state of {instance}: {error}"))?;
    let running = matches!(
        state.state,
        UnitState::Running | UnitState::Restarting { .. }
    );
    if state.enabled || running {
        service
            .stop(&home, &tool, &profile)
            .map_err(|error| format!("could not stop {instance}: {error}"))?;
        context.say(&format!("stopped {instance}"))?;
    }

    let restored = client::restore(
        &home.binary(&tool, &previous),
        &home.data_dir(&profile, &tool),
        RESTORE_TIMEOUT,
    )
    .map_err(|error| format!("could not roll back {instance}, which stays stopped: {error}"))?;
    if !restored.exit.success() {
        let why = if restored.line.is_empty() {
            match restored.exit.code {
                Some(code) => format!("`contract restore` exited {code} without a line"),
                None => "`contract restore` was killed by a signal".to_owned(),
            }
        } else {
            restored.line
        };
        return Err(format!(
            "could not roll back {instance}, which stays stopped: {why}"
        ));
    }
    context.say(&restored.line)?;

    // Renaming `.previous` over the pin swaps the pin and removes `.previous` in one step.
    let pin = home.pin_link(&profile, &tool);
    fs::rename(home.previous_link(&profile, &tool), &pin)
        .map_err(|error| format!("could not write {}: {error}", pin.display()))?;
    context.say(&format!("rolled back {instance} to {previous}"))?;

    if !state.enabled {
        return Ok(());
    }
    let pinned = pinned_identity(&home, &tool, &profile)?;
    let began = now_ms();
    service
        .start(&home, &tool, &profile)
        .map_err(|error| format!("could not start {instance}: {error}"))?;
    wait_ready(context, &home, &tool, &profile, &pinned, began)?;
    context.say(&format!("started {instance}"))
}

/// The key `forge-<tool>.previous` names, when that build is still installed.
fn previous_key(
    home: &ForgeHome,
    tool: &ToolName,
    profile: &ProfileName,
) -> Result<String, String> {
    let unavailable = |why: &str| {
        format!(
            "rollback isn't available for {} in {profile}: {why}",
            tool.program_name()
        )
    };
    let link = home.previous_link(profile, tool);
    if !is_present(&link).map_err(|error| format!("could not read {}: {error}", link.display()))? {
        return Err(unavailable("it has no previous pin"));
    }
    let key = ForgeHome::linked_key(&link, tool).ok_or_else(|| {
        unavailable(&format!(
            "{} does not point at an installed build",
            link.display()
        ))
    })?;
    if !home.binary(tool, &key).is_file() {
        return Err(unavailable(&format!(
            "its previous build {key} is no longer installed"
        )));
    }
    Ok(key)
}
