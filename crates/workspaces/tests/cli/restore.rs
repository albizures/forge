//! `forge-workspaces contract restore`, as forgeup runs it on a rollback, following the broker's
//! rules: the newest openable backup, the replaced database kept in `set-aside/`, and the lock.
use crate::support::{World, arg, short};
use forge_workspaces::{Build, Daemon, DaemonConfig};
use rusqlite::Connection;
use std::{
    collections::BTreeMap,
    fs::{self, DirBuilder, Permissions},
    os::unix::fs::{DirBuilderExt, PermissionsExt},
    path::{Path, PathBuf},
};

/// Runs `contract restore --dir <directory>`.
fn restore(world: &World, directory: &Path) -> crate::support::Ran {
    world
        .person()
        .run(&["contract", "restore", "--dir", directory.to_str().unwrap()])
}

/// Every entry under `directory`, by its path inside it, with a file's contents.
fn tree(directory: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut found = BTreeMap::new();
    let mut pending = vec![directory.to_owned()];
    while let Some(next) = pending.pop() {
        for entry in fs::read_dir(&next).unwrap() {
            let path = entry.unwrap().path();
            let inside = path.strip_prefix(directory).unwrap().to_owned();
            let kind = fs::symlink_metadata(&path).unwrap().file_type();
            if kind.is_dir() {
                pending.push(path);
                found.insert(inside, Vec::new());
            } else if kind.is_file() {
                found.insert(inside, fs::read(&path).unwrap());
            } else {
                // A socket: only that it is there.
                found.insert(inside, Vec::new());
            }
        }
    }
    found
}

#[test]
fn a_missing_directory_stays_missing() {
    let world = World::without_daemon();
    let directory = world.daemon_directory();
    assert_eq!(
        restore(&world, &directory).ok(),
        "nothing to restore: the directory does not exist.\n"
    );
    assert!(!directory.exists());
}

#[test]
fn an_empty_directory_and_a_current_database_are_left_as_they_are() {
    let world = World::without_daemon();
    let directory = world.daemon_directory();
    DirBuilder::new().mode(0o700).create(&directory).unwrap();
    assert_eq!(
        restore(&world, &directory).ok(),
        "nothing to restore: there is no database.\n"
    );
    assert!(!directory.join("workspaces.sqlite3").exists());

    Daemon::start(DaemonConfig {
        directory: directory.clone(),
        limits: short(),
        build: Build::current(),
        git: None,
    })
    .unwrap()
    .stop();
    let before = tree(&directory);
    assert_eq!(
        restore(&world, &directory).ok(),
        format!(
            "nothing to restore: workspaces.sqlite3 has schema {}, which this forge-workspaces can open.\n",
            Build::current().schema
        )
    );
    assert_eq!(tree(&directory), before);
}

/// Registers a Workspace of this id, with a new root.
fn add(world: &World, id: &str) {
    let root = world.new_root(id);
    world
        .person()
        .run(&["workspace", "add", id, arg(&root)])
        .ok();
}

/// A stopped World whose database holds Workspaces of these ids.
fn stopped_with(ids: &[&str]) -> World {
    let mut world = World::new();
    for id in ids {
        add(&world, id);
    }
    world.stop();
    world
}

fn database(directory: &Path) -> PathBuf {
    directory.join("workspaces.sqlite3")
}

/// The same database with a schema from a later forge-workspaces.
fn newer(bytes: &[u8]) -> Vec<u8> {
    let scratch = tempfile::tempdir().unwrap();
    let path = scratch.path().join("newer");
    fs::write(&path, bytes).unwrap();
    let connection = Connection::open(&path).unwrap();
    connection
        .pragma_update(None, "user_version", Build::current().schema + 1)
        .unwrap();
    connection.close().unwrap();
    fs::read(path).unwrap()
}

fn backup(directory: &Path, name: &str, bytes: &[u8]) {
    let backups = directory.join("backups");
    if !backups.exists() {
        DirBuilder::new().mode(0o700).create(&backups).unwrap();
    }
    fs::write(backups.join(name), bytes).unwrap();
}

#[test]
fn a_newer_database_is_set_aside_and_the_newest_openable_backup_put_in_its_place() {
    let mut world = stopped_with(&["planner"]);
    let directory = world.daemon_directory();
    let older = fs::read(database(&directory)).unwrap();
    world.start(short());
    add(&world, "coder");
    world.stop();
    let newest = fs::read(database(&directory)).unwrap();
    let schema = Build::current().schema;
    let later = newer(&newest);
    fs::write(database(&directory), &later).unwrap();
    fs::write(directory.join("workspaces.sqlite3-journal"), "unfinished").unwrap();
    backup(
        &directory,
        &format!("schema-{schema}-20260101T000000.000Z.sqlite3"),
        &older,
    );
    backup(
        &directory,
        &format!("schema-{schema}-20260102T000000.000Z.sqlite3"),
        &newest,
    );
    // Newer by their names, and none of them openable by this forge-workspaces.
    backup(
        &directory,
        &format!("schema-{}-20260103T000000.000Z.sqlite3", schema + 1),
        &later,
    );
    backup(
        &directory,
        &format!("schema-{schema}-20260104T000000.000Z.sqlite3"),
        b"damaged",
    );
    backup(&directory, "made-by-hand.sqlite3", &newest);
    let backups_before = tree(&directory.join("backups"));

    let said = restore(&world, &directory).ok();

    let set_aside = directory.join("set-aside");
    let aside = tree(&set_aside);
    let names: Vec<_> = aside.keys().map(|name| name.to_str().unwrap()).collect();
    let [database_aside, journal_aside] = names[..] else {
        panic!("{names:?}");
    };
    let time = database_aside
        .strip_prefix(&format!("schema-{}-", schema + 1))
        .and_then(|rest| rest.strip_suffix(".sqlite3"))
        .unwrap();
    assert_eq!(time.len(), "20260101T000000.000Z".len(), "{time}");
    assert_eq!(journal_aside, format!("{database_aside}-journal"));
    assert_eq!(aside[Path::new(database_aside)], later);
    assert_eq!(aside[Path::new(journal_aside)], b"unfinished");
    assert_eq!(
        said,
        format!(
            "restored backups/schema-{schema}-20260102T000000.000Z.sqlite3 in place of workspaces.sqlite3, which had schema {} and is now set-aside/{database_aside}.\n",
            schema + 1
        )
    );
    assert_eq!(fs::read(database(&directory)).unwrap(), newest);
    assert!(!directory.join("workspaces.sqlite3-journal").exists());
    assert!(!directory.join("workspaces.sqlite3.new").exists());
    assert_eq!(tree(&directory.join("backups")), backups_before);

    // The next daemon runs on the restored database, and leaves what was set aside alone.
    let daemon = world.daemon_process();
    let listed = world.person().run(&["workspace", "list"]).ok();
    assert!(
        listed.contains("planner") && listed.contains("coder"),
        "{listed}"
    );
    daemon.terminate().failed(0);
    assert_eq!(tree(&set_aside), aside);
    assert_eq!(
        restore(&world, &directory).ok(),
        format!(
            "nothing to restore: workspaces.sqlite3 has schema {schema}, which this forge-workspaces can open.\n"
        )
    );
    assert_eq!(tree(&set_aside), aside);
}

#[test]
fn without_an_openable_backup_nothing_changes() {
    let world = stopped_with(&["planner"]);
    let directory = world.daemon_directory();
    let schema = Build::current().schema;
    let current = fs::read(database(&directory)).unwrap();
    fs::write(database(&directory), newer(&current)).unwrap();
    let foreign = {
        let scratch = tempfile::tempdir().unwrap();
        let path = scratch.path().join("foreign");
        Connection::open(&path)
            .unwrap()
            .execute_batch(&format!(
                "PRAGMA user_version = {schema}; CREATE TABLE records (id)"
            ))
            .unwrap();
        fs::read(path).unwrap()
    };
    let cases: [(&str, &[u8]); 4] = [
        ("damaged", b"damaged"),
        ("foreign", &foreign),
        ("newer", &newer(&current)),
        ("cut short", &current[..current.len() - 4096]),
    ];
    for (case, bytes) in cases {
        backup(
            &directory,
            &format!("schema-{schema}-20260101T000000.000Z.sqlite3"),
            bytes,
        );
        let before = tree(&directory);

        let refused = restore(&world, &directory).failed(1);

        assert!(
            refused.starts_with(&format!(
                "forge-workspaces: refused: workspaces.sqlite3 has schema {}, and no backup in backups/ has schema {schema} or older and passes its checks. Nothing was changed.\n",
                schema + 1
            )),
            "{case}: {refused}"
        );
        assert_eq!(tree(&directory), before, "{case}");
    }
}

#[test]
fn a_database_that_cannot_be_told_apart_is_left_untouched() {
    let world = stopped_with(&["planner"]);
    let directory = world.daemon_directory();
    let schema = Build::current().schema;
    let current = fs::read(database(&directory)).unwrap();
    backup(
        &directory,
        &format!("schema-{schema}-20260101T000000.000Z.sqlite3"),
        &current,
    );
    let mut without_schema = current.clone();
    without_schema[60..64].copy_from_slice(&0_u32.to_be_bytes());
    for (case, bytes) in [
        ("not a database", b"mail".repeat(100)),
        ("without a schema", without_schema),
    ] {
        fs::write(database(&directory), &bytes).unwrap();
        let before = tree(&directory);

        let refused = restore(&world, &directory).failed(1);

        assert!(refused.contains("left untouched"), "{case}: {refused}");
        assert_eq!(tree(&directory), before, "{case}");
    }
}

#[test]
fn a_restore_is_refused_while_a_daemon_runs() {
    let world = stopped_with(&["planner"]);
    let directory = world.daemon_directory();
    let schema = Build::current().schema;
    let current = fs::read(database(&directory)).unwrap();
    backup(
        &directory,
        &format!("schema-{schema}-20260101T000000.000Z.sqlite3"),
        &current,
    );
    let daemon = world.daemon_process();
    let before = tree(&directory);

    assert_eq!(
        restore(&world, &directory).failed(1),
        "forge-workspaces: refused: a daemon already runs in this directory.\n"
    );

    assert_eq!(tree(&directory), before);
    daemon.terminate().failed(0);
}

#[test]
fn a_damaged_database_this_build_could_open_is_left_untouched() {
    let world = stopped_with(&["planner"]);
    let directory = world.daemon_directory();
    let mut damaged = fs::read(database(&directory)).unwrap();
    damaged[4096..4196].fill(0xff);
    fs::write(database(&directory), &damaged).unwrap();
    let before = tree(&directory);

    let refused = restore(&world, &directory).failed(1);

    assert!(
        refused.starts_with(
            "forge-workspaces: refused: workspaces.sqlite3 is damaged. It was left untouched.\n"
        ),
        "{refused}"
    );
    assert_eq!(tree(&directory), before);
}

#[test]
fn a_backup_that_cannot_be_read_stops_the_restore_rather_than_being_passed_over() {
    let world = stopped_with(&["planner"]);
    let directory = world.daemon_directory();
    let schema = Build::current().schema;
    let current = fs::read(database(&directory)).unwrap();
    fs::write(database(&directory), newer(&current)).unwrap();
    backup(
        &directory,
        &format!("schema-{schema}-20260101T000000.000Z.sqlite3"),
        &current,
    );
    let unreadable = format!("schema-{schema}-20260102T000000.000Z.sqlite3");
    backup(&directory, &unreadable, &current);
    let unreadable = directory.join("backups").join(unreadable);
    fs::set_permissions(&unreadable, Permissions::from_mode(0o000)).unwrap();
    let before = tree_without(&directory, &unreadable);

    let failed = restore(&world, &directory).failed(6);

    fs::set_permissions(&unreadable, Permissions::from_mode(0o600)).unwrap();
    assert!(
        failed
            .starts_with("forge-workspaces: storage-error: the restore could not read the backup "),
        "{failed}"
    );
    assert_eq!(tree_without(&directory, &unreadable), before);
}

/// [`tree`] without one file, which it could not read.
fn tree_without(directory: &Path, unreadable: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let permissions = fs::metadata(unreadable).unwrap().permissions();
    fs::set_permissions(unreadable, Permissions::from_mode(0o600)).unwrap();
    let found = tree(directory);
    fs::set_permissions(unreadable, permissions).unwrap();
    found
}

#[test]
fn with_json_a_restore_says_what_it_found_and_did() {
    let world = World::without_daemon();
    let directory = world.daemon_directory();
    let json = |world: &World| {
        let directory = world.daemon_directory();
        world
            .person()
            .json(&["contract", "restore", "--dir", arg(&directory)])
    };
    assert_eq!(
        json(&world),
        serde_json::json!({"restored": false, "found": "no-directory"})
    );
    DirBuilder::new().mode(0o700).create(&directory).unwrap();
    assert_eq!(
        json(&world),
        serde_json::json!({"restored": false, "found": "no-database"})
    );

    let world = stopped_with(&["planner"]);
    let directory = world.daemon_directory();
    let schema = Build::current().schema;
    assert_eq!(
        json(&world),
        serde_json::json!({"restored": false, "found": "openable", "schema": schema})
    );
    let current = fs::read(database(&directory)).unwrap();
    fs::write(database(&directory), newer(&current)).unwrap();
    let name = format!("schema-{schema}-20260101T000000.000Z.sqlite3");
    backup(&directory, &name, &current);

    let restored = json(&world);

    let set_aside = restored["set_aside"].as_str().unwrap();
    assert!(set_aside.starts_with("set-aside/schema-"), "{restored}");
    assert_eq!(
        restored,
        serde_json::json!({
            "restored": true,
            "schema": schema + 1,
            "backup": format!("backups/{name}"),
            "set_aside": set_aside,
        })
    );
    assert_eq!(fs::read(database(&directory)).unwrap(), current);
}
