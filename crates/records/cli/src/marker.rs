//! The Workspace Marker: a `.forge-records` file naming the Workspace Id for the folder tree
//! beneath it. Only the CLI reads and writes markers; the daemon never sees one.
//!
//! The file is TOML with exactly one key, `workspace = "<id>"`. Unknown keys, a missing key or
//! an id breaking the id rule make it malformed.
use crate::{failure::Failure, paths::printable};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

/// The marker's file name.
pub(crate) const FILE: &str = ".forge-records";

/// A marker that was found and read.
#[derive(Clone, Debug)]
pub(crate) struct Marker {
    /// The marker file itself, in a canonical folder.
    pub(crate) path: PathBuf,
    /// The Workspace Id it names.
    pub(crate) workspace: String,
}

/// The nearest marker at or above `start`: canonicalise `start`, look in it and in each ancestor
/// up to `/`, and stop at the first marker found. A found marker that cannot be read or parsed
/// is `marker-invalid`; the walk never goes past it.
/// # Errors
/// `invalid-folder` when `start` cannot be resolved, `marker-invalid` for a broken marker.
pub(crate) fn nearest(start: &Path) -> Result<Option<Marker>, Failure> {
    let start = canonical_directory(start)?;
    for folder in start.ancestors() {
        if let Some(marker) = in_folder(folder)? {
            return Ok(Some(marker));
        }
    }
    Ok(None)
}

/// The nearest marker strictly above `folder`, a canonical folder.
/// # Errors
/// `marker-invalid` for a broken marker.
pub(crate) fn above(folder: &Path) -> Result<Option<Marker>, Failure> {
    for folder in folder.ancestors().skip(1) {
        if let Some(marker) = in_folder(folder)? {
            return Ok(Some(marker));
        }
    }
    Ok(None)
}

/// The marker in `folder` itself, if there is one. Any entry named `.forge-records` counts, so
/// that a dangling link or a folder of that name is noticed rather than walked past.
/// # Errors
/// `marker-invalid` for a broken marker.
pub(crate) fn in_folder(folder: &Path) -> Result<Option<Marker>, Failure> {
    let path = folder.join(FILE);
    match fs::symlink_metadata(&path) {
        Ok(_) => read(path).map(Some),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(invalid(&path, &error.to_string())),
    }
}

fn read(path: PathBuf) -> Result<Marker, Failure> {
    let text = fs::read_to_string(&path).map_err(|error| invalid(&path, &error.to_string()))?;
    let workspace = parse(&text).map_err(|why| invalid(&path, &why))?;
    Ok(Marker { path, workspace })
}

/// The Workspace Id in a marker's text.
fn parse(text: &str) -> Result<String, String> {
    let document = toml_edit::Document::parse(text).map_err(|error| {
        let error = error.to_string();
        error.lines().next().unwrap_or("not TOML").trim().to_owned()
    })?;
    let table = document.as_table();
    if let Some((key, _)) = table.iter().find(|(key, _)| *key != "workspace") {
        return Err(format!("unknown key `{key}`; the only key is `workspace`"));
    }
    let workspace = table
        .get("workspace")
        .ok_or("no `workspace` key")?
        .as_str()
        .ok_or("`workspace` is not a string")?;
    if forge_records_rpc::follows_the_rule(workspace) {
        Ok(workspace.to_owned())
    } else {
        Err(format!("{workspace:?} is no Workspace Id"))
    }
}

/// A marker's text: the one key.
pub(crate) fn text(workspace: &str) -> String {
    format!("workspace = \"{workspace}\"\n")
}

/// `folder`, canonical, which must be an existing directory.
/// # Errors
/// `invalid-folder` naming the folder otherwise.
pub(crate) fn canonical_directory(folder: &Path) -> Result<PathBuf, Failure> {
    let canonical = fs::canonicalize(folder).map_err(|error| {
        Failure::refused(
            "invalid-folder",
            format!(
                "{} cannot be resolved ({error}).",
                printable(&folder.to_string_lossy())
            ),
        )
    })?;
    if canonical.is_dir() {
        Ok(canonical)
    } else {
        Err(Failure::refused(
            "invalid-folder",
            format!(
                "{} is not a directory.",
                printable(&canonical.to_string_lossy())
            ),
        ))
    }
}

fn invalid(path: &Path, why: &str) -> Failure {
    Failure::refused(
        "marker-invalid",
        format!(
            "the Workspace Marker {} cannot be used: {}. It must hold exactly `workspace = \"<id>\"`.",
            printable(&path.to_string_lossy()),
            printable(why)
        ),
    )
    .hint("forge-records workspace unlink <dir>")
}

#[cfg(test)]
mod tests {
    use super::parse;

    #[test]
    fn a_marker_holds_exactly_one_workspace_key() {
        for good in [
            "workspace = \"factory\"\n",
            "# linked\nworkspace = 'factory'",
            "workspace = \"\"\"factory\"\"\"",
        ] {
            assert_eq!(parse(good).as_deref(), Ok("factory"), "{good}");
        }
        for bad in [
            "",
            "workspace = factory",
            "workspace = 1",
            "workspace = \"a/b\"",
            "workspace = \"factory\"\nother = 1",
            "[workspace]\nid = \"factory\"",
            "workspace = \"factory\"\nworkspace = \"other\"",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }
}
