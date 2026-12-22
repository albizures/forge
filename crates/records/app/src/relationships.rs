//! How a link is judged when it is related or unrelated after opening: by the deciding Scheme
//! Version's Kind, its pairs, and the fixed rules of the Kind's Behaviour. The rules that need
//! other links (cycles, one parent, one group) are the store's, which can see them.
use crate::{
    ProjectId, Record, RecordRelationship, RecordRelationshipKind, RecordStatus, RegistrationError,
    scheme::{AllowedKind, Behaviour, PairScope, SchemeVersion, SchemeVersionId},
};

/// Whether a link is being added or removed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LinkChange {
    Relate,
    Unrelate,
}

/// The Scheme Version that decides a link between `from` and `to`: the one they share, or the
/// later of the two.
#[must_use]
pub fn deciding_version<'a>(from: &'a Record, to: &'a Record) -> &'a SchemeVersionId {
    if to.scheme.version > from.scheme.version {
        &to.scheme
    } else {
        &from.scheme
    }
}

/// Judges relating or unrelating `from` to `to` through `kind`, by `version`, the deciding
/// version. Returns the Kind's Behaviour.
///
/// # Errors
///
/// `unknown-kind` (listing the version's Kinds), `pair-not-allowed`, `link-at-open-only`,
/// `relationship-cycle` for a link to itself, `parent-done`, `scope-mismatch`,
/// `blocked-record-not-open` or `generated-record-not-open`.
pub fn judge(
    version: &SchemeVersion,
    kind: &RecordRelationshipKind,
    from: &Record,
    to: &Record,
    change: LinkChange,
) -> Result<Behaviour, RegistrationError> {
    version.kind(kind)?;
    let (from_type, to_type) = (&from.record_type, &to.record_type);
    let Some(allowed) = allowed_kind(version, kind, from, to) else {
        return Err(RegistrationError::new(
            "pair-not-allowed",
            format!("{} does not allow {from_type} {kind} {to_type}", version.id),
        ));
    };
    if from.id == to.id {
        return Err(RegistrationError::new(
            "relationship-cycle",
            format!("Record {} cannot be {kind} itself", from.id),
        ));
    }
    let relating = change == LinkChange::Relate;
    match allowed.behaviour {
        Behaviour::Tree => {
            if !allowed.relink {
                return Err(RegistrationError::new(
                    "link-at-open-only",
                    format!(
                        "{} links {from_type} {kind} {to_type} only at open",
                        version.id
                    ),
                ));
            }
            if relating {
                refuse_done_parent(to)?;
            }
        }
        Behaviour::Prerequisite => {
            if from.status != RecordStatus::Open {
                return Err(RegistrationError::new(
                    "blocked-record-not-open",
                    "a prerequisite link may change only while its waiting Record is Open",
                ));
            }
        }
        Behaviour::Group => {}
        Behaviour::Origin => {
            if from.status != RecordStatus::Open {
                return Err(RegistrationError::new(
                    "generated-record-not-open",
                    "provenance may change only while its generated Record is Open",
                ));
            }
        }
    }
    if relating
        && ties_scopes(allowed.behaviour, allowed.scope)
        && !is_within(&from.project_scope, &to.project_scope)
    {
        let message = if allowed.behaviour == Behaviour::Tree {
            format!(
                "Record {}'s Project Scope must be a subset of its parent {}'s, and not empty when the parent's is not",
                from.id, to.id
            )
        } else {
            format!(
                "{} links {from_type} {kind} {to_type} only within its Projects: Record {}'s Project Scope must be a subset of Record {}'s, and not empty when that is not",
                version.id, from.id, to.id
            )
        };
        return Err(RegistrationError::new("scope-mismatch", message));
    }
    Ok(allowed.behaviour)
}

/// Which links keep the Project Scope of their dependent side within the other side's: every
/// `tree` link, and a `prerequisite` link whose pair is `within`.
fn ties_scopes(behaviour: Behaviour, scope: PairScope) -> bool {
    match behaviour {
        Behaviour::Tree => true,
        Behaviour::Prerequisite => scope == PairScope::Within,
        Behaviour::Group | Behaviour::Origin => false,
    }
}

/// Refuses a child for a Done `parent`, whether it opens under the parent or is related to it.
///
/// # Errors
///
/// `parent-done`.
pub(crate) fn refuse_done_parent(parent: &Record) -> Result<(), RegistrationError> {
    if parent.status == RecordStatus::Done {
        return Err(RegistrationError::new(
            "parent-done",
            format!(
                "Record {} is Done; a Done Record never gains a child",
                parent.id
            ),
        ));
    }
    Ok(())
}

/// `kind` with the settings `version` gives it from `from` to `to`, if it allows the pair.
fn allowed_kind<'a>(
    version: &'a SchemeVersion,
    kind: &RecordRelationshipKind,
    from: &Record,
    to: &Record,
) -> Option<AllowedKind<'a>> {
    version
        .definition
        .kinds_allowing(&from.record_type, &to.record_type)
        .into_iter()
        .find(|allowed| allowed.name == kind.as_str())
}

/// Whether an existing `link` keeps the Project Scope of `from` within that of `to`, by `version`,
/// the deciding version. That version may no longer allow the pair of an older link.
#[must_use]
pub fn keeps_within(
    version: &SchemeVersion,
    link: &RecordRelationship,
    from: &Record,
    to: &Record,
) -> bool {
    let scope =
        allowed_kind(version, &link.kind, from, to).map_or(PairScope::Any, |allowed| allowed.scope);
    ties_scopes(link.behaviour, scope)
}

/// The subset rule: `inner` is a subset of `outer`, and empty only if `outer` is.
#[must_use]
pub fn is_within(inner: &[ProjectId], outer: &[ProjectId]) -> bool {
    inner.iter().all(|project| outer.contains(project)) && (outer.is_empty() || !inner.is_empty())
}
