//! `forgeup start`, `stop` and `restart`, of one Tool or of every Tool in a Profile. "Started"
//! means ready: start and restart wait for the pinned build to answer its status query.

use crate::{
    Context, ProfileName,
    home::ForgeHome,
    lock::Lock,
    readiness::{now_ms, pinned_identity, profile_flag, wait_ready},
    service::UnitState,
};
use forge_tool_contract::{Identity, ToolName, client};
use std::fs;

/// What the command does to each instance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Action {
    Start,
    Stop,
    Restart,
}

impl Action {
    fn verb(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::Stop => "stop",
            Self::Restart => "restart",
        }
    }
}

pub(crate) fn lifecycle(
    context: &mut Context<'_>,
    action: Action,
    tool: Option<&str>,
    profile: Option<&str>,
) -> Result<(), String> {
    let home = context.writable_home()?;
    let tool = tool
        .map(ToolName::new)
        .transpose()
        .map_err(|error| error.to_string())?;
    let profile = context.selected_profile(profile)?;
    let _lock = Lock::take(&home)?;
    if profile != ProfileName::default_profile() && !home.profile_dir(&profile).is_dir() {
        return Err(format!(
            "Profile {profile} does not exist; run: forgeup profile create {profile}"
        ));
    }
    match tool {
        Some(tool) => one(context, &home, action, &tool, &profile),
        None => whole_profile(context, &home, action, &profile),
    }
}

/// Goes through the Profile's Tools in name order, carrying on past failures.
fn whole_profile(
    context: &mut Context<'_>,
    home: &ForgeHome,
    action: Action,
    profile: &ProfileName,
) -> Result<(), String> {
    let tools = home
        .pinned_tools(profile)
        .map_err(|error| format!("could not read the Tools of {profile}: {error}"))?;
    if tools.is_empty() {
        return context.say(&format!("nothing to {}", action.verb()));
    }
    let mut failed = 0;
    for tool in &tools {
        if let Err(message) = one(context, home, action, tool, profile) {
            failed += 1;
            let _ = writeln!(context.stderr, "forgeup: {message}");
        }
    }
    if failed == 0 {
        Ok(())
    } else {
        Err(format!(
            "{failed} of {} Tools in {profile} failed to {}",
            tools.len(),
            action.verb()
        ))
    }
}

fn one(
    context: &mut Context<'_>,
    home: &ForgeHome,
    action: Action,
    tool: &ToolName,
    profile: &ProfileName,
) -> Result<(), String> {
    let program = tool.program_name();
    let instance = format!("{program} in {profile}");
    let service = context.service;
    service
        .check_init(tool)
        .map_err(|error| format!("could not {} {instance}: {error}", action.verb()))?;
    let state = service
        .state(home, tool, profile)
        .map_err(|error| format!("could not read the state of {instance}: {error}"))?;
    let running = matches!(
        state.state,
        UnitState::Running | UnitState::Restarting { .. }
    );
    match action {
        Action::Start => {
            let pinned = pinned_identity(home, tool, profile)?;
            if running {
                context.say(&format!("{instance} is already running"))?;
                warn_if_restart_pending(context, home, tool, profile, &pinned);
                return Ok(());
            }
            let began = now_ms();
            service
                .start(home, tool, profile)
                .map_err(|error| format!("could not start {instance}: {error}"))?;
            wait_ready(context, home, tool, profile, &pinned, began)?;
            context.say(&format!("started {instance}"))
        }
        Action::Stop => {
            if state.state == UnitState::Stopped && !state.enabled {
                return context.say(&format!("{instance} is already stopped"));
            }
            service
                .stop(home, tool, profile)
                .map_err(|error| format!("could not stop {instance}: {error}"))?;
            context.say(&format!("stopped {instance}"))
        }
        Action::Restart => {
            if !running {
                return Err(format!(
                    "{instance} is not running; use `forgeup start {tool}{}`",
                    profile_flag(profile)
                ));
            }
            let pinned = pinned_identity(home, tool, profile)?;
            let began = now_ms();
            service
                .restart(home, tool, profile)
                .map_err(|error| format!("could not restart {instance}: {error}"))?;
            wait_ready(context, home, tool, profile, &pinned, began)?;
            context.say(&format!("restarted {instance}"))
        }
    }
}

/// Warns when the running build isn't the pinned one. A daemon that doesn't answer gets no
/// warning: forgeup can't tell what it runs.
fn warn_if_restart_pending(
    context: &mut Context<'_>,
    home: &ForgeHome,
    tool: &ToolName,
    profile: &ProfileName,
    pinned: &Identity,
) {
    let Ok(status) = client::status(&home.socket(profile, tool), context.timing.status_timeout)
    else {
        return;
    };
    if status.identity == *pinned {
        return;
    }
    let running = running_key(home, tool, &status.identity);
    context.warn(&format!(
        "`{}` in `{profile}` still runs `{running}`; run `forgeup restart {tool}{}`",
        tool.program_name(),
        profile_flag(profile)
    ));
}

/// The key a running build goes by: the installed key whose `identity.json` is `identity`,
/// else `<version>+<commit12>`.
pub(crate) fn running_key(home: &ForgeHome, tool: &ToolName, identity: &Identity) -> String {
    installed_key(home, tool, identity).unwrap_or_else(|| {
        let commit = identity.commit.get(..12).unwrap_or(&identity.commit);
        format!("{}+{commit}", identity.version)
    })
}

/// The installed key whose `identity.json` is `identity`, if there is one.
fn installed_key(home: &ForgeHome, tool: &ToolName, identity: &Identity) -> Option<String> {
    home.keys(tool).ok()?.into_iter().find(|key| {
        fs::read_to_string(home.identity_file(tool, key))
            .ok()
            .and_then(|text| serde_json::from_str::<Identity>(&text).ok())
            .is_some_and(|installed| installed == *identity)
    })
}
