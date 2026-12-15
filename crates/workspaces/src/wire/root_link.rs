//! Checking and making the Root Links at a Workspace Root.
use super::{Operation, scope::Scope};
use crate::ids::Id;
use serde::{Deserialize, Serialize};

/// Compares the selected Workspace Root with its Root Link List, changing nothing.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct CheckRootLinks {
    pub(crate) scope: Scope,
}

#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct RootLinkReport {
    pub(crate) workspace: Id,
    /// By absolute path, so that those about the Source Repository and its Tracked Links sort
    /// among those about the Workspace Root.
    pub(crate) findings: Vec<Finding>,
}

impl Operation for CheckRootLinks {
    const PATH: &'static str = "/root-link/check";
    type Answer = RootLinkReport;
}

/// Makes the selected Workspace Root's missing Root Links.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct CreateRootLinks {
    pub(crate) scope: Scope,
}

#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct RootLinksCreated {
    /// The Root Links it made, by absolute path, in the order it made them.
    pub(crate) made: Vec<String>,
    /// The Leftovers it saw and kept, as `leftover` findings, and a `cannot-inspect` finding for
    /// each folder it couldn't search for them and each unlisted link it couldn't follow; by path.
    /// When the Source Repository's real path can't be found, every entry is blocked, so only a
    /// list of no entries gets here, with one `cannot-inspect` about the Source Repository.
    pub(crate) leftovers: Vec<Finding>,
}

impl Operation for CreateRootLinks {
    const PATH: &'static str = "/root-link/create";
    type Answer = RootLinksCreated;
}

/// One thing wrong with the Root Links.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct Finding {
    pub(crate) word: Found,
    /// The absolute path it is about.
    pub(crate) path: String,
    pub(crate) message: String,
}

/// The stable word of a finding.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Found {
    /// Nothing is at a Root Link's path.
    RootLinkMissing,
    /// A real file, a real folder, or a link to anything but the listed target is at a Root
    /// Link's path.
    InTheWay,
    /// A parent of a Root Link's path is a link or a file.
    ParentNotFolder,
    /// Something couldn't be looked at; the message says which and why.
    CannotInspect,
    /// An entry of the Root Link List can never be made; the message says why.
    InvalidEntry,
    /// A link the Root Link List doesn't name leads into the Source Repository.
    Leftover,
    /// A Tracked Link leads to nothing, or round a loop of links.
    TrackedLinkBroken,
    /// A Tracked Link leads outside the Source Repository at some step.
    TrackedLinkOutside,
    /// A Tracked Link is absolute, or follows an absolute link, and stays inside the Source
    /// Repository.
    TrackedLinkAbsolute,
}

impl Found {
    /// The word as it is printed.
    pub(crate) fn text(self) -> &'static str {
        match self {
            Self::RootLinkMissing => "root-link-missing",
            Self::InTheWay => "in-the-way",
            Self::ParentNotFolder => "parent-not-folder",
            Self::CannotInspect => "cannot-inspect",
            Self::InvalidEntry => "invalid-entry",
            Self::Leftover => "leftover",
            Self::TrackedLinkBroken => "tracked-link-broken",
            Self::TrackedLinkOutside => "tracked-link-outside",
            Self::TrackedLinkAbsolute => "tracked-link-absolute",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Found;

    const EVERY_WORD: [Found; 9] = [
        Found::RootLinkMissing,
        Found::InTheWay,
        Found::ParentNotFolder,
        Found::CannotInspect,
        Found::InvalidEntry,
        Found::Leftover,
        Found::TrackedLinkBroken,
        Found::TrackedLinkOutside,
        Found::TrackedLinkAbsolute,
    ];

    #[test]
    fn every_word_is_printed_as_it_is_serialised() {
        for word in EVERY_WORD {
            assert_eq!(
                serde_json::to_value(word).unwrap(),
                serde_json::Value::from(word.text())
            );
        }
    }

    /// The user guide lists every finding word.
    #[test]
    fn the_readme_lists_every_finding_word() {
        let readme = include_str!("../../README.md");
        for word in EVERY_WORD {
            let row = format!("| `{}` |", word.text());
            assert!(readme.contains(&row), "{row}");
        }
    }
}
