//! A schema 20 store upgrades to schema 21 through the real Forgeup plan, prepare and
//! activate commands, run by the real `forgeup` and `forge-server` binaries.
//! Only the *source* Revision is a stub: its executables are never run, they only identify it.
use forge_app::RecordRepository;
use forge_store::SqliteProjectRepository;
use rusqlite::Connection;
use std::{
    path::{Path, PathBuf},
    process::{Command, Output},
};

const OLD_COMMIT: &str = "0123456789012345678901234567890123456789";

/// The current `forge-server` built next to `forgeup`. A test run only builds this package's
/// binaries, so always ask Cargo (a no-op when fresh) rather than trust a stale sibling.
fn forge_server() -> PathBuf {
    let forgeup = PathBuf::from(env!("CARGO_BIN_EXE_forgeup"));
    let sibling = forgeup.with_file_name("forge-server");
    {
        let status = Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()))
            .args(["build", "-q", "-p", "forge-server"])
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .status()
            .unwrap();
        assert!(
            status.success() && sibling.exists(),
            "cannot build forge-server"
        );
    }
    sibling
}

fn forgeup(home: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_forgeup"))
        .args(args)
        .env("FORGEUP_HOME", home)
        .output()
        .unwrap()
}

fn ok(output: &Output) -> String {
    assert!(
        output.status.success(),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout.clone()).unwrap()
}

/// A schema 20 store built from the frozen contract and the store crate's synthetic rows.
fn schema_twenty_store(path: &Path) {
    let c = Connection::open(path).unwrap();
    c.execute_batch(include_str!("../../store/src/upgrade/schema20.sql"))
        .unwrap();
    c.execute_batch(include_str!(
        "../../store/tests/fixtures/schema20_synthetic.sql"
    ))
    .unwrap();
}

#[test]
#[allow(clippy::too_many_lines)] // One Forgeup lifecycle, asserted end to end.
fn a_schema_twenty_store_upgrades_through_plan_prepare_and_activate() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path().canonicalize().unwrap();
    let old = home.join("old-revision.sh");
    std::fs::write(
        &old,
        format!("#!/bin/sh\nif [ \"$1\" = \"--build-info\" ]; then echo '{{\"commit\":\"{OLD_COMMIT}\",\"dirty\":false,\"management_protocol_revision\":1,\"version\":\"old\"}}'; exit 0; fi\nexit 1\n"),
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&old, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let server = forge_server();
    let (old_exe, server_exe) = (old.to_str().unwrap(), server.to_str().unwrap());
    let old_selector = ok(&forgeup(
        &home,
        &[
            "register",
            "--source-label",
            "old",
            "--cli",
            old_exe,
            "--daemon",
            old_exe,
            "--local-build-alias",
            "old",
        ],
    ))
    .trim()
    .to_owned();
    ok(&forgeup(
        &home,
        &[
            "register",
            "--source-label",
            "new",
            "--cli",
            server_exe,
            "--daemon",
            server_exe,
            "--local-build-alias",
            "new",
        ],
    ));

    let database = home.join("data/state").join(&old_selector).join("forge.db");
    std::fs::remove_file(&database).unwrap();
    schema_twenty_store(&database);
    let source_bytes = std::fs::read(&database).unwrap();
    assert!(
        SqliteProjectRepository::open(&database).is_err(),
        "ordinary opening rejects schema 20"
    );

    let plan = ok(&forgeup(
        &home,
        &["upgrade", "plan", "--from", "old", "--to", "new"],
    ));
    let plan: serde_json::Value = serde_json::from_str(&plan).unwrap();
    assert_eq!(plan["migrations"], serde_json::json!([[20, 21]]), "{plan}");
    assert!(plan["blockers"].as_array().unwrap().is_empty(), "{plan}");

    ok(&forgeup(
        &home,
        &[
            "upgrade",
            "prepare",
            "--from",
            "old",
            "--to",
            "new",
            "--confirm-agents-stopped",
        ],
    ));
    ok(&forgeup(
        &home,
        &[
            "upgrade",
            "activate",
            "--to",
            "new",
            "--confirm-agents-stopped",
        ],
    ));
    assert_eq!(
        std::fs::read(&database).unwrap(),
        source_bytes,
        "the source store is preserved"
    );

    let target = std::fs::read_dir(home.join("data/state"))
        .unwrap()
        .map(|entry| entry.unwrap().path().join("forge.db"))
        .find(|path| path != &database)
        .unwrap();
    let repo = SqliteProjectRepository::open(&target).expect("the upgraded store opens normally");
    let repo = repo.in_record_workspace("main").unwrap();
    assert_eq!(repo.show_record(2).unwrap().body, "Task with work");
    let c = Connection::open(&target).unwrap();
    assert_eq!(
        c.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .unwrap(),
        21
    );
    let dropped: i64 = c
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE name IN ('assignment_nudges', 'agent_dispatch_configuration')",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(dropped, 0);
}
