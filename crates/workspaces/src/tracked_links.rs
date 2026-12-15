//! The links git tracks in a Source Repository, and whether each would work in another clone of
//! it: one that is broken, leads outside the Repository, or is absolute only works, if at all, on
//! this machine.
use crate::git::{Git, Outcome};
use std::{
    collections::VecDeque,
    ffi::OsString,
    io::ErrorKind,
    path::{Component, Path, PathBuf},
};

/// How many links one path may go through before it is taken for a loop, as Linux counts them.
const MOST_LINKS: usize = 40;

/// The paths, relative to the Repository, of the links git tracks in it; git's error if it can't
/// list them.
pub(crate) fn tracked(git: &Git, repository: &Path) -> Result<Vec<PathBuf>, String> {
    // Only the Repository itself is looked in, never one above it.
    let ceiling = repository.parent();
    let listed = git
        .run(repository, ceiling, &["ls-files", "--stage", "-z"])
        .map_err(|failure| failure.message)?;
    let listed = match listed {
        Outcome::Succeeded(listed) => listed,
        Outcome::Failed(error) => return Err(error),
    };
    // Each entry is `<mode> <object> <stage>\t<path>`; a link's mode is 120000.
    Ok(listed
        .split('\0')
        .filter_map(|entry| entry.strip_prefix("120000 "))
        .filter_map(|entry| entry.split_once('\t'))
        .map(|(_, path)| PathBuf::from(path))
        .collect())
}

/// What is wrong with a tracked link.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Fault {
    /// It, or a link it goes through, leads outside the Repository at some step, even if it comes
    /// back. Said before anything else, since it is wrong wherever it leads.
    Outside,
    /// It, or a link it goes through, leads to nothing, or round in a loop.
    Broken,
    /// It, or a link it goes through, is absolute, though it stays inside the Repository: it works
    /// only where the Repository is at this path.
    Absolute,
    /// It couldn't be followed, for this reason.
    CannotFollow(String),
}

/// What is wrong with the link at this path, relative to the Repository, which is canonical, if
/// anything. A path that is no longer a link in the working tree is left alone.
pub(crate) fn follow(repository: &Path, link: &Path) -> Option<Fault> {
    match repository.join(link).symlink_metadata() {
        Ok(metadata) if metadata.is_symlink() => {}
        _ => return None,
    }
    let mut walk = Walk {
        repository,
        at: repository.to_owned(),
        outside: false,
        absolute: false,
        descending: false,
    };
    let ended = walk.through(link);
    // Still on its way down, it ended at a folder above the Repository.
    if ended.is_ok() && walk.descending {
        walk.outside = true;
    }
    if walk.outside {
        return Some(Fault::Outside);
    }
    ended.err().or(walk.absolute.then_some(Fault::Absolute))
}

/// A link followed one name at a time, from a real folder, noting each step outside.
struct Walk<'a> {
    repository: &'a Path,
    /// Where it has got to, with every link on the way followed.
    at: PathBuf,
    outside: bool,
    /// Whether it went through an absolute link.
    absolute: bool,
    /// Whether it is on its way down from `/` along an absolute link, where the folders above the
    /// Repository are no step outside it.
    descending: bool,
}

impl Walk<'_> {
    /// Follows the link, ending at what it leads to, or at what is wrong with it.
    fn through(&mut self, link: &Path) -> Result<(), Fault> {
        let mut ahead: VecDeque<OsString> = names(link);
        let mut links = 0;
        while let Some(name) = ahead.pop_front() {
            if name == ".." {
                self.at.pop();
                self.step(&self.at.clone());
                continue;
            }
            let next = self.at.join(&name);
            match next.symlink_metadata() {
                Err(error)
                    if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) =>
                {
                    return Err(Fault::Broken);
                }
                Err(error) => return Err(Fault::CannotFollow(error.to_string())),
                Ok(metadata) if metadata.is_symlink() => {
                    // A link is a step too, where it is, such as a Root Link at the Workspace Root.
                    self.step(&next);
                    links += 1;
                    if links > MOST_LINKS {
                        return Err(Fault::Broken);
                    }
                    let destination = std::fs::read_link(&next)
                        .map_err(|error| Fault::CannotFollow(error.to_string()))?;
                    if destination.is_absolute() {
                        self.at = PathBuf::from("/");
                        self.absolute = true;
                        self.descending = true;
                    }
                    for name in names(&destination).into_iter().rev() {
                        ahead.push_front(name);
                    }
                }
                Ok(metadata) => {
                    // A name after one that isn't a folder leads to nothing.
                    if !metadata.is_dir() && !ahead.is_empty() {
                        return Err(Fault::Broken);
                    }
                    self.step(&next);
                    self.at = next;
                }
            }
        }
        Ok(())
    }

    /// Notes a step to this path, with no link in its parents.
    fn step(&mut self, to: &Path) {
        if self.descending && self.repository.starts_with(to) && to != self.repository {
            return;
        }
        self.descending = false;
        if !to.starts_with(self.repository) {
            self.outside = true;
        }
    }
}

/// A path's names, with `..` kept and `.` and the root left out.
fn names(path: &Path) -> VecDeque<OsString> {
    path.components()
        .filter_map(|component| match component {
            Component::Normal(name) => Some(name.to_owned()),
            Component::ParentDir => Some(OsString::from("..")),
            Component::CurDir | Component::RootDir | Component::Prefix(_) => None,
        })
        .collect()
}
