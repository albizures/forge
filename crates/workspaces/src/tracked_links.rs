//! The Tracked Links of a Source Repository, the links git tracks in it, and whether each would
//! work in another clone of it: one that is broken, leads outside the Repository, or is absolute
//! only works, if at all, on this machine.
use crate::{
    git::{Git, Outcome},
    root_links::is_absent,
};
use std::{
    collections::{BTreeSet, VecDeque},
    ffi::OsString,
    path::{Component, Path, PathBuf},
};

/// How many links one path may go through before it is taken for a loop, as Linux counts them.
const MOST_LINKS: usize = 40;

/// A Tracked Link that won't work in another clone, by its path relative to the Repository.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct FaultyLink {
    pub(crate) link: PathBuf,
    pub(crate) fault: Fault,
}

/// Why the Tracked Links weren't checked at all.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Unchecked {
    /// The Repository's real path couldn't be found, for this reason.
    Unresolved(String),
    /// git couldn't list them, and said this.
    Unlisted(String),
}

/// Every link git tracks in the Repository that won't work in another clone of it, by path.
pub(crate) fn check(git: &Git, repository: &Path) -> Result<Vec<FaultyLink>, Unchecked> {
    let real = std::fs::canonicalize(repository)
        .map_err(|error| Unchecked::Unresolved(error.to_string()))?;
    let links = tracked_paths(git, repository).map_err(Unchecked::Unlisted)?;
    Ok(links
        .into_iter()
        .filter_map(|link| {
            let fault = fault_of(&real, &link)?;
            Some(FaultyLink { link, fault })
        })
        .collect())
}

/// The paths, relative to the Repository, of the links git tracks in it, sorted; git's error if
/// it can't list them.
fn tracked_paths(git: &Git, repository: &Path) -> Result<BTreeSet<PathBuf>, String> {
    // Only the Repository itself is looked in, never one above it.
    let ceiling = repository.parent();
    let listed = git
        .run(repository, ceiling, &["ls-files", "--stage", "-z"])
        .map_err(|failure| failure.message)?;
    let listed = match listed {
        Outcome::Succeeded(listed) => listed,
        Outcome::Failed(error) => return Err(error),
    };
    // Each entry is `<mode> <object> <stage>\t<path>`; a link's mode is 120000. One in a merge
    // conflict is listed once for each side, and kept once.
    Ok(listed
        .split('\0')
        .filter_map(|entry| entry.strip_prefix("120000 "))
        .filter_map(|entry| entry.split_once('\t'))
        .map(|(_, path)| PathBuf::from(path))
        .collect())
}

/// What is wrong with a Tracked Link.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Fault {
    /// It, or a link it goes through, leads outside the Repository at some step, even if it comes
    /// back. Said before anything else, since it is wrong wherever it leads.
    Outside,
    /// It, or a link it goes through, leads to nothing, or round a loop of links.
    Broken,
    /// It, or a link it goes through, is absolute, though it stays inside the Repository: it works
    /// only where the Repository is at this path.
    Absolute,
    /// It couldn't be followed, for this reason.
    CannotFollow(String),
}

impl Fault {
    /// A link that couldn't be looked at or read, for this reason.
    fn cannot_follow(error: &std::io::Error) -> Self {
        Self::CannotFollow(error.to_string())
    }
}

/// What is wrong with the link at this path, relative to the Repository, which is canonical, if
/// anything. A path that is no longer a link in the working tree is left alone; one that can't be
/// looked at is said to be so.
fn fault_of(repository: &Path, link: &Path) -> Option<Fault> {
    match repository.join(link).symlink_metadata() {
        Ok(metadata) if metadata.is_symlink() => {}
        Ok(_) => return None,
        Err(error) if is_absent(&error) => return None,
        Err(error) => return Some(Fault::cannot_follow(&error)),
    }
    let mut walk = Walk {
        at: repository.to_owned(),
        trail: Trail {
            repository,
            outside: false,
            absolute: false,
            down_from_root: false,
        },
    };
    let followed = walk.through(link);
    walk.trail.verdict(followed)
}

/// Whether an error says that a path goes round a loop of links.
fn is_loop(error: &std::io::Error) -> bool {
    rustix::io::Errno::from_io_error(error) == Some(rustix::io::Errno::LOOP)
}

/// A link followed one name at a time, from a real folder.
struct Walk<'a> {
    /// Where it has got to, with every link on the way followed.
    at: PathBuf,
    trail: Trail<'a>,
}

/// What a walk has done so far that matters to its verdict.
struct Trail<'a> {
    repository: &'a Path,
    /// Whether any step was outside the Repository. Once outside, it stays so.
    outside: bool,
    /// Whether it went through an absolute link.
    absolute: bool,
    /// Whether it is on its way down from `/` along an absolute link, where the folders above the
    /// Repository are no step outside it. It ends at the first step that isn't one of them.
    down_from_root: bool,
}

impl Walk<'_> {
    /// Follows the link, ending at what it leads to, or at what is wrong with it.
    fn through(&mut self, link: &Path) -> Result<(), Fault> {
        let mut ahead: VecDeque<OsString> = names(link);
        let mut links = 0;
        while let Some(name) = ahead.pop_front() {
            // Left by a trailing `/`: what came before it was a folder, or it would have ended.
            if name == "." {
                continue;
            }
            if name == ".." {
                self.at.pop();
                self.trail.step(&self.at);
                continue;
            }
            let next = self.at.join(&name);
            let metadata = match next.symlink_metadata() {
                Ok(metadata) => metadata,
                Err(error) => {
                    // Where it would have gone counts, whether or not anything is there.
                    self.trail.step(&next);
                    return Err(if is_absent(&error) {
                        Fault::Broken
                    } else {
                        Fault::cannot_follow(&error)
                    });
                }
            };
            if !metadata.is_symlink() {
                // A name after one that isn't a folder leads to nothing.
                self.trail.step(&next);
                if !metadata.is_dir() && !ahead.is_empty() {
                    return Err(Fault::Broken);
                }
                self.at = next;
                continue;
            }
            if let Some(real) = self.trail.alias_above(&next)? {
                self.trail.step(&real);
                self.at = real;
                continue;
            }
            // A link is a step too, where it is, such as a Root Link at the Workspace Root.
            self.trail.step(&next);
            links += 1;
            if links > MOST_LINKS {
                return Err(Fault::Broken);
            }
            let destination =
                std::fs::read_link(&next).map_err(|error| Fault::cannot_follow(&error))?;
            if destination.is_absolute() {
                self.at = PathBuf::from("/");
                self.trail.went_absolute();
            }
            for name in names(&destination).into_iter().rev() {
                ahead.push_front(name);
            }
        }
        Ok(())
    }
}

impl Trail<'_> {
    /// Notes a step to this path, with no link in its parents.
    fn step(&mut self, to: &Path) {
        if self.down_from_root && self.is_above(to) {
            return;
        }
        self.down_from_root = false;
        if !to.starts_with(self.repository) {
            self.outside = true;
        }
    }

    /// On the way down from `/`, a link that is only another name for a folder above the
    /// Repository, such as `/home` for `/usr/home`, by that folder's real path. A link to the
    /// Repository itself is no such name: it is a way back in from outside.
    /// One whose end is missing, or that goes round a loop, is followed as any other link; one
    /// that can't be resolved can't be told either way.
    fn alias_above(&self, link: &Path) -> Result<Option<PathBuf>, Fault> {
        if !self.down_from_root {
            return Ok(None);
        }
        match std::fs::canonicalize(link) {
            Ok(real) => Ok(self.is_above(&real).then_some(real)),
            // A loop leads nowhere, so it is no other name for anything.
            Err(error) if is_absent(&error) || is_loop(&error) => Ok(None),
            Err(error) => Err(Fault::cannot_follow(&error)),
        }
    }

    /// Notes an absolute link: the walk starts again from `/`, on its way down.
    fn went_absolute(&mut self) {
        self.absolute = true;
        self.down_from_root = true;
    }

    /// Whether a path is a folder above the Repository.
    fn is_above(&self, path: &Path) -> bool {
        self.repository.starts_with(path) && path != self.repository
    }

    /// The verdict on a walk that ended so: outside before anything else, then what stopped it,
    /// then absolute.
    fn verdict(&self, followed: Result<(), Fault>) -> Option<Fault> {
        // Still on its way down from `/`, it ended at a folder above the Repository.
        let ended_above = followed.is_ok() && self.down_from_root;
        if self.outside || ended_above {
            return Some(Fault::Outside);
        }
        followed.err().or(self.absolute.then_some(Fault::Absolute))
    }
}

/// A path's names, with `..` kept and `.` and the root left out, and a `.` for a trailing `/`,
/// which only a folder may have.
fn names(path: &Path) -> VecDeque<OsString> {
    let mut names: VecDeque<OsString> = path
        .components()
        .filter_map(|component| match component {
            Component::Normal(name) => Some(name.to_owned()),
            Component::ParentDir => Some(OsString::from("..")),
            Component::CurDir | Component::RootDir | Component::Prefix(_) => None,
        })
        .collect();
    if !names.is_empty() && path.as_os_str().as_encoded_bytes().ends_with(b"/") {
        names.push_back(OsString::from("."));
    }
    names
}
