use super::{
    Systemd, SystemdPaths,
    runner::{CommandOutput, CommandRunner},
    unit,
};
use crate::{
    home::ForgeHome,
    profile::ProfileName,
    service::{
        Checks, Instance, InstanceState, LeftAlone, LogSelection, ServiceError, ServiceManager,
        Template, TemplateOwner, UnitState,
    },
    shim::{self, SHIM_MARKER},
};
use forge_tool_contract::ToolName;
use std::{
    cell::RefCell,
    fs,
    io::Write,
    path::{Path, PathBuf},
    rc::Rc,
};
use tempfile::TempDir;

fn tool(name: &str) -> ToolName {
    ToolName::new(name).unwrap()
}

fn profile(name: &str) -> ProfileName {
    ProfileName::new(name).unwrap()
}

/// Stands in for `systemctl`, `journalctl` and `loginctl`: records each command line and answers
/// with what the test set for it (success with no output otherwise).
#[derive(Clone, Default)]
struct FakeRunner {
    inner: Rc<RefCell<FakeInner>>,
}

#[derive(Default)]
struct FakeInner {
    calls: Vec<String>,
    answers: Vec<(String, Result<CommandOutput, String>)>,
}

impl FakeRunner {
    fn answer(&self, line: &str, answer: Result<CommandOutput, String>) {
        self.inner
            .borrow_mut()
            .answers
            .push((line.to_owned(), answer));
    }

    fn succeed(&self, line: &str, stdout: &str) {
        self.answer(line, Ok(output(true, stdout, "")));
    }

    fn calls(&self) -> Vec<String> {
        self.inner.borrow().calls.clone()
    }

    fn reply(&self, program: &str, args: &[String]) -> Result<CommandOutput, String> {
        let line = std::iter::once(program.to_owned())
            .chain(args.iter().cloned())
            .collect::<Vec<_>>()
            .join(" ");
        let mut inner = self.inner.borrow_mut();
        inner.calls.push(line.clone());
        inner
            .answers
            .iter()
            .find(|(wanted, _)| *wanted == line)
            .map_or_else(|| Ok(output(true, "", "")), |(_, answer)| answer.clone())
    }
}

fn output(success: bool, stdout: &str, stderr: &str) -> CommandOutput {
    CommandOutput {
        success,
        status: if success {
            "exit status: 0"
        } else {
            "exit status: 1"
        }
        .to_owned(),
        stdout: stdout.to_owned(),
        stderr: stderr.to_owned(),
    }
}

impl CommandRunner for FakeRunner {
    fn output(&self, program: &str, args: &[String]) -> Result<CommandOutput, String> {
        self.reply(program, args)
    }

    fn stream(&self, program: &str, args: &[String], out: &mut dyn Write) -> Result<(), String> {
        let answer = self.reply(program, args)?;
        out.write_all(answer.stdout.as_bytes())
            .map_err(|error| error.to_string())?;
        if answer.success {
            Ok(())
        } else {
            Err(answer.stderr)
        }
    }
}

/// A temp directory with a Forge Home, a user unit directory, and a systemd that is init.
struct Rig {
    _dir: TempDir,
    home: ForgeHome,
    units: PathBuf,
    init: PathBuf,
    journal: PathBuf,
    runner: FakeRunner,
}

impl Rig {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let home = ForgeHome::at(dir.path().join("home"));
        let units = dir.path().join("user/.local/share/systemd/user");
        let init = dir.path().join("run/systemd/system");
        fs::create_dir_all(&init).unwrap();
        let journal = dir.path().join("var/log/journal");
        Self {
            home,
            units,
            init,
            journal,
            runner: FakeRunner::default(),
            _dir: dir,
        }
    }

    fn not_init(self) -> Self {
        fs::remove_dir(&self.init).unwrap();
        self
    }

    fn systemd(&self) -> Systemd {
        Systemd::with(
            SystemdPaths {
                units: Some(self.units.clone()),
                init_marker: self.init.clone(),
                journal: self.journal.clone(),
            },
            Some("u".into()),
            Box::new(self.runner.clone()),
        )
    }

    fn template(&self, tool: &str) -> PathBuf {
        self.units.join(format!("forge-{tool}@.service"))
    }

    /// A template another Forge Home wrote.
    fn other_homes_template(&self, tool: &str) -> PathBuf {
        let other = ForgeHome::at(PathBuf::from("/elsewhere/forge"));
        let path = self.template(tool);
        put(&path, &unit::text(&other, &self::tool(tool)));
        path
    }
}

/// Writes a file, making its directory.
fn put(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

const RELOAD: &str = "systemctl --user daemon-reload";

#[test]
fn the_template_holds_exactly_what_the_spec_lists() {
    let home = ForgeHome::at(PathBuf::from("/home/u/.local/share/forge"));
    assert_eq!(
        unit::text(&home, &tool("records")),
        "# Written by forgeup for Forge Home /home/u/.local/share/forge, which replaces this file.
[Service]
Type=exec
ExecStart=\"/home/u/.local/share/forge/profiles/%i/forge-records\" daemon run --dir \"/home/u/.local/share/forge/profiles/%i/records\"
Environment=FORGE_HOME=/home/u/.local/share/forge FORGE_PROFILE=%i
Restart=on-failure
RestartSec=5
RestartPreventExitStatus=8
TimeoutStopSec=35

[Install]
WantedBy=default.target
"
    );
}

#[test]
fn install_writes_the_shim_and_template_and_reloads_once() {
    let rig = Rig::new();
    let systemd = rig.systemd();
    let installed = systemd.install_tool(&rig.home, &tool("records")).unwrap();
    assert!(installed.left_alone.is_empty());
    assert_eq!(
        fs::read_to_string(rig.template("records")).unwrap(),
        unit::text(&rig.home, &tool("records"))
    );
    let shim = fs::read_to_string(rig.home.shim(&tool("records"))).unwrap();
    assert!(shim.contains(SHIM_MARKER));
    assert_eq!(rig.runner.calls(), [RELOAD]);

    systemd.install_tool(&rig.home, &tool("records")).unwrap();
    assert_eq!(
        rig.runner.calls(),
        [RELOAD],
        "an unchanged template is not reloaded"
    );
    assert_eq!(
        fs::read_dir(&rig.units).unwrap().count(),
        1,
        "no temp file is left"
    );
}

#[test]
fn install_replaces_a_stale_template_of_its_own_and_reloads() {
    let rig = Rig::new();
    put(
        &rig.template("records"),
        &unit::text(&rig.home, &tool("records")).replace("RestartSec=5", "RestartSec=1"),
    );
    rig.systemd()
        .install_tool(&rig.home, &tool("records"))
        .unwrap();
    assert_eq!(
        fs::read_to_string(rig.template("records")).unwrap(),
        unit::text(&rig.home, &tool("records"))
    );
    assert_eq!(rig.runner.calls(), [RELOAD]);
}

#[test]
fn install_leaves_another_homes_template_alone_and_reports_it() {
    let rig = Rig::new();
    let path = rig.other_homes_template("records");
    let before = fs::read_to_string(&path).unwrap();
    let installed = rig
        .systemd()
        .install_tool(&rig.home, &tool("records"))
        .unwrap();
    assert_eq!(
        installed.left_alone,
        [LeftAlone::OtherHome {
            path: path.clone(),
            home: PathBuf::from("/elsewhere/forge"),
        }]
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), before);
    assert!(rig.runner.calls().is_empty());
    assert!(
        rig.home.shim(&tool("records")).is_file(),
        "the shim is ours"
    );
}

#[test]
fn install_leaves_a_foreign_file_alone_and_reports_it() {
    let rig = Rig::new();
    let path = rig.template("records");
    put(&path, "[Service]\nExecStart=/bin/true\n");
    let installed = rig
        .systemd()
        .install_tool(&rig.home, &tool("records"))
        .unwrap();
    assert_eq!(
        installed.left_alone,
        [LeftAlone::Foreign { path: path.clone() }]
    );
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "[Service]\nExecStart=/bin/true\n"
    );
    assert!(rig.runner.calls().is_empty());
}

#[test]
fn install_leaves_a_foreign_shim_alone_and_reports_it_but_still_writes_the_template() {
    let rig = Rig::new();
    let shim = rig.home.shim(&tool("records"));
    put(&shim, "#!/bin/sh\necho theirs\n");
    let installed = rig
        .systemd()
        .install_tool(&rig.home, &tool("records"))
        .unwrap();
    assert_eq!(
        installed.left_alone,
        [LeftAlone::Foreign { path: shim.clone() }]
    );
    assert_eq!(
        fs::read_to_string(&shim).unwrap(),
        "#!/bin/sh\necho theirs\n"
    );
    assert_eq!(
        fs::read_to_string(rig.template("records")).unwrap(),
        unit::text(&rig.home, &tool("records"))
    );
}

#[test]
fn install_replaces_a_shim_of_its_own() {
    let rig = Rig::new();
    let shim = rig.home.shim(&tool("records"));
    put(&shim, &format!("#!/bin/sh\n{SHIM_MARKER}\nold\n"));
    let installed = rig
        .systemd()
        .install_tool(&rig.home, &tool("records"))
        .unwrap();
    assert!(installed.left_alone.is_empty());
    assert_eq!(
        fs::read_to_string(&shim).unwrap(),
        shim::shim_text(&rig.home, &tool("records"))
    );
}

#[test]
fn a_link_in_the_templates_place_is_foreign() {
    let rig = Rig::new();
    let path = rig.template("records");
    let real = rig.units.join("real");
    put(&real, &unit::text(&rig.home, &tool("records")));
    std::os::unix::fs::symlink(&real, &path).unwrap();
    let installed = rig
        .systemd()
        .install_tool(&rig.home, &tool("records"))
        .unwrap();
    assert_eq!(installed.left_alone, [LeftAlone::Foreign { path }]);
}

#[test]
fn a_template_that_appears_meanwhile_is_not_replaced_by_a_new_one() {
    let rig = Rig::new();
    let path = rig.template("records");
    put(&path, "theirs");
    unit::write(&path, "ours", true).unwrap_err();
    assert_eq!(fs::read_to_string(&path).unwrap(), "theirs");
    assert_eq!(fs::read_dir(&rig.units).unwrap().count(), 1);
}

#[test]
fn install_refuses_a_forge_home_a_unit_cannot_hold() {
    let rig = Rig::new();
    let home = ForgeHome::at(rig.home.root().join("100%"));
    rig.systemd()
        .install_tool(&home, &tool("records"))
        .unwrap_err();
    assert!(!rig.template("records").exists());
}

#[test]
fn remove_takes_away_its_own_template_and_shim_and_reloads_once() {
    let rig = Rig::new();
    let systemd = rig.systemd();
    systemd.install_tool(&rig.home, &tool("records")).unwrap();
    let removed = systemd.remove_tool(&rig.home, &tool("records")).unwrap();
    assert!(removed.left_alone.is_empty());
    assert!(!rig.template("records").exists());
    assert!(!rig.home.shim(&tool("records")).exists());
    assert_eq!(rig.runner.calls(), [RELOAD, RELOAD]);

    systemd.remove_tool(&rig.home, &tool("records")).unwrap();
    assert_eq!(
        rig.runner.calls(),
        [RELOAD, RELOAD],
        "nothing left to reload"
    );
}

#[test]
fn remove_refuses_another_homes_template_and_names_that_home() {
    let rig = Rig::new();
    let path = rig.other_homes_template("records");
    let refused = rig
        .systemd()
        .remove_tool(&rig.home, &tool("records"))
        .unwrap_err();
    assert_eq!(
        refused.to_string(),
        "forge-records@.service belongs to Forge Home /elsewhere/forge; leaving it alone"
    );
    assert!(path.exists());
    assert!(rig.runner.calls().is_empty());
}

#[test]
fn remove_leaves_a_foreign_template_and_shim_alone_and_reports_them() {
    let rig = Rig::new();
    let path = rig.template("records");
    put(&path, "theirs");
    let shim = rig.home.shim(&tool("records"));
    put(&shim, "#!/bin/sh\necho theirs\n");
    let removed = rig
        .systemd()
        .remove_tool(&rig.home, &tool("records"))
        .unwrap();
    assert_eq!(
        removed.left_alone,
        [
            LeftAlone::Foreign { path: path.clone() },
            LeftAlone::Foreign { path: shim.clone() }
        ]
    );
    assert!(path.exists() && shim.exists());
    assert!(rig.runner.calls().is_empty());
}

#[test]
fn start_stop_and_restart_drive_the_instance() {
    let rig = Rig::new();
    let systemd = rig.systemd();
    systemd.install_tool(&rig.home, &tool("records")).unwrap();
    let work = profile("work");
    systemd.start(&rig.home, &tool("records"), &work).unwrap();
    systemd.stop(&rig.home, &tool("records"), &work).unwrap();
    systemd.restart(&rig.home, &tool("records"), &work).unwrap();
    assert_eq!(
        rig.runner.calls(),
        [
            RELOAD,
            "systemctl --user enable --now forge-records@work.service",
            "systemctl --user disable --now forge-records@work.service",
            "systemctl --user reset-failed forge-records@work.service",
            "systemctl --user restart forge-records@work.service",
        ]
    );
}

#[test]
fn stop_clears_a_failed_instance_and_tolerates_one_that_is_not_loaded() {
    let rig = Rig::new();
    rig.runner.answer(
        "systemctl --user reset-failed forge-records@work.service",
        Ok(output(
            false,
            "",
            "Failed to reset failed state of unit forge-records@work.service: \
             Unit forge-records@work.service not loaded.\n",
        )),
    );
    rig.systemd()
        .stop(&rig.home, &tool("records"), &profile("work"))
        .unwrap();
    assert_eq!(
        rig.runner.calls(),
        [
            "systemctl --user disable --now forge-records@work.service",
            "systemctl --user reset-failed forge-records@work.service",
        ]
    );
}

#[test]
fn stop_passes_on_any_other_reset_failed_refusal() {
    let rig = Rig::new();
    rig.runner.answer(
        "systemctl --user reset-failed forge-records@work.service",
        Ok(output(false, "", "Access denied.\n")),
    );
    let failed = rig
        .systemd()
        .stop(&rig.home, &tool("records"), &profile("work"))
        .unwrap_err();
    assert_eq!(
        failed.to_string(),
        "systemctl --user reset-failed forge-records@work.service failed (exit status: 1: Access denied.)"
    );
}

#[test]
fn a_refusal_from_systemctl_is_passed_on_with_what_it_said() {
    let rig = Rig::new();
    rig.runner.answer(
        "systemctl --user restart forge-records@default.service",
        Ok(output(false, "", "Job failed.\nSee the log.\n")),
    );
    let failed = rig
        .systemd()
        .restart(&rig.home, &tool("records"), &profile("default"))
        .unwrap_err();
    assert_eq!(
        failed.to_string(),
        "systemctl --user restart forge-records@default.service failed (exit status: 1: Job failed. See the log.)"
    );
}

#[test]
fn lifecycle_requests_on_another_homes_unit_are_refused_and_name_it() {
    let rig = Rig::new();
    rig.other_homes_template("records");
    let systemd = rig.systemd();
    let (records, default) = (tool("records"), profile("default"));
    for refused in [
        systemd.start(&rig.home, &records, &default),
        systemd.stop(&rig.home, &records, &default),
        systemd.restart(&rig.home, &records, &default),
    ] {
        assert_eq!(
            refused.unwrap_err().to_string(),
            "forge-records@.service belongs to Forge Home /elsewhere/forge; leaving it alone"
        );
    }
    assert!(rig.runner.calls().is_empty());
}

#[test]
fn lifecycle_requests_on_a_foreign_unit_are_refused() {
    let rig = Rig::new();
    let path = rig.template("records");
    put(&path, "theirs");
    let refused = rig
        .systemd()
        .start(&rig.home, &tool("records"), &profile("default"))
        .unwrap_err();
    assert_eq!(
        refused.to_string(),
        format!(
            "{} was not written by forgeup; left it alone",
            path.display()
        )
    );
    assert!(rig.runner.calls().is_empty());
}

const SHOW: &str = "systemctl --user show --property=ActiveState,SubState,ExecMainStatus,NRestarts,UnitFileState forge-records@default.service";

fn state_from(shown: &str) -> Result<InstanceState, ServiceError> {
    let rig = Rig::new();
    rig.runner.succeed(SHOW, shown);
    rig.systemd()
        .state(&rig.home, &tool("records"), &profile("default"))
}

#[test]
fn state_maps_show_properties() {
    let cases = [
        (
            "ActiveState=inactive\nSubState=dead\nExecMainStatus=0\nNRestarts=0\nUnitFileState=disabled\n",
            UnitState::Stopped,
            false,
        ),
        (
            "ActiveState=active\nSubState=running\nExecMainStatus=0\nNRestarts=0\nUnitFileState=enabled\n",
            UnitState::Running,
            true,
        ),
        (
            "ActiveState=activating\nSubState=start\nExecMainStatus=0\nNRestarts=0\nUnitFileState=enabled\n",
            UnitState::Running,
            true,
        ),
        (
            "ActiveState=activating\nSubState=auto-restart\nExecMainStatus=1\nNRestarts=3\nUnitFileState=enabled\n",
            UnitState::Restarting { count: 3 },
            true,
        ),
        (
            "ActiveState=failed\nSubState=failed\nExecMainStatus=8\nNRestarts=0\nUnitFileState=enabled\n",
            UnitState::Failed { exit: 8 },
            true,
        ),
        (
            "ActiveState=failed\nSubState=failed\nExecMainStatus=1\nNRestarts=5\nUnitFileState=disabled\n",
            UnitState::Failed { exit: 1 },
            false,
        ),
    ];
    for (shown, state, enabled) in cases {
        assert_eq!(
            state_from(shown).unwrap(),
            InstanceState { state, enabled },
            "{shown}"
        );
    }
}

#[test]
fn state_refuses_a_state_it_does_not_know() {
    let failed =
        state_from("ActiveState=maintenance\nSubState=x\nUnitFileState=enabled\n").unwrap_err();
    assert_eq!(
        failed.to_string(),
        "systemd reported ActiveState=\"maintenance\", which forgeup doesn't know"
    );
}

#[test]
fn instances_lists_this_homes_tools_in_its_profiles() {
    let rig = Rig::new();
    let systemd = rig.systemd();
    systemd.install_tool(&rig.home, &tool("records")).unwrap();
    rig.other_homes_template("mail");
    for (name, link) in [("default", true), ("work", false), ("idle", false)] {
        fs::create_dir_all(rig.home.profile_dir(&profile(name))).unwrap();
        if link {
            std::os::unix::fs::symlink(
                "../../tools/records/k/forge-records",
                rig.home.pin_link(&profile(name), &tool("records")),
            )
            .unwrap();
        }
    }
    let show = |profile: &str| {
        format!(
            "systemctl --user show --property=ActiveState,SubState,ExecMainStatus,NRestarts,UnitFileState forge-records@{profile}.service"
        )
    };
    rig.runner.succeed(
        &show("default"),
        "ActiveState=inactive\nSubState=dead\nUnitFileState=disabled\n",
    );
    rig.runner.succeed(
        &show("work"),
        "ActiveState=active\nSubState=running\nUnitFileState=enabled\n",
    );
    rig.runner.succeed(
        &show("idle"),
        "ActiveState=inactive\nSubState=dead\nUnitFileState=disabled\n",
    );
    let instances = systemd.instances(&rig.home, None).unwrap();
    assert_eq!(
        instances,
        [
            Instance {
                tool: tool("records"),
                profile: profile("default"),
                state: InstanceState::STOPPED,
            },
            Instance {
                tool: tool("records"),
                profile: profile("work"),
                state: InstanceState {
                    state: UnitState::Running,
                    enabled: true,
                },
            },
        ],
        "a pinned Tool or a unit systemd still runs; never another home's"
    );
    let one = systemd
        .instances(&rig.home, Some(&profile("work")))
        .unwrap();
    assert_eq!(one.len(), 1);
    assert_eq!(one[0].profile, profile("work"));
}

fn logs_line(selection: &LogSelection, follow: bool, lines: Option<usize>) -> (String, String) {
    let rig = Rig::new();
    let mut out = Vec::new();
    let line = format!(
        "journalctl --user --no-pager -u {}",
        match selection {
            LogSelection::Instance { .. } => "forge-records@work.service",
            LogSelection::Tool(_) => "forge-records@*.service",
            LogSelection::Profile(_) => "forge-*@work.service",
            LogSelection::All => "forge-*@*.service",
        }
    );
    rig.runner.succeed(&line, "a line\n");
    rig.systemd()
        .logs(&rig.home, selection, follow, lines, &mut out)
        .unwrap();
    (
        rig.runner.calls().join("\n"),
        String::from_utf8(out).unwrap(),
    )
}

#[test]
fn logs_read_the_user_journal_for_the_selection() {
    let instance = LogSelection::Instance {
        tool: tool("records"),
        profile: profile("work"),
    };
    assert_eq!(
        logs_line(&instance, false, None),
        (
            "journalctl --user --no-pager -u forge-records@work.service".to_owned(),
            "a line\n".to_owned()
        )
    );
    assert_eq!(
        logs_line(&LogSelection::Tool(tool("records")), false, None).0,
        "journalctl --user --no-pager -u forge-records@*.service"
    );
    assert_eq!(
        logs_line(&LogSelection::Profile(profile("work")), true, Some(20)).0,
        "journalctl --user --no-pager -u forge-*@work.service -n 20 -f"
    );
    assert_eq!(
        logs_line(&LogSelection::All, false, Some(5)).0,
        "journalctl --user --no-pager -u forge-*@*.service -n 5"
    );
}

#[test]
fn checks_ask_the_platform() {
    let rig = Rig::new();
    fs::create_dir_all(&rig.journal).unwrap();
    rig.runner
        .succeed("loginctl show-user u --property=Linger --value", "no\n");
    rig.runner.succeed(
        "systemctl --user show-environment",
        "HOME=/home/u\nPATH=/usr/bin:/bin\n",
    );
    let checks = rig.systemd().checks(&rig.home);
    assert_eq!(
        checks,
        Checks {
            systemd_is_init: true,
            linger: Some(false),
            journal_persistent: Some(true),
            manager_path: Some("/usr/bin:/bin".into()),
        }
    );
    let mut calls = rig.runner.calls();
    calls.sort();
    assert_eq!(
        calls,
        [
            "journalctl --user --quiet --lines=0",
            "loginctl show-user u --property=Linger --value",
            "systemctl --user show-environment",
        ]
    );
}

#[test]
fn checks_report_a_volatile_or_unreadable_journal() {
    let rig = Rig::new();
    assert_eq!(
        rig.systemd().checks(&rig.home).journal_persistent,
        Some(false),
        "no /var/log/journal"
    );
    fs::create_dir_all(&rig.journal).unwrap();
    rig.runner.answer(
        "journalctl --user --quiet --lines=0",
        Ok(output(false, "", "No journal files were opened")),
    );
    assert_eq!(
        rig.systemd().checks(&rig.home).journal_persistent,
        Some(false)
    );
}

#[test]
fn without_systemd_as_init_service_requests_say_to_run_the_daemon() {
    let rig = Rig::new().not_init();
    let systemd = rig.systemd();
    let (records, default) = (tool("records"), profile("default"));
    let expected = "systemd is not running here; run `forge-records daemon run` yourself";
    for refused in [
        systemd.check_init(&records),
        systemd.start(&rig.home, &records, &default),
        systemd.stop(&rig.home, &records, &default),
        systemd.restart(&rig.home, &records, &default),
    ] {
        assert_eq!(refused.unwrap_err().to_string(), expected);
    }
    let instance = LogSelection::Instance {
        tool: records.clone(),
        profile: default.clone(),
    };
    let logs = |selection| {
        systemd
            .logs(&rig.home, selection, false, None, &mut Vec::new())
            .unwrap_err()
            .to_string()
    };
    assert_eq!(logs(&instance), expected);
    let one_tool = LogSelection::Tool(records.clone());
    assert_eq!(logs(&one_tool), expected);
    assert_eq!(
        logs(&LogSelection::All),
        "systemd is not running here; run `forge-<tool> daemon run` yourself"
    );
    assert_eq!(
        systemd.state(&rig.home, &records, &default).unwrap(),
        InstanceState::STOPPED
    );
    assert_eq!(
        systemd.checks(&rig.home),
        Checks {
            systemd_is_init: false,
            linger: None,
            journal_persistent: None,
            manager_path: None,
        }
    );
    assert!(rig.runner.calls().is_empty());
}

#[test]
fn without_systemd_as_init_install_still_writes_the_shim_and_template() {
    let rig = Rig::new().not_init();
    rig.systemd()
        .install_tool(&rig.home, &tool("records"))
        .unwrap();
    assert!(rig.home.shim(&tool("records")).is_file());
    assert!(rig.template("records").is_file());
    assert!(rig.runner.calls().is_empty(), "no daemon-reload");
}

#[test]
fn templates_lists_every_forge_template_with_its_owner_without_systemd_or_a_command() {
    let rig = Rig::new().not_init();
    let ours = rig.template("alpha");
    put(&ours, &unit::text(&rig.home, &tool("alpha")));
    let theirs = rig.other_homes_template("beta");
    let foreign = rig.template("gamma");
    put(&foreign, "[Service]\nExecStart=/bin/true\n");
    put(&rig.units.join("other.service"), "[Service]\n");
    put(&rig.units.join("forge-Bad@.service"), "[Service]\n");

    let templates = rig.systemd().templates(&rig.home).unwrap();

    assert_eq!(
        templates,
        [
            Template {
                tool: tool("alpha"),
                path: ours,
                owner: TemplateOwner::ThisHome,
            },
            Template {
                tool: tool("beta"),
                path: theirs,
                owner: TemplateOwner::OtherHome(PathBuf::from("/elsewhere/forge")),
            },
            Template {
                tool: tool("gamma"),
                path: foreign,
                owner: TemplateOwner::Foreign,
            },
        ]
    );
    assert!(rig.runner.calls().is_empty());
}

#[test]
fn templates_of_a_missing_unit_directory_are_none() {
    let rig = Rig::new();
    assert_eq!(rig.systemd().templates(&rig.home).unwrap(), []);
}
