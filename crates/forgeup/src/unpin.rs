//! `forgeup unpin`: takes a Tool out of a Profile. Its data stays for a later `pin` to adopt.

use crate::{Context, home::ForgeHome, lock::Lock, readiness::check_pinned};
use forge_tool_contract::ToolName;

pub(crate) fn unpin(
    context: &mut Context<'_>,
    tool: &str,
    profile: Option<&str>,
) -> Result<(), String> {
    let home = context.writable_home()?;
    let tool = ToolName::new(tool).map_err(|error| error.to_string())?;
    let profile = context.selected_profile(profile)?;
    let _lock = Lock::take(&home)?;
    let program = tool.program_name();
    home.check_profile_exists(&profile)?;
    check_pinned(&home, &tool, &profile)?;
    let state = context
        .service
        .state(&home, &tool, &profile)
        .map_err(|error| format!("could not tell whether {program} in {profile} runs: {error}"))?;
    let live = if state.state.is_running() {
        Some("running")
    } else if state.enabled {
        Some("enabled")
    } else {
        None
    };
    if let Some(live) = live {
        return Err(format!(
            "{program} in {profile} is {live}; stop it first: forgeup stop {tool}{}",
            profile.flag()
        ));
    }

    // The previous pin goes first: a crash in between leaves a pin without one, as after a clone.
    ForgeHome::remove_link(&home.previous_link(&profile, &tool))?;
    ForgeHome::remove_link(&home.pin_link(&profile, &tool))?;
    context.say(&format!("unpinned {program} in {profile}"))
}
