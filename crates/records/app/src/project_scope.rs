//! Changing a Record's Project Scope after it opens, one Project at a time. Pure: the store reads
//! the Record and those it relies on in its IMMEDIATE transaction, asks [`decide_addition`], and
//! writes the change with its Update in the same transaction.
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

/// A link from the Record that changes to another Record, which it may have to stay within.
#[derive(Clone, Debug)]
pub struct OutwardLink {
    pub link: RecordRelationship,
    /// The Record at the other side: a parent, a prerequisite, a group or a generator.
    pub to: Record,
    /// The Scheme Version that decides the link.
    pub version: SchemeVersion,
}

/// Decides whether `project` joins the Project Scope of `record`: `false` when it is there
/// already. `registered` says whether the Project is on the Board, and `links` are the Record's
/// links to other Records.
///
/// # Errors
///
/// `record-done`, `project-not-found`, `record-projectless`, `project-count` or `scope-mismatch`,
/// in that order.
pub fn decide_addition(
    record: &Record,
    project: &ProjectId,
    registered: bool,
    links: &[OutwardLink],
) -> Result<bool, RegistrationError> {
    let id = record.id;
    if record.status == RecordStatus::Done {
        return Err(RegistrationError::new(
            "record-done",
            format!("Record {id} is Done; reopen it to change its Project Scope"),
        ));
    }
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
        relationships::keeps_within(&outward.version, &outward.link, record, &outward.to)
            && !outward.to.project_scope.contains(project)
    });
    if let Some(OutwardLink { link, to, .. }) = outside {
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
}
