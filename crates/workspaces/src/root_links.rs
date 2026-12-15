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
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum State {
    /// A symbolic link that names the listed target: the Root Link itself.
    Correct,
    /// Nothing, or a parent folder that is missing.
    Missing,
    /// Something else at the path itself, left as it is.
    InTheWay(InTheWay),
    /// A parent, relative to the root, that is no real folder.
    ParentNotFolder { parent: PathBuf, is: NotFolder },
    /// A path, relative to the root, that couldn't be looked at: a parent folder that can't be
    /// entered, so nothing below it can be told missing, or the Root Link's path itself.
    CannotInspect { path: PathBuf, error: String },
}

impl State {
    /// Whether it stops `create` making any Root Link.
    pub(crate) fn blocks(&self) -> bool {
        !matches!(self, Self::Correct | Self::Missing)
    }
}

/// What is at a Root Link's path in its place.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum InTheWay {
    File,
    Folder,
    /// A link, with the destination it names.
    Link(PathBuf),
}

/// What a parent that is no real folder is.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum NotFolder {
    Link,
    File,
}

/// Whether a Repository's top level holds a Root Link List: anything by that name, so that one
/// that can't be read is refused as such rather than taken for none.
pub(crate) fn holds_list(repository: &Path) -> bool {
    match repository.join(LIST).symlink_metadata() {
        Ok(_) => true,
        Err(error) => !is_absent(&error),
    }
}

/// Whether an error says that nothing is there, rather than that it couldn't be looked at.
pub(crate) fn is_absent(error: &io::Error) -> bool {
    matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory)
}

/// Whether an error says that a path goes round a loop of links, so that it leads nowhere.
pub(crate) fn is_loop(error: &io::Error) -> bool {
    rustix::io::Errno::from_io_error(error) == Some(rustix::io::Errno::LOOP)
}

/// A Root Link List as read.
#[derive(Clone, Debug)]
pub(crate) struct List {
    /// The entries that can be made.
    pub(crate) entries: Vec<Entry>,
    /// Every root path the list names that can be used as one, made plain, whether or not its
    /// entry can be made: none of them is a Leftover.
    pub(crate) root_paths: Vec<PathBuf>,
    /// The entries that can't be made, in the list's order.
    pub(crate) unusable: Vec<Unusable>,
}

/// An entry of the Root Link List that can't be made: one that never can, and why, or one whose
/// target couldn't be followed, so that it is unknown whether it can.
#[derive(Clone, Debug)]
pub(crate) struct Unusable {
    /// The root path as written.
    pub(crate) written_path: String,
    /// The target as written: its JSON text when it isn't a string.
    pub(crate) written_target: String,
    /// The root path made plain, when it can be used as one.
    pub(crate) path: Option<PathBuf>,
    /// Each thing wrong with it, such as `its target doesn't exist`; none when all that stops it
    /// is a target that couldn't be followed.
    pub(crate) reasons: Vec<String>,
    /// Its target, when it couldn't be followed.
    pub(crate) unfollowed: Option<Unfollowed>,
}

/// A target that couldn't be followed, so that whether it can be linked to is unknown.
#[derive(Clone, Debug)]
pub(crate) struct Unfollowed {
    /// Relative to the Source Repository.
    pub(crate) target: PathBuf,
    pub(crate) error: String,
}

/// A place in the Workspace Root where no Root Link may be made, at it or inside it.
#[derive(Clone, Debug)]
pub(crate) struct Fenced {
    /// Relative to the Workspace Root; empty for the root itself.
    path: PathBuf,
    /// What it is, such as `the Worktree Root`.
    what: String,
}

impl Fenced {
    /// A place by its plain path relative to the root, as Repositories are stored: `.` for the
    /// root itself.
    pub(crate) fn new(relative: &str, what: String) -> Self {
        Self {
            path: Path::new(relative)
                .components()
                .filter(|component| !matches!(component, Component::CurDir))
                .collect(),
            what,
        }
    }
}

/// Reads the Source Repository's Root Link List, refusing one that isn't a JSON object, and tells
/// the entries that can be made from those that can't. No root path may lie in a fenced place.
/// `real_source` is the Source Repository's real path, or why it couldn't be found.
pub(crate) fn read(
    source: &Path,
    real_source: &Result<PathBuf, String>,
    fenced: &[Fenced],
) -> Result<List, Failure> {
    let file = source.join(LIST);
    let shown = printable(&file.to_string_lossy());
    let refused = |why: String| Failure::new(Word::InvalidRootLinkList, format!("{shown} {why}."));
    let not_json = |error: serde_json::Error| refused(format!("is not valid JSON ({error})"));
    let text = std::fs::read_to_string(&file)
        .map_err(|error| refused(format!("can't be read ({error})")))?;
    let value: serde_json::Value = serde_json::from_str(&text).map_err(not_json)?;
    if !value.is_object() {
        return Err(refused("is not a JSON object".to_owned()));
    }
    // Read again in order and with every repeated key, which a JSON object as parsed would drop.
    let Pairs(pairs) = serde_json::from_str(&text).map_err(not_json)?;
    Ok(tell_apart(source, real_source, fenced, pairs))
}

/// The list's entries, as written, told apart into those that can be made and those that can't.
fn tell_apart(
    source: &Path,
    real_source: &Result<PathBuf, String>,
    fenced: &[Fenced],
    pairs: Vec<(String, serde_json::Value)>,
) -> List {
    let root_paths: Vec<PathBuf> = pairs
        .iter()
        .filter_map(|(path, _)| plain(path).ok())
        .collect();
    let mut list = List {
        entries: Vec::new(),
        root_paths: root_paths.clone(),
        unusable: Vec::new(),
    };
    let mut earlier: Vec<PathBuf> = Vec::new();
    for (written_path, written_target) in pairs {
        let mut reasons = Vec::new();
        let path = match plain(&written_path) {
            Ok(path) => {
                if let Some(fault) = root_path_fault(&path, &earlier, &root_paths, fenced) {
                    reasons.push(format!("its root path {fault}"));
                }
                earlier.push(path.clone());
                Some(path)
            }
            Err(fault) => {
                reasons.push(format!("its root path {fault}"));
                None
            }
        };
        let mut unfollowed = None;
        let target = match written_target.as_str() {
            None => {
                reasons.push("its target is not a string".to_owned());
                None
            }
            Some(target) => match plain(target) {
                Err(fault) => {
                    reasons.push(format!("its target {fault}"));
                    None
                }
                Ok(target) => match target_fault(real_source, source, &target) {
                    Ok(Some(fault)) => {
                        reasons.push(format!("its target {fault}"));
                        None
                    }
                    Ok(None) => Some(target),
                    Err(error) => {
                        unfollowed = Some(Unfollowed { target, error });
                        None
                    }
                },
            },
        };
        match (path, target) {
            (Some(path), Some(target)) if reasons.is_empty() => {
                list.entries.push(Entry { path, target });
            }
            (path, _) => list.unusable.push(Unusable {
                written_path,
                written_target: match written_target {
                    serde_json::Value::String(target) => target,
                    other => other.to_string(),
                },
                path,
                reasons,
                unfollowed,
            }),
        }
    }
    list
}

/// A path written in the list, made plain, with `..` taken as written, or why it can't be used
/// as one inside its folder.
fn plain(written: &str) -> Result<PathBuf, &'static str> {
    if written.contains('\0') {
        return Err("is not usable as a path");
    }
    let mut path = PathBuf::new();
    for component in Path::new(written).components() {
        match component {
            Component::Normal(name) => path.push(name),
            Component::CurDir => {}
            Component::ParentDir => {
                if !path.pop() {
                    return Err("leads outside its folder");
                }
            }
            Component::RootDir | Component::Prefix(_) => return Err("is absolute"),
        }
    }
    if path.as_os_str().is_empty() {
        Err("is empty")
    } else {
        Ok(path)
    }
}

/// Why a plain root path can't be used beside the list's other ones, or none. Case is ignored, as
/// macOS disks do, so that a list is valid on every machine or on none.
fn root_path_fault(
    path: &Path,
    earlier: &[PathBuf],
    every: &[PathBuf],
    fenced: &[Fenced],
) -> Option<String> {
    let path = folded_path(path);
    for place in fenced {
        if path.starts_with(folded_path(&place.path)) {
            return Some(format!("lies inside {}", place.what));
        }
    }
    if earlier.iter().any(|other| folded_path(other) == path) {
        return Some("repeats another entry's".to_owned());
    }
    every
        .iter()
        .find(|other| {
            let other = folded_path(other);
            path != other && path.starts_with(&other)
        })
        .map(|other| {
            format!(
                "lies inside {}, another entry's",
                printable(&other.to_string_lossy())
            )
        })
}

/// Why a plain target can't be linked to, or none; an error when it couldn't be followed, so that
/// whether it can is unknown.
fn target_fault(
    real_source: &Result<PathBuf, String>,
    source: &Path,
    target: &Path,
) -> Result<Option<String>, String> {
    let real_source = real_source.as_ref().map_err(Clone::clone)?;
    let real = resolved(&source.join(target)).map_err(|error| error.to_string())?;
    if !real.starts_with(real_source) {
        return Ok(Some("leads outside the Source Repository".to_owned()));
    }
    match real.try_exists() {
        Ok(true) => Ok(None),
        Ok(false) => Ok(Some("doesn't exist".to_owned())),
        Err(error) => Err(error.to_string()),
    }
}

/// A JSON object's members in order, keeping repeated keys.
struct Pairs(Vec<(String, serde_json::Value)>);

impl<'de> serde::Deserialize<'de> for Pairs {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Members;
        impl<'de> serde::de::Visitor<'de> for Members {
            type Value = Pairs;
            fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
                formatter.write_str("a JSON object")
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<Pairs, A::Error> {
                let mut pairs = Vec::new();
                while let Some(pair) = map.next_entry()? {
                    pairs.push(pair);
                }
                Ok(Pairs(pairs))
            }
        }
        deserializer.deserialize_map(Members)
    }
}

/// What is at an entry's path in the Workspace Root, which is canonical.
pub(crate) fn inspect(root: &Path, source: &Path, entry: &Entry) -> State {
    let mut above = Path::new("");
    for parent in parents(&entry.path) {
        match root.join(parent).symlink_metadata() {
            Err(error) if error.kind() == ErrorKind::NotFound => return State::Missing,
            Err(error) => return cannot_inspect(above, &error),
            Ok(metadata) if metadata.is_symlink() || !metadata.is_dir() => {
                let is = if metadata.is_symlink() {
                    NotFolder::Link
                } else {
                    NotFolder::File
                };
                return State::ParentNotFolder {
                    parent: parent.to_owned(),
                    is,
                };
            }
            Ok(_) => {}
        }
        // Nothing in a folder that can't be entered can be seen, so it would all look missing.
        if let Err(error) = root.join(parent).join(".").metadata() {
            return cannot_inspect(parent, &error);
        }
        above = parent;
    }
    let at = root.join(&entry.path);
    match at.symlink_metadata() {
        Err(error) if error.kind() == ErrorKind::NotFound => State::Missing,
        Err(error) => cannot_inspect(&entry.path, &error),
        Ok(metadata) if metadata.is_symlink() => match std::fs::read_link(&at) {
            Err(error) => cannot_inspect(&entry.path, &error),
            Ok(destination) => {
                // A link whose destination or target can't be resolved can't be told correct or
                // not, so it is said to be unknown rather than in the way.
                let leads_to = match with_real_parent(&root.join(above).join(&destination)) {
                    Ok(leads_to) => leads_to,
                    Err(error) => return cannot_inspect(&entry.path, &error),
                };
                let listed = match with_real_parent(&source.join(&entry.target)) {
                    Ok(listed) => listed,
                    Err(error) => return cannot_inspect(&entry.path, &error),
                };
                if leads_to.is_some() && leads_to == listed {
                    State::Correct
                } else {
                    State::InTheWay(InTheWay::Link(destination))
                }
            }
        },
        Ok(metadata) if metadata.is_dir() => State::InTheWay(InTheWay::Folder),
        Ok(_) => State::InTheWay(InTheWay::File),
    }
}

fn cannot_inspect(path: &Path, error: &io::Error) -> State {
    State::CannotInspect {
        path: path.to_owned(),
        error: error.to_string(),
    }
}

/// Makes a missing Root Link, with its missing parent folders as real folders, adding each folder
/// it makes, relative to the root, to `folders_made`. Written relative to the folder it is in.
/// `source` is relative to the Workspace Root.
pub(crate) fn make(
    root: &Path,
    source: &Path,
    entry: &Entry,
    folders_made: &mut Vec<PathBuf>,
) -> io::Result<()> {
    for parent in parents(&entry.path) {
        let folder = root.join(parent);
        if !folder.is_dir() {
            std::fs::create_dir(&folder)?;
            folders_made.push(parent.to_owned());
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
/// parent leads nowhere, being absent or a loop. Any other error is returned, so that it isn't
/// read as leading nowhere.
fn with_real_parent(path: &Path) -> io::Result<Option<PathBuf>> {
    let real = match (path.parent(), path.file_name()) {
        (Some(parent), Some(name)) => std::fs::canonicalize(parent).map(|real| real.join(name)),
        _ => std::fs::canonicalize(path),
    };
    match real {
        Ok(real) => Ok(Some(real)),
        Err(error) if is_absent(&error) || is_loop(&error) => Ok(None),
        Err(error) => Err(error),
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

/// What a search for Leftovers found in one place.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Searched {
    /// A link, relative to the root, that leads into the Source Repository but isn't listed, with
    /// the destination it names.
    Leftover { path: PathBuf, destination: PathBuf },
    /// A folder, relative to the root, that couldn't be searched.
    CannotSearch { folder: PathBuf, error: String },
    /// An unlisted link, relative to the root, that couldn't be followed, so that whether it is a
    /// Leftover is unknown. The rest of its folder is still searched.
    CannotFollow { path: PathBuf, error: String },
}

/// The Leftovers in the Workspace Root, which is canonical, and in the real parent folders of the
/// list's valid entries, by path; deeper folders aren't searched. A root path the list names is
/// never a Leftover, compared ignoring case. Below a folder that can't be searched, nothing is.
/// `real_source` is the Source Repository's real path.
pub(crate) fn leftovers(root: &Path, real_source: &Path, list: &List) -> Vec<Searched> {
    let root_paths: Vec<String> = list.root_paths.iter().map(|path| folded(path)).collect();
    // Sorted, so that each folder comes after the folders above it.
    let folders: std::collections::BTreeSet<&Path> = std::iter::once(Path::new(""))
        .chain(list.entries.iter().flat_map(|entry| parents(&entry.path)))
        .collect();
    let mut found = Vec::new();
    let mut not_searched: Vec<&Path> = Vec::new();
    for folder in folders {
        if not_searched.iter().any(|above| folder.starts_with(above)) {
            continue;
        }
        match search(root, folder, real_source, &root_paths) {
            Ok(Some(mut leftovers)) => found.append(&mut leftovers),
            Ok(None) => not_searched.push(folder),
            Err(error) => {
                not_searched.push(folder);
                found.push(Searched::CannotSearch {
                    folder: folder.to_owned(),
                    error: error.to_string(),
                });
            }
        }
    }
    found.sort_by(|a, b| a.path().cmp(b.path()));
    found
}

impl Searched {
    /// The path, relative to the root, it is about.
    pub(crate) fn path(&self) -> &Path {
        match self {
            Self::Leftover { path, .. } | Self::CannotFollow { path, .. } => path,
            Self::CannotSearch { folder, .. } => folder,
        }
    }
}

/// The Leftovers in one folder, relative to the root; none if it is no real folder, so that the
/// list no longer uses it.
fn search(
    root: &Path,
    folder: &Path,
    source: &Path,
    root_paths: &[String],
) -> io::Result<Option<Vec<Searched>>> {
    let at = root.join(folder);
    match at.symlink_metadata() {
        Err(error) if is_absent(&error) => return Ok(None),
        Err(error) => return Err(error),
        Ok(metadata) if metadata.is_symlink() || !metadata.is_dir() => return Ok(None),
        Ok(_) => {}
    }
    // A folder that can be listed but not entered would show links it can't read.
    at.join(".").metadata()?;
    let mut found = Vec::new();
    for child in std::fs::read_dir(&at)? {
        let child = child?;
        if !child.file_type()?.is_symlink() {
            continue;
        }
        let path = folder.join(child.file_name());
        if root_paths.contains(&folded(&path)) {
            continue;
        }
        // One link that can't be followed says nothing of the others beside it.
        let destination = match std::fs::read_link(child.path()) {
            Ok(destination) => destination,
            Err(error) => {
                found.push(Searched::CannotFollow {
                    path,
                    error: error.to_string(),
                });
                continue;
            }
        };
        match resolved(&at.join(&destination)) {
            Ok(real) if real.starts_with(source) => {
                found.push(Searched::Leftover { path, destination });
            }
            Ok(_) => {}
            // A loop leads nowhere, so not into the Source Repository.
            Err(error) if is_loop(&error) => {}
            Err(error) => found.push(Searched::CannotFollow {
                path,
                error: error.to_string(),
            }),
        }
    }
    Ok(Some(found))
}

/// A root path as it is compared: ignoring case, as macOS disks do.
fn folded(path: &Path) -> String {
    path.to_string_lossy().to_lowercase()
}

/// A root path as it is compared, as a path, so that `a` holds `a/b` but not `ab`.
fn folded_path(path: &Path) -> PathBuf {
    PathBuf::from(folded(path))
}

/// Where a path leads, with every link followed; for a part that doesn't exist, as written. An
/// error other than that something is absent is returned, so that it isn't read as leading
/// nowhere.
fn resolved(path: &Path) -> io::Result<PathBuf> {
    match std::fs::canonicalize(path) {
        Ok(real) => return Ok(real),
        Err(error) if !is_absent(&error) => return Err(error),
        Err(_) => {}
    }
    let mut plain = PathBuf::new();
    for component in path.components() {
        match component {
            Component::ParentDir => {
                plain.pop();
            }
            Component::CurDir => {}
            other => plain.push(other),
        }
    }
    let mut missing = Vec::new();
    let mut existing = plain.as_path();
    loop {
        match std::fs::canonicalize(existing) {
            Ok(real) => {
                return Ok(missing
                    .iter()
                    .rev()
                    .fold(real, |path, name| path.join(name)));
            }
            Err(error) if !is_absent(&error) => return Err(error),
            Err(_) => {}
        }
        match (existing.parent(), existing.file_name()) {
            (Some(parent), Some(name)) => {
                missing.push(name);
                existing = parent;
            }
            _ => return Ok(plain),
        }
    }
}
