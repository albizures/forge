use std::process::Command;

#[test]
fn a_command_with_no_endpoint_names_the_flag_and_the_variable() {
    let directory = tempfile::tempdir().unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_forge"))
        .args(["status"])
        .current_dir(directory.path())
        .env("HOME", directory.path())
        .env("XDG_DATA_HOME", directory.path().join("data"))
        .env_remove("FORGE_SERVER_URL")
        .env_remove("FORGE_WORKSPACE")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert_eq!(
        String::from_utf8(output.stderr).unwrap(),
        "forge: no Forge daemon endpoint: pass --server-url or set FORGE_SERVER_URL\n"
    );
}
