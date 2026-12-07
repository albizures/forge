//! How the build script chooses the build identity. Shared with a test, which cannot set a build
//! script's environment.

/// The variables that override what Git says.
pub const COMMIT: &str = "FORGE_WORKSPACES_BUILD_COMMIT";
pub const DIRTY: &str = "FORGE_WORKSPACES_BUILD_DIRTY";

/// The commit and the dirty flag: each from its variable if that is set, else from Git. A commit
/// nothing gives is `unknown`. A dirty flag other than `true` or `false` is an error.
pub fn choose(
    variable: impl Fn(&str) -> Option<String>,
    git: impl Fn(&[&str]) -> Option<String>,
) -> Result<(String, String), String> {
    let commit = variable(COMMIT)
        .or_else(|| git(&["rev-parse", "HEAD"]))
        .filter(|commit| !commit.is_empty())
        .unwrap_or_else(|| "unknown".to_owned());
    // The same rule as Forge's own build: dirty when `git status --porcelain` lists anything.
    let dirty = variable(DIRTY).unwrap_or_else(|| {
        git(&["status", "--porcelain"])
            .is_some_and(|status| !status.is_empty())
            .to_string()
    });
    if !matches!(dirty.as_str(), "true" | "false") {
        return Err(format!("{DIRTY} must be `true` or `false`"));
    }
    Ok((commit, dirty))
}
