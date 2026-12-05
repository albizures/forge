//! `forgeup install`: checks, keys, the verified copy, and the seam call.
mod support;

use forgeup::service::{LeftAlone, fake::Call};
use std::fs;
use support::world::{self as stand_ins, World, mode};

#[test]
fn a_clean_build_is_copied_in_under_its_key_and_never_pinned() {
    let world = World::new();
    let binary = world.tool("a", "fixture", "0.3.0", false);

    let out = world.install(&binary);

    assert_eq!(out.stdout, "installed forge-fixture 0.3.0+0123456789ab\n");
    let build = world.forge_home.join("tools/fixture/0.3.0+0123456789ab");
    let installed = build.join("forge-fixture");
    assert_eq!(fs::read(&installed).unwrap(), fs::read(&binary).unwrap());
    assert_eq!(mode(&installed), 0o555);
    let identity: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(build.join("identity.json")).unwrap()).unwrap();
    assert_eq!(identity["name"], "fixture");
    assert_eq!(identity["version"], "0.3.0");
    for dir in [&world.forge_home, &world.forge_home.join("tools"), &build] {
        assert_eq!(mode(dir), 0o700, "{}", dir.display());
    }
    assert_eq!(world.fake.calls(), [Call::InstallTool("fixture".into())]);
    assert!(!world.forge_home.join("profiles").exists());
}

#[test]
fn dirty_builds_are_keyed_by_a_hash_of_the_binary() {
    let world = World::new();
    let first = world.tool("a", "fixture", "0.3.0", true);
    let second = world.script(
        "b",
        "forge-fixture",
        &format!(
            "# another dirty build of the same commit\n{}",
            fs::read_to_string(&first)
                .unwrap()
                .trim_start_matches("#!/bin/sh\n")
        ),
    );

    let one = world.install(&first);
    let two = world.install(&second);

    // `sha256sum` of each stand-in, first 12 hex digits, computed outside forgeup.
    let expected = |path: &std::path::Path| {
        let out = std::process::Command::new("sha256sum")
            .arg(path)
            .output()
            .unwrap();
        String::from_utf8(out.stdout).unwrap()[..12].to_owned()
    };
    assert_eq!(
        one.stdout,
        format!(
            "installed forge-fixture 0.3.0+0123456789ab.dirty-{}\n",
            expected(&first)
        )
    );
    assert_eq!(
        two.stdout,
        format!(
            "installed forge-fixture 0.3.0+0123456789ab.dirty-{}\n",
            expected(&second)
        )
    );
    assert_ne!(one.stdout, two.stdout);
    assert_eq!(
        fs::read_dir(world.forge_home.join("tools/fixture"))
            .unwrap()
            .count(),
        2
    );
}

#[test]
fn an_existing_key_is_already_installed_and_nothing_changes() {
    let world = World::new();
    world.install(&world.tool("a", "fixture", "0.3.0", false));
    let installed = world
        .forge_home
        .join("tools/fixture/0.3.0+0123456789ab/forge-fixture");
    let before = fs::read(&installed).unwrap();
    // Other bytes, same clean key.
    let rebuilt = world.script(
        "b",
        "forge-fixture",
        &format!(
            "# rebuilt\nif [ \"$1 $2\" = \"contract identity\" ]; then echo '{}'; fi\n",
            stand_ins::identity("fixture", "0.3.0", false)
        ),
    );

    let out = world.install(&rebuilt);

    assert_eq!(
        out.stdout,
        "forge-fixture 0.3.0+0123456789ab is already installed\n"
    );
    assert_eq!(fs::read(&installed).unwrap(), before);
    assert_eq!(world.fake.calls(), [Call::InstallTool("fixture".into())]);
}

#[test]
fn an_identity_that_changes_after_the_copy_is_refused() {
    let world = World::new();
    let binary = world.script(
        "a",
        "forge-fixture",
        &format!(
            "case \"$0\" in */tools/*) version=0.4.0 ;; *) version=0.3.0 ;; esac\n\
             echo \"{{\\\"name\\\":\\\"fixture\\\",\\\"version\\\":\\\"$version\\\",\\\"commit\\\":\\\"{}\\\",\\\"dirty\\\":false,\\\"contract\\\":1}}\"\n",
            stand_ins::COMMIT
        ),
    );

    let out = world.forgeup(&["install", binary.to_str().unwrap()]);

    assert_eq!(out.code, 1, "{out:?}");
    assert!(
        out.stderr.contains("its copy reports another identity"),
        "{}",
        out.stderr
    );
    assert_eq!(
        fs::read_dir(world.forge_home.join("tools/fixture"))
            .unwrap()
            .count(),
        0
    );
    assert_eq!(world.fake.calls(), []);
}

#[test]
fn each_bad_binary_is_refused_with_a_clear_message() {
    let world = World::new();
    let not_executable = world.tool("plain", "fixture", "0.3.0", false);
    fs::set_permissions(
        &not_executable,
        std::os::unix::fs::PermissionsExt::from_mode(0o644),
    )
    .unwrap();
    let cases = [
        (not_executable, "it is not an executable file"),
        (
            world.stand_in("json", "forge-fixture", "{\"name\":\"fixture\""),
            "printed no valid identity",
        ),
        (
            world.script(
                "slow",
                "forge-fixture",
                "if [ \"$1\" = contract ]; then exec sleep 10; fi\n",
            ),
            "gave no answer within",
        ),
        (
            world.stand_in(
                "name",
                "forge-Fixture",
                &stand_ins::identity("Fixture", "0.3.0", false),
            ),
            "the Tool Name starts with 'F'",
        ),
        (
            world.stand_in(
                "file",
                "fixture",
                &stand_ins::identity("fixture", "0.3.0", false),
            ),
            "its identity names the Tool fixture, so its file must be named forge-fixture",
        ),
        (
            world.stand_in(
                "contract",
                "forge-fixture",
                &stand_ins::identity("fixture", "0.3.0", false)
                    .replace("\"contract\":1", "\"contract\":2"),
            ),
            "names contract 2, not 1",
        ),
    ];
    let mut world = world;
    world.timing.identity_timeout = std::time::Duration::from_millis(300);

    for (binary, reason) in cases {
        let out = world.forgeup(&["install", binary.to_str().unwrap()]);
        assert_eq!(out.code, 1, "{binary:?}: {out:?}");
        assert!(
            out.stderr
                .starts_with(&format!("forgeup: cannot install {}: ", binary.display()))
                && out.stderr.contains(reason),
            "{binary:?}: {}",
            out.stderr
        );
        assert_eq!(out.stdout, "");
    }
    assert!(!world.forge_home.join("tools").exists());
    assert_eq!(world.fake.calls(), []);
}

#[test]
fn a_socket_path_over_the_limit_is_refused_naming_it_and_its_length() {
    // `<dir>/` + 71 bytes + `/profiles/default/fixture/fixture.sock` is over 107 bytes.
    let world = World::new().with_forge_home(&"h".repeat(71));
    let binary = world.tool("a", "fixture", "0.3.0", false);
    let socket = world
        .forge_home
        .join("profiles/default/fixture/fixture.sock");
    let length = socket.as_os_str().len();
    assert!(length > 107);

    let out = world.forgeup(&["install", binary.to_str().unwrap()]);

    assert_eq!(out.code, 1, "{out:?}");
    assert!(
        out.stderr.contains(&format!(
            "the socket path {} is {length} bytes",
            socket.display()
        )),
        "{}",
        out.stderr
    );
    assert!(!world.forge_home.join("tools").exists());
}

#[test]
fn the_socket_path_is_checked_for_every_existing_profile() {
    // Pad the Forge Home so a 32-byte Profile's socket is 108 bytes and the Default's fits.
    let dir = World::new().dir().as_os_str().len();
    let world = World::new().with_forge_home(&"h".repeat(44 - dir));
    let long = "p".repeat(32);
    fs::create_dir_all(world.forge_home.join("profiles").join(&long)).unwrap();
    let long_socket = world
        .forge_home
        .join(format!("profiles/{long}/fixture/fixture.sock"));
    let default_socket = world
        .forge_home
        .join("profiles/default/fixture/fixture.sock");
    assert_eq!(long_socket.as_os_str().len(), 108);
    assert!(default_socket.as_os_str().len() <= 107);

    let out = world.forgeup(&[
        "install",
        world.tool("a", "fixture", "0.3.0", false).to_str().unwrap(),
    ]);

    assert_eq!(out.code, 1, "{out:?}");
    assert!(
        out.stderr.contains(&format!(
            "the socket path {} is 108 bytes",
            long_socket.display()
        )),
        "{}",
        out.stderr
    );
}

#[test]
fn a_template_left_alone_by_the_seam_is_a_warning_and_install_still_succeeds() {
    let world = World::new();
    world.fake.leave_alone(LeftAlone::Foreign {
        path: "/units/forge-fixture@.service".into(),
    });
    world.fake.leave_alone(LeftAlone::OtherHome {
        path: "/units/forge-fixture@.service".into(),
        home: "/other/forge".into(),
    });

    let out = world.install(&world.tool("a", "fixture", "0.3.0", false));

    assert_eq!(
        out.stderr,
        "forgeup: warning: /units/forge-fixture@.service was not written by forgeup; left it alone\n\
         forgeup: warning: /units/forge-fixture@.service belongs to Forge Home /other/forge; left it alone\n"
    );
    assert_eq!(out.stdout, "installed forge-fixture 0.3.0+0123456789ab\n");
}

#[test]
fn a_failing_seam_fails_install_but_keeps_the_verified_build() {
    let world = World::new();
    world.fake.fail_install_tool("daemon-reload failed");

    let out = world.forgeup(&[
        "install",
        world.tool("a", "fixture", "0.3.0", false).to_str().unwrap(),
    ]);

    assert_eq!(out.code, 1, "{out:?}");
    assert!(
        out.stderr
            .contains("installed forge-fixture 0.3.0+0123456789ab, but"),
        "{}",
        out.stderr
    );
    assert!(
        out.stderr.contains("daemon-reload failed"),
        "{}",
        out.stderr
    );
    assert!(
        world
            .forge_home
            .join("tools/fixture/0.3.0+0123456789ab/forge-fixture")
            .exists()
    );
}
