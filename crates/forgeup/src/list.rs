//! `forgeup list`: read-only, so it takes no lock.

use crate::{Context, home::ForgeHome};
use serde_json::{Value, json};
use std::fs;

/// One installed build and the Profiles that refer to it.
struct Build {
    tool: String,
    key: String,
    identity: Value,
    pinned_by: Vec<String>,
    previous_in: Vec<String>,
}

pub(crate) fn list(context: &mut Context<'_>, json: bool) -> Result<(), String> {
    let home = context.home()?;
    let builds = builds(&home).map_err(|error| format!("could not read Forge Home: {error}"))?;
    if json {
        let rows: Vec<Value> = builds
            .into_iter()
            .map(|build| {
                json!({
                    "tool": build.tool,
                    "key": build.key,
                    "identity": build.identity,
                    "pinned_by": build.pinned_by,
                    "previous_in": build.previous_in,
                })
            })
            .collect();
        return context.say(&Value::Array(rows).to_string());
    }
    if builds.is_empty() {
        return context.say("no Tools installed");
    }
    for build in builds {
        let mut line = format!("{} {}", build.tool, build.key);
        if !build.pinned_by.is_empty() {
            line = format!("{line}  pinned by {}", build.pinned_by.join(", "));
        }
        if !build.previous_in.is_empty() {
            line = format!("{line}  previous in {}", build.previous_in.join(", "));
        }
        context.say(&line)?;
    }
    Ok(())
}

fn builds(home: &ForgeHome) -> std::io::Result<Vec<Build>> {
    let profiles = home.profiles()?;
    let mut builds = Vec::new();
    for tool in home.tools()? {
        for key in home.keys(&tool)? {
            let referring = |link: &dyn Fn(&crate::ProfileName) -> std::path::PathBuf| {
                profiles
                    .iter()
                    .filter(|profile| {
                        ForgeHome::linked_key(&link(profile), &tool).as_deref() == Some(&key)
                    })
                    .map(ToString::to_string)
                    .collect()
            };
            let pinned_by = referring(&|profile| home.pin_link(profile, &tool));
            let previous_in = referring(&|profile| home.previous_link(profile, &tool));
            let text = fs::read_to_string(home.identity_file(&tool, &key))?;
            // An unreadable identity.json is shown as null rather than hiding the build.
            let identity = serde_json::from_str(&text).unwrap_or(Value::Null);
            builds.push(Build {
                tool: tool.to_string(),
                key,
                identity,
                pinned_by,
                previous_in,
            });
        }
    }
    Ok(builds)
}
