//! `forgeup logs`: read-only, so it takes no lock. The seam writes the logs.

use crate::{Context, ProfileName, service::LogSelection};
use forge_tool_contract::ToolName;

/// `<tool>` with `--profile p` is that instance; `<tool>` alone is the instance in the Default
/// Profile, so the `forgeup logs <tool>` forgeup suggests is right whatever `FORGE_PROFILE` is;
/// `--profile p` alone is the whole Profile; neither is everything.
pub(crate) fn logs(
    context: &mut Context<'_>,
    tool: Option<&str>,
    profile: Option<&str>,
    follow: bool,
    lines: Option<usize>,
) -> Result<(), String> {
    let home = context.home()?;
    let tool = tool
        .map(ToolName::new)
        .transpose()
        .map_err(|error| error.to_string())?;
    let profile = profile
        .map(|flag| ProfileName::select(Some(flag), None))
        .transpose()?;
    if let Some(profile) = &profile
        && *profile != ProfileName::default_profile()
        && !home.profile_dir(profile).is_dir()
    {
        return Err(format!(
            "Profile {profile} does not exist; run: forgeup profile create {profile}"
        ));
    }
    let selection = match (tool, profile) {
        (Some(tool), profile) => LogSelection::Instance {
            tool,
            profile: profile.unwrap_or_else(ProfileName::default_profile),
        },
        (None, Some(profile)) => LogSelection::Profile(profile),
        (None, None) => LogSelection::All,
    };
    context
        .service
        .logs(&home, &selection, follow, lines, &mut *context.stdout)
        .map_err(|error| format!("could not read the logs: {error}"))
}
