//! Root Links on this machine's filesystem: reading a Source Repository's Root Link List, telling
//! what is at each Root Link's path, and making the missing ones. Nothing here replaces or removes
//! anything.
use crate::{
    failure::{Failure, Word},
    paths::printable,
};
use std::{
    io::{self, ErrorKind},
    path::{Component, Path, PathBuf},
};

/// The Root Link List's name at the top of its Source Repository.
pub(crate) const LIST: &str = "root-links.json";

/// One entry of the Root Link List, with both paths made plain: relative, and of normal names only.
#[derive(Clone, Debug)]
pub(crate) struct Entry {
    /// Relative to the Workspace Root.
    pub(crate) path: PathBuf,
    /// Relative to the Source Repository.
    pub(crate) target: PathBuf,
}

/// What is at a Root Link's path now.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum State {
    /// A symbolic link that names the listed target: the Root Link itself.
    Correct,
    /// Nothing, or a parent folder that is missing.
    Missing,
    /// Anything else, left as it is.
    Other,
}

/// Whether a Repository's top level holds a Root Link List: anything by that name, so that one
/// that can't be read is refused as such rather than taken for none.
pub(crate) fn holds_list(repository: &Path) -> bool {
    match repository.join(LIST).symlink_metadata() {
        Ok(_) => true,
        Err(error) => !matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory),
    }
}

/// Reads the Source Repository's Root Link List, refusing one that isn't a JSON object.
pub(crate) fn read(source: &Path) -> Result<Vec<Entry>, Failure> {
    let file = source.join(LIST);
    let shown = printable(&file.to_string_lossy());
    let invalid = |why: String| Failure::new(Word::InvalidRootLinkList, format!("{shown} {why}."));
    let text = std::fs::read_to_string(&file)
        .map_err(|error| invalid(format!("can't be read ({error})")))?;
    let value: serde_json::Value = serde_json::from_str(&text)
        .map_err(|error| invalid(format!("is not valid JSON ({error})")))?;
    let serde_json::Value::Object(entries) = value else {
        return Err(invalid("is not a JSON object".to_owned()));
    };
    Ok(entries
        .iter()
        .filter_map(|(path, target)| {
            // An entry that can't be used is never made.
            Some(Entry {
                path: normalised(path)?,
                target: normalised(target.as_str()?)?,
            })
        })
        .collect())
}

/// A path written in the list, if it is relative, names something, and never leads up.
fn normalised(written: &str) -> Option<PathBuf> {
    let mut path = PathBuf::new();
    for component in Path::new(written).components() {
        match component {
            Component::Normal(name) => path.push(name),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    (!path.as_os_str().is_empty()).then_some(path)
}

/// What is at an entry's path in the Workspace Root, which is canonical.
pub(crate) fn inspect(root: &Path, source: &Path, entry: &Entry) -> State {
    for parent in parents(&entry.path) {
        match root.join(parent).symlink_metadata() {
            Err(error) if error.kind() == ErrorKind::NotFound => return State::Missing,
            Ok(metadata) if metadata.is_dir() => {}
            _ => return State::Other,
        }
    }
    let at = root.join(&entry.path);
    match at.symlink_metadata() {
        Err(error) if error.kind() == ErrorKind::NotFound => State::Missing,
        Ok(metadata) if metadata.is_symlink() => {
            let names_target = std::fs::read_link(&at).is_ok_and(|destination| {
                let leads_to =
                    with_real_parent(&root.join(parent_of(&entry.path)).join(destination));
                leads_to.is_some() && leads_to == with_real_parent(&source.join(&entry.target))
            });
            if names_target {
                State::Correct
            } else {
                State::Other
            }
        }
        _ => State::Other,
    }
}

/// Makes a missing Root Link, with its missing parent folders as real folders. Written relative
/// to the folder it is in. `source` is relative to the Workspace Root.
pub(crate) fn make(root: &Path, source: &Path, entry: &Entry) -> io::Result<()> {
    for parent in parents(&entry.path) {
        let folder = root.join(parent);
        if !folder.is_dir() {
            std::fs::create_dir(&folder)?;
        }
    }
    let destination = relative(parent_of(&entry.path), &source.join(&entry.target));
    std::os::unix::fs::symlink(destination, root.join(&entry.path))
}

/// The folders above a plain relative path, highest first, without the root itself.
fn parents(path: &Path) -> Vec<&Path> {
    let mut parents: Vec<&Path> = path
        .ancestors()
        .skip(1)
        .filter(|parent| !parent.as_os_str().is_empty())
        .collect();
    parents.reverse();
    parents
}

fn parent_of(path: &Path) -> &Path {
    path.parent().unwrap_or(Path::new(""))
}

/// The path with the links in its parents followed, but not a link at its own end; none if its
/// parent can't be resolved.
fn with_real_parent(path: &Path) -> Option<PathBuf> {
    match (path.parent(), path.file_name()) {
        (Some(parent), Some(name)) => Some(std::fs::canonicalize(parent).ok()?.join(name)),
        _ => std::fs::canonicalize(path).ok(),
    }
}

/// The path from one plain relative folder to a plain relative path, both under the same root.
fn relative(from: &Path, to: &Path) -> PathBuf {
    let (from, to): (Vec<_>, Vec<_>) = (from.components().collect(), to.components().collect());
    let shared = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
    let mut path = PathBuf::new();
    for _ in shared..from.len() {
        path.push("..");
    }
    for component in &to[shared..] {
        path.push(component);
    }
    path
}
