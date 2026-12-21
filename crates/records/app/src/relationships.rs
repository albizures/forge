//! How a link is judged when it is related or unrelated after opening: by the deciding Scheme
//! Version's Kind, its pairs, and the fixed rules of the Kind's Behaviour. The rules that need
//! other links (cycles, one parent, one group) are the store's, which can see them.
use crate::{
    ProjectId, Record, RecordRelationshipKind, RecordStatus, RegistrationError,
    scheme::{Behaviour, PairScope, SchemeDefinition, SchemeVersionId},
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

/// Judges relating or unrelating `from` to `to` through `kind`, by `definition`, the deciding
/// version `version`. Returns the Kind's Behaviour.
///
/// # Errors
///
/// `unknown-kind` (listing the version's Kinds), `pair-not-allowed`, `link-at-open-only`,
/// `relationship-cycle` for a link to itself, `parent-done`, `scope-mismatch`,
/// `blocked-record-not-open` or `generated-record-not-open`.
pub fn judge(
    definition: &SchemeDefinition,
    version: &SchemeVersionId,
    kind: &RecordRelationshipKind,
    from: &Record,
    to: &Record,
    change: LinkChange,
) -> Result<Behaviour, RegistrationError> {
    if definition.kind(kind.as_str()).is_none() {
        return Err(RegistrationError::new(
            "unknown-kind",
            format!(
                "{version} has no Kind {kind}; its Kinds are {}",
                definition.kind_names().collect::<Vec<_>>().join(", ")
            ),
        ));
    }
    let (from_type, to_type) = (from.record_type.as_str(), to.record_type.as_str());
    let Some(allowed) = definition
        .kinds_allowing(from_type, to_type)
        .into_iter()
        .find(|allowed| allowed.name == kind.as_str())
    else {
        return Err(RegistrationError::new(
            "pair-not-allowed",
            format!("{version} does not allow {from_type} {kind} {to_type}"),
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
                    format!("{version} links {from_type} {kind} {to_type} only at open"),
                ));
            }
            if relating && to.status == RecordStatus::Done {
                return Err(RegistrationError::new(
                    "parent-done",
                    format!(
                        "Record {} is Done; a Done Record never gains a child",
                        to.id
                    ),
                ));
            }
            if relating && !is_within(&from.project_scope, &to.project_scope) {
                return Err(RegistrationError::new(
                    "scope-mismatch",
                    format!(
                        "Record {}'s Project Scope must be a subset of its parent {}'s, and not empty when the parent's is not",
                        from.id, to.id
                    ),
                ));
            }
        }
        Behaviour::Prerequisite => {
            if from.status != RecordStatus::Open {
                return Err(RegistrationError::new(
                    "blocked-record-not-open",
                    "a prerequisite link may change only while its waiting Record is Open",
                ));
            }
            if relating
                && allowed.scope == PairScope::Within
                && !is_within(&from.project_scope, &to.project_scope)
            {
                return Err(RegistrationError::new(
                    "scope-mismatch",
                    format!(
                        "{version} links {from_type} {kind} {to_type} only within its Projects: Record {}'s Project Scope must be a subset of Record {}'s, and not empty when that is not",
                        from.id, to.id
                    ),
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
    Ok(allowed.behaviour)
}

/// The subset rule: `inner` is a subset of `outer`, and empty only if `outer` is.
#[must_use]
pub fn is_within(inner: &[ProjectId], outer: &[ProjectId]) -> bool {
    inner.iter().all(|project| outer.contains(project)) && (outer.is_empty() || !inner.is_empty())
}
