//! The `forgeup` binary drives the systemd implementation of the seam. A stand-in `systemctl`
//! on PATH records what it was asked, so no test reaches the real service manager.

mod support;

use std::{fs, path::Path, process::Command};
use support::fixture::{FIXTURE, install_executable};

#[test]
fn the_binary_writes_the_systemd_template_on_install() {
    let dir = tempfile::tempdir().unwrap();
    let user = dir.path().join("user");
    let forge_home = dir.path().join("home");
    let bin = dir.path().join("bin");
    fs::create_dir_all(&bin).unwrap();
    let asked = dir.path().join("asked");
    install_executable(
        format!("#!/bin/sh\necho \"$*\" >> '{}'\n", asked.display()).as_bytes(),
        &bin.join("systemctl"),
    );
    let tool = dir.path().join("build/forge-fixture");
    fs::create_dir_all(tool.parent().unwrap()).unwrap();
    install_executable(&fs::read(FIXTURE).unwrap(), &tool);

    let out = Command::new(env!("CARGO_BIN_EXE_forgeup"))
        .args(["install".as_ref(), tool.as_os_str()])
        .env_clear()
        .env("HOME", &user)
        .env("FORGE_HOME", &forge_home)
        .env("PATH", &bin)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0), "{out:?}");

    let template = user.join(".local/share/systemd/user/forge-fixture@.service");
    let text = fs::read_to_string(&template).unwrap();
    assert!(
        text.starts_with(&format!(
            "# Written by forgeup for Forge Home {}, ",
            forge_home.display()
        )),
        "{text}"
    );
    assert!(forge_home.join("bin/forge-fixture").is_file());
    let reloaded = fs::read_to_string(&asked).unwrap_or_default();
    if Path::new("/run/systemd/system").is_dir() {
        assert_eq!(reloaded, "--user daemon-reload\n");
    } else {
        assert_eq!(reloaded, "");
    }
}
