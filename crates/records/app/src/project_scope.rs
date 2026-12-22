//! Changing a Record's Project Scope after it opens, one Project at a time. Pure: the store reads
//! the Record and those it relies on in its IMMEDIATE transaction, asks [`decide_addition`] or
//! [`decide_removal`], and writes the change with its Update in the same transaction.
use crate::{
    Application, ProjectId, Record, RecordRelationship, RecordStatus, RegistrationError, opening,
    project_not_found, relationships, scheme::SchemeVersion,
};

/// A Record after a Project Scope change, and whether anything changed.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectScopeChanged {
    pub record: Record,
    pub changed: bool,
}

/// A link between the Record that changes and another Record, one of which may have to stay within
/// the other.
#[derive(Clone, Debug)]
pub struct ScopeLink {
    pub link: RecordRelationship,
    /// The Record at the other side.
    pub other: Record,
    /// The Scheme Version that decides the link.
    pub version: SchemeVersion,
}

fn refuse_done(record: &Record) -> Result<(), RegistrationError> {
    if record.status == RecordStatus::Done {
        return Err(RegistrationError::new(
            "record-done",
            format!(
                "Record {} is Done; reopen it to change its Project Scope",
                record.id
            ),
        ));
    }
    Ok(())
}

/// Decides whether `project` joins the Project Scope of `record`: `false` when it is there
/// already. `registered` says whether the Project is on the Board, and `links` are the Record's
/// links to the Records it depends on: a parent, a prerequisite, a group or a generator.
///
/// # Errors
///
/// `record-done`, `project-not-found`, `record-projectless`, `project-count` or `scope-mismatch`,
/// in that order.
pub fn decide_addition(
    record: &Record,
    project: &ProjectId,
    registered: bool,
    links: &[ScopeLink],
) -> Result<bool, RegistrationError> {
    let id = record.id;
    refuse_done(record)?;
    if !registered {
        return Err(project_not_found(project));
    }
    if record.project_scope.contains(project) {
        return Ok(false);
    }
    if record.project_scope.is_empty() {
        return Err(RegistrationError::new(
            "record-projectless",
            format!(
                "Record {id} was opened without Projects and stays so; open another Record for work in {project}"
            ),
        ));
    }
    let projects = record.project_scope.len() + 1;
    if let Some(takes) = opening::broken_count(&record.declared_type, projects) {
        return Err(RegistrationError::new(
            "project-count",
            format!(
                "a {} on {} takes {takes}, and Record {id} has one; open another Record for work in {project}",
                record.record_type, record.scheme
            ),
        ));
    }
    let outside = links.iter().find(|outward| {
        relationships::keeps_within(&outward.version, &outward.link, record, &outward.other)
            && !outward.other.project_scope.contains(project)
    });
    if let Some(ScopeLink {
        link, other: to, ..
    }) = outside
    {
        return Err(RegistrationError::new(
            "scope-mismatch",
            format!(
                "{} {} lacks {project}, and Record {id} is linked to it by {}, which keeps its Projects among that Record's; add {project} to Record {} first",
                to.record_type, to.id, link.kind, to.id
            ),
        ));
    }
    Ok(true)
}

/// Decides whether `project` may leave the Project Scope of `record`. `registered` says whether the
/// Project is on the Board, and `links` are the links of the Records that depend on this one: its
/// children, those waiting for it, its members and what it generated.
///
/// # Errors
///
/// `record-done`, `project-not-found`, `project-not-in-scope`, `last-project` or `scope-mismatch`,
/// in that order.
pub fn decide_removal(
    record: &Record,
    project: &ProjectId,
    registered: bool,
    links: &[ScopeLink],
) -> Result<(), RegistrationError> {
    let id = record.id;
    refuse_done(record)?;
    if !registered {
        return Err(project_not_found(project));
    }
    if !record.project_scope.contains(project) {
        return Err(RegistrationError::new(
            "project-not-in-scope",
            format!("Record {id} does not have {project} in its Project Scope"),
        ));
    }
    if record.project_scope.len() == 1 {
        return Err(RegistrationError::new(
            "last-project",
            format!(
                "{project} is the only Project of Record {id}, and a Project Scope never becomes empty"
            ),
        ));
    }
    let holder = links.iter().find(|inward| {
        relationships::keeps_within(&inward.version, &inward.link, &inward.other, record)
            && inward.other.project_scope.contains(project)
    });
    if let Some(ScopeLink {
        link, other: from, ..
    }) = holder
    {
        return Err(RegistrationError::new(
            "scope-mismatch",
            format!(
                "{} {} has {project}, and is linked to Record {id} by {}, which keeps its Projects among that Record's; Record {id} keeps {project} while Record {} has it and is linked to it",
                from.record_type, from.id, link.kind, from.id
            ),
        ));
    }
    Ok(())
}

impl Application {
    /// Adds a Project to a Record's Project Scope; one it holds already changes nothing.
    ///
    /// # Errors
    ///
    /// Returns `record-not-found`, `record-done`, `project-not-found`, `record-projectless`,
    /// `project-count`, `scope-mismatch` or a storage failure.
    pub fn add_record_project(
        &self,
        record: u64,
        project: &ProjectId,
    ) -> Result<ProjectScopeChanged, RegistrationError> {
        self.records.add_record_project(record, project)
    }

    /// Removes a Project from a Record's Project Scope.
    ///
    /// # Errors
    ///
    /// Returns `record-not-found`, `record-done`, `project-not-found`, `project-not-in-scope`,
    /// `last-project`, `scope-mismatch` or a storage failure.
    pub fn remove_record_project(
        &self,
        record: u64,
        project: &ProjectId,
    ) -> Result<ProjectScopeChanged, RegistrationError> {
        self.records.remove_record_project(record, project)
    }
}
