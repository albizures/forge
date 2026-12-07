//! The build identity the build script records: the commit and the dirty flag, which the
//! `FORGE_WORKSPACES_BUILD_*` variables override. A test cannot set a build script's environment,
//! so it runs the script's own rule.
#[path = "../build/identity.rs"]
mod identity;

use identity::choose;

fn git(arguments: &[&str]) -> Option<String> {
    match arguments {
        ["rev-parse", "HEAD"] => Some("a".repeat(40)),
        ["status", "--porcelain"] => Some(" M src/lib.rs".into()),
        _ => None,
    }
}

#[test]
fn git_gives_the_commit_and_the_dirty_flag() {
    assert_eq!(choose(|_| None, git), Ok(("a".repeat(40), "true".into())));
    assert_eq!(
        choose(|_| None, |_: &[&str]| None),
        Ok(("unknown".into(), "false".into()))
    );
}

#[test]
fn the_variables_override_git() {
    let variable = |name: &str| match name {
        "FORGE_WORKSPACES_BUILD_COMMIT" => Some("cccccccccccc".to_owned()),
        "FORGE_WORKSPACES_BUILD_DIRTY" => Some("false".to_owned()),
        _ => None,
    };
    assert_eq!(
        choose(variable, git),
        Ok(("cccccccccccc".into(), "false".into()))
    );
}

#[test]
fn a_dirty_flag_that_is_no_boolean_stops_the_build() {
    let variable = |name: &str| (name == "FORGE_WORKSPACES_BUILD_DIRTY").then(|| "yes".to_owned());
    assert!(choose(variable, git).is_err());
}
