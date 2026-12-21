//! Opening a Record: the Scheme Version it pins to, the `tree` Kind that links a child to its
//! parent, and the child's Project Scope. Pure: the store reads the versions and the parent in its
//! transaction and asks these.
use crate::{
    ProjectId, Record, RecordType, RegistrationError,
    scheme::{Behaviour, RecordTypeDef, SchemeDefinition, SchemeVersionId},
};

/// How a child opens under its parent: the version that decides it, which the child pins to, its
/// type there, and the `tree` Kind of its link.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ChildPin {
    pub version: SchemeVersionId,
    pub declared: RecordTypeDef,
    pub kind: String,
}

/// The type a Record of `record_type` takes from `version`.
///
/// # Errors
///
/// `unknown-record-type`, naming the version and its types, when it has no such type.
pub fn declared_type(
    version: &SchemeVersionId,
    definition: &SchemeDefinition,
    record_type: &RecordType,
) -> Result<RecordTypeDef, RegistrationError> {
    definition
        .record_type(record_type.as_str())
        .cloned()
        .ok_or_else(|| {
            RegistrationError::new(
                "unknown-record-type",
                format!(
                    "{version} has no type {record_type}; its types are {}",
                    definition.type_names().collect::<Vec<_>>().join(", ")
                ),
            )
        })
}

/// Decides how a `child` opens under `parent`. The Current Scheme Version decides, unless it lacks
/// the child's type, the parent's type or a `tree` Kind for the pair while the parent's own version
/// has them all: then the parent's version decides. `kind` is needed only when more than one
/// `tree` Kind of the deciding version allows the pair.
///
/// # Errors
///
/// `unknown-record-type`, `unknown-kind`, `pair-not-allowed` or `ambiguous-kind`, each naming the
/// deciding version.
pub fn pin_child(
    current: (&SchemeVersionId, &SchemeDefinition),
    parent: &Record,
    parent_definition: &SchemeDefinition,
    child: &RecordType,
    kind: Option<&str>,
) -> Result<ChildPin, RegistrationError> {
    let opens = |definition: &SchemeDefinition| {
        definition.record_type(child.as_str()).is_some()
            && definition
                .record_type(parent.record_type.as_str())
                .is_some()
            && !tree_kinds(definition, child, &parent.record_type).is_empty()
    };
    let (version, definition) = if !opens(current.1) && opens(parent_definition) {
        (&parent.scheme, parent_definition)
    } else {
        current
    };
    let declared = declared_type(version, definition, child)?;
    let candidates = tree_kinds(definition, child, &parent.record_type);
    let parent_type = &parent.record_type;
    let kind = match kind {
        Some(kind) => {
            let Some(declared_kind) = definition.kind(kind) else {
                return Err(RegistrationError::new(
                    "unknown-kind",
                    format!(
                        "{version} has no Kind {kind}; its Kinds are {}",
                        definition.kind_names().collect::<Vec<_>>().join(", ")
                    ),
                ));
            };
            if declared_kind.behaviour() != Behaviour::Tree {
                return Err(RegistrationError::new(
                    "pair-not-allowed",
                    format!(
                        "{version} does not open a {child} {kind} {parent_type}: {kind} is a {} Kind, and a child opens only through a tree Kind",
                        declared_kind.behaviour().as_str()
                    ),
                ));
            }
            if !candidates.iter().any(|candidate| candidate == kind) {
                return Err(RegistrationError::new(
                    "pair-not-allowed",
                    format!("{version} does not allow {child} {kind} {parent_type}"),
                ));
            }
            kind.to_owned()
        }
        None => match candidates.as_slice() {
            [] => {
                return Err(RegistrationError::new(
                    "pair-not-allowed",
                    format!(
                        "{version} does not allow a {child} under a {parent_type}: no tree Kind has the pair"
                    ),
                ));
            }
            [only] => only.clone(),
            several => {
                return Err(RegistrationError::new(
                    "ambiguous-kind",
                    format!(
                        "{version} allows {child} under {parent_type} through {}; choose one with --kind",
                        several.join(" and ")
                    ),
                ));
            }
        },
    };
    Ok(ChildPin {
        version: version.clone(),
        declared,
        kind,
    })
}

/// The `tree` Kinds of `definition` that allow a `child` under a `parent`, in name order.
fn tree_kinds(
    definition: &SchemeDefinition,
    child: &RecordType,
    parent: &RecordType,
) -> Vec<String> {
    definition
        .kinds_allowing(child.as_str(), parent.as_str())
        .into_iter()
        .filter(|kind| kind.behaviour == Behaviour::Tree)
        .map(|kind| kind.name.to_owned())
        .collect()
}

/// The Project Scope a new Record opens with, given the one asked for, which is sorted and free of
/// duplicates. Without a parent it must be given. Under a parent, none means the parent's whole
/// scope, and a given one must be part of the parent's, and not empty when the parent's is not.
///
/// # Errors
///
/// `missing-project-scope` without a parent or a scope; `scope-mismatch` for a scope the parent's
/// does not hold.
pub fn project_scope(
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
            let outside: Vec<&str> = asked
                .iter()
                .filter(|project| !parent.project_scope.contains(project))
                .map(ProjectId::as_str)
                .collect();
            if !outside.is_empty() {
                return Err(RegistrationError::new(
                    "scope-mismatch",
                    format!(
                        "{} is not in the Project Scope of {} {}; a child's Project Scope is part of its parent's",
                        outside.join(", "),
                        parent.record_type,
                        parent.id
                    ),
                ));
            }
            if asked.is_empty() && !parent.project_scope.is_empty() {
                return Err(RegistrationError::new(
                    "scope-mismatch",
                    format!(
                        "{} {} has Projects, so its child needs at least one of them",
                        parent.record_type, parent.id
                    ),
                ));
            }
            Ok(asked.to_vec())
        }
    }
}
