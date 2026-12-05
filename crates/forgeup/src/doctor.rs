//! `forgeup doctor`: grades the setup ok, warn or fail. Read-only: it takes no lock, changes
//! nothing on disk and makes no mutating seam call.

use crate::{
    Context, ProfileName, home::ForgeHome, readiness::profile_flag, service::TemplateOwner,
};
use forge_tool_contract::ToolName;
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    ffi::OsStr,
    fs, io,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};

/// How bad one finding is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Grade {
    Ok,
    Warn,
    Fail,
}

impl Grade {
    fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Warn => "warn",
            Self::Fail => "fail",
        }
    }
}

/// One printed line.
struct Finding {
    check: &'static str,
    grade: Grade,
    detail: String,
}

/// Every check's findings, in order. A check with no problem gets one ok line.
#[derive(Default)]
struct Report {
    findings: Vec<Finding>,
}

impl Report {
    /// Records `check`: its problems, or one ok line with `ok` when there are none.
    fn check(&mut self, check: &'static str, problems: Vec<(Grade, String)>, ok: &str) {
        if problems.is_empty() {
            self.findings.push(Finding {
                check,
                grade: Grade::Ok,
                detail: ok.to_owned(),
            });
        }
        for (grade, detail) in problems {
            self.findings.push(Finding {
                check,
                grade,
                detail,
            });
        }
    }

    fn failed(&self) -> bool {
        self.findings
            .iter()
            .any(|finding| finding.grade == Grade::Fail)
    }
}

pub(crate) fn doctor(context: &mut Context<'_>, json: bool) -> Result<(), String> {
    let home = context.home()?;
    let mut report = Report::default();
    platform(context, &home, &mut report);
    match Layout::read(&home) {
        Ok(layout) => {
            shell_path(context, &home, &layout, &mut report);
            layout_checks(&home, &layout, &mut report);
            units(context, &home, &layout, &mut report);
        }
        Err(error) => report.check(
            "forge-home",
            vec![(
                Grade::Fail,
                format!("could not read {} ({error})", home.root().display()),
            )],
            "",
        ),
    }
    if json {
        let rows: Vec<Value> = report
            .findings
            .iter()
            .map(|finding| {
                json!({
                    "check": finding.check,
                    "grade": finding.grade.as_str(),
                    "detail": finding.detail,
                })
            })
            .collect();
        context.say(&Value::Array(rows).to_string())?;
    } else {
        for finding in &report.findings {
            let line = format!(
                "{:<4} {}: {}",
                finding.grade.as_str(),
                finding.check,
                finding.detail
            );
            context.say(&line)?;
        }
    }
    if report.failed() {
        let count = report
            .findings
            .iter()
            .filter(|finding| finding.grade == Grade::Fail)
            .count();
        let checks = if count == 1 { "check" } else { "checks" };
        return Err(format!("{count} doctor {checks} failed"));
    }
    Ok(())
}

/// What the service manager reports.
fn platform(context: &Context<'_>, home: &ForgeHome, report: &mut Report) {
    let checks = context.service.checks(home);
    let bin = home.bin_dir();
    if !checks.systemd_is_init {
        report.check(
            "systemd",
            vec![(
                Grade::Warn,
                "systemd is not init, so forgeup can't run Tools; run `forge-<tool> daemon run` yourself"
                    .to_owned(),
            )],
            "",
        );
        return;
    }
    report.check("systemd", Vec::new(), "systemd is init");
    report.check(
        "linger",
        match checks.linger {
            Some(true) => Vec::new(),
            Some(false) => vec![(
                Grade::Warn,
                "linger is off, so Tools stop when you log out; run: loginctl enable-linger $USER"
                    .to_owned(),
            )],
            None => vec![(
                Grade::Warn,
                "could not tell whether linger is on".to_owned(),
            )],
        },
        "linger is on",
    );
    report.check(
        "journal",
        match checks.journal_persistent {
            Some(true) => Vec::new(),
            Some(false) => vec![(
                Grade::Warn,
                "the user journal isn't persistent or readable, so `forgeup logs` may miss lines"
                    .to_owned(),
            )],
            None => vec![(
                Grade::Warn,
                "could not tell whether the user journal is persistent and readable".to_owned(),
            )],
        },
        "the user journal is persistent and readable",
    );
    let ok = format!("the service manager's PATH has {}", bin.display());
    report.check(
        "manager-path",
        match &checks.manager_path {
            Some(path) if on_path(path, &bin) => Vec::new(),
            Some(_) => vec![(
                Grade::Warn,
                format!(
                    "the service manager's PATH lacks {}; add `PATH={}:$PATH` to ~/.config/environment.d/forge.conf",
                    bin.display(),
                    bin.display()
                ),
            )],
            None => vec![(
                Grade::Warn,
                "could not read the service manager's PATH".to_owned(),
            )],
        },
        &ok,
    );
}

/// The shell's PATH: it has the shims, and no other `forge-<tool>` comes before one.
fn shell_path(context: &Context<'_>, home: &ForgeHome, layout: &Layout, report: &mut Report) {
    let bin = home.bin_dir();
    let ok = format!("PATH has {}", bin.display());
    let Some(path) = context
        .environment
        .path
        .as_deref()
        .filter(|path| on_path(path, &bin))
    else {
        report.check(
            "shell-path",
            vec![(
                Grade::Warn,
                format!(
                    "PATH lacks {}, so the Tool Shims aren't found",
                    bin.display()
                ),
            )],
            &ok,
        );
        return;
    };
    let earlier: Vec<PathBuf> = std::env::split_paths(path)
        .take_while(|entry| entry != &bin)
        .collect();
    let mut problems = Vec::new();
    for tool in &layout.installed {
        for dir in &earlier {
            let other = dir.join(tool.program_name());
            if is_executable(&other) {
                problems.push((
                    Grade::Warn,
                    format!(
                        "{} comes before the shim {} on PATH",
                        other.display(),
                        home.shim(tool).display()
                    ),
                ));
                break;
            }
        }
    }
    report.check("shell-path", problems, &ok);
}

/// Whether `dir` is one of `path`'s entries.
fn on_path(path: &OsStr, dir: &Path) -> bool {
    std::env::split_paths(path).any(|entry| entry == dir)
}

fn is_executable(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
}

/// What Forge Home holds.
struct Layout {
    /// Every Profile, `default` included even before it exists.
    profiles: Vec<ProfileName>,
    /// The Tools with at least one build.
    installed: Vec<ToolName>,
}

impl Layout {
    fn read(home: &ForgeHome) -> io::Result<Self> {
        let mut profiles = home.profiles()?;
        let default = ProfileName::default_profile();
        if !profiles.contains(&default) {
            profiles.push(default);
            profiles.sort();
        }
        let mut installed = Vec::new();
        for tool in home.tools()? {
            if !home.keys(&tool)?.is_empty() {
                installed.push(tool);
            }
        }
        Ok(Self {
            profiles,
            installed,
        })
    }
}

/// The checks of Forge Home's own files.
fn layout_checks(home: &ForgeHome, layout: &Layout, report: &mut Report) {
    let checks: [(&'static str, &str, LayoutCheck); 6] = [
        ("pins", "every pin points at an installed build", pins),
        (
            "previous",
            "every previous pin points at an installed build",
            previous,
        ),
        ("data", "every Tool's data has a pin", data),
        ("sockets", "every socket path is within the limit", sockets),
        (
            "shims",
            "every installed Tool has its shim, and no other is left",
            shims,
        ),
        ("temp", "no temp files left by a crashed run", temps),
    ];
    for (check, ok, find) in checks {
        let problems = find(home, layout).unwrap_or_else(|error| {
            vec![(
                Grade::Fail,
                format!("could not read {} ({error})", home.root().display()),
            )]
        });
        report.check(check, problems, ok);
    }
}

type LayoutCheck = fn(&ForgeHome, &Layout) -> io::Result<Vec<(Grade, String)>>;

/// The build a pin or previous link names, and whether it is installed. `Err` holds the raw
/// target of a link forgeup didn't write.
fn link_target(home: &ForgeHome, link: &Path, tool: &ToolName) -> Result<(String, bool), String> {
    match ForgeHome::linked_key(link, tool) {
        Some(key) => {
            let installed = home.binary(tool, &key).is_file();
            Ok((key, installed))
        }
        None => Err(fs::read_link(link).map_or_else(
            |error| error.to_string(),
            |target| target.display().to_string(),
        )),
    }
}

fn pins(home: &ForgeHome, layout: &Layout) -> io::Result<Vec<(Grade, String)>> {
    let mut problems = Vec::new();
    for profile in &layout.profiles {
        for tool in home.pinned_tools(profile)? {
            let program = tool.program_name();
            let hint = format!("run: forgeup pin {tool} <key>{}", profile_flag(profile));
            match link_target(home, &home.pin_link(profile, &tool), &tool) {
                Ok((_, true)) => {}
                Ok((key, false)) => problems.push((
                    Grade::Fail,
                    format!(
                        "{program} in {profile} is pinned to {key}, which is not installed; {hint}"
                    ),
                )),
                Err(target) => problems.push((
                    Grade::Fail,
                    format!(
                        "{program} in {profile} points at {target}, not an installed build; {hint}"
                    ),
                )),
            }
        }
    }
    Ok(problems)
}

fn previous(home: &ForgeHome, layout: &Layout) -> io::Result<Vec<(Grade, String)>> {
    let mut problems = Vec::new();
    for profile in &layout.profiles {
        for tool in home.previous_tools(profile)? {
            let link = format!("{}.previous", tool.program_name());
            let what = match link_target(home, &home.previous_link(profile, &tool), &tool) {
                Ok((_, true)) => continue,
                Ok((key, false)) => format!("{key}, which is not installed"),
                Err(target) => format!("{target}, not an installed build"),
            };
            problems.push((
                Grade::Warn,
                format!("{link} in {profile} points at {what}, so rollback can't use it"),
            ));
        }
    }
    Ok(problems)
}

fn data(home: &ForgeHome, layout: &Layout) -> io::Result<Vec<(Grade, String)>> {
    let mut problems = Vec::new();
    for profile in &layout.profiles {
        let pinned = home.pinned_tools(profile)?;
        for tool in home.data_tools(profile)? {
            if !pinned.contains(&tool) {
                problems.push((
                    Grade::Warn,
                    format!(
                        "Profile {profile} holds data for {tool} but doesn't pin it; run: forgeup pin {tool} <key>{}",
                        profile_flag(profile)
                    ),
                ));
            }
        }
    }
    Ok(problems)
}

/// Every Profile's socket for every Tool it could run: the installed ones and those it pins or
/// holds data for.
fn sockets(home: &ForgeHome, layout: &Layout) -> io::Result<Vec<(Grade, String)>> {
    let mut problems = Vec::new();
    for profile in &layout.profiles {
        let mut tools: BTreeSet<ToolName> = layout.installed.iter().cloned().collect();
        tools.extend(home.pinned_tools(profile)?);
        tools.extend(home.data_tools(profile)?);
        for tool in tools {
            if let Err(refusal) = home.check_socket(profile, &tool) {
                problems.push((Grade::Fail, refusal));
            }
        }
    }
    Ok(problems)
}

fn temps(home: &ForgeHome, _layout: &Layout) -> io::Result<Vec<(Grade, String)>> {
    Ok(home
        .stale_temps()?
        .into_iter()
        .map(|path| {
            (
                Grade::Warn,
                format!(
                    "{} was left by a crashed run; the next mutating forgeup run removes it",
                    path.display()
                ),
            )
        })
        .collect())
}

fn shims(home: &ForgeHome, layout: &Layout) -> io::Result<Vec<(Grade, String)>> {
    let mut problems = Vec::new();
    for tool in &layout.installed {
        let shim = home.shim(tool);
        if fs::symlink_metadata(&shim).is_err() {
            problems.push((
                Grade::Fail,
                format!(
                    "{tool} is installed but its shim {} is missing; installing a new build of {tool} writes it again",
                    shim.display()
                ),
            ));
        }
    }
    for tool in home.shim_tools()? {
        if !layout.installed.contains(&tool) {
            problems.push((
                Grade::Fail,
                format!(
                    "{} is left for {tool}, which has nothing installed",
                    home.shim(&tool).display()
                ),
            ));
        }
    }
    Ok(problems)
}

/// The service templates: each installed Tool has this Forge Home's, and none is left for a
/// Tool with nothing installed. Another Forge Home's template for a Tool not installed here
/// is that home's business.
fn units(context: &Context<'_>, home: &ForgeHome, layout: &Layout, report: &mut Report) {
    let ok = "every installed Tool has its template, and no other is left";
    let templates = match context.service.templates(home) {
        Ok(templates) => templates,
        Err(error) => {
            report.check(
                "units",
                vec![(
                    Grade::Fail,
                    format!("could not list the service templates ({error})"),
                )],
                ok,
            );
            return;
        }
    };
    let mut problems = Vec::new();
    for tool in &layout.installed {
        let found = templates.iter().find(|template| &template.tool == tool);
        let problem = match found.map(|template| (&template.owner, template.path.display())) {
            Some((TemplateOwner::ThisHome, _)) => continue,
            None => format!(
                "{tool} is installed but its template {}@.service is missing; installing a new build of {tool} writes it again",
                tool.program_name()
            ),
            Some((TemplateOwner::OtherHome(other), path)) => format!(
                "{path} belongs to Forge Home {}, so {tool} can't run as a service from this one",
                other.display()
            ),
            Some((TemplateOwner::Foreign, path)) => {
                format!("{path} was not written by forgeup, so {tool} can't run as a service")
            }
        };
        problems.push((Grade::Fail, problem));
    }
    for template in &templates {
        if template.owner == TemplateOwner::ThisHome && !layout.installed.contains(&template.tool) {
            problems.push((
                Grade::Fail,
                format!(
                    "{} is left for {}, which has nothing installed",
                    template.path.display(),
                    template.tool
                ),
            ));
        }
    }
    report.check("units", problems, ok);
}
