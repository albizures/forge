//! Readiness: a Tool is ready when its status query answers with the pinned build's identity
//! and a start time at or after the moment the command began (forgeup ADR 0004).

use crate::{
    Context, ProfileName,
    home::{ForgeHome, is_present},
    service::{LogSelection, UnitState},
};
use forge_tool_contract::{Identity, NEEDS_OPERATOR_EXIT_CODE, ToolName, client};
use std::{
    fs, thread,
    time::{Instant, SystemTime, UNIX_EPOCH},
};

/// How many log lines a failed wait shows.
const LOG_LINES: usize = 20;

/// The identity of the build a Profile pins for `tool`, from its `identity.json`.
///
/// # Errors
///
/// No pin (naming the `forgeup pin` command), a pin forgeup didn't write, or an unreadable
/// `identity.json`.
pub(crate) fn pinned_identity(
    home: &ForgeHome,
    tool: &ToolName,
    profile: &ProfileName,
) -> Result<Identity, String> {
    check_pinned(home, tool, profile)?;
    let link = home.pin_link(profile, tool);
    let key = ForgeHome::linked_key(&link, tool).ok_or_else(|| {
        format!(
            "{} does not point at an installed build; run: forgeup pin {tool} <key>{}",
            link.display(),
            profile.flag()
        )
    })?;
    let file = home.identity_file(tool, &key);
    let text = fs::read_to_string(&file)
        .map_err(|error| format!("could not read {}: {error}", file.display()))?;
    serde_json::from_str(&text)
        .map_err(|error| format!("could not read {}: {error}", file.display()))
}

/// Refuses a Tool the Profile doesn't pin, naming the `forgeup pin` command.
///
/// # Errors
///
/// No pin link, or one that can't be read.
pub(crate) fn check_pinned(
    home: &ForgeHome,
    tool: &ToolName,
    profile: &ProfileName,
) -> Result<(), String> {
    let link = home.pin_link(profile, tool);
    if is_present(&link).map_err(|error| format!("could not read {}: {error}", link.display()))? {
        Ok(())
    } else {
        Err(format!(
            "{} is not pinned in {profile}; run: forgeup pin {tool} <key>{}",
            tool.program_name(),
            profile.flag()
        ))
    }
}

/// The moment a command began, to compare with a status answer's `started`.
pub(crate) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| {
            u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
        })
}

/// Waits until the instance is ready: its status answers with `pinned` and a `started` at or
/// after `began` (milliseconds since the Unix epoch). Between polls it reads the seam's state.
///
/// # Errors
///
/// "needs an operator" for exit 8 and "failed, exit n" otherwise, each with the last log lines;
/// "stopped" when the instance stopped; "still starting" at the deadline, with the daemon left
/// running.
pub(crate) fn wait_ready(
    context: &Context<'_>,
    home: &ForgeHome,
    tool: &ToolName,
    profile: &ProfileName,
    pinned: &Identity,
    began: u64,
) -> Result<(), String> {
    let program = tool.program_name();
    let socket = home.socket(profile, tool);
    let timing = *context.timing;
    let deadline = Instant::now() + timing.readiness_deadline;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(format!(
                "{program} in {profile} is still starting, see `forgeup logs {tool}{}`",
                profile.flag()
            ));
        }
        if let Ok(status) = client::status(&socket, timing.status_timeout.min(left))
            && status.identity == *pinned
            && status.started >= began
        {
            return Ok(());
        }
        let state = context
            .service
            .state(home, tool, profile)
            .map_err(|error| {
                format!("could not read the state of {program} in {profile}: {error}")
            })?
            .state;
        let ended = match state {
            UnitState::Running | UnitState::Restarting { .. } => None,
            UnitState::Failed {
                exit: NEEDS_OPERATOR_EXIT_CODE,
            } => Some(format!(
                "{program} in {profile} needs an operator (exit {NEEDS_OPERATOR_EXIT_CODE})"
            )),
            UnitState::Failed { exit } => {
                Some(format!("{program} in {profile} failed, exit {exit}"))
            }
            UnitState::Stopped => Some(format!(
                "{program} in {profile} stopped before it was ready"
            )),
        };
        if let Some(ended) = ended {
            return Err(with_logs(context, home, tool, profile, &ended));
        }
        thread::sleep(
            timing
                .poll_interval
                .min(deadline.saturating_duration_since(Instant::now())),
        );
    }
}

/// `message`, then the instance's last log lines, indented.
fn with_logs(
    context: &Context<'_>,
    home: &ForgeHome,
    tool: &ToolName,
    profile: &ProfileName,
    message: &str,
) -> String {
    let selection = LogSelection::Instance {
        tool: tool.clone(),
        profile: profile.clone(),
    };
    let mut logs = Vec::new();
    match context
        .service
        .logs(home, &selection, false, Some(LOG_LINES), &mut logs)
    {
        Ok(()) => {
            let logs = String::from_utf8_lossy(&logs);
            let mut text = format!("{message}; its last log lines:");
            for line in logs.lines() {
                text.push_str("\n    ");
                text.push_str(line);
            }
            text
        }
        Err(error) => format!("{message}; could not read its logs: {error}"),
    }
}
