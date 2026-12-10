//! The checks before a Workshop Start, which the CLI runs before any Start exists. None of them
//! changes the workshop. Each refusal says what to fix.
use super::{Answered, Workshop, definition, find, project};
use crate::{
    config::Config,
    failure::{Failure, Word},
    kind::Kind,
    paths::{Env, printable},
};
use std::{
    ffi::OsStr,
    path::{Path, PathBuf},
    time::Duration,
};

/// What the checks look at.
pub(crate) struct Asked<'a> {
    pub(crate) name: &'a str,
    pub(crate) kind: Kind,
    pub(crate) working_folder: &'a Path,
    /// The account folder chosen, or none for the Kind's own default inside.
    pub(crate) account_folder: Option<&'a Path>,
    pub(crate) config: &'a Config,
    /// The socket of the herdr the Agent is shown in, or none for a headless one.
    pub(crate) herdr_socket: Option<&'a Path>,
    pub(crate) env: &'a Env,
    pub(crate) wait: Duration,
}

/// Checks the workshop, and gives it, ready to start an Agent in:
/// 1. it exists and is Ready;
/// 2. each tunnel the config requires: its host endpoint exists, the workshop's definition gives
///    that `system` slot that endpoint, and `workshop connections` shows it connected;
/// 3. for a herdr tab, a tunnel whose host endpoint is the herdr's socket is connected;
/// 4. the working folder and the account folder exist inside;
/// 5. the Kind is on `PATH` inside.
pub(crate) fn check(asked: &Asked<'_>) -> Result<Workshop, Failure> {
    let name = asked.name;
    let program = find(
        asked
            .env
            .get(OsStr::new("PATH"))
            .map(std::ffi::OsString::as_os_str),
    )
    .ok_or_else(|| {
        Failure::new(
            Word::WorkshopUnavailable,
            format!(
                "workshop is not on PATH, so nothing can be started in workshop {name}. \
                     Install Workshop, or start the Agent on the host with --isolation none."
            ),
        )
    })?;
    let project = project(asked.working_folder, name).ok_or_else(|| {
        refused(format!(
            "no folder at or above the working folder {} holds .workshop/{name}.yaml, so it is \
             not in workshop {name}'s project. Start the Agent in a folder under the project \
             that holds the workshop's definition, which the workshop sees at its host path.",
            printable(&asked.working_folder.to_string_lossy())
        ))
    })?;
    let workshop = Workshop {
        program,
        name: name.to_owned(),
        project,
        env: Some(asked.env.clone()),
        wait: asked.wait,
    };
    ready(&workshop)?;
    tunnels(&workshop, asked)?;
    herdr(&workshop, asked)?;
    inside(&workshop, asked)?;
    Ok(workshop)
}

fn refused(message: String) -> Failure {
    Failure::new(Word::WorkshopRefused, message)
}

fn unavailable(workshop: &Workshop, why: &str) -> Failure {
    Failure::new(
        Word::WorkshopUnavailable,
        format!(
            "crew cannot tell whether workshop {} is fit for a Start: {why}.",
            workshop.name
        ),
    )
    .hint(format!("workshop info {}", workshop.name))
}

/// What a workshop command answered when it succeeded; a failure when it did not.
fn answered(workshop: &Workshop, done: Result<Answered, String>) -> Result<String, Failure> {
    let answered = done.map_err(|why| unavailable(workshop, &why))?;
    if answered.status.success() {
        Ok(answered.stdout)
    } else {
        Err(unavailable(workshop, &answered.why()))
    }
}

/// 1. The workshop exists and is Ready.
fn ready(workshop: &Workshop) -> Result<(), Failure> {
    let name = &workshop.name;
    let info = workshop.info().map_err(|why| unavailable(workshop, &why))?;
    if !info.status.success() {
        // A workshop that does not exist is not listed; one that cannot be listed cannot tell.
        answered(workshop, workshop.list())?;
        return Err(refused(format!(
            "workshop info {name} failed ({}): the workshop may never have been launched. \
             Launch it, or name a workshop that exists.",
            info.why()
        ))
        .hint(format!("workshop launch {name}")));
    }
    let status = status(&info.stdout)
        .ok_or_else(|| unavailable(workshop, "workshop info gave no status"))?;
    if status.eq_ignore_ascii_case("ready") {
        return Ok(());
    }
    let fix = if status.eq_ignore_ascii_case("stopped") || status.eq_ignore_ascii_case("off") {
        format!("workshop start {name}")
    } else {
        format!("workshop info {name}")
    };
    Err(refused(format!(
        "workshop {name} is {}, not Ready. Start it, or wait until it is Ready.",
        printable(&status)
    ))
    .hint(fix))
}

/// The status `workshop info` gives, in its YAML.
fn status(info: &str) -> Option<String> {
    let info: serde_yaml::Value = serde_yaml::from_str(info).ok()?;
    info.get("status")?.as_str().map(str::to_owned)
}

/// 2. Each tunnel the config requires.
fn tunnels(workshop: &Workshop, asked: &Asked<'_>) -> Result<(), Failure> {
    if asked.config.tunnels.is_empty() {
        return Ok(());
    }
    let name = &workshop.name;
    let definition_path = definition(&workshop.project, name);
    let slots = defined(workshop)?;
    let mut connections = None;
    for tunnel in &asked.config.tunnels {
        let slot = &tunnel.slot;
        let endpoint = printable(&tunnel.endpoint.to_string_lossy());
        if std::fs::symlink_metadata(&tunnel.endpoint).is_err() {
            return Err(refused(format!(
                "the host endpoint {endpoint} of the tunnel crew's config requires for slot \
                 {slot} does not exist, so whatever serves it is off. Turn it on, then try \
                 again."
            )));
        }
        let given = slots
            .iter()
            .find(|(named, _)| named == slot)
            .map(|(_, endpoint)| expand(endpoint, asked.env));
        if given.as_deref() != Some(tunnel.endpoint.as_path()) {
            let says = given.map_or_else(
                || "has no system tunnel slot of that name".to_owned(),
                |given| format!("gives it {}", printable(&given.to_string_lossy())),
            );
            return Err(refused(format!(
                "crew's config requires workshop {name}'s system slot {slot} to have the host \
                 endpoint {endpoint}, but its definition {} {says}. Give the slot that \
                 endpoint in the definition.",
                printable(&definition_path.to_string_lossy())
            )));
        }
        let listed = match &connections {
            Some(listed) => listed,
            None => connections.insert(answered(workshop, workshop.connections())?),
        };
        if !connected(listed, name, slot) {
            return Err(refused(format!(
                "the tunnel to workshop {name}'s system slot {slot} is not connected. Connect \
                 its plug to the slot once; the connection survives stopping the workshop."
            ))
            .hint(format!(
                "workshop connect {name}/<sdk>:<plug> {name}/system:{slot}"
            )));
        }
    }
    Ok(())
}

/// The `system` SDK's tunnel slots the workshop's definition gives, with their endpoints as
/// written.
fn defined(workshop: &Workshop) -> Result<Vec<(String, String)>, Failure> {
    let path = definition(&workshop.project, &workshop.name);
    std::fs::read_to_string(&path)
        .map_err(|error| error.to_string())
        .and_then(|text| system_slots(&text))
        .map_err(|why| {
            refused(format!(
                "workshop {}'s definition {} cannot be read ({}).",
                workshop.name,
                printable(&path.to_string_lossy()),
                printable(&why)
            ))
        })
}

/// For a herdr tab (check 3), a connected tunnel whose host endpoint is the herdr's socket, so
/// that the Agent inside reaches the herdr that shows it.
fn herdr(workshop: &Workshop, asked: &Asked<'_>) -> Result<(), Failure> {
    let Some(socket) = asked.herdr_socket else {
        return Ok(());
    };
    let name = &workshop.name;
    let shown = printable(&socket.to_string_lossy());
    let same = |endpoint: &Path| {
        endpoint == socket
            || matches!(
                (endpoint.canonicalize(), socket.canonicalize()),
                (Ok(endpoint), Ok(socket)) if endpoint == socket
            )
    };
    let slots: Vec<String> = defined(workshop)?
        .into_iter()
        .filter(|(_, endpoint)| same(&expand(endpoint, asked.env)))
        .map(|(slot, _)| slot)
        .collect();
    let Some(first) = slots.first() else {
        return Err(refused(format!(
            "workshop {name}'s definition {} gives no system tunnel slot the herdr socket {shown} \
             as its endpoint, so the Agent could not reach herdr. Add such a slot to the \
             definition and connect it, or start the Agent headless.",
            printable(&definition(&workshop.project, name).to_string_lossy())
        ))
        .hint("forge-crew start --terminal headless"));
    };
    let listed = answered(workshop, workshop.connections())?;
    if slots.iter().any(|slot| connected(&listed, name, slot)) {
        return Ok(());
    }
    Err(refused(format!(
        "the tunnel from the herdr socket {shown} to workshop {name}'s system slot {first} is \
         not connected. Connect its plug to the slot once; the connection survives stopping the \
         workshop."
    ))
    .hint(format!(
        "workshop connect {name}/<sdk>:<plug> {name}/system:{first}"
    )))
}

/// The `system` SDK's tunnel slots in a workshop definition, with their endpoints as written.
fn system_slots(text: &str) -> Result<Vec<(String, String)>, String> {
    let definition: serde_yaml::Value =
        serde_yaml::from_str(text).map_err(|error| format!("it is not YAML: {error}"))?;
    let mut slots = Vec::new();
    let sdks = definition
        .get("sdks")
        .and_then(serde_yaml::Value::as_sequence);
    for sdk in sdks.into_iter().flatten() {
        if sdk.get("name").and_then(serde_yaml::Value::as_str) != Some("system") {
            continue;
        }
        let Some(declared) = sdk.get("slots").and_then(serde_yaml::Value::as_mapping) else {
            continue;
        };
        for (slot, declaration) in declared {
            let tunnel = declaration
                .get("interface")
                .and_then(serde_yaml::Value::as_str)
                == Some("tunnel");
            if let (true, Some(slot), Some(endpoint)) = (
                tunnel,
                slot.as_str(),
                declaration
                    .get("endpoint")
                    .and_then(serde_yaml::Value::as_str),
            ) {
                slots.push((slot.to_owned(), endpoint.to_owned()));
            }
        }
    }
    Ok(slots)
}

/// An endpoint as Workshop reads it: it expands only `$HOME` and `$XDG_RUNTIME_DIR`.
fn expand(endpoint: &str, env: &Env) -> PathBuf {
    let mut expanded = endpoint.to_owned();
    for name in ["XDG_RUNTIME_DIR", "HOME"] {
        if let Some(value) = env.get(OsStr::new(name)).and_then(|value| value.to_str()) {
            expanded = expanded.replace(&format!("${{{name}}}"), value);
            expanded = expanded.replace(&format!("${name}"), value);
        }
    }
    PathBuf::from(expanded)
}

/// Whether `workshop connections` shows a connection to the workshop's system slot. Its lines are
/// `INTERFACE PLUG SLOT NOTES`; a plug that is not connected has no slot.
fn connected(listed: &str, name: &str, slot: &str) -> bool {
    let full = format!("{name}/system:{slot}");
    let short = format!("system:{slot}");
    listed.lines().skip(1).any(|line| {
        let columns: Vec<&str> = line.split_whitespace().collect();
        matches!(columns.as_slice(), ["tunnel", _, connected, ..] if *connected == full || *connected == short)
    })
}

/// 4 and 5. The folders and the Kind inside.
fn inside(workshop: &Workshop, asked: &Asked<'_>) -> Result<(), Failure> {
    let name = &workshop.name;
    let mut folders = vec![asked.working_folder];
    folders.extend(asked.account_folder);
    let super::Inside { missing, kind } = workshop
        .look_inside(asked.kind, &folders)
        .map_err(|why| unavailable(workshop, &why))?;
    if let Some(folder) = missing.first() {
        let what = if folder == asked.working_folder {
            "working folder"
        } else {
            "account folder"
        };
        return Err(refused(format!(
            "the {what} {} is missing inside workshop {name}, which must see it at its host path \
             (Path Parity). Mount the Workspace Root holding it at the same path inside, or \
             choose a folder the workshop has.",
            printable(&folder.to_string_lossy())
        )));
    }
    if kind.is_none() {
        let kind = asked.kind.name();
        return Err(refused(format!(
            "{kind} is not on PATH inside workshop {name}. Install it there from the workshop's \
             setup-base hook, so that refreshing the workshop keeps it."
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{connected, expand, status, system_slots};
    use crate::paths::Env;

    #[test]
    fn the_status_is_read_from_info() {
        assert_eq!(
            status("name: dev\nbase: ubuntu@24.04\nstatus: Ready\n").as_deref(),
            Some("Ready")
        );
        assert_eq!(status("name: dev\n"), None);
        assert_eq!(status(": : :"), None);
    }

    #[test]
    fn the_system_tunnel_slots_are_read_from_a_definition() {
        let slots = system_slots(
            "name: dev\nbase: ubuntu@24.04\nsdks:\n  - name: tools\n    slots:\n      x:\n        interface: tunnel\n        endpoint: /x\n  - name: system\n    slots:\n      tool:\n        interface: tunnel\n        endpoint: $HOME/tool.sock\n      tok:\n        interface: secret\n",
        )
        .unwrap();
        assert_eq!(slots, [("tool".to_owned(), "$HOME/tool.sock".to_owned())]);
        assert_eq!(system_slots("name: dev\n").unwrap(), []);
    }

    #[test]
    fn only_home_and_the_runtime_folder_are_expanded() {
        let env = Env::from([
            ("HOME".into(), "/home/a".into()),
            ("XDG_RUNTIME_DIR".into(), "/run/user/1000".into()),
            ("USER".into(), "a".into()),
        ]);
        assert_eq!(
            expand("$HOME/x.sock", &env),
            std::path::Path::new("/home/a/x.sock")
        );
        assert_eq!(
            expand("${XDG_RUNTIME_DIR}/x.sock", &env),
            std::path::Path::new("/run/user/1000/x.sock")
        );
        assert_eq!(
            expand("$USER/x.sock", &env),
            std::path::Path::new("$USER/x.sock")
        );
    }

    #[test]
    fn a_connection_shows_the_slot() {
        let listed = "INTERFACE  PLUG            SLOT              NOTES\ntunnel     dev/tools:tool  dev/system:tool   manual\ntunnel     dev/tools:other -                 -\n";
        assert!(connected(listed, "dev", "tool"));
        assert!(!connected(listed, "dev", "other"));
        assert!(!connected(listed, "dev", "missing"));
    }
}
