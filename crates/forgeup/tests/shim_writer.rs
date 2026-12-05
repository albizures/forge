//! The shared shim writer puts a valid `sh` script in place. Its behaviour is tested in `shim.rs`.
use forge_tool_contract::ToolName;
use forgeup::{ForgeHome, SHIM_MARKER, write_shim};
use std::{fs, os::unix::fs::PermissionsExt, process::Command};

#[test]
fn the_shim_is_an_executable_sh_script_with_its_forge_home_written_in() {
    let dir = tempfile::tempdir().unwrap();
    let home = ForgeHome::at(dir.path().join("forge"));
    let tool = ToolName::new("fixture").unwrap();

    write_shim(&home, &tool).unwrap();
    write_shim(&home, &tool).unwrap();

    let shim = dir.path().join("forge/bin/forge-fixture");
    let text = fs::read_to_string(&shim).unwrap();
    assert_eq!(text.lines().nth(1), Some(SHIM_MARKER));
    assert!(
        text.contains(&format!("home='{}'\n", home.root().display())),
        "{text}"
    );
    assert_eq!(
        fs::metadata(&shim).unwrap().permissions().mode() & 0o777,
        0o755
    );
    assert_eq!(
        fs::read_dir(dir.path().join("forge/bin")).unwrap().count(),
        1
    );
    let syntax = Command::new("sh").arg("-n").arg(&shim).output().unwrap();
    assert!(syntax.status.success(), "{syntax:?}");
}
