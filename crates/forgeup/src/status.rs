//! `forgeup status`: read-only, so it takes no lock. It exits 0 whatever the daemons' states.

use crate::{
    Context, ProfileName,
    home::ForgeHome,
    lifecycle::running_key,
    readiness::pinned_identity,
    service::{InstanceState, UnitState},
};
use forge_tool_contract::{Status, ToolName, client};
use serde_json::{Value, json};
use std::{fs, path::Path};

/// One Tool in one Profile.
struct Row {
    profile: ProfileName,
    tool: ToolName,
    /// The pinned key; `None` for data without a pin.
    pinned: Option<String>,
    previous: Option<String>,
    state: InstanceState,
    /// The status answer of a running instance; `None` when it isn't running or didn't answer.
    running: Option<Status>,
}

pub(crate) fn status(
    context: &mut Context<'_>,
    tool: Option<&str>,
    profile: Option<&str>,
    json: bool,
) -> Result<(), String> {
    let home = context.home()?;
    let tool = tool
        .map(ToolName::new)
        .transpose()
        .map_err(|error| error.to_string())?;
    let profiles = match profile {
        Some(flag) => {
            let profile = ProfileName::select(Some(flag), None)?;
            if profile != ProfileName::default_profile() && !home.profile_dir(&profile).is_dir() {
                return Err(format!(
                    "Profile {profile} does not exist; run: forgeup profile create {profile}"
                ));
            }
            vec![profile]
        }
        None => home
            .profiles()
            .map_err(|error| format!("could not read Forge Home: {error}"))?,
    };
    let mut rows = Vec::new();
    for profile in profiles {
        let read =
            |error: std::io::Error| format!("could not read the Tools of {profile}: {error}");
        let mut tools: Vec<(ToolName, bool)> = home
            .pinned_tools(&profile)
            .map_err(read)?
            .into_iter()
            .map(|tool| (tool, true))
            .chain(
                home.unpinned_data(&profile)
                    .map_err(read)?
                    .into_iter()
                    .map(|tool| (tool, false)),
            )
            .filter(|(found, _)| tool.as_ref().is_none_or(|wanted| wanted == found))
            .collect();
        tools.sort_by(|a, b| a.0.cmp(&b.0));
        for (tool, has_pin) in tools {
            rows.push(row(context, &home, profile.clone(), tool, has_pin)?);
        }
    }
    if json {
        let rows: Vec<Value> = rows.iter().map(row_json).collect();
        return context.say(&Value::Array(rows).to_string());
    }
    if rows.is_empty() {
        return context.say("no Tools in any Profile");
    }
    for row in &rows {
        let line = row_line(&home, row);
        context.say(&line)?;
    }
    Ok(())
}

fn row(
    context: &Context<'_>,
    home: &ForgeHome,
    profile: ProfileName,
    tool: ToolName,
    has_pin: bool,
) -> Result<Row, String> {
    let state = context
        .service
        .state(home, &tool, &profile)
        .map_err(|error| {
            format!(
                "could not read the state of {} in {profile}: {error}",
                tool.program_name()
            )
        })?;
    // Only a running daemon can answer; one waiting to restart, stopped or failed has none.
    let running = if state.state == UnitState::Running {
        client::status(&home.socket(&profile, &tool), context.timing.status_timeout).ok()
    } else {
        None
    };
    Ok(Row {
        pinned: has_pin.then(|| link_key(&home.pin_link(&profile, &tool), &tool)),
        previous: fs::symlink_metadata(home.previous_link(&profile, &tool))
            .is_ok()
            .then(|| link_key(&home.previous_link(&profile, &tool), &tool)),
        profile,
        tool,
        state,
        running,
    })
}

/// The key a link points at, or its raw target when forgeup didn't write it.
fn link_key(link: &Path, tool: &ToolName) -> String {
    ForgeHome::linked_key(link, tool).unwrap_or_else(|| {
        fs::read_link(link).map_or_else(|_| String::new(), |target| target.display().to_string())
    })
}

fn row_line(home: &ForgeHome, row: &Row) -> String {
    let state = match row.state.state {
        UnitState::Stopped => "stopped".to_owned(),
        UnitState::Running => "running".to_owned(),
        UnitState::Restarting { count } => format!("restarting {count}"),
        UnitState::Failed { exit } => format!("failed exit {exit}"),
    };
    let enabled = if row.state.enabled {
        "enabled"
    } else {
        "disabled"
    };
    let mut line = format!(
        "{} {} {} {state}, {enabled}",
        row.profile,
        row.tool,
        row.pinned.as_deref().unwrap_or("-")
    );
    match &row.running {
        Some(status) => {
            line.push_str(", runs ");
            line.push_str(&running_key(home, &row.tool, &status.identity));
            if row.pinned.is_some()
                && pinned_identity(home, &row.tool, &row.profile)
                    .is_ok_and(|pinned| pinned != status.identity)
            {
                line.push_str(", restart pending");
            }
        }
        None if row.state.state == UnitState::Running => line.push_str(", not answering"),
        None => {}
    }
    if row.previous.is_some() {
        line.push_str(", rollback available");
    }
    if row.pinned.is_none() {
        line.push_str(", data without a pin");
    }
    line
}

fn row_json(row: &Row) -> Value {
    let (state, exit, restarts) = match row.state.state {
        UnitState::Stopped => ("stopped", None, None),
        UnitState::Running => ("running", None, None),
        UnitState::Restarting { count } => ("restarting", None, Some(count)),
        UnitState::Failed { exit } => ("failed", Some(exit), None),
    };
    json!({
        "profile": row.profile.to_string(),
        "tool": row.tool.to_string(),
        "pinned": row.pinned,
        "previous": row.previous,
        "state": state,
        "exit": exit,
        "restarts": restarts,
        "enabled": row.state.enabled,
        "running": row.running.as_ref().map(|status| json!({
            "identity": status.identity,
            "started": status.started,
        })),
    })
}
