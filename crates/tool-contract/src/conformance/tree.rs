//! A directory tree's file names and contents, to show what a command changed.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use super::Evidence;

/// Every entry under a directory, by its path relative to that directory.
#[derive(PartialEq, Eq)]
pub(super) struct Tree(BTreeMap<PathBuf, Node>);

/// What one entry holds. Times and permission bits are not compared.
#[derive(PartialEq, Eq)]
enum Node {
    Directory,
    File(Vec<u8>),
    Symlink(PathBuf),
    /// A socket, fifo or device, compared by its presence only.
    Special,
    /// An entry the helper could not read, with the error.
    Unreadable(String),
}

impl Tree {
    /// Reads the whole tree under `root`. A missing `root` reads as an empty tree.
    pub(super) fn read(root: &Path) -> Self {
        let mut nodes = BTreeMap::new();
        walk(root, Path::new(""), &mut nodes);
        Self(nodes)
    }

    /// The entries of `self` that `after` no longer has: removed, or renamed away.
    pub(super) fn removed(&self, after: &Self) -> Vec<PathBuf> {
        self.0
            .keys()
            .filter(|path| !after.0.contains_key(*path))
            .cloned()
            .collect()
    }

    /// What changed from `self` to `after`, or `None` if nothing did.
    pub(super) fn changes(&self, after: &Self) -> Option<Evidence> {
        let removed = self.removed(after);
        let added: Vec<_> = after
            .0
            .keys()
            .filter(|path| !self.0.contains_key(*path))
            .cloned()
            .collect();
        let modified: Vec<_> = self
            .0
            .iter()
            .filter(|(path, node)| after.0.get(*path).is_some_and(|other| other != *node))
            .map(|(path, _)| path.clone())
            .collect();
        if added.is_empty() && removed.is_empty() && modified.is_empty() {
            None
        } else {
            Some(Evidence::Changed {
                added,
                removed,
                modified,
            })
        }
    }
}

fn walk(root: &Path, relative: &Path, nodes: &mut BTreeMap<PathBuf, Node>) {
    let entries = match fs::read_dir(root.join(relative)) {
        Ok(entries) => entries,
        Err(error)
            if error.kind() == std::io::ErrorKind::NotFound && relative.as_os_str().is_empty() =>
        {
            return;
        }
        Err(error) => {
            nodes.insert(relative.to_owned(), Node::Unreadable(error.to_string()));
            return;
        }
    };
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                nodes.insert(
                    relative.join("<unreadable>"),
                    Node::Unreadable(error.to_string()),
                );
                continue;
            }
        };
        let path = relative.join(entry.file_name());
        let full = root.join(&path);
        let node = match entry.file_type() {
            Ok(kind) if kind.is_dir() => {
                // Inserted first, so an unreadable directory's error replaces it.
                nodes.insert(path.clone(), Node::Directory);
                walk(root, &path, nodes);
                continue;
            }
            Ok(kind) if kind.is_file() => {
                fs::read(&full).map_or_else(|error| Node::Unreadable(error.to_string()), Node::File)
            }
            Ok(kind) if kind.is_symlink() => fs::read_link(&full)
                .map_or_else(|error| Node::Unreadable(error.to_string()), Node::Symlink),
            Ok(_) => Node::Special,
            Err(error) => Node::Unreadable(error.to_string()),
        };
        nodes.insert(path, node);
    }
}
