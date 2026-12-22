//! Opening a Record: every rule that decides whether and how it opens. Pure: the store reads the
//! Current Scheme Version and the parent in its IMMEDIATE transaction, asks [`decide`], and writes
//! what it answers in the same transaction.
use crate::{
    NewRecord, ProjectId, Record, RecordRelationshipKind, RecordType, RegistrationError,
    project_not_found, relationships,
    scheme::{Behaviour, DeclaredType, ProjectCount, SchemeVersion, SchemeVersionId},
};

/// How a Record opens: the version it pins to, its type there, its Project Scope, and its link to
/// its parent.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Opening {
    pub version: SchemeVersionId,
    pub declared: DeclaredType,
    pub project_scope: Vec<ProjectId>,
    /// The parent and the `tree` Kind that links the new Record to it.
    pub parent: Option<(u64, RecordRelationshipKind)>,
}

/// Decides how `record` opens, given the Current Scheme Version, when it opens under a parent the
/// parent that `record.parent` names with the parent's own Scheme Version, and the first Project
/// it asks for that is not registered, if any.
///
/// Under a parent, the Current Scheme Version decides unless it lacks the child's type, the
/// parent's type or a `tree` Kind for the pair while the parent's own version has them all: then
/// the parent's version decides. The Kind is needed only when more than one `tree` Kind of the
/// deciding version allows the pair. Without a parent, the Current Scheme Version decides.
///
/// # Errors
///
/// `parent-done`, `unknown-record-type`, `unknown-kind`, `pair-not-allowed`, `ambiguous-kind`,
/// `parent-required`, `project-not-found`, `missing-project-scope`, `scope-mismatch` or
/// `project-count`, in that order.
pub fn decide(
    record: &NewRecord,
    current: &SchemeVersion,
    parent: Option<(&Record, &SchemeVersion)>,
    unregistered: Option<&ProjectId>,
) -> Result<Opening, RegistrationError> {
    let record_type = &record.record_type;
    let version = match parent {
        Some((parent, parent_version)) => {
            relationships::refuse_done_parent(parent)?;
            deciding_version(current, parent, parent_version, record_type)
        }
        None => current,
    };
    let declared = version.record_type(record_type)?.clone();
    let link = match parent {
        Some((parent, _)) => {
            let asked = record.parent.as_ref().and_then(|asked| asked.kind.as_ref());
            Some((parent, tree_kind(version, record_type, parent, asked)?))
        }
        None if declared.parent_required() => {
            return Err(RegistrationError::new(
                "parent-required",
                format!("a {record_type} on {} opens only with --under", version.id),
            ));
        }
        None => None,
    };
    if let Some(project) = unregistered {
        return Err(project_not_found(project));
    }
    let project_scope = project_scope(
        link.as_ref().map(|(parent, _)| *parent),
        record.project_scope.as_deref(),
    )?;
    check_project_count(record_type, &version.id, &declared, project_scope.len())?;
    Ok(Opening {
        version: version.id.clone(),
        declared,
        project_scope,
        parent: link.map(|(parent, kind)| (parent.id, kind)),
    })
}

/// The version that decides a child of `child` type under `parent`.
fn deciding_version<'a>(
    current: &'a SchemeVersion,
    parent: &Record,
    parent_version: &'a SchemeVersion,
    child: &RecordType,
) -> &'a SchemeVersion {
    let opens = |version: &SchemeVersion| {
        version.definition.record_type(child).is_some()
            && version
                .definition
                .record_type(&parent.record_type)
                .is_some()
            && !tree_kinds(version, child, &parent.record_type).is_empty()
    };
    if !opens(current) && opens(parent_version) {
        parent_version
    } else {
        current
    }
}

/// The `tree` Kind that links a `child` to `parent` on `version`: the one asked, or the only one
/// that allows the pair.
fn tree_kind(
    version: &SchemeVersion,
    child: &RecordType,
    parent: &Record,
    asked: Option<&RecordRelationshipKind>,
) -> Result<RecordRelationshipKind, RegistrationError> {
    let id = &version.id;
    let parent_type = &parent.record_type;
    let candidates = tree_kinds(version, child, parent_type);
    if let Some(kind) = asked {
        let behaviour = version.kind(kind)?.behaviour();
        if behaviour != Behaviour::Tree {
            return Err(RegistrationError::new(
                "pair-not-allowed",
                format!(
                    "{id} does not open a {child} {kind} {parent_type}: {kind} is a {} Kind, and a child opens only through a tree Kind",
                    behaviour.as_str()
                ),
            ));
        }
        if !candidates.contains(kind) {
            return Err(RegistrationError::new(
                "pair-not-allowed",
                format!("{id} does not allow {child} {kind} {parent_type}"),
            ));
        }
        return Ok(kind.clone());
    }
    match candidates.as_slice() {
        [] => Err(RegistrationError::new(
            "pair-not-allowed",
            format!(
                "{id} does not allow a {child} under a {parent_type}: no tree Kind has the pair"
            ),
        )),
        [only] => Ok(only.clone()),
        several => Err(RegistrationError::new(
            "ambiguous-kind",
            format!(
                "{id} allows {child} under {parent_type} through {}; choose one with --kind",
                several
                    .iter()
                    .map(RecordRelationshipKind::as_str)
                    .collect::<Vec<_>>()
                    .join(" and ")
            ),
        )),
    }
}

/// The `tree` Kinds of `version` that allow a `child` under a `parent`, in name order.
fn tree_kinds(
    version: &SchemeVersion,
    child: &RecordType,
    parent: &RecordType,
) -> Vec<RecordRelationshipKind> {
    version
        .definition
        .kinds_allowing(child, parent)
        .into_iter()
        .filter(|kind| kind.behaviour == Behaviour::Tree)
        .map(|kind| RecordRelationshipKind::declared(kind.name))
        .collect()
}

/// The Project Scope a new Record opens with, given the one asked for, which is sorted and free of
/// duplicates. Without a parent it must be given. Under a parent, none means the parent's whole
/// scope, and a given one must be part of the parent's, and not empty when the parent's is not.
fn project_scope(
    parent: Option<&Record>,
    asked: Option<&[ProjectId]>,
) -> Result<Vec<ProjectId>, RegistrationError> {
    match (parent, asked) {
        (None, Some(asked)) => Ok(asked.to_vec()),
        (None, None) => Err(RegistrationError::new(
            "missing-project-scope",
            "a Record without a parent needs its Project Scope: name its Projects, or none",
        )),
        (Some(parent), None) => Ok(parent.project_scope.clone()),
        (Some(parent), Some(asked)) => {
            if relationships::is_within(asked, &parent.project_scope) {
                return Ok(asked.to_vec());
            }
            let outside: Vec<&str> = asked
                .iter()
                .filter(|project| !parent.project_scope.contains(project))
                .map(ProjectId::as_str)
                .collect();
            let message = if outside.is_empty() {
                format!(
                    "{} {} has Projects, so its child needs at least one of them",
                    parent.record_type, parent.id
                )
            } else {
                format!(
                    "{} is not in the Project Scope of {} {}; a child's Project Scope is part of its parent's",
                    outside.join(", "),
                    parent.record_type,
                    parent.id
                )
            };
            Err(RegistrationError::new("scope-mismatch", message))
        }
    }
}

/// Refuses a Project Scope of the wrong size for its type's Project Count.
fn check_project_count(
    record_type: &RecordType,
    version: &SchemeVersionId,
    declared: &DeclaredType,
    projects: usize,
) -> Result<(), RegistrationError> {
    match broken_count(declared, projects) {
        None => Ok(()),
        Some(takes) => Err(RegistrationError::new(
            "project-count",
            format!("a {record_type} on {version} takes {takes}; name it with --project"),
        )),
    }
}

/// How many Projects a type takes, in words, when `projects` is not such a number.
pub(crate) fn broken_count(declared: &DeclaredType, projects: usize) -> Option<&'static str> {
    match declared.projects() {
        ProjectCount::Any => None,
        ProjectCount::One => (projects != 1).then_some("exactly one Project"),
        ProjectCount::AtMostOne => (projects > 1).then_some("at most one Project"),
    }
}
